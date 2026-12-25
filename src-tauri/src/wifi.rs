//! Wi-Fi（Windows.Devices.WiFi を PowerShell から使う）
//!
//! - 一覧の取得は Windows 11 24H2 以降、位置情報の許可が要る（無いと一覧が空・アクセス拒否）
//! - 接続はパスワード（暗号化キー）か WPS ボタン。パスワードはコマンドラインに載せず、標準入力で渡す
//! - アプリはパスワードを保存しない。Windows が Wi-Fi のプロファイルとして暗号化して持つ
//! - 「元に戻す」: 新しく作ったプロファイルを消し、前のネットワークにつなぎ直す
use crate::model::clean_text;
use crate::win::{cmd, ps_quote};
use serde::{Deserialize, Serialize};
use std::io::Write;
use zeroize::{Zeroize, Zeroizing};

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct WifiNet {
    pub ssid: String,
    pub bssid: String,
    pub rssi: i32,
    pub bars: u8,
    pub freq: u32,
    pub auth: String,
    /// モックだけ: WPS ボタンに答えるか
    #[serde(skip_serializing)]
    pub wps: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Connected {
    pub ssid: String,
    pub profile: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct WifiState {
    pub available: bool,
    /// Allowed / DeniedByUser / DeniedBySystem / Unspecified / unknown
    pub access: String,
    pub connected: Option<Connected>,
    pub networks: Vec<WifiNet>,
    pub error: Option<String>,
}

/// 画面に出す形（同じ SSID はまとめて一番強い電波を代表に）
#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct WifiView {
    pub available: bool,
    pub location_denied: bool,
    pub connected: Option<Connected>,
    pub networks: Vec<NetView>,
    pub error: Option<String>,
}

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct NetView {
    pub ssid: String,
    pub bssid: String,
    pub bars: u8,
    pub rssi: i32,
    pub band: String,
    pub channel: u32,
    pub security: String,
    /// open / wep / wpa / wpa2 / wpa3
    pub level: String,
    pub vendor: Option<String>,
    pub count: usize,
    pub connected: bool,
}

pub fn band_channel(mhz: u32) -> (String, u32) {
    match mhz {
        2412..=2472 => ("2.4GHz".into(), (mhz - 2407) / 5),
        2484 => ("2.4GHz".into(), 14),
        5150..=5895 => ("5GHz".into(), (mhz - 5000) / 5),
        5925..=7125 => ("6GHz".into(), (mhz - 5950) / 5),
        _ => ("—".into(), 0),
    }
}

/// NetworkAuthenticationType → 表示と強さ
pub fn security(auth: &str) -> (String, String) {
    let a = auth.to_ascii_lowercase();
    let (label, level) = if a.contains("wpa3") || a.contains("sae") || a.contains("owe") {
        ("WPA3", "wpa3")
    } else if a.contains("rsna") || a.contains("wpa2") {
        ("WPA2", "wpa2")
    } else if a.contains("wpa") {
        ("WPA（古い方式）", "wpa")
    } else if a.contains("sharedkey") || a.contains("wep") {
        ("WEP（とても古い方式）", "wep")
    } else if a.contains("open") || a == "none" {
        ("暗号化なし", "open")
    } else {
        (auth, "wpa2")
    };
    (label.to_string(), level.to_string())
}

pub fn view(s: WifiState) -> WifiView {
    let mut by: Vec<NetView> = vec![];
    for n in &s.networks {
        let ssid = clean_text(&n.ssid);
        if ssid.is_empty() {
            continue; // ステルス SSID は一覧に出さない
        }
        let (band, channel) = band_channel(n.freq);
        let (sec, level) = security(&n.auth);
        let item = NetView {
            ssid: ssid.clone(),
            bssid: n.bssid.to_ascii_uppercase(),
            bars: n.bars,
            rssi: n.rssi,
            band,
            channel,
            security: sec,
            level,
            vendor: crate::catalog::vendor_by_mac(&n.bssid),
            count: 1,
            connected: s.connected.as_ref().map(|c| c.ssid == ssid).unwrap_or(false),
        };
        match by.iter_mut().find(|x| x.ssid == ssid) {
            Some(x) => {
                x.count += 1;
                if item.rssi > x.rssi {
                    let c = x.count;
                    *x = NetView { count: c, ..item };
                }
            }
            None => by.push(item),
        }
    }
    by.sort_by(|a, b| b.connected.cmp(&a.connected).then(b.rssi.cmp(&a.rssi)));
    WifiView {
        available: s.available,
        location_denied: s.available && s.access != "Allowed" && s.access != "unknown",
        connected: s.connected,
        networks: by,
        error: s.error.map(|e| clean_text(&e)),
    }
}

const PRELUDE: &str = r#"
Add-Type -AssemblyName System.Runtime.WindowsRuntime
$null = [Windows.Devices.WiFi.WiFiAdapter, Windows.Devices.WiFi, ContentType = WindowsRuntime]
$null = [Windows.Networking.Connectivity.ConnectionProfile, Windows.Networking.Connectivity, ContentType = WindowsRuntime]
$null = [Windows.Security.Credentials.PasswordCredential, Windows.Security.Credentials, ContentType = WindowsRuntime]
$ext = [System.WindowsRuntimeSystemExtensions].GetMethods()
$asOp = $ext | Where-Object { $_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1' } | Select-Object -First 1
$asAct = $ext | Where-Object { $_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncAction' } | Select-Object -First 1
function AwaitOp($op, [Type]$t, $ms = 30000) { $task = $asOp.MakeGenericMethod($t).Invoke($null, @($op)); $null = $task.Wait($ms); $task.Result }
function AwaitAct($op) { $task = $asAct.Invoke($null, @($op)); $null = $task.Wait(30000) }
function FirstAdapter { (AwaitOp ([Windows.Devices.WiFi.WiFiAdapter]::FindAllAdaptersAsync()) ([System.Collections.Generic.IReadOnlyList[Windows.Devices.WiFi.WiFiAdapter]]))[0] }
"#;

const SCAN: &str = r#"
$r = [ordered]@{ available = $false; access = 'unknown'; connected = $null; networks = @(); error = $null }
try {
  $r.access = [string](AwaitOp ([Windows.Devices.WiFi.WiFiAdapter]::RequestAccessAsync()) ([Windows.Devices.WiFi.WiFiAccessStatus]))
  $a = FirstAdapter
  if ($a) {
    $r.available = $true
    try { AwaitAct ($a.ScanAsync()) } catch { $r.error = $_.Exception.Message }
    $r.networks = @($a.NetworkReport.AvailableNetworks | ForEach-Object {
      [pscustomobject]@{ ssid = $_.Ssid; bssid = $_.Bssid; rssi = [int]$_.NetworkRssiInDecibelMilliwatts; bars = [int]$_.SignalBars;
        freq = [int]($_.ChannelCenterFrequencyInKilohertz / 1000); auth = [string]$_.SecuritySettings.NetworkAuthenticationType } })
    $p = AwaitOp ($a.NetworkAdapter.GetConnectedProfileAsync()) ([Windows.Networking.Connectivity.ConnectionProfile])
    if ($p -and $p.IsWlanConnectionProfile) { $r.connected = [pscustomobject]@{ ssid = $p.WlanConnectionProfileDetails.GetConnectedSsid(); profile = $p.ProfileName } }
  }
} catch { $r.error = $_.Exception.Message }
[pscustomobject]$r | ConvertTo-Json -Depth 4 -Compress
"#;

pub fn scan() -> WifiView {
    if crate::mock::enabled() {
        return view(crate::mock::client_wifi());
    }
    match crate::win::powershell(&format!("{PRELUDE}{SCAN}")) {
        Ok(s) => match serde_json::from_str::<WifiState>(s.trim()) {
            Ok(st) => view(st),
            Err(e) => WifiView { error: Some(format!("読み取りに失敗: {e}")), ..Default::default() },
        },
        Err(e) => WifiView { error: Some(clean_text(&e)), ..Default::default() },
    }
}

/// Debug は付けない（パスワードがログに出ないように）
#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ConnectReq {
    pub ssid: String,
    pub bssid: String,
    /// "password" / "wps"
    pub method: String,
    #[serde(default)]
    pub password: String,
}

impl Drop for ConnectReq {
    fn drop(&mut self) {
        self.password.zeroize();
    }
}

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct ConnectResult {
    pub ok: bool,
    /// Success / InvalidCredential / NetworkNotAvailable / Timeout / UnsupportedAuthenticationProtocol / AccessRevoked / UnspecifiedFailure / NotFound
    pub status: String,
    pub message: String,
    pub ssid: String,
    /// 前につながっていたプロファイル（元に戻す用）
    pub previous: Option<String>,
    /// このアプリが新しく作ったプロファイル（元に戻すときに消す）
    pub created: Option<String>,
    /// モックモードで、実行するはずだった処理（パスワードは伏せる）
    pub plan: Option<String>,
}

pub fn status_message(s: &str) -> String {
    match s {
        "Success" => "つながりました".into(),
        "InvalidCredential" => "パスワード（暗号化キー）がちがうようです。ラベルの文字をもう一度見てください（0 と O、1 と l に注意）".into(),
        "NetworkNotAvailable" | "NotFound" => "このネットワークが見つかりません。ルータの近くで、もう一度さがしてください".into(),
        "Timeout" => "時間内につながりませんでした。WPS のときは、ルータのボタンを押してから 2 分以内に始めてください".into(),
        "UnsupportedAuthenticationProtocol" => "このパソコンが対応していない暗号化の方式です".into(),
        "AccessRevoked" => "Windows に Wi-Fi の操作を止められました。位置情報の許可を確かめてください".into(),
        _ => "つなげませんでした".into(),
    }
}

/// 実行するはずの処理の説明（モック表示・ログ用。パスワードは出さない）
pub fn plan_text(req: &ConnectReq, previous: Option<&str>) -> String {
    let how = if req.method == "wps" {
        "WPS ボタン方式（ルータのボタンが押されるのを最大 2 分待つ）".to_string()
    } else {
        format!("パスワード方式（パスワード: {}）", mask(&req.password))
    };
    format!(
        "1. Wi-Fi の一覧を取り直す\n2. 「{}」（{}）に {how} でつなぐ — Windows.Devices.WiFi.WiFiAdapter.ConnectAsync\n3. Windows が Wi-Fi のプロファイル「{}」を作って保存する（自動で再接続）\n4. 元に戻すとき: プロファイル「{}」を消して{}",
        req.ssid,
        req.bssid,
        req.ssid,
        req.ssid,
        previous.map(|p| format!("「{p}」につなぎ直す")).unwrap_or_else(|| "切断する".into())
    )
}

pub fn mask(p: &str) -> String {
    if p.is_empty() {
        "（なし）".into()
    } else {
        format!("{}（{} 文字）", "●".repeat(8), p.chars().count())
    }
}

fn profile_exists(name: &str) -> bool {
    cmd("netsh.exe")
        .args(["wlan", "show", "profile", &format!("name={name}")])
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

/// 「元に戻す」で使う値は、画面から受け取らずアプリの中に持っておく（最後につないだときのもの）
static LAST_UNDO: std::sync::Mutex<Option<UndoReq>> = std::sync::Mutex::new(None);

pub fn connect(req: ConnectReq) -> ConnectResult {
    let r = connect_inner(req);
    if r.ok {
        *LAST_UNDO.lock().unwrap_or_else(|e| e.into_inner()) =
            Some(UndoReq { created: r.created.clone(), previous: r.previous.clone() });
    }
    r
}

/// netsh にそのまま渡してよいプロファイル名か。`*` は netsh で「すべて」になるので断る
fn safe_profile_name(n: &str) -> bool {
    !n.trim().is_empty() && !n.chars().any(|c| matches!(c, '*' | '?' | '"') || c.is_control())
}

fn connect_inner(req: ConnectReq) -> ConnectResult {
    if req.ssid.trim().is_empty() || req.ssid.chars().count() > 32 {
        return ConnectResult { status: "NotFound".into(), message: "ネットワーク名が正しくありません".into(), ..Default::default() };
    }
    if req.method == "password" && !(8..=63).contains(&req.password.chars().count()) {
        return ConnectResult {
            status: "InvalidCredential".into(),
            message: "パスワード（暗号化キー）は 8〜63 文字です".into(),
            ..Default::default()
        };
    }
    let before = scan();
    let previous = before.connected.as_ref().map(|c| c.profile.clone()).filter(|p| !p.is_empty());
    if crate::mock::enabled() {
        let status = crate::mock::client_connect(&req);
        let ok = status == "Success";
        return ConnectResult {
            ok,
            message: status_message(&status),
            status,
            ssid: req.ssid.clone(),
            previous: previous.clone(),
            created: ok.then(|| req.ssid.clone()),
            plan: Some(format!("モックモードなので、本当にはつないでいません。実行するはずだった処理:\n{}", plan_text(&req, previous.as_deref()))),
        };
    }
    let existed = profile_exists(&req.ssid);
    let script = format!(
        r#"{PRELUDE}
$pw = [Console]::In.ReadLine()
$out = [ordered]@{{ status = 'UnspecifiedFailure' }}
try {{
  $a = FirstAdapter
  AwaitAct ($a.ScanAsync())
  $nets = @($a.NetworkReport.AvailableNetworks)
  $n = $nets | Where-Object {{ $_.Bssid -eq {bssid} }} | Select-Object -First 1
  if (-not $n) {{ $n = $nets | Where-Object {{ $_.Ssid -eq {ssid} }} | Sort-Object NetworkRssiInDecibelMilliwatts -Descending | Select-Object -First 1 }}
  if (-not $n) {{ $out.status = 'NotFound' }}
  elseif ({wps}) {{
    $res = AwaitOp ($a.ConnectAsync($n, [Windows.Devices.WiFi.WiFiReconnectionKind]::Automatic, $null, '', [Windows.Devices.WiFi.WiFiConnectionMethod]::WpsPushButton)) ([Windows.Devices.WiFi.WiFiConnectionResult]) 150000
    $out.status = [string]$res.ConnectionStatus
  }} else {{
    $c = New-Object Windows.Security.Credentials.PasswordCredential
    $c.Password = $pw
    $res = AwaitOp ($a.ConnectAsync($n, [Windows.Devices.WiFi.WiFiReconnectionKind]::Automatic, $c)) ([Windows.Devices.WiFi.WiFiConnectionResult]) 60000
    $c = $null
    $out.status = [string]$res.ConnectionStatus
  }}
}} catch {{ $out.status = 'UnspecifiedFailure'; $out.error = $_.Exception.Message }}
$pw = $null
[pscustomobject]$out | ConvertTo-Json -Compress
"#,
        bssid = ps_quote(&req.bssid),
        ssid = ps_quote(&req.ssid),
        wps = if req.method == "wps" { "$true" } else { "$false" },
    );
    let child = cmd("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            &format!("[Console]::OutputEncoding=[Text.Encoding]::UTF8;{script}"),
        ])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn();
    let mut child = match child {
        Ok(c) => c,
        Err(e) => return ConnectResult { status: "UnspecifiedFailure".into(), message: format!("起動できません: {e}"), ..Default::default() },
    };
    if let Some(mut stdin) = child.stdin.take() {
        let line = Zeroizing::new(format!("{}\n", req.password.as_str()));
        let _ = stdin.write_all(line.as_bytes());
    }
    let out = child.wait_with_output();
    let text = out.map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default();
    let v: serde_json::Value = serde_json::from_str(text.trim()).unwrap_or_default();
    let status = v["status"].as_str().unwrap_or("UnspecifiedFailure").to_string();
    let ok = status == "Success";
    ConnectResult {
        ok,
        message: status_message(&status),
        status,
        ssid: req.ssid.clone(),
        previous,
        created: (ok && !existed).then(|| req.ssid.clone()),
        plan: None,
    }
}

#[derive(Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct UndoReq {
    pub created: Option<String>,
    pub previous: Option<String>,
}

/// 「元に戻す」: 作ったプロファイルを消して、前のネットワークにつなぎ直す
pub fn undo(_req: UndoReq) -> Result<String, String> {
    // 画面から来た値は使わない（最後に自分でつないだときの記録だけを使う）
    let Some(req) = LAST_UNDO.lock().unwrap_or_else(|e| e.into_inner()).take() else {
        return Ok("元に戻すものはありません".into());
    };
    let req = UndoReq {
        created: req.created.filter(|c| safe_profile_name(c)),
        previous: req.previous.filter(|p| safe_profile_name(p)),
    };
    let mut steps = vec![];
    if let Some(c) = &req.created {
        steps.push(vec!["wlan".to_string(), "delete".into(), "profile".into(), format!("name={c}")]);
    }
    if let Some(p) = &req.previous {
        steps.push(vec!["wlan".to_string(), "connect".into(), format!("name={p}")]);
    }
    if steps.is_empty() {
        return Ok("元に戻すものはありません".into());
    }
    let text = steps.iter().map(|s| format!("netsh {}", s.join(" "))).collect::<Vec<_>>().join("\n");
    if crate::mock::enabled() {
        return Ok(format!("モックモードなので実行していません。実行するはずだったコマンド:\n{text}"));
    }
    for s in &steps {
        let o = cmd("netsh.exe").args(s).output().map_err(|e| e.to_string())?;
        if !o.status.success() {
            return Err(format!("うまく戻せませんでした（{}）", s.join(" ")));
        }
    }
    Ok("元に戻しました".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wildcard_profile_names_are_refused() {
        assert!(safe_profile_name("MyHome-5G"));
        assert!(safe_profile_name("自宅 Wi-Fi"));
        assert!(!safe_profile_name("*"));
        assert!(!safe_profile_name("a*b"));
        assert!(!safe_profile_name("x\"y"));
        assert!(!safe_profile_name("  "));
    }

    #[test]
    fn bands() {
        assert_eq!(band_channel(2437), ("2.4GHz".into(), 6));
        assert_eq!(band_channel(5180), ("5GHz".into(), 36));
        assert_eq!(band_channel(5955), ("6GHz".into(), 1));
    }

    #[test]
    fn security_levels() {
        assert_eq!(security("RsnaPsk").1, "wpa2");
        assert_eq!(security("Wpa3Sae").1, "wpa3");
        assert_eq!(security("Open80211").1, "open");
        assert_eq!(security("SharedKey80211").1, "wep");
        assert_eq!(security("WpaPsk").1, "wpa");
    }

    #[test]
    fn view_groups_by_ssid_and_hides_hidden() {
        let s = WifiState {
            available: true,
            access: "Allowed".into(),
            connected: Some(Connected { ssid: "home".into(), profile: "home".into() }),
            networks: vec![
                WifiNet { ssid: "home".into(), bssid: "10:6f:3f:00:00:01".into(), rssi: -70, freq: 2437, auth: "RsnaPsk".into(), ..Default::default() },
                WifiNet { ssid: "home".into(), bssid: "10:6f:3f:00:00:02".into(), rssi: -50, freq: 5180, auth: "RsnaPsk".into(), ..Default::default() },
                WifiNet { ssid: "".into(), bssid: "00:00:00:00:00:03".into(), rssi: -40, freq: 2412, auth: "RsnaPsk".into(), ..Default::default() },
                WifiNet { ssid: "cafe".into(), bssid: "00:00:00:00:00:04".into(), rssi: -40, freq: 2412, auth: "Open80211".into(), ..Default::default() },
            ],
            error: None,
        };
        let v = view(s);
        assert_eq!(v.networks.len(), 2);
        assert_eq!(v.networks[0].ssid, "home");
        assert_eq!(v.networks[0].count, 2);
        assert_eq!(v.networks[0].band, "5GHz");
        assert_eq!(v.networks[0].vendor.as_deref(), Some("buffalo"));
        assert!(!v.location_denied);
    }

    #[test]
    fn plan_never_shows_password() {
        let req = ConnectReq { ssid: "home".into(), bssid: "x".into(), method: "password".into(), password: "supersecret123".into() };
        let p = plan_text(&req, Some("old"));
        assert!(!p.contains("supersecret123"));
        assert!(p.contains("14 文字"));
        let dbg = format!("{:?}", mask(&req.password));
        assert!(!dbg.contains("supersecret"));
    }

    #[test]
    fn rejects_short_password_without_running() {
        let r = connect(ConnectReq { ssid: "home".into(), bssid: "x".into(), method: "password".into(), password: "short".into() });
        assert_eq!(r.status, "InvalidCredential");
    }

    /// 実機の Wi-Fi 一覧を読む（cargo test live_wifi -- --ignored --nocapture）。接続はしない
    #[test]
    #[ignore]
    fn live_wifi() {
        let v = scan();
        println!("available={} locationDenied={} connected={:?} err={:?}", v.available, v.location_denied, v.connected, v.error);
        for n in v.networks.iter().take(10) {
            println!("- {} {} {} ch{} {} {:?}", n.ssid, n.band, n.bars, n.channel, n.security, n.vendor);
        }
    }
}

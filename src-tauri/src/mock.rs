//! 模擬ルータ（フィクスチャ）とシミュレータ
//!
//! - `fixtures/routers/*.json` に、各社・各世代のルータと「そのときのパソコンの状態」を1場面ずつ書く
//! - `cargo test` でフィクスチャを探索・推定・照合の処理に通して、期待どおりか確かめる
//! - `cargo run --example mock_routers` でシミュレータを起動すると、127.0.0.10〜 に各ルータが並び、
//!   管理画面の HTTP・UPnP（SSDP / 説明 XML / IGD の SOAP）に実際に応答する
//! - アプリを `ROUTER_SETUP_MOCK=1` で起動すると、パソコンの状態（アダプタ・Wi-Fi・ネット疎通）を
//!   シミュレータの「いま選んでいる場面」から読み、Wi-Fi 接続などは実行せずに中身だけ見せる
use crate::discovery::{self, http, upnp};
use crate::model::{Adapter, Internet, Router, UpnpInfo};
use crate::net::Snapshot;
use crate::wifi::{ConnectReq, Connected, WifiNet, WifiState};
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// シミュレータの制御用ポート（127.0.0.1）
pub const CONTROL_PORT: u16 = 8632;
/// 管理画面（本物の 80 番の代わり）
pub const HTTP_PORT: u16 = 18080;
/// NTT のホームゲートウェイなどの 8888 番の代わり
pub const HTTP_PORT_ALT: u16 = 18888;
/// UPnP の説明 XML と SOAP
pub const UPNP_PORT: u16 = 49152;
/// SSDP（本物の 1900 番は Windows が使っているので別の番号でユニキャスト）
pub const SSDP_PORT: u16 = 51900;
pub const FIRST_HOST: u8 = 10;

pub fn enabled() -> bool {
    std::env::var("ROUTER_SETUP_MOCK")
        .map(|v| !v.is_empty() && v != "0")
        .unwrap_or(false)
}

// ---------- フィクスチャ ----------

#[derive(Deserialize, Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Fixture {
    pub id: String,
    /// 期待するメーカー（catalog の id）。分からないはずなら null
    pub vendor: Option<String>,
    pub model: String,
    pub year: u16,
    /// retail / isp / business / mesh / legacy / none
    pub kind: String,
    #[serde(default)]
    pub covers: Vec<String>,
    #[serde(default)]
    pub note: Option<String>,
    /// null = ルータにつながっていない場面
    #[serde(default)]
    pub router: Option<FxRouter>,
    #[serde(default)]
    pub pc: FxPc,
    #[serde(default)]
    pub wifi: FxWifi,
    /// 利用者が入れたことにするファームウェアの版
    #[serde(default)]
    pub user_firmware: Option<String>,
    pub expect: Expect,
}

#[derive(Deserialize, Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FxRouter {
    #[serde(default)]
    pub mac: Option<String>,
    #[serde(default)]
    pub http: Vec<FxHttp>,
    #[serde(default)]
    pub upnp: Option<FxUpnp>,
    /// メーカーの管理画面用の名前のうち、このルータを指すもの
    #[serde(default)]
    pub hostnames: Vec<String>,
}

#[derive(Deserialize, Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FxHttp {
    /// 80 / 8888
    pub port: u16,
    pub status: u16,
    #[serde(default)]
    pub server: Option<String>,
    #[serde(default)]
    pub realm: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub location: Option<String>,
}

#[derive(Deserialize, Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FxUpnp {
    #[serde(default)]
    pub server: Option<String>,
    #[serde(default)]
    pub friendly_name: Option<String>,
    #[serde(default)]
    pub manufacturer: Option<String>,
    #[serde(default)]
    pub model_name: Option<String>,
    #[serde(default)]
    pub model_number: Option<String>,
    #[serde(default)]
    pub model_description: Option<String>,
    /// "ppp" / "ip" / null（WAN サービスなし）
    #[serde(default)]
    pub wan: Option<String>,
    #[serde(default)]
    pub external_ip: Option<String>,
    #[serde(default)]
    pub status: Option<String>,
}

fn yes() -> bool {
    true
}

#[derive(Deserialize, Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FxPc {
    /// "wifi" / "ethernet"
    #[serde(default = "wifi_kind")]
    pub adapter: String,
    #[serde(default = "yes")]
    pub connected: bool,
    #[serde(default)]
    pub ipv6: bool,
    #[serde(default = "yes")]
    pub dns: bool,
    #[serde(default = "yes")]
    pub internet4: bool,
    #[serde(default)]
    pub internet6: bool,
}

fn wifi_kind() -> String {
    "wifi".into()
}

impl Default for FxPc {
    fn default() -> Self {
        FxPc {
            adapter: wifi_kind(),
            connected: true,
            ipv6: false,
            dns: true,
            internet4: true,
            internet6: false,
        }
    }
}

#[derive(Deserialize, Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FxWifi {
    #[serde(default)]
    pub connected: Option<String>,
    #[serde(default)]
    pub location_denied: bool,
    #[serde(default)]
    pub networks: Vec<FxNet>,
}

#[derive(Deserialize, Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FxNet {
    pub ssid: String,
    #[serde(default)]
    pub bssid: Option<String>,
    /// MHz
    pub freq: u32,
    pub rssi: i32,
    /// RsnaPsk / Wpa3Sae / Open80211 / SharedKey80211 / WpaPsk
    pub auth: String,
    #[serde(default)]
    pub wps: bool,
    /// 正しいパスワード（模擬用の値。本物の鍵ではない）
    #[serde(default)]
    pub key: Option<String>,
}

#[derive(Deserialize, Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Expect {
    /// 推定されるメーカー（null = 分からないはず）
    #[serde(default)]
    pub vendor: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub min_confidence: u8,
    /// pppoe / ipoe / dhcp / offline / no-gateway / unknown
    pub line: String,
    #[serde(default)]
    pub double_router: bool,
    /// 脆弱性の照合結果 kev / eol / update / check / none / no-model / no-vendor
    pub advisory: String,
    /// 今のアプリでは対応できていないこと（あれば理由）
    #[serde(default)]
    pub gap: Option<String>,
}

pub fn fixtures_dir() -> PathBuf {
    std::env::var("ROUTER_SETUP_FIXTURES")
        .map(PathBuf::from)
        .unwrap_or_else(|_| {
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("fixtures")
                .join("routers")
        })
}

pub fn load_fixtures(dir: &Path) -> Result<Vec<Fixture>, String> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().map(|x| x == "json").unwrap_or(false))
        .collect();
    files.sort();
    let mut out = vec![];
    for f in files {
        let s = std::fs::read_to_string(&f).map_err(|e| format!("{}: {e}", f.display()))?;
        let v: Vec<Fixture> =
            serde_json::from_str(&s).map_err(|e| format!("{}: {e}", f.display()))?;
        out.extend(v);
    }
    let mut ids: Vec<&str> = out.iter().map(|f| f.id.as_str()).collect();
    ids.sort();
    if let Some(w) = ids.windows(2).find(|w| w[0] == w[1]) {
        return Err(format!("id が重複しています: {}", w[0]));
    }
    Ok(out)
}

/// 場面ごとのゲートウェイの IP（127.0.0.10〜）
pub fn ip_of(i: usize) -> Ipv4Addr {
    Ipv4Addr::new(127, 0, 0, FIRST_HOST + i as u8)
}

// ---------- 応答（シミュレータとテストで共用） ----------

fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        301 => "Moved Permanently",
        302 => "Found",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        _ => "OK",
    }
}

pub fn http_bytes(h: &FxHttp, f: &Fixture) -> Vec<u8> {
    let mut s = format!("HTTP/1.1 {} {}\r\n", h.status, reason(h.status));
    if let Some(v) = &h.server {
        s.push_str(&format!("Server: {v}\r\n"));
    }
    if let Some(v) = &h.realm {
        s.push_str(&format!("WWW-Authenticate: Basic realm=\"{v}\"\r\n"));
    }
    if let Some(v) = &h.location {
        s.push_str(&format!("Location: {v}\r\n"));
    }
    let title = h
        .title
        .as_ref()
        .map(|t| format!("<title>{t}</title>"))
        .unwrap_or_default();
    let body = format!(
        "<!doctype html><html lang=\"ja\"><head><meta charset=\"utf-8\">{title}</head><body style=\"font-family:sans-serif;padding:40px\"><h1>模擬ルータの管理画面（モック）</h1><p>{}（{}）</p><p>本物のルータではありません。router-setup のシミュレータが返しているページです。</p></body></html>",
        f.model, f.id
    );
    s.push_str(&format!("Content-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()));
    s.into_bytes()
}

pub fn description_xml(u: &FxUpnp) -> String {
    let t = |k: &str, v: &Option<String>| {
        v.as_ref()
            .map(|v| format!("<{k}>{}</{k}>", xml_esc(v)))
            .unwrap_or_default()
    };
    let service = match u.wan.as_deref() {
        Some(w) => format!(
            "<deviceList><device><deviceType>urn:schemas-upnp-org:device:WANDevice:1</deviceType><deviceList><device><deviceType>urn:schemas-upnp-org:device:WANConnectionDevice:1</deviceType><serviceList><service><serviceType>{}</serviceType><serviceId>urn:upnp-org:serviceId:WANConn</serviceId><controlURL>/ctl/{}</controlURL><SCPDURL>/scpd.xml</SCPDURL></service></serviceList></device></deviceList></device></deviceList>",
            upnp::service_type(w),
            if w == "ppp" { "PPPConn" } else { "IPConn" }
        ),
        None => String::new(),
    };
    format!(
        r#"<?xml version="1.0"?><root xmlns="urn:schemas-upnp-org:device-1-0"><specVersion><major>1</major><minor>0</minor></specVersion><device><deviceType>urn:schemas-upnp-org:device:InternetGatewayDevice:1</deviceType>{}{}{}{}{}<UDN>uuid:mock</UDN>{service}</device></root>"#,
        t("friendlyName", &u.friendly_name),
        t("manufacturer", &u.manufacturer),
        t("modelDescription", &u.model_description),
        t("modelName", &u.model_name),
        t("modelNumber", &u.model_number),
    )
}

fn xml_esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

pub fn soap_response(u: &FxUpnp, action: &str) -> Option<String> {
    let st = upnp::service_type(u.wan.as_deref()?);
    let inner = match action {
        "GetExternalIPAddress" => format!("<NewExternalIPAddress>{}</NewExternalIPAddress>", u.external_ip.clone().unwrap_or_default()),
        "GetStatusInfo" => format!(
            "<NewConnectionStatus>{}</NewConnectionStatus><NewLastConnectionError>ERROR_NONE</NewLastConnectionError><NewUptime>1234</NewUptime>",
            u.status.clone().unwrap_or_else(|| "Connected".into())
        ),
        _ => return None,
    };
    Some(format!(
        r#"<?xml version="1.0"?><s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"><s:Body><u:{action}Response xmlns:u="{st}">{inner}</u:{action}Response></s:Body></s:Envelope>"#
    ))
}

pub fn ssdp_response(u: &FxUpnp, ip: Ipv4Addr) -> String {
    format!(
        "HTTP/1.1 200 OK\r\nCACHE-CONTROL: max-age=1800\r\nEXT:\r\nLOCATION: http://{ip}:{UPNP_PORT}/rootDesc.xml\r\nSERVER: {}\r\nST: urn:schemas-upnp-org:device:InternetGatewayDevice:1\r\nUSN: uuid:mock::urn:schemas-upnp-org:device:InternetGatewayDevice:1\r\n\r\n",
        u.server.clone().unwrap_or_else(|| "Linux UPnP/1.0 mock/1.0".into())
    )
}

/// 場面のパソコンの状態（シミュレータの /state とテストで共用）
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct State {
    pub id: String,
    pub snapshot: Snapshot,
    pub internet: Internet,
    pub wifi: WifiState,
    pub hostnames: Vec<String>,
    /// モックの Wi-Fi 接続の答え合わせ用（SSID → 正しい鍵 / WPS に答えるか）
    pub keys: Vec<(String, Option<String>, bool)>,
}

fn fake_bssid(f: &Fixture, i: usize) -> String {
    let base = f
        .router
        .as_ref()
        .and_then(|r| r.mac.clone())
        .unwrap_or_else(|| "02:00:00:00:00:00".into());
    let mut b: Vec<u8> = base
        .split(':')
        .filter_map(|x| u8::from_str_radix(x, 16).ok())
        .collect();
    if b.len() != 6 {
        b = vec![2, 0, 0, 0, 0, 0];
    }
    b[5] = b[5].wrapping_add(1 + i as u8);
    b.iter()
        .map(|x| format!("{x:02X}"))
        .collect::<Vec<_>>()
        .join(":")
}

pub fn state(f: &Fixture, ip: Ipv4Addr) -> State {
    let pc = &f.pc;
    let has_router = f.router.is_some() && pc.connected;
    let adapter = Adapter {
        name: if pc.adapter == "ethernet" {
            "イーサネット".into()
        } else {
            "Wi-Fi".into()
        },
        description: "模擬アダプタ（モック）".into(),
        kind: pc.adapter.clone(),
        up: pc.connected,
        mac: Some("02:11:22:33:44:55".into()),
        ipv4: has_router.then(|| "127.0.0.2".into()),
        prefix: has_router.then_some(24),
        gateway: has_router.then(|| ip.to_string()),
        dns: if has_router {
            vec![ip.to_string()]
        } else {
            vec![]
        },
        dhcp: true,
        dhcp_server: has_router.then(|| ip.to_string()),
        ipv6_global: if has_router && pc.ipv6 {
            vec!["2001:db8:10::5".into()]
        } else {
            vec![]
        },
        ipv6_gateway: (has_router && pc.ipv6).then(|| "fe80::1".into()),
    };
    let snapshot = Snapshot {
        primary: Some(adapter.name.clone()),
        adapters: vec![adapter],
        gateway_mac: if has_router {
            f.router
                .as_ref()
                .and_then(|r| r.mac.clone())
                .map(|m| m.to_ascii_uppercase())
        } else {
            None
        },
    };
    let internet = if has_router {
        Internet {
            dns: Some(pc.dns),
            v4: Some(pc.internet4),
            v6: Some(pc.internet6),
        }
    } else {
        Internet {
            dns: Some(false),
            v4: Some(false),
            v6: Some(false),
        }
    };
    let nets: Vec<WifiNet> = if f.wifi.location_denied {
        vec![]
    } else {
        f.wifi
            .networks
            .iter()
            .enumerate()
            .map(|(i, n)| WifiNet {
                ssid: n.ssid.clone(),
                bssid: n.bssid.clone().unwrap_or_else(|| fake_bssid(f, i)),
                rssi: n.rssi,
                bars: match n.rssi {
                    r if r >= -55 => 4,
                    r if r >= -65 => 3,
                    r if r >= -75 => 2,
                    _ => 1,
                },
                freq: n.freq,
                auth: n.auth.clone(),
                wps: n.wps,
            })
            .collect()
    };
    let wifi = WifiState {
        available: pc.adapter == "wifi",
        access: if f.wifi.location_denied {
            "DeniedByUser".into()
        } else {
            "Allowed".into()
        },
        connected: f.wifi.connected.clone().map(|s| Connected {
            profile: s.clone(),
            ssid: s,
        }),
        networks: nets,
        error: None,
    };
    State {
        id: f.id.clone(),
        snapshot,
        internet,
        wifi,
        hostnames: f
            .router
            .as_ref()
            .map(|r| r.hostnames.clone())
            .unwrap_or_default(),
        keys: f
            .wifi
            .networks
            .iter()
            .map(|n| (n.ssid.clone(), n.key.clone(), n.wps))
            .collect(),
    }
}

/// モックの Wi-Fi 接続の答え合わせ
pub fn connect_status(st: &State, req: &ConnectReq) -> String {
    let Some((_, key, wps)) = st.keys.iter().find(|(s, _, _)| *s == req.ssid) else {
        return "NotFound".into();
    };
    if st.wifi.networks.is_empty() {
        return "AccessRevoked".into();
    }
    if req.method == "wps" {
        return if *wps {
            "Success".into()
        } else {
            "Timeout".into()
        };
    }
    match key {
        None => "Success".into(),
        Some(k) if *k == req.password => "Success".into(),
        Some(_) => "InvalidCredential".into(),
    }
}

// ---------- フィクスチャをソケットなしで処理に通す（テスト用） ----------

pub struct Outcome {
    pub state: State,
    pub router: Option<Router>,
    pub line: crate::line::LineInfo,
    pub report: crate::advisory::Report,
}

pub fn evaluate(f: &Fixture, ip: Ipv4Addr) -> Outcome {
    let st = state(f, ip);
    let router = match (&f.router, f.pc.connected) {
        (Some(fr), true) => {
            let mut r = Router {
                ip: ip.to_string(),
                mac: st.snapshot.gateway_mac.clone(),
                ..Default::default()
            };
            r.http = fr
                .http
                .iter()
                .filter_map(|h| http::parse_response(h.port, &http_bytes(h, f)))
                .collect();
            r.upnp = fr.upnp.as_ref().map(|u| {
                let mut info: UpnpInfo = upnp::parse_description(
                    &description_xml(u),
                    &format!("http://{ip}:{UPNP_PORT}/rootDesc.xml"),
                );
                info.server = u.server.clone();
                for a in ["GetExternalIPAddress", "GetStatusInfo"] {
                    if let Some(x) = soap_response(u, a) {
                        upnp::apply_soap(&mut info, &x);
                    }
                }
                info
            });
            r.hostnames = st.hostnames.clone();
            crate::catalog::identify(&mut r);
            Some(r)
        }
        _ => None,
    };
    let line = crate::line::estimate(&st.snapshot, router.as_ref(), &st.internet);
    let report = crate::advisory::check(
        router.as_ref().and_then(|r| r.vendor.as_deref()),
        router.as_ref().and_then(|r| r.model.as_deref()),
        f.user_firmware.as_deref(),
    );
    Outcome {
        state: st,
        router,
        line,
        report,
    }
}

// ---------- クライアント側（アプリのモックモード） ----------

fn control(method: &str, path: &str) -> Option<String> {
    let mut s = TcpStream::connect_timeout(
        &SocketAddr::from((Ipv4Addr::LOCALHOST, CONTROL_PORT)),
        Duration::from_millis(800),
    )
    .ok()?;
    s.set_read_timeout(Some(Duration::from_secs(3))).ok()?;
    write!(s, "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").ok()?;
    let mut buf = vec![];
    s.read_to_end(&mut buf).ok()?;
    discovery::body_of(&buf)
}

const NO_SIM: &str = "シミュレータにつながりません（npm run mock を先に起動してください）";

fn client_state() -> Result<State, String> {
    control("GET", "/state")
        .and_then(|s| serde_json::from_str(&s).ok())
        .ok_or_else(|| NO_SIM.to_string())
}

pub fn client_snapshot() -> Result<Snapshot, String> {
    client_state().map(|s| s.snapshot)
}

pub fn client_internet() -> Internet {
    client_state().map(|s| s.internet).unwrap_or_default()
}

pub fn client_hostnames(_gw: Ipv4Addr) -> Vec<String> {
    client_state().map(|s| s.hostnames).unwrap_or_default()
}

pub fn client_wifi() -> WifiState {
    client_state()
        .map(|s| s.wifi)
        .unwrap_or_else(|e| WifiState {
            error: Some(e),
            ..Default::default()
        })
}

pub fn client_connect(req: &ConnectReq) -> String {
    client_state()
        .map(|s| connect_status(&s, req))
        .unwrap_or_else(|_| "UnspecifiedFailure".into())
}

pub fn client_feed() -> Result<Vec<u8>, String> {
    control("GET", "/router-vuln/models.json")
        .map(String::into_bytes)
        .ok_or_else(|| NO_SIM.to_string())
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ScenarioItem {
    pub id: String,
    pub model: String,
    pub vendor: Option<String>,
    pub note: Option<String>,
    pub ip: String,
    pub current: bool,
}

pub fn client_scenarios() -> Result<Vec<ScenarioItem>, String> {
    control("GET", "/scenarios")
        .and_then(|s| serde_json::from_str(&s).ok())
        .ok_or_else(|| NO_SIM.to_string())
}

pub fn client_select(id: &str) -> Result<(), String> {
    if !id
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err("場面の id が正しくありません".into());
    }
    control("GET", &format!("/select/{id}"))
        .map(|_| ())
        .ok_or_else(|| NO_SIM.to_string())
}

// ---------- シミュレータ ----------

fn read_http(s: &mut TcpStream) -> Option<(String, String, Vec<u8>)> {
    s.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
    let mut buf = vec![];
    let mut chunk = [0u8; 8192];
    let head_end = loop {
        let n = s.read(&mut chunk).ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&chunk[..n]);
        if let Some(p) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break p;
        }
    };
    let head = String::from_utf8_lossy(&buf[..head_end]).to_string();
    let mut first = head.split_whitespace();
    let method = first.next().unwrap_or("GET").to_string();
    let path = first.next().unwrap_or("/").to_string();
    let len: usize = head
        .lines()
        .find_map(|l| {
            l.to_ascii_lowercase()
                .strip_prefix("content-length:")
                .map(|v| v.trim().parse().unwrap_or(0))
        })
        .unwrap_or(0);
    let mut body = buf[head_end + 4..].to_vec();
    while body.len() < len {
        let n = s.read(&mut chunk).ok()?;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&chunk[..n]);
    }
    Some((method, path, body))
}

fn reply(s: &mut TcpStream, status: &str, ctype: &str, body: &[u8]) {
    let _ = write!(s, "HTTP/1.1 {status}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
    let _ = s.write_all(body);
}

fn spawn_tcp(
    ip: Ipv4Addr,
    port: u16,
    name: &str,
    handler: impl Fn(TcpStream) + Send + Sync + 'static,
) -> bool {
    match TcpListener::bind(SocketAddr::from((ip, port))) {
        Ok(l) => {
            let h = Arc::new(handler);
            std::thread::spawn(move || {
                for c in l.incoming().flatten() {
                    let h = h.clone();
                    std::thread::spawn(move || h(c));
                }
            });
            true
        }
        Err(e) => {
            eprintln!("  ! {name} {ip}:{port} を開けません: {e}");
            false
        }
    }
}

/// シミュレータを起動する（戻らない）
pub fn run_simulator(fx: Vec<Fixture>) -> ! {
    let fx: &'static [Fixture] = Box::leak(fx.into_boxed_slice());
    let first = std::env::var("ROUTER_SETUP_SCENARIO")
        .ok()
        .and_then(|id| fx.iter().position(|f| f.id == id))
        .unwrap_or(0);
    let current = Arc::new(Mutex::new(first));
    println!("模擬ルータ {} 場面", fx.len());
    for (i, f) in fx.iter().enumerate() {
        let ip = ip_of(i);
        let mut opened = vec![];
        if let Some(r) = &f.router {
            for h in &r.http {
                let port = if h.port == 8888 {
                    HTTP_PORT_ALT
                } else {
                    HTTP_PORT
                };
                let bytes = http_bytes(h, f);
                if spawn_tcp(ip, port, &f.id, move |mut s| {
                    if read_http(&mut s).is_some() {
                        let _ = s.write_all(&bytes);
                    }
                }) {
                    opened.push(format!("http:{}", h.port));
                }
            }
            if let Some(u) = r.upnp.clone() {
                let u2 = u.clone();
                if spawn_tcp(ip, UPNP_PORT, &f.id, move |mut s| {
                    let Some((method, path, body)) = read_http(&mut s) else {
                        return;
                    };
                    if method == "GET" && path == "/rootDesc.xml" {
                        return reply(
                            &mut s,
                            "200 OK",
                            "text/xml; charset=\"utf-8\"",
                            description_xml(&u2).as_bytes(),
                        );
                    }
                    let b = String::from_utf8_lossy(&body);
                    let action = ["GetExternalIPAddress", "GetStatusInfo"]
                        .into_iter()
                        .find(|a| b.contains(a));
                    match action.and_then(|a| soap_response(&u2, a)) {
                        Some(x) => reply(
                            &mut s,
                            "200 OK",
                            "text/xml; charset=\"utf-8\"",
                            x.as_bytes(),
                        ),
                        None => reply(&mut s, "500 Internal Server Error", "text/xml", b""),
                    }
                }) {
                    opened.push("upnp".into());
                }
                match UdpSocket::bind(SocketAddr::from((ip, SSDP_PORT))) {
                    Ok(sock) => {
                        opened.push("ssdp".into());
                        std::thread::spawn(move || {
                            let mut buf = [0u8; 2048];
                            while let Ok((n, from)) = sock.recv_from(&mut buf) {
                                if String::from_utf8_lossy(&buf[..n]).contains("M-SEARCH") {
                                    let _ = sock.send_to(ssdp_response(&u, ip).as_bytes(), from);
                                }
                            }
                        });
                    }
                    Err(e) => eprintln!("  ! {} SSDP {ip}:{SSDP_PORT} を開けません: {e}", f.id),
                }
            }
        }
        println!(
            "  {ip:<14} {:<34} {:<28} {} [{}]",
            f.id,
            f.model,
            if i == first { "← いま" } else { "" },
            opened.join(" ")
        );
    }
    let feed = include_bytes!("../catalog/fixtures/router-vuln-models.json").to_vec();
    let cur = current.clone();
    let ok = spawn_tcp(
        Ipv4Addr::LOCALHOST,
        CONTROL_PORT,
        "control",
        move |mut s| {
            let Some((_, path, _)) = read_http(&mut s) else {
                return;
            };
            let idx = *cur.lock().unwrap_or_else(|e| e.into_inner());
            let json = |s: &mut TcpStream, v: String| {
                reply(s, "200 OK", "application/json; charset=utf-8", v.as_bytes())
            };
            match path.as_str() {
                "/state" => json(
                    &mut s,
                    serde_json::to_string(&state(&fx[idx], ip_of(idx))).unwrap_or_default(),
                ),
                "/scenarios" => {
                    let list: Vec<ScenarioItem> = fx
                        .iter()
                        .enumerate()
                        .map(|(i, f)| ScenarioItem {
                            id: f.id.clone(),
                            model: f.model.clone(),
                            vendor: f.vendor.clone(),
                            note: f.note.clone(),
                            ip: ip_of(i).to_string(),
                            current: i == idx,
                        })
                        .collect();
                    json(&mut s, serde_json::to_string(&list).unwrap_or_default())
                }
                "/router-vuln/models.json" => reply(&mut s, "200 OK", "application/json", &feed),
                p if p.starts_with("/select/") => {
                    let id = &p[8..];
                    match fx.iter().position(|f| f.id == id) {
                        Some(i) => {
                            *cur.lock().unwrap_or_else(|e| e.into_inner()) = i;
                            println!("  場面を切り替え: {id}");
                            json(&mut s, "{\"ok\":true}".into())
                        }
                        None => reply(&mut s, "404 Not Found", "text/plain", b""),
                    }
                }
                _ => reply(&mut s, "404 Not Found", "text/plain", b""),
            }
        },
    );
    if !ok {
        eprintln!("制御ポート {CONTROL_PORT} を開けませんでした（シミュレータが二重に起動していませんか？）");
        std::process::exit(1);
    }
    println!("\n準備できました。別のターミナルで `npm run dev:mock` を実行してください。アプリの右上で場面を切り替えられます。Ctrl+C で終了。");
    loop {
        std::thread::park();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// すべての場面を探索・推定・照合に通して、期待どおりか確かめる
    #[test]
    fn all_fixtures_behave_as_expected() {
        let fx = load_fixtures(&fixtures_dir()).expect("フィクスチャを読めません");
        assert!(fx.len() >= 40, "模擬ルータが少なすぎます: {}", fx.len());
        let mut fails = vec![];
        let mut gaps = vec![];
        for (i, f) in fx.iter().enumerate() {
            let o = evaluate(f, ip_of(i));
            let e = &f.expect;
            let mut why = vec![];
            let got_vendor = o.router.as_ref().and_then(|r| r.vendor.clone());
            if got_vendor != e.vendor {
                why.push(format!("メーカー {got_vendor:?} ≠ 期待 {:?}", e.vendor));
            }
            if let Some(m) = &e.model {
                let got = o
                    .router
                    .as_ref()
                    .and_then(|r| r.model.clone())
                    .unwrap_or_default();
                if crate::model::norm_model(&got) != crate::model::norm_model(m) {
                    why.push(format!("機種 {got:?} ≠ 期待 {m}"));
                }
            }
            let conf = o.router.as_ref().map(|r| r.confidence).unwrap_or(0);
            if conf < e.min_confidence {
                why.push(format!("確からしさ {conf} < {}", e.min_confidence));
            }
            if o.line.kind != e.line {
                why.push(format!("回線 {} ≠ 期待 {}", o.line.kind, e.line));
            }
            if o.line.double_router != e.double_router {
                why.push(format!(
                    "二重ルータ {} ≠ 期待 {}",
                    o.line.double_router, e.double_router
                ));
            }
            if o.report.level != e.advisory {
                why.push(format!(
                    "脆弱性 {} ≠ 期待 {}（{}）",
                    o.report.level,
                    e.advisory,
                    o.report
                        .findings
                        .first()
                        .map(|x| x.id.as_str())
                        .unwrap_or("-")
                ));
            }
            if !why.is_empty() {
                fails.push(format!(
                    "{} ({} {}): {}",
                    f.id,
                    f.model,
                    f.year,
                    why.join(" / ")
                ));
            }
            if let Some(g) = &e.gap {
                gaps.push(format!("{}: {g}", f.id));
            }
        }
        println!(
            "模擬ルータ {} 場面。未対応として記録している点 {} 件:",
            fx.len(),
            gaps.len()
        );
        for g in &gaps {
            println!("  - {g}");
        }
        assert!(
            fails.is_empty(),
            "期待と違う場面 {} 件:\n{}",
            fails.len(),
            fails.join("\n")
        );
    }

    /// メーカー対応表のどのメーカーにも、少なくとも1場面ある
    #[test]
    fn every_vendor_has_fixtures() {
        let fx = load_fixtures(&fixtures_dir()).unwrap();
        let missing: Vec<String> = crate::catalog::vendors()
            .into_iter()
            .filter(|v| {
                !fx.iter()
                    .any(|f| f.vendor.as_deref() == Some(v.id.as_str()))
            })
            .map(|v| v.id)
            .collect();
        assert!(missing.is_empty(), "模擬ルータの無いメーカー: {missing:?}");
    }

    #[test]
    fn mock_wifi_connect_checks_key() {
        let fx = load_fixtures(&fixtures_dir()).unwrap();
        let f = fx
            .iter()
            .find(|f| f.wifi.networks.iter().any(|n| n.key.is_some()))
            .expect("鍵つきの場面が無い");
        let st = state(f, ip_of(0));
        let n = f.wifi.networks.iter().find(|n| n.key.is_some()).unwrap();
        let req = |pw: &str, m: &str| ConnectReq {
            ssid: n.ssid.clone(),
            bssid: String::new(),
            method: m.into(),
            password: pw.into(),
        };
        assert_eq!(
            connect_status(&st, &req(n.key.as_deref().unwrap(), "password")),
            "Success"
        );
        assert_eq!(
            connect_status(&st, &req("wrong-password", "password")),
            "InvalidCredential"
        );
        assert_eq!(
            connect_status(&st, &req("", "wps")),
            if n.wps { "Success" } else { "Timeout" }
        );
    }

    /// シミュレータを起動して、本物のソケット越しにアプリの探索を通す
    /// （cargo test simulator -- --ignored --nocapture）
    #[test]
    #[ignore]
    fn simulator_end_to_end() {
        let fx = load_fixtures(&fixtures_dir()).unwrap();
        let cases: Vec<Fixture> = fx.clone();
        std::thread::spawn(move || run_simulator(fx));
        std::thread::sleep(Duration::from_secs(2));
        std::env::set_var("ROUTER_SETUP_MOCK", "1");
        let mut miss = vec![];
        let (mut n_http, mut n_upnp) = (0, 0);
        for (i, f) in cases.iter().enumerate() {
            client_select(&f.id).unwrap();
            let d = discovery::diagnose();
            let want = evaluate(f, ip_of(i));
            let got_v = d.router.as_ref().and_then(|r| r.vendor.clone());
            let want_v = want.router.as_ref().and_then(|r| r.vendor.clone());
            let got_m = d.router.as_ref().and_then(|r| r.model.clone());
            let want_m = want.router.as_ref().and_then(|r| r.model.clone());
            if got_v != want_v
                || got_m != want_m
                || d.line.kind != want.line.kind
                || d.line.double_router != want.line.double_router
            {
                miss.push(format!(
                    "{}: ソケット越し {:?}/{:?}/{} ≠ 直接 {:?}/{:?}/{}",
                    f.id, got_v, got_m, d.line.kind, want_v, want_m, want.line.kind
                ));
            }
            if let Some(r) = &d.router {
                n_http += r.http.len();
                n_upnp += r.upnp.is_some() as usize;
            }
        }
        println!("場面 {} / HTTP 応答 {n_http} / UPnP {n_upnp}", cases.len());
        let w = crate::wifi::scan();
        assert!(w.error.is_none(), "{:?}", w.error);
        let u = crate::advisory::update();
        assert!(u.ok, "{}", u.message);
        assert!(miss.is_empty(), "{}", miss.join("\n"));
    }
}

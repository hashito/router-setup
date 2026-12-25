//! パソコン側の操作（管理者権限は要らないものだけ）
//! ルータの設定はこのアプリからは変えない（管理画面を開いて案内するまで）。
use crate::win::cmd;
use serde::Serialize;

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct ActionResult {
    pub ok: bool,
    pub message: String,
    /// モックモードで、実行するはずだった処理
    pub plan: Option<String>,
}

/// IP アドレスを取り直す（ルータを替えた・つなぎ直したあとに）
pub fn renew_ip(adapter: &str) -> ActionResult {
    let name = adapter.trim();
    if name.is_empty() || name.len() > 256 || name.contains(['"', '\n', '\r']) {
        return ActionResult { message: "アダプタ名が正しくありません".into(), ..Default::default() };
    }
    let plan = format!("ipconfig /release \"{name}\"\nipconfig /renew \"{name}\"");
    if crate::mock::enabled() {
        return ActionResult { ok: true, message: "モックモードなので実行していません".into(), plan: Some(plan) };
    }
    let run = |op: &str| cmd("ipconfig.exe").args([op, name]).output();
    let _ = run("/release");
    match run("/renew") {
        Ok(o) if o.status.success() => ActionResult { ok: true, message: "IP アドレスを取り直しました".into(), plan: None },
        Ok(_) => ActionResult { message: "取り直せませんでした（ルータの電源やケーブルを確かめてください）".into(), ..Default::default() },
        Err(e) => ActionResult { message: format!("起動できません: {e}"), ..Default::default() },
    }
}

/// Windows の設定画面を開く（決まったものだけ）
pub fn settings_uri(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "location" => "ms-settings:privacy-location",
        "wifi" => "ms-settings:network-wifi",
        "network" => "ms-settings:network-status",
        "wifi-list" => "ms-availablenetworks:",
        _ => return None,
    })
}

pub fn open_settings(kind: &str) -> Result<(), String> {
    let uri = settings_uri(kind).ok_or("開けない設定です")?;
    cmd("explorer.exe").arg(uri).spawn().map(|_| ()).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_bad_adapter_names() {
        assert!(!renew_ip("").ok);
        assert!(!renew_ip("a\" & calc").ok);
        assert_eq!(settings_uri("location"), Some("ms-settings:privacy-location"));
        assert_eq!(settings_uri("../x"), None);
    }
}

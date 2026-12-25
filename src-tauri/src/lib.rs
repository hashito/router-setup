pub mod advisory;
pub mod catalog;
pub mod discovery;
pub mod line;
pub mod mock;
pub mod model;
pub mod net;
pub mod setup;
pub mod wifi;
pub mod win;

use std::net::Ipv4Addr;

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|e| e.to_string())
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct AppInfo {
    mock: bool,
    version: &'static str,
}

#[tauri::command]
fn app_info() -> AppInfo {
    AppInfo { mock: mock::enabled(), version: env!("CARGO_PKG_VERSION") }
}

#[tauri::command]
async fn diagnose() -> Result<discovery::Diagnosis, String> {
    blocking(discovery::diagnose).await
}

/// IP を手で入れて調べる（LAN 内のプライベート IP だけ）
#[tauri::command]
async fn probe_ip(ip: String) -> Result<model::Router, String> {
    let ip: Ipv4Addr = ip.trim().parse().map_err(|_| "IP アドレスの形が正しくありません（例: 192.168.1.1）".to_string())?;
    if !model::is_private_v4(&ip.to_string()) {
        return Err("家や会社の中のアドレス（192.168.x.x など）だけ調べられます".into());
    }
    blocking(move || {
        let snap = net::snapshot().unwrap_or_default();
        let mut log = vec![];
        let mut r = discovery::probe_router(ip, &snap, mock::enabled(), &mut log);
        r.add_source("manual");
        r
    })
    .await
}

#[tauri::command]
async fn advisories_check(vendor: Option<String>, model: Option<String>, firmware: Option<String>) -> Result<advisory::Report, String> {
    blocking(move || advisory::check(vendor.as_deref(), model.as_deref(), firmware.as_deref())).await
}

#[tauri::command]
async fn advisories_info() -> Result<advisory::DataInfo, String> {
    blocking(advisory::info).await
}

#[tauri::command]
async fn advisories_update() -> Result<advisory::UpdateResult, String> {
    blocking(advisory::update).await
}

#[tauri::command]
async fn wifi_scan() -> Result<wifi::WifiView, String> {
    blocking(wifi::scan).await
}

#[tauri::command]
async fn wifi_connect(req: wifi::ConnectReq) -> Result<wifi::ConnectResult, String> {
    blocking(move || wifi::connect(req)).await
}

#[tauri::command]
async fn wifi_undo(req: wifi::UndoReq) -> Result<String, String> {
    blocking(move || wifi::undo(req)).await?
}

#[tauri::command]
async fn renew_ip(adapter: String) -> Result<setup::ActionResult, String> {
    blocking(move || setup::renew_ip(&adapter)).await
}

#[tauri::command]
fn vendors() -> Vec<catalog::Vendor> {
    catalog::vendors()
}

/// 対応表に載っているページと、LAN 内の管理画面だけ開く
#[tauri::command]
fn open_link(url: String) -> Result<(), String> {
    if !catalog::allowed_url(&url) {
        return Err("このリンクは開けません".into());
    }
    win::cmd("rundll32.exe")
        .args(["url.dll,FileProtocolHandler", &url])
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn open_settings(kind: String) -> Result<(), String> {
    setup::open_settings(&kind)
}

#[tauri::command]
async fn mock_scenarios() -> Result<Vec<mock::ScenarioItem>, String> {
    if !mock::enabled() {
        return Err("モックモードではありません".into());
    }
    blocking(mock::client_scenarios).await?
}

#[tauri::command]
async fn mock_select(id: String) -> Result<(), String> {
    if !mock::enabled() {
        return Err("モックモードではありません".into());
    }
    blocking(move || mock::client_select(&id)).await?
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            app_info,
            diagnose,
            probe_ip,
            advisories_check,
            advisories_info,
            advisories_update,
            wifi_scan,
            wifi_connect,
            wifi_undo,
            renew_ip,
            vendors,
            open_link,
            open_settings,
            mock_scenarios,
            mock_select
        ])
        .run(tauri::generate_context!())
        .expect("起動に失敗しました");
}

#[cfg(test)]
mod live {
    /// 実ネットワークで診断する（cargo test live_diagnose -- --ignored --nocapture）。読むだけ
    #[test]
    #[ignore]
    fn live_diagnose() {
        let d = crate::discovery::diagnose();
        println!("{:#?}", d.log);
        if let Some(r) = &d.router {
            println!("router {} vendor={:?} model={:?} conf={} ev={:?}", r.ip, r.vendor, r.model, r.confidence, r.evidence);
            println!("http {:?}", r.http);
            println!("upnp {:?}", r.upnp);
            let rep = crate::advisory::check(r.vendor.as_deref(), r.model.as_deref(), None);
            println!("advisory {} {} ({} 件)", rep.level, rep.headline, rep.findings.len());
        }
        println!("line {:?}", d.line);
    }
}

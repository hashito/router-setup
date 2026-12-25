//! 模擬ルータのシミュレータ
//!
//! ```powershell
//! cargo run --manifest-path src-tauri/Cargo.toml --example mock_routers
//! ```
//! 127.0.0.10〜 に fixtures/routers/*.json のルータを並べ、管理画面の HTTP・UPnP に応答する。
fn main() {
    let dir = router_setup_lib::mock::fixtures_dir();
    match router_setup_lib::mock::load_fixtures(&dir) {
        Ok(fx) => router_setup_lib::mock::run_simulator(fx),
        Err(e) => {
            eprintln!("フィクスチャを読めません: {e}");
            std::process::exit(1);
        }
    }
}

//! 安全チェックを 1 機種だけ試す（同梱データで照合した結果を JSON で出す）
//! 使い方: cargo run --example check -- <メーカーID> <機種> [ファームウェアの版]
//! 例:     cargo run --example check -- nec-aterm WX3600HP 1.5.1
//! ストア用スクリーンショットのダミー（src/mock.js）を本物の結果に合わせるときにも使う。
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    if a.len() < 2 {
        eprintln!("使い方: cargo run --example check -- <メーカーID> <機種> [ファームウェアの版]");
        std::process::exit(2);
    }
    let r = router_setup_lib::advisory::check(Some(&a[0]), Some(&a[1]), a.get(2).map(|s| s.as_str()));
    println!("{}", serde_json::to_string_pretty(&r).expect("JSON にできません"));
}

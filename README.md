# ルータかんたん接続（router-setup）

パソコンがつながっているルータを自動で見つけて、メーカー・機種、管理画面への入り方、回線の様子、公表されている脆弱性を案内し、Wi-Fi への接続を手伝う Windows アプリ。
Microsoft Store で公開しています。

## できること（v0.1）

| 区分 | 内容 |
|---|---|
| 見つける | 既定ゲートウェイ → MAC の OUI（IEEE の一覧を同梱）→ 管理画面の応答（80/8888/8000）→ UPnP IGD の名乗り（SSDP はゲートウェイにだけ）→ メーカー専用の名前（aterm.me など）。手がかりを点数にして「推定の確からしさ」を出す |
| 回線 | PPPoE / IPv6 IPoE / DHCP / 未接続 の推定、二重ルータ（UPnP の外側 IP がプライベート・100.64/10）、インターネット（DNS・IPv4・IPv6 別） |
| 安全チェック | 同梱の脆弱性データ（NVD・CISA KEV・メーカーの告知。Ed25519 署名つき）と、推定した機種・利用者が入れたファームウェアの版を**この PC の中で**照合。機種名を外に送らない |
| Wi-Fi | 一覧（帯域・チャンネル・暗号化・メーカー）、パスワードか WPS ボタンで接続、元に戻す。古い暗号化（WEP・WPA・暗号化なし）に注意を出す |
| 管理画面 | 開くボタンと「ラベルのどこを見るか」、はじめての設定の流れ、初期化・設定の保存の場所。**設定はアプリからは変えない** |
| 画面 | かんたんモード（しらべる → つなぐ → ルータ → 安全チェック → インターネット）／詳細設定モード（概要・パソコン・ルータ・Wi-Fi・安全・記録。IP を入れて別の機器も調べられる） |
| 言葉 | 用語辞典（43 語）と、画面の項目の横の ⓘ |

入れていないもの: 管理画面の自動操作（PPPoE ID の書き込みなど）、初期パスワードの一覧・自動試行、QR 読み取り、ファームウェア更新の実行。

## 開発

```powershell
npm install
npm run dev        # 開発起動
npm run build      # src-tauri/target/release/bundle/nsis/ に EXE インストーラ
npm test           # OSS ライセンス一覧が最新か＋画面のテスト（node --test）＋Rust の単体テストと全場面の期待値
npm run test:ui    # 画面のテストだけ（ⓘ と用語辞典のつじつま・表記ルール・パスワードの扱い）
npm run test:sim   # シミュレータとソケット越しに全場面を往復するテスト（約 100 秒）
npm run mock       # 模擬ルータ 49 場面を 127.0.0.10〜 に立てる（Ctrl+C で終了）
npm run dev:mock   # 上のシミュレータ相手にアプリを起動（Wi-Fi 接続などは実行せず、処理を表示するだけ）
npm run licenses   # 依存を変えたら打つ（src/licenses.json を作り直す）
npm run data:oui         # IEEE の OUI 一覧から catalog/oui.json を作り直す
npm run data:advisories  # 脆弱性データを作り直して署名する（秘密鍵が要る。下を参照）
```

### モック（模擬ルータ）
- 定義: `src-tauri/fixtures/routers/*.json`（1 場面ごとに、ルータの HTTP・UPnP の応答、パソコンの状態、Wi-Fi、期待する結果 `expect`）。
- 20 社すべてに 1 場面以上。古い機種・サポート終了・KEV 掲載・二重ルータ・CGNAT・未接続・位置情報の許可なし・DNS だけ壊れている、などのくせも入れている。
- 未対応で分からないものは `expect.gap` に理由を書いて「既知のすき間」として残す（いまは 2 件）。
- 環境変数 `ROUTER_SETUP_MOCK=1` で、アプリはパソコンの状態と Wi-Fi をシミュレータの制御 API（127.0.0.1:8632）から読み、ルータへの問い合わせを 127.0.0.x の模擬ルータに向ける。画面の右上で場面を切り替えられる。
- 80 番は Windows で使えないことがあるので、模擬ルータは 18080（=80）・18888（=8888）・49152（UPnP）・51900（SSDP）で待つ。
- 画面だけならブラウザで `src/index.html` を開くと `src/mock.js` のダミーで動く。

### 構成
- 画面: `src/`（素の HTML/CSS/JS。アイコンは `src/icons.js` の SVG、用語辞典は `src/glossary.js`）。
- 本体: `src-tauri/src/`（`net.rs` パソコンの状態、`discovery/` ルータの応答、`catalog.rs` メーカー・機種の推定、`line.rs` 回線、`advisory.rs` 安全チェック、`wifi.rs`、`setup.rs`、`mock.rs` シミュレータ）。
- 対応表: `src-tauri/catalog/vendors.json`（20 社）。調査資料は [docs/research/](docs/research/)。

### 画面の言葉・用語辞典・ⓘ
- 画面の言葉は `src/glossary.js` の冒頭の表記ルールに合わせる（「ルータ」「管理画面」「パスワード（暗号化キー）」、脆弱性は言い切らない）。
- 新しい言葉を足したら、辞典に項目を足し、画面の横に `ib('項目ID')` で ⓘ を置く。Rust 側から画面に用語を渡すときは `line.rs` の `terms` に id を入れる。どれも `npm run test:ui` が辞典にあるか確かめる。
- この部品（`glossary.js` の形・`ib()`・重ねて開く辞典画面）は printer-setup にも移せる形にしてある。

### パスワード・鍵の扱い
- Wi-Fi のパスワードは画面の状態に持たず、送ったら入力欄を空にする。Rust には標準入力で渡し、使い終わったら `zeroize`。ログ・結果・モックの表示では伏せ字（長さだけ出す）。保存は Windows の Wi-Fi プロファイル（Windows が暗号化）。
- 管理画面のパスワード・プロバイダの ID はアプリでは扱わない。

### 脆弱性データの署名と配布
- 詳しくは [docs/research/advisories.md](docs/research/advisories.md)。
- 秘密鍵は**リポジトリの外**（既定 `%USERPROFILE%\.config\router-setup\advisory-signing-key.pem`、`ADVISORY_SIGNING_KEY` で変更）。コミットしない。公開鍵は `src-tauri/catalog/advisory-pubkey.txt` でアプリに埋め込む。
- 「新しいデータに更新」は infostock のルータ脆弱性フィード（`https://infostock.autoarticles.net/api/router-vuln/models.json`、NVD・CISA KEV を毎日収集）を HTTPS で取り、同梱データに足して使う（2026-11-27 に決定）。署名はないので、形・大きさ・CVE 番号の形を確かめ、同梱データ（署名つき）と同じ CVE は同梱側を使う。

### ライセンス・提供元
- 提供元: 株式会社ハシトシステム。利用規約・プライバシーポリシーは hashitosystem.com。
- 同梱 OSS の一覧は `scripts/gen-licenses.mjs` が `cargo metadata` から作る。アプリのフッター →「オープンソース ライセンス」で見られる。同梱データ（IEEE OUI・NVD・CISA KEV）の表記もそこに出す。
- サイレントインストール: NSIS の `/S`。

### Microsoft Store（MSIX）
- printer-setup に合わせて MSIX（runFullTrust）で出す予定。ID は `store/msix.json`（2026-11-24 に Partner Center で「ルータかんたん接続」を予約。Store ID 9NQLKMVJQG29、Identity は hashito.503194F3B95E）。予約は 3 か月以内に提出しないと無効になる。
- `npm run build` のあと `npm run build:msix` → `src-tauri/target/msix/RouterSetup_<版>_x64.msix`（署名なし。Store が署名し直す）。この PC で試すだけなら `npm run build:msix -- -LocalTest`。
- この PC で試す: 開発者モードをオンにして `Add-AppxPackage -Register src-tauri\target\msix\layout-localtest\AppxManifest.xml`。外すときは `Get-AppxPackage HashitoSystem.RouterSetup.LocalTest | Remove-AppxPackage`。
- マニフェスト（`store/msix/AppxManifest.template.xml`）で `wiFiControl` と `location` を宣言している。Wi-Fi の一覧（Windows.Devices.WiFi）は Windows 11 24H2 から位置情報の同意と連動し、パッケージ アプリはアプリ単位の許可になる。2026-11-23 にこの PC で登録したところ、「位置情報」の許可一覧にこのアプリが「確認する（Prompt）」で載った。パッケージの中で動かした WinRT の RequestAccessAsync は Allowed を返した（この PC は位置情報オン・Wi-Fi アダプタは無効）。
- スクリーンショット: `npm run screenshots` → `store/screenshots/`（1366x768・7 枚）。画面は `src/mock.js` のダミーで、安全チェックの結果は同梱データでの本物の照合結果（`cargo run --example check -- nec-aterm WX3600HP`）を貼ったもの。

## オープンソースとして

ルータかんたん接続は [MIT ライセンス](LICENSE)のオープンソース ソフトウェアです。著作権は株式会社ハシトシステムにあります。

- 入手: [Microsoft Store](https://apps.microsoft.com/detail/9NQLKMVJQG29)（無料・自動で更新）か、[GitHub の Releases](https://github.com/hashito/router-setup/releases/latest) の ZIP。ZIP は展開して `router-setup.exe` を起動します（インストール不要・自動更新なし）
- 不具合の報告・要望は GitHub の Issues へ。直してくれる場合は Pull Request を歓迎します（大きな変更は先に Issue で相談してください）
- セキュリティの問題は Issues に書かず、GitHub の「Security」→「Report a vulnerability」から知らせてください
- MIT ライセンスが許すのはコードの利用です。アプリの名前とアイコンは、改変版を配るときは別のものに変えてください
- 無保証です。文中の他社の製品名・会社名は各社の商標で、このアプリは各社とは関係がありません

English: This app is open source under the MIT License. Issues and pull requests are welcome in Japanese or English.

# 脆弱性データ（advisories.json）の出どころと決まり

- 調査日: 2026-11-23
- 情報の断面: NVD API 2.0（2026-11-23 取得）、CISA KEV（2026-11-23 取得）、Aterm の告知（2025-01-15・2026-03-26 掲載分）
- 次回見直し: 2027-02-23（3 か月。アプリは 120 日より古いデータに「情報が古いかも」と出す）

## 1. 集める先

| 出どころ | 何に使うか | 取り方 | 確度 |
|---|---|---|---|
| NVD API 2.0 `cves/2.0` | CVE・概要・CVSS・影響する機種とファームウェアの範囲（CPE configurations）| メーカーごとに `virtualMatchString=cpe:2.3:h:<vendor>` と `cpe:2.3:o:<vendor>`、国内メーカーは `keywordSearch` も。鍵なしは 30 秒 5 回までなので 6.5 秒ずつ空ける | 確認 |
| CISA KEV（JSON） | 実際に悪用が確認された CVE に `kev` の印。notes に end-of-life とあれば `eol` も | `known_exploited_vulnerabilities.json` を丸ごと | 確認 |
| `catalog/advisories-manual.json` | メーカーの告知を人が読んで書いたもの（修正版・修正なし・自動更新・JVN へのリンク）と、メーカー単位のサポート終了 | 手で書く。出典 URL と確認日を必ず入れる | 確認（各告知本文） |
| JVN（MyJVN API） | 国内メーカーの日本語の情報 | **この PC から `jvndb.jvn.jp/myjvn` が 404** だったので、作成スクリプトでは使っていない。JVN 由来の CVE は NVD に入るので取りこぼしは小さい。日本語のページへのリンクは手書きデータに入れる | 未確認（API が使えなかった） |

2026-11-23 の作成結果: 4,434 件（KEV 46 件）、メーカー単位のサポート終了 1 件（Apple AirMac）。
内訳: D-Link 1,765 / NETGEAR 1,278 / TP-Link 536 / Linksys 303 / ASUS 227 / ELECOM 76 / BUFFALO 69 / Aterm 62 / Synology 40 / I-O DATA 36 / corega 16 / PLANEX 14 / YAMAHA 9 / FRITZ! 3。

## 2. 作り方と署名

```powershell
npm run data:advisories                 # 集めて作り直す（NVD の制限で数分）
npm run data:advisories -- --sign-only  # advisories.json は変えず、署名だけ打ち直す
```

- 署名は Ed25519。秘密鍵は**リポジトリの外**（既定 `%USERPROFILE%\.config\router-setup\advisory-signing-key.pem`、環境変数 `ADVISORY_SIGNING_KEY` で変えられる）。コミットしない。
- 公開鍵は `src-tauri/catalog/advisory-pubkey.txt`（16 進）。アプリに埋め込み、同梱分も更新分も `verify_strict` で確かめてから使う。鍵を替えるとアプリの更新が要る。
- 鍵をなくしたら: 新しい鍵で作り直し、アプリの新しい版を出す（古い版は同梱データのまま動く）。

## 3. 配り方（更新）

- アプリには作った時点のデータを同梱する（オフラインでも使える）。
- 「新しいデータに更新」で `UPDATE_URL`（`advisory.rs`。infostock のルータ脆弱性フィード `https://infostock.autoarticles.net/api/router-vuln/models.json`。2026-11-27 に決定）を取り、`%LOCALAPPDATA%\jp.hashito.routersetup\router-vuln-models.json` に置く。照合には「同梱データ（署名つき）＋フィード」を使い、同じメーカー・同じ CVE は同梱側を優先する。
- フィードには署名がない。HTTPS・固定の URL・転送を受けない・16 MB まで・`feed` が `router-vuln`・CVE 番号の形を確かめ、アプリの対応メーカー（`vendor_key`）だけ取り込む。リンクは NVD の URL をアプリ側で組み立てる（フィードの URL は開かない）。
- フィードは直近 90 日の CVE と KEV のルータ分。日本のメーカーの告知（JVN）は同梱データ側にある。
- データは丸ごと取る。**機種名を外に送らない**（問い合わせ型の API は使わない）。
- データだけで、実行ファイルは落とさない（Store の方針 10.2.2 に当たらない）。

## 4. 照合の決まり（`advisory.rs`）

| 結果 | 条件 | 画面の言い方 |
|---|---|---|
| `kev` | 当てはまる項目に KEV の印 | 赤「悪用が確認されている脆弱性があります」 |
| `eol` | 修正なし（noFix）・サポート終了の項目、またはメーカー単位のサポート終了 | 赤「修正が出ない」 |
| `update` | 修正版が分かっていて、いまの版がそれより古い（または版が分からない） | 黄「更新で直る」 |
| `check` | 当てはまるが、修正版がデータに無い | 黄「確かめて」 |
| `none` | 当てはまる項目が無い | 緑「見つからない」＋「安全という意味ではありません」 |
| `no-model` / `no-vendor` | 機種／メーカーが分からない | 灰。メーカー全体の件数だけ出し、機種を入れるよう案内 |

- 機種名は大文字・英数字だけにそろえて比べる（`WSR-1800AX4S series` → `WSR1800AX4S`）。
- 版の比べ方は数字の並びで比べる。比べられない（文字が混ざる等）ときは「当てはまるかは未確定」として残す。
- 「安全です」「危険です」とは書かない（tests/ui.test.mjs で確かめている）。

## 5. 既知のすき間

- BUFFALO のサポート終了機種の一覧は、まだデータに入れていない（模擬ルータ `buffalo-whr-g301n` の `expect.gap`）。
- CPE が付く前の新しい CVE は、説明文から型番を拾うので取りこぼしがある。
- 貸し出し機（NTT・au・ソフトバンク・NURO）は NVD にほとんど載らない。回線業者の告知は未収集。

## 出典
- NVD API: https://nvd.nist.gov/developers/vulnerabilities
- CISA KEV: https://www.cisa.gov/known-exploited-vulnerabilities-catalog
- Aterm 注意喚起: https://aterm.jp/support/tech/2025/0115.html ・ https://aterm.jp/support/tech/2026/0326-2.html
- MyJVN API: https://jvndb.jvn.jp/apis/

# 実装したプロトコルとモックの対応

- 調査日: 2026-11-23
- 情報の断面: UPnP IGD 1.0 / 2.0 仕様、MS Learn（Windows.Devices.WiFi・Wi-Fi と位置情報）2026-11
- 次回見直し: 2027-05-23

すべて**読むだけ**の問い合わせ。ルータの設定を変える命令（UPnP の AddPortMapping など）は送らない。

| 何を | どうやって（本物） | モック（`ROUTER_SETUP_MOCK=1`） | 実装 |
|---|---|---|---|
| アダプタ・ゲートウェイ・DNS・IPv6 | PowerShell `Get-NetIPConfiguration` / `Get-NetRoute` / `Get-DnsClientServerAddress` / `Get-NetAdapter` | 制御 API `/state` のスナップショット | `net.rs` |
| ゲートウェイの MAC | `Get-NetNeighbor`（ARP 表） | 場面の `router.mac` | `net.rs` |
| メーカー（OUI） | IEEE MA-L の CSV から作った `catalog/oui.json`（2,443 件、対応表のメーカーだけ）。語の頭で一致させる（elecom が telecom に当たらないように）。ローカル管理の MAC（2 ビット目が 1）は見ない | 同じ | `catalog.rs`・`scripts/build-oui.mjs` |
| 管理画面の応答 | TCP 80 / 8888 / 8000 に `GET /`（1.5 秒で打ち切り）。`WWW-Authenticate realm`・`<title>`・`Server`・`Location` を読む。chunked も読む | 127.0.0.x の 18080（=80）・18888（=8888） | `discovery/http.rs` |
| UPnP の名乗り | SSDP `M-SEARCH`（`urn:schemas-upnp-org:device:InternetGatewayDevice:1`）を**ゲートウェイにだけ**ユニキャストで送る。返事の `LOCATION` から説明 XML（manufacturer・modelName・modelNumber・friendlyName）を読む。返事はゲートウェイの IP からのものだけ受ける | SSDP は 51900、説明 XML と SOAP は 49152 | `discovery/upnp.rs` |
| WAN 側の様子 | IGD の SOAP `GetExternalIPAddress`・`GetStatusInfo`（WANPPPConnection を優先） | 同じ（模擬ルータが答える） | `discovery/upnp.rs` |
| メーカー専用の名前 | `aterm.me`・`tplinkwifi.net`・`router.asus.com`・`routerlogin.net`・`ntt.setup` などを DNS で引き、ゲートウェイの IP を指すか | 場面の `router.hostnames` | `discovery/mod.rs` |
| インターネット | `www.msftconnecttest.com/connecttest.txt` を IPv4・IPv6 別に（Windows と同じ確認先）、DNS は名前解決だけ | 場面の `pc.internet4/6`・`pc.dns` | `discovery/mod.rs` |
| Wi-Fi の一覧・接続 | PowerShell から WinRT `Windows.Devices.WiFi.WiFiAdapter`（`RequestAccessAsync`・`ScanAsync`・`ConnectAsync`。WPS は `WiFiConnectionMethod.WpsPushButton`）。パスワードは標準入力で渡す | 場面の `wifi.networks`。接続は鍵の一致だけ確かめて、実行するはずだった処理（伏せ字）を返す | `wifi.rs` |
| 元に戻す | `netsh wlan delete profile`（このアプリが作ったものだけ）→ `netsh wlan connect` で前のネットワークへ | 実行せず処理を表示 | `wifi.rs` |
| IP の取り直し | `ipconfig /release` → `/renew`（アダプタ名を指定） | 実行せず処理を表示 | `setup.rs` |

## Windows 11 の位置情報
Windows 11 24H2 から、Wi-Fi の一覧を見るには位置情報の許可が要る。WinRT の `RequestAccessAsync` が `DeniedBySystem` / `DeniedByUser` を返したら `locationDenied` として画面で案内する（`ms-settings:privacy-location` を開く）。許可が無くてもルータの診断・安全チェックは使える。

## モックの場面
- `src-tauri/fixtures/routers/*.json` に 49 場面（国内 16・海外 16・回線業者と業務機 8・くせのある場面 9）。全 20 社に 1 つ以上。
- 1 場面ごとに「ルータの応答」「パソコンの状態」「Wi-Fi」「利用者が入れる版」と、期待する結果 `expect`（メーカー・機種・確からしさの下限・回線・二重ルータ・安全チェックの結果）を書く。
- 分からないことが分かっているものは `expect.gap` に理由を書く（既知のすき間 2 件: `buffalo-whr-g301n` サポート終了一覧が未収集、`mercusys-mr70x` 機種が名乗らない）。

## 出典
- UPnP IGD: https://openconnectivity.org/developer/specifications/upnp-resources/upnp/internet-gateway-device-igd-v-2-0/
- WiFiAdapter: https://learn.microsoft.com/uwp/api/windows.devices.wifi.wifiadapter
- Wi-Fi と位置情報: https://learn.microsoft.com/windows/win32/nativewifi/wi-fi-access-location-changes
- Windows の接続確認（NCSI）: https://learn.microsoft.com/troubleshoot/windows-client/networking/internet-explorer-edge-open-connect-corporate-public-network
- IEEE OUI: https://standards-oui.ieee.org/oui/oui.csv

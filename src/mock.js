// ブラウザで index.html を開いたとき用のダミー（見た目の確認だけ。Tauri の中では使わない）
// 本物に近い動きはシミュレータ（npm run mock ＋ npm run dev:mock）で確かめる
const wait = (ms) => new Promise((r) => setTimeout(r, ms));

const adapter = { name: 'Wi-Fi', description: 'Intel(R) Wi-Fi 6 AX201', kind: 'wifi', up: true, mac: '00:11:22:33:44:55', ipv4: '192.168.10.5', prefix: 24, gateway: '192.168.10.1', dns: ['192.168.10.1'], dhcp: true, dhcpServer: '192.168.10.1', ipv6Global: ['240b:10:2::5'], ipv6Gateway: 'fe80::1' };

const DIAG = {
  snapshot: { adapters: [adapter, { ...adapter, name: 'イーサネット', description: 'Realtek PCIe GbE', kind: 'ethernet', up: false, ipv4: null, gateway: null, dns: [], ipv6Global: [] }], primary: 'Wi-Fi', gatewayMac: '00:3A:9D:12:34:56' },
  router: {
    ip: '192.168.10.1', mac: '00:3A:9D:12:34:56', vendor: 'sample-net', model: 'HR-3000AX', firmware: null, confidence: 95,
    evidence: [['MAC', '00:3A:9D:12:34:56 → サンプルネット'], ['名前', 'router.example がこのルータを指しています'], ['UPnP', '「SampleNet」と名乗っています']],
    sources: ['mac', 'http', 'upnp'],
    http: [{ port: 80, status: 200, server: null, realm: null, title: 'SampleNet', location: null }],
    upnp: { location: 'http://192.168.10.1:49152/desc.xml', server: 'Linux UPnP/1.0', friendlyName: 'SampleNet HR-3000AX', manufacturer: 'SampleNet Co.', modelName: 'HR-3000AX', modelNumber: 'HR-3000AX', modelDescription: 'Wireless Router', wan: 'ip', controlUrl: null, externalIp: '203.0.113.20', connectionStatus: 'Connected' },
    hostnames: ['router.example'], adminUrl: 'http://192.168.10.1/',
  },
  internet: { dns: true, v4: true, v6: true },
  line: { kind: 'ipoe', label: 'IPv6 IPoE（v6 プラスなど）でつながっているようです', summary: 'パソコンに IPv6 のアドレスが付いていて、IPv4 も外まで届いています。', sure: false, doubleRouter: false, ispGateway: false, ipv6: true, next: ['ふだんはこのままで大丈夫です', 'くわしくは管理画面の「接続状態」で確かめられます'], terms: ['ipoe', 'ipv4-over-ipv6', 'ipv6'] },
  log: ['（ブラウザ用のダミー）'],
  mock: true,
};

const WIFI = {
  available: true, locationDenied: false, connected: { ssid: 'samplenet-5a1b2c-g', profile: 'samplenet-5a1b2c-g' }, error: null,
  networks: [
    { ssid: 'samplenet-5a1b2c-a', bssid: '00:3a:9d:12:34:58', bars: 4, rssi: -42, band: '5GHz', channel: 36, security: 'WPA2/WPA3', level: 'wpa3', vendor: 'sample-net', count: 1, connected: false },
    { ssid: 'samplenet-5a1b2c-g', bssid: '00:3a:9d:12:34:57', bars: 3, rssi: -55, band: '2.4GHz', channel: 6, security: 'WPA2', level: 'wpa2', vendor: 'sample-net', count: 1, connected: true },
    { ssid: 'Buffalo-G-OLD1', bssid: '10:6f:3f:00:00:01', bars: 2, rssi: -70, band: '2.4GHz', channel: 11, security: 'WEP', level: 'wep', vendor: 'buffalo', count: 1, connected: false },
    { ssid: 'FreeWiFi', bssid: '02:00:00:00:00:01', bars: 1, rssi: -82, band: '2.4GHz', channel: 1, security: '暗号化なし', level: 'open', vendor: null, count: 1, connected: false },
  ],
};

const VENDORS = [{"id":"buffalo","name":"BUFFALO","nameJa":"バッファロー","kind":"retail","ouiOrgs":["buffalo"],"match":{"upnp":["buffalo","airstation"],"http":["airstation","buffalo"],"hostnames":[]},"admin":{"urls":["http://192.168.11.1/"],"user":"admin","password":"本体のラベル（または付属のセットアップカード）にある「パスワード」。ルータごとにちがいます","oldPassword":"古い機種は「root」で入るものや、初期パスワードが共通のものがあります。初期のままなら変えましょう","firstSetup":["ONU（光回線の機器）とルータの INTERNET 端子をつなぐ","ルータの電源を入れて、ランプが落ち着くまで 2〜3 分待つ","パソコンやスマホをルータの Wi-Fi につなぐ（SSID と暗号化キーはラベル）","管理画面を開くと「インターネット@スタート」が回線の種類を自動で調べる","PPPoE と言われたら、プロバイダの書類の ID とパスワードを入れる"],"easyWifi":"AOSS / WPS ボタン","reset":"本体の RESET ボタンを、ランプが点滅するまで（約 3 秒）押し続ける","backup":"管理画面の「詳細設定 → 管理 → 設定管理/再起動 → 設定ファイルの保存」"},"support":{"name":"サポート","url":"https://www.buffalo.jp/support/"}},{"id":"nec-aterm","name":"NEC Aterm","nameJa":"NEC（Aterm）","kind":"retail","ouiOrgs":["nec platforms","nec accesstechnica","nec corporation"],"match":{"upnp":["aterm","nec platforms","nec accesstechnica"],"http":["aterm"],"hostnames":["aterm.me"]},"admin":{"urls":["http://aterm.me/","http://192.168.10.1/"],"user":"admin","password":"本体のラベル（またはセットアップカード）にある「Web PW」。ルータごとにちがいます","oldPassword":"古い機種は、はじめて管理画面を開いたときに自分でパスワードを決める方式です","firstSetup":["ONU とルータの WAN 端子をつなぐ","ルータ背面の切り替えスイッチが「RT」（ルータ）になっているか見る","電源を入れて 2〜3 分待つ","パソコンやスマホをルータの Wi-Fi につなぐ（ラベルのネットワーク名と暗号化キー）","管理画面の「かんたん設定」が回線（PPPoE / IPv6 IPoE など）を自動で調べる"],"easyWifi":"らくらく無線スタート（WPS）","reset":"電源を入れたまま RESET スイッチを、POWER ランプが赤く点滅するまで押し続ける","backup":"管理画面の「メンテナンス → 設定値の保存＆復元」"},"support":{"name":"サポート（AtermStation）","url":"https://www.aterm.jp/support/"}},{"id":"sample-net","name":"SampleNet","nameJa":"サンプルネット（架空）","kind":"retail","ouiOrgs":["sample net"],"match":{"upnp":["samplenet"],"http":["samplenet"],"hostnames":["router.example"]},"admin":{"urls":["http://192.168.10.1/"],"user":"admin","password":"本体のラベルにある管理パスワード。ルータごとにちがいます","oldPassword":null,"firstSetup":["ONU とルータの WAN 端子をつなぐ","ルータ背面の切り替えスイッチが「RT」（ルータ）になっているか見る","電源を入れて 2〜3 分待つ","パソコンやスマホをルータの Wi-Fi につなぐ（ラベルのネットワーク名と暗号化キー）","管理画面の「かんたん設定」が回線（PPPoE / IPv6 IPoE など）を自動で調べる"],"easyWifi":"WPS ボタン","reset":"電源を入れたまま RESET ボタンを 10 秒ほど押し続ける","backup":"管理画面の「メンテナンス → 設定の保存」"},"support":{"name":"サポート（例）","url":"https://example.com/support/"}}];

const REPORT = {"level":"update","headline":"ファームウェアを更新すると直る脆弱性があります","message":"公表されている脆弱性は、新しいファームウェアで直っています。管理画面でいまの版を見て、古ければ更新しましょう。 ファームウェアの版を入れると、当てはまるものだけに絞れます。","vendor":"sample-net","model":"HR-3000AX","firmware":null,"findings":[{"id":"sample-2099-01","level":"update","status":"unknown","title":"LAN 側からの不正アクセスの脆弱性","detail":"","severity":"high","kev":false,"eol":false,"noFix":false,"fixed":"1.5.3","auto":true,"cves":["CVE-2099-0101","CVE-2099-0102"],"url":"https://example.com/support/security/","jvn":null,"source":"サンプルネット（架空の例）","published":"2026-03-26"},{"id":"sample-2099-02","level":"update","status":"unknown","title":"LAN 側からの不正アクセスの脆弱性","detail":"","severity":"high","kev":false,"eol":false,"noFix":false,"fixed":"1.5.3","auto":true,"cves":["CVE-2099-0201"],"url":"https://example.com/support/security/","jvn":null,"source":"サンプルネット（架空の例）","published":"2025-01-15"},{"id":"CVE-2099-0301","level":"check","status":"unknown","title":"緊急度が高い脆弱性（CVE-2099-0301）","detail":"SampleNet HR-3000AX Ver.1.5.3 and earlier may allow an attacker on the LAN to run commands (fictional example).","severity":"high","kev":false,"eol":false,"noFix":false,"fixed":null,"auto":false,"cves":["CVE-2099-0301"],"url":"https://example.com/support/security/","jvn":null,"source":"NVD","published":"2025-01-15"}],"fixedCount":0,"vendorCount":62,"vendorEol":null,"data":{"generated":"2026-11-23","origin":"bundled","count":4434,"stale":false,"sources":["NVD API 2.0","CISA Known Exploited Vulnerabilities","メーカーの告知（advisories-manual.json）"]}};

const REPORT_FIXED = {"level":"check","headline":"この機種について公表された脆弱性があります","message":"どの版で直ったかがデータに無いものです。メーカーのサポートページで、最新のファームウェアになっているか確かめましょう。","vendor":"sample-net","model":"HR-3000AX","firmware":"1.5.3","findings":[{"id":"CVE-2099-0301","level":"check","status":"unknown","title":"緊急度が高い脆弱性（CVE-2099-0301）","detail":"SampleNet HR-3000AX Ver.1.5.3 and earlier may allow an attacker on the LAN to run commands (fictional example).","severity":"high","kev":false,"eol":false,"noFix":false,"fixed":null,"auto":false,"cves":["CVE-2099-0301"],"url":"https://example.com/support/security/","jvn":null,"source":"NVD","published":"2025-01-15"}],"fixedCount":2,"vendorCount":62,"vendorEol":null,"data":{"generated":"2026-11-23","origin":"bundled","count":4434,"stale":false,"sources":["NVD API 2.0","CISA Known Exploited Vulnerabilities","メーカーの告知（advisories-manual.json）"]}};

const DATA = { generated: '2026-11-23', origin: 'bundled', count: 4434, stale: false, sources: ['NVD', 'CISA KEV', 'メーカーの告知'] };

const handlers = {
  app_info: () => ({ mock: !location.search.includes('shot'), version: '0.1.1' }),
  vendors: () => VENDORS,
  diagnose: async () => (await wait(800), DIAG),
  wifi_scan: async () => (await wait(400), WIFI),
  wifi_connect: async ({ req }) => (await wait(900), { ok: true, status: 'Success', message: 'つながりました', ssid: req.ssid, previous: 'samplenet-5a1b2c-g', created: req.ssid, plan: `Wi-Fi「${req.ssid}」に ${req.method === 'wps' ? 'WPS' : `パスワード（${'•'.repeat(req.password.length)}・${req.password.length} 文字）`} でつなぐ` }),
  wifi_undo: async () => 'プロファイルを消して、前のネットワークにつなぎ直します（ダミー）',
  // 本物の照合結果（架空の機種。形は cargo run --example check -- nec-aterm HR-3000AX / … 1.5.3 の出力、2026-11-23 のデータ）
  advisories_check: async ({ firmware }) => (await wait(300), firmware ? REPORT_FIXED : REPORT),
  advisories_info: () => DATA,
  advisories_update: async () => (await wait(600), { ok: true, updated: false, message: 'いまのデータが最新です（ダミー）', info: DATA }),
  renew_ip: async ({ adapter: a }) => ({ ok: true, message: '取り直しました（ダミー）', plan: `ipconfig /release "${a}"\nipconfig /renew "${a}"` }),
  probe_ip: async ({ ip }) => ({ ...DIAG.router, ip, sources: ['manual'] }),
  open_link: () => null,
  open_settings: () => null,
  mock_scenarios: () => [{ id: 'dummy', model: 'HR-3000AX', vendor: 'sample-net', note: null, ip: '192.168.10.1', current: true }],
  mock_select: () => null,
};

export async function invoke(cmd, args = {}) {
  const h = handlers[cmd];
  if (!h) throw new Error(`ダミーに ${cmd} がありません`);
  return h(args);
}

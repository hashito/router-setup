import { icon, routerArt } from './icons.js';
import { GLOSSARY, CATS, LINE_HELP } from './glossary.js';

// Tauri の中なら本物、ブラウザで開いたときは見た目確認用のダミー
const invoke = window.__TAURI__?.core?.invoke ?? (await import('./mock.js')).invoke;

const $ = (s) => document.querySelector(s);
const esc = (s) => String(s ?? '').replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));

const STEPS = ['しらべる', 'つなぐ', 'ルータ', '安全チェック', 'インターネット'];
const TABS = [
  ['summary', '概要', 'wand'],
  ['pc', 'パソコン', 'pc'],
  ['router', 'ルータ', 'router'],
  ['wifi', 'Wi-Fi', 'wifi'],
  ['safety', '安全', 'shield'],
  ['log', '記録', 'page'],
];
// 安全チェックの結果 → 見た目
const LEVEL = {
  kev: { cls: 'ng', icon: 'shieldAlert', tag: '悪用が確認', help: 'kev' },
  eol: { cls: 'ng', icon: 'shieldAlert', tag: '修正が出ない', help: 'eol' },
  update: { cls: 'warn', icon: 'shieldAlert', tag: '更新で直る', help: 'firmware' },
  check: { cls: 'warn', icon: 'shield', tag: '確かめて', help: 'vulnerability' },
  none: { cls: 'ok', icon: 'shieldCheck', tag: '見つからない', help: 'vulnerability' },
  'no-model': { cls: '', icon: 'shield', tag: '機種が不明', help: 'confidence' },
  'no-vendor': { cls: '', icon: 'shield', tag: 'メーカーが不明', help: 'confidence' },
};
const WIFI_STATUS_HELP = { InvalidCredential: 'encryption-key', Timeout: 'wps', NetworkNotAvailable: 'signal', UnsupportedAuthenticationProtocol: 'wpa' };

const S = {
  mode: 'easy',
  tab: 'summary',
  step: 0,
  app: null,
  diagnosing: false,
  diag: null,
  wifi: null,
  wifiLoading: false,
  wifiSel: null,
  wifiMethod: 'password',
  connecting: false,
  conn: null,
  undoing: false,
  override: null, // { vendor, model }（利用者が直したメーカー・機種）
  editRouter: false,
  firmware: '',
  report: null,
  checking: false,
  dataInfo: null,
  updating: false,
  renewing: false,
  renewPlan: null,
  probe: null,
  probing: false,
  scenarios: [],
  vendors: [],
  help: null,
  lic: null,
  version: '0.1.0',
};

function toast(msg) {
  const t = $('#toast');
  t.textContent = msg;
  t.classList.add('show');
  clearTimeout(toast.h);
  toast.h = setTimeout(() => t.classList.remove('show'), 2800);
}

// 項目の横に置く ⓘ（押すと用語辞典のその項目を開く）
const ib = (id) => (GLOSSARY[id] ? `<button class="ib" data-help="${id}" title="「${esc(GLOSSARY[id].term)}」の説明" aria-label="「${esc(GLOSSARY[id].term)}」の説明">${icon('info', 16)}</button>` : '');
const PUBLISHER = {
  name: '株式会社ハシトシステム',
  nameEn: 'Hashito System Inc.',
  site: 'https://hashitosystem.com/',
  terms: 'https://hashitosystem.com/terms/',
  privacy: 'https://hashitosystem.com/privacy/',
  contact: 'https://hashitosystem.com/contact/',
};

// ---------- 取り出し ----------
const vendorOf = (id) => S.vendors.find((v) => v.id === id);
const router = () => S.diag?.router ?? null;
const vendorId = () => (S.override ? S.override.vendor : router()?.vendor ?? null);
const modelName = () => (S.override ? S.override.model : router()?.model ?? null);
const vendorName = (id = vendorId()) => (id ? vendorOf(id)?.nameJa ?? id : null);
const primary = () => {
  const s = S.diag?.snapshot;
  return s?.adapters?.find((a) => a.name === s.primary) ?? null;
};
const kindLabel = (a) => (a.kind === 'wifi' ? 'Wi-Fi' : a.kind === 'ethernet' ? '有線 LAN' : a.name);
const yesNo = (v) => (v === true ? `<span class="tag ok">${icon('check', 12)}OK</span>` : v === false ? `<span class="tag ng">${icon('x', 12)}届かない</span>` : '<span class="tag">—</span>');
const bars = (n) => `<span class="bars" aria-label="電波 ${n}/4">${[1, 2, 3, 4].map((i) => `<i class="${i <= n ? 'on' : ''}" style="height:${i * 3 + 2}px"></i>`).join('')}</span>`;
const short = (u) => u.replace(/^http:\/\//, '').replace(/\/$/, '');

// ---------- Rust 側を呼ぶ ----------
async function call(cmd, args) {
  try {
    return await invoke(cmd, args);
  } catch (e) {
    toast(String(e));
    throw e;
  }
}

async function runDiagnose() {
  S.diagnosing = true;
  S.report = null;
  S.probe = null;
  render();
  try {
    S.diag = await call('diagnose');
  } catch {
    S.diag = null;
  }
  S.diagnosing = false;
  render();
}

async function loadWifi() {
  S.wifiLoading = true;
  render();
  try {
    S.wifi = await call('wifi_scan');
  } catch {
    S.wifi = null;
  }
  S.wifiLoading = false;
  render();
}

async function connectWifi() {
  const net = S.wifi?.networks?.find((n) => n.ssid === S.wifiSel);
  if (!net || S.connecting) return;
  const pwEl = $('#wifi-pw');
  const method = net.level === 'open' ? 'password' : S.wifiMethod;
  const password = method === 'password' ? pwEl?.value ?? '' : '';
  if (method === 'password' && net.level !== 'open' && (password.length < 8 || password.length > 63)) {
    toast('パスワード（暗号化キー）は 8〜63 文字です');
    return;
  }
  if (pwEl) pwEl.value = ''; // 画面に残さない
  S.connecting = true;
  S.conn = null;
  render();
  try {
    S.conn = await call('wifi_connect', { req: { ssid: net.ssid, bssid: net.bssid, method, password } });
  } catch {
    S.conn = null;
  }
  S.connecting = false;
  render();
  if (S.conn?.ok && !S.app?.mock) {
    await loadWifi();
    await runDiagnose();
  }
}

async function undoWifi() {
  if (!S.conn) return;
  S.undoing = true;
  render();
  try {
    const msg = await call('wifi_undo', { req: { created: S.conn.created ?? null, previous: S.conn.previous ?? null } });
    toast(msg.split('\n')[0]);
    S.conn = { ...S.conn, undone: msg };
  } catch {}
  S.undoing = false;
  render();
  if (!S.app?.mock) {
    await loadWifi();
    await runDiagnose();
  }
}

async function runCheck() {
  S.checking = true;
  render();
  try {
    S.report = await call('advisories_check', { vendor: vendorId(), model: modelName(), firmware: S.firmware.trim() || null });
    S.dataInfo = S.report.data;
  } catch {
    S.report = null;
  }
  S.checking = false;
  render();
}

async function updateData() {
  S.updating = true;
  render();
  try {
    const r = await call('advisories_update');
    S.dataInfo = r.info;
    toast(r.message);
    if (r.updated && S.report) {
      S.updating = false;
      await runCheck();
    }
  } catch {}
  S.updating = false;
  render();
}

async function renewIp() {
  const a = primary();
  if (!a) return;
  S.renewing = true;
  render();
  try {
    const r = await call('renew_ip', { adapter: a.name });
    toast(r.message);
    S.renewPlan = r.plan ?? null;
    if (r.ok && !r.plan) {
      S.renewing = false;
      await runDiagnose();
    }
  } catch {}
  S.renewing = false;
  render();
}

async function probeIp(ip) {
  S.probing = true;
  render();
  try {
    S.probe = await call('probe_ip', { ip });
  } catch {
    S.probe = null;
  }
  S.probing = false;
  render();
}

async function openLink(url) {
  try {
    await invoke('open_link', { url });
  } catch (e) {
    toast(String(e));
  }
}

async function selectScenario(id) {
  try {
    await call('mock_select', { id });
  } catch {
    return;
  }
  S.scenarios = S.scenarios.map((s) => ({ ...s, current: s.id === id }));
  Object.assign(S, { step: 0, diag: null, wifi: null, wifiSel: null, conn: null, override: null, editRouter: false, firmware: '', report: null, renewPlan: null, probe: null });
  toast(`場面を「${S.scenarios.find((s) => s.id === id)?.model ?? id}」に切り替えました`);
  renderHeader();
  if (S.mode === 'detail') await runDiagnose();
  else render();
}

// ---------- 部品 ----------
function routerLabel() {
  const v = vendorName();
  const m = modelName();
  if (v && m) return `${v} ${m}`;
  return v || m || 'メーカー不明のルータ';
}

function adminButton(primaryBtn = true) {
  const r = router();
  if (!r) return '';
  const urls = [];
  if (r.adminUrl) urls.push(r.adminUrl);
  for (const h of r.hostnames || []) urls.push(`http://${h}/`);
  if (!urls.length) return '';
  return `<div class="row"><button class="btn ${primaryBtn ? 'pri' : ''}" data-link="${esc(urls[0])}">${icon('external', 18)}管理画面を開く（${esc(short(urls[0]))}）</button>${ib('admin-page')}
    ${urls.slice(1).map((u) => `<button class="btn small" data-link="${esc(u)}">${esc(short(u))}</button>`).join('')}</div>`;
}

// ラベルのどこを見るか（初期パスワードは載せない・試さない）
function labelGuide(v) {
  if (!v) return `<div class="note">${icon('tag', 20)}<div>管理画面のパスワードは、ルータ本体の横や底のラベルに書いてあることが多いです${ib('admin-password')}。最初に開いたときに自分で決める機種もあります。</div></div>`;
  const a = v.admin || {};
  return `<div class="note">${icon('tag', 20)}<div><b>管理画面に入るとき</b>${ib('admin-password')}<br>
    ${a.user ? `ユーザー名: <code>${esc(a.user)}</code><br>` : ''}パスワード: ${esc(a.password || '本体のラベルを見てください')}
    ${a.oldPassword ? `<div class="sub">${esc(a.oldPassword)}</div>` : ''}</div></div>`;
}

function findingsHtml(r) {
  if (!r.findings.length) return '';
  return `<div class="findings">${r.findings
    .map((f) => {
      const L = LEVEL[f.level] || LEVEL.check;
      const links = [
        f.url ? `<button class="btn small" data-link="${esc(f.url)}">${icon('external', 14)}${f.source === 'manual' ? 'メーカーの告知' : '詳しく'}</button>` : '',
        f.jvn ? `<button class="btn small" data-link="${esc(f.jvn)}">${icon('external', 14)}JVN（日本語）</button>` : '',
        ...f.cves.slice(0, 3).map((c) => `<button class="btn small" data-link="https://nvd.nist.gov/vuln/detail/${esc(c)}">${esc(c)}</button>`),
      ].join('');
      const fix = f.noFix ? '修正は出ていません' : f.fixed ? `${f.fixed} 以降で修正${f.auto ? '（自動更新あり）' : ''}` : '修正された版はデータにありません';
      return `<details class="finding ${L.cls}"><summary><span class="tag ${L.cls}">${esc(L.tag)}</span><b>${esc(f.title)}</b><span class="sub">${esc(f.published)}</span></summary>
        <div class="f-body"><p>${esc(fix)}${f.status === 'unknown' ? '。いまの版が分からないので、当てはまるかは未確定です' : ''}</p>
        ${f.detail ? `<p class="raw">${esc(f.detail)}</p>` : ''}<div class="row">${links}</div></div></details>`;
    })
    .join('')}</div>`;
}

function dataLine(d = S.dataInfo) {
  if (!d) return '';
  const origin = { bundled: 'アプリ同梱', updated: '更新済み', none: 'なし' }[d.origin] ?? d.origin;
  return `<p class="log">脆弱性データ${ib('advisory-data')}: ${esc(d.generated)} 作成（${esc(origin)}・${Number(d.count).toLocaleString()} 件）${d.stale ? ' ・<b class="warn-t">情報が古いかもしれません</b>' : ''}
    <button class="btn link small" id="update-data" ${S.updating ? 'disabled' : ''}>${icon('download', 14)}${S.updating ? '更新しています…' : '新しいデータに更新'}</button></p>`;
}

function reportHtml(r) {
  const L = LEVEL[r.level] || LEVEL.check;
  const eol = r.vendorEol
    ? `<div class="note ng">${icon('alert', 20)}<div><b>${esc(vendorName(r.vendorEol.vendor))} のルータはサポートが終わっています</b>${ib('eol')}<br>${esc(r.vendorEol.note)}
    ${r.vendorEol.url ? `<div class="row"><button class="btn small" data-link="${esc(r.vendorEol.url)}">${icon('external', 14)}メーカーの案内</button></div>` : ''}</div></div>`
    : '';
  return `<div class="note ${L.cls}">${icon(L.icon, 22)}<div><b>${esc(r.headline)}</b>${ib(L.help)}<br>${esc(r.message)}
      ${r.fixedCount ? `<div class="sub">いまの版ではもう直っているもの: ${r.fixedCount} 件</div>` : ''}
      ${r.level === 'no-model' && r.vendorCount ? `<div class="sub">${esc(vendorName(r.vendor))} の機種全体では ${r.vendorCount} 件が公表されています。機種名を入れると絞り込めます。</div>` : ''}</div></div>
    ${eol}${findingsHtml(r)}`;
}

function wifiList(compact = false) {
  const w = S.wifi;
  if (S.wifiLoading) return `<p class="log">Wi-Fi を探しています…</p>`;
  if (!w) return '';
  if (!w.available) return `<div class="note warn">${icon('alert', 20)}<div>このパソコンでは Wi-Fi が使えません${w.error ? `（${esc(w.error)}）` : ''}。LAN ケーブルでつないでください${ib('lan')}。</div></div>`;
  if (w.locationDenied)
    return `<div class="note warn">${icon('alert', 20)}<div><b>Wi-Fi の一覧を見るには、位置情報の許可が必要です</b>${ib('location-permission')}<br>Windows 11 では、アプリが Wi-Fi の一覧を見るのに位置情報の許可が要ります。このアプリが場所を調べたり送ったりすることはありません。
      <div class="row"><button class="btn small" data-settings="location">${icon('gear', 14)}位置情報の設定を開く</button><button class="btn small" id="wifi-rescan">${icon('refresh', 14)}許可したので、もう一度</button><button class="btn small" data-settings="wifi-list">${icon('wifi', 14)}Windows の一覧から選ぶ</button></div></div></div>`;
  if (!w.networks.length) return `<p class="empty">Wi-Fi が見つかりませんでした。ルータの電源と、近くにあるかを確かめてください。</p>`;
  return `<div class="nets">${w.networks
    .map((n) => {
      const weak = ['open', 'wep', 'wpa'].includes(n.level);
      return `<button class="net ${n.ssid === S.wifiSel ? 'sel' : ''}" data-net="${esc(n.ssid)}">
        ${bars(n.bars)}<span class="n-name"><b>${esc(n.ssid)}</b><span class="sub">${esc(n.band)}${compact ? '' : ` ・ ch ${n.channel} ・ ${n.rssi} dBm`}${n.vendor ? ` ・ ${esc(vendorName(n.vendor))}` : ''}${n.count > 1 ? ` ・ ${n.count} 台` : ''}</span></span>
        <span class="tag ${weak ? 'warn' : ''}">${icon(n.level === 'open' ? 'unlock' : 'lock', 12)}${esc(n.security)}</span>${n.connected ? '<span class="tag ok">接続中</span>' : ''}</button>`;
    })
    .join('')}</div>`;
}

function connectForm() {
  const net = S.wifi?.networks?.find((n) => n.ssid === S.wifiSel);
  if (!net) return '';
  if (net.connected) return `<div class="note ok">${icon('checkCircle', 20)}<div>「${esc(net.ssid)}」にはもうつながっています。</div></div>`;
  const weak =
    net.level === 'open'
      ? `<div class="note warn">${icon('alert', 20)}<div>このネットワークは暗号化されていません${ib('wpa')}。通信が周りから見えてしまうことがあります。自分のルータなら、管理画面で WPA2 以上に設定しましょう。</div></div>`
      : ['wep', 'wpa'].includes(net.level)
        ? `<div class="note warn">${icon('alert', 20)}<div>「${esc(net.security)}」は古い暗号化の方式です${ib('wpa')}。ルータの管理画面で WPA2 か WPA3 に変えることをおすすめします。</div></div>`
        : '';
  const easy = vendorOf(net.vendor)?.admin?.easyWifi;
  const pw =
    net.level === 'open'
      ? ''
      : S.wifiMethod === 'password'
        ? `<label class="field"><span>パスワード（暗号化キー）${ib('encryption-key')}</span>
        <span class="pw"><input id="wifi-pw" type="password" autocomplete="off" spellcheck="false" maxlength="63" placeholder="ラベルの「暗号化キー」「KEY」など"><button class="btn small" id="pw-eye" title="表示する" aria-label="パスワードを表示する">${icon('eye', 16)}</button></span>
        <span class="sub">入れたパスワードはこのアプリには保存しません。Windows が Wi-Fi の設定として覚えます。</span></label>`
        : `<div class="note">${icon('button', 20)}<div><b>「つなぐ」を押してから 2 分以内に、ルータの WPS ボタンを押してください</b>${ib('wps')}<br>${esc(easy ? `このメーカーでは「${easy}」と書かれています。` : 'メーカーによって AOSS・らくらくスタートなど名前がちがいます。')}ランプが点滅するまで長押しが必要な機種が多いです。</div></div>`;
  return `<div class="connect"><h2>「${esc(net.ssid)}」につなぐ${ib('ssid')}</h2>${weak}
    ${net.level === 'open' ? '' : `<div class="seg" role="radiogroup" aria-label="つなぎ方"><button class="${S.wifiMethod === 'password' ? 'on' : ''}" data-method="password" role="radio" aria-checked="${S.wifiMethod === 'password'}">${icon('key', 16)}パスワードを入れる</button><button class="${S.wifiMethod === 'wps' ? 'on' : ''}" data-method="wps" role="radio" aria-checked="${S.wifiMethod === 'wps'}">${icon('button', 16)}WPS ボタンでつなぐ</button></div>`}
    ${pw}
    <div class="row"><button class="btn pri" id="wifi-connect" ${S.connecting ? 'disabled' : ''}>${icon('wifi', 18)}${S.connecting ? (S.wifiMethod === 'wps' ? 'WPS ボタンを待っています…' : 'つないでいます…') : 'つなぐ'}</button></div></div>`;
}

const planBox = (plan) => `<details class="plan" open><summary>${icon('page', 14)}モックなので実行していません。実行するはずだった処理${ib('mock')}</summary><pre class="raw">${esc(plan)}</pre></details>`;

function connResultHtml() {
  const c = S.conn;
  if (!c) return '';
  const help = WIFI_STATUS_HELP[c.status];
  const undo =
    c.ok && (c.created || c.previous) && !c.undone
      ? `<button class="btn small" id="wifi-undo" ${S.undoing ? 'disabled' : ''}>${icon('undo', 14)}元に戻す${c.previous ? `（「${esc(c.previous)}」にもどす）` : ''}</button>${ib('undo')}`
      : '';
  return `<div class="note ${c.ok ? 'ok' : 'ng'}">${icon(c.ok ? 'checkCircle' : 'alert', 20)}<div><b>${esc(c.message)}</b>${help ? ib(help) : ''}${undo ? `<div class="row">${undo}</div>` : ''}</div></div>
    ${c.plan ? planBox(c.plan) : ''}${c.undone ? `<pre class="raw">${esc(c.undone)}</pre>` : ''}`;
}

function lineHtml(l, withNext = true) {
  if (!l) return '';
  const cls = l.kind === 'offline' || l.kind === 'no-gateway' ? 'ng' : l.doubleRouter ? 'warn' : l.kind === 'unknown' ? '' : 'ok';
  return `<div class="note ${cls}">${icon(cls === 'ng' ? 'alert' : 'globe', 22)}<div><b>${esc(l.label)}</b>${ib(LINE_HELP[l.kind] || 'router')}${l.sure ? '' : ' <span class="tag">推定</span>'}<br>${esc(l.summary)}</div></div>
    ${l.doubleRouter ? `<div class="note warn">${icon('router', 20)}<div><b>二重ルータになっているようです</b>${ib('double-router')}<br>ホームページを見るぶんには困りませんが、ゲーム・見守りカメラ・VPN などがうまく動かないことがあります。後ろのルータを「ブリッジ（AP）モード」${ib('ap-mode')}にすると解消します。</div></div>` : ''}
    ${withNext && l.next.length ? `<h2>次にやること</h2><ol class="todo">${l.next.map((n) => `<li>${esc(n)}</li>`).join('')}</ol>` : ''}
    ${l.terms.length ? `<div class="chips terms"><span class="sub">関係する言葉:</span>${l.terms.filter((t) => GLOSSARY[t]).map((t) => `<button class="chip" data-help="${t}">${esc(GLOSSARY[t].term)}</button>`).join('')}</div>` : ''}`;
}

// ---------- かんたんモード ----------
const busy = () => S.diagnosing || S.connecting || S.checking || S.undoing;

function stepResult(i) {
  if (i >= S.step) return '';
  const a = primary();
  if (i === 0) return S.diag?.router ? 'ルータが見つかった' : 'ルータなし';
  if (i === 1) return a ? kindLabel(a) : '';
  if (i === 2) return routerLabel();
  if (i === 3) return S.report ? LEVEL[S.report.level]?.tag ?? '' : '';
  return '';
}

function stepper() {
  return `<ol class="steps">${STEPS.map((s, i) => {
    const cls = i === S.step ? 'now' : i < S.step ? 'done' : '';
    const inner = `<span class="n">${i < S.step ? icon('check', 14) : i + 1}</span><span class="l">${s}</span><span class="r">${esc(stepResult(i))}</span>`;
    const canGo = i < S.step && !busy();
    return `<li class="${cls}">${canGo ? `<button class="step-go" data-step="${i}" title="「${s}」にもどる">${inner}</button>` : `<div class="step-go">${inner}</div>`}</li>`;
  }).join('')}</ol>`;
}

const nav = (back, next, nextLabel = '次へ') =>
  `<div class="row between">${back != null ? `<button class="btn" data-go="${back}">${icon('left', 18)}もどる</button>` : '<span></span>'}${next != null ? `<button class="btn pri" data-go="${next}">${nextLabel}${icon('right', 18)}</button>` : ''}</div>`;

function easyView() {
  let body = '';
  const d = S.diag;
  if (S.step === 0) {
    if (S.diagnosing) {
      body = `<div class="hero"><div class="orb spin">${icon('search', 52)}</div><h1>しらべています…${ib('diagnose')}</h1><p class="lead">パソコンのつながり方、ルータの名乗り（UPnP）、インターネットまで届くかを順番に見ています。10〜20 秒くらいで終わります。</p></div>`;
    } else if (!d) {
      body = `<div class="hero"><div class="orb">${icon('router', 56)}</div><h1>ルータとインターネットをしらべましょう${ib('mode-easy')}</h1>
        <p class="lead">このパソコンがつながっているルータ${ib('router')}を見つけて、メーカー・機種、安全の情報、回線の様子を調べます。<br>ルータの設定は変えません。パスワードも送りません。</p>
        <button class="btn pri big" id="go-diag">${icon('search', 20)}しらべる</button>
        <button class="btn link" data-help="diagnose">${icon('info', 16)}何をしらべるの？</button></div>`;
    } else {
      const r = d.router;
      const a = primary();
      body = `<h1>しらべた結果</h1>
        <div class="sum-grid">
          <div class="sum"><div class="sum-i">${icon('pc', 26)}</div><div><b>パソコン</b><span>${a ? `${esc(kindLabel(a))} でつながっています` : 'ネットワークにつながっていません'}</span></div></div>
          <div class="sum"><div class="sum-i">${icon('router', 26)}</div><div><b>ルータ</b><span>${r ? esc(routerLabel()) : '見つかりません'}</span></div></div>
          <div class="sum"><div class="sum-i">${icon('globe', 26)}</div><div><b>インターネット</b><span>${esc(d.line.label)}</span></div></div>
        </div>
        ${!a ? `<div class="note warn">${icon('alert', 20)}<div>まず、パソコンをルータにつなぎましょう。次の「つなぐ」で Wi-Fi を選べます。</div></div>` : ''}
        <div class="row between"><button class="btn" id="go-diag">${icon('refresh', 18)}もう一度しらべる</button><button class="btn pri" data-go="1">次へ${icon('right', 18)}</button></div>`;
    }
  } else if (S.step === 1) {
    const a = primary();
    const status = a
      ? `<div class="note ok">${icon(a.kind === 'wifi' ? 'wifi' : 'cable', 22)}<div><b>${esc(kindLabel(a))} でルータにつながっています</b>${ib(a.kind === 'wifi' ? 'ssid' : 'lan')}<br>
          ${a.kind === 'wifi' && S.wifi?.connected ? `ネットワーク名: 「${esc(S.wifi.connected.ssid)}」 ・ ` : ''}このパソコンの IP アドレス${ib('ip-address')}: ${esc(a.ipv4 ?? '—')}${a.gateway ? ` ・ ルータ: ${esc(a.gateway)}${ib('gateway')}` : ''}</div></div>`
      : `<div class="note warn">${icon('alert', 22)}<div><b>ネットワークにつながっていません</b><br>LAN ケーブルでルータの LAN 端子${ib('lan')}につなぐか、下の一覧から Wi-Fi を選んでください。</div></div>`;
    body = `<h1>パソコンをルータにつなぐ</h1>${status}
      <h2>${a ? '別の Wi-Fi につなぐときは' : 'Wi-Fi を選ぶ'}${ib('ssid')}</h2>
      <p class="lead">新しいルータのネットワーク名（SSID）とパスワード（暗号化キー）は、本体の横や底のラベルに書いてあります。</p>
      ${S.wifi || S.wifiLoading ? wifiList(true) : `<button class="btn" id="wifi-load">${icon('wifi', 18)}Wi-Fi の一覧を見る</button>`}
      ${S.wifi && S.wifi.available && !S.wifi.locationDenied ? `<div class="row"><button class="btn small" id="wifi-rescan">${icon('refresh', 14)}探し直す</button></div>` : ''}
      ${connectForm()}${connResultHtml()}
      ${nav(0, a || S.conn?.ok ? 2 : null)}`;
  } else if (S.step === 2) {
    const r = router();
    const v = vendorOf(vendorId());
    if (!r) {
      body = `<h1>ルータが見つかりません</h1>${lineHtml(d?.line)}${nav(1, null)}`;
    } else {
      const lvl = S.report ? LEVEL[S.report.level]?.cls || 'none' : 'none';
      body = `<div class="router-head">${routerArt(lvl)}<div><h1>${esc(routerLabel())}</h1>
          <div class="sub">IP アドレス ${esc(r.ip)}${ib('gateway')} ・ 推定の確からしさ${ib('confidence')} ${S.override ? '（手で直しました）' : `${r.confidence}%`}</div>
          <div class="tags">${r.evidence.map(([k, x]) => `<span class="tag">${esc(k)}: ${esc(x)}</span>`).join('')}</div></div></div>
        ${S.editRouter ? editRouterForm() : `<button class="btn link" id="edit-router">${icon('sliders', 16)}メーカー・機種を直す</button>`}
        ${adminButton()}
        ${labelGuide(v)}
        ${v?.admin?.firstSetup?.length ? `<h2>はじめての設定の流れ（${esc(v.nameJa)}）</h2><ol class="todo">${v.admin.firstSetup.map((x) => `<li>${esc(x)}</li>`).join('')}</ol>` : ''}
        ${v ? `<details class="more"><summary>こまったときは（初期化・設定の保存）</summary><dl class="facts">
          ${v.admin.reset ? `<dt>初期化${ib('factory-reset')}</dt><dd>${esc(v.admin.reset)}</dd>` : ''}
          ${v.admin.backup ? `<dt>設定の保存${ib('backup')}</dt><dd>${esc(v.admin.backup)}</dd>` : ''}
          ${v.support ? `<dt>メーカー</dt><dd><button class="btn small" data-link="${esc(v.support.url)}">${icon('external', 14)}${esc(v.nameJa)} の${esc(v.support.name)}</button></dd>` : ''}</dl></details>` : ''}
        ${d?.line?.doubleRouter ? `<div class="note warn">${icon('router', 20)}<div><b>このルータの外側に、もう 1 台ルータがあるようです</b>${ib('double-router')}</div></div>` : ''}
        ${nav(1, 3)}`;
    }
  } else if (S.step === 3) {
    const r = S.report;
    body = `<h1>安全チェック${ib('vulnerability')}</h1>
      <p class="lead">${esc(routerLabel())} について公表されている脆弱性を、このパソコンの中で照らし合わせます。機種名を外部に送ることはありません。</p>
      <div class="fw-row"><label class="field"><span>ファームウェアの版${ib('firmware')}（分かれば）</span><input id="fw" value="${esc(S.firmware)}" placeholder="例 1.7.2（管理画面のトップに出ています）" maxlength="40"></label>
        <button class="btn ${r ? '' : 'pri'}" id="run-check" ${S.checking ? 'disabled' : ''}>${icon('shield', 18)}${S.checking ? 'しらべています…' : r ? 'この版でしらべ直す' : 'しらべる'}</button></div>
      ${r ? reportHtml(r) : ''}
      ${r && ['kev', 'eol', 'update', 'check'].includes(r.level) && router() ? `<h2>どうすればいい？</h2><ol class="todo"><li>管理画面を開いて、ファームウェアの版を確かめる${ib('firmware')}</li><li>新しい版があれば更新する（自動更新を「する」にしておくと安心）</li><li>修正が出ていない・サポートが終わった機種は、買い替えを考える${ib('eol')}</li><li>すぐに替えられないときは、管理画面と Wi-Fi のパスワードを強いものにする${ib('admin-password')}</li></ol>${adminButton(false)}` : ''}
      ${dataLine(r?.data ?? S.dataInfo)}
      <p class="log">「見つからない」は「安全」という意味ではありません。データに無い脆弱性もあります。</p>
      ${nav(2, 4)}`;
  } else {
    const l = d?.line;
    const net = d?.internet ?? {};
    const trouble = (l && ['offline', 'no-gateway'].includes(l.kind)) || net.v4 === false || net.dns === false;
    body = `<h1>インターネット${ib('wan')}</h1>${lineHtml(l)}
      <dl class="facts"><dt>名前が引ける（DNS）${ib('dns')}</dt><dd>${yesNo(net.dns)}</dd><dt>IPv4 で外まで${ib('ip-address')}</dt><dd>${yesNo(net.v4)}</dd><dt>IPv6 で外まで${ib('ipv6')}</dt><dd>${yesNo(net.v6)}</dd></dl>
      ${trouble && primary() ? `<div class="row"><button class="btn" id="renew" ${S.renewing ? 'disabled' : ''}>${icon('refresh', 18)}${S.renewing ? '取り直しています…' : 'IP アドレスを取り直す'}</button>${ib('dhcp')}<button class="btn" data-settings="network">${icon('gear', 18)}Windows のネットワーク設定</button></div>` : ''}
      ${S.renewPlan ? planBox(S.renewPlan) : ''}
      <div class="row between"><button class="btn" data-go="3">${icon('left', 18)}もどる</button>
        <div class="row"><button class="btn" id="go-diag-again">${icon('refresh', 18)}最初からしらべ直す</button><button class="btn" id="to-detail">${icon('sliders', 18)}くわしく見る</button></div></div>`;
  }
  return `${stepper()}<section class="panel">${body}</section>`;
}

function editRouterForm() {
  const vid = vendorId() ?? '';
  return `<div class="edit-router"><label class="field"><span>メーカー</span><select id="ov-vendor"><option value="">分からない</option>${S.vendors
    .map((v) => `<option value="${esc(v.id)}" ${v.id === vid ? 'selected' : ''}>${esc(v.nameJa)}（${esc(v.name)}）</option>`)
    .join('')}</select></label>
    <label class="field"><span>機種（型番）</span><input id="ov-model" value="${esc(modelName() ?? '')}" placeholder="本体のラベルの型番（例 WSR-3200AX4S）" maxlength="60"></label>
    <div class="row"><button class="btn pri small" id="ov-save">${icon('check', 14)}これにする</button>${S.override ? `<button class="btn small" id="ov-reset">${icon('undo', 14)}推定にもどす</button>` : ''}<button class="btn small" id="ov-cancel">やめる</button></div></div>`;
}

function goStep(i) {
  S.step = i;
  if (i === 1 && !S.wifi && !S.wifiLoading && primary()?.kind !== 'ethernet') loadWifi();
  if (i === 3 && !S.report && !S.checking) runCheck();
  render();
}

function bindEasy() {
  $('#go-diag')?.addEventListener('click', () => {
    S.override = null;
    runDiagnose();
  });
  $('#go-diag-again')?.addEventListener('click', () => {
    S.step = 0;
    S.override = null;
    runDiagnose();
  });
  $('#edit-router')?.addEventListener('click', () => {
    S.editRouter = true;
    render();
  });
  $('#ov-cancel')?.addEventListener('click', () => {
    S.editRouter = false;
    render();
  });
  $('#ov-reset')?.addEventListener('click', () => {
    S.override = null;
    S.editRouter = false;
    S.report = null;
    render();
  });
  $('#ov-save')?.addEventListener('click', () => {
    S.override = { vendor: $('#ov-vendor').value || null, model: $('#ov-model').value.trim() || null };
    S.editRouter = false;
    S.report = null;
    render();
  });
  $('#run-check')?.addEventListener('click', () => {
    S.firmware = $('#fw').value;
    runCheck();
  });
  $('#fw')?.addEventListener('keydown', (e) => {
    if (e.key === 'Enter') {
      S.firmware = e.target.value;
      runCheck();
    }
  });
}

// ---------- 詳細設定モード ----------
function kv(rows) {
  return `<dl class="facts">${rows
    .filter(([, v]) => v != null && v !== '')
    .map(([k, v, h]) => `<dt>${esc(k)}${h ? ib(h) : ''}</dt><dd>${v}</dd>`)
    .join('')}</dl>`;
}

function routerFacts(r) {
  const u = r.upnp;
  return `${kv([
    ['IP アドレス', esc(r.ip), 'gateway'],
    ['MAC アドレス', esc(r.mac ?? '—'), 'oui'],
    ['メーカー', esc(vendorName(r.vendor) ?? '不明')],
    ['機種', esc(r.model ?? '不明')],
    ['確からしさ', `${r.confidence}%`, 'confidence'],
    ['手がかり', esc(r.evidence.map(([k, x]) => `${k}: ${x}`).join(' / ') || '—')],
    ['管理画面', r.adminUrl ? `<button class="btn small" data-link="${esc(r.adminUrl)}">${icon('external', 14)}${esc(r.adminUrl)}</button>` : '—', 'admin-page'],
    ['メーカーの名前', esc(r.hostnames.join(', ') || '—')],
  ])}
    <h2>管理画面（HTTP）の応答</h2>
    ${r.http.length ? `<table class="tbl"><thead><tr><th>ポート</th><th>状態</th><th>Server</th><th>realm</th><th>title</th><th>転送先</th></tr></thead><tbody>${r.http
      .map((h) => `<tr><td>${h.port}</td><td>${h.status}</td><td>${esc(h.server ?? '')}</td><td>${esc(h.realm ?? '')}</td><td>${esc(h.title ?? '')}</td><td>${esc(h.location ?? '')}</td></tr>`)
      .join('')}</tbody></table>` : '<p class="log">応答なし</p>'}
    <h2>UPnP${ib('upnp')}</h2>
    ${u ? kv([
      ['メーカー', esc(u.manufacturer)],
      ['機種名', esc(u.modelName)],
      ['型番', esc(u.modelNumber)],
      ['名前', esc(u.friendlyName)],
      ['説明', esc(u.modelDescription)],
      ['WAN 側', esc(u.wan === 'ppp' ? 'PPPoE（WANPPPConnection）' : u.wan === 'ip' ? 'IP（WANIPConnection）' : u.wan), 'wan'],
      ['外側の IP', esc(u.externalIp), 'private-ip'],
      ['接続状態', esc(u.connectionStatus)],
      ['Server', esc(u.server)],
    ]) : '<p class="log">UPnP の応答はありませんでした（ルータで UPnP を切っていると出ません）。</p>'}`;
}

function detailView() {
  const d = S.diag;
  const tabs = `<div class="tabs" role="tablist">${TABS.map(([id, label, ic]) => `<button class="tab ${S.tab === id ? 'on' : ''}" data-tab="${id}" role="tab" aria-selected="${S.tab === id}">${icon(ic, 16)}${label}</button>`).join('')}
    <span class="spacer"></span><button class="btn small" id="go-diag" ${S.diagnosing ? 'disabled' : ''}>${icon('refresh', 14)}${S.diagnosing ? 'しらべています…' : 'しらべ直す'}</button>${ib('mode-detail')}</div>`;
  if (!d) return `${tabs}<section class="panel"><p class="empty">${S.diagnosing ? 'しらべています…' : 'まだしらべていません。「しらべ直す」を押してください。'}</p></section>`;
  let body = '';
  if (S.tab === 'summary') {
    const r = d.router;
    body = `<h2>回線</h2>${lineHtml(d.line)}
      <h2>ルータ</h2>${r ? `<p>${esc(routerLabel())}（${esc(r.ip)}・確からしさ ${r.confidence}%）</p>${adminButton(false)}` : '<p class="log">見つかりません</p>'}
      <h2>インターネット</h2>${kv([['DNS', yesNo(d.internet.dns), 'dns'], ['IPv4', yesNo(d.internet.v4), 'ip-address'], ['IPv6', yesNo(d.internet.v6), 'ipv6']])}`;
  } else if (S.tab === 'pc') {
    const s = d.snapshot;
    body = `<h2>アダプタ</h2><div class="scroll"><table class="tbl"><thead><tr><th></th><th>名前</th><th>種類</th><th>IPv4${ib('ip-address')}</th><th>ゲートウェイ${ib('gateway')}</th><th>DNS${ib('dns')}</th><th>DHCP${ib('dhcp')}</th><th>IPv6${ib('ipv6')}</th></tr></thead><tbody>${s.adapters
      .map(
        (a) => `<tr class="${a.name === s.primary ? 'sel' : ''}"><td>${a.name === s.primary ? '<span class="tag ok">使用中</span>' : a.up ? '' : '<span class="tag">切断</span>'}</td><td><b>${esc(a.name)}</b><div class="sub">${esc(a.description)}</div></td><td>${esc(a.kind)}</td>
        <td>${esc(a.ipv4 ? `${a.ipv4}/${a.prefix ?? ''}` : '—')}</td><td>${esc(a.gateway ?? '—')}</td><td>${esc(a.dns.join(', '))}</td><td>${a.dhcp ? esc(a.dhcpServer ?? 'はい') : 'いいえ'}</td><td>${esc(a.ipv6Global.join(', ') || '—')}</td></tr>`
      )
      .join('')}</tbody></table></div>
      ${kv([['ゲートウェイの MAC', esc(s.gatewayMac ?? '—'), 'oui']])}
      <div class="row"><button class="btn" id="renew" ${S.renewing || !primary() ? 'disabled' : ''}>${icon('refresh', 18)}IP アドレスを取り直す</button>${ib('dhcp')}<button class="btn" data-settings="network">${icon('gear', 18)}Windows のネットワーク設定</button></div>
      ${S.renewPlan ? planBox(S.renewPlan) : ''}`;
  } else if (S.tab === 'router') {
    const r = d.router;
    body = `${r ? routerFacts(r) : '<p class="log">既定のゲートウェイが見つかりませんでした。</p>'}
      <h2>IP アドレスを入れて調べる${ib('private-ip')}</h2><p class="lead">2 台目のルータや、AP モードにした親機${ib('ap-mode')}などを調べられます。家の中のアドレス（192.168.x.x など）だけです。</p>
      <div class="row"><input id="probe-ip" class="inp" placeholder="例 192.168.11.1" maxlength="15" aria-label="調べる IP アドレス"><button class="btn" id="probe-go" ${S.probing ? 'disabled' : ''}>${icon('search', 16)}${S.probing ? 'しらべています…' : 'しらべる'}</button></div>
      ${S.probe ? `<div class="probe">${routerFacts(S.probe)}</div>` : ''}`;
  } else if (S.tab === 'wifi') {
    const w = S.wifi;
    body = `<div class="row between" style="margin-top:0"><h2>まわりの Wi-Fi${ib('band')}</h2><button class="btn small" id="wifi-rescan">${icon('refresh', 14)}${w ? '探し直す' : '探す'}</button></div>
      ${w?.connected ? `<p>接続中: <b>${esc(w.connected.ssid)}</b></p>` : ''}
      ${w && w.available && !w.locationDenied && w.networks.length
        ? `<div class="scroll"><table class="tbl"><thead><tr><th>SSID${ib('ssid')}</th><th>電波${ib('signal')}</th><th>帯域${ib('band')}</th><th>ch${ib('channel')}</th><th>暗号化${ib('wpa')}</th><th>メーカー</th><th>BSSID</th></tr></thead><tbody>${w.networks
            .map(
              (n) => `<tr class="${n.ssid === S.wifiSel ? 'sel' : ''}" data-net="${esc(n.ssid)}"><td><b>${esc(n.ssid)}</b>${n.connected ? ' <span class="tag ok">接続中</span>' : ''}</td><td>${bars(n.bars)} ${n.rssi} dBm</td><td>${esc(n.band)}</td><td>${n.channel}</td>
          <td><span class="tag ${['open', 'wep', 'wpa'].includes(n.level) ? 'warn' : ''}">${esc(n.security)}</span></td><td>${esc(vendorName(n.vendor) ?? '')}</td><td class="sub">${esc(n.bssid)}${n.count > 1 ? ` ほか ${n.count - 1}` : ''}</td></tr>`
            )
            .join('')}</tbody></table></div>`
        : wifiList()}
      ${connectForm()}${connResultHtml()}`;
  } else if (S.tab === 'safety') {
    body = `<h2>安全チェック${ib('vulnerability')}</h2>
      <div class="fw-row"><label class="field"><span>メーカー</span><select id="ov-vendor"><option value="">分からない</option>${S.vendors.map((v) => `<option value="${esc(v.id)}" ${v.id === (vendorId() ?? '') ? 'selected' : ''}>${esc(v.nameJa)}</option>`).join('')}</select></label>
        <label class="field"><span>機種</span><input id="ov-model" value="${esc(modelName() ?? '')}" maxlength="60"></label>
        <label class="field"><span>ファームウェア${ib('firmware')}</span><input id="fw" value="${esc(S.firmware)}" maxlength="40" placeholder="例 1.7.2"></label>
        <button class="btn pri" id="run-check-d" ${S.checking ? 'disabled' : ''}>${icon('shield', 18)}しらべる</button></div>
      ${S.report ? reportHtml(S.report) : ''}
      ${dataLine(S.report?.data ?? S.dataInfo)}
      ${S.dataInfo ? `<p class="log">データの出どころ${ib('cve')}: ${esc(S.dataInfo.sources.join(' / '))}</p>` : ''}`;
  } else {
    body = `<h2>しらべた記録</h2><pre class="raw tall">${esc(d.log.join('\n'))}</pre>`;
  }
  return `${tabs}<section class="panel">${body}</section>`;
}

function bindDetail() {
  $('#go-diag')?.addEventListener('click', runDiagnose);
  document.querySelectorAll('[data-tab]').forEach((b) =>
    b.addEventListener('click', () => {
      S.tab = b.dataset.tab;
      if (S.tab === 'wifi' && !S.wifi && !S.wifiLoading) loadWifi();
      if (S.tab === 'safety' && !S.dataInfo)
        invoke('advisories_info')
          .then((i) => {
            S.dataInfo = i;
            render();
          })
          .catch(() => {});
      render();
    })
  );
  $('#probe-go')?.addEventListener('click', () => probeIp($('#probe-ip').value.trim()));
  $('#probe-ip')?.addEventListener('keydown', (e) => e.key === 'Enter' && probeIp(e.target.value.trim()));
  $('#run-check-d')?.addEventListener('click', () => {
    S.override = { vendor: $('#ov-vendor').value || null, model: $('#ov-model').value.trim() || null };
    S.firmware = $('#fw').value;
    runCheck();
  });
}

// 両モード共通のボタン
function bindCommon() {
  const v = $('#view');
  v.querySelectorAll('[data-step]').forEach((b) => b.addEventListener('click', () => goStep(Number(b.dataset.step))));
  v.querySelectorAll('[data-go]').forEach((b) => b.addEventListener('click', () => goStep(Number(b.dataset.go))));
  v.querySelectorAll('[data-link]').forEach((b) => b.addEventListener('click', () => openLink(b.dataset.link)));
  v.querySelectorAll('[data-help]').forEach((b) => b.addEventListener('click', () => openHelp({ view: 'term', id: b.dataset.help })));
  v.querySelectorAll('[data-settings]').forEach((b) => b.addEventListener('click', () => invoke('open_settings', { kind: b.dataset.settings }).catch((e) => toast(String(e)))));
  v.querySelectorAll('[data-net]').forEach((b) =>
    b.addEventListener('click', () => {
      if (S.connecting) return;
      S.wifiSel = b.dataset.net;
      S.conn = null;
      render();
      $('#wifi-pw')?.focus();
    })
  );
  v.querySelectorAll('[data-method]').forEach((b) =>
    b.addEventListener('click', () => {
      S.wifiMethod = b.dataset.method;
      render();
    })
  );
  $('#pw-eye')?.addEventListener('click', (e) => {
    e.preventDefault();
    const i = $('#wifi-pw');
    const show = i.type === 'password';
    i.type = show ? 'text' : 'password';
    e.currentTarget.innerHTML = icon(show ? 'eyeOff' : 'eye', 16);
    e.currentTarget.setAttribute('aria-label', show ? 'パスワードを隠す' : 'パスワードを表示する');
  });
  $('#wifi-pw')?.addEventListener('keydown', (e) => e.key === 'Enter' && connectWifi());
  $('#wifi-connect')?.addEventListener('click', connectWifi);
  $('#wifi-undo')?.addEventListener('click', undoWifi);
  $('#wifi-load')?.addEventListener('click', loadWifi);
  $('#wifi-rescan')?.addEventListener('click', loadWifi);
  $('#update-data')?.addEventListener('click', updateData);
  $('#renew')?.addEventListener('click', renewIp);
  $('#to-detail')?.addEventListener('click', () => setMode('detail'));
}

// ---------- 用語辞典・OSS ライセンス（重ねて開く画面） ----------
function openHelp(h) {
  S.help = h;
  renderOverlay();
  if (h?.view === 'licenses' && !S.lic) loadLicenses();
}

async function loadLicenses() {
  try {
    S.lic = await (await fetch('licenses.json')).json();
  } catch (e) {
    S.lic = { error: String(e), crates: [], texts: {} };
  }
  renderOverlay();
}

// "MIT OR Apache-2.0" → ['MIT', 'Apache-2.0']
const spdxIds = (expr) => [...new Set(String(expr).split(/\s+OR\s+|\s+AND\s+|\s*\/\s*|[()]/).map((x) => x.trim()).filter(Boolean))];

const LICENSE_JA = {
  MIT: '自由に使えます。著作権表示と許諾文を残すことが条件です。',
  'Apache-2.0': '自由に使えます。著作権表示・許諾文・変更点の明示が条件です。特許の許諾も含みます。',
  'BSD-3-Clause': '自由に使えます。著作権表示を残し、作者名を宣伝に使わないことが条件です。',
  'BSD-2-Clause': '自由に使えます。著作権表示を残すことが条件です。',
  'MPL-2.0': '自由に使えます。そのファイル自体を改変した場合は、改変部分のソースを公開することが条件です（本アプリは改変していません）。',
  Zlib: '自由に使えます。出所を偽らないことが条件です。',
  'Unicode-3.0': 'Unicode のデータを使うための許諾です。著作権表示を残すことが条件です。',
  Unlicense: '権利を放棄した、誰でも自由に使えるソフトです。',
  ISC: 'MIT とほぼ同じで、自由に使えます。',
  '0BSD': '条件なしで自由に使えます。',
  'CC0-1.0': '権利を放棄した、誰でも自由に使えるソフトです。',
  'MIT-0': '条件なしで自由に使えます。',
};

function glossaryIndex(q = '') {
  return `<div class="g-head"><h2>${icon('info', 22)}用語辞典</h2><input id="g-q" class="g-search" type="search" placeholder="ことばで探す（例 SSID、IPv6）" value="${esc(q)}" aria-label="用語を探す"></div>
    <p class="lead">このアプリに出てくる言葉を、はじめての人にも分かるように説明しています。画面の ${icon('info', 14)} を押すと、その項目の説明が直接開きます。</p>
    ${CATS.map(([cat, title, sub]) => {
      const items = Object.entries(GLOSSARY).filter(([, g]) => g.cat === cat);
      return `<section class="g-cat" data-cat="${cat}"><h3>${esc(title)}<small>${esc(sub)}</small></h3><div class="g-grid">${items
        .map(([id, g]) => `<button class="g-card" data-help="${id}" data-q="${esc((g.term + g.yomi + g.short).toLowerCase())}"><b>${esc(g.term)}</b><span>${esc(g.short)}</span></button>`)
        .join('')}</div></section>`;
    }).join('')}
    <p class="empty" id="g-none" hidden>見つかりませんでした。ちがう言葉で探してみてください。</p>`;
}

function glossaryTerm(id) {
  const g = GLOSSARY[id];
  const cat = CATS.find(([c]) => c === g.cat);
  return `<button class="btn link" data-help-index>${icon('left', 16)}用語辞典の一覧</button>
    <div class="g-term"><span class="g-cat-tag">${esc(cat?.[1] ?? '')}</span><h2>${esc(g.term)}</h2><div class="g-yomi">${esc(g.yomi)}</div></div>
    <div class="g-sum">${icon('checkCircle', 20)}<div>${esc(g.short)}</div></div>
    <div class="g-body">${g.body}</div>
    ${g.see?.length ? `<div class="g-see"><b>あわせて読む</b>${g.see.filter((x) => GLOSSARY[x]).map((x) => `<button class="chip" data-help="${x}">${esc(GLOSSARY[x].term)}</button>`).join('')}</div>` : ''}`;
}

function licensesView(q = '') {
  const L = S.lic;
  const own = `<section class="lic-own">
      <h3>このアプリ</h3>
      <p><b>ルータかんたん接続</b> ・ バージョン ${esc(S.version)}<br>&copy; 2026 ${esc(PUBLISHER.name)} (${esc(PUBLISHER.nameEn)}). All rights reserved.</p>
      <p>本アプリには、${esc(PUBLISHER.name)}の<a href="#" data-link="${PUBLISHER.terms}">利用規約</a>と<a href="#" data-link="${PUBLISHER.privacy}">プライバシーポリシー</a>（hashitosystem.com に掲載）が適用されます。</p>
      <p>本アプリは次のオープンソース ソフトウェア（OSS）を使っています。各 OSS の著作権は、それぞれの作者に帰属します。ライセンスの条件にしたがって、著作権表示と許諾文を下に載せています。</p>
    </section>
    <section class="lic-own"><h3>同梱しているデータ</h3>
      <p>メーカーの判別には IEEE Registration Authority が公開している MAC アドレスの割り当て一覧（OUI）を、脆弱性の照合には NIST の National Vulnerability Database（NVD）、CISA の Known Exploited Vulnerabilities Catalog、メーカー各社の公開情報を使っています。This product uses data from the NVD API but is not endorsed or certified by the NVD.</p></section>`;
  if (!L) return `<h2>${icon('page', 22)}オープンソース ライセンス</h2>${own}<p class="log">読み込み中…</p>`;
  const counts = {};
  for (const c of L.crates) for (const id of spdxIds(c.license)) counts[id] = (counts[id] || 0) + 1;
  const chips = Object.entries(counts)
    .sort((a, b) => b[1] - a[1])
    .map(([id, n]) => `<button class="chip lic-chip" data-lic="${esc(id)}" title="${esc(LICENSE_JA[id] || '')}">${esc(id)}<small>${n}</small></button>`)
    .join('');
  const kinds = Object.keys(counts)
    .filter((id) => LICENSE_JA[id])
    .map((id) => `<tr><th>${esc(id)}</th><td>${esc(LICENSE_JA[id])}</td></tr>`)
    .join('');
  const list = L.crates
    .map(
      (c, i) => `<details class="lic" data-i="${i}" data-q="${esc(`${c.name} ${c.license} ${c.authors.join(' ')}`.toLowerCase())}" data-ids="${esc(spdxIds(c.license).join(' '))}">
        <summary><b>${esc(c.name)}</b><span class="ver">${esc(c.version)}</span><span class="tag">${esc(c.license)}</span></summary>
        <div class="lic-body"></div></details>`
    )
    .join('');
  return `<div class="g-head"><h2>${icon('page', 22)}オープンソース ライセンス</h2><input id="lic-q" class="g-search" type="search" placeholder="名前やライセンスで探す" value="${esc(q)}" aria-label="OSS を探す"></div>
    ${own}
    <section><h3>ライセンスの種類（${L.crates.length} 件）</h3><div class="chips">${chips}<button class="chip lic-chip on" data-lic="">すべて</button></div>
    <details class="lic-kinds"><summary>それぞれのライセンスの意味（かんたんな説明）</summary><table class="g-table">${kinds}</table><p class="log">正式な条件は、各 OSS の許諾文（英語）が優先します。</p></details></section>
    <section><h3>使っている OSS</h3><p class="log">名前を押すと、著作権表示と許諾文が開きます。</p><div class="lic-list">${list}</div><p class="empty" id="lic-none" hidden>見つかりませんでした。</p></section>
    <section class="lic-own"><h3>そのほか</h3><p>画面の表示には Microsoft Edge WebView2 ランタイム（Microsoft Corporation）を使います。WebView2 ランタイムは Windows に含まれているか、Microsoft の条件で別途提供されるもので、本アプリには含まれていません。</p></section>`;
}

function crateDetail(c) {
  const repo = c.repository ? `<button class="btn small" data-link="${esc(c.repository)}">${icon('external', 14)}ソース（${esc(c.repository.replace(/^https:\/\//, ''))}）</button>` : '';
  return `<dl class="facts"><dt>バージョン</dt><dd>${esc(c.version)}</dd><dt>ライセンス</dt><dd>${esc(c.license)}</dd><dt>作者</dt><dd>${esc(c.authors.join(', ') || '—')}</dd></dl>${repo}
    ${c.files.map((f) => `<div class="lic-file">${esc(f.file)}</div><pre class="raw tall">${esc(S.lic.texts[f.text] || '')}</pre>`).join('') || '<p class="log">許諾文のファイルはありません。</p>'}`;
}

function renderOverlay() {
  const o = $('#overlay');
  const h = S.help;
  if (!h) {
    o.hidden = true;
    o.innerHTML = '';
    document.body.classList.remove('locked');
    return;
  }
  const inner = h.view === 'term' && GLOSSARY[h.id] ? glossaryTerm(h.id) : h.view === 'licenses' ? licensesView(h.q) : glossaryIndex(h.q);
  o.hidden = false;
  document.body.classList.add('locked');
  o.innerHTML = `<div class="ov-back" data-close></div><div class="ov" role="dialog" aria-modal="true">
    <button class="ov-x" data-close aria-label="閉じる">×</button><div class="ov-in">${inner}</div></div>`;
  o.querySelector('.ov-in').scrollTop = 0;
  o.querySelectorAll('[data-close]').forEach((b) => b.addEventListener('click', () => openHelp(null)));
  o.querySelectorAll('[data-help]').forEach((b) => b.addEventListener('click', () => openHelp({ view: 'term', id: b.dataset.help })));
  o.querySelector('[data-help-index]')?.addEventListener('click', () => openHelp({ view: 'index', q: '' }));
  o.querySelectorAll('[data-link]').forEach((b) =>
    b.addEventListener('click', (e) => {
      e.preventDefault();
      openLink(b.dataset.link);
    })
  );
  // 用語の絞り込み（打つたびに描き直すと入力欄のフォーカスが外れるので、表示だけ切り替える）
  const gq = o.querySelector('#g-q');
  if (gq) {
    const f = () => {
      const q = gq.value.trim().toLowerCase();
      S.help.q = gq.value;
      let any = false;
      o.querySelectorAll('.g-cat').forEach((sec) => {
        let n = 0;
        sec.querySelectorAll('.g-card').forEach((c) => {
          const hit = !q || c.dataset.q.includes(q);
          c.hidden = !hit;
          if (hit) n++;
        });
        sec.hidden = !n;
        any ||= n > 0;
      });
      o.querySelector('#g-none').hidden = any;
    };
    gq.addEventListener('input', f);
    f();
    gq.focus();
  }
  const lq = o.querySelector('#lic-q');
  if (lq) {
    let lic = '';
    const f = () => {
      const q = lq.value.trim().toLowerCase();
      S.help.q = lq.value;
      let any = false;
      o.querySelectorAll('details.lic').forEach((d) => {
        const hit = (!q || d.dataset.q.includes(q)) && (!lic || d.dataset.ids.split(' ').includes(lic));
        d.hidden = !hit;
        any ||= hit;
      });
      o.querySelector('#lic-none').hidden = any;
    };
    lq.addEventListener('input', f);
    o.querySelectorAll('.lic-chip').forEach((b) =>
      b.addEventListener('click', () => {
        lic = b.dataset.lic;
        o.querySelectorAll('.lic-chip').forEach((x) => x.classList.toggle('on', x === b));
        f();
      })
    );
    o.querySelectorAll('details.lic').forEach((d) =>
      d.addEventListener('toggle', () => {
        const body = d.querySelector('.lic-body');
        if (d.open && !body.innerHTML) {
          body.innerHTML = crateDetail(S.lic.crates[Number(d.dataset.i)]);
          body.querySelectorAll('[data-link]').forEach((b) => b.addEventListener('click', () => openLink(b.dataset.link)));
        }
      })
    );
    f();
  }
}

function renderFooter() {
  $('#foot').innerHTML = `<div class="foot-links">
      <button class="btn link" data-help-open="index">${icon('info', 16)}用語辞典</button>
      <button class="btn link" data-help-open="licenses">${icon('page', 16)}オープンソース ライセンス</button>
      <button class="btn link" data-link="${PUBLISHER.terms}">利用規約</button>
      <button class="btn link" data-link="${PUBLISHER.privacy}">プライバシーポリシー</button>
      <button class="btn link" data-link="${PUBLISHER.contact}">お問い合わせ</button>
    </div>
    <div class="foot-note">本アプリには ${esc(PUBLISHER.name)} の利用規約・プライバシーポリシー（hashitosystem.com に掲載）が適用されます。ルータやパソコンの情報はこのパソコンの中だけで使い、外部には送りません（インターネットにつながるかの確認と、脆弱性データの取得を除く）。</div>
    <div class="foot-copy">&copy; 2026 ${esc(PUBLISHER.name)} (${esc(PUBLISHER.nameEn)}) ・ バージョン ${esc(S.version)}</div>`;
  $('#foot').querySelectorAll('[data-help-open]').forEach((b) => b.addEventListener('click', () => openHelp({ view: b.dataset.helpOpen, q: '' })));
  $('#foot').querySelectorAll('[data-link]').forEach((b) => b.addEventListener('click', () => openLink(b.dataset.link)));
}

// ---------- 描画 ----------
function renderHeader() {
  const mock = !!S.app?.mock;
  $('#mock-badge').hidden = !mock;
  const sel = $('#scenario');
  sel.hidden = !mock || !S.scenarios.length;
  if (mock && S.scenarios.length) {
    sel.innerHTML = S.scenarios
      .map((s) => `<option value="${esc(s.id)}" ${s.current ? 'selected' : ''}>${esc(s.vendor ? `${vendorName(s.vendor) ?? s.vendor} ${s.model}` : s.model)}</option>`)
      .join('');
  }
}

function render() {
  $('#mode-easy').innerHTML = `${icon('wand', 16)}かんたん`;
  $('#mode-detail').innerHTML = `${icon('sliders', 16)}詳細設定`;
  $('#mode-easy').classList.toggle('on', S.mode === 'easy');
  $('#mode-detail').classList.toggle('on', S.mode === 'detail');
  $('#mode-easy').setAttribute('aria-selected', S.mode === 'easy');
  $('#mode-detail').setAttribute('aria-selected', S.mode === 'detail');
  $('#view').innerHTML = S.mode === 'easy' ? easyView() : detailView();
  if (S.mode === 'easy') bindEasy();
  else bindDetail();
  bindCommon();
}

function setMode(m) {
  S.mode = m;
  if (m === 'detail' && !S.diag && !S.diagnosing) runDiagnose();
  render();
}

$('#mode-easy').addEventListener('click', () => setMode('easy'));
$('#mode-detail').addEventListener('click', () => setMode('detail'));
$('#scenario').addEventListener('change', (e) => selectScenario(e.target.value));
document.addEventListener('keydown', (e) => {
  if (e.key === 'Escape' && S.help) openHelp(null);
});
$('#help-open').innerHTML = `${icon('info', 16)}用語辞典`;
$('#mock-badge').addEventListener('click', () => openHelp({ view: 'term', id: 'mock' }));
$('#help-open').addEventListener('click', () => openHelp({ view: 'index', q: '' }));

invoke('vendors')
  .then((v) => {
    S.vendors = v;
    renderHeader();
    render();
  })
  .catch(() => {});
invoke('app_info')
  .then(async (a) => {
    S.app = a;
    S.version = a.version;
    renderFooter();
    if (a.mock) S.scenarios = await invoke('mock_scenarios').catch(() => []);
    renderHeader();
  })
  .catch(() => {});
renderFooter();
render();

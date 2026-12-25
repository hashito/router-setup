// Store 掲載用のスクリーンショットを撮る（1366x768 の PNG → store/screenshots/）
// 使い方: npm run screenshots
// - src/ をこのスクリプトの中の小さな Web サーバーで配り、ヘッドレスの Edge で開く（画面は src/mock.js のダミーデータ）
// - ?shot を付けて開くので「モック」バッジは出さない
import { createServer } from 'node:http';
import { spawn } from 'node:child_process';
import { readFile, mkdir, writeFile, rm } from 'node:fs/promises';
import { existsSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, extname, join, normalize } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const srcDir = join(root, 'src');
const outDir = join(root, 'store', 'screenshots');
const W = 1366;
const H = 768;
const EDGE = ['C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe', 'C:/Program Files/Microsoft/Edge/Application/msedge.exe'].find(existsSync);
if (!EDGE) throw new Error('Microsoft Edge が見つかりません');

// ---------- src/ を配る ----------
const TYPES = { '.html': 'text/html; charset=utf-8', '.js': 'text/javascript; charset=utf-8', '.css': 'text/css; charset=utf-8', '.svg': 'image/svg+xml', '.json': 'application/json', '.png': 'image/png' };
const server = createServer(async (req, res) => {
  const path = normalize(decodeURIComponent(new URL(req.url, 'http://x').pathname)).replace(/^[\\/]+/, '') || 'index.html';
  const file = join(srcDir, path);
  if (!file.startsWith(srcDir)) return res.writeHead(403).end();
  try {
    const body = await readFile(file);
    res.writeHead(200, { 'content-type': TYPES[extname(file)] || 'application/octet-stream' }).end(body);
  } catch {
    res.writeHead(404).end();
  }
});
await new Promise((r) => server.listen(0, '127.0.0.1', r));
const base = `http://127.0.0.1:${server.address().port}/index.html?shot`;

// ---------- Edge を開く ----------
const profile = join(tmpdir(), `router-setup-shots-${process.pid}`);
const port = 9300 + (process.pid % 500);
const edge = spawn(EDGE, ['--headless=new', `--remote-debugging-port=${port}`, `--user-data-dir=${profile}`, `--window-size=${W},${H}`, '--hide-scrollbars', '--lang=ja-JP', 'about:blank'], { stdio: 'ignore' });
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
let target;
for (let i = 0; i < 50 && !target; i++) {
  await sleep(200);
  try {
    target = (await (await fetch(`http://127.0.0.1:${port}/json/list`)).json()).find((t) => t.type === 'page');
  } catch {}
}
if (!target) throw new Error('Edge の DevTools につながりません');

const ws = new WebSocket(target.webSocketDebuggerUrl);
await new Promise((r, j) => ((ws.onopen = r), (ws.onerror = j)));
let seq = 0;
const waits = new Map();
ws.onmessage = (m) => {
  const d = JSON.parse(m.data);
  if (d.id && waits.has(d.id)) {
    const { ok, ng } = waits.get(d.id);
    waits.delete(d.id);
    d.error ? ng(new Error(JSON.stringify(d.error))) : ok(d.result);
  }
};
const cdp = (method, params = {}) =>
  new Promise((ok, ng) => {
    const id = ++seq;
    waits.set(id, { ok, ng });
    ws.send(JSON.stringify({ id, method, params }));
  });
// Edge は起動し直して親プロセスが変わることがあり、edge.kill() だけでは残る。途中で失敗したときも CDP で閉じる
const closeEdge = () => Promise.race([cdp('Browser.close').catch(() => {}), sleep(10000)]);
process.on('uncaughtException', async (e) => {
  console.error(e);
  await closeEdge();
  process.exit(1);
});
const run = async (js) => {
  const r = await cdp('Runtime.evaluate', { expression: `(async () => { ${js} })()`, awaitPromise: true, returnByValue: true });
  if (r.exceptionDetails) throw new Error(`画面の操作に失敗: ${r.exceptionDetails.exception?.description || r.exceptionDetails.text}`);
  return r.result.value;
};

await cdp('Emulation.setDeviceMetricsOverride', { width: W, height: H, deviceScaleFactor: 1, mobile: false });
await cdp('Page.enable');

const wait = 'const w = (ms) => new Promise((r) => setTimeout(r, ms));';
// かんたんモードの段を進める（n = 何段目まで。0 = しらべた直後）
const easy = (n) => {
  let s = `${wait} document.querySelector('#go-diag').click(); await w(1300);`;
  if (n >= 1) s += ` document.querySelector('[data-go="1"]').click(); await w(800);`;
  for (let i = 2; i <= n; i++) s += ` document.querySelector('[data-go="${i}"]').click(); await w(${i === 3 ? 700 : 200});`;
  return s;
};
const SCENES = [
  ['01-diagnose', 'ルータを見つけて、パソコン・ルータ・インターネットの様子をひと目で', easy(0)],
  ['02-wifi', 'Wi-Fi はパスワードか WPS ボタンでつなぐだけ', `${easy(1)} document.querySelector('[data-net="samplenet-5a1b2c-a"]').click(); await w(100); document.querySelector('#wifi-pw').value = 'abcdefgh12'; document.querySelector('.connect').scrollIntoView({ block: 'center' });`],
  ['03-router', '管理画面への入り方とはじめての設定の流れを、メーカーごとに案内', easy(2)],
  ['04-safety', '公表されている脆弱性・サポート終了の情報と照らし合わせて注意', `${easy(3)} document.querySelector('details.finding').open = true;`],
  ['05-internet', '回線のつながり方と、インターネットまで届くかを確認', easy(4)],
  ['06-glossary', 'ⓘ を押すと、専門用語を図や表でやさしく説明', `${easy(4)} document.querySelector('.ib[data-help="ipoe"]').click(); await w(300);`],
  ['07-detail', '詳細設定モードで Wi-Fi のチャンネルや電波を表で', `${wait} document.querySelector('#mode-detail').click(); await w(1300); document.querySelector('[data-tab="wifi"]').click(); await w(700); window.scrollTo(0, 0);`],
];

await mkdir(outDir, { recursive: true });
for (const [name, caption, steps] of SCENES) {
  await cdp('Page.navigate', { url: base });
  await sleep(1200);
  if (steps) await run(steps);
  await sleep(300);
  const y = await run('return window.scrollY;');
  const { data } = await cdp('Page.captureScreenshot', { format: 'png', clip: { x: 0, y, width: W, height: H, scale: 1 } });
  await writeFile(join(outDir, `${name}.png`), Buffer.from(data, 'base64'));
  console.log(`${name}.png  ${caption}`);
}

await closeEdge();
ws.close();
edge.kill();
server.close();
await sleep(500);
await rm(profile, { recursive: true, force: true }).catch(() => {});
console.log(`${SCENES.length} 枚を ${outDir} に保存しました（${W}x${H}）`);

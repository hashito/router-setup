// 画面の文言・ⓘ・用語辞典のつじつまを確かめる（node --test tests/）
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync, readdirSync } from 'node:fs';
import { GLOSSARY, CATS, LINE_HELP } from '../src/glossary.js';
import { ICONS } from '../src/icons.js';

const root = new URL('../', import.meta.url);
const read = (p) => readFileSync(new URL(p, root), 'utf8');
const app = read('src/app.js');
const rustFiles = ['line.rs', 'advisory.rs', 'wifi.rs', 'setup.rs', 'catalog.rs', 'discovery/mod.rs'].map((f) => [f, read(`src-tauri/src/${f}`)]);

test('ⓘ（ib）と data-help の id はすべて用語辞典にある', () => {
  const ids = new Set();
  for (const m of app.matchAll(/\bib\('([a-z0-9-]+)'\)/g)) ids.add(m[1]);
  for (const m of app.matchAll(/data-help="([a-z0-9-]+)"/g)) ids.add(m[1]);
  for (const m of app.matchAll(/help: '([a-z0-9-]+)'/g)) ids.add(m[1]);
  for (const m of app.matchAll(/view: 'term', id: '([a-z0-9-]+)'/g)) ids.add(m[1]);
  assert.ok(ids.size >= 30, `ⓘ が少なすぎます（${ids.size}）`);
  const missing = [...ids].filter((id) => !GLOSSARY[id]);
  assert.deepEqual(missing, [], `用語辞典に無い id: ${missing.join(', ')}`);
});

test('WIFI_STATUS_HELP と LINE_HELP の行き先が用語辞典にある', () => {
  const m = app.match(/WIFI_STATUS_HELP = \{([^}]*)\}/);
  assert.ok(m);
  for (const x of m[1].matchAll(/'([a-z0-9-]+)'/g)) assert.ok(GLOSSARY[x[1]], x[1]);
  for (const id of Object.values(LINE_HELP)) assert.ok(GLOSSARY[id], id);
});

test('Rust が画面に渡す用語 id（line.rs の terms）がすべて用語辞典にある', () => {
  const line = read('src-tauri/src/line.rs');
  const ids = new Set();
  for (const m of line.matchAll(/terms[^;]*?;/gs)) for (const x of m[0].matchAll(/"([a-z0-9-]+)"/g)) ids.add(x[1]);
  assert.ok(ids.size >= 8, `terms が見つかりません（${ids.size}）`);
  const missing = [...ids].filter((id) => !GLOSSARY[id]);
  assert.deepEqual(missing, [], `用語辞典に無い id: ${missing.join(', ')}`);
});

test('回線の種類（line.rs の kind）すべてに ⓘ の行き先がある', () => {
  const line = read('src-tauri/src/line.rs');
  const kinds = line.match(/pppoe \/ ipoe \/ dhcp \/ offline \/ no-gateway \/ unknown/);
  assert.ok(kinds, 'kind の一覧コメントが変わりました。LINE_HELP も合わせてください');
  for (const k of kinds[0].split(' / ')) assert.ok(LINE_HELP[k], k);
});

test('安全チェックの結果（level）すべてに見た目がある', () => {
  const adv = read('src-tauri/src/advisory.rs');
  const m = adv.match(/kev \/ eol \/ update \/ check \/ none \/ no-model \/ no-vendor/);
  assert.ok(m);
  for (const l of m[0].split(' / ')) assert.ok(app.includes(`${l.includes('-') ? `'${l}'` : l}: { cls:`), `LEVEL に ${l} がありません`);
});

test('用語辞典の項目はそろっている（分類・あわせて読む・読み）', () => {
  const cats = new Set(CATS.map(([c]) => c));
  for (const [id, g] of Object.entries(GLOSSARY)) {
    assert.match(id, /^[a-z0-9-]+$/, id);
    for (const k of ['term', 'yomi', 'cat', 'short', 'body']) assert.ok(g[k], `${id}.${k}`);
    assert.ok(cats.has(g.cat), `${id} の分類 ${g.cat}`);
    assert.ok(g.short.length <= 80, `${id} の一行説明が長すぎます`);
    for (const s of g.see ?? []) {
      assert.ok(GLOSSARY[s], `${id} → ${s} がありません`);
      assert.notEqual(s, id, `${id} が自分を参照しています`);
    }
  }
  for (const [c] of CATS) assert.ok(Object.values(GLOSSARY).some((g) => g.cat === c), `分類 ${c} が空です`);
  assert.ok(Object.keys(GLOSSARY).length >= 40);
});

test('用語辞典の本文の HTML は閉じている', () => {
  for (const [id, g] of Object.entries(GLOSSARY)) {
    for (const tag of ['p', 'ul', 'li', 'table', 'tr', 'b', 'code', 'figure', 'svg']) {
      const open = (g.body.match(new RegExp(`<${tag}[ >]`, 'g')) || []).length;
      const close = (g.body.match(new RegExp(`</${tag}>`, 'g')) || []).length;
      assert.equal(open, close, `${id} の <${tag}>`);
    }
  }
});

test('使っているアイコンはすべて icons.js にある', () => {
  const used = new Set();
  for (const m of app.matchAll(/icon\('([a-zA-Z]+)'/g)) used.add(m[1]);
  for (const m of app.matchAll(/icon: '([a-zA-Z]+)'/g)) used.add(m[1]);
  const tabs = app.match(/const TABS = \[([\s\S]*?)\n\];/)[1];
  for (const m of tabs.matchAll(/'([a-zA-Z]+)'\]/g)) used.add(m[1]);
  const missing = [...used].filter((n) => !ICONS.includes(n));
  assert.deepEqual(missing, []);
});

// 掲載文（listing*.md）は、検索されやすい「ルーター」も意図して書くので対象外
test('表記ルール: 「ルーター」と書かない', () => {
  const files = [['src/app.js', app], ['src/index.html', read('src/index.html')], ...rustFiles, ['catalog/vendors.json', read('src-tauri/catalog/vendors.json')], ['catalog/advisories-manual.json', read('src-tauri/catalog/advisories-manual.json')]];
  for (const f of readdirSync(new URL('store/', root))) if (f.endsWith('.md') && !f.startsWith('listing')) files.push([`store/${f}`, read(`store/${f}`)]);
  for (const [name, text] of files) {
    assert.ok(!/ルーター/.test(text), `${name} に「ルーター」があります`);
  }
  for (const [id, g] of Object.entries(GLOSSARY)) assert.ok(!/ルーター/.test(g.term + g.short + g.body), id);
});

test('表記ルール: 脆弱性は「安全です」「危険です」と言い切らない', () => {
  const adv = read('src-tauri/src/advisory.rs');
  for (const [name, text] of [['app.js', app], ['advisory.rs', adv]]) {
    assert.ok(!/安全です|危険です/.test(text), `${name} に言い切りがあります`);
  }
});

test('初期パスワードを画面・データに載せない', () => {
  const vendors = JSON.parse(read('src-tauri/catalog/vendors.json'));
  for (const v of vendors) {
    const p = `${v.admin.password} ${v.admin.oldPassword}`;
    // 「password」「admin」「1234」のような初期値そのものを書いていないか
    assert.ok(!/「(password|admin|1234|12345678|0000)」/i.test(p), `${v.id} の管理画面パスワード欄に初期値らしきもの`);
  }
});

test('パスワードは画面の状態（S）に入れない', () => {
  const s = app.match(/const S = \{([\s\S]*?)\n\};/)[1];
  assert.ok(!/^\s*(password|passwd|pw|key)\s*:/im.test(s), 'S にパスワードの欄があります');
  assert.match(app, /pwEl\.value = ''/, '送ったあと入力欄を空にしていません');
});

test('外部リンクは open_link（許可リストつき）だけで開く', () => {
  assert.ok(!/window\.open|location\.href\s*=/.test(app));
  assert.ok(!/<a [^>]*href="http/.test(app), 'a href で直接開いています');
});

test('モックの場面一覧（fixtures）は id が重ならず、メーカーは対応表にある', () => {
  const vendors = new Set(JSON.parse(read('src-tauri/catalog/vendors.json')).map((v) => v.id));
  const ids = new Set();
  let n = 0;
  for (const f of readdirSync(new URL('src-tauri/fixtures/routers/', root))) {
    for (const fx of JSON.parse(read(`src-tauri/fixtures/routers/${f}`))) {
      n++;
      assert.ok(!ids.has(fx.id), `id が重なっています: ${fx.id}`);
      ids.add(fx.id);
      if (fx.vendor) assert.ok(vendors.has(fx.vendor), `${fx.id} のメーカー ${fx.vendor}`);
    }
  }
  assert.ok(n >= 40, `場面が少なすぎます（${n}）`);
});

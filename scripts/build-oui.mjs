// MAC アドレスの先頭（OUI）→ メーカー の対応表を src-tauri/catalog/oui.json に書き出す。
// 使い方: npm run data:oui（たまに打ち直してコミットする）
// - IEEE が公開している MA-L 一覧（https://standards-oui.ieee.org/oui/oui.csv）を取り込み、
//   vendors.json の ouiOrgs（組織名の一部・小文字）に当たるものだけ残す
// - アプリは同梱のこの表だけを見る（実行時に外へは問い合わせない）
import { readFileSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const vendors = JSON.parse(readFileSync(join(root, 'src-tauri/catalog/vendors.json'), 'utf8'));
const src = process.argv[2]; // ローカルの oui.csv を渡すとそれを使う

const text = src
  ? readFileSync(src, 'utf8')
  : await (await fetch('https://standards-oui.ieee.org/oui/oui.csv', { headers: { 'user-agent': 'router-setup-data-builder' } })).text();

// CSV（"" で囲まれた欄に , が入る）を1行ずつ読む
function parseLine(l) {
  const out = [];
  let cur = '';
  let q = false;
  for (let i = 0; i < l.length; i++) {
    const c = l[i];
    if (q) {
      if (c === '"' && l[i + 1] === '"') { cur += '"'; i++; }
      else if (c === '"') q = false;
      else cur += c;
    } else if (c === '"') q = true;
    else if (c === ',') { out.push(cur); cur = ''; }
    else cur += c;
  }
  out.push(cur);
  return out;
}

const map = {};
let total = 0;
for (const line of text.split(/\r?\n/).slice(1)) {
  if (!line.trim()) continue;
  const [, hex, org] = parseLine(line);
  if (!/^[0-9A-F]{6}$/i.test(hex || '')) continue;
  total++;
  const o = (org || '').toLowerCase();
  // 単語の頭で当てる（elecom が telecom に当たらないように）
  const v = vendors.find((v) => v.ouiOrgs.some((k) => { const i = o.indexOf(k); return i === 0 || (i > 0 && !/[a-z0-9]/.test(o[i - 1])); }));
  if (v) map[hex.toUpperCase()] = v.id;
}
if (total < 10000) throw new Error(`IEEE の一覧が短すぎます（${total} 行）。取得に失敗した可能性があります`);
const sorted = Object.fromEntries(Object.entries(map).sort(([a], [b]) => a.localeCompare(b)));
const out = { source: 'IEEE MA-L (standards-oui.ieee.org/oui/oui.csv)', fetched: new Date().toISOString().slice(0, 10), oui: sorted };
writeFileSync(join(root, 'src-tauri/catalog/oui.json'), JSON.stringify(out, null, 0) + '\n');
const counts = {};
for (const id of Object.values(sorted)) counts[id] = (counts[id] || 0) + 1;
console.log(`IEEE ${total} 件から ${Object.keys(sorted).length} 件を書き出しました`, counts);

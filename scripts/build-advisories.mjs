// ルータの脆弱性・サポート終了の情報を集めて src-tauri/catalog/advisories.json を作り、署名する。
// 使い方: npm run data:advisories        （NVD の制限で数分かかる）
//         npm run data:advisories -- --sign-only   （advisories.json はそのまま、署名だけ打ち直す）
//
// 集める先
// - NVD API 2.0（JVN 由来の CVE もここに入る）: 機種の CPE（h: / o:*_firmware）とファームウェアの範囲
//   CPE が付いていない新しい CVE は、説明文から型番を拾う
// - CISA KEV（悪用が確認された脆弱性）: その CVE に kev の印を付ける。メモに end-of-life とあればサポート終了の印も
// - advisories-manual.json: メーカーの告知を人が読んで書いたもの（そのまま入れる）
//
// 署名: Ed25519。秘密鍵はリポジトリの外（既定 %USERPROFILE%\.config\router-setup\advisory-signing-key.pem、
//       環境変数 ADVISORY_SIGNING_KEY で変えられる）。無ければ作って、公開鍵を catalog/advisory-pubkey.txt に書く。
//       アプリは公開鍵を埋め込んでいて、同梱分も更新分も署名を確かめてから使う。
import { createPrivateKey, createPublicKey, generateKeyPairSync, sign } from 'node:crypto';
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { homedir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const cat = join(root, 'src-tauri', 'catalog');
const OUT = join(cat, 'advisories.json');
const signOnly = process.argv.includes('--sign-only');

// どのメーカーを、NVD のどの引き方で集めるか
// text: 2026 年ごろから NVD は新しい CVE に CPE を付けない（Deferred / Awaiting Analysis のまま）ことが多く、cpe だけでは漏れる。
//       説明文にこの語があり、CPE がまだ無いものを、説明文の型番で拾う
const SOURCES = [
  { vendor: 'buffalo', cpe: ['buffalo'], keyword: ['BUFFALO'] },
  { vendor: 'nec-aterm', cpe: [], keyword: ['Aterm'] },
  { vendor: 'iodata', cpe: ['iodata', 'i-o_data'], keyword: ['I-O DATA'] },
  { vendor: 'elecom', cpe: ['elecom', 'logitec'], keyword: ['ELECOM', 'Logitec'] },
  { vendor: 'tp-link', cpe: ['tp-link', 'tp-link_technologies', 'mercusys'], keyword: [], text: ['TP-Link', 'Mercusys'] },
  { vendor: 'asus', cpe: ['asus'], keyword: [], text: ['ASUS'] },
  { vendor: 'netgear', cpe: ['netgear'], keyword: [], text: ['NETGEAR'] },
  { vendor: 'yamaha', cpe: ['yamaha'], keyword: [], text: ['Yamaha'] },
  { vendor: 'linksys', cpe: ['linksys', 'belkin'], keyword: [], text: ['Linksys'] },
  { vendor: 'fritz', cpe: ['avm'], keyword: [], text: ['FRITZ!Box'] },
  { vendor: 'd-link', cpe: ['dlink', 'd-link'], keyword: [], text: ['D-Link'] },
  { vendor: 'synology', cpe: ['synology'], keyword: [], text: ['Synology'] },
  { vendor: 'corega', cpe: ['corega'], keyword: ['corega'] },
  { vendor: 'planex', cpe: ['planex'], keyword: ['PLANEX'] },
];
const KEV_VENDORS = { 'tp-link': 'tp-link', netgear: 'netgear', 'd-link': 'd-link', dlink: 'd-link', linksys: 'linksys', asus: 'asus', buffalo: 'buffalo', 'i-o data': 'iodata', elecom: 'elecom', synology: 'synology', avm: 'fritz', yamaha: 'yamaha' };

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const norm = (s) => String(s || '').toUpperCase().replace(/_FIRMWARE$/, '').replace(/[^A-Z0-9]/g, '');

async function getJson(url) {
  for (let i = 0; i < 5; i++) {
    const r = await fetch(url, { headers: { 'user-agent': 'router-setup-data-builder' } });
    if (r.ok) return r.json();
    console.warn(`  ${r.status} ${url} → 待って再試行`);
    await sleep(15000);
  }
  throw new Error(`取得できません: ${url}`);
}

// NVD は鍵なしで 30 秒に 5 回まで
let last = 0;
async function nvd(params) {
  const out = [];
  let start = 0;
  for (;;) {
    const wait = last + 6500 - Date.now();
    if (wait > 0) await sleep(wait);
    last = Date.now();
    const q = new URLSearchParams({ ...params, resultsPerPage: '2000', startIndex: String(start) });
    const j = await getJson(`https://services.nvd.nist.gov/rest/json/cves/2.0?${q}`);
    out.push(...j.vulnerabilities.map((v) => v.cve));
    start += j.resultsPerPage;
    if (start >= j.totalResults || j.resultsPerPage === 0) break;
  }
  return out;
}

// 説明文から型番らしいものを拾う（英字と数字が両方ある 4 文字以上。CVE 番号や版数は除く）
function modelsFromText(text) {
  const out = new Set();
  for (const m of text.matchAll(/\b([A-Z][A-Z0-9]*(?:[-\/][A-Z0-9]+)*)\b/g)) {
    const t = m[1];
    if (t.length < 4 || !/\d/.test(t) || !/[A-Z]/.test(t)) continue;
    if (/^(CVE|CWE|CVSS|JVN|HTTP|HTTPS|TCP|UDP|IPV\d|SHA\d+|MD5|RFC\d+|WPA\d?|WPS|DNS|TR\d+|X\d+|V\d+)/.test(t)) continue;
    for (const part of t.split('/')) if (part.length >= 4 && /\d/.test(part) && /[A-Z]/.test(part)) out.add(part);
  }
  return [...out];
}

// CPE がまだ付いていない、そのメーカーの CVE か（Linux カーネルのドライバの話は機種の話ではないので除く）
function isUnanalyzed(cve, word) {
  const desc = (cve.descriptions.find((d) => d.lang === 'en') || {}).value || '';
  return !cve.configurations?.length && !/^In the Linux kernel/i.test(desc) && desc.toUpperCase().includes(word.toUpperCase());
}

function severity(cve) {
  const m = cve.metrics || {};
  const v = (m.cvssMetricV40 || m.cvssMetricV31 || m.cvssMetricV30 || [])[0]?.cvssData?.baseSeverity || (m.cvssMetricV2 || [])[0]?.baseSeverity;
  return v ? v.toLowerCase() : null;
}

// configurations から、機種ごとの「この版より前が対象」を取り出す
function modelsFromConfig(cve, cpeVendors) {
  const res = new Map();
  const add = (model, info) => {
    const k = norm(model);
    if (!k || k.length < 3) return;
    const cur = res.get(k) || { model: model.replace(/_firmware$/, '').replace(/_/g, ' ').toUpperCase() };
    Object.assign(cur, info);
    res.set(k, cur);
  };
  const walk = (nodes) => {
    for (const n of nodes || []) {
      for (const c of n.cpeMatch || []) {
        const p = c.criteria.split(':');
        const [part, vendor, product, version] = [p[2], p[3], p[4], p[5]];
        if (!cpeVendors.includes(vendor)) continue;
        if (part === 'o' && c.vulnerable) {
          const info = {};
          if (c.versionEndExcluding) info.fixed = c.versionEndExcluding;
          if (c.versionEndIncluding) info.upTo = c.versionEndIncluding;
          if (!c.versionEndExcluding && !c.versionEndIncluding && version && version !== '*' && version !== '-') info.exact = [version];
          add(product, info);
        } else if (part === 'h') {
          add(product, {});
        }
      }
    }
  };
  for (const cfg of cve.configurations || []) walk(cfg.nodes);
  // 同じ機種の h: と o:*_firmware をまとめた結果、exact が複数になることがある
  return [...res.values()];
}

async function build() {
  console.log('CISA KEV を取得…');
  const kev = await getJson('https://www.cisa.gov/sites/default/files/feeds/known_exploited_vulnerabilities.json');
  const kevMap = new Map(kev.vulnerabilities.map((v) => [v.cveID, v]));
  const manual = JSON.parse(readFileSync(join(cat, 'advisories-manual.json'), 'utf8'));
  const byCve = new Map();
  for (const s of SOURCES) {
    const found = [];
    for (const c of s.cpe) found.push(...(await nvd({ virtualMatchString: `cpe:2.3:h:${c}` })));
    for (const k of s.keyword) found.push(...(await nvd({ keywordSearch: k })));
    for (const k of s.text || []) found.push(...(await nvd({ keywordSearch: k })).filter((c) => isUnanalyzed(c, k)));
    let n = 0;
    for (const cve of found) {
      if (byCve.has(cve.id) || cve.vulnStatus === 'Rejected') continue;
      const desc = (cve.descriptions.find((d) => d.lang === 'en') || {}).value || '';
      let models = modelsFromConfig(cve, s.cpe);
      if (!models.length) {
        // キーワードで拾ったものは、メーカー名が説明文にあるものだけ
        if (s.keyword.length && !s.keyword.some((k) => desc.toUpperCase().includes(k.toUpperCase()))) continue;
        models = modelsFromText(desc).map((m) => ({ model: m }));
      }
      if (!models.length) continue;
      const k = kevMap.get(cve.id);
      const jvn = (cve.references || []).map((r) => r.url).find((u) => /jvn\.jp\/(jp\/)?(JVN|vu\/JVNVU)/i.test(u));
      byCve.set(cve.id, {
        id: cve.id,
        vendor: s.vendor,
        title: desc.slice(0, 300),
        published: cve.published.slice(0, 10),
        severity: severity(cve),
        eol: !!(k && /end[- ]of[- ]life|\bEoL\b|end[- ]of[- ]service/i.test(`${k.notes} ${k.requiredAction} ${k.shortDescription}`)),
        kev: !!k,
        kevAdded: k?.dateAdded ?? null,
        cves: [cve.id],
        url: `https://nvd.nist.gov/vuln/detail/${cve.id}`,
        jvn: jvn ?? null,
        source: k ? 'CISA KEV / NVD' : 'NVD',
        models,
      });
      n++;
    }
    console.log(`${s.vendor}: ${found.length} 件中 ${n} 件`);
  }
  // KEV にあって NVD の引き方で漏れたもの（product 名から型番を拾う）
  for (const v of kev.vulnerabilities) {
    const vendor = KEV_VENDORS[v.vendorProject.toLowerCase()];
    if (!vendor || byCve.has(v.cveID)) continue;
    const models = modelsFromText(`${v.product} ${v.shortDescription}`.toUpperCase()).map((m) => ({ model: m }));
    if (!models.length) continue;
    byCve.set(v.cveID, {
      id: v.cveID, vendor, title: v.shortDescription.slice(0, 300), published: v.dateAdded, severity: null,
      eol: /end[- ]of[- ]life|\bEoL\b/i.test(`${v.notes} ${v.requiredAction}`), kev: true, kevAdded: v.dateAdded,
      cves: [v.cveID], url: `https://nvd.nist.gov/vuln/detail/${v.cveID}`, jvn: null, source: 'CISA KEV', models,
    });
  }
  const advisories = [...manual.advisories, ...[...byCve.values()].sort((a, b) => b.published.localeCompare(a.published))];
  const data = {
    version: 1,
    generated: new Date().toISOString().slice(0, 10),
    sources: ['NVD API 2.0', 'CISA Known Exploited Vulnerabilities', 'メーカーの告知（advisories-manual.json）'],
    vendorEol: manual.vendorEol,
    advisories,
  };
  writeFileSync(OUT, JSON.stringify(data) + '\n');
  console.log(`書き出し: ${advisories.length} 件（KEV ${advisories.filter((a) => a.kev).length} 件）`);
}

function keyPath() {
  return process.env.ADVISORY_SIGNING_KEY || join(homedir(), '.config', 'router-setup', 'advisory-signing-key.pem');
}

function signFile() {
  const kp = keyPath();
  if (!existsSync(kp)) {
    mkdirSync(dirname(kp), { recursive: true });
    const { privateKey } = generateKeyPairSync('ed25519');
    writeFileSync(kp, privateKey.export({ type: 'pkcs8', format: 'pem' }), { mode: 0o600 });
    console.log(`署名鍵を作りました: ${kp}（リポジトリに入れない・なくさない）`);
  }
  const priv = createPrivateKey(readFileSync(kp));
  const pubDer = createPublicKey(priv).export({ type: 'spki', format: 'der' });
  const pubHex = Buffer.from(pubDer.subarray(pubDer.length - 32)).toString('hex');
  const pubFile = join(cat, 'advisory-pubkey.txt');
  if (existsSync(pubFile) && readFileSync(pubFile, 'utf8').trim() !== pubHex) {
    throw new Error('鍵が catalog/advisory-pubkey.txt と合いません。別の鍵で署名しようとしていませんか？');
  }
  writeFileSync(pubFile, pubHex + '\n');
  const body = readFileSync(OUT);
  writeFileSync(OUT + '.sig', sign(null, body, priv).toString('hex') + '\n');
  console.log(`署名しました（公開鍵 ${pubHex.slice(0, 16)}…）`);
}

if (!signOnly) await build();
signFile();

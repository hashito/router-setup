//! 脆弱性・サポート終了の情報（catalog/advisories.json）と、ルータとの照合
//!
//! - データは scripts/build-advisories.mjs が NVD・CISA KEV・メーカーの告知から作り、Ed25519 で署名する
//! - アプリには作った時点のデータを同梱（署名つき）。新しい情報は infostock のルータ脆弱性フィード
//!   （NVD・CISA KEV を毎日集めたもの）の機種別一覧を固定の URL から HTTPS で取り、同梱データに足して使う
//! - 機種名を外へ送らない（データを丸ごと取ってきて、このパソコンの中で照合する）
//! - 表示は言い過ぎない: 「該当なし」は「公開情報が見つからない」であって「安全」ではない
use ed25519_dalek::{Signature, VerifyingKey};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

/// 新しい情報を取る場所（infostock のルータ脆弱性フィード・機種別一覧）
pub const UPDATE_URL: &str = "https://infostock.autoarticles.net/api/router-vuln/models.json";
/// フィードの署名（同梱データと同じ Ed25519 鍵。infostock の build が打つ）
pub const UPDATE_SIG_URL: &str =
    "https://infostock.autoarticles.net/api/router-vuln/models.json.sig";
/// 取ってきたフィードを保存するファイル名（data_dir() の中）
const ONLINE_FILE: &str = "router-vuln-models.json";
const ONLINE_SIG_FILE: &str = "router-vuln-models.json.sig";
/// これより大きいものは受け取らない（いまは約 0.5 MB）
const MAX_FEED_BYTES: usize = 16 * 1024 * 1024;
pub const ONLINE_SOURCE: &str = "infostock（NVD・CISA KEV を毎日収集）";
/// これより古いデータは「情報が古いかも」と出す
pub const STALE_DAYS: i64 = 120;

const BUNDLED: &[u8] = include_bytes!("../catalog/advisories.json");
const BUNDLED_SIG: &str = include_str!("../catalog/advisories.json.sig");
const PUBKEY: &str = include_str!("../catalog/advisory-pubkey.txt");

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct ModelRange {
    pub model: String,
    /// この版で直った（これより前が対象）
    pub fixed: Option<String>,
    /// この版まで対象
    pub up_to: Option<String>,
    /// この版が対象（NVD の個別指定）
    pub exact: Option<Vec<String>>,
    /// 修正版が出ない
    pub no_fix: bool,
    /// 自動更新で直る
    pub auto: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Advisory {
    pub id: String,
    pub vendor: String,
    pub title: String,
    pub published: String,
    pub checked: Option<String>,
    pub severity: Option<String>,
    pub eol: bool,
    pub kev: bool,
    pub kev_added: Option<String>,
    pub cves: Vec<String>,
    pub url: String,
    pub jvn: Option<String>,
    pub source: String,
    pub models: Vec<ModelRange>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct VendorEol {
    pub vendor: String,
    pub note: String,
    pub checked: String,
    pub url: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Db {
    pub version: u32,
    pub generated: String,
    pub sources: Vec<String>,
    pub vendor_eol: Vec<VendorEol>,
    pub advisories: Vec<Advisory>,
}

// ---------- 署名と読み込み ----------

fn hex(s: &str) -> Option<Vec<u8>> {
    let s = s.trim();
    if s.len() % 2 != 0 {
        return None;
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok())
        .collect()
}

pub fn verify_with(key_hex: &str, data: &[u8], sig_hex: &str) -> bool {
    let (Some(k), Some(s)) = (hex(key_hex), hex(sig_hex)) else {
        return false;
    };
    let (Ok(k), Ok(s)) = (
        <[u8; 32]>::try_from(k.as_slice()),
        <[u8; 64]>::try_from(s.as_slice()),
    ) else {
        return false;
    };
    let Ok(vk) = VerifyingKey::from_bytes(&k) else {
        return false;
    };
    vk.verify_strict(data, &Signature::from_bytes(&s)).is_ok()
}

pub fn verify(data: &[u8], sig_hex: &str) -> bool {
    verify_with(PUBKEY, data, sig_hex)
}

pub fn parse(data: &[u8]) -> Result<Db, String> {
    let db: Db =
        serde_json::from_slice(data).map_err(|e| format!("データの形が正しくありません: {e}"))?;
    if db.version != 1 {
        return Err(format!("対応していないデータの版です: {}", db.version));
    }
    Ok(db)
}

pub fn data_dir() -> PathBuf {
    if crate::mock::enabled() {
        return std::env::temp_dir().join("router-setup-mock-data");
    }
    std::env::var("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|_| std::env::temp_dir())
        .join("jp.hashito.routersetup")
}

struct Loaded {
    db: Arc<Db>,
    origin: &'static str,
}

static CUR: Mutex<Option<Arc<Loaded>>> = Mutex::new(None);

// ---------- infostock のフィード ----------

#[derive(Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct FeedFirmware {
    pub version: Option<String>,
    pub end_including: Option<String>,
    pub end_excluding: Option<String>,
}

#[derive(Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct FeedCve {
    pub cve_id: String,
    pub firmware: Vec<FeedFirmware>,
    pub severity: Option<String>,
    pub kev: bool,
    pub published_at: String,
    pub summary: String,
}

#[derive(Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct FeedModel {
    pub vendor: String,
    pub model: String,
    pub cves: Vec<FeedCve>,
}

#[derive(Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Feed {
    pub feed: String,
    pub updated_at: String,
    pub models: Vec<FeedModel>,
}

/// フィードのメーカー表記を、アプリのメーカー id（catalog/vendors.json）に直す。アプリに無いメーカーは None
pub fn vendor_key(v: &str) -> Option<&'static str> {
    let k: String = v
        .to_ascii_lowercase()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect();
    Some(match k.as_str() {
        "tplink" => "tp-link",
        "netgear" => "netgear",
        "dlink" => "d-link",
        "linksys" => "linksys",
        "asus" | "asustek" => "asus",
        "buffalo" => "buffalo",
        "yamaha" => "yamaha",
        "nec" | "necaterm" | "aterm" => "nec-aterm",
        "elecom" => "elecom",
        "iodata" => "iodata",
        "synology" => "synology",
        "avm" | "fritz" => "fritz",
        "planex" => "planex",
        "corega" => "corega",
        "apple" => "apple",
        "google" => "google",
        _ => return None,
    })
}

fn is_cve(s: &str) -> bool {
    s.len() <= 20
        && s.starts_with("CVE-")
        && s.as_bytes()[4..]
            .iter()
            .all(|c| c.is_ascii_digit() || *c == b'-')
}

pub fn parse_feed(data: &[u8]) -> Result<Feed, String> {
    if data.len() > MAX_FEED_BYTES {
        return Err("データが大きすぎるので使いませんでした".into());
    }
    let f: Feed =
        serde_json::from_slice(data).map_err(|e| format!("データの形が正しくありません: {e}"))?;
    let Some(d) = days(f.updated_at.get(..10).unwrap_or("")) else {
        return Err("ルータの脆弱性データではありませんでした".into());
    };
    if f.feed != "router-vuln" {
        return Err("ルータの脆弱性データではありませんでした".into());
    }
    // 日付が先のデータを受け取ると、以後の正しい更新が「古い」と断られてしまうので使わない
    if d > today() + 1 {
        return Err("日付が先になっているデータなので使いませんでした".into());
    }
    Ok(f)
}

/// フィードを、照合に使う形（Advisory）に直す。1 メーカー × 1 CVE で 1 件
pub fn feed_advisories(f: &Feed) -> Vec<Advisory> {
    let mut out: Vec<Advisory> = Vec::new();
    for m in &f.models {
        let Some(vendor) = vendor_key(&m.vendor) else {
            continue;
        };
        if m.model.trim().is_empty() {
            continue;
        }
        for c in m.cves.iter().filter(|c| is_cve(&c.cve_id)) {
            let ranges: Vec<ModelRange> = if c.firmware.is_empty() {
                vec![ModelRange {
                    model: m.model.clone(),
                    ..Default::default()
                }]
            } else {
                c.firmware
                    .iter()
                    .map(|w| ModelRange {
                        model: m.model.clone(),
                        fixed: w.end_excluding.clone(),
                        up_to: if w.end_excluding.is_none() {
                            w.end_including.clone()
                        } else {
                            None
                        },
                        exact: w
                            .version
                            .clone()
                            .filter(|_| w.end_excluding.is_none() && w.end_including.is_none())
                            .map(|v| vec![v]),
                        ..Default::default()
                    })
                    .collect()
            };
            if let Some(a) = out
                .iter_mut()
                .find(|a| a.vendor == vendor && a.id == c.cve_id)
            {
                a.models.extend(ranges);
                continue;
            }
            out.push(Advisory {
                id: c.cve_id.clone(),
                vendor: vendor.into(),
                title: c.summary.chars().take(300).collect(),
                published: c.published_at.get(..10).unwrap_or("").into(),
                severity: c.severity.as_ref().map(|s| s.to_ascii_lowercase()),
                kev: c.kev,
                cves: vec![c.cve_id.clone()],
                url: format!("https://nvd.nist.gov/vuln/detail/{}", c.cve_id),
                source: "NVD（infostock）".into(),
                models: ranges,
                ..Default::default()
            });
        }
    }
    out
}

/// 同梱データにフィードを足す。同梱データにすでにある（同じメーカー・同じ CVE の）ものは同梱側を使う
pub fn merge(base: &Db, f: &Feed) -> Db {
    let mut db = base.clone();
    let have: std::collections::HashSet<(String, String)> = base
        .advisories
        .iter()
        .flat_map(|a| a.cves.iter().map(move |c| (a.vendor.clone(), c.clone())))
        .collect();
    db.advisories.extend(
        feed_advisories(f)
            .into_iter()
            .filter(|a| !have.contains(&(a.vendor.clone(), a.id.clone()))),
    );
    let d = f.updated_at.get(..10).unwrap_or("").to_string();
    if d > db.generated {
        db.generated = d;
    }
    if !db.sources.iter().any(|s| s == ONLINE_SOURCE) {
        db.sources.push(ONLINE_SOURCE.into());
    }
    db
}

fn load_online() -> Option<Feed> {
    let dir = data_dir();
    let data = std::fs::read(dir.join(ONLINE_FILE)).ok()?;
    let sig = std::fs::read_to_string(dir.join(ONLINE_SIG_FILE)).unwrap_or_default();
    if !feed_signed(&data, &sig) {
        return None;
    }
    parse_feed(&data).ok()
}

/// フィードの署名が合うか。署名が無い・合わないものは使わない（同梱データだけに戻る）。
/// モックモード（手元のシミュレータ相手）だけは署名を見ない
fn feed_signed(data: &[u8], sig: &str) -> bool {
    crate::mock::enabled() || verify(data, sig.trim())
}

fn current() -> Arc<Loaded> {
    let mut g = CUR.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(l) = g.as_ref() {
        return l.clone();
    }
    let bundled = if verify(BUNDLED, BUNDLED_SIG) {
        parse(BUNDLED).ok()
    } else {
        None
    };
    let l = match (bundled, load_online()) {
        (b, Some(f)) => Loaded {
            db: Arc::new(merge(&b.unwrap_or_default(), &f)),
            origin: "updated",
        },
        (Some(b), None) => Loaded {
            db: Arc::new(b),
            origin: "bundled",
        },
        (None, None) => Loaded {
            db: Arc::new(Db::default()),
            origin: "none",
        },
    };
    let l = Arc::new(l);
    *g = Some(l.clone());
    l
}

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct DataInfo {
    pub generated: String,
    pub origin: String,
    pub count: usize,
    pub stale: bool,
    pub sources: Vec<String>,
}

pub fn info() -> DataInfo {
    let l = current();
    DataInfo {
        generated: l.db.generated.clone(),
        origin: l.origin.into(),
        count: l.db.advisories.len(),
        stale: is_stale(&l.db.generated),
        sources: l.db.sources.clone(),
    }
}

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct UpdateResult {
    pub ok: bool,
    pub updated: bool,
    pub message: String,
    pub info: DataInfo,
}

/// 新しい情報を取りに行く（形が正しくないもの・大きすぎるものは捨てる）
pub fn update() -> UpdateResult {
    let got = if crate::mock::enabled() {
        crate::mock::client_feed().map(|d| (d, String::new()))
    } else {
        download(UPDATE_URL).and_then(|d| {
            let sig = download(UPDATE_SIG_URL)?;
            Ok((d, String::from_utf8_lossy(&sig).to_string()))
        })
    };
    let (data, sig) = match got {
        Ok(x) => x,
        Err(e) => {
            return UpdateResult {
                message: e,
                info: info(),
                ..Default::default()
            }
        }
    };
    if !feed_signed(&data, &sig) {
        return UpdateResult {
            message: "データの署名が合わないので使いませんでした（いまのデータのままです）".into(),
            info: info(),
            ..Default::default()
        };
    }
    let feed = match parse_feed(&data) {
        Ok(f) => f,
        Err(e) => {
            return UpdateResult {
                message: e,
                info: info(),
                ..Default::default()
            }
        }
    };
    if load_online().is_some_and(|old| old.updated_at >= feed.updated_at) {
        return UpdateResult {
            ok: true,
            message: format!("いまのデータ（{}）が最新です", info().generated),
            info: info(),
            ..Default::default()
        };
    }
    let dir = data_dir();
    if let Err(e) = std::fs::create_dir_all(&dir)
        .and_then(|_| std::fs::write(dir.join(ONLINE_FILE), &data))
        .and_then(|_| std::fs::write(dir.join(ONLINE_SIG_FILE), sig.trim()))
    {
        return UpdateResult {
            message: format!("保存できませんでした: {e}"),
            info: info(),
            ..Default::default()
        };
    }
    *CUR.lock().unwrap_or_else(|e| e.into_inner()) = None;
    let date = feed.updated_at.get(..10).unwrap_or("").to_string();
    UpdateResult {
        ok: true,
        updated: true,
        message: format!("{date} のデータに更新しました"),
        info: info(),
    }
}

fn download(url: &str) -> Result<Vec<u8>, String> {
    let j = std::env::temp_dir().join(format!("router-setup-feed-{}.json", std::process::id()));
    let script = format!(
        "$ProgressPreference='SilentlyContinue';[Net.ServicePointManager]::SecurityProtocol=[Net.SecurityProtocolType]::Tls12;Invoke-WebRequest -UseBasicParsing -MaximumRedirection 0 -TimeoutSec 30 -Uri {} -OutFile {}",
        crate::win::ps_quote(url),
        crate::win::ps_quote(&j.to_string_lossy()),
    );
    let r = crate::win::powershell(&script);
    let out = std::fs::read(&j);
    let _ = std::fs::remove_file(&j);
    r.map_err(|e| format!("取得できませんでした: {}", crate::model::clean_text(&e)))?;
    out.map_err(|_| "取得できませんでした".into())
}

// ---------- 日付と版の比べ方 ----------

/// "YYYY-MM-DD" → 1970-01-01 からの日数
pub fn days(date: &str) -> Option<i64> {
    let mut it = date.get(..10)?.split('-');
    let (y, m, d): (i64, i64, i64) = (
        it.next()?.parse().ok()?,
        it.next()?.parse().ok()?,
        it.next()?.parse().ok()?,
    );
    let (y, m) = if m <= 2 { (y - 1, m + 12) } else { (y, m) };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (m - 3) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146097 + doe - 719468)
}

pub fn today() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64 / 86400)
        .unwrap_or(0)
}

pub fn is_stale(generated: &str) -> bool {
    days(generated)
        .map(|d| today() - d > STALE_DAYS)
        .unwrap_or(true)
}

/// "v1.07"・"3.0.0.4.386_51665" などを数字の並びにする。数字と区切りだけのときに限る
pub fn version_parts(v: &str) -> Option<Vec<u64>> {
    let v = v.trim().trim_start_matches(['v', 'V']).replace('_', ".");
    if v.is_empty() || !v.chars().all(|c| c.is_ascii_digit() || c == '.') || !v.contains('.') {
        return None;
    }
    v.split('.').map(|p| p.parse().ok()).collect()
}

/// a < b なら Less。比べられない形なら None（「分からない」と扱う）
pub fn cmp_version(a: &str, b: &str) -> Option<std::cmp::Ordering> {
    let (x, y) = (version_parts(a)?, version_parts(b)?);
    if x.len().abs_diff(y.len()) > 1 {
        return None; // 桁の数がまるで違うものは別の付け方
    }
    let n = x.len().max(y.len());
    for i in 0..n {
        let (p, q) = (
            x.get(i).copied().unwrap_or(0),
            y.get(i).copied().unwrap_or(0),
        );
        if p != q {
            return Some(p.cmp(&q));
        }
    }
    Some(std::cmp::Ordering::Equal)
}

// ---------- 照合 ----------

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Finding {
    pub id: String,
    /// kev / eol / update / check
    pub level: String,
    /// affected / unknown
    pub status: String,
    pub title: String,
    /// 原文（英語のことがある）
    pub detail: String,
    pub severity: Option<String>,
    pub kev: bool,
    pub eol: bool,
    pub no_fix: bool,
    pub fixed: Option<String>,
    pub auto: bool,
    pub cves: Vec<String>,
    pub url: String,
    pub jvn: Option<String>,
    pub source: String,
    pub published: String,
}

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    /// kev / eol / update / check / none / no-model / no-vendor
    pub level: String,
    pub headline: String,
    pub message: String,
    pub vendor: Option<String>,
    pub model: Option<String>,
    pub firmware: Option<String>,
    pub findings: Vec<Finding>,
    /// 版が新しくて対象外になったもの
    pub fixed_count: usize,
    /// このメーカーの全機種で公表されているもの（機種が分からないとき用）
    pub vendor_count: usize,
    pub vendor_eol: Option<VendorEol>,
    pub data: DataInfo,
}

fn rank(l: &str) -> u8 {
    match l {
        "kev" => 4,
        "eol" => 3,
        "update" => 2,
        "check" => 1,
        _ => 0,
    }
}

fn severity_ja(s: Option<&str>) -> &'static str {
    match s {
        Some("critical") => "緊急度がとても高い",
        Some("high") => "緊急度が高い",
        Some("medium") => "緊急度が中くらいの",
        Some("low") => "緊急度が低い",
        _ => "",
    }
}

pub fn check(vendor: Option<&str>, model: Option<&str>, firmware: Option<&str>) -> Report {
    let l = current();
    check_with(&l.db, vendor, model, firmware, info())
}

pub fn check_with(
    db: &Db,
    vendor: Option<&str>,
    model: Option<&str>,
    firmware: Option<&str>,
    data: DataInfo,
) -> Report {
    let mut r = Report {
        vendor: vendor.map(String::from),
        model: model.map(String::from),
        firmware: firmware
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty()),
        data,
        ..Default::default()
    };
    let Some(vendor) = vendor else {
        r.level = "no-vendor".into();
        r.headline = "メーカーが分からないので確かめられませんでした".into();
        r.message = "メーカーと機種を選ぶと、公表されている脆弱性を確かめられます。".into();
        return r;
    };
    r.vendor_eol = db.vendor_eol.iter().find(|e| e.vendor == vendor).cloned();
    r.vendor_count = db.advisories.iter().filter(|a| a.vendor == vendor).count();
    let key = model.map(crate::model::norm_model).filter(|m| m.len() >= 3);
    if let Some(key) = &key {
        for a in db.advisories.iter().filter(|a| a.vendor == vendor) {
            let Some(m) = a
                .models
                .iter()
                .find(|m| crate::model::norm_model(&m.model) == *key)
            else {
                continue;
            };
            let fw = r.firmware.as_deref();
            // affected / fixed / unknown
            let status = if m.no_fix {
                "affected"
            } else if let Some(f) = &m.fixed {
                match fw.and_then(|v| cmp_version(v, f)) {
                    Some(std::cmp::Ordering::Less) => "affected",
                    Some(_) => "fixed",
                    None => "unknown",
                }
            } else if let Some(u) = &m.up_to {
                match fw.and_then(|v| cmp_version(v, u)) {
                    Some(std::cmp::Ordering::Greater) => "fixed",
                    Some(_) => "affected",
                    None => "unknown",
                }
            } else if let (Some(ex), Some(v)) = (&m.exact, fw) {
                if ex.iter().any(|e| {
                    cmp_version(e, v) == Some(std::cmp::Ordering::Equal)
                        || e.eq_ignore_ascii_case(v)
                }) {
                    "affected"
                } else {
                    "unknown"
                }
            } else {
                "unknown"
            };
            if status == "fixed" {
                r.fixed_count += 1;
                continue;
            }
            let level = if a.kev {
                "kev"
            } else if a.eol || m.no_fix {
                "eol"
            } else if m.fixed.is_some() {
                "update"
            } else {
                "check"
            };
            let is_ja = a.title.chars().any(|c| c as u32 > 0x3000);
            let title = if is_ja {
                a.title.clone()
            } else {
                format!(
                    "{}脆弱性（{}）",
                    severity_ja(a.severity.as_deref()),
                    a.cves.first().cloned().unwrap_or_else(|| a.id.clone())
                )
            };
            r.findings.push(Finding {
                id: a.id.clone(),
                level: level.into(),
                status: status.into(),
                title,
                detail: if is_ja {
                    String::new()
                } else {
                    a.title.clone()
                },
                severity: a.severity.clone(),
                kev: a.kev,
                eol: a.eol,
                no_fix: m.no_fix,
                fixed: m.fixed.clone(),
                auto: m.auto,
                cves: a.cves.clone(),
                url: a.url.clone(),
                jvn: a.jvn.clone(),
                source: a.source.clone(),
                published: a.published.clone(),
            });
        }
    }
    r.findings.sort_by(|a, b| {
        rank(&b.level)
            .cmp(&rank(&a.level))
            .then((b.status == "affected").cmp(&(a.status == "affected")))
            .then(b.published.cmp(&a.published))
    });
    let top = r.findings.first().map(|f| f.level.clone());
    let eol_vendor = r.vendor_eol.is_some();
    r.level = match (top.as_deref(), eol_vendor) {
        (Some("kev"), _) => "kev",
        (Some("eol"), _) | (_, true) => "eol",
        (Some(x), _) => x,
        (None, _) if key.is_none() => "no-model",
        (None, _) => "none",
    }
    .into();
    let n = r.findings.len();
    let (h, m) = match r.level.as_str() {
        "kev" => (
            "悪用が確認されている脆弱性があります".to_string(),
            "実際の攻撃に使われている脆弱性が、この機種で公表されています。ファームウェアを最新にするか、修正が出ていない場合は買い替えを強くおすすめします。".to_string(),
        ),
        "eol" => (
            "修正が出ない脆弱性・サポート終了の情報があります".to_string(),
            if eol_vendor && n == 0 {
                r.vendor_eol.as_ref().map(|e| e.note.clone()).unwrap_or_default()
            } else {
                "サポートが終わっていて、修正のファームウェアが出ない（または出ない可能性がある）脆弱性があります。買い替えを考えましょう。それまでは管理画面のパスワードと Wi-Fi の暗号化キーを、初期値ではない強いものにしておきます。".to_string()
            },
        ),
        "update" => {
            ("ファームウェアを更新すると直る脆弱性があります".to_string(), "公表されている脆弱性は、新しいファームウェアで直っています。管理画面でいまの版を見て、古ければ更新しましょう。".to_string())
        }
        "check" => (
            "この機種について公表された脆弱性があります".to_string(),
            "どの版で直ったかがデータに無いものです。メーカーのサポートページで、最新のファームウェアになっているか確かめましょう。".to_string(),
        ),
        "no-model" => (
            "機種が分からないので確かめられませんでした".to_string(),
            format!("このメーカーの機種で公表されている情報は {} 件あります。機種名を選ぶと、当てはまるものだけ確かめられます。", r.vendor_count),
        ),
        _ => (
            "公表されている脆弱性は見つかりませんでした".to_string(),
            "このアプリのデータには、この機種の情報がありませんでした。安全という意味ではないので、ファームウェアはときどき最新にしましょう。".to_string(),
        ),
    };
    r.headline = h;
    r.message = m;
    if r.level != "none"
        && r.level != "no-model"
        && r.firmware.is_none()
        && r.findings.iter().any(|f| f.status == "unknown")
    {
        r.message
            .push_str(" ファームウェアの版を入れると、当てはまるものだけに絞れます。");
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};

    #[test]
    fn bundled_data_is_signed_and_parses() {
        assert!(
            verify(BUNDLED, BUNDLED_SIG),
            "同梱データの署名が合いません（npm run data:advisories -- --sign-only）"
        );
        let db = parse(BUNDLED).unwrap();
        assert!(db.advisories.len() > 100);
        assert!(days(&db.generated).is_some());
        // 悪用が確認された TP-Link の脆弱性（CISA KEV 2025-09 追加）が入っている
        assert!(db.advisories.iter().any(|a| a.kev && a.vendor == "tp-link"));
    }

    #[test]
    fn tampered_data_is_rejected() {
        let sk = SigningKey::from_bytes(&[7u8; 32]);
        let pk: String = sk
            .verifying_key()
            .to_bytes()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        let data = br#"{"version":1,"generated":"2026-01-01","advisories":[]}"#;
        let sig: String = sk
            .sign(data)
            .to_bytes()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        assert!(verify_with(&pk, data, &sig));
        let mut bad = data.to_vec();
        bad[20] = b'9';
        assert!(!verify_with(&pk, &bad, &sig));
        assert!(!verify_with(&pk, data, "00"));
        // 本物の鍵ではテスト用の署名は通らない
        assert!(!verify(data, &sig));
    }

    #[test]
    fn feed_is_converted_and_merged() {
        let f = parse_feed(include_bytes!(
            "../catalog/fixtures/router-vuln-models.json"
        ))
        .unwrap();
        let adv = feed_advisories(&f);
        // アプリに無いメーカー（Tenda）は入らない。dlink は d-link に直る
        assert_eq!(adv.len(), 2);
        let tp = adv.iter().find(|a| a.vendor == "tp-link").unwrap();
        assert!(tp.kev && tp.severity.as_deref() == Some("critical"));
        assert_eq!(tp.models[0].fixed.as_deref(), Some("1.0.5"));
        let dl = adv.iter().find(|a| a.vendor == "d-link").unwrap();
        assert_eq!(dl.models.len(), 2);
        assert_eq!(dl.models[0].exact.as_ref().unwrap()[0], "1.20B05");
        assert_eq!(dl.models[1].up_to.as_deref(), Some("1.30"));

        // 日付は新しいほうを使う（同梱データを作り直しても落ちないよう、日付はここで決める）
        let mut base = parse(BUNDLED).unwrap();
        base.generated = "2026-12-31".into();
        assert_eq!(merge(&base, &f).generated, "2026-12-31");
        base.generated = "2026-01-01".into();
        let db = merge(&base, &f);
        assert_eq!(db.advisories.len(), base.advisories.len() + 2);
        assert_eq!(db.generated, "2026-11-27");
        assert!(db.sources.iter().any(|s| s == ONLINE_SOURCE));
        // 照合: 修正版より前は KEV、修正版からは当てはまらない
        let r = check_with(
            &db,
            Some("tp-link"),
            Some("Archer C50"),
            Some("1.0.4"),
            DataInfo::default(),
        );
        assert_eq!(r.level, "kev");
        let r = check_with(
            &db,
            Some("tp-link"),
            Some("Archer C50"),
            Some("1.0.5"),
            DataInfo::default(),
        );
        assert!(r.findings.iter().all(|x| x.id != "CVE-2099-0001"));
        // 2 回足しても増えない
        assert_eq!(merge(&db, &f).advisories.len(), db.advisories.len());
    }

    #[test]
    fn bad_feeds_are_rejected() {
        assert!(parse_feed(b"<html></html>").is_err());
        assert!(parse_feed(br#"{"feed":"cve","updatedAt":"2026-11-27","models":[]}"#).is_err());
        assert!(parse_feed(br#"{"feed":"router-vuln","updatedAt":"x","models":[]}"#).is_err());
        let f = parse_feed(br#"{"feed":"router-vuln","updatedAt":"2026-11-27","models":[{"vendor":"TP-Link","model":"A1","cves":[{"cveId":"javascript:alert(1)"}]}]}"#).unwrap();
        assert!(feed_advisories(&f).is_empty());
        assert_eq!(vendor_key("D-Link"), Some("d-link"));
        assert_eq!(vendor_key("TOTOLINK"), None);
        // 日付が先のものは捨てる（以後の更新が止まらないように）
        assert!(
            parse_feed(br#"{"feed":"router-vuln","updatedAt":"2099-01-01","models":[]}"#).is_err()
        );
    }

    #[test]
    fn unsigned_feeds_are_not_used() {
        let data = include_bytes!("../catalog/fixtures/router-vuln-models.json");
        assert!(!feed_signed(data, ""));
        assert!(!feed_signed(data, BUNDLED_SIG));
        assert!(!feed_signed(data, &"00".repeat(64)));
    }

    /// 本物のフィード（infostock）を取って読めるか。ネットが要るので `cargo test -- --ignored` のときだけ
    #[test]
    #[ignore]
    fn live_feed_parses() {
        let data = download(UPDATE_URL).expect("取得");
        let sig = download(UPDATE_SIG_URL).expect("署名の取得");
        assert!(
            feed_signed(&data, &String::from_utf8_lossy(&sig)),
            "署名が合いません"
        );
        let f = parse_feed(&data).expect("形");
        assert!(!feed_advisories(&f).is_empty());
    }

    #[test]
    fn versions() {
        use std::cmp::Ordering::*;
        assert_eq!(cmp_version("1.7.1", "1.7.2"), Some(Less));
        assert_eq!(cmp_version("v1.07", "1.7"), Some(Equal));
        assert_eq!(
            cmp_version("3.0.0.4.386_51665", "3.0.0.4.386.41634"),
            Some(Greater)
        );
        assert_eq!(cmp_version("1.0.11.216", "1.0.11.216"), Some(Equal));
        assert_eq!(cmp_version("14_260518", "0.9.1 4.19"), None);
        assert_eq!(cmp_version("2.16", "1.0.0.0.1"), None);
        assert_eq!(days("1970-01-02"), Some(1));
        assert_eq!(days("2026-11-23"), Some(20780));
    }

    fn db() -> Db {
        let a = |id: &str, kev: bool, eol: bool, m: ModelRange| Advisory {
            id: id.into(),
            vendor: "v".into(),
            title: "t".into(),
            published: "2025-01-01".into(),
            kev,
            eol,
            cves: vec![id.into()],
            models: vec![m],
            ..Default::default()
        };
        Db {
            version: 1,
            generated: "2026-01-01".into(),
            advisories: vec![
                a(
                    "A",
                    false,
                    false,
                    ModelRange {
                        model: "AB-100".into(),
                        fixed: Some("1.5".into()),
                        ..Default::default()
                    },
                ),
                a(
                    "B",
                    true,
                    false,
                    ModelRange {
                        model: "AB-200".into(),
                        up_to: Some("2.0".into()),
                        ..Default::default()
                    },
                ),
                a(
                    "C",
                    false,
                    false,
                    ModelRange {
                        model: "AB-300".into(),
                        no_fix: true,
                        ..Default::default()
                    },
                ),
            ],
            vendor_eol: vec![VendorEol {
                vendor: "old".into(),
                note: "終わり".into(),
                ..Default::default()
            }],
            ..Default::default()
        }
    }

    #[test]
    fn matching_levels() {
        let d = db();
        let c = |m: Option<&str>, fw: Option<&str>| {
            check_with(&d, Some("v"), m, fw, DataInfo::default())
        };
        assert_eq!(c(Some("AB-100"), None).level, "update");
        assert_eq!(c(Some("ab100"), Some("1.4")).findings[0].status, "affected");
        let r = c(Some("AB-100"), Some("1.6"));
        assert_eq!((r.level.as_str(), r.fixed_count), ("none", 1));
        assert_eq!(c(Some("AB-200"), Some("2.0")).level, "kev");
        assert_eq!(c(Some("AB-200"), Some("2.1")).level, "none");
        assert_eq!(c(Some("AB-300"), Some("9.9")).level, "eol");
        assert_eq!(c(Some("AB-1000"), None).level, "none");
        assert_eq!(c(None, None).level, "no-model");
        assert_eq!(
            check_with(&d, None, None, None, DataInfo::default()).level,
            "no-vendor"
        );
        assert_eq!(
            check_with(&d, Some("old"), Some("X-1"), None, DataInfo::default()).level,
            "eol"
        );
    }
}

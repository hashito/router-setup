//! メーカーの対応表（catalog/vendors.json）と、ルータのメーカー・機種の推定
use crate::model::{clean_text, Router};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::OnceLock;

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Link {
    pub name: String,
    pub url: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Match {
    pub upnp: Vec<String>,
    pub http: Vec<String>,
    pub hostnames: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Admin {
    pub urls: Vec<String>,
    pub user: String,
    pub password: String,
    pub old_password: String,
    pub first_setup: Vec<String>,
    pub easy_wifi: String,
    pub reset: String,
    pub backup: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Vendor {
    pub id: String,
    pub name: String,
    pub name_ja: String,
    /// retail（市販）/ isp（回線業者の貸し出し）/ business（業務用）/ legacy（販売・サポートを終えた）
    pub kind: String,
    #[serde(default)]
    pub oui_orgs: Vec<String>,
    #[serde(rename = "match")]
    pub matchers: Match,
    pub admin: Admin,
    pub support: Option<Link>,
}

pub fn vendors() -> Vec<Vendor> {
    static V: OnceLock<Vec<Vendor>> = OnceLock::new();
    V.get_or_init(|| serde_json::from_str(include_str!("../catalog/vendors.json")).expect("vendors.json"))
        .clone()
}

pub fn vendor(id: &str) -> Option<Vendor> {
    vendors().into_iter().find(|v| v.id == id)
}

fn oui_table() -> &'static HashMap<String, String> {
    static T: OnceLock<HashMap<String, String>> = OnceLock::new();
    T.get_or_init(|| {
        let v: serde_json::Value = serde_json::from_str(include_str!("../catalog/oui.json")).expect("oui.json");
        v["oui"]
            .as_object()
            .map(|m| m.iter().map(|(k, v)| (k.clone(), v.as_str().unwrap_or("").to_string())).collect())
            .unwrap_or_default()
    })
}

/// MAC アドレス → メーカー（ランダム化された MAC は見ない）
pub fn vendor_by_mac(mac: &str) -> Option<String> {
    let hex: String = mac.chars().filter(|c| c.is_ascii_hexdigit()).collect::<String>().to_ascii_uppercase();
    if hex.len() < 6 {
        return None;
    }
    let first = u8::from_str_radix(&hex[..2], 16).ok()?;
    if first & 0x02 != 0 {
        return None; // ローカル管理アドレス（ランダム MAC など）
    }
    oui_table().get(&hex[..6]).cloned()
}

pub fn all_hostnames() -> Vec<String> {
    let mut v: Vec<String> = vendors().into_iter().flat_map(|v| v.matchers.hostnames).collect();
    v.sort();
    v.dedup();
    v
}

/// 文字列の中から型番らしいもの（英字と数字が両方ある 4 文字以上）を拾う
pub fn model_tokens(s: &str) -> Vec<String> {
    let mut out = vec![];
    for t in s.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.')) {
        let t = t.trim_matches(|c| c == '-' || c == '_' || c == '.');
        if t.len() >= 4
            && t.chars().any(|c| c.is_ascii_digit())
            && t.chars().any(|c| c.is_ascii_alphabetic())
            && !t.to_ascii_uppercase().starts_with("UPNP")
            && !t.contains('_')
        {
            out.push(t.to_ascii_uppercase());
        }
    }
    out
}

/// 手がかりを点数にして、いちばん確からしいメーカーと機種を決める
pub fn identify(r: &mut Router) {
    let vs = vendors();
    let mut score: HashMap<String, u32> = HashMap::new();
    let mut add = |id: &str, n: u32| *score.entry(id.to_string()).or_default() += n;
    let mut ev: Vec<(String, String)> = vec![];

    if let Some(mac) = &r.mac {
        if let Some(id) = vendor_by_mac(mac) {
            // Apple や Google の MAC はパソコン・スマホにも多いので弱め
            add(&id, if id == "apple" || id == "google" { 10 } else { 25 });
            ev.push(("MAC".into(), format!("{mac} → {}", name_of(&vs, &id))));
        }
    }
    for h in &r.hostnames {
        if let Some(v) = vs.iter().find(|v| v.matchers.hostnames.iter().any(|x| x == h)) {
            add(&v.id, 40);
            ev.push(("名前".into(), format!("{h} がこのルータを指しています")));
        }
    }
    let http_text: String = r
        .http
        .iter()
        .map(|h| format!("{} {} {} {} ", h.realm.clone().unwrap_or_default(), h.title.clone().unwrap_or_default(), h.server.clone().unwrap_or_default(), h.location.clone().unwrap_or_default()))
        .collect::<String>()
        .to_ascii_lowercase();
    if !http_text.trim().is_empty() {
        for v in &vs {
            if let Some(k) = v.matchers.http.iter().find(|k| http_text.contains(k.as_str())) {
                add(&v.id, 30);
                ev.push(("管理画面".into(), format!("「{k}」が見えます")));
            }
        }
    }
    let upnp_text = r
        .upnp
        .as_ref()
        .map(|u| {
            format!(
                "{} {} {} {} {}",
                u.manufacturer.clone().unwrap_or_default(),
                u.model_name.clone().unwrap_or_default(),
                u.model_number.clone().unwrap_or_default(),
                u.friendly_name.clone().unwrap_or_default(),
                u.model_description.clone().unwrap_or_default()
            )
            .to_ascii_lowercase()
        })
        .unwrap_or_default();
    if !upnp_text.trim().is_empty() {
        for v in &vs {
            if let Some(k) = v.matchers.upnp.iter().find(|k| upnp_text.contains(k.as_str())) {
                add(&v.id, 50);
                ev.push(("UPnP".into(), format!("「{k}」と名乗っています")));
            }
        }
    }
    for (k, v) in ev {
        r.evidence(&k, &v);
    }
    if r.mac.is_some() {
        r.add_source("mac");
    }
    if !r.http.is_empty() {
        r.add_source("http");
    }
    if r.upnp.is_some() {
        r.add_source("upnp");
    }
    if !r.hostnames.is_empty() {
        r.add_source("hostname");
    }

    let mut ranked: Vec<(String, u32)> = score.into_iter().collect();
    ranked.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    if let Some((id, s)) = ranked.first() {
        let second = ranked.get(1).map(|x| x.1).unwrap_or(0);
        // 手がかりが食い違うときは確からしさを下げる
        let c = s.saturating_sub(second / 2).min(100);
        r.vendor = Some(id.clone());
        r.confidence = c as u8;
    }
    if r.model.is_none() {
        r.model = guess_model(r);
    }
    r.admin_url = Some(admin_url(r));
}

fn name_of(vs: &[Vendor], id: &str) -> String {
    vs.iter().find(|v| v.id == id).map(|v| v.name_ja.clone()).unwrap_or_else(|| id.to_string())
}

/// 名前の頭に付くブランド名（型番から外す）
const BRAND_WORDS: [&str; 18] = [
    "airstation", "aterm", "buffalo", "nec", "netgear", "nighthawk", "tp-link", "asus", "elecom", "logitec", "i-o", "data", "corega", "linksys", "d-link", "mercusys", "google", "synology",
];

pub fn strip_brand(s: &str) -> String {
    let words: Vec<&str> = s.split_whitespace().collect();
    let skip = words.iter().take_while(|w| BRAND_WORDS.contains(&w.to_ascii_lowercase().as_str())).count();
    if skip >= words.len() {
        return s.trim().to_string();
    }
    words[skip..].join(" ")
}

/// UPnP の modelName → modelNumber → friendlyName の順に、数字の入った型番を探す。
/// 無ければ UPnP の modelName、それも無ければ管理画面の realm / title から型番らしいものを拾う
fn guess_model(r: &Router) -> Option<String> {
    if let Some(u) = &r.upnp {
        for s in [&u.model_name, &u.model_number, &u.friendly_name].into_iter().flatten() {
            let s = strip_brand(&clean_text(s));
            if s.chars().any(|c| c.is_ascii_digit()) && s.chars().any(|c| c.is_ascii_alphabetic()) && s.len() >= 4 && s.len() <= 40 {
                return Some(s);
            }
        }
        if let Some(n) = &u.model_name {
            let n = strip_brand(&clean_text(n));
            if !n.is_empty() && n.len() <= 40 {
                return Some(n);
            }
        }
    }
    for h in &r.http {
        for s in [&h.realm, &h.title].into_iter().flatten() {
            if let Some(t) = model_tokens(s).into_iter().next() {
                return Some(t);
            }
        }
    }
    None
}

/// 開くとよい管理画面の URL（まずゲートウェイの IP。HTTP が 8888 だけならそれ）
fn admin_url(r: &Router) -> String {
    let ports: Vec<u16> = r.http.iter().map(|h| h.port).collect();
    let v = r.vendor.as_deref().and_then(vendor);
    if let Some(v) = &v {
        if v.id == "ntt-hgw" || (!ports.contains(&80) && ports.contains(&8888)) {
            return format!("http://{}:8888/t/", r.ip);
        }
    }
    if !ports.contains(&80) && ports.contains(&8000) {
        return format!("http://{}:8000/", r.ip);
    }
    format!("http://{}/", r.ip)
}

/// 開いてよいリンク: 対応表のメーカーのページ・管理画面の URL、LAN 内（プライベート IP）の http、案内に使う公的なページ
pub fn allowed_url(url: &str) -> bool {
    if let Some((ip, _, _)) = crate::discovery::url_parts(url) {
        return crate::model::is_private_v4(&ip.to_string());
    }
    const FIXED: [&str; 6] = [
        "https://nvd.nist.gov/vuln/detail/",
        "https://jvn.jp/",
        "https://www.cisa.gov/known-exploited-vulnerabilities-catalog",
        "https://aterm.jp/support/",
        "https://hashitosystem.com/",
        "https://www.aterm.jp/support/",
    ];
    if FIXED.iter().any(|p| url.starts_with(p)) {
        return !url.contains(char::is_whitespace);
    }
    vendors().iter().any(|v| {
        v.support.as_ref().map(|l| l.url == url).unwrap_or(false) || v.admin.urls.iter().any(|u| u == url)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{HttpInfo, UpnpInfo};

    #[test]
    fn catalog_loads_and_ids_unique() {
        let v = vendors();
        assert!(v.len() >= 15);
        let mut ids: Vec<_> = v.iter().map(|x| x.id.clone()).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), v.len());
        for x in &v {
            assert!(!x.admin.first_setup.is_empty(), "{} に初期設定の流れが無い", x.id);
        }
    }

    #[test]
    fn mac_lookup_skips_random() {
        assert_eq!(vendor_by_mac("10:6F:3F:00:00:01").as_deref(), Some("buffalo"));
        assert_eq!(vendor_by_mac("12:6F:3F:00:00:01"), None);
        assert_eq!(vendor_by_mac("xx"), None);
    }

    #[test]
    fn identifies_by_upnp_and_http() {
        let mut r = Router {
            ip: "192.168.10.1".into(),
            upnp: Some(UpnpInfo { manufacturer: Some("NEC Platforms, Ltd.".into()), model_name: Some("Aterm WX3000HP".into()), ..Default::default() }),
            http: vec![HttpInfo { port: 80, status: 302, location: Some("http://aterm.me/".into()), ..Default::default() }],
            ..Default::default()
        };
        identify(&mut r);
        assert_eq!(r.vendor.as_deref(), Some("nec-aterm"));
        assert_eq!(r.model.as_deref(), Some("WX3000HP"));
        assert!(r.confidence >= 60);
        assert_eq!(r.admin_url.as_deref(), Some("http://192.168.10.1/"));
    }

    #[test]
    fn urls() {
        assert!(allowed_url("http://192.168.11.1/"));
        assert!(allowed_url("http://192.168.1.1:8888/t/"));
        assert!(!allowed_url("http://8.8.8.8/"));
        assert!(allowed_url("https://www.buffalo.jp/support/"));
        assert!(allowed_url("https://nvd.nist.gov/vuln/detail/CVE-2025-9377"));
        assert!(!allowed_url("https://evil.example/"));
        assert!(!allowed_url("file:///C:/Windows"));
    }
}

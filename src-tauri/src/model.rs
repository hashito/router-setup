use serde::{Deserialize, Serialize};

/// パソコンのネットワークアダプタ1つぶん
#[derive(Serialize, Deserialize, Clone, Default, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct Adapter {
    pub name: String,
    pub description: String,
    /// "wifi" / "ethernet" / "other"
    pub kind: String,
    pub up: bool,
    pub mac: Option<String>,
    pub ipv4: Option<String>,
    pub prefix: Option<u8>,
    pub gateway: Option<String>,
    pub dns: Vec<String>,
    pub dhcp: bool,
    pub dhcp_server: Option<String>,
    pub ipv6_global: Vec<String>,
    pub ipv6_gateway: Option<String>,
}

/// 管理画面（HTTP）の応答から分かること
#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct HttpInfo {
    pub port: u16,
    pub status: u16,
    pub server: Option<String>,
    pub realm: Option<String>,
    pub title: Option<String>,
    pub location: Option<String>,
}

/// UPnP（IGD）の説明と WAN 側の状態
#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct UpnpInfo {
    pub location: Option<String>,
    pub server: Option<String>,
    pub friendly_name: Option<String>,
    pub manufacturer: Option<String>,
    pub model_name: Option<String>,
    pub model_number: Option<String>,
    pub model_description: Option<String>,
    /// "ppp"（WANPPPConnection）/ "ip"（WANIPConnection）
    pub wan: Option<String>,
    pub control_url: Option<String>,
    pub external_ip: Option<String>,
    pub connection_status: Option<String>,
}

/// 見つかったルータ（既定ゲートウェイ）
#[derive(Serialize, Deserialize, Clone, Default, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct Router {
    pub ip: String,
    pub mac: Option<String>,
    /// メーカー（catalog の id）
    pub vendor: Option<String>,
    pub model: Option<String>,
    /// 利用者が入れたファームウェアの版（自動では分からないことが多い）
    pub firmware: Option<String>,
    /// 推定の確からしさ 0〜100
    pub confidence: u8,
    /// 推定の手がかり（方式, 内容）
    pub evidence: Vec<(String, String)>,
    /// mac / http / upnp / hostname / manual
    pub sources: Vec<String>,
    pub http: Vec<HttpInfo>,
    pub upnp: Option<UpnpInfo>,
    /// ゲートウェイの IP で引けた、メーカーの管理画面用の名前（aterm.me など）
    pub hostnames: Vec<String>,
    /// 開くとよい管理画面の URL
    pub admin_url: Option<String>,
}

impl Router {
    pub fn add_source(&mut self, s: &str) {
        if !self.sources.iter().any(|x| x == s) {
            self.sources.push(s.to_string());
        }
    }
    pub fn evidence(&mut self, k: &str, v: &str) {
        let v = clean_text(v);
        if !v.is_empty() && !self.evidence.iter().any(|(a, b)| a == k && *b == v) {
            self.evidence.push((k.to_string(), v));
        }
    }
}

/// インターネットまで届くか（None = 調べていない）
#[derive(Serialize, Deserialize, Clone, Default, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct Internet {
    pub dns: Option<bool>,
    pub v4: Option<bool>,
    pub v6: Option<bool>,
}

/// 制御文字を除き、長さを抑える（ネットワーク由来の文字列は信用しない）
pub fn clean_text(s: &str) -> String {
    let t: String = s.chars().filter(|c| !c.is_control()).collect();
    let t = t.trim();
    t.chars().take(200).collect()
}

/// 型番の比べ方（大文字・英数字だけ）
pub fn norm_model(s: &str) -> String {
    let u = s.to_ascii_uppercase();
    let u = u.trim_end_matches(" SERIES").trim_end_matches("SERIES");
    u.chars().filter(|c| c.is_ascii_alphanumeric()).collect()
}

/// プライベート / 共有アドレス（二重ルータの判定に使う）
pub fn is_private_v4(ip: &str) -> bool {
    let Ok(a) = ip.parse::<std::net::Ipv4Addr>() else {
        return false;
    };
    let o = a.octets();
    a.is_private() || a.is_loopback() || a.is_link_local() || (o[0] == 100 && (64..128).contains(&o[1]))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn private_and_cgnat() {
        assert!(is_private_v4("192.168.1.1"));
        assert!(is_private_v4("100.64.0.5"));
        assert!(!is_private_v4("100.128.0.5"));
        assert!(!is_private_v4("203.0.113.10"));
        assert!(!is_private_v4("nope"));
    }
    #[test]
    fn model_norm() {
        assert_eq!(norm_model("WSR-1800AX4S series"), "WSR1800AX4S");
        assert_eq!(norm_model("Archer C7"), "ARCHERC7");
    }
}

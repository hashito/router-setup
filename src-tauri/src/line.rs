//! 回線（PPPoE / IPoE など）と二重ルータの推定
//!
//! パソコンから分かるのは「推定」まで。最終的な判定はルータの自動判別に任せる、と画面でも書く。
use crate::model::{is_private_v4, Internet, Router};
use crate::net::Snapshot;
use serde::Serialize;

#[derive(Serialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LineInfo {
    /// pppoe / ipoe / dhcp / offline / no-gateway / unknown
    pub kind: String,
    pub label: String,
    pub summary: String,
    /// 手がかりがはっきりしているか
    pub sure: bool,
    pub double_router: bool,
    /// ゲートウェイが回線業者の貸し出し機器
    pub isp_gateway: bool,
    pub ipv6: bool,
    pub next: Vec<String>,
    /// 画面で ⓘ を付ける用語（glossary.js の id）
    pub terms: Vec<String>,
}

pub fn estimate(snap: &Snapshot, router: Option<&Router>, net: &Internet) -> LineInfo {
    let mut l = LineInfo::default();
    let Some(a) = snap.primary_adapter().filter(|a| a.gateway.is_some()) else {
        l.kind = "no-gateway".into();
        l.label = "ルータにつながっていません".into();
        l.summary = "このパソコンは、まだルータ（Wi-Fi や LAN）につながっていないようです。".into();
        l.sure = true;
        l.next = vec![
            "Wi-Fi なら「つなぐ」の段で、ルータのネットワーク名（SSID）を選んでつなぎます".into(),
            "LAN ケーブルなら、ルータの LAN 端子（INTERNET / WAN ではない方）にさします".into(),
        ];
        l.terms = vec!["ssid".into(), "gateway".into()];
        return l;
    };
    l.ipv6 = !a.ipv6_global.is_empty();
    let upnp = router.and_then(|r| r.upnp.as_ref());
    let vendor = router.and_then(|r| r.vendor.as_deref()).and_then(crate::catalog::vendor);
    l.isp_gateway = vendor.as_ref().map(|v| v.kind == "isp").unwrap_or(false);
    let ext = upnp.and_then(|u| u.external_ip.clone()).filter(|x| !x.is_empty() && x != "0.0.0.0");
    l.double_router = ext.as_deref().map(is_private_v4).unwrap_or(false);
    let online = net.v4 == Some(true) || net.v6 == Some(true);
    let wan = upnp.and_then(|u| u.wan.clone());
    let status = upnp.and_then(|u| u.connection_status.clone()).unwrap_or_default();

    if !online {
        l.kind = "offline".into();
        l.label = "インターネットに出られません".into();
        l.sure = net.dns.is_some();
        if net.dns == Some(true) && net.v4 == Some(false) {
            l.summary = "ルータまではつながっていて名前も引けますが、インターネットの先まで届きません。".into();
        } else if status == "Disconnected" || status == "Unconfigured" || status == "Connecting" {
            l.summary = "ルータまではつながっていますが、ルータが回線につながっていないようです。".into();
        } else {
            l.summary = "ルータまではつながっていますが、インターネットに出られません。".into();
        }
        l.next = vec![
            "ONU（光回線の機器）とルータの INTERNET（WAN）端子が LAN ケーブルでつながっているか見ます".into(),
            "ONU とルータの電源を切って、ONU → ルータの順に入れ直します（2〜3 分待つ）".into(),
            "管理画面を開いて、回線の設定（自動判別、または PPPoE の ID とパスワード）を済ませます".into(),
        ];
        l.terms = vec!["onu".into(), "wan".into(), "pppoe".into()];
        add_double(&mut l);
        return l;
    }
    if wan.as_deref() == Some("ppp") && (status.is_empty() || status == "Connected") {
        l.kind = "pppoe".into();
        l.label = "PPPoE でつながっています".into();
        l.summary = "ルータがプロバイダの ID とパスワードを使って（PPPoE）インターネットにつないでいます。".into();
        l.sure = true;
        if l.ipv6 {
            l.next.push("このパソコンには IPv6 も来ています。プロバイダが IPv6 IPoE（v6 プラスなど）に対応していれば、夜の混雑に強いつなぎ方に切り替えられることがあります".into());
        }
        l.terms = vec!["pppoe".into(), "ipoe".into()];
    } else if l.ipv6 {
        l.kind = "ipoe".into();
        l.label = "IPv6 IPoE の可能性が高いです".into();
        l.summary = "このパソコンにインターネット用の IPv6 アドレスが来ています。IPv4 は「IPv4 over IPv6」（v6 プラス・transix など）か PPPoE で通っていると考えられます。".into();
        l.sure = false;
        l.terms = vec!["ipoe".into(), "ipv4-over-ipv6".into(), "ipv6".into()];
    } else if wan.as_deref() == Some("ip") {
        l.kind = "dhcp".into();
        l.label = "ルータは自動取得（DHCP）でつながっています".into();
        l.summary = "ルータは上の機器（ホームゲートウェイやケーブルモデムなど）から自動で IP アドレスをもらってつないでいます。".into();
        l.sure = true;
        l.terms = vec!["dhcp".into()];
    } else {
        l.kind = "unknown".into();
        l.label = "インターネットにつながっています".into();
        l.summary = "回線の種類までは分かりませんでした（ルータが UPnP で答えていません）。".into();
        l.terms = vec!["upnp".into()];
    }
    if l.isp_gateway {
        l.next.push("ゲートウェイが回線業者の貸し出し機器です。市販のルータを後ろにつなぐときは、市販のルータを「ブリッジ（AP）モード」にすると二重ルータになりません".into());
        l.terms.push("ap-mode".into());
    }
    add_double(&mut l);
    l
}

fn add_double(l: &mut LineInfo) {
    if l.double_router {
        l.next.insert(0, "ルータが2台重なっています（二重ルータ）。ふだんは困りませんが、ゲームやカメラなど外からつなぐ機器がうまく動かないことがあります。上の機器をルータとして使うなら、こちらのルータを「ブリッジ（AP）モード」にします".into());
        l.terms.push("double-router".into());
        l.terms.push("ap-mode".into());
    }
    l.terms.dedup();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Adapter, UpnpInfo};

    fn snap(v6: bool) -> Snapshot {
        Snapshot {
            adapters: vec![Adapter {
                name: "Wi-Fi".into(),
                up: true,
                gateway: Some("192.168.11.1".into()),
                ipv6_global: if v6 { vec!["2001:db8::5".into()] } else { vec![] },
                ..Default::default()
            }],
            primary: Some("Wi-Fi".into()),
            gateway_mac: None,
        }
    }
    fn on() -> Internet {
        Internet { dns: Some(true), v4: Some(true), v6: Some(false) }
    }
    fn router(wan: &str, ext: &str) -> Router {
        Router {
            upnp: Some(UpnpInfo { wan: Some(wan.into()), external_ip: Some(ext.into()), connection_status: Some("Connected".into()), ..Default::default() }),
            ..Default::default()
        }
    }

    #[test]
    fn no_gateway() {
        let l = estimate(&Snapshot::default(), None, &Internet::default());
        assert_eq!(l.kind, "no-gateway");
    }
    #[test]
    fn pppoe_and_double() {
        let l = estimate(&snap(false), Some(&router("ppp", "203.0.113.5")), &on());
        assert_eq!(l.kind, "pppoe");
        assert!(!l.double_router);
        let l = estimate(&snap(false), Some(&router("ip", "192.168.1.3")), &on());
        assert_eq!(l.kind, "dhcp");
        assert!(l.double_router);
    }
    #[test]
    fn ipoe_by_ipv6() {
        let l = estimate(&snap(true), Some(&router("ip", "203.0.113.5")), &on());
        assert_eq!(l.kind, "ipoe");
        assert!(!l.sure);
    }
    #[test]
    fn offline() {
        let l = estimate(&snap(false), None, &Internet { dns: Some(false), v4: Some(false), v6: Some(false) });
        assert_eq!(l.kind, "offline");
    }
}

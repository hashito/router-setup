//! UPnP（SSDP の M-SEARCH → 説明 XML → IGD の読み取り専用アクション）
//!
//! - ルータの説明 XML には manufacturer / modelName / modelNumber が入っていることが多い
//! - WANPPPConnection があれば PPPoE、WANIPConnection なら IP（DHCP / IPoE）でつないでいる
//! - GetExternalIPAddress がプライベート IP なら、上にもう1台ルータがいる（二重ルータ）
//! 設定を変えるアクション（AddPortMapping など）は使わない。
use super::{http_request, url_parts, xml_text};
use crate::model::{clean_text, UpnpInfo};
use std::net::{Ipv4Addr, SocketAddr, UdpSocket};
use std::time::{Duration, Instant};

pub const SSDP_ADDR: &str = "239.255.255.250:1900";
const ST: &str = "urn:schemas-upnp-org:device:InternetGatewayDevice:1";

pub fn msearch(host: &str) -> String {
    format!("M-SEARCH * HTTP/1.1\r\nHOST: {host}\r\nMAN: \"ssdp:discover\"\r\nMX: 2\r\nST: {ST}\r\n\r\n")
}

/// SSDP の応答から LOCATION と SERVER を拾う
pub fn parse_ssdp(resp: &str) -> Option<(String, Option<String>)> {
    if !resp.starts_with("HTTP/1.1 200") && !resp.starts_with("HTTP/1.0 200") {
        return None;
    }
    let mut loc = None;
    let mut server = None;
    for l in resp.lines() {
        if let Some((k, v)) = l.split_once(':') {
            match k.trim().to_ascii_lowercase().as_str() {
                "location" => loc = Some(v.trim().to_string()),
                "server" => server = Some(clean_text(v)),
                _ => {}
            }
        }
    }
    Some((loc?, server))
}

/// ゲートウェイからの応答だけ受け取る。
/// `unicast_port` があればその IP:ポートに直接送る（モックのシミュレータ用）。無ければマルチキャスト。
pub fn discover(gw: Ipv4Addr, unicast_port: Option<u16>, timeout: Duration) -> Option<(String, Option<String>)> {
    let sock = UdpSocket::bind(if gw.is_loopback() { "127.0.0.1:0" } else { "0.0.0.0:0" }).ok()?;
    sock.set_read_timeout(Some(Duration::from_millis(300))).ok()?;
    let (to, host): (SocketAddr, String) = match unicast_port {
        Some(p) => (SocketAddr::from((gw, p)), format!("{gw}:{p}")),
        None => (SSDP_ADDR.parse().ok()?, SSDP_ADDR.to_string()),
    };
    let req = msearch(&host);
    let _ = sock.send_to(req.as_bytes(), to);
    let start = Instant::now();
    let mut buf = [0u8; 4096];
    let mut resent = false;
    while start.elapsed() < timeout {
        if !resent && start.elapsed() > timeout / 2 {
            let _ = sock.send_to(req.as_bytes(), to); // UDP は落ちることがあるのでもう一度
            resent = true;
        }
        let Ok((n, from)) = sock.recv_from(&mut buf) else {
            continue;
        };
        if from.ip() != std::net::IpAddr::V4(gw) {
            continue; // ゲートウェイ以外（NAS やテレビなど）は見ない
        }
        if let Some(r) = parse_ssdp(&String::from_utf8_lossy(&buf[..n])) {
            return Some(r);
        }
    }
    None
}

/// 説明 XML を読む（WAN 接続サービスの controlURL もここで拾う）
pub fn parse_description(xml: &str, location: &str) -> UpnpInfo {
    let mut u = UpnpInfo {
        location: Some(location.to_string()),
        friendly_name: xml_text(xml, "friendlyName"),
        manufacturer: xml_text(xml, "manufacturer"),
        model_name: xml_text(xml, "modelName"),
        model_number: xml_text(xml, "modelNumber"),
        model_description: xml_text(xml, "modelDescription"),
        ..Default::default()
    };
    // <service> ごとに見て、WANPPPConnection を優先
    for (kind, key) in [("ppp", "WANPPPConnection"), ("ip", "WANIPConnection")] {
        let mut from = 0;
        while let Some(p) = xml[from..].find("<service>") {
            let s = from + p;
            let Some(e) = xml[s..].find("</service>") else { break };
            let block = &xml[s..s + e];
            from = s + e;
            if xml_text(block, "serviceType").map(|t| t.contains(key)).unwrap_or(false) {
                if let Some(c) = xml_text(block, "controlURL") {
                    u.wan = Some(kind.into());
                    u.control_url = Some(c);
                    return u;
                }
            }
        }
    }
    u
}

pub fn soap_body(service: &str, action: &str) -> String {
    format!(
        r#"<?xml version="1.0"?><s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/" s:encodingStyle="http://schemas.xmlsoap.org/soap/encoding/"><s:Body><u:{action} xmlns:u="{service}"/></s:Body></s:Envelope>"#
    )
}

pub fn service_type(wan: &str) -> &'static str {
    if wan == "ppp" {
        "urn:schemas-upnp-org:service:WANPPPConnection:1"
    } else {
        "urn:schemas-upnp-org:service:WANIPConnection:1"
    }
}

/// 説明 XML を取ってきて、IGD の状態も読む
pub fn fetch(location: &str, server: Option<String>, timeout: Duration) -> Option<UpnpInfo> {
    let (ip, port, path) = url_parts(location)?;
    let raw = http_request(ip, port, "GET", &path, &[], &[], timeout)?;
    let xml = super::body_of(&raw)?;
    let mut u = parse_description(&xml, location);
    u.server = server;
    if let (Some(wan), Some(ctl)) = (u.wan.clone(), u.control_url.clone()) {
        let path = if ctl.starts_with("http") {
            url_parts(&ctl).map(|x| x.2).unwrap_or(ctl)
        } else if ctl.starts_with('/') {
            ctl
        } else {
            format!("/{ctl}")
        };
        let st = service_type(&wan);
        for action in ["GetExternalIPAddress", "GetStatusInfo"] {
            let body = soap_body(st, action);
            let soap_action = format!("\"{st}#{action}\"");
            let r = http_request(
                ip,
                port,
                "POST",
                &path,
                &[("Content-Type", "text/xml; charset=\"utf-8\""), ("SOAPAction", &soap_action)],
                body.as_bytes(),
                timeout,
            )
            .and_then(|r| super::body_of(&r));
            if let Some(r) = r {
                apply_soap(&mut u, &r);
            }
        }
    }
    Some(u)
}

pub fn apply_soap(u: &mut UpnpInfo, xml: &str) {
    if let Some(v) = xml_text(xml, "NewExternalIPAddress") {
        if !v.is_empty() {
            u.external_ip = Some(v);
        }
    }
    if let Some(v) = xml_text(xml, "NewConnectionStatus") {
        u.connection_status = Some(v);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ssdp_location() {
        let r = "HTTP/1.1 200 OK\r\nCACHE-CONTROL: max-age=120\r\nLOCATION: http://192.168.11.1:49152/rootDesc.xml\r\nSERVER: Linux/3.10 UPnP/1.0 miniupnpd/2.0\r\nST: x\r\n\r\n";
        let (l, s) = parse_ssdp(r).unwrap();
        assert_eq!(l, "http://192.168.11.1:49152/rootDesc.xml");
        assert!(s.unwrap().contains("miniupnpd"));
        assert!(parse_ssdp("NOTIFY * HTTP/1.1\r\n").is_none());
    }
    #[test]
    fn description_prefers_ppp() {
        let x = r#"<root><device><friendlyName>Router</friendlyName><manufacturer>BUFFALO INC.</manufacturer><modelName>WSR-1800AX4S</modelName>
          <serviceList><service><serviceType>urn:schemas-upnp-org:service:WANIPConnection:1</serviceType><controlURL>/ctl/IPConn</controlURL></service>
          <service><serviceType>urn:schemas-upnp-org:service:WANPPPConnection:1</serviceType><controlURL>/ctl/PPPConn</controlURL></service></serviceList></device></root>"#;
        let u = parse_description(x, "http://x/");
        assert_eq!(u.manufacturer.as_deref(), Some("BUFFALO INC."));
        assert_eq!(u.wan.as_deref(), Some("ppp"));
        assert_eq!(u.control_url.as_deref(), Some("/ctl/PPPConn"));
    }
    #[test]
    fn soap_reads_values() {
        let mut u = UpnpInfo::default();
        apply_soap(&mut u, "<s:Envelope><s:Body><u:GetExternalIPAddressResponse><NewExternalIPAddress>192.168.1.3</NewExternalIPAddress></u:GetExternalIPAddressResponse></s:Body></s:Envelope>");
        assert_eq!(u.external_ip.as_deref(), Some("192.168.1.3"));
    }
}

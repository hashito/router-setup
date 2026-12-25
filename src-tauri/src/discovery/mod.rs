//! ルータの見つけ方
//!
//! 1. パソコンのアダプタと既定ゲートウェイ（= いちばん近いルータ）を Windows に聞く（net.rs）
//! 2. ゲートウェイの MAC アドレスの先頭（OUI）でメーカーを推定
//! 3. 管理画面の HTTP 応答（ログイン前に見える realm / title / Server）を読む（http.rs）
//! 4. UPnP（SSDP → 説明 XML → IGD の読み取り）で機種名と WAN 側の状態を読む（upnp.rs）
//! 5. メーカーの管理画面用の名前（aterm.me など）がゲートウェイを指すか調べる
//! 6. インターネットまで届くか（DNS / IPv4 / IPv6）
//! ルータに送るのは「見るだけ」の要求だけで、設定を変えることはしない。
pub mod http;
pub mod upnp;

use crate::model::{clean_text, Internet, Router};
use crate::net::Snapshot;
use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpStream, ToSocketAddrs};
use std::time::Duration;

#[derive(serde::Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Diagnosis {
    pub snapshot: Snapshot,
    pub router: Option<Router>,
    pub internet: Internet,
    pub line: crate::line::LineInfo,
    pub log: Vec<String>,
    pub mock: bool,
}

/// すべて調べる（数秒かかる）
pub fn diagnose() -> Diagnosis {
    let mock = crate::mock::enabled();
    let mut log = vec![];
    if mock {
        log.push("モックモード（シミュレータ相手）".into());
    }
    let snap = match crate::net::snapshot() {
        Ok(s) => s,
        Err(e) => {
            log.push(format!("アダプタを読めません: {e}"));
            Snapshot::default()
        }
    };
    let gw: Option<Ipv4Addr> = snap.gateway().and_then(|g| g.parse().ok());
    let t_net = {
        let m = mock;
        std::thread::spawn(move || if m { crate::mock::client_internet() } else { check_internet(Duration::from_secs(4)) })
    };
    let router = gw.map(|gw| probe_router(gw, &snap, mock, &mut log));
    let internet = t_net.join().unwrap_or_default();
    log.push(format!(
        "インターネット: DNS {} / IPv4 {} / IPv6 {}",
        yn(internet.dns),
        yn(internet.v4),
        yn(internet.v6)
    ));
    let line = crate::line::estimate(&snap, router.as_ref(), &internet);
    Diagnosis {
        snapshot: snap,
        router,
        internet,
        line,
        log,
        mock,
    }
}

fn yn(b: Option<bool>) -> &'static str {
    match b {
        Some(true) => "OK",
        Some(false) => "NG",
        None => "—",
    }
}

/// ゲートウェイ1台を調べる（詳細モードの手入力にも使う）
pub fn probe_router(gw: Ipv4Addr, snap: &Snapshot, mock: bool, log: &mut Vec<String>) -> Router {
    let mut r = Router {
        ip: gw.to_string(),
        mac: snap.gateway_mac.clone(),
        ..Default::default()
    };
    let t = Duration::from_millis(1500);
    let tu = std::thread::spawn(move || {
        let port = if mock { Some(crate::mock::SSDP_PORT) } else { None };
        upnp::discover(gw, port, Duration::from_secs(3)).and_then(|(loc, server)| {
            // 説明 XML はゲートウェイ自身のものだけ読む（ほかの機器に誘導されない）
            let (ip, _, _) = url_parts(&loc)?;
            (ip == gw).then(|| upnp::fetch(&loc, server, Duration::from_secs(2)))?
        })
    });
    let ports: Vec<u16> = if mock { vec![crate::mock::HTTP_PORT, crate::mock::HTTP_PORT_ALT] } else { http::ADMIN_PORTS.to_vec() };
    r.http = http::probe(gw, &ports, t);
    if mock {
        // シミュレータは 80 番の代わりに専用のポートで答える。表示は本物と同じ番号にそろえる
        for h in &mut r.http {
            h.port = if h.port == crate::mock::HTTP_PORT { 80 } else { 8888 };
        }
    }
    r.hostnames = if mock { crate::mock::client_hostnames(gw) } else { hostnames_for(gw) };
    r.upnp = tu.join().ok().flatten();
    log.push(format!(
        "ルータ {gw}: MAC {} / HTTP {} 件 / UPnP {} / 名前 {:?}",
        r.mac.as_deref().unwrap_or("—"),
        r.http.len(),
        if r.upnp.is_some() { "あり" } else { "なし" },
        r.hostnames
    ));
    crate::catalog::identify(&mut r);
    if mock {
        // 開くのはシミュレータの管理画面（本物の 80 / 8888 番の代わりのポート）
        if let Some(u) = r.admin_url.take() {
            let ip = r.ip.clone();
            let u = if u.contains(&format!("{ip}:8888")) {
                u.replacen(&format!("{ip}:8888"), &format!("{ip}:{}", crate::mock::HTTP_PORT_ALT), 1)
            } else {
                u.replacen(&format!("{ip}/"), &format!("{ip}:{}/", crate::mock::HTTP_PORT), 1)
            };
            r.admin_url = Some(u);
        }
    }
    r
}

/// メーカーの管理画面用の名前を引いて、ゲートウェイを指すものを返す
pub fn hostnames_for(gw: Ipv4Addr) -> Vec<String> {
    let names = crate::catalog::all_hostnames();
    let hs: Vec<_> = names
        .into_iter()
        .map(|n| {
            std::thread::spawn(move || {
                let hit = (n.as_str(), 80)
                    .to_socket_addrs()
                    .map(|mut it| it.any(|a| a.ip() == IpAddr::V4(gw)))
                    .unwrap_or(false);
                hit.then_some(n)
            })
        })
        .collect();
    hs.into_iter().filter_map(|h| h.join().ok().flatten()).collect()
}

/// Windows のネット接続確認と同じ考え方で、DNS・IPv4・IPv6 を確かめる
pub fn check_internet(timeout: Duration) -> Internet {
    let addrs: Vec<SocketAddr> = ("www.msftconnecttest.com", 80)
        .to_socket_addrs()
        .map(|i| i.collect())
        .unwrap_or_default();
    let dns = !addrs.is_empty();
    let ok = |a: SocketAddr, host: &str| {
        http_request_addr(a, host, "GET", "/connecttest.txt", &[], &[], timeout)
            .and_then(|r| body_of(&r))
            .map(|b| b.contains("Microsoft Connect Test"))
            .unwrap_or(false)
    };
    let v4 = addrs.iter().find(|a| a.is_ipv4()).map(|a| ok(*a, "www.msftconnecttest.com"));
    let v6 = ("ipv6.msftconnecttest.com", 80)
        .to_socket_addrs()
        .ok()
        .and_then(|mut i| i.find(|a| a.is_ipv6()))
        .map(|a| ok(a, "ipv6.msftconnecttest.com"));
    Internet {
        dns: Some(dns),
        v4: Some(v4.unwrap_or(false)),
        v6: Some(v6.unwrap_or(false)),
    }
}

// ---------- 小さな HTTP クライアント（平文 http のみ・LAN 内とネット確認用） ----------

pub fn http_request(
    ip: Ipv4Addr,
    port: u16,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: &[u8],
    timeout: Duration,
) -> Option<Vec<u8>> {
    let host = if port == 80 { ip.to_string() } else { format!("{ip}:{port}") };
    http_request_addr(SocketAddr::from((ip, port)), &host, method, path, headers, body, timeout)
}

pub fn http_request_addr(
    addr: SocketAddr,
    host: &str,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: &[u8],
    timeout: Duration,
) -> Option<Vec<u8>> {
    let mut s = TcpStream::connect_timeout(&addr, timeout).ok()?;
    s.set_read_timeout(Some(timeout)).ok()?;
    s.set_write_timeout(Some(timeout)).ok()?;
    let mut head = format!("{method} {path} HTTP/1.1\r\nHost: {host}\r\nUser-Agent: router-setup\r\nConnection: close\r\n");
    for (k, v) in headers {
        head.push_str(&format!("{k}: {v}\r\n"));
    }
    if method == "POST" {
        head.push_str(&format!("Content-Length: {}\r\n", body.len()));
    }
    head.push_str("\r\n");
    s.write_all(head.as_bytes()).ok()?;
    s.write_all(body).ok()?;
    let mut buf = vec![];
    let mut chunk = [0u8; 8192];
    // 少しずつ返して引き延ばす機器でも止まらないよう、全体の締め切りを設ける
    let deadline = std::time::Instant::now() + timeout * 4;
    loop {
        if std::time::Instant::now() > deadline {
            break;
        }
        match s.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                buf.extend_from_slice(&chunk[..n]);
                if buf.len() > 1024 * 1024 {
                    break;
                }
            }
            Err(_) => break,
        }
    }
    (!buf.is_empty()).then_some(buf)
}

/// 200 の本文（chunked もほどく）
pub fn body_of(raw: &[u8]) -> Option<String> {
    let sep = raw.windows(4).position(|w| w == b"\r\n\r\n")?;
    let header = String::from_utf8_lossy(&raw[..sep]).to_ascii_lowercase();
    if !(header.starts_with("http/1.1 200") || header.starts_with("http/1.0 200")) {
        return None;
    }
    let b = &raw[sep + 4..];
    let b = if header.contains("transfer-encoding: chunked") { dechunk(b) } else { b.to_vec() };
    Some(String::from_utf8_lossy(&b).to_string())
}

fn dechunk(b: &[u8]) -> Vec<u8> {
    let mut out = vec![];
    let mut i = 0;
    while i < b.len() {
        let Some(e) = b[i..].windows(2).position(|w| w == b"\r\n") else {
            break;
        };
        let line = String::from_utf8_lossy(&b[i..i + e]).to_string();
        let size = usize::from_str_radix(line.split(';').next().unwrap_or("").trim(), 16).unwrap_or(0);
        i += e + 2;
        if size == 0 || i.checked_add(size).is_none_or(|end| end > b.len()) {
            break;
        }
        out.extend_from_slice(&b[i..i + size]);
        i += size + 2;
    }
    out
}

/// http://192.168.0.1:5000/path → (IP, ポート, パス)。IPv4 の数字の URL だけ受け付ける
pub fn url_parts(url: &str) -> Option<(Ipv4Addr, u16, String)> {
    let rest = url.strip_prefix("http://")?;
    let (hostport, path) = match rest.find('/') {
        Some(i) => (&rest[..i], rest[i..].to_string()),
        None => (rest, "/".to_string()),
    };
    let (h, p) = match hostport.rsplit_once(':') {
        Some((h, p)) => (h, p.parse().ok()?),
        None => (hostport, 80),
    };
    Some((h.parse().ok()?, p, path))
}

/// 名前空間の接頭辞を無視して、最初の <*:local>…</*:local> の中身を返す
pub fn xml_text(xml: &str, local: &str) -> Option<String> {
    let mut from = 0;
    while let Some(p) = xml[from..].find('<') {
        let start = from + p + 1;
        let end = start + xml[start..].find('>')?;
        let tag = &xml[start..end];
        from = end;
        if tag.starts_with('/') || tag.starts_with('?') || tag.starts_with('!') {
            continue;
        }
        let name = tag.split_whitespace().next().unwrap_or("");
        let lname = name.rsplit(':').next().unwrap_or("");
        if lname == local && !tag.ends_with('/') {
            let close = xml[end..].find("</")?;
            let v = xml[end + 1..end + close].trim();
            let v = v
                .replace("&amp;", "&")
                .replace("&lt;", "<")
                .replace("&gt;", ">")
                .replace("&quot;", "\"")
                .replace("&apos;", "'");
            return Some(clean_text(&v));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dechunk_survives_huge_sizes() {
        assert_eq!(dechunk(b"3\r\nabc\r\n0\r\n\r\n"), b"abc");
        assert!(dechunk(b"ffffffffffffffff\r\nabc").is_empty());
    }
    #[test]
    fn xml_text_ignores_prefix() {
        let x = r#"<a:Env><u:Manufacturer xml:lang="ja">NEC &amp; Co</u:Manufacturer><Model/></a:Env>"#;
        assert_eq!(xml_text(x, "Manufacturer").as_deref(), Some("NEC & Co"));
        assert_eq!(xml_text(x, "Nothing"), None);
    }
    #[test]
    fn dechunk_works() {
        assert_eq!(dechunk(b"3\r\nabc\r\n2\r\nde\r\n0\r\n\r\n"), b"abcde");
    }
    #[test]
    fn url_parts_only_ipv4() {
        assert_eq!(url_parts("http://192.168.0.1:5000/x.xml"), Some(("192.168.0.1".parse().unwrap(), 5000, "/x.xml".into())));
        assert_eq!(url_parts("http://10.0.0.1"), Some(("10.0.0.1".parse().unwrap(), 80, "/".into())));
        assert!(url_parts("http://evil.example/x").is_none());
        assert!(url_parts("https://192.168.0.1/").is_none());
    }
}

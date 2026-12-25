//! 管理画面の HTTP 応答（ログイン前に見える範囲）からメーカー・機種の手がかりを拾う。
//! 送るのは `GET /` だけ。パスワードは送らない。
use super::http_request;
use crate::model::{clean_text, HttpInfo};
use std::net::Ipv4Addr;
use std::time::Duration;

/// ルータの管理画面がよく使うポート（NTT のホームゲートウェイは 8888）
pub const ADMIN_PORTS: [u16; 3] = [80, 8888, 8000];

pub fn probe(ip: Ipv4Addr, ports: &[u16], timeout: Duration) -> Vec<HttpInfo> {
    ports
        .iter()
        .filter_map(|&p| {
            let raw = http_request(ip, p, "GET", "/", &[], &[], timeout)?;
            parse_response(p, &raw)
        })
        .collect()
}

/// 応答の頭と本文の <title> を読む
pub fn parse_response(port: u16, raw: &[u8]) -> Option<HttpInfo> {
    let sep = raw.windows(4).position(|w| w == b"\r\n\r\n").unwrap_or(raw.len());
    let head = String::from_utf8_lossy(&raw[..sep]).to_string();
    let mut lines = head.lines();
    let status: u16 = lines.next()?.split_whitespace().nth(1)?.parse().ok()?;
    let mut info = HttpInfo {
        port,
        status,
        ..Default::default()
    };
    for l in lines {
        let Some((k, v)) = l.split_once(':') else {
            continue;
        };
        let v = clean_text(v);
        match k.trim().to_ascii_lowercase().as_str() {
            "server" => info.server = Some(v),
            "location" => info.location = Some(v),
            "www-authenticate" => info.realm = realm(&v).or(Some(v)),
            _ => {}
        }
    }
    let body = if sep + 4 <= raw.len() { &raw[sep + 4..] } else { &[][..] };
    let body = String::from_utf8_lossy(&body[..body.len().min(64 * 1024)]).to_string();
    info.title = title(&body);
    Some(info)
}

fn realm(v: &str) -> Option<String> {
    let i = v.to_ascii_lowercase().find("realm=")?;
    let r = v[i + 6..].trim_start_matches('"');
    let end = r.find('"').unwrap_or(r.len());
    let r = clean_text(&r[..end]);
    (!r.is_empty()).then_some(r)
}

fn title(body: &str) -> Option<String> {
    let lower = body.to_ascii_lowercase();
    let s = lower.find("<title")?;
    let s = s + lower[s..].find('>')? + 1;
    let e = s + lower[s..].find("</title")?;
    let t = clean_text(&body[s..e]);
    (!t.is_empty()).then_some(t)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_realm_title_server() {
        let raw = b"HTTP/1.1 401 Unauthorized\r\nServer: httpd\r\nWWW-Authenticate: Basic realm=\"AirStation WHR-G301N\"\r\n\r\n<html><TITLE>Login</TITLE></html>";
        let i = parse_response(80, raw).unwrap();
        assert_eq!(i.status, 401);
        assert_eq!(i.realm.as_deref(), Some("AirStation WHR-G301N"));
        assert_eq!(i.title.as_deref(), Some("Login"));
        assert_eq!(i.server.as_deref(), Some("httpd"));
    }
    #[test]
    fn redirect() {
        let raw = b"HTTP/1.0 302 Found\r\nLocation: http://aterm.me/index.cgi\r\n\r\n";
        let i = parse_response(80, raw).unwrap();
        assert_eq!(i.location.as_deref(), Some("http://aterm.me/index.cgi"));
        assert!(i.title.is_none());
    }
    #[test]
    fn garbage_is_none() {
        assert!(parse_response(80, b"SSH-2.0-dropbear\r\n").is_none());
    }
}

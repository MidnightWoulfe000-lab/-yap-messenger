//! The wake-up: an empty HTTPS POST to a friend's UnifiedPush address, through Tor. It carries
//! nothing (no body, no sender, no label), so the push service learns only that the phone was
//! woken. URLs are never logged and never appear in errors.

use crate::client::{Connector, Io};
use crate::relays::Address;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// Circuits tried before giving up, and how long each may take to connect.
const TRIES: u32 = 4;
const CONNECT_TRY: Duration = Duration::from_secs(12);
/// Longest silence (ntfy sends a keepalive about every 45 seconds) before a stream is called dead.
pub const IDLE: Duration = Duration::from_secs(100);
/// Longest address accepted.
pub const MAX_URL: usize = 512;

/// The parts of an `https://` address: where to connect and what to ask for.
#[derive(Debug, PartialEq, Eq)]
pub struct Target {
    pub address: Address,
    pub host_header: String,
    pub path: String,
}

pub fn parse(url: &str) -> Result<Target, String> {
    const BAD: &str = "push address is not valid";
    if url.len() > MAX_URL || url.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(BAD.into());
    }
    let rest = url.strip_prefix("https://").ok_or(BAD)?;
    let (authority, path) = match rest.find(['/', '?']) {
        Some(i) if rest.as_bytes()[i] == b'/' => (&rest[..i], rest[i..].to_owned()),
        Some(i) => (&rest[..i], format!("/{}", &rest[i..])),
        None => (rest, "/".to_owned()),
    };
    if authority.contains('@') || authority.is_empty() {
        return Err(BAD.into());
    }
    let (host, port) = match authority.rsplit_once(':') {
        Some((h, p)) => (h, p.parse::<u16>().map_err(|_| BAD)?),
        None => (authority, 443),
    };
    if host.is_empty() || host.starts_with('[') {
        return Err(BAD.into());
    }
    Ok(Target {
        address: Address {
            host: host.to_owned(),
            port,
            tls: true,
        },
        host_header: authority.to_owned(),
        path,
    })
}

/// Sends the empty POST and returns the HTTP status code. `limit` covers connecting and answering.
pub async fn post_empty<C: Connector>(
    connector: &C,
    url: &str,
    limit: Duration,
) -> Result<u16, String> {
    let target = parse(url)?;
    let work = async {
        connector.ready().await?;
        // A Tor exit may be unable to reach the service: try a few circuits.
        let mut tried = 0;
        let mut io: Box<dyn Io> = loop {
            tried += 1;
            let isolation = connector.isolation();
            match tokio::time::timeout(CONNECT_TRY, connector.connect(&target.address, &isolation))
                .await
            {
                Ok(Ok(io)) => break io,
                Ok(Err(e)) if tried >= TRIES => {
                    // The reason, without the push service's name.
                    let why = e.replace(&target.address.host, "<host>");
                    return Err(format!(
                        "could not reach the push service: {}",
                        why.chars().take(120).collect::<String>()
                    ));
                }
                Err(_) if tried >= TRIES => return Err("could not reach the push service".into()),
                _ => {}
            }
        };
        let request = format!(
            "POST {} HTTP/1.1\r\nHost: {}\r\nContent-Length: 0\r\nConnection: close\r\nUser-Agent: yap\r\n\r\n",
            target.path, target.host_header
        );
        io.write_all(request.as_bytes())
            .await
            .map_err(|_| "could not send".to_owned())?;
        io.flush().await.map_err(|_| "could not send".to_owned())?;
        let mut head = Vec::new();
        let mut buf = [0u8; 256];
        while head.len() < 1024 && !head.windows(2).any(|w| w == b"\r\n") {
            let n = io
                .read(&mut buf)
                .await
                .map_err(|_| "no answer".to_owned())?;
            if n == 0 {
                break;
            }
            head.extend_from_slice(&buf[..n]);
        }
        let _ = io.shutdown().await;
        let line = String::from_utf8_lossy(&head);
        line.split_whitespace()
            .nth(1)
            .and_then(|c| c.parse::<u16>().ok())
            .ok_or_else(|| "unexpected answer".to_owned())
    };
    match tokio::time::timeout(limit, work).await {
        Ok(r) => r,
        Err(_) => Err("push timed out".into()),
    }
}

/// What one line of an ntfy JSON stream says. Only the kind and the message id matter: the
/// content of a wake-up is always empty (or ntfy's own default text) and is never read.
#[derive(Debug, PartialEq, Eq)]
pub enum StreamEvent {
    /// The subscription is open.
    Open,
    /// About every 45 seconds, so a quiet connection can be told from a dead one.
    Keepalive,
    /// Something was sent to the topic: wake up. `id` is what to ask `since` from next time.
    Message { id: String },
    /// Anything else (including lines that are not JSON).
    Other,
}

pub fn parse_stream_line(line: &str) -> StreamEvent {
    let line = line.trim();
    let (Some(a), Some(b)) = (line.find('{'), line.rfind('}')) else {
        return StreamEvent::Other;
    };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&line[a..=b]) else {
        return StreamEvent::Other;
    };
    match v["event"].as_str() {
        Some("open") => StreamEvent::Open,
        Some("keepalive") => StreamEvent::Keepalive,
        Some("message") => match v["id"].as_str() {
            Some(id) if id.len() <= 64 => StreamEvent::Message { id: id.to_owned() },
            _ => StreamEvent::Message { id: String::new() },
        },
        _ => StreamEvent::Other,
    }
}

/// Listens to an ntfy topic for up to `limit`, returning at the first message (its id) or `None`
/// when the time is up. `url` is the topic address (`https://ntfy.sh/<topic>`); the stream is
/// `<url>/json?since=<since>`. If nothing (not even a keepalive) arrives for `IDLE`, the
/// connection is treated as dead. The address is never logged or put in an error.
pub async fn listen_once<C: Connector>(
    connector: &C,
    url: &str,
    since: &str,
    limit: Duration,
) -> Result<Option<String>, String> {
    if since.is_empty()
        || since.len() > 64
        || !since
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err("since is not valid".into());
    }
    let target = parse(url)?;
    if target.path.contains('?') {
        return Err("push address is not valid".into());
    }
    let path = format!("{}/json?since={}", target.path.trim_end_matches('/'), since);
    let work = async {
        connector.ready().await?;
        let mut tried = 0;
        let mut io: Box<dyn Io> = loop {
            tried += 1;
            let isolation = connector.isolation();
            match tokio::time::timeout(CONNECT_TRY, connector.connect(&target.address, &isolation))
                .await
            {
                Ok(Ok(io)) => break io,
                _ if tried >= TRIES => return Err("could not reach the push service".into()),
                _ => {}
            }
        };
        // HTTP/1.0 so the answer is not chunked and arrives as plain lines.
        let request = format!(
            "GET {} HTTP/1.0\r\nHost: {}\r\nAccept: application/x-ndjson\r\nUser-Agent: yap\r\n\r\n",
            path, target.host_header
        );
        io.write_all(request.as_bytes())
            .await
            .map_err(|_| "could not send".to_owned())?;
        io.flush().await.map_err(|_| "could not send".to_owned())?;
        let mut pending: Vec<u8> = Vec::new();
        let mut buf = [0u8; 1024];
        let mut headers_done = false;
        loop {
            let n = match tokio::time::timeout(IDLE, io.read(&mut buf)).await {
                Ok(Ok(0)) => return Err("the push service closed the connection".into()),
                Ok(Ok(n)) => n,
                Ok(Err(_)) => return Err("the connection failed".into()),
                Err(_) => return Err("the connection went quiet".into()),
            };
            pending.extend_from_slice(&buf[..n]);
            if pending.len() > 64 * 1024 {
                return Err("unexpected answer".into());
            }
            if !headers_done {
                let Some(end) = pending.windows(4).position(|w| w == b"\r\n\r\n") else {
                    continue;
                };
                let head = String::from_utf8_lossy(&pending[..end]).into_owned();
                let status = head
                    .split_whitespace()
                    .nth(1)
                    .and_then(|c| c.parse::<u16>().ok());
                if status != Some(200) {
                    return Err(format!("the push service answered {}", status.unwrap_or(0)));
                }
                pending.drain(..end + 4);
                headers_done = true;
            }
            while let Some(i) = pending.iter().position(|b| *b == b'\n') {
                let line = String::from_utf8_lossy(&pending[..i]).into_owned();
                pending.drain(..=i);
                if let StreamEvent::Message { id } = parse_stream_line(&line) {
                    let _ = io.shutdown().await;
                    return Ok(Some(id));
                }
            }
        }
    };
    match tokio::time::timeout(limit, work).await {
        Ok(r) => r,
        Err(_) => Ok(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_parse_and_bad_ones_are_refused() {
        let t = parse("https://ntfy.sh/up123?x=1").unwrap();
        assert_eq!(t.address.host, "ntfy.sh");
        assert_eq!(t.address.port, 443);
        assert_eq!(t.path, "/up123?x=1");
        let t = parse("https://push.example:8443").unwrap();
        assert_eq!((t.address.port, t.path.as_str()), (8443, "/"));
        assert!(parse("http://ntfy.sh/a").is_err());
        assert!(parse("https://user@ntfy.sh/a").is_err());
        assert!(parse("https://ntfy.sh/a b").is_err());
        assert!(parse(&format!("https://x.sh/{}", "a".repeat(600))).is_err());
        assert!(parse("https://").is_err());
    }

    #[test]
    fn stream_lines_are_told_apart() {
        assert_eq!(
            parse_stream_line(r#"{"id":"a","time":1,"event":"open","topic":"t"}"#),
            StreamEvent::Open
        );
        assert_eq!(
            parse_stream_line(r#"{"id":"b","event":"keepalive"}"#),
            StreamEvent::Keepalive
        );
        assert_eq!(
            parse_stream_line("{\"id\":\"c1\",\"event\":\"message\",\"message\":\"triggered\"}\r"),
            StreamEvent::Message { id: "c1".into() }
        );
        assert_eq!(parse_stream_line("1f4"), StreamEvent::Other);
        assert_eq!(parse_stream_line("{not json}"), StreamEvent::Other);
        assert_eq!(
            parse_stream_line(r#"{"event":"poll_request"}"#),
            StreamEvent::Other
        );
    }
}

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
}

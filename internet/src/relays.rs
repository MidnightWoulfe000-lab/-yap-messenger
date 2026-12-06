//! The built-in relay list and the per-label ranking both phones compute.
//!
//! The list is the relays that passed the survey in `experiments/arti-nostr/README.md` (13
//! reliable, then 3 that passed two of three round trips), in that order. For each label the
//! list is ranked by SHA-256(label || relay URL), so a sender and a collector agree on the order
//! without sharing or announcing anything.

use sha2::{Digest, Sha256};

/// Relay URLs in the order of the survey. Changing this list changes where every label is
/// looked for, so it only changes with an app update.
pub const RELAYS: [&str; 16] = [
    "wss://nostr.21crypto.ch",
    "wss://relay.angor.io",
    "wss://relay.illuminodes.com",
    "wss://relay.nostr.net",
    "wss://nostr.stakey.net",
    "wss://nostr.sathoarder.com",
    "wss://nostr.azzamo.net",
    "wss://nostr-02.yakihonne.com",
    "wss://nostr-01.yakihonne.com",
    "wss://relay.nostr.wirednet.jp",
    "wss://nostr.bitcoiner.social",
    "wss://nostr.data.haus",
    "wss://relay.nostrcheck.me",
    "wss://relay.primal.net",
    "wss://relay.damus.io",
    "wss://relay.snort.social",
];

/// Posting stops after this many relays have stored the event.
pub const POST_TO: usize = 3;
/// Collecting asks this many relays, taken from the top of the ranked list.
pub const COLLECT_FROM: usize = 5;

/// `relays` ordered by SHA-256(label || url), smallest first. Deterministic, so both phones agree.
pub fn rank<S: AsRef<str>>(label: &[u8; 16], relays: &[S]) -> Vec<String> {
    let mut scored: Vec<([u8; 32], String)> = relays
        .iter()
        .map(|url| {
            let mut hash = Sha256::new();
            hash.update(label);
            hash.update(url.as_ref().as_bytes());
            (hash.finalize().into(), url.as_ref().to_owned())
        })
        .collect();
    scored.sort();
    scored.into_iter().map(|(_, url)| url).collect()
}

/// Where to connect: `wss://host[:port][/]` or (for tests) `ws://host:port`.
#[derive(Debug, PartialEq, Eq, Clone)]
pub struct Address {
    pub host: String,
    pub port: u16,
    pub tls: bool,
}

impl Address {
    pub fn parse(url: &str) -> Result<Self, String> {
        let (tls, rest) = if let Some(rest) = url.strip_prefix("wss://") {
            (true, rest)
        } else if let Some(rest) = url.strip_prefix("ws://") {
            (false, rest)
        } else {
            return Err("relay address must start with wss:// or ws://".into());
        };
        let authority = rest.split('/').next().unwrap_or_default();
        let (host, port) = match authority.rsplit_once(':') {
            Some((host, port)) => (host, port.parse().map_err(|_| "bad relay port".to_owned())?),
            None => (authority, if tls { 443 } else { 80 }),
        };
        if host.is_empty() {
            return Err("relay host missing".into());
        }
        Ok(Self {
            host: host.to_owned(),
            port,
            tls,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranking_is_deterministic_and_complete() {
        let label = [7u8; 16];
        let first = rank(&label, &RELAYS);
        assert_eq!(first, rank(&label, &RELAYS));
        let mut sorted = first.clone();
        sorted.sort();
        let mut all: Vec<String> = RELAYS.iter().map(|s| s.to_string()).collect();
        all.sort();
        assert_eq!(sorted, all);
        // The input order does not matter.
        let mut reversed: Vec<&str> = RELAYS.to_vec();
        reversed.reverse();
        assert_eq!(first, rank(&label, &reversed));
    }

    #[test]
    fn different_labels_rank_differently() {
        let a = rank(&[1u8; 16], &RELAYS);
        let b = rank(&[2u8; 16], &RELAYS);
        assert_ne!(a, b);
    }

    #[test]
    fn ranking_matches_a_hand_computed_hash() {
        // SHA-256 over 16 zero bytes followed by the URL, computed independently of this code.
        let label = [0u8; 16];
        let ranked = rank(&label, &["wss://a.example", "wss://b.example"]);
        let digest = |url: &str| {
            let mut h = Sha256::new();
            h.update([0u8; 16]);
            h.update(url.as_bytes());
            h.finalize()
        };
        let expected = if digest("wss://a.example") < digest("wss://b.example") {
            ["wss://a.example", "wss://b.example"]
        } else {
            ["wss://b.example", "wss://a.example"]
        };
        assert_eq!(ranked, expected);
    }

    #[test]
    fn addresses_parse() {
        assert_eq!(
            Address::parse("wss://relay.example/").unwrap(),
            Address {
                host: "relay.example".into(),
                port: 443,
                tls: true
            }
        );
        assert_eq!(
            Address::parse("ws://127.0.0.1:9000").unwrap(),
            Address {
                host: "127.0.0.1".into(),
                port: 9000,
                tls: false
            }
        );
        assert!(Address::parse("http://x").is_err());
        assert!(Address::parse("wss://").is_err());
        assert!(Address::parse("ws://h:notaport").is_err());
    }
}

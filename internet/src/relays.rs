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

/// Relays that publish an onion address: `(clearnet URL, onion host)`. The ranking is always
/// computed from the clearnet URL, so adding or removing an onion address never moves a relay in
/// any label's ranking, and an onion address reaches the same relay with the same storage, so it
/// does not change where a message is found. Each entry needs a source: a relay's NIP-11
/// document (`curl -H "Accept: application/nostr+json" https://<host>`) or its operator's own
/// documentation, named in a comment beside it. Never guess an address.
///
/// Real traffic keeps using the clearnet address. A background probe tries `ws://` then `wss://`
/// on the onion host (the operators document no scheme); only a probe that completes a WebSocket
/// handshake makes the onion route preferred, with the scheme that worked.
///
/// Checked on 7 December 2026: all 16 relays' NIP-11 documents (see
/// docs/proposals/internet-v2-stage2.md, "Relay health and onion relays"); only one names an
/// onion address.
pub const ONIONS: [(&str, &str); 1] = [(
    "wss://relay.nostr.net",
    // Source: https://relay.nostr.net (NIP-11 document, Accept: application/nostr+json),
    // description: "Available over tor: gpatxsm6gqqehe4i7ibqihhtannmhzxrj3zcp7vxrresj4hpeypdrdyd.onion"
    "gpatxsm6gqqehe4i7ibqihhtannmhzxrj3zcp7vxrresj4hpeypdrdyd.onion",
)];

/// The onion host for a clearnet relay URL, if the relay lists one.
pub fn onion_for(url: &str) -> Option<&'static str> {
    ONIONS
        .iter()
        .find(|(clear, _)| *clear == url)
        .map(|(_, onion)| *onion)
}

/// How many unhealthy or failed relays a post may step past: the collector's reach beyond the
/// relays a post goes to.
pub const MAX_SKIPS: usize = COLLECT_FROM - POST_TO;

// WHY A MESSAGE IS STILL FOUND WHEN PHONES HOLD DIFFERENT HEALTH DATA
//
// Health data is local to each phone, but the ranking R = rank(label) is not: it is computed from
// the label and the built-in list only, and health never reorders it.
//
// * A collector always asks R[0..COLLECT_FROM] (5 relays), whatever its health data. Its health
//   data only ever adds relays (`collect_set`), never removes one from that set.
// * A poster walks R in order and takes the first POST_TO (3) relays it does not skip. It may
//   skip an unhealthy relay only while (relays skipped + relays that failed) is below MAX_SKIPS
//   (2). So the k-th relay it posts to is at position k - 1 + (skipped + failed) <= 2 + 2 = 4.
//   Every relay a post stores on is therefore inside R[0..5].
//
// Hence, with any sender health set and any receiver health set, every relay holding the message
// is a relay the receiver asks. This is the same guarantee as before health existed (a post went
// to R[0..3], or lower down after real failures), and it holds as long as at most two relays are
// skipped or failed during that post. A third failure still sends the post to R[5..], as it did
// before; the collector then finds it only if its own health data added that relay. The live
// subscription asks fewer relays (R[0..3] plus spares), but it is only a faster route: the
// periodic collect round asks R[0..5] regardless.

/// The relays to post to, walking a label's ranking in order. Skips a relay `unhealthy` calls
/// unhealthy only while the skip budget (see above) allows, so a post never lands outside the
/// collector's reach by skipping alone.
pub struct PostWalk<'a> {
    ranked: &'a [String],
    next: usize,
    spent: usize,
}

impl<'a> PostWalk<'a> {
    pub fn new(ranked: &'a [String]) -> Self {
        Self {
            ranked,
            next: 0,
            spent: 0,
        }
    }

    /// A relay this walk chose has failed or refused: it uses up one of the skips.
    pub fn failed(&mut self) {
        self.spent += 1;
    }

    /// The next relay to try, or `None` at the end of the ranking.
    pub fn next_target(&mut self, unhealthy: impl Fn(&str) -> bool) -> Option<String> {
        while self.next < self.ranked.len() {
            let url = &self.ranked[self.next];
            self.next += 1;
            if self.spent < MAX_SKIPS && unhealthy(url) {
                self.spent += 1;
                continue;
            }
            return Some(url.clone());
        }
        None
    }
}

/// The relays a collector asks: the first [`COLLECT_FROM`] of the ranking, always, plus the next
/// relay down the ranking for each of those that `unhealthy` calls unhealthy (a relay that is
/// itself unhealthy is not added), so coverage by working relays stays at the usual count.
pub fn collect_set(ranked: &[String], unhealthy: impl Fn(&str) -> bool) -> Vec<String> {
    let base = COLLECT_FROM.min(ranked.len());
    let mut asked: Vec<String> = ranked[..base].to_vec();
    let mut extra = ranked[base..].iter().filter(|u| !unhealthy(u));
    for _ in ranked[..base].iter().filter(|u| unhealthy(u)) {
        match extra.next() {
            Some(url) => asked.push(url.clone()),
            None => break,
        }
    }
    asked
}

/// Whether the live spare at `position` (3 or 4 in the ranking) should be connected: when fewer
/// than `wanted` of the relays before it are healthy, and it is not unhealthy itself.
pub fn spare_needed(
    ranked: &[String],
    position: usize,
    wanted: usize,
    unhealthy: impl Fn(&str) -> bool,
) -> bool {
    let Some(own) = ranked.get(position) else {
        return false;
    };
    !unhealthy(own) && ranked[..position].iter().filter(|u| !unhealthy(u)).count() < wanted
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

    fn names(n: usize) -> Vec<String> {
        (0..n).map(|i| format!("wss://r{i}.example")).collect()
    }

    #[test]
    fn collect_set_keeps_the_ranked_five_and_adds_one_per_unhealthy() {
        let ranked = names(8);
        assert_eq!(collect_set(&ranked, |_| false), ranked[..5].to_vec());
        let bad = |u: &str| u == "wss://r1.example" || u == "wss://r5.example";
        let asked = collect_set(&ranked, bad);
        // r1 is unhealthy, so one more is added; r5 is unhealthy too, so it is r6.
        assert_eq!(asked[..5], ranked[..5]);
        assert_eq!(asked[5..], [ranked[6].clone()]);
        // Never fewer than the ranked five, even with everything unhealthy.
        assert_eq!(collect_set(&ranked, |_| true), ranked[..5].to_vec());
    }

    #[test]
    fn a_post_never_skips_out_of_the_collectors_reach() {
        let ranked = names(10);
        // Everything unhealthy: only two are skipped, so the post uses r2, r3, r4.
        let mut walk = PostWalk::new(&ranked);
        let picks: Vec<String> = (0..3)
            .map(|_| walk.next_target(|_| true).unwrap())
            .collect();
        assert_eq!(picks, ranked[2..5].to_vec());
        // Failures share the budget: r0 failed, so only one more skip is allowed.
        let mut walk = PostWalk::new(&ranked);
        walk.failed();
        let all_bad = |_: &str| true;
        assert_eq!(walk.next_target(all_bad).unwrap(), ranked[1]);
        assert_eq!(walk.next_target(all_bad).unwrap(), ranked[2]);
    }

    #[test]
    fn spares_are_needed_only_when_the_ranked_relays_are_short_of_healthy_ones() {
        let ranked = names(8);
        let none = |_: &str| false;
        assert!(!spare_needed(&ranked, 3, 3, none));
        assert!(spare_needed(&ranked, 3, 3, |u| u == "wss://r0.example"));
        assert!(!spare_needed(&ranked, 4, 3, |u| u == "wss://r0.example"));
        assert!(spare_needed(&ranked, 4, 3, |u| u == "wss://r0.example"
            || u == "wss://r1.example"));
        assert!(!spare_needed(&ranked, 3, 3, |u| u == "wss://r0.example"
            || u == "wss://r3.example"));
    }

    #[test]
    fn listed_onion_addresses_belong_to_listed_relays_and_parse() {
        for (clear, onion) in ONIONS {
            assert!(RELAYS.contains(&clear), "{clear} is not a listed relay");
            assert_eq!(onion_for(clear), Some(onion));
            let address = Address::parse(&format!("ws://{onion}")).unwrap();
            assert!(address.host.ends_with(".onion") && address.host.len() == 62);
        }
        assert_eq!(onion_for("wss://not.listed"), None);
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

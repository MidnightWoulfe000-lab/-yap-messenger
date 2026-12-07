//! What this phone has seen of each relay, kept in memory only.
//!
//! Every relay operation records an outcome per relay host. After three failures in a row (other
//! than `too-large` and `invalid`, which say the relay is alive and objected to the event) a relay
//! is "unhealthy" for 5 minutes, then 15, then 60 on each further failure, and healthy again after
//! one success. Nothing here names a chat or a label: only hosts, counts, a kind and the first
//! 60 characters of the relay's own reason text.
//!
//! **Health never changes a label's ranking.** The ranking is [`crate::relays::rank`], the same on
//! every phone. Health only decides, locally, whether a poster skips a relay (within a budget, see
//! [`crate::relays::post_plan`]) and whether a collector asks one more relay besides the ranked
//! set (see [`crate::relays::collect_set`]). The argument for why a message is still found is
//! written in `relays.rs` and in docs/proposals/internet-v2-stage2.md.

use std::{
    collections::HashMap,
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};

/// Consecutive counted failures before a relay is unhealthy.
pub const FAILURES_TO_UNHEALTHY: u32 = 3;
/// Back-off after the first, second and later times a relay is marked unhealthy.
pub const BACKOFF_MS: [u64; 3] = [5 * 60_000, 15 * 60_000, 60 * 60_000];
/// How much of a relay's own reason text is kept.
const REASON_CHARS: usize = 60;

/// Why an operation on a relay did not work.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    RateLimited,
    TooLarge,
    Blocked,
    Invalid,
    Timeout,
    ConnectFailed,
    Other,
}

impl Kind {
    /// The name shown in logs and handed to the host.
    pub fn name(self) -> &'static str {
        match self {
            Kind::RateLimited => "rate-limited",
            Kind::TooLarge => "too-large",
            Kind::Blocked => "blocked",
            Kind::Invalid => "invalid",
            Kind::Timeout => "timeout",
            Kind::ConnectFailed => "connect-failed",
            Kind::Other => "other",
        }
    }

    /// Whether this kind counts towards a relay being unhealthy. `too-large` and `invalid` mean
    /// the relay answered and disliked this event, not that the relay is struggling.
    pub fn counts(self) -> bool {
        !matches!(self, Kind::TooLarge | Kind::Invalid)
    }

    /// Classifies a relay's own reason text (an `OK false` message, a NOTICE or a CLOSED reason).
    /// NIP-01 prefixes first (`rate-limited:`, `blocked:`, `invalid:`, `pow:`, `restricted:`,
    /// `auth-required:`, `error:`), then common wording.
    pub fn from_reason(reason: &str) -> Kind {
        let r = reason.trim().to_ascii_lowercase();
        let has = |words: &[&str]| words.iter().any(|w| r.contains(w));
        if r.starts_with("rate-limited")
            || has(&["rate limit", "rate-limit", "too many", "slow down"])
        {
            Kind::RateLimited
        } else if has(&[
            "too large",
            "too big",
            "too long",
            "message too",
            "max size",
            "size limit",
        ]) {
            Kind::TooLarge
        } else if r.starts_with("blocked")
            || r.starts_with("restricted")
            || r.starts_with("auth-required")
            || r.starts_with("pow")
            || has(&[
                "restricted",
                "auth-required",
                "not authorized",
                "payment",
                "whitelist",
            ])
        {
            Kind::Blocked
        } else if r.starts_with("invalid") {
            Kind::Invalid
        } else {
            Kind::Other
        }
    }
}

/// One operation's outcome on a relay.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    pub kind: Kind,
    /// The relay's own words (or ours for timeouts and connection failures), unshortened.
    pub reason: String,
}

impl Failure {
    pub fn new(kind: Kind, reason: impl Into<String>) -> Self {
        Self {
            kind,
            reason: reason.into(),
        }
    }

    /// A relay said no, in its own words.
    pub fn refused(reason: &str) -> Self {
        Self::new(Kind::from_reason(reason), reason)
    }

    pub fn timeout(reason: &str) -> Self {
        Self::new(Kind::Timeout, reason)
    }

    pub fn connect(reason: impl Into<String>) -> Self {
        Self::new(Kind::ConnectFailed, reason)
    }
}

impl Failure {
    /// The relay answered and said no (as opposed to not answering or not connecting).
    pub fn is_refusal(&self) -> bool {
        !matches!(self.kind, Kind::Timeout | Kind::ConnectFailed)
    }
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.is_refusal() {
            write!(f, "refused: {}", self.reason)
        } else {
            f.write_str(&self.reason)
        }
    }
}

/// The counters for one relay host.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HostHealth {
    pub ok: u64,
    /// Refusals: the relay answered with a no (any kind of reason text).
    pub refused: u64,
    pub timeouts: u64,
    pub connect_failed: u64,
    /// `kind: first 60 characters of the reason` for the latest failure.
    pub last_reason: String,
    pub unhealthy_until_ms: u64,
    consecutive: u32,
    level: usize,
    /// The onion route (when the relay lists one): the scheme a probe proved, if any; real
    /// traffic uses the clearnet address until then.
    pub onion_scheme: Option<&'static str>,
    onion_probe_after_ms: u64,
    onion_level: usize,
}

/// Health of every relay host seen, behind a lock. All methods take the current time so tests can
/// run a clock of their own.
#[derive(Debug, Default)]
pub struct Health {
    hosts: Mutex<HashMap<String, HostHealth>>,
}

/// Milliseconds since 1970 by the phone's clock.
pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

impl Health {
    fn with<R>(&self, host: &str, f: impl FnOnce(&mut HostHealth) -> R) -> R {
        let mut hosts = self.hosts.lock().unwrap_or_else(|p| p.into_inner());
        f(hosts.entry(host.to_owned()).or_default())
    }

    pub fn ok(&self, host: &str) {
        self.with(host, |h| {
            h.ok += 1;
            h.consecutive = 0;
            h.level = 0;
            h.unhealthy_until_ms = 0;
        });
    }

    /// Records a failure and gives the new state. Returns true when this failure made (or kept)
    /// the relay unhealthy.
    pub fn failed(&self, host: &str, failure: &Failure, now: u64) -> bool {
        self.with(host, |h| {
            match failure.kind {
                Kind::Timeout => h.timeouts += 1,
                Kind::ConnectFailed => h.connect_failed += 1,
                _ => h.refused += 1,
            }
            let raw: String = failure.reason.chars().take(REASON_CHARS).collect();
            h.last_reason = format!("{}: {raw}", failure.kind.name());
            if failure.kind.counts() {
                h.consecutive += 1;
                if h.consecutive >= FAILURES_TO_UNHEALTHY {
                    h.unhealthy_until_ms = now + BACKOFF_MS[h.level.min(BACKOFF_MS.len() - 1)];
                    h.level = (h.level + 1).min(BACKOFF_MS.len() - 1);
                }
            }
            h.unhealthy_until_ms > now
        })
    }

    /// An onion route that was preferred (or probed) failed: the preference is dropped and the
    /// route is probed again only after the back-off (5, 15, then 60 minutes). Counted as a
    /// connection failure of the onion route only: the host's own consecutive count is untouched.
    pub fn onion_failed(&self, host: &str, reason: &str, now: u64) {
        self.with(host, |h| {
            h.connect_failed += 1;
            let raw: String = reason.chars().take(REASON_CHARS).collect();
            h.last_reason = format!("{}: onion: {raw}", Kind::ConnectFailed.name());
            h.onion_scheme = None;
            h.onion_probe_after_ms = now + BACKOFF_MS[h.onion_level.min(BACKOFF_MS.len() - 1)];
            h.onion_level = (h.onion_level + 1).min(BACKOFF_MS.len() - 1);
        });
    }

    /// A probe completed a WebSocket handshake over the onion address with this scheme (`ws` or
    /// `wss`): real traffic may now prefer the onion route.
    pub fn onion_proved(&self, host: &str, scheme: &'static str) {
        self.with(host, |h| {
            h.onion_scheme = Some(scheme);
            h.onion_probe_after_ms = 0;
            h.onion_level = 0;
        });
    }

    /// The scheme to use for the onion route, only once a probe has proved it works.
    pub fn onion_scheme(&self, host: &str) -> Option<&'static str> {
        self.with(host, |h| h.onion_scheme)
    }

    /// Claims a probe: true when the route is not proven and its back-off is over. The next probe
    /// is not due for a back-off period, so a probe runs at most once per period.
    pub fn try_start_probe(&self, host: &str, now: u64) -> bool {
        self.with(host, |h| {
            if h.onion_scheme.is_some() || now < h.onion_probe_after_ms {
                return false;
            }
            h.onion_probe_after_ms = now + BACKOFF_MS[h.onion_level.min(BACKOFF_MS.len() - 1)];
            true
        })
    }

    pub fn is_unhealthy(&self, host: &str, now: u64) -> bool {
        self.hosts
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(host)
            .is_some_and(|h| h.unhealthy_until_ms > now)
    }

    /// When the relay's back-off ends (unix milliseconds); 0 when it is not unhealthy.
    pub fn unhealthy_until_ms(&self, host: &str) -> u64 {
        self.hosts
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(host)
            .map_or(0, |h| h.unhealthy_until_ms)
    }

    /// Every host seen, sorted by name.
    pub fn snapshot(&self) -> Vec<(String, HostHealth)> {
        let hosts = self.hosts.lock().unwrap_or_else(|p| p.into_inner());
        let mut all: Vec<(String, HostHealth)> =
            hosts.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
        all.sort_by(|a, b| a.0.cmp(&b.0));
        all
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reasons_are_classified() {
        let k = Kind::from_reason;
        assert_eq!(k("rate-limited: slow down"), Kind::RateLimited);
        assert_eq!(k("blocked: not on the list"), Kind::Blocked);
        assert_eq!(k("restricted: paid relay"), Kind::Blocked);
        assert_eq!(k("auth-required: please sign in"), Kind::Blocked);
        assert_eq!(k("pow: 20 bits needed"), Kind::Blocked);
        assert_eq!(k("invalid: bad created_at"), Kind::Invalid);
        assert_eq!(k("error: could not connect to the database"), Kind::Other);
        assert_eq!(k("event too large"), Kind::TooLarge);
        assert_eq!(k("something else"), Kind::Other);
        assert!(!Kind::TooLarge.counts() && !Kind::Invalid.counts());
        assert!(Kind::RateLimited.counts() && Kind::Timeout.counts());
    }

    #[test]
    fn three_failures_back_off_five_then_fifteen_then_sixty_minutes_and_one_success_heals() {
        let h = Health::default();
        let timeout = Failure::timeout("no answer in time");
        let min = 60_000;
        assert!(!h.failed("a", &timeout, 0));
        assert!(!h.failed("a", &timeout, 0));
        assert!(h.failed("a", &timeout, 0));
        assert!(h.is_unhealthy("a", 5 * min - 1));
        assert!(!h.is_unhealthy("a", 5 * min));
        // The first failure after the wait puts it straight back, for longer.
        assert!(h.failed("a", &timeout, 5 * min));
        assert!(h.is_unhealthy("a", 5 * min + 15 * min - 1));
        assert!(h.failed("a", &timeout, 25 * min));
        assert!(h.is_unhealthy("a", 25 * min + 60 * min - 1));
        assert!(h.failed("a", &timeout, 90 * min));
        assert!(
            h.is_unhealthy("a", 90 * min + 60 * min - 1),
            "stays at 60 minutes"
        );
        h.ok("a");
        assert!(!h.is_unhealthy("a", 90 * min));
        // And the next run starts from five minutes again.
        for _ in 0..3 {
            h.failed("a", &timeout, 100 * min);
        }
        assert!(!h.is_unhealthy("a", 105 * min));
    }

    #[test]
    fn too_large_and_invalid_do_not_count_and_other_failures_are_kept_in_the_log() {
        let h = Health::default();
        for _ in 0..10 {
            h.failed("a", &Failure::refused("invalid: bad"), 0);
            h.failed("a", &Failure::refused("event too large"), 0);
        }
        assert!(!h.is_unhealthy("a", 0));
        // They neither count nor reset.
        h.failed("a", &Failure::refused("rate-limited: x"), 0);
        h.failed("a", &Failure::refused("invalid: bad"), 0);
        h.failed("a", &Failure::refused("rate-limited: x"), 0);
        assert!(h.failed("a", &Failure::refused("rate-limited: x"), 0));
        let snap = h.snapshot();
        assert_eq!(snap[0].1.refused, 24);
        assert!(
            snap[0]
                .1
                .last_reason
                .starts_with("rate-limited: rate-limited")
        );
        let long = Failure::refused(&"x".repeat(200));
        h.failed("b", &long, 0);
        let b = h.snapshot().into_iter().find(|(k, _)| k == "b").unwrap().1;
        assert_eq!(b.last_reason.chars().count(), "other: ".len() + 60);
    }

    #[test]
    fn the_onion_route_is_preferred_only_after_a_probe_and_probed_once_per_backoff() {
        let h = Health::default();
        let min = 60_000;
        assert_eq!(h.onion_scheme("a"), None);
        assert!(h.try_start_probe("a", 0));
        assert!(!h.try_start_probe("a", 1), "one probe at a time");
        h.onion_failed("a", "timed out", 10);
        assert!(!h.try_start_probe("a", 4 * min));
        assert!(
            h.try_start_probe("a", 5 * min + 10),
            "again after five minutes"
        );
        h.onion_failed("a", "timed out", 5 * min + 10);
        assert!(!h.try_start_probe("a", 15 * min));
        assert!(h.try_start_probe("a", 20 * min + 10), "then fifteen");
        h.onion_proved("a", "ws");
        assert_eq!(h.onion_scheme("a"), Some("ws"));
        assert!(!h.try_start_probe("a", 999 * min), "nothing to prove");
        // A real failure drops the preference and starts the back-off over from five minutes.
        h.onion_failed("a", "closed", 1000 * min);
        assert_eq!(h.onion_scheme("a"), None);
        assert!(!h.try_start_probe("a", 1004 * min));
        assert!(h.try_start_probe("a", 1005 * min));
        assert!(!h.is_unhealthy("a", 0), "the relay itself is not unhealthy");
        assert_eq!(h.snapshot()[0].1.connect_failed, 3);
    }
}

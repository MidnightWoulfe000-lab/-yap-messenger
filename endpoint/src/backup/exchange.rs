//! The friend restoration state machine (spec section 9.4, with the version 1.2 rows for late
//! replies and the version 1.3 changes).
//!
//! One [`Exchange`] is kept per contact on both phones: the friend's (which accepts a notice) and
//! the restored phone's (which sent one). The machine is pure. [`Exchange::apply`] takes one
//! [`Event`] and returns the [`Effect`]s the engine must carry out **in the same transaction that
//! stores the new `Exchange`**; nothing is sent before that commit. Each arrival is decided only
//! by the stored state at that moment (row 4d), and the deadline reads the state inside the same
//! call that would apply it (row 18).
//!
//! The row numbers in the comments are the rows of the table in section 9.4.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const HOUR_MS: u64 = 3_600_000;
pub const DAY_MS: u64 = 86_400_000;
/// A notice's life: every retry, the pre-keys and the deadline of row 16 count from its signed
/// `created` time.
pub const LIFE_MS: u64 = 30 * DAY_MS;
/// The smaller identity key opens; the larger waits this long before opening as a fallback.
pub const FALLBACK_MS: u64 = DAY_MS;
/// An exact repeat of a notice is answered with the stored reply at most this often.
pub const REPLY_AGAIN_MS: u64 = HOUR_MS;

/// The states of section 9.4. `Normal` and `NeedsScan` sit outside the order of the other four.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Phase {
    Normal,
    NoticeSent,
    AwaitingBootstrap,
    Bootstrapping,
    Ready,
    NeedsScan,
}

impl Phase {
    /// `notice_sent` < `awaiting_bootstrap` < `bootstrapping` < `ready`; `None` for the others.
    pub fn rank(self) -> Option<u8> {
        match self {
            Phase::NoticeSent => Some(1),
            Phase::AwaitingBootstrap => Some(2),
            Phase::Bootstrapping => Some(3),
            Phase::Ready => Some(4),
            Phase::Normal | Phase::NeedsScan => None,
        }
    }
}

/// This phone's outstanding notice for one contact (the bytes and its bundle's private keys live
/// in the engine; the keys' lifetime is `keys_held`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwnNotice {
    pub digest: [u8; 32],
    pub epoch: u64,
    pub created: u64,
    /// The private keys and replay record of the bundle are still held.
    pub keys_held: bool,
    /// How many times this notice has been put on the wire.
    pub sent: u32,
    pub last_sent: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Exchange {
    pub phase: Phase,
    pub peer_epoch: u64,
    pub peer_digest: Option<[u8; 32]>,
    /// The hint to put in messages to the peer's phone: set by a valid kind 2 in `notice_sent`.
    pub peer_hint: Option<[u8; 16]>,
    pub own_notice: Option<OwnNotice>,
    /// The notice replaced by row 9, whose keys are kept until the newer one's reply arrives.
    pub previous_notice: Option<OwnNotice>,
    /// When the peer's notice was created: the deadline's start on the friend's side.
    pub peer_created: u64,
    pub reply_last_sent: u64,
    /// The digest of the notice whose bundle the contact's current session was built from.
    pub session_tag: Option<[u8; 32]>,
    /// A valid kind 2 for `own_notice` has arrived (or a bootstrap proved the same). It stops
    /// notice retries and nothing else; it never decides the state.
    pub reply_seen: bool,
    pub fallback_started: Option<u64>,
}

impl Default for Exchange {
    fn default() -> Self {
        Self {
            phase: Phase::Normal,
            peer_epoch: 0,
            peer_digest: None,
            peer_hint: None,
            own_notice: None,
            previous_notice: None,
            peer_created: 0,
            reply_last_sent: 0,
            session_tag: None,
            reply_seen: false,
            fallback_started: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// A notice that has passed every check of section 9.3 and the epoch rule (verdict `Accept`).
    /// `restored`: this phone has restored (has an `own_notice`). `mine_smaller`: this phone's
    /// identity key is the smaller of the two.
    Notice {
        digest: [u8; 32],
        epoch: u64,
        hint: [u8; 16],
        created: u64,
        mine_smaller: bool,
        now: u64,
    },
    /// The same notice again (same epoch and digest): row 10.
    RepeatNotice { now: u64 },
    /// A kind 2 whose signature verified (and whose daily charge was taken).
    Kind2 { digest: [u8; 32], hint: [u8; 16] },
    /// A bootstrap from the contact. `on_own_bundle`: it was built on `own_notice`'s bundle.
    Bootstrap { on_own_bundle: bool },
    /// The first confirmed reply: the existing readiness rule.
    ConfirmedReply,
    /// This phone's own (new or newer) notice: restore, or row 9.
    OwnNotice { notice: OwnNotice },
    /// The 30-day deadline (row 16), read inside the transaction (row 18).
    Deadline { now: u64 },
    /// The 24-hour fallback timer of a phone that waits for the smaller identity's bootstrap.
    FallbackDue { now: u64 },
    /// The person paired again in person (section 8, row 19): the exchange is cleared.
    Scanned,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    /// Retire this contact's sessions that have no tag or an older tag (never a tagged one).
    RetireOlderSessions,
    /// Row 8: discard the earlier, unfinished notice's session and cached reply.
    DiscardEarlierExchange,
    /// Build, cache and send the kind 2 reply for the accepted notice.
    SendReply,
    /// Send the cached reply again (row 10).
    ResendReply,
    /// Open a session to the notice's bundle and send the bootstrap, tagged with `tag`.
    OpenSession {
        tag: [u8; 32],
    },
    /// Accept a bootstrap built on this phone's own notice (existing bootstrap rules) and send
    /// reply `04`; the session is tagged with `tag`.
    AcceptBootstrap {
        tag: [u8; 32],
    },
    /// Refuse a bootstrap (row 6): no session is made.
    RefuseBootstrap,
    /// Install the hint the friend sent for messages to this phone's contact.
    InstallHint([u8; 16]),
    StopNoticeRetries,
    /// Delete the bundle's private keys and replay record (row 16, or the replaced notice of row 9).
    DeleteBundleKeys,
    DeletePreviousBundleKeys,
    /// "Scan to reconnect".
    ShowScanToReconnect,
    StartFallbackTimer,
    /// The exchange is cleared (row 19): old notice keys and caches go too.
    ClearAll,
}

impl Exchange {
    /// Applies one event to the stored state and returns the effects to carry out.
    pub fn apply(&mut self, event: Event) -> Vec<Effect> {
        match event {
            Event::Notice {
                digest,
                epoch,
                hint,
                created,
                mine_smaller,
                now,
            } => self.on_notice(digest, epoch, hint, created, mine_smaller, now),
            Event::RepeatNotice { now } => {
                // Row 10.
                if self.peer_digest.is_some()
                    && now.saturating_sub(self.reply_last_sent) >= REPLY_AGAIN_MS
                {
                    self.reply_last_sent = now;
                    vec![Effect::ResendReply]
                } else {
                    vec![]
                }
            }
            Event::Kind2 { digest, hint } => self.on_kind2(digest, hint),
            Event::Bootstrap { on_own_bundle } => self.on_bootstrap(on_own_bundle),
            Event::ConfirmedReply => {
                if self.phase == Phase::Bootstrapping {
                    self.phase = Phase::Ready;
                }
                vec![]
            }
            Event::OwnNotice { notice } => {
                // Row 9: keep the older notice's keys until the newer one's kind 2 arrives or it is
                // 30 days old.
                let mut effects = vec![];
                if let Some(old) = self.own_notice.take()
                    && old.keys_held
                {
                    if let Some(prev) = self.previous_notice.take()
                        && prev.keys_held
                    {
                        effects.push(Effect::DeletePreviousBundleKeys);
                    }
                    self.previous_notice = Some(old);
                }
                self.own_notice = Some(notice);
                self.phase = Phase::NoticeSent;
                self.reply_seen = false;
                self.session_tag = None;
                self.fallback_started = None;
                self.peer_hint = None;
                effects
            }
            Event::Deadline { now } => self.on_deadline(now),
            Event::FallbackDue { now } => {
                let due = self.phase == Phase::AwaitingBootstrap
                    && self.session_tag.is_none()
                    && self
                        .fallback_started
                        .is_some_and(|s| now >= s.saturating_add(FALLBACK_MS));
                match (due, self.peer_digest) {
                    (true, Some(tag)) => {
                        self.phase = Phase::Bootstrapping;
                        self.session_tag = Some(tag);
                        self.fallback_started = None;
                        vec![Effect::OpenSession { tag }]
                    }
                    _ => vec![],
                }
            }
            Event::Scanned => {
                *self = Self::default();
                vec![Effect::ClearAll]
            }
        }
    }

    fn on_notice(
        &mut self,
        digest: [u8; 32],
        epoch: u64,
        hint: [u8; 16],
        created: u64,
        mine_smaller: bool,
        now: u64,
    ) -> Vec<Effect> {
        let mut effects = vec![];
        // Row 8: a newer notice while an earlier exchange is unfinished.
        let earlier_unfinished = self.peer_digest.is_some_and(|d| d != digest)
            && matches!(self.phase, Phase::AwaitingBootstrap | Phase::Bootstrapping)
            && self
                .session_tag
                .is_none_or(|t| Some(t) != self.own_notice.as_ref().map(|o| o.digest));
        if earlier_unfinished {
            effects.push(Effect::DiscardEarlierExchange);
            if self.session_tag == self.peer_digest {
                self.session_tag = None;
            }
        }
        self.peer_epoch = epoch;
        self.peer_digest = Some(digest);
        self.peer_hint = Some(hint);
        self.peer_created = created;
        self.reply_last_sent = now;
        self.fallback_started = None;

        // Row 7: this phone already accepted a bootstrap built on its own notice. Record, send
        // kind 2, retire nothing tagged and open no second session.
        let tagged_by_own = self
            .own_notice
            .as_ref()
            .is_some_and(|o| self.session_tag == Some(o.digest));
        if tagged_by_own {
            effects.push(Effect::SendReply);
            return effects;
        }
        let restored = self.own_notice.is_some();
        if restored && !mine_smaller {
            // Row 3: the larger identity never opens first.
            effects.push(Effect::SendReply);
            effects.push(Effect::StartFallbackTimer);
            self.fallback_started = Some(now);
            if self.phase != Phase::Ready {
                self.phase = Phase::AwaitingBootstrap;
            }
            return effects;
        }
        // Rows 1 and 2.
        effects.push(Effect::RetireOlderSessions);
        effects.push(Effect::SendReply);
        effects.push(Effect::OpenSession { tag: digest });
        self.session_tag = Some(digest);
        self.phase = Phase::Bootstrapping;
        effects
    }

    fn on_kind2(&mut self, digest: [u8; 32], hint: [u8; 16]) -> Vec<Effect> {
        // Row 4c: in `normal` or `needs_scan`, or for a notice that is not the current one.
        let Some(own) = &self.own_notice else {
            return vec![];
        };
        if matches!(self.phase, Phase::Normal | Phase::NeedsScan) || own.digest != digest {
            // A reply for the newer notice's predecessor can still release the kept old keys, but
            // only for the current notice (row 9): anything else is dropped.
            return vec![];
        }
        let own_digest = own.digest;
        let mut effects = vec![];
        let tagged = self.session_tag == Some(own_digest);
        if self.phase == Phase::NoticeSent && !tagged {
            // Row 4.
            self.phase = Phase::AwaitingBootstrap;
            self.peer_hint = Some(hint);
            effects.push(Effect::InstallHint(hint));
        } else if self.phase == Phase::AwaitingBootstrap && !tagged {
            // Row 4a: a duplicate. Nothing changes.
        }
        // Rows 4 and 4b: record that a reply was seen, and stop retries. Never change the state
        // otherwise, never replace a hint in use, never touch the keys or the deadline.
        if !self.reply_seen {
            self.reply_seen = true;
        }
        effects.push(Effect::StopNoticeRetries);
        // Row 9: the newer notice's reply releases the older notice's kept keys.
        if self
            .previous_notice
            .take()
            .is_some_and(|prev| prev.keys_held)
        {
            effects.push(Effect::DeletePreviousBundleKeys);
        }
        effects
    }

    fn on_bootstrap(&mut self, on_own_bundle: bool) -> Vec<Effect> {
        let Some(own) = &self.own_notice else {
            return vec![Effect::RefuseBootstrap]; // row 6
        };
        let tag = own.digest;
        if !on_own_bundle || !own.keys_held {
            return vec![Effect::RefuseBootstrap]; // row 6
        }
        if self.session_tag == Some(tag) {
            // A repeated bootstrap: answered from the existing session's cache; no change.
            return vec![Effect::AcceptBootstrap { tag }];
        }
        match self.phase {
            // Rows 5 and 7: before or after the kind 2, and before the peer's own notice.
            Phase::NoticeSent | Phase::AwaitingBootstrap => {
                self.session_tag = Some(tag);
                self.phase = Phase::Bootstrapping;
                self.reply_seen = true;
                self.fallback_started = None;
                vec![Effect::AcceptBootstrap { tag }, Effect::StopNoticeRetries]
            }
            _ => vec![Effect::RefuseBootstrap],
        }
    }

    fn on_deadline(&mut self, now: u64) -> Vec<Effect> {
        let tagged_by_own = self
            .own_notice
            .as_ref()
            .is_some_and(|o| self.session_tag == Some(o.digest));
        // The deadline never applies to a ready contact, nor when a session tagged by this
        // phone's own notice now exists (row 18).
        let start = self
            .own_notice
            .as_ref()
            .map(|o| o.created)
            .unwrap_or(self.peer_created);
        let applies = matches!(
            self.phase,
            Phase::NoticeSent | Phase::AwaitingBootstrap | Phase::Bootstrapping
        ) && !tagged_by_own
            && now >= start.saturating_add(LIFE_MS);
        if !applies {
            return vec![];
        }
        let mut effects = vec![];
        if let Some(own) = &mut self.own_notice
            && own.keys_held
        {
            own.keys_held = false;
            effects.push(Effect::DeleteBundleKeys);
        }
        if let Some(prev) = self.previous_notice.take()
            && prev.keys_held
        {
            effects.push(Effect::DeletePreviousBundleKeys);
        }
        self.phase = Phase::NeedsScan;
        self.fallback_started = None;
        effects.push(Effect::ShowScanToReconnect);
        effects
    }

    /// Whether the notice should be put on the wire now: row 13 (an hour after the first send,
    /// then daily) until a kind 2 arrives or 30 days after `created`.
    pub fn notice_due(&self, now: u64) -> bool {
        let Some(own) = &self.own_notice else {
            return false;
        };
        if self.phase != Phase::NoticeSent
            || self.reply_seen
            || !own.keys_held
            || now >= own.created.saturating_add(LIFE_MS)
        {
            return false;
        }
        match own.sent {
            0 => true,
            1 => now >= own.last_sent.saturating_add(HOUR_MS),
            _ => now >= own.last_sent.saturating_add(DAY_MS),
        }
    }

    /// Records that the notice went on the wire at `now`.
    pub fn notice_sent(&mut self, now: u64) {
        if let Some(own) = &mut self.own_notice {
            own.sent = own.sent.saturating_add(1);
            own.last_sent = now;
        }
    }
}

/// Durable, non-refundable attempt charges (spec 9.3 step 7 and B2): taken before any signature
/// or bundle work, kept even when the message is then refused, and counted per key in a fixed
/// window that starts at the first attempt.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Budget {
    slots: BTreeMap<String, (u64, u32)>,
}

impl Budget {
    /// Takes one attempt and says whether it is within `limit` for the window of `window_ms`.
    /// An attempt over the limit is not counted again (the count stops at the limit).
    pub fn charge(&mut self, key: &str, window_ms: u64, limit: u32, now: u64) -> bool {
        let slot = self.slots.entry(key.to_owned()).or_insert((now, 0));
        if now >= slot.0.saturating_add(window_ms) {
            *slot = (now, 0);
        }
        if slot.1 >= limit {
            return false;
        }
        slot.1 += 1;
        true
    }

    /// Drops windows that ended (called from the engine's pruning).
    pub fn prune(&mut self, now: u64) {
        self.slots
            .retain(|k, (start, _)| now < start.saturating_add(window_of(k)));
    }

    pub fn len(&self) -> usize {
        self.slots.len()
    }

    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }
}

/// Every budget key ends in `:hour` or `:day`; this is its window.
fn window_of(key: &str) -> u64 {
    if key.ends_with(":hour") {
        HOUR_MS
    } else {
        DAY_MS
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const D_OWN: [u8; 32] = [1; 32];
    const D_PEER: [u8; 32] = [2; 32];
    const D_OTHER: [u8; 32] = [3; 32];
    const NOW: u64 = 1_000_000_000_000;

    fn own() -> OwnNotice {
        OwnNotice {
            digest: D_OWN,
            epoch: 50,
            created: NOW,
            keys_held: true,
            sent: 1,
            last_sent: NOW,
        }
    }

    /// A restored phone that has sent its notice.
    fn restored() -> Exchange {
        let mut e = Exchange::default();
        e.apply(Event::OwnNotice { notice: own() });
        e
    }

    fn peer_notice(smaller: bool, now: u64) -> Event {
        Event::Notice {
            digest: D_PEER,
            epoch: 60,
            hint: [7; 16],
            created: now,
            mine_smaller: smaller,
            now,
        }
    }

    #[test]
    fn rows_1_and_2_a_valid_notice_opens_a_session_tagged_with_its_digest() {
        let mut friend = Exchange::default();
        let fx = friend.apply(peer_notice(true, NOW));
        assert_eq!(
            fx,
            vec![
                Effect::RetireOlderSessions,
                Effect::SendReply,
                Effect::OpenSession { tag: D_PEER }
            ]
        );
        assert_eq!(friend.phase, Phase::Bootstrapping);
        assert_eq!(friend.session_tag, Some(D_PEER));
        friend.apply(Event::ConfirmedReply);
        assert_eq!(friend.phase, Phase::Ready);
        // Row 2: both restored, this phone's key is the smaller: the same, keeping own_notice.
        let mut both = restored();
        let fx = both.apply(peer_notice(true, NOW + 5));
        assert!(fx.contains(&Effect::OpenSession { tag: D_PEER }));
        assert!(both.own_notice.is_some());
        assert_eq!(both.phase, Phase::Bootstrapping);
    }

    #[test]
    fn row_3_the_larger_identity_waits_and_opens_after_a_day_as_a_fallback() {
        let mut e = restored();
        let fx = e.apply(peer_notice(false, NOW + 10));
        assert_eq!(fx, vec![Effect::SendReply, Effect::StartFallbackTimer]);
        assert_eq!(e.phase, Phase::AwaitingBootstrap);
        assert!(
            e.apply(Event::FallbackDue {
                now: NOW + 10 + DAY_MS - 1
            })
            .is_empty()
        );
        let fx = e.apply(Event::FallbackDue {
            now: NOW + 10 + DAY_MS,
        });
        assert_eq!(fx, vec![Effect::OpenSession { tag: D_PEER }]);
        assert_eq!(e.phase, Phase::Bootstrapping);
    }

    #[test]
    fn rows_4_to_4c_a_kind_2_only_ever_raises_notice_sent_to_awaiting_bootstrap() {
        let mut e = restored();
        // Row 4.
        let fx = e.apply(Event::Kind2 {
            digest: D_OWN,
            hint: [9; 16],
        });
        assert_eq!(e.phase, Phase::AwaitingBootstrap);
        assert!(fx.contains(&Effect::InstallHint([9; 16])));
        assert!(e.reply_seen);
        // Row 4a: a duplicate changes nothing.
        let before = e.clone();
        let fx = e.apply(Event::Kind2 {
            digest: D_OWN,
            hint: [8; 16],
        });
        assert_eq!(e, before);
        assert!(!fx.iter().any(|f| matches!(f, Effect::InstallHint(_))));
        // Row 4b: after the exchange has moved on the state, the hint and the tag stay.
        e.apply(Event::Bootstrap {
            on_own_bundle: true,
        });
        e.apply(Event::ConfirmedReply);
        assert_eq!(e.phase, Phase::Ready);
        let before = e.clone();
        e.apply(Event::Kind2 {
            digest: D_OWN,
            hint: [6; 16],
        });
        assert_eq!(e, before);
        // Row 4c: another notice's digest is dropped.
        let mut f = restored();
        let before = f.clone();
        assert!(
            f.apply(Event::Kind2 {
                digest: D_OTHER,
                hint: [6; 16]
            })
            .is_empty()
        );
        assert_eq!(f, before);
        // After needs_scan and after normal.
        f.apply(Event::Deadline { now: NOW + LIFE_MS });
        assert_eq!(f.phase, Phase::NeedsScan);
        let before = f.clone();
        assert!(
            f.apply(Event::Kind2 {
                digest: D_OWN,
                hint: [6; 16]
            })
            .is_empty()
        );
        assert_eq!(f, before);
        let mut n = Exchange::default();
        assert!(
            n.apply(Event::Kind2 {
                digest: D_OWN,
                hint: [6; 16]
            })
            .is_empty()
        );
        assert_eq!(n, Exchange::default());
    }

    #[test]
    fn row_4d_every_order_of_kind_2_and_bootstrap_ends_in_the_same_state() {
        // Orders of: K = valid kind 2, B = bootstrap on the own bundle, R = a restart (identity).
        let orders: [&[char]; 8] = [
            &['K', 'B', 'R'],
            &['B', 'K', 'R'],
            &['R', 'K', 'B'],
            &['K', 'R', 'B'],
            &['B', 'R', 'K'],
            &['K', 'K', 'B'],
            &['B', 'K', 'K'],
            &['K', 'B', 'K'],
        ];
        let mut ends = vec![];
        for order in orders {
            let mut e = restored();
            for step in order {
                match step {
                    'K' => {
                        e.apply(Event::Kind2 {
                            digest: D_OWN,
                            hint: [9; 16],
                        });
                    }
                    'B' => {
                        e.apply(Event::Bootstrap {
                            on_own_bundle: true,
                        });
                    }
                    _ => {
                        // A restart: the state is stored and loaded again.
                        let json = serde_json::to_string(&e).unwrap();
                        e = serde_json::from_str(&json).unwrap();
                    }
                }
            }
            e.apply(Event::ConfirmedReply);
            ends.push((e.phase, e.session_tag, e.reply_seen));
        }
        assert!(
            ends.iter().all(|x| *x == (Phase::Ready, Some(D_OWN), true)),
            "{ends:?}"
        );
    }

    #[test]
    fn rows_5_to_7_bootstraps() {
        // Row 5 in notice_sent: a bootstrap proves the friend accepted, even with the kind 2 lost.
        let mut e = restored();
        let fx = e.apply(Event::Bootstrap {
            on_own_bundle: true,
        });
        assert!(fx.contains(&Effect::AcceptBootstrap { tag: D_OWN }));
        assert!(fx.contains(&Effect::StopNoticeRetries));
        assert_eq!(
            (e.phase, e.session_tag),
            (Phase::Bootstrapping, Some(D_OWN))
        );
        // Row 6: not built on the own bundle, or no outstanding notice.
        let mut r = restored();
        assert_eq!(
            r.apply(Event::Bootstrap {
                on_own_bundle: false
            }),
            vec![Effect::RefuseBootstrap]
        );
        assert_eq!(r.phase, Phase::NoticeSent);
        let mut none = Exchange::default();
        assert_eq!(
            none.apply(Event::Bootstrap {
                on_own_bundle: true
            }),
            vec![Effect::RefuseBootstrap]
        );
        // Row 7: the bootstrap before the peer's notice (both restored); the notice later makes
        // no second session and retires nothing tagged.
        let mut both = restored();
        both.apply(Event::Bootstrap {
            on_own_bundle: true,
        });
        let fx = both.apply(peer_notice(true, NOW + 9));
        assert_eq!(fx, vec![Effect::SendReply]);
        assert_eq!(both.session_tag, Some(D_OWN));
        both.apply(Event::ConfirmedReply);
        assert_eq!(both.phase, Phase::Ready);
    }

    #[test]
    fn row_8_a_newer_notice_replaces_an_unfinished_exchange() {
        let mut friend = Exchange::default();
        friend.apply(peer_notice(true, NOW));
        assert_eq!(friend.phase, Phase::Bootstrapping);
        let fx = friend.apply(Event::Notice {
            digest: D_OTHER,
            epoch: 70,
            hint: [5; 16],
            created: NOW + 5,
            mine_smaller: true,
            now: NOW + 5,
        });
        assert_eq!(fx[0], Effect::DiscardEarlierExchange);
        assert!(fx.contains(&Effect::OpenSession { tag: D_OTHER }));
        assert_eq!((friend.peer_epoch, friend.session_tag), (70, Some(D_OTHER)));
    }

    #[test]
    fn row_9_keeps_the_old_keys_until_the_newer_reply_and_row_10_limits_resends() {
        let mut e = restored();
        let newer = OwnNotice {
            digest: D_OTHER,
            epoch: 51,
            created: NOW + 1,
            keys_held: true,
            sent: 0,
            last_sent: 0,
        };
        e.apply(Event::OwnNotice { notice: newer });
        assert_eq!(e.phase, Phase::NoticeSent);
        assert!(e.previous_notice.as_ref().is_some_and(|p| p.keys_held));
        // A reply for the older notice is dropped (row 4c) and keeps the old keys.
        assert!(
            e.apply(Event::Kind2 {
                digest: D_OWN,
                hint: [1; 16]
            })
            .is_empty()
        );
        assert!(e.previous_notice.is_some());
        let fx = e.apply(Event::Kind2 {
            digest: D_OTHER,
            hint: [1; 16],
        });
        assert!(fx.contains(&Effect::DeletePreviousBundleKeys));
        assert!(e.previous_notice.is_none());
        // Row 10: an exact repeat gets the cached reply at most once an hour.
        let mut f = Exchange::default();
        f.apply(peer_notice(true, NOW));
        assert!(
            f.apply(Event::RepeatNotice {
                now: NOW + HOUR_MS - 1
            })
            .is_empty()
        );
        assert_eq!(
            f.apply(Event::RepeatNotice { now: NOW + HOUR_MS }),
            vec![Effect::ResendReply]
        );
        assert!(
            f.apply(Event::RepeatNotice {
                now: NOW + HOUR_MS + 5
            })
            .is_empty()
        );
    }

    #[test]
    fn rows_16_and_18_the_deadline_never_moves_a_ready_exchange() {
        // A ready contact is never moved.
        let mut e = restored();
        e.apply(Event::Bootstrap {
            on_own_bundle: true,
        });
        e.apply(Event::ConfirmedReply);
        assert!(
            e.apply(Event::Deadline {
                now: NOW + LIFE_MS + DAY_MS
            })
            .is_empty()
        );
        assert_eq!(e.phase, Phase::Ready);
        // Row 18: a bootstrap and the deadline in the same moment, in either order of commit.
        let at = NOW + LIFE_MS;
        let mut first = restored();
        first.apply(Event::Bootstrap {
            on_own_bundle: true,
        });
        assert!(first.apply(Event::Deadline { now: at }).is_empty());
        assert_eq!(first.phase, Phase::Bootstrapping);
        // Deadline first: the keys are gone, and the bootstrap is refused (row 6).
        let mut second = restored();
        let fx = second.apply(Event::Deadline { now: at });
        assert!(fx.contains(&Effect::DeleteBundleKeys));
        assert!(fx.contains(&Effect::ShowScanToReconnect));
        assert_eq!(second.phase, Phase::NeedsScan);
        assert_eq!(
            second.apply(Event::Bootstrap {
                on_own_bundle: true
            }),
            vec![Effect::RefuseBootstrap]
        );
        // A kind 2 and the deadline in the same moment: the reply cannot cancel the deadline,
        // and the deadline reads the state the reply left (awaiting_bootstrap).
        let mut k = restored();
        k.apply(Event::Kind2 {
            digest: D_OWN,
            hint: [4; 16],
        });
        let fx = k.apply(Event::Deadline { now: at });
        assert!(fx.contains(&Effect::ShowScanToReconnect));
        // A friend whose bootstrapping never became ready also reaches needs_scan after 30 days
        // of the peer notice's created time.
        let mut friend = Exchange::default();
        friend.apply(peer_notice(true, NOW));
        assert!(
            friend
                .apply(Event::Deadline {
                    now: NOW + LIFE_MS - 1
                })
                .is_empty()
        );
        assert!(
            !friend
                .apply(Event::Deadline { now: NOW + LIFE_MS })
                .is_empty()
        );
        assert_eq!(friend.phase, Phase::NeedsScan);
    }

    #[test]
    fn row_19_scanning_again_clears_everything_and_a_late_reply_is_dropped() {
        let mut e = restored();
        e.apply(Event::Deadline { now: NOW + LIFE_MS });
        assert_eq!(e.apply(Event::Scanned), vec![Effect::ClearAll]);
        assert_eq!(e, Exchange::default());
        assert!(
            e.apply(Event::Kind2 {
                digest: D_OWN,
                hint: [1; 16]
            })
            .is_empty()
        );
        assert_eq!(e, Exchange::default());
    }

    #[test]
    fn row_13_retries_an_hour_then_daily_and_stop_when_a_reply_is_seen() {
        let mut e = Exchange::default();
        let mut n = own();
        n.sent = 0;
        n.last_sent = 0;
        e.apply(Event::OwnNotice { notice: n });
        assert!(e.notice_due(NOW));
        e.notice_sent(NOW);
        assert!(!e.notice_due(NOW + HOUR_MS - 1));
        assert!(e.notice_due(NOW + HOUR_MS));
        e.notice_sent(NOW + HOUR_MS);
        assert!(!e.notice_due(NOW + HOUR_MS + DAY_MS - 1));
        assert!(e.notice_due(NOW + HOUR_MS + DAY_MS));
        // Across weeks: still due daily until 30 days after created.
        e.notice_sent(NOW + 28 * DAY_MS);
        assert!(e.notice_due(NOW + 29 * DAY_MS));
        assert!(!e.notice_due(NOW + LIFE_MS));
        // A reply stops retries.
        e.apply(Event::Kind2 {
            digest: D_OWN,
            hint: [1; 16],
        });
        assert!(!e.notice_due(NOW + 29 * DAY_MS + DAY_MS));
    }

    #[test]
    fn the_budget_charges_before_the_work_and_never_refunds() {
        let mut b = Budget::default();
        for _ in 0..4 {
            assert!(b.charge("c:notice:day", DAY_MS, 4, NOW));
        }
        assert!(!b.charge("c:notice:day", DAY_MS, 4, NOW + 1));
        // A new window starts after the day.
        assert!(b.charge("c:notice:day", DAY_MS, 4, NOW + DAY_MS));
        // Other keys are separate.
        assert!(b.charge("d:notice:day", DAY_MS, 4, NOW));
        b.prune(NOW + 10 * DAY_MS);
        assert!(b.is_empty());
    }
}

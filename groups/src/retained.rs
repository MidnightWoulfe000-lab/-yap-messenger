//! Retained generations and the old-generation exception (group encryption
//! §3.6), as pure logic over the governance log. Ported from the gate 2 slice 7
//! experiment. It models what a receiver keeps per sender, not the keys
//! themselves: no libsignal, no storage, no clock (the caller passes working
//! time in milliseconds).

use crate::{Body, Event, Hash, Log, MemberKey, ScrambleCommand, Trigger};

/// At most this many removal entries per replaced generation.
pub const MAX_ENTRIES: usize = 128;
/// A member keeps at most this many generations for reading.
pub const MAX_GENERATIONS: usize = 8;
/// A replaced generation is kept for 24 hours; it is gone at exactly
/// `replaced_at + RETENTION_MS` (owner convention: a period ends at start + period).
pub const RETENTION_MS: u64 = 24 * 60 * 60 * 1000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub target: MemberKey,
    pub proposal: Hash,
}

/// The removal proposals one key change covered: one entry per identity still
/// removed, oldest first, at most [`MAX_ENTRIES`].
#[derive(Clone, Debug, Default)]
pub struct RemovalSet {
    pub entries: Vec<Entry>,
    /// Proposals whose entry was pushed out by the cap (their wipe and
    /// old-generation control are lost, a stated limit).
    pub dropped: Vec<Hash>,
}

impl RemovalSet {
    /// Records a removal proposal known to `log`. A later removal of the same
    /// identity replaces the earlier entry. Returns false if `proposal` is not
    /// a `ProposeRevoke` the log holds.
    pub fn record(&mut self, log: &Log, proposal: Hash) -> bool {
        let target = match log.get(&proposal) {
            Some(Event {
                body: Body::ProposeRevoke { target, .. },
                ..
            }) => *target,
            // A member who leaves is covered the same way: the Leave event stands for the removal.
            Some(Event {
                body: Body::Leave,
                author,
                ..
            }) => *author,
            _ => return false,
        };
        self.entries.retain(|e| e.target != target);
        self.entries.push(Entry { target, proposal });
        while self.entries.len() > MAX_ENTRIES {
            self.dropped.push(self.entries.remove(0).proposal);
        }
        true
    }

    /// Drops the entry of any identity whose removal this log shows as carried
    /// and who is active again (a rejoin).
    pub fn refresh(&mut self, log: &Log) {
        let Ok(state) = log.state() else { return };
        self.entries.retain(|e| {
            let carried = removal_in_force(&state, &e.proposal);
            !(carried && state.is_active(&e.target))
        });
    }

    pub fn contains(&self, proposal: &Hash) -> bool {
        self.entries.iter().any(|e| &e.proposal == proposal)
    }

    fn target_of(&self, proposal: &Hash) -> Option<MemberKey> {
        self.entries
            .iter()
            .find(|e| &e.proposal == proposal)
            .map(|e| e.target)
    }
}

#[derive(Clone, Debug)]
pub struct Generation {
    pub number: u32,
    pub set: RemovalSet,
    /// None while this is the generation in use.
    pub replaced_at: Option<u64>,
}

/// What a receiver holds for one sender in one group.
#[derive(Clone, Debug)]
pub struct Keyring {
    pub sender: MemberKey,
    gens: Vec<Generation>,
}

#[derive(Clone, Debug)]
pub enum Item<'a> {
    /// `YGM1` kind 3: a signed governance event.
    Evidence(&'a Event),
    /// `YGM1` kind 8: the scramble command.
    Command(&'a ScrambleCommand),
    /// `YGM1` kind 7: an aged item naming a command by hash.
    Forward {
        item_hash: Hash,
        commands: &'a [ScrambleCommand],
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Accepted,
    /// No retained key for that generation (deleted or never held).
    NoKey,
    /// The generation is still the one in use; the exception does not apply.
    NotReplaced,
    /// The sender is the removed member (its own key never counts).
    OwnKey,
    /// The body is not about any proposal in this generation's set.
    NotInSet,
    /// Material is missing; nothing was recorded and it may come again.
    Later,
}

impl Keyring {
    pub fn new(sender: MemberKey) -> Self {
        Self {
            sender,
            gens: vec![Generation {
                number: 1,
                set: RemovalSet::default(),
                replaced_at: None,
            }],
        }
    }

    /// A keyring from generations the caller already tracks (their real numbers, oldest first).
    /// `gens` must not be empty.
    pub fn from_parts(sender: MemberKey, gens: Vec<Generation>) -> Self {
        assert!(!gens.is_empty(), "a keyring holds at least one generation");
        Self { sender, gens }
    }

    pub fn current(&self) -> u32 {
        self.gens.last().expect("always one").number
    }

    pub fn numbers(&self) -> Vec<u32> {
        self.gens.iter().map(|g| g.number).collect()
    }

    pub fn generation(&self, number: u32) -> Option<&Generation> {
        self.gens.iter().find(|g| g.number == number)
    }

    /// One key change answering one or more removals ("one-key-change rule").
    pub fn key_change(&mut self, log: &Log, removals: &[Hash], now: u64) {
        let last = self.gens.last_mut().expect("always one");
        last.replaced_at = Some(now);
        for p in removals {
            last.set.record(log, *p);
        }
        let number = last.number + 1;
        self.gens.push(Generation {
            number,
            set: RemovalSet::default(),
            replaced_at: None,
        });
        while self.gens.len() > MAX_GENERATIONS {
            self.gens.remove(0);
        }
    }

    /// Deletes replaced generations at exactly `replaced_at + 24 h`.
    pub fn sweep(&mut self, now: u64) {
        self.gens
            .retain(|g| g.replaced_at.is_none_or(|t| now < t + RETENTION_MS));
    }

    /// The old-generation exception (§3.6). The caller has already had the
    /// message authenticated by libsignal. Evidence is evaluated on a copy of
    /// the log and committed only when accepted, so a refusal records nothing.
    pub fn accept(&self, log: &mut Log, number: u32, item: Item<'_>) -> Verdict {
        let Some(g) = self.generation(number) else {
            return Verdict::NoKey;
        };
        if g.replaced_at.is_none() {
            return Verdict::NotReplaced;
        }
        match item {
            Item::Evidence(ev) => {
                let proposal = match &ev.body {
                    Body::ProposeRevoke { .. } | Body::Leave => ev.hash(),
                    Body::VoteRevoke { proposal } => *proposal,
                    _ => return Verdict::NotInSet,
                };
                self.check_proposal(log, g, proposal, Some(ev))
            }
            Item::Command(c) => match &c.trigger {
                Trigger::GroupRevocation { revocation, .. } => {
                    self.check_proposal(log, g, *revocation, None)
                }
                Trigger::Owner { .. } => Verdict::NotInSet,
            },
            Item::Forward {
                item_hash,
                commands,
            } => {
                let Some(c) = commands.iter().find(|c| c.hash() == item_hash) else {
                    return Verdict::NotInSet;
                };
                self.accept(log, number, Item::Command(c))
            }
        }
    }

    fn check_proposal(
        &self,
        log: &mut Log,
        g: &Generation,
        p: Hash,
        ev: Option<&Event>,
    ) -> Verdict {
        let Some(target) = g.set.target_of(&p) else {
            return Verdict::NotInSet;
        };
        if target == self.sender {
            return Verdict::OwnKey;
        }
        let mut trial = log.clone();
        if let Some(ev) = ev {
            if trial.insert(ev.clone()).is_err() {
                return Verdict::Later;
            }
        }
        let carried = trial.state().ok().is_some_and(|s| removal_in_force(&s, &p));
        if !carried {
            return Verdict::Later;
        }
        *log = trial;
        Verdict::Accepted
    }
}

/// What the sending phone does when a removal by vote passes with group
/// scramble on, in order (§3.6): evidence, then command, then the new key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Evidence { under: u32 },
    Command { under: u32 },
    NewKey { generation: u32 },
}

pub fn removal_steps(ring: &Keyring) -> Vec<Step> {
    let g = ring.current();
    vec![
        Step::Evidence { under: g },
        Step::Command { under: g },
        Step::NewKey { generation: g + 1 },
    ]
}

/// Held pieces wait like events waiting for parents (local storage §5, the
/// governance-event row): at most 256 events, up to 30 days, none evicted.
/// The 2 MB per-group byte bound is not modelled here.
pub const HELD_EVENTS: usize = 256;
pub const HELD_MS: u64 = 30 * 24 * 60 * 60 * 1000;

/// Evidence pieces under a replaced generation, held until the bundle (the
/// proposal and its votes) can be judged together (owner decision, 29 Nov 2026).
#[derive(Clone, Debug, Default)]
pub struct Held {
    pieces: Vec<(Event, u64)>,
}

impl Held {
    pub fn len(&self) -> usize {
        self.pieces.len()
    }

    pub fn is_empty(&self) -> bool {
        self.pieces.is_empty()
    }

    /// Drops pieces held for exactly the limit or longer.
    pub fn sweep(&mut self, now: u64) {
        self.pieces.retain(|(_, at)| now < at + HELD_MS);
    }

    /// A piece arrives alone: it is held, then judged with everything held.
    /// Returns `Accepted` once the bundle is complete and carried; otherwise
    /// `Later`, with the log untouched.
    pub fn offer(
        &mut self,
        ring: &Keyring,
        log: &mut Log,
        number: u32,
        piece: &Event,
        now: u64,
    ) -> Verdict {
        self.sweep(now);
        let mut all: Vec<&Event> = self.pieces.iter().map(|(e, _)| e).collect();
        if !all.contains(&piece) {
            all.push(piece);
        }
        let verdict = judge_together(ring, log, number, &all);
        match verdict {
            Verdict::Accepted => self.pieces.clear(),
            Verdict::Later
                if !self.pieces.iter().any(|(e, _)| e == piece)
                    && self.pieces.len() < HELD_EVENTS =>
            {
                self.pieces.push((piece.clone(), now));
            }
            _ => {}
        }
        verdict
    }
}

/// Judges a bundle in one transaction on a copy of the log: every piece is
/// inserted (parents first, whatever order they came in) and the removal must
/// show carried. Committed only if so. Pieces not about a proposal in the
/// generation's set are refused.
pub fn judge_together(ring: &Keyring, log: &mut Log, number: u32, pieces: &[&Event]) -> Verdict {
    let Some(g) = ring.generation(number) else {
        return Verdict::NoKey;
    };
    if g.replaced_at.is_none() {
        return Verdict::NotReplaced;
    }
    let mut proposal = None;
    for ev in pieces {
        let p = match &ev.body {
            Body::ProposeRevoke { .. } | Body::Leave => ev.hash(),
            Body::VoteRevoke { proposal } => *proposal,
            _ => return Verdict::NotInSet,
        };
        if !g.set.contains(&p) || proposal.is_some_and(|q| q != p) {
            return Verdict::NotInSet;
        }
        proposal = Some(p);
    }
    let Some(p) = proposal else {
        return Verdict::Later;
    };
    if g.set.target_of(&p) == Some(ring.sender) {
        return Verdict::OwnKey;
    }
    let mut trial = log.clone();
    let mut left: Vec<&Event> = pieces.to_vec();
    loop {
        let before = left.len();
        left.retain(|e| trial.insert((*e).clone()).is_err());
        if left.is_empty() || left.len() == before {
            break;
        }
    }
    let carried = left.is_empty() && trial.state().ok().is_some_and(|s| removal_in_force(&s, &p));
    if !carried {
        return Verdict::Later;
    }
    *log = trial;
    Verdict::Accepted
}

/// Whether the removal named by `proposal` has taken effect in this state: a removal vote that
/// carried, or a member's own `Leave` (whose hash is the revocation its author is listed under).
fn removal_in_force(state: &crate::state::GroupState, proposal: &Hash) -> bool {
    state.revocations.get(proposal).is_some_and(|r| r.carried)
        || state.members.values().any(|m| {
            matches!(m.status, crate::state::MemberStatus::Revoked { revocation } if revocation == *proposal)
                && !state.revocations.contains_key(proposal)
        })
}

//! Key generations ordered epoch first, and hand-overs bound to the selected return (profile
//! backup specification 10.2, "Key generations and the epoch"). Pure logic over the governance
//! log: it models what a receiver decides, not the keys themselves, and has no clock.
//!
//! A sender-key hand-over (`YGH2`) names the epoch and the **return hash** of the sender's
//! effective [`Body::MemberReturn`], or 32 zero bytes and epoch 0 for a member with no return
//! (what a `YGH1` means). Every record indexed by generation is indexed by the [`Triple`]
//! `(epoch, return hash, generation)`, so a hand-over for a losing return can never reach, or
//! advance, the winning return's high-water mark.

use crate::event::{Body, Hash};
use crate::keys::MemberKey;
use crate::state::{GroupState, Log};
use std::collections::BTreeMap;

/// The return hash that means "no return" (with epoch 0).
pub const NO_RETURN: Hash = [0; 32];

/// What a hand-over or a record is indexed by. Within one return, order is by epoch first and
/// then generation. The return hash comes last only to make the order total: two triples with
/// different return hashes are never compared for freshness (see [`HighWater`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Triple {
    pub epoch: u64,
    pub generation: u32,
    pub ret: Hash,
}

impl Triple {
    pub fn new(epoch: u64, ret: Hash, generation: u32) -> Self {
        Self {
            epoch,
            generation,
            ret,
        }
    }

    /// The triple of a generation made before any return: epoch 0 and no return hash.
    pub fn before_returns(generation: u32) -> Self {
        Self::new(0, NO_RETURN, generation)
    }
}

/// Why a hand-over was refused. A refused hand-over is not stored, not acknowledged and changes
/// no high-water mark.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The sender is not an active member.
    NotActive,
    /// The epoch is not the epoch of the return the hash names, or is non-zero with no hash.
    EpochMismatch,
    /// The epoch is below the epoch of the member's effective return.
    BelowEffective,
    /// A zero hash from a member who has an effective return.
    NoReturnNamed,
    /// The hash names an event that is not a valid `MemberReturn` by the sender.
    NotAReturn,
    /// The named return is not the sender's effective return here: an earlier epoch, the loser
    /// of an equal-epoch tie, or a return of an earlier membership term.
    NotEffective,
}

/// What a receiver does with a hand-over after the existing checks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Accept,
    /// The named return is not in this receiver's log yet. Hold the hand-over (at most 24 hours
    /// and 4 per member, keyed by the hash) and ask for the log.
    Hold {
        ret: Hash,
    },
    Refuse(Refusal),
}

/// Judges a hand-over from `sender` at `epoch` naming `ret`, in the order of the specification:
/// (1) the epoch equals the epoch of the return the hash names, or is 0 with a zero hash;
/// (2) a hash the receiver does not have is held; (3) the named return must be valid,
/// term-eligible and the sender's effective return now. `state` is the state resolved from the
/// whole of `log`.
pub fn judge_handover(
    log: &Log,
    state: &GroupState,
    sender: &MemberKey,
    epoch: u64,
    ret: &Hash,
) -> Verdict {
    if !state.is_active(sender) {
        return Verdict::Refuse(Refusal::NotActive);
    }
    let effective = state.effective_return(sender);
    if *ret == NO_RETURN {
        if epoch != 0 {
            return Verdict::Refuse(Refusal::EpochMismatch);
        }
        return if effective.is_some() {
            Verdict::Refuse(Refusal::NoReturnNamed)
        } else {
            Verdict::Accept
        };
    }
    if effective.is_some_and(|(_, r)| epoch < r.epoch) {
        return Verdict::Refuse(Refusal::BelowEffective);
    }
    let Some(event) = log.get(ret) else {
        return Verdict::Hold { ret: *ret };
    };
    let Body::MemberReturn {
        epoch: named_epoch, ..
    } = &event.body
    else {
        return Verdict::Refuse(Refusal::NotAReturn);
    };
    if event.author != *sender || log.is_valid(ret) != Some(true) {
        return Verdict::Refuse(Refusal::NotAReturn);
    }
    if *named_epoch != epoch {
        return Verdict::Refuse(Refusal::EpochMismatch);
    }
    match effective {
        Some((hash, _)) if hash == *ret => Verdict::Accept,
        _ => Verdict::Refuse(Refusal::NotEffective),
    }
}

/// Whether a record keyed by `(epoch, ret)` still belongs to `member`: it must name the member's
/// effective return now, or be epoch 0 with no return hash for a member who has none. Anything
/// else is ignored with no effect. Used before a duplicate check, an acknowledgement match, a key
/// lookup or a label or inbox resolution acts on a triple.
pub fn record_is_current(state: &GroupState, member: &MemberKey, epoch: u64, ret: &Hash) -> bool {
    if !state.is_active(member) {
        return false;
    }
    match state.effective_return(member) {
        Some((hash, r)) => hash == *ret && r.epoch == epoch,
        None => *ret == NO_RETURN && epoch == 0,
    }
}

/// The high-water marks of accepted hand-overs: one per member and per return hash, holding the
/// `(epoch, generation)` last accepted under that return. A mark is only ever raised. It is
/// never reset to admit a lower generation under the same return, which keeps old queued
/// hand-overs powerless; it is dropped, with the rest of a return's records, when that return
/// stops being the effective one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HighWater {
    marks: BTreeMap<(MemberKey, Hash), (u64, u32)>,
}

impl HighWater {
    pub fn mark(&self, member: &MemberKey, ret: &Hash) -> Option<(u64, u32)> {
        self.marks.get(&(*member, *ret)).copied()
    }

    /// Records a hand-over that has already been judged [`Verdict::Accept`]. Returns `false`, and
    /// changes nothing, when it is not above the mark held for **its own** return.
    pub fn accept(&mut self, member: &MemberKey, triple: &Triple) -> bool {
        let key = (*member, triple.ret);
        let new = (triple.epoch, triple.generation);
        match self.marks.get(&key) {
            Some(held) if *held >= new => false,
            _ => {
                self.marks.insert(key, new);
                true
            }
        }
    }

    /// Drops the marks of returns that are no longer a member's effective return (and of members
    /// who are no longer active). The mark of the zero return is kept while the member has no
    /// effective return.
    pub fn retain_effective(&mut self, state: &GroupState) {
        self.marks.retain(|(member, ret), (epoch, _)| {
            record_is_current(state, member, *epoch, ret)
                // A mark under the zero return carries epoch 0 by construction; keep it only
                // while the member has no return.
                && (*ret != NO_RETURN || state.effective_return(member).is_none())
        });
    }

    pub fn len(&self) -> usize {
        self.marks.len()
    }

    pub fn is_empty(&self) -> bool {
        self.marks.is_empty()
    }
}

//! The old fallback inbox keys of a phone that has returned to a group, and who is still
//! outstanding for each (profile backup specification 10.3.4, version 1.6).
//!
//! **Only the showings are stored.** A showing is a member's justified hand-over that names a
//! return of this phone's own member, received over an authenticated session from an active member
//! and installed (`record_showing`). Everything else is worked out from the signed log and the
//! showings whenever it is needed, so nothing can fall out of step with the log:
//!
//! * the keys are the one the admission gave and the one each eligible return of this member's
//!   **current term** gave, except the key of the effective return, which is the live address;
//! * for the key a return `R_{i+1}` replaced, a member is **counted** unless `R_{i+1}` is an
//!   ancestor of the event that admitted them, and **settled** when they have shown `R_{i+1}` or a
//!   later return in their current term;
//! * the members counted and not settled are **outstanding**, and only they get labels under that
//!   key; when none is left the key is simply not found any more.
//!
//! Because the answer is recomputed from the resolved log, a key that was no longer needed comes
//! back by itself when a later log discovery (a member admitted concurrently with the return, or
//! a return that wins an equal-epoch comparison) needs it again. Recording a showing is part of
//! the same engine transaction as the hand-over that carried it, so a failure after it takes both
//! back and repeating the step ends in the same state.
use super::*;
use std::collections::BTreeSet;
use yap_groups::{GroupState, Hash, Log, MemberKey};

/// One old fallback inbox key and the members that may still address it.
pub struct OldKey {
    pub key: [u8; 32],
    pub outstanding: Vec<MemberKey>,
}

fn showing_key(group: &str, member: &MemberKey, term: &Hash, ret: &Hash) -> String {
    format!(
        "{group}:{}:{}:{}",
        bytes::hex(&member.0),
        bytes::hex(term),
        bytes::hex(ret)
    )
}

impl State {
    /// Records that `sender`, whose hand-over has just been installed, applied the returns it
    /// names. Only a hash that is a return of this phone's own member in its **current term**
    /// shows anything, and the showing belongs to the sender's own current membership term, so
    /// it is never carried into a later stay of the same identity.
    pub(super) fn record_showing(
        &mut self,
        group: &str,
        sender: &MemberKey,
        answered: &[[u8; 32]],
    ) -> Result<()> {
        if answered.is_empty() {
            return Ok(());
        }
        let me = self.me()?;
        let log = self.groups.log(group)?;
        let state = log.state().map_err(|e| anyhow::anyhow!("{e:?}"))?;
        let (Some(mine), Some(theirs)) = (state.current_term(&me), state.current_term(sender))
        else {
            return Ok(());
        };
        let Some(returns) = state.returns.get(&me) else {
            return Ok(());
        };
        let mut shown = false;
        for hash in answered {
            if returns.get(hash).is_some_and(|r| r.term == mine) {
                self.groups
                    .keys
                    .shown
                    .insert(showing_key(group, sender, &theirs, hash));
                shown = true;
            }
        }
        if shown {
            self.gt(format!(
                "showing recorded: member {} applied a return of mine in group {}",
                super::pair_ops::h4(&sender.0),
                super::pair_ops::h4(&bytes::decode(group, 16).unwrap_or_default())
            ));
            ensure!(
                !self.groups.keys.crash_after_showing,
                "test: failure after a showing was recorded"
            );
        }
        Ok(())
    }

    /// The members that have shown this phone's **latest** (effective) return, for the backup
    /// writer's preference among rendezvous members (specification 3.3, v1.6).
    pub(super) fn members_that_showed_latest_return(
        &self,
        group: &str,
        state: &GroupState,
        me: &MemberKey,
    ) -> BTreeSet<MemberKey> {
        let Some((latest, _)) = state.effective_return(me) else {
            return BTreeSet::new();
        };
        state
            .active_members()
            .into_iter()
            .filter(|m| {
                state.current_term(m).is_some_and(|term| {
                    self.groups
                        .keys
                        .shown
                        .contains(&showing_key(group, m, &term, &latest))
                })
            })
            .collect()
    }

    /// Every old fallback key of this phone in `group` that some counted member may still use,
    /// with the members still outstanding for it. Empty for a group still `returning` (its one
    /// saved key is handled by the label table until the full log arrives), for a phone with no
    /// return in its current term, and once everyone has shown.
    pub(super) fn old_fallback_keys(
        &self,
        group: &str,
        log: &Log,
        state: &GroupState,
    ) -> Vec<OldKey> {
        let Ok(me) = self.me() else {
            return Vec::new();
        };
        if self.backup.is_returning(group) {
            return Vec::new();
        }
        let Some(term) = state.current_term(&me) else {
            return Vec::new();
        };
        // This member's returns of their current term, oldest first in the order of 10.2: higher
        // epoch is later, and at an equal epoch the lower hash is later (it wins). That order says
        // which is the effective return. It is **not** causal ancestry and is used for nothing else.
        let mut returns: Vec<(Hash, u64, [u8; 32])> = state
            .returns
            .get(&me)
            .map(|m| {
                m.iter()
                    .filter(|(_, r)| r.term == term)
                    .map(|(h, r)| (*h, r.epoch, r.fallback_inbox_key))
                    .collect()
            })
            .unwrap_or_default();
        if returns.is_empty() {
            return Vec::new();
        }
        returns.sort_by_key(|(h, epoch, _)| (*epoch, std::cmp::Reverse(*h)));
        let Some((_, admission_key)) = Self::join_data_in(log, state, &me, false) else {
            return Vec::new();
        };
        let mut sources = vec![admission_key];
        sources.extend(returns.iter().map(|(_, _, key)| *key));
        let live = *sources.last().expect("at least the admission");
        let others: Vec<(MemberKey, Hash)> = state
            .active_members()
            .into_iter()
            .filter(|m| *m != me)
            .filter_map(|m| Some((m, state.members.get(&m)?.joined_at)))
            .collect();
        let mut out: Vec<OldKey> = Vec::new();
        for (i, key) in sources.iter().take(returns.len()).enumerate() {
            if *key == live || out.iter().any(|o| o.key == *key) {
                continue;
            }
            // `returns[i]` replaced this key. A showing of it, or of any later return, settles it.
            let successor = returns[i].0;
            let later: Vec<Hash> = returns[i..].iter().map(|(h, ..)| *h).collect();
            let outstanding: Vec<MemberKey> = others
                .iter()
                .filter(|(_, joined)| !log.ancestors(joined).contains(&successor))
                .filter(|(m, joined)| {
                    !later.iter().any(|h| {
                        self.groups
                            .keys
                            .shown
                            .contains(&showing_key(group, m, joined, h))
                    })
                })
                .map(|(m, _)| *m)
                .collect();
            out.push(OldKey {
                key: *key,
                outstanding,
            });
        }
        out
    }

    /// The old keys this phone still listens on, each with the members it is listened on for,
    /// from the signed log and the showings. Used by the piece-label table.
    pub(super) fn old_key_table(
        &self,
        group: &str,
        log: &Log,
        state: &GroupState,
        now: u64,
    ) -> Vec<OldKey> {
        if self.groups.keys.seven_day_deletion
            && now >= self.groups.keys.returned_at.saturating_add(7 * 86_400_000)
        {
            return Vec::new();
        }
        self.old_fallback_keys(group, log, state)
    }

    /// For tests and the view: the old fallback keys this phone holds for `group`, each with the
    /// member keys (hex) still outstanding for it. A key with nobody outstanding is not held.
    #[doc(hidden)]
    pub fn group_old_keys(&self, group: &str) -> Vec<([u8; 32], Vec<String>)> {
        let (Ok(log), true) = (self.groups.log(group), !self.backup.is_returning(group)) else {
            return Vec::new();
        };
        let Ok(state) = log.state() else {
            return Vec::new();
        };
        self.old_fallback_keys(group, &log, &state)
            .into_iter()
            .filter(|o| !o.outstanding.is_empty())
            .map(|o| {
                (
                    o.key,
                    o.outstanding.iter().map(|m| bytes::hex(&m.0)).collect(),
                )
            })
            .collect()
    }

    /// Members still outstanding for any old key of this group (the "Waiting for members" set).
    #[doc(hidden)]
    pub fn group_outstanding(&self, group: &str) -> Vec<String> {
        let mut all: BTreeSet<String> = BTreeSet::new();
        for (_, who) in self.group_old_keys(group) {
            all.extend(who);
        }
        all.into_iter().collect()
    }

    /// For tests: which (group, member in hex) pairs a piece label would be found for, as the
    /// receive path works it out. Nothing is opened or changed.
    #[doc(hidden)]
    pub fn group_piece_label_owners(&self, label: &[u8; 16], now: u64) -> Vec<(String, String)> {
        self.piece_matches(label, now)
            .map(|found| {
                found
                    .into_iter()
                    .map(|(group, member, ..)| (group, bytes::hex(&member.0)))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// For tests: forget the current inbox this phone knows for `member` (a member that has
    /// never handed this phone a key), leaving only the fallback inbox the log gives.
    #[doc(hidden)]
    pub fn debug_forget_current_inbox(&mut self, group: &str, member_hex: &str) {
        self.groups
            .pieces
            .theirs
            .remove(&format!("{group}:{member_hex}"));
    }

    /// For tests: forget a catch-up this phone opened to `member` and has had no reply to, as if
    /// its 7 days had run out (the "chosen session" comparison then has nothing to compare).
    #[doc(hidden)]
    pub fn debug_drop_catchup_request(&mut self, group: &str, member_hex: &str) {
        self.groups
            .pieces
            .drop_request(&format!("{group}:{member_hex}"));
    }

    /// For tests: the phone's own record of the fallback inbox key it holds for `group`.
    #[doc(hidden)]
    pub fn debug_set_held_fallback(&mut self, group: &str, key: [u8; 32]) {
        self.groups
            .inboxes
            .insert(group.to_owned(), Bytes(key.to_vec()));
    }

    /// For tests: queue a dummy message over the session with `member`, by the generic path every
    /// pre-application piece passes through, so the label it is addressed to can be inspected.
    #[doc(hidden)]
    pub async fn debug_queue_session_probe(
        &mut self,
        group: &str,
        member_hex: &str,
        now: u64,
    ) -> Result<()> {
        let member = MemberKey(super::group_keys::hex_to_32(member_hex)?);
        self.queue_session_message(group, &member, b"probe", now)
            .await
    }

    // ---- test switches (never saved) ---------------------------------------------------------

    #[doc(hidden)]
    pub fn debug_crash_after_showing(&mut self, on: bool) {
        self.groups.keys.crash_after_showing = on;
    }

    #[doc(hidden)]
    pub fn debug_answers_only_while_returning(&mut self, on: bool) {
        self.groups.keys.answers_only_while_returning = on;
    }

    #[doc(hidden)]
    pub fn debug_answer_to_current_only(&mut self, on: bool) {
        self.groups.keys.answer_to_current_only = on;
    }

    #[doc(hidden)]
    pub fn debug_no_saved_key(&mut self, on: bool) {
        self.groups.keys.no_saved_key = on;
    }

    #[doc(hidden)]
    pub fn debug_seven_day_deletion(&mut self, on: bool) {
        self.groups.keys.seven_day_deletion = on;
    }

    #[doc(hidden)]
    pub fn debug_suppress_hint(&mut self, on: bool) {
        self.groups.keys.suppress_hint = on;
    }

    #[doc(hidden)]
    pub fn debug_rotation_names_nothing(&mut self, on: bool) {
        self.groups.keys.rotation_names_nothing = on;
    }
}

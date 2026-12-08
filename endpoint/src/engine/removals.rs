//! Removals by vote and the key change that follows (group encryption §3.6, owner decision 28
//! November 2026: send before the key change).
//!
//! When a removal passes, each continuing member in turn: (1) sends the removal evidence (the
//! proposal and the votes that carry it, `YGM1` kind 3) under the generation in use before the
//! removal; then (2) makes one new generation covering every removal it has not yet handled and
//! hands it over to the other continuing members, naming the removals it answers. The removed
//! phone never gets the new key. The key change is not delayed waiting for delivery.
//!
//! A receiver that holds a generation which a removal-justified key change replaced accepts under
//! it only that removal's evidence, judged as one bundle with the pieces held for it (the
//! `groups` crate's `retained` module); everything else under it is refused.
//!
//! Not built: the group scramble command (`YGM1` kind 8), forwarding (kind 7), and the evidence
//! for removals by an admin or of the SuperAdmin (the same path would serve them).
use super::*;
use yap_groups::retained::{
    Generation, HELD_EVENTS, HELD_MS, Keyring, RemovalSet, Verdict, judge_together,
};
use yap_groups::{Body, Event, Hash, MemberKey};

impl State {
    /// Makes the key change and sends the evidence for every carried removal not yet handled.
    pub(in crate::engine) async fn group_removals_handle(&mut self, now: u64) -> Result<Value> {
        let me = self.me()?;
        let groups: Vec<String> = self.settled_groups();
        let mut report = Vec::new();
        for group in groups {
            let log = self.groups.log(&group)?;
            let state = log.state().map_err(|e| anyhow::anyhow!("{e:?}"))?;
            if !state.is_active(&me) {
                continue;
            }
            let mut pending: Vec<Hash> = state
                .revocations
                .iter()
                .filter(|(h, r)| {
                    r.carried
                        && r.target != me
                        && !state.is_active(&r.target)
                        && !self.groups.pieces.handled.contains(&bytes::hex(*h))
                })
                .map(|(h, _)| *h)
                .collect();
            // A member who left is handled the same way: the Leave event is the evidence, and the
            // key change answers it.
            for (member, m) in &state.members {
                if let yap_groups::state::MemberStatus::Revoked { revocation } = m.status
                    && *member != me
                    && matches!(log.get(&revocation).map(|e| &e.body), Some(Body::Leave))
                    && !self
                        .groups
                        .pieces
                        .handled
                        .contains(&bytes::hex(&revocation))
                    && !pending.contains(&revocation)
                {
                    pending.push(revocation);
                }
            }
            pending.sort();
            if pending.is_empty() {
                continue;
            }
            let has_key = self.groups.keys.own.contains_key(&group);
            // (1) Evidence first, under the generation in use before the removal.
            let mut evidence = 0;
            if has_key {
                for p in &pending {
                    for e in log.events() {
                        let is_p = e.hash() == *p;
                        let is_vote =
                            matches!(&e.body, Body::VoteRevoke { proposal } if proposal == p);
                        if is_p || is_vote {
                            self.group_send_event(&group, &e.encode(), now).await?;
                            evidence += 1;
                        }
                    }
                }
            }
            // (2) Then one new generation for all of them, handed to the continuing members
            // that have a session with this phone.
            let others: Vec<MemberKey> = state
                .active_members()
                .into_iter()
                .filter(|m| *m != me)
                .collect();
            let mut sent = Vec::new();
            let mut unsent = Vec::new();
            let mut rotated = !has_key;
            for member in &others {
                let hex = bytes::hex(&member.0);
                if self.has_group_session(&group, &hex) {
                    self.send_handover_with(&group, member, !rotated, &pending, now)
                        .await?;
                    rotated = true;
                    sent.push(hex);
                } else {
                    unsent.push(hex);
                }
            }
            if !rotated && let Some(first) = others.first() {
                // Nobody can be reached yet: the key still changes, and they catch up later.
                self.group_key_new(&group, &bytes::hex(&first.0), true, &pending, now)
                    .await?;
            }
            for p in &pending {
                self.groups.pieces.handled.insert(bytes::hex(p));
            }
            self.gt(format!(
                "removals handled in group {}: {} removal(s), {} evidence event(s) sent, key change handed to {} member(s), {} not reached",
                super::pair_ops::h4(&bytes::decode(&group, 16).unwrap_or_default()),
                pending.len(),
                evidence,
                sent.len(),
                unsent.len()
            ));
            report.push(json!({
                "group": group,
                "removals": pending.len(),
                "evidence": evidence,
                "handed_over": sent,
                "not_reached": unsent,
            }));
        }
        Ok(json!({"groups": report}))
    }

    /// If `generation` of `sender`'s key was replaced by a key change that answered removals:
    /// when it was replaced and the removal proposals it answered.
    pub(in crate::engine) fn covering_removals(
        &self,
        group: &str,
        sender: &MemberKey,
        under: &super::group_keys::PeerKey,
    ) -> Option<(u64, Vec<Hash>)> {
        let list = self
            .groups
            .keys
            .peers
            .get(&format!("{group}:{}", bytes::hex(&sender.0)))?;
        // Generations are compared within one return only (epoch, return hash, generation).
        let next = list
            .iter()
            .filter(|k| {
                k.epoch == under.epoch
                    && k.ret_hash() == under.ret_hash()
                    && k.generation > under.generation
            })
            .min_by_key(|k| k.generation)?;
        // A key change names **returns** too (specification 10.2, v1.5: the hand-over sent because
        // a member's return was applied names it). A return is not a removal, and a generation a
        // return's key change replaced is not "replaced by a removal": its hashes are ignored here,
        // so older-generation messages are not wrongly refused (check B2, v1.6).
        let log = self.groups.log(group).ok();
        let answered: Vec<Hash> = next
            .answered
            .iter()
            .filter_map(|b| <[u8; 32]>::try_from(b.0.as_slice()).ok())
            .filter(|h| {
                log.as_ref()
                    .and_then(|l| l.get(h))
                    .is_none_or(|e| !matches!(e.body, Body::MemberReturn { .. }))
            })
            .collect();
        (!answered.is_empty()).then_some((next.installed, answered))
    }

    /// Evidence under a replaced generation: held until the bundle can be judged together, then
    /// accepted into the log all at once. Anything not about a removal in the set is refused.
    pub(in crate::engine) async fn old_generation_evidence(
        &mut self,
        group: &str,
        sender: &MemberKey,
        generation: u32,
        cover: (u64, Vec<Hash>),
        payload: &[u8],
        now: u64,
    ) -> Result<Value> {
        let event = Event::decode(payload).map_err(|e| anyhow::anyhow!("{e:?}"))?;
        let mut log = self.groups.log(group)?;
        let mut set = RemovalSet::default();
        for p in &cover.1 {
            set.record(&log, *p);
        }
        let ring = Keyring::from_parts(
            *sender,
            vec![Generation {
                number: generation,
                set,
                replaced_at: Some(cover.0),
            }],
        );
        self.groups
            .pieces
            .held
            .retain(|(_, _, at)| now < at.saturating_add(HELD_MS));
        let mut pieces: Vec<Event> = self
            .groups
            .pieces
            .held
            .iter()
            .filter(|(g, ..)| g == group)
            .filter_map(|(_, b, _)| Event::decode(&b.0).ok())
            .collect();
        if !pieces.contains(&event) {
            pieces.push(event.clone());
        }
        let refs: Vec<&Event> = pieces.iter().collect();
        match judge_together(&ring, &mut log, generation, &refs) {
            Verdict::Accepted => {
                for p in &pieces {
                    self.group_event(&p.encode(), now)?;
                }
                self.groups.pieces.held.retain(|(g, ..)| g != group);
                Ok(json!({"group": group, "evidence": "accepted"}))
            }
            Verdict::Later => {
                if self.groups.pieces.held.len() < HELD_EVENTS
                    && !self
                        .groups
                        .pieces
                        .held
                        .iter()
                        .any(|(g, b, _)| g == group && b.0 == payload)
                {
                    self.groups
                        .pieces
                        .held
                        .push((group.to_owned(), Bytes(payload.to_vec()), now));
                }
                Ok(json!({"group": group, "evidence": "held"}))
            }
            other => bail!("evidence under a replaced generation refused: {other:?}"),
        }
    }
}

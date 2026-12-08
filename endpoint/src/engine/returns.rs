//! Returns of group members, and the rejoin after a restore (profile backup specification 10.2,
//! 10.3 and 10.5, version 1.3).
//!
//! Two sides live here.
//!
//! **A member who sees another member's return** (every phone in the group): the effective
//! `MemberReturn` is chosen by the `groups` crate from the log alone. When it changes, this phone
//! drops the old return's keys, marks and address material **at once** (no 24-hour grace), puts
//! the return's fallback inbox key in their place, forgets that it handed its own key over, and
//! changes its own sending key, at most once an hour per member and folded into one change.
//! Hand-overs that name a return this phone has not seen are held for at most 24 hours and at
//! most 4 per member. The libsignal session that carries the member's answer is never deleted
//! here: the new set-up is the current session and libsignal keeps the older ones archived.
//!
//! **The returning phone** (after a restore): each group is in `returning`. Nothing is sent
//! until the first tick. Then, for each of up to 8 rendezvous members, a fresh session to their
//! saved catch-up bundle and exactly the permitted first payload; when one answers, the phone's
//! own signed `MemberReturn` goes over that session; the full log from genesis then arrives and
//! must contain every saved head before the group is treated as an ordinary group.
//!
//! **Not built, because the specification leaves it open** (see the stage 3 report): how a
//! rendezvous member's answer reaches a phone whose new fallback inbox key it does not know yet.
use super::group_keys::{HeldForReturn, PeerKey, hex_to_32};
use super::groups::StoredBundle;
use super::*;
use crate::pieces::{InboxKeys, Ygr1Reply};
use crate::ygk1::Ygk1;
use uuid::Uuid;
use yap_groups::generations::record_is_current;
use yap_groups::{Body, Event, GroupId, Identity, Log, MemberKey};

/// A held hand-over is kept this long: the old-key retention (specification 10.2).
const HELD_RETURN_MS: u64 = 86_400_000;
const HELD_RETURN_PER_MEMBER: usize = 4;
/// At most one rotation per member per hour (the hour is a proposal under review).
const ROTATE_EVERY_MS: u64 = 3_600_000;
/// No answer for 7 days: "This group may have changed. Ask a member."
const NO_ANSWER_MS: u64 = 7 * 86_400_000;
/// Rendezvous members per group (specification 3.3), and catch-up sessions opened in one tick.
const RENDEZVOUS_MAX: usize = 8;
/// The most returns one hand-over can name: the wire list's cap (group encryption 5a).
const ANSWERED_MAX: usize = 16;
const OPENS_PER_TICK: usize = 32;

fn gid_of(group: &str) -> Result<GroupId> {
    Ok(GroupId(
        bytes::decode(group, 16)?
            .try_into()
            .map_err(|_| anyhow::anyhow!("group id"))?,
    ))
}

impl State {
    /// The groups this phone has finished rejoining or never needed to rejoin. A group still
    /// being rejoined has only the partial log that has arrived, which nothing may act on yet.
    pub(super) fn settled_groups(&self) -> Vec<String> {
        self.groups
            .groups
            .keys()
            .filter(|g| !self.backup.is_returning(g))
            .cloned()
            .collect()
    }

    /// The epoch and return hash this phone's own hand-overs name: its effective return in the
    /// group, or epoch 0 and 32 zero bytes when it has none.
    pub(super) fn own_return_ref(&self, group: &str) -> Result<(u64, [u8; 32])> {
        let me = self.me()?;
        Ok(match self.groups.state_of(&gid_of(group)?)? {
            Some(state) => state
                .effective_return(&me)
                .map_or((0, [0; 32]), |(hash, r)| (r.epoch, hash)),
            None => (0, [0; 32]),
        })
    }

    /// Whether a held key still belongs to `member`: bound to their effective return now, or
    /// epoch 0 with no return hash for a member who has none. Checked before a label, an inbox
    /// or a key lookup acts on it.
    pub(super) fn peer_key_is_current(
        &self,
        group: &str,
        member: &MemberKey,
        key: &PeerKey,
    ) -> bool {
        let Ok(gid) = gid_of(group) else {
            return false;
        };
        match self.groups.state_of(&gid) {
            Ok(Some(state)) => record_is_current(&state, member, key.epoch, &key.ret_hash()),
            _ => false,
        }
    }

    /// Holds a hand-over until the return it names arrives: at most 24 hours, at most 4 per
    /// member, one per hand-over.
    pub(super) fn hold_for_return(
        &mut self,
        group: &str,
        sender: &MemberKey,
        ret: [u8; 32],
        raw: &[u8],
        now: u64,
    ) {
        let member = bytes::hex(&sender.0);
        let held = &mut self.groups.keys.held_for_return;
        held.retain(|h| now < h.at.saturating_add(HELD_RETURN_MS));
        if held.iter().any(|h| h.raw.0 == raw) {
            return;
        }
        if held
            .iter()
            .filter(|h| h.group == group && h.member == member)
            .count()
            >= HELD_RETURN_PER_MEMBER
        {
            return;
        }
        held.push(HeldForReturn {
            group: group.to_owned(),
            member,
            ret: Bytes(ret.to_vec()),
            raw: Bytes(raw.to_vec()),
            at: now,
        });
    }

    /// The keys held for `member_hex` that belong to their effective return now: the ones a
    /// label or an inbox may resolve to. For the view and tests.
    pub fn group_keys_current(&self, group: &str, member_hex: &str) -> Vec<PeerKey> {
        let (Ok(member), Some(list)) = (
            hex_to_32(member_hex).map(MemberKey),
            self.groups.keys.peers.get(&format!("{group}:{member_hex}")),
        ) else {
            return Vec::new();
        };
        list.iter()
            .filter(|k| self.peer_key_is_current(group, &member, k))
            .cloned()
            .collect()
    }

    /// Test hook: leave the old return's records in place when the effective return changes, to
    /// show that lookups under the new return find nothing from the old one by key alone.
    #[doc(hidden)]
    pub fn debug_suppress_return_cleanup(&mut self, on: bool) {
        self.groups.keys.suppress_cleanup = on;
    }

    /// Whether an acknowledgement naming `(epoch, return hash, generation)` answers a hand-over
    /// this phone sent under its own **current** effective return. Any other triple is ignored
    /// with no effect. (The wire carrier for acknowledgements, `YGA1`, is not built; this is the
    /// rule the carrier will call.)
    pub fn group_ack_matches(
        &self,
        group: &str,
        member_hex: &str,
        epoch: u64,
        ret: &[u8; 32],
        generation: u32,
    ) -> bool {
        let Ok((own_epoch, own_ret)) = self.own_return_ref(group) else {
            return false;
        };
        own_epoch == epoch
            && own_ret == *ret
            && self.groups.keys.sent_triples.contains(&format!(
                "{group}:{member_hex}:{epoch}:{}:{generation}",
                bytes::hex(ret)
            ))
    }

    /// Records that a hand-over went out under this triple (the sender's half of the
    /// acknowledgement record).
    pub(super) fn note_sent_triple(&mut self, group: &str, member_hex: &str, generation: u32) {
        let Ok((epoch, ret)) = self.own_return_ref(group) else {
            return;
        };
        let keys = &mut self.groups.keys;
        keys.sent_triples.insert(format!(
            "{group}:{member_hex}:{epoch}:{}:{generation}",
            bytes::hex(&ret)
        ));
        // Bounded: only triples under my current return are ever matched.
        if keys.sent_triples.len() > 4096 {
            keys.sent_triples.clear();
        }
    }

    /// The in-person route for a member of a group that is left out of backups (specification
    /// 10.5, Q5). This phone asked to join a group in person, and the log that arrived shows its
    /// identity already an active member, with address material that is not the request it just
    /// made. It has no rejoin record, so it authors the `MemberReturn` itself, citing the log's
    /// heads, with the bundle and fallback inbox key of that request and its own device epoch,
    /// and queues it for the sponsor, whose session it shares. Only a restored identity (device
    /// epoch above 0) does this.
    pub(super) fn author_return_after_waiting(
        &mut self,
        group: &str,
        log: &Log,
        sponsor: Option<[u8; 32]>,
    ) {
        let epoch = self.backup.device_epoch();
        let (Ok(me), Ok(pair), Ok(state)) = (self.me(), self.crypto.identity.pair(), log.state())
        else {
            return;
        };
        if epoch == 0 || !state.is_active(&me) {
            return;
        }
        let Some(fallback) = self
            .groups
            .inboxes
            .get(group)
            .and_then(|f| <[u8; 32]>::try_from(f.0.as_slice()).ok())
        else {
            return;
        };
        let Some(bundle) = self
            .groups
            .bundles
            .iter()
            .filter(|(_, b)| b.group == group && b.purpose == 1)
            .max_by_key(|(id, _)| **id)
            .map(|(_, b)| b.public.0.clone())
        else {
            return;
        };
        // An ordinary joiner's request is the one the log already holds: nothing to announce.
        if Self::member_join_data(log, &me).is_some_and(|(b, f)| b == bundle && f == fallback) {
            return;
        }
        let mut log = log.clone();
        let identity = Identity::from_key_pair(pair);
        let Ok(hash) = log.append(
            &identity,
            Body::MemberReturn {
                epoch,
                catch_up_bundle: bundle,
                fallback_inbox_key: fallback,
            },
        ) else {
            return;
        };
        let Some(event) = log.get(&hash).map(Event::encode) else {
            return;
        };
        if log.is_valid(&hash) != Some(true) {
            return;
        }
        self.groups.push_event(group, event.clone());
        if let Some(sponsor) = sponsor {
            self.groups.keys.return_outbox.push((
                group.to_owned(),
                bytes::hex(&sponsor),
                Bytes(event),
            ));
        }
        self.gt(format!(
            "in-person return authored for group {}: epoch {epoch}",
            super::pair_ops::h4(&bytes::decode(group, 16).unwrap_or_default())
        ));
    }

    /// Sends the returns waiting for a session, each once, as an ordinary log piece.
    async fn send_return_outbox(&mut self, now: u64) -> Result<usize> {
        let waiting = std::mem::take(&mut self.groups.keys.return_outbox);
        let me = self.me()?;
        let mut sent = 0;
        for (group, member, event) in waiting {
            let member_key = MemberKey(hex_to_32(&member)?);
            if !self.has_group_session(&group, &member) {
                self.groups.keys.return_outbox.push((group, member, event));
                continue;
            }
            let body = Ygr1Reply {
                group: gid_of(&group)?.0,
                sender: me.0,
                events: vec![event.0],
            }
            .encode()?;
            self.queue_session_message(&group, &member_key, &body, now)
                .await?;
            sent += 1;
        }
        Ok(sent)
    }

    /// Applies what the log now says about every other member's effective return, at once:
    /// the part that must not wait for a tick. A change drops the old return's keys, sender-key
    /// records, marks and inbox keys, installs the new return's fallback inbox key, and notes
    /// that this phone's own key has to change.
    pub(super) fn group_returns_apply(&mut self, group: &str, now: u64) {
        if self.backup.is_returning(group) {
            return;
        }
        let Ok(log) = self.groups.log(group) else {
            return;
        };
        let (Ok(state), Ok(me)) = (log.state(), self.me()) else {
            return;
        };
        if !state.is_active(&me) {
            return;
        }
        for member in state.active_members() {
            if member == me {
                continue;
            }
            let member_hex = bytes::hex(&member.0);
            let slot = format!("{group}:{member_hex}");
            let applied = self.groups.keys.applied.get(&slot).cloned();
            match state.effective_return(&member) {
                Some((hash, entry)) if applied.as_deref() != Some(bytes::hex(&hash).as_str()) => {
                    let entry = entry.clone();
                    self.drop_other_returns(group, &member_hex, Some((entry.epoch, hash)));
                    // The member's address material is the return's, never an earlier one.
                    self.groups
                        .pieces
                        .theirs
                        .insert(slot.clone(), InboxKeys::new(entry.fallback_inbox_key));
                    // They need my current generation again, under whatever I hold now.
                    self.groups.pieces.handed.remove(&slot);
                    // A catch-up I opened to their earlier phone's bundle can never be answered;
                    // it must not win the "both opened at once" comparison against the set-up
                    // their new phone makes.
                    self.groups.pieces.drop_request(&slot);
                    self.groups
                        .keys
                        .applied
                        .insert(slot.clone(), bytes::hex(&hash));
                    self.groups.keys.rotation_due.insert(slot);
                    self.gt(format!(
                        "return of member {} applied in group {}: epoch {}, return {}",
                        super::pair_ops::h4(&member.0),
                        super::pair_ops::h4(&bytes::decode(group, 16).unwrap_or_default()),
                        entry.epoch,
                        super::pair_ops::h4(&hash)
                    ));
                }
                None if applied.is_some() => {
                    // The return no longer counts (a new membership term): what the admission
                    // itself gave is all that is left.
                    self.drop_other_returns(group, &member_hex, None);
                    self.groups.pieces.theirs.remove(&slot);
                    self.groups.pieces.handed.remove(&slot);
                    self.groups.keys.applied.remove(&slot);
                    self.groups.keys.rotation_due.insert(slot);
                }
                _ => {}
            }
        }
        // A held hand-over for a return that is known and is not the effective one is dropped.
        let known_not_effective: Vec<[u8; 32]> = self
            .groups
            .keys
            .held_for_return
            .iter()
            .filter(|h| h.group == group)
            .filter_map(|h| {
                let ret: [u8; 32] = h.ret.0.as_slice().try_into().ok()?;
                let member = MemberKey(hex_to_32(&h.member).ok()?);
                (log.contains(&ret)
                    && state
                        .effective_return(&member)
                        .is_none_or(|(effective, _)| effective != ret))
                .then_some(ret)
            })
            .collect();
        self.groups
            .keys
            .held_for_return
            .retain(|h| !(h.group == group && known_not_effective.iter().any(|r| h.ret.0 == r)));
        let _ = now;
    }

    /// Removes every key, sender-key record and mark of `member` that is not bound to `keep`
    /// (the epoch and hash of the effective return, or `None` for epoch 0 and no return).
    fn drop_other_returns(&mut self, group: &str, member_hex: &str, keep: Option<(u64, [u8; 32])>) {
        if self.groups.keys.suppress_cleanup {
            return;
        }
        let slot = format!("{group}:{member_hex}");
        let (keep_epoch, keep_ret) = keep.unwrap_or((0, [0; 32]));
        let mut dead: Vec<[u8; 16]> = Vec::new();
        if let Some(list) = self.groups.keys.peers.get_mut(&slot) {
            list.retain(|k| {
                let keep_it = k.epoch == keep_epoch && k.ret_hash() == keep_ret;
                if !keep_it {
                    dead.push(k.dist);
                }
                keep_it
            });
            if list.is_empty() {
                self.groups.keys.peers.remove(&slot);
            }
        }
        for dist in dead {
            self.groups
                .keys
                .sender_keys
                .0
                .remove(&format!("{member_hex}:{}", Uuid::from_bytes(dist)));
        }
        let keep_mark = format!("{slot}:{}", bytes::hex(&keep_ret));
        self.groups
            .keys
            .marks
            .retain(|k, _| !k.starts_with(&format!("{slot}:")) || *k == keep_mark);
    }

    /// The tick for returns: hand-overs held for a return that has now arrived, this phone's own
    /// key change after another member's return, and the rejoin of any group still returning.
    pub(super) async fn group_returns_tick(&mut self, now: u64) -> Result<Value> {
        let mut report = json!({"replayed": 0, "rotated": [], "rejoin": []});
        // Safety net: a return may have reached the log by a route that did not call the
        // immediate part.
        for group in self.settled_groups() {
            self.group_returns_apply(&group, now);
        }
        // Held hand-overs: dropped at 24 hours, judged afresh when their return is in the log.
        self.groups
            .keys
            .held_for_return
            .retain(|h| now < h.at.saturating_add(HELD_RETURN_MS));
        let waiting = self.groups.keys.held_for_return.clone();
        let mut replayed = 0;
        for held in waiting {
            let Ok(ret) = <[u8; 32]>::try_from(held.ret.0.as_slice()) else {
                continue;
            };
            let known = self.groups.log(&held.group)?.contains(&ret);
            if !known {
                continue;
            }
            self.groups
                .keys
                .held_for_return
                .retain(|h| h.raw.0 != held.raw.0);
            let sender = MemberKey(hex_to_32(&held.member)?);
            if self
                .apply_handover(&held.group, &sender, held.raw.0.clone(), now)
                .await
                .is_ok()
            {
                replayed += 1;
            }
        }
        report["replayed"] = json!(replayed);
        // Own key change, at most once an hour per member, folded into one.
        let due: Vec<String> = self.groups.keys.rotation_due.iter().cloned().collect();
        let mut by_group: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for slot in due {
            if let Some((group, _)) = slot.split_once(':') {
                by_group.entry(group.to_owned()).or_default().push(slot);
            }
        }
        let mut rotated = Vec::new();
        for (group, slots) in by_group {
            let eligible: Vec<String> = slots
                .into_iter()
                .filter(|s| {
                    self.groups
                        .keys
                        .rotated_at
                        .get(s)
                        .is_none_or(|t| now >= t.saturating_add(ROTATE_EVERY_MS))
                })
                .collect();
            if eligible.is_empty() {
                continue;
            }
            // The hand-over sent because other members' returns were applied is a justified one
            // (kind 1) that names those returns (specification 10.2, v1.5 and v1.6). The wire
            // list holds at most 16: with more outstanding, the members whose return is not named
            // are simply not shown by this hand-over, and the old keys for them stay held.
            let mut named: Vec<[u8; 32]> = Vec::new();
            if !self.groups.keys.rotation_names_nothing {
                for s in &eligible {
                    if let Some(hash) = self
                        .groups
                        .keys
                        .applied
                        .get(s)
                        .and_then(|h| hex_to_32(h).ok())
                        && !named.contains(&hash)
                        && named.len() < ANSWERED_MAX
                    {
                        named.push(hash);
                    }
                }
            }
            self.rotate_own_key(&group, &named, now).await?;
            for s in eligible {
                self.groups.keys.rotation_due.remove(&s);
                self.groups.keys.rotated_at.insert(s, now);
            }
            rotated.push(group);
        }
        report["rotated"] = json!(rotated);
        report["sent_returns"] = json!(self.send_return_outbox(now).await?);
        report["rejoin"] = self.rejoin_tick(now).await?;
        Ok(report)
    }

    /// Changes this phone's own sending key for `group` and hands the new generation to every
    /// member this phone has a session with (the removal schedule of group encryption 3.9). A
    /// phone with no key yet makes its first one instead. Members with no session yet get the
    /// current generation when the session exists.
    async fn rotate_own_key(&mut self, group: &str, answered: &[[u8; 32]], now: u64) -> Result<()> {
        let me = self.me()?;
        let state = self
            .groups
            .state_of(&gid_of(group)?)?
            .ok_or_else(|| anyhow::anyhow!("no such group"))?;
        if !state.is_active(&me) {
            return Ok(());
        }
        let has_key = self.groups.keys.own.contains_key(group);
        let others: Vec<MemberKey> = state
            .active_members()
            .into_iter()
            .filter(|m| *m != me)
            .collect();
        let mut rotated = !has_key;
        for member in &others {
            if self.has_group_session(group, &bytes::hex(&member.0)) {
                self.send_handover_with(group, member, !rotated, answered, now)
                    .await?;
                rotated = true;
            }
        }
        if !rotated && let Some(first) = others.first() {
            // Nobody can be reached yet: the key still changes, and they catch up later.
            self.group_key_new(group, &bytes::hex(&first.0), true, answered, now)
                .await?;
        }
        Ok(())
    }

    // ------------------------------------------------------------------------------------
    // The returning phone

    /// Step 1 is the restore itself (nothing sent). Here: step 2 for a group whose rejoin has
    /// not started, the status of one that has, and the promotion of one whose full log has
    /// arrived and is bound to the saved heads.
    async fn rejoin_tick(&mut self, now: u64) -> Result<Value> {
        let mut out = Vec::new();
        let mut budget = OPENS_PER_TICK;
        for group in self.backup.returning_ids() {
            if self.rejoin_try_promote(&group, now)? {
                out.push(json!({"group": group, "rejoined": true}));
                continue;
            }
            let Some(rec) = self.backup.returning_record(&group).cloned() else {
                continue;
            };
            if rec.own_return.is_none() {
                self.rejoin_prepare(&group, now)?;
                out.push(json!({"group": group, "started": true}));
            }
            // A restored phone with many groups opens its sessions over several ticks, so a
            // burst never fills the outgoing storage.
            let opened = self.rejoin_open_more(&group, now, &mut budget).await?;
            if opened > 0 {
                out.push(json!({"group": group, "opened": opened}));
            }
            let Some(rec) = self.backup.returning_record(&group).cloned() else {
                continue;
            };
            if rec.status == "no_longer_member" {
                // The log that arrived shows this identity as no longer a member.
                continue;
            }
            let pending = self.groups.pieces.has_request_for_group(&group);
            let status =
                if rec.answered.is_empty() && now >= rec.started.saturating_add(NO_ANSWER_MS) {
                    // Every saved rendezvous address has been tried for 7 days with no answer: an
                    // honest in-person path, with no promise of an automatic return.
                    if pending {
                        "may_have_changed"
                    } else {
                        "in_person"
                    }
                } else {
                    "waiting"
                };
            if let Some(r) = self.backup.returning_mut(&group) {
                r.status = status.to_owned();
            }
        }
        Ok(json!(out))
    }

    /// A new purpose-1 catch-up bundle and fallback inbox key for a group being rejoined. Like a
    /// join request's, but it keeps this phone's other group state and has no per-phone cap: a
    /// restored phone may rejoin up to 64 groups at once.
    fn new_return_material(&mut self, group: &str, now: u64) -> Result<(Vec<u8>, [u8; 32])> {
        let pair = self.crypto.identity.pair()?;
        let bundle_id = self.groups.next_bundle.max(1);
        self.groups.next_bundle = bundle_id + 1;
        let (bundle, signed, kyber) = Ygk1::create(
            &pair,
            1,
            bundle_id,
            self.crypto.identity.registration(),
            now,
        )
        .map_err(|e| anyhow::anyhow!("bundle: {e:?}"))?;
        let mut fallback = [0u8; 32];
        rand::Rng::fill(&mut OsRng.unwrap_err(), &mut fallback);
        let public = bundle.encode();
        self.groups.bundles.insert(
            bundle_id,
            StoredBundle {
                group: group.to_owned(),
                purpose: 1,
                signed: Bytes(signed.serialize()?),
                kyber: Bytes(kyber.serialize()?),
                created: now,
                public: Bytes(public.clone()),
            },
        );
        self.groups
            .inboxes
            .insert(group.to_owned(), Bytes(fallback.to_vec()));
        Ok((public, fallback))
    }

    /// Makes this phone's new catch-up bundle and fallback inbox key for the group and its own
    /// signed `MemberReturn` (parents: the saved heads). Nothing is sent.
    fn rejoin_prepare(&mut self, group: &str, now: u64) -> Result<()> {
        let rec = self
            .backup
            .returning_record(group)
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("not a returning group"))?;
        let gid = gid_of(group)?;
        let (bundle, fallback) = self.new_return_material(group, now)?;
        let heads: Vec<[u8; 32]> = rec
            .heads
            .iter()
            .filter_map(|h| h.0.as_slice().try_into().ok())
            .collect();
        let identity = Identity::from_key_pair(self.crypto.identity.pair()?);
        let event = Event::create(
            &identity,
            gid,
            heads,
            Body::MemberReturn {
                epoch: self.backup.device_epoch(),
                catch_up_bundle: bundle,
                fallback_inbox_key: fallback,
            },
        )
        .map_err(|e| anyhow::anyhow!("{e:?}"))?;
        if let Some(r) = self.backup.returning_mut(group) {
            r.own_return = Some(Bytes(event.encode()));
            r.started = now;
        }
        Ok(())
    }

    /// Step 2 for the rendezvous members of this group that have not been asked yet, at most
    /// `budget` of them in all this tick. Returns how many were opened.
    async fn rejoin_open_more(
        &mut self,
        group: &str,
        now: u64,
        budget: &mut usize,
    ) -> Result<usize> {
        let Some(rec) = self.backup.returning_record(group).cloned() else {
            return Ok(0);
        };
        let mut opened = 0;
        for (member, bundle, _) in rec.rendezvous_members().into_iter().take(RENDEZVOUS_MAX) {
            let member_hex = bytes::hex(&member);
            if rec.opened.contains(&member_hex) {
                continue;
            }
            if *budget == 0 {
                break;
            }
            let done = match self
                .group_return_open(group, &MemberKey(member), &bundle, now)
                .await
            {
                Ok(_) => {
                    opened += 1;
                    *budget -= 1;
                    true
                }
                // No room right now: try again on a later tick.
                Err(e) if e.to_string().contains("outgoing storage full") => break,
                // A bundle that does not verify, or a set-up already waiting: not retried.
                Err(_) => true,
            };
            if done && let Some(r) = self.backup.returning_mut(group) {
                r.opened.push(member_hex);
            }
        }
        if opened > 0 {
            self.gt(format!(
                "rejoin of group {}: {opened} rendezvous member(s) asked",
                super::pair_ops::h4(&bytes::decode(group, 16).unwrap_or_default())
            ));
        }
        Ok(opened)
    }

    /// An answer to the catch-up arrived on the session to `sender`: the phone's own
    /// `MemberReturn` goes over it as an ordinary log piece (step 4). The return's fallback inbox
    /// key therefore travels only inside an established session.
    pub(super) async fn return_answered(
        &mut self,
        group: &str,
        sender: &MemberKey,
        now: u64,
    ) -> Result<Value> {
        let member_hex = bytes::hex(&sender.0);
        let me = self.me()?;
        let (own_return, already) = match self.backup.returning_record(group) {
            Some(r) => (r.own_return.clone(), r.return_sent.contains(&member_hex)),
            None => return Ok(json!({"settled": true})),
        };
        if let Some(r) = self.backup.returning_mut(group)
            && !r.answered.contains(&member_hex)
        {
            r.answered.push(member_hex.clone());
        }
        if let (Some(event), false) = (own_return, already) {
            let body = Ygr1Reply {
                group: gid_of(group)?.0,
                sender: me.0,
                events: vec![event.0],
            }
            .encode()?;
            self.queue_session_message(group, sender, &body, now)
                .await?;
            if let Some(r) = self.backup.returning_mut(group) {
                r.return_sent.push(member_hex);
            }
        }
        self.gt(format!(
            "rejoin: {} answered; my return sent over their session",
            super::pair_ops::h4(&sender.0)
        ));
        Ok(json!({"settled": true, "returning": true}))
    }

    /// The full log has arrived when it holds every saved head (it is bound to what the backup
    /// knew), shows this phone's identity active both at those heads and now, and starts at a
    /// valid genesis (the log itself refuses anything else). Then this phone's own return joins
    /// its log and the group becomes an ordinary group.
    fn rejoin_try_promote(&mut self, group: &str, now: u64) -> Result<bool> {
        let Some(rec) = self.backup.returning_record(group).cloned() else {
            return Ok(false);
        };
        if rec.status == "no_longer_member"
            && let Some(r) = self.backup.returning_mut(group)
        {
            // Judged afresh each time: the log that arrives next may say otherwise.
            r.status = "waiting".into();
        }
        if !self.groups.groups.contains_key(group) {
            return Ok(false);
        }
        let log = self.groups.log(group)?;
        let heads: Vec<[u8; 32]> = rec
            .heads
            .iter()
            .filter_map(|h| h.0.as_slice().try_into().ok())
            .collect();
        if heads.is_empty() || heads.iter().any(|h| !log.contains(h)) {
            return Ok(false);
        }
        let me = self.me()?;
        let (Ok(then), Ok(now_state)) = (log.state_at_heads(&heads), log.state()) else {
            return Ok(false);
        };
        if !then.is_active(&me) {
            // The log holds the heads but does not show this identity as a member at them: it is
            // not the group the backup was made from.
            return Ok(false);
        }
        if !now_state.is_active(&me) {
            // Left or removed since the backup. Stay out; the person can leave the group.
            if let Some(r) = self.backup.returning_mut(group) {
                r.status = "no_longer_member".into();
            }
            return Ok(false);
        }
        let Some(own) = rec.own_return.clone() else {
            return Ok(false);
        };
        // The saved fallback key is compared with what the log gives this member **at the saved
        // heads**, never with the whole log, which now holds this phone's own new return and
        // gives the new key (specification 10.3.1 item 4). A difference is noted in the debug log
        // and shows the person nothing. No key bytes, and nothing computed from a key, are written.
        let saved_matches = Self::join_data_in(&log, &then, &me, true)
            .is_some_and(|(_, key)| key.as_slice() == rec.own_fallback.0.as_slice());
        if !saved_matches {
            self.gt(format!(
                "rejoin of group {}: saved key does not match the log at the saved heads",
                super::pair_ops::h4(&bytes::decode(group, 16).unwrap_or_default())
            ));
        }
        self.backup.drop_returning(group);
        self.groups.keys.returned_at = now;
        // From here the old keys come from the full log: the admission's and every eligible
        // return's of this term, except the live one, for the members not yet shown (10.3.4).
        self.group_event(&own.0, now)?;
        if !rec.own_name.is_empty() {
            self.groups
                .my_names
                .insert(group.to_owned(), rec.own_name.clone());
        }
        self.gt(format!(
            "rejoin of group {} complete: full log bound to {} saved head(s)",
            super::pair_ops::h4(&bytes::decode(group, 16).unwrap_or_default()),
            heads.len()
        ));
        Ok(true)
    }
}

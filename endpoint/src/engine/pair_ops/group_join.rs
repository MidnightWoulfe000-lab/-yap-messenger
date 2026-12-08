//! Group join over the pairing link: `PAIR_DATA` 06 (invitation) and 07 (join request).
//!
//! Follows encrypted-pairing section 3, "Group join over this link", and group encryption 3.3
//! and 5a. The pairing is the ordinary mutual scan: the inviter's own code is marked as a group
//! invitation locally (`Offer.group`), the joiner marks the scan as "join a group". Joining never
//! creates a visible contact: the bootstrap needs a contact record for its session, so the
//! record is kept `hidden` and removed with the attempt.
//!
//! Not built here (needs group keys, stage 7 later): moving the session into the group's
//! pairwise sessions on completion. The hidden record is removed at the deadline instead.
use super::*;
use crate::engine::groups::{JobEvidence, JoinJob};
use crate::pair_link::{GroupError, GroupJoin, Outcome, Ygj1};
use yap_groups::{Body, JoinRequest, Log};

/// Evidence of a finished join job is kept this long after the attempt deadline.
use crate::engine::groups::EVIDENCE_MS;

/// What an attempt remembers about its group join (saved with it).
#[derive(Clone, Serialize, Deserialize)]
pub struct JoinState {
    inviter: bool,
    /// The paired peer's 33-byte identity key.
    peer: Bytes,
    bound: Option<Bytes>,
    invited_sent: bool,
    /// Inviter: the accepted `07` request bytes.
    request: Option<Bytes>,
    /// Joiner: the request this phone sent, kept so a resumed link can send it again.
    own_request: Option<Bytes>,
    /// Joiner: the name chosen for this group before scanning (used while real names are hidden).
    #[serde(default)]
    display: Option<String>,
}

impl JoinState {
    pub(super) fn new(
        inviter: bool,
        peer: [u8; 33],
        group: Option<&str>,
        display: Option<&str>,
    ) -> Result<Self> {
        let bound = group.map(|g| bytes::decode(g, 16)).transpose()?.map(Bytes);
        Ok(Self {
            inviter,
            peer: Bytes(peer.to_vec()),
            bound,
            invited_sent: false,
            request: None,
            own_request: None,
            display: display
                .map(|d| d.trim().to_owned())
                .filter(|d| !d.is_empty()),
        })
    }

    /// The name this phone uses for this group's join: the one chosen for the group, or the one
    /// chosen before scanning.
    pub(super) fn chosen_name(&self, mine: &BTreeMap<String, String>) -> Option<String> {
        self.bound
            .as_ref()
            .and_then(|b| mine.get(&bytes::encode(&b.0)).cloned())
            .or_else(|| self.display.clone())
    }

    pub(super) fn to_phase(&self) -> Result<GroupJoin> {
        Ok(GroupJoin {
            inviter: self.inviter,
            peer_identity: self.peer.0.as_slice().try_into()?,
            bound: self
                .bound
                .as_ref()
                .map(|b| b.0.as_slice().try_into())
                .transpose()?,
            invited_sent: self.invited_sent,
            request: self.request.as_ref().map(|r| r.0.clone()),
        })
    }
    fn take(&mut self, g: &GroupJoin) {
        self.bound = g.bound.map(|b| Bytes(b.to_vec()));
        self.invited_sent = g.invited_sent;
        self.request = g.request.clone().map(Bytes);
    }
    /// The inviter is finished with the link once it holds the request.
    pub(super) fn pending(&self) -> bool {
        if self.inviter {
            self.request.is_none()
        } else {
            true
        }
    }
}

fn libsignal_type(cipher: &[u8]) -> Option<u8> {
    cipher.first().copied().filter(|t| matches!(t, 2 | 3))
}

impl State {
    /// Takes the group mark off the code on screen: the invitation is over, and a later scan with
    /// this code is an ordinary friend scan.
    pub(in crate::engine) fn group_uninvite(&mut self) -> Result<Value> {
        let cleared = self
            .current_offer
            .clone()
            .and_then(|n| self.offers.get_mut(&n))
            .is_some_and(|o| o.bound.is_none() && o.group.take().is_some());
        if cleared {
            self.gt("invite: the mark on the code on screen is cleared".into());
        }
        Ok(json!({"cleared": cleared}))
    }

    /// Marks the code on screen as a group invitation, locally. Only an active member can.
    pub(in crate::engine) fn group_invite(&mut self, group: &str) -> Result<Value> {
        let gid = group_arg(group)?;
        let me = self.me()?;
        ensure!(
            self.groups.creating.contains_key(group)
                || self
                    .groups
                    .state_of(&gid)?
                    .is_some_and(|s| s.is_active(&me)),
            "only a member can invite people to a group"
        );
        let nonce = self
            .current_offer
            .clone()
            .ok_or_else(|| anyhow::anyhow!("create a fresh pairing code first"))?;
        let offer = self
            .offers
            .get_mut(&nonce)
            .ok_or_else(|| anyhow::anyhow!("pairing offer missing"))?;
        ensure!(offer.bound.is_none(), "this code is already in use");
        offer.group = Some(group.to_owned());
        let shown = super::h4(&bytes::decode(group, 16).unwrap_or_default());
        self.gt(format!(
            "invite: code on screen marked as an invitation to group {shown}"
        ));
        Ok(json!({}))
    }

    async fn pair_encrypt(&mut self, peer: &str, plain: &[u8], now: u64) -> Result<Vec<u8>> {
        let local = pairing::address(&self.local_id()?);
        let message = message_encrypt(
            plain,
            &pairing::address(peer),
            &local,
            &mut self.crypto.sessions,
            &mut self.crypto.identity,
            UNIX_EPOCH + Duration::from_millis(now),
            &mut OsRng.unwrap_err(),
        )
        .await?;
        let mut out = vec![message.message_type() as u8];
        out.extend_from_slice(message.serialize());
        Ok(out)
    }

    async fn pair_decrypt(&mut self, peer: &str, cipher: &[u8]) -> Result<Vec<u8>> {
        let message = match libsignal_type(cipher) {
            Some(2) => CiphertextMessage::SignalMessage(SignalMessage::try_from(&cipher[1..])?),
            Some(3) => {
                CiphertextMessage::PreKeySignalMessage(PreKeySignalMessage::try_from(&cipher[1..])?)
            }
            _ => bail!("unsupported ciphertext type"),
        };
        let local = pairing::address(&self.local_id()?);
        Ok(message_decrypt(
            &message,
            &pairing::address(peer),
            &local,
            &mut self.crypto.sessions,
            &mut self.crypto.identity,
            &mut self.crypto.prekeys,
            &self.crypto.signed,
            &mut self.crypto.pq,
            &mut OsRng.unwrap_err(),
        )
        .await?)
    }

    /// Sends a fresh encryption of `YGJ1` as `06` (kind 2) or `07` (kind 1).
    #[allow(clippy::too_many_arguments)]
    async fn send_ygj(
        &mut self,
        link: u32,
        key: &str,
        kind: u8,
        group: [u8; 16],
        request: Vec<u8>,
        now: u64,
        frames: &mut Vec<Value>,
    ) -> Result<()> {
        let plain = Ygj1 {
            created_ms: now,
            kind,
            group,
            request,
        }
        .encode()
        .map_err(|e| anyhow::anyhow!("{e:?}"))?;
        let cipher = self.pair_encrypt(key, &plain, now).await?;
        self.gt(format!(
            "{} sent on link {link} for group {} ({} bytes)",
            if kind == 2 {
                "06 invitation"
            } else {
                "07 join request"
            },
            super::h4(&group),
            cipher.len()
        ));
        let m = if kind == 2 {
            Msg::Invitation(cipher)
        } else {
            Msg::JoinRequest(cipher)
        };
        self.send_msg(link, &m, frames)
    }

    /// The bootstrap just completed, or the link resumed: the inviter sends (or resends) `06`
    /// until it holds the join request; the joiner resends the request it already sent.
    pub(super) async fn group_after_ready(
        &mut self,
        link: u32,
        key: &str,
        now: u64,
        frames: &mut Vec<Value>,
    ) -> Result<()> {
        let Some(gj) = self.attempts.get(key).and_then(|a| a.group_join.clone()) else {
            return Ok(());
        };
        if gj.inviter {
            if gj.request.is_none()
                && let Some(b) = &gj.bound
            {
                let group: [u8; 16] = b.0.as_slice().try_into()?;
                self.send_ygj(link, key, 2, group, vec![], now, frames)
                    .await?;
                self.sync_join(key, link);
            }
        } else if let (Some(b), Some(r)) = (&gj.bound, &gj.own_request) {
            let group: [u8; 16] = b.0.as_slice().try_into()?;
            self.send_ygj(link, key, 1, group, r.0.clone(), now, frames)
                .await?;
        }
        Ok(())
    }

    /// After any frame: once the bootstrap is complete on a group join, send what this side owes
    /// (06 from the inviter, the saved 07 from a joiner) once per link.
    pub(super) async fn group_pump(
        &mut self,
        link: u32,
        now: u64,
        frames: &mut Vec<Value>,
    ) -> Result<()> {
        let me = self.local_id()?;
        let key = {
            let mut map = live_map();
            let live = map.entry(me.clone()).or_default();
            let Some(l) = live.links.get_mut(&link) else {
                return Ok(());
            };
            if l.group_sent || l.tr.is_none() {
                return Ok(());
            }
            l.attempt.clone()
        };
        let ready = self
            .attempts
            .get(&key)
            .is_some_and(|a| a.stage == 4 && a.deadline > now && a.group_join.is_some());
        if !ready {
            return Ok(());
        }
        if let Some(l) = live_map()
            .get_mut(&me)
            .and_then(|live| live.links.get_mut(&link))
        {
            l.group_sent = true;
        }
        self.group_after_ready(link, &key, now, frames).await
    }

    /// Copies the phase's group-join progress into the saved attempt.
    fn sync_join(&mut self, key: &str, link: u32) {
        let g = {
            let Ok(me) = self.local_id() else { return };
            let map = live_map();
            map.get(&me)
                .and_then(|live| live.links.get(&link))
                .and_then(|l| l.phase.as_ref())
                .and_then(|p| p.group_join().cloned())
        };
        if let (Some(g), Some(a)) = (g, self.attempts.get_mut(key))
            && let Some(js) = a.group_join.as_mut()
        {
            js.take(&g);
        }
    }

    /// A `06` or `07` arrived: decrypt it with the pairwise session, check it and act. A
    /// libsignal duplicate, a bad ciphertext and a bad plaintext are dropped (the sender can
    /// send again inside the deadline); a refusal keeps the attempt; an abort ends it.
    pub(super) async fn on_group_msg(
        &mut self,
        link: u32,
        key: &str,
        msg: Msg,
        now: u64,
    ) -> Result<()> {
        let (is06, body) = match &msg {
            Msg::Invitation(b) => (true, b.clone()),
            Msg::JoinRequest(b) => (false, b.clone()),
            _ => return Ok(()),
        };
        self.gt(format!(
            "{} received on link {link} ({} bytes)",
            if is06 {
                "06 invitation"
            } else {
                "07 join request"
            },
            body.len()
        ));
        // The phase checks role and order before any decryption (a 07 before the 06, a wrong
        // role, or no bootstrap yet all abort), so decrypt only when the phase would accept.
        {
            let me = self.local_id()?;
            let map = live_map();
            let Some(p) = map
                .get(&me)
                .and_then(|l| l.links.get(&link))
                .and_then(|l| l.phase.as_ref())
            else {
                self.gt(format!("06/07 dropped: no phase on link {link}"));
                return Ok(());
            };
            if p.is_dead() {
                self.gt(format!("06/07 dropped: link {link} attempt already ended"));
                return Ok(());
            }
        }
        let plain = match self.pair_decrypt(key, &body).await {
            Ok(p) => p,
            Err(e) => {
                self.gt(format!("06/07 dropped: could not decrypt ({e})"));
                return Ok(());
            }
        };
        let y = match Ygj1::decode(&plain) {
            Ok(y) => y,
            Err(e) => {
                self.gt(format!("06/07 dropped: bad body ({e:?})"));
                return Ok(());
            }
        };
        let at = self.attempts.get(key).cloned().unwrap();
        // For 07 the signed request is checked before the phase sees it.
        let mut candidate = None;
        let mut request = None;
        if !is06 {
            let Ok(req) = JoinRequest::from_bytes(&y.request) else {
                self.gt("07 dropped: the signed request does not parse".into());
                return Ok(());
            };
            if req.group.0 != y.group {
                self.gt("07 dropped: request names another group than the message".into());
                return Ok(());
            }
            candidate = Some(req.candidate.0);
            let late = job_key(&at, &y.group, &req.candidate.0);
            request = Some(req);
            // Evidence of an earlier outcome refuses a late copy.
            if let Some(ev) = self.groups.evidence_for(&late)
                && now < ev.keep_until
            {
                self.gt(format!(
                    "07 dropped: an earlier outcome exists (published {})",
                    ev.published
                ));
                return Ok(());
            }
        }
        let verdict = {
            let me = self.local_id()?;
            let mut map = live_map();
            let live = map.entry(me).or_default();
            let l = live.links.get_mut(&link).unwrap();
            l.phase
                .as_mut()
                .unwrap()
                .receive_group(&msg, &y, candidate.as_ref())
        };
        match verdict {
            Ok(Outcome::Accepted) => self.gt("06/07 accepted by the phase rules".into()),
            Ok(Outcome::Repeat) => {
                self.gt("06/07 repeat: nothing new".into());
                return Ok(());
            }
            Err(GroupError::Refused(why)) => {
                self.gt(format!("06/07 refused: {why:?}"));
                return Ok(());
            }
            Err(GroupError::Abort(a)) => {
                self.gt(format!("06/07 aborted the attempt: {a:?}"));
                bail!("group join aborted: {a:?}")
            }
        }
        self.sync_join(key, link);
        if let Some(req) = request {
            self.start_job(key, &at, req, now)?;
        }
        Ok(())
    }

    /// Joiner: send the join request for the group the invitation named. The person has seen the
    /// screen and chosen to ask. Also puts "Waiting to be let in" in the chat list.
    pub(in crate::engine) async fn group_join_send(
        &mut self,
        args: &Value,
        now: u64,
    ) -> Result<Value> {
        let key = args
            .get("attempt")
            .and_then(Value::as_str)
            .ok_or_else(|| anyhow::anyhow!("missing attempt"))?
            .to_owned();
        let at = self
            .attempts
            .get(&key)
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("attempt not found"))?;
        ensure!(at.deadline > now, "the attempt has ended");
        let gj = at
            .group_join
            .clone()
            .filter(|g| !g.inviter)
            .ok_or_else(|| anyhow::anyhow!("not a group join"))?;
        let bound = gj
            .bound
            .clone()
            .ok_or_else(|| anyhow::anyhow!("no invitation has arrived"))?;
        let group = bytes::encode(&bound.0);
        let link = {
            let me = self.local_id()?;
            let map = live_map();
            map.get(&me).and_then(|live| {
                live.links
                    .iter()
                    .find(|(_, l)| l.attempt == key && l.tr.is_some())
                    .map(|(id, _)| *id)
            })
        }
        .ok_or_else(|| anyhow::anyhow!("the link is not up"))?;
        let request = match gj.own_request.clone() {
            Some(r) => r.0,
            None => {
                let made = self.group_join_request(&group, now)?;
                bytes::decode(made["request"].as_str().unwrap_or_default(), 4096)?
            }
        };
        let mut frames = Vec::new();
        let group16: [u8; 16] = bound.0.as_slice().try_into()?;
        self.send_ygj(link, &key, 1, group16, request.clone(), now, &mut frames)
            .await?;
        if let Some(js) = self
            .attempts
            .get_mut(&key)
            .and_then(|a| a.group_join.as_mut())
        {
            js.own_request = Some(Bytes(request));
        }
        // The name chosen for this group before scanning becomes the name announced in it.
        if self.groups.hide_names
            && let Some(name) = self
                .attempts
                .get(&key)
                .and_then(|a| a.group_join.as_ref())
                .and_then(|j| j.display.clone())
        {
            self.set_my_group_name(&group, &name)?;
        }
        self.group_waiting_add(&group, now)?;
        self.gt(format!(
            "join request saved and sent for group {}; \"Waiting to be let in\" added",
            super::h4(&bytes::decode(&group, 16).unwrap_or_default())
        ));
        if let Some(bundle) = &at.remote_bundle
            && let Ok(remote) = PublicBundle::decode(&bundle.0)
            && remote.identity.len() == 33
        {
            let sponsor: [u8; 32] = remote.identity[1..].try_into()?;
            self.group_waiting_sponsor(&group, sponsor);
            self.move_pairing_session(&at.remote_id, &group, &sponsor)?;
        }
        Ok(json!({"frames": frames}))
    }

    /// The sponsor's durable job: publish the proposal strictly before the deadline, with the
    /// authority checked again inside this same transaction, or cancel.
    fn start_job(&mut self, key: &str, at: &Attempt, req: JoinRequest, now: u64) -> Result<()> {
        let group = bytes::encode(&req.group.0);
        let jk = job_key(at, &req.group.0, &req.candidate.0);
        let job = JoinJob {
            group: group.clone(),
            request: Bytes(req.to_bytes()),
            deadline: at.deadline,
        };
        self.groups.jobs.insert(jk.clone(), job);
        let _ = key;
        self.gt(format!(
            "job started: publish {} for candidate {} before the deadline",
            if self.groups.creating.contains_key(&group) {
                "Genesis"
            } else {
                "Propose"
            },
            super::h4(&req.candidate.0)
        ));
        self.run_job(&jk, now)?;
        // Published: the pairing session now belongs to the group (the sponsor-side completion).
        let published = self.groups.evidence.get(&jk).is_some_and(|e| e.published);
        // The in-person route for a member who is already in (profile backup specification
        // 10.5, Q5): no admission is proposed, because the identity is already an active
        // member. The pairing session still becomes the group's session, so the welcome sends
        // the person the log and this phone's key, and they author a `MemberReturn`.
        let already_in = !published
            && !self.groups.creating.contains_key(&group)
            && self.me().is_ok_and(|me| {
                self.groups
                    .state_of(&req.group)
                    .ok()
                    .flatten()
                    .is_some_and(|s| s.is_active(&me) && s.is_active(&req.candidate))
            });
        if published || already_in {
            self.move_pairing_session(&at.remote_id, &group, &req.candidate.0)?;
        }
        if already_in {
            // The signed request they just handed over in person is their new address: what
            // the welcome goes to, until their `MemberReturn` says the same in the log.
            self.groups.pieces.theirs.insert(
                format!("{group}:{}", bytes::hex(&req.candidate.0)),
                crate::pieces::InboxKeys::new(req.fallback_inbox_key),
            );
        }
        Ok(())
    }

    pub(super) fn run_job(&mut self, jk: &str, now: u64) -> Result<()> {
        let Some(job) = self.groups.jobs.get(jk).cloned() else {
            return Ok(());
        };
        let published = if now >= job.deadline {
            self.gt("job cancelled: the deadline passed".into());
            false
        } else {
            match self.publish_proposal(&job, now) {
                Ok(done) => {
                    self.gt(format!(
                        "job {}",
                        if done { "published" } else { "cancelled by the group's rules (not a member, candidate already in, or invalid)" }
                    ));
                    done
                }
                Err(e) => {
                    self.gt(format!("job cancelled: publishing failed: {e}"));
                    false
                }
            }
        };
        self.groups.jobs.remove(jk);
        self.groups.evidence.insert(
            jk.to_owned(),
            JobEvidence {
                published,
                keep_until: job.deadline.saturating_add(EVIDENCE_MS),
            },
        );
        Ok(())
    }

    /// Recheck and publish: this phone is still an active member, the candidate is not already
    /// one, and the group's own rules accept the proposal.
    fn publish_proposal(&mut self, job: &JoinJob, now: u64) -> Result<bool> {
        let _ = now;
        let req = JoinRequest::from_bytes(&job.request.0).map_err(|e| anyhow::anyhow!("{e:?}"))?;
        if self.groups.creating.contains_key(&job.group) {
            // The second founder of a group being made: the request goes into the Genesis.
            let genesis = self.genesis_for(&job.group, req)?;
            let mut log = Log::new(genesis.group);
            let hash = log
                .insert(genesis.clone())
                .map_err(|e| anyhow::anyhow!("{e:?}"))?;
            if log.genesis() != Some(hash) {
                return Ok(false);
            }
            self.gt(format!(
                "genesis {} committed to the log for group {}",
                super::h4(&hash),
                super::h4(&bytes::decode(&job.group, 16).unwrap_or_default())
            ));
            self.groups.push_event(&job.group, genesis.encode());
            self.groups.creating.remove(&job.group);
            return Ok(true);
        }
        let mut log: Log = self.groups.log(&job.group)?;
        let identity = yap_groups::Identity::from_key_pair(self.crypto.identity.pair()?);
        let state = log.state().map_err(|e| anyhow::anyhow!("{e:?}"))?;
        if !state.is_active(&identity.key()) || state.is_active(&req.candidate) {
            return Ok(false);
        }
        let hash = log
            .append(&identity, Body::Propose { request: req })
            .map_err(|e| anyhow::anyhow!("{e:?}"))?;
        if log.is_valid(&hash) != Some(true) {
            return Ok(false);
        }
        let event = log
            .get(&hash)
            .ok_or_else(|| anyhow::anyhow!("event missing"))?
            .encode();
        self.groups.push_event(&job.group, event);
        Ok(true)
    }

    /// Deadline sweep: pending jobs past their deadline cancel; old evidence goes.
    pub(super) fn sweep_jobs(&mut self, now: u64) -> Result<()> {
        let due: Vec<String> = self
            .groups
            .jobs
            .iter()
            .filter(|(_, j)| now >= j.deadline)
            .map(|(k, _)| k.clone())
            .collect();
        for k in due {
            self.run_job(&k, now)?;
        }
        self.groups.evidence.retain(|_, e| now < e.keep_until);
        Ok(())
    }

    /// Cancels the pending job of one attempt (a replacement) at once.
    pub(super) fn cancel_jobs_of(&mut self, key: &str, attempt: &Attempt) {
        let tag = attempt_tag(attempt);
        let keys: Vec<String> = self
            .groups
            .jobs
            .keys()
            .filter(|k| k.ends_with(&tag))
            .cloned()
            .collect();
        for k in keys {
            if let Some(job) = self.groups.jobs.remove(&k) {
                self.groups.evidence.insert(
                    k,
                    JobEvidence {
                        published: false,
                        keep_until: job.deadline.saturating_add(EVIDENCE_MS),
                    },
                );
            }
        }
        let _ = key;
    }

    /// What the host shows for group joins: one entry per attempt that is one.
    pub(in crate::engine) fn group_joins_view(&self) -> Vec<Value> {
        self.attempts
            .iter()
            .filter_map(|(id, a)| {
                let g = a.group_join.as_ref()?;
                let state = if g.inviter {
                    if g.request.is_some() {
                        "request_received"
                    } else {
                        "inviting"
                    }
                } else if g.own_request.is_some() {
                    "request_sent"
                } else if g.bound.is_some() {
                    "invitation_received"
                } else if a.stage >= 4 {
                    "waiting_for_invitation"
                } else {
                    "connecting"
                };
                Some(json!({
                    "attempt": id,
                    "inviter": g.inviter,
                    "state": state,
                    "group": g.bound.as_ref().map(|b| bytes::encode(&b.0)),
                    // The name the other phone sent during the tap (its group name when it hides its
                    // real one): shown to the admin as "the name on their phone", never as proof.
                    "name": a.name,
                    "deadline": a.deadline,
                }))
            })
            .collect()
    }
}

fn group_arg(text: &str) -> Result<yap_groups::GroupId> {
    let raw = bytes::decode(text, 16)?;
    ensure!(raw.len() == 16, "group id must be 16 bytes");
    Ok(yap_groups::GroupId(raw.try_into().unwrap()))
}

fn attempt_tag(a: &Attempt) -> String {
    a.original_hash
        .as_ref()
        .map(|h| bytes::hex(&h.0[..16.min(h.0.len())]))
        .unwrap_or_default()
}

fn job_key(a: &Attempt, group: &[u8; 16], candidate: &[u8; 32]) -> String {
    format!(
        "{}:{}:{}",
        bytes::hex(group),
        bytes::hex(candidate),
        attempt_tag(a)
    )
}

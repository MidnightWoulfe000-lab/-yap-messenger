//! QR v2 pairing over a Noise link (encrypted pairing sections 1-3), engine side.
//!
//! The durable part of an attempt (`Attempt`) lives in the encrypted state snapshot. The live
//! Noise handshake and transport states cannot be saved, so they live in process memory only
//! (`LIVE`, one `Live` per local identity): a restart before Confirmed cancels the attempt, and
//! after Confirmed the saved record lets either phone resume with a fresh handshake.
//!
//! The host feeds frames in and sends the frames that come out: `PAIR_FIND` (7), `PAIR_HANDSHAKE`
//! (17) and `PAIR_DATA` (18). Group join (`PAIR_DATA` 06/07) is stage 7 and not built here.
use super::*;
use crate::{
    noise_link::{self as noise, Qr},
    pair_link::{
        AttemptId, AttemptState, Dispatcher, FIND_VERSION, Find, Link, Msg, Phase, Role, Start,
        accept_starting_week, starting_week,
    },
    pairing::QrV2,
};
use snow::{HandshakeState, TransportState};

mod group_join;
use group_join::JoinState;
use std::sync::{Mutex, OnceLock};

pub const PAIR_FIND: u8 = 7;
pub const PAIR_HANDSHAKE: u8 = 17;
pub const PAIR_DATA: u8 = 18;
const FIND_GAP_MS: u64 = 10_000;

#[derive(Clone, Serialize, Deserialize)]
pub struct Attempt {
    remote_id: String,
    offer_nonce: String,
    initiator: bool,
    psk: Bytes,
    local_qr: Bytes,
    remote_qr: Bytes,
    name: String,
    deadline: u64,
    /// 0 Scanned, 1 Handshake, 2 Exchange, 3 Confirmed, 4 Ready.
    stage: u8,
    original_hash: Option<Bytes>,
    remote_bundle: Option<Bytes>,
    secret: Option<Bytes>,
    week: u64,
    own_confirmation: Option<Bytes>,
    peer_confirmation: Option<Bytes>,
    /// Set when this attempt is a group join (stage 7).
    #[serde(default)]
    group_join: Option<JoinState>,
}

struct LinkRt {
    attempt: String,
    hs: Option<HandshakeState>,
    tr: Option<TransportState>,
    hash: [u8; 32],
    phase: Option<Phase>,
    /// The group join message for this link was sent (06, or 07 again after a resume).
    group_sent: bool,
    /// When this link's handshake was started (an unanswered one may be started again).
    started: u64,
}

#[derive(Default)]
struct Live {
    disp: Dispatcher,
    ids: BTreeMap<String, AttemptId>,
    next: AttemptId,
    links: BTreeMap<u32, LinkRt>,
    last_find: BTreeMap<u32, u64>,
    /// The latest `PAIR_FIND` seen on each link and when: a friend may find us before we scan them.
    seen_finds: BTreeMap<u32, (Vec<u8>, u64)>,
    /// Why frames were dropped, for the host's log (reasons only: no keys, ids or content).
    notes: Vec<&'static str>,
    /// A step by step trace of pairing for the host's log: short hashes only, never keys, names or
    /// full nonces. Drained into every pairing result.
    trace: Vec<String>,
}

fn note(me: &str, why: &'static str) {
    let mut map = live_map();
    let live = map.entry(me.to_owned()).or_default();
    if live.notes.len() < 16 {
        live.notes.push(why);
    }
    if live.trace.len() < 96 {
        live.trace.push(format!("note: {why}"));
    }
}

/// Adds a line to this phone's pairing trace.
pub(super) fn trace(me: &str, line: String) {
    let mut map = live_map();
    let live = map.entry(me.to_owned()).or_default();
    if live.trace.len() < 96 {
        live.trace.push(line);
    }
}

/// The first four bytes as hex.
pub(super) fn h4(b: &[u8]) -> String {
    b.iter().take(4).map(|x| format!("{x:02x}")).collect()
}

/// The first eight characters of an id.
fn s8(id: &str) -> &str {
    &id[..id.len().min(8)]
}

impl State {
    /// Takes the trace lines gathered since the last call.
    pub(super) fn take_trace(&self) -> Vec<String> {
        match self.local_id() {
            Ok(me) => std::mem::take(&mut live_map().entry(me).or_default().trace),
            Err(_) => vec![],
        }
    }
}

/// How long a find seen before our own scan still counts (the friend's code window is ten minutes).
const SEEN_FIND_MS: u64 = 60_000;

static LIVE: OnceLock<Mutex<BTreeMap<String, Live>>> = OnceLock::new();

fn live_map() -> std::sync::MutexGuard<'static, BTreeMap<String, Live>> {
    match LIVE.get_or_init(|| Mutex::new(BTreeMap::new())).lock() {
        Ok(g) => g,
        Err(p) => {
            let mut g = p.into_inner();
            g.clear(); // a panic mid-call: drop every live link; saved attempts resume
            g
        }
    }
}

fn qr_of(raw: &[u8]) -> Result<Qr> {
    let q = QrV2::from_payload(raw)?;
    Ok(Qr {
        identity: q.identity,
        nonce: q.nonce,
        bundle_hash: q.bundle_hash,
        token: q.token,
        pairing_key: q.key,
    })
}

fn out(link: u32, kind: u8, bytes: &[u8]) -> Value {
    json!({"link":link,"kind":kind,"bytes":bytes::encode(bytes)})
}

fn arg_u32(args: &Value, key: &str) -> Result<u32> {
    args.get(key)
        .and_then(Value::as_u64)
        .and_then(|v| u32::try_from(v).ok())
        .ok_or_else(|| anyhow::anyhow!("missing {key}"))
}

impl State {
    /// Drops this identity's live links (what a process restart does). Saved attempts resume
    /// from their saved record; one that was not yet Confirmed is cancelled when next touched.
    pub fn forget_live(&self) {
        if let Ok(me) = self.local_id() {
            live_map().remove(&me);
        }
    }

    /// Scan the other phone's QR: records the attempt (Scanned) and returns the `PAIR_FIND`
    /// body for the links the host has.
    pub(super) async fn scan(
        &mut self,
        qr: &str,
        name: &str,
        join_group: bool,
        group_name: Option<&str>,
        now: u64,
    ) -> Result<Value> {
        ensure!(name.chars().count() <= 80, "contact name is too long");
        let remote = QrV2::parse(qr)?;
        let id = pairing::contact_id(&remote.identity);
        ensure!(id != self.local_id()?, "cannot pair with yourself");
        // A scan made to join or invite to a group between two people who are already contacts
        // runs under its own key and its own hidden record and session, so the contact and its
        // session are never touched, replaced or retired by it.
        let group_scan = join_group
            || self
                .current_offer
                .as_ref()
                .and_then(|n| self.offers.get(n))
                .is_some_and(|o| o.group.is_some());
        let id = if group_scan { format!("{id}-g") } else { id };
        if !group_scan && let Some(existing) = self.contacts.get(&id) {
            ensure!(
                !existing.ready && !existing.phase.starts_with("Pairing expired"),
                "retire the existing session explicitly before re-pairing"
            );
        }
        ensure!(self.contacts.len() < 64, "contact storage is full");
        // A new attempt with the same peer replaces an unfinished earlier one.
        // The code on screen stays: the friend may be scanning it right now.
        if self.attempts.contains_key(&id) {
            self.cancel_attempt_inner(&id, true)?;
        }
        // An earlier group join's hidden record and session, kept only until its deadline, go now.
        if group_scan && self.contacts.get(&id).is_some_and(|c| c.hidden) {
            self.contacts.remove(&id);
            self.crypto.sessions.0.remove(&id);
        }
        // No usable code (it expired, or went with a cancelled attempt): make one rather than refuse.
        if self
            .current_offer
            .as_ref()
            .is_none_or(|n| !self.offers.contains_key(n))
        {
            self.make_offer(now, false).await?;
        }
        let nonce = self
            .current_offer
            .clone()
            .ok_or_else(|| anyhow::anyhow!("pairing offer missing"))?;
        let offer = self
            .offers
            .get(&nonce)
            .ok_or_else(|| anyhow::anyhow!("pairing offer missing"))?;
        ensure!(
            offer.bound.is_none(),
            "this pairing attempt is already reserved; create a fresh code"
        );
        let local = PublicBundle::decode(&offer.public.0)?;
        ensure!(
            local.expires > now,
            "your pairing offer expired; create a fresh code"
        );
        let local_qr = local.qr_v2(offer.key.0.as_slice().try_into()?)?;
        let (lq, rq) = (
            qr_of(&local_qr.payload())?,
            qr_of(&remote_payload(&remote))?,
        );
        let psk = noise::derive_psk(&lq, &rq);
        let initiator = local_qr.identity < remote.identity;
        // The role comes from who showed the group code, recorded at scan time.
        let group_join = if join_group {
            ensure!(offer.group.is_none(), "this code invites people to a group");
            Some(JoinState::new(false, remote.identity, None, group_name)?)
        } else {
            offer
                .group
                .as_deref()
                .map(|g| JoinState::new(true, remote.identity, Some(g), None))
                .transpose()?
        };
        let attempt = Attempt {
            remote_id: id.clone(),
            offer_nonce: nonce.clone(),
            initiator,
            psk: Bytes(psk.to_vec()),
            local_qr: Bytes(local_qr.payload()),
            remote_qr: Bytes(remote_payload(&remote)),
            name: name.trim().to_owned(),
            deadline: local.expires,
            stage: 0,
            original_hash: None,
            remote_bundle: None,
            secret: None,
            week: 0,
            own_confirmation: None,
            peer_confirmation: None,
            group_join,
        };
        self.offers.get_mut(&nonce).unwrap().bound = Some(id.clone());
        self.attempts.insert(id.clone(), attempt);
        self.ensure_live();
        // A find that arrived before this scan is treated as if it arrived now, so the link it came
        // on is bound to this attempt (and an initiator starts its handshake at once).
        trace(
            &self.local_id()?,
            format!(
                "scan: attempt {} role {} local-code {} remote-code {} deadline-in {}s group-join {}",
                s8(&id),
                if initiator { "initiator" } else { "responder" },
                h4(&local_qr.bundle_hash),
                h4(&remote.bundle_hash),
                local.expires.saturating_sub(now) / 1000,
                self.attempts
                    .get(&id)
                    .is_some_and(|a| a.group_join.is_some())
            ),
        );
        let recent: Vec<(u32, Vec<u8>)> = {
            let mut map = live_map();
            let live = map.entry(self.local_id()?).or_default();
            live.seen_finds
                .iter()
                .filter(|(_, (_, t))| now.saturating_sub(*t) < SEEN_FIND_MS)
                .map(|(l, (b, _))| (*l, b.clone()))
                .collect()
        };
        let mut frames = Vec::new();
        trace(
            &self.local_id()?,
            format!("scan: replaying {} earlier find(s)", recent.len()),
        );
        for (link, body) in recent {
            // Our own find goes first on that link, so the friend binds it before our handshake arrives.
            frames.push(out(link, PAIR_FIND, &find_body(&remote.bundle_hash)));
            live_map()
                .entry(self.local_id()?)
                .or_default()
                .last_find
                .insert(link, now);
            self.on_find(link, &body, now, &mut frames)?;
        }
        for f in &frames {
            trace(
                &self.local_id()?,
                format!("frame out: link {} kind {}", f["link"], f["kind"]),
            );
        }
        Ok(
            json!({"attempt":id,"find":bytes::encode(&find_body(&remote.bundle_hash)),"frames":frames,"trace":self.take_trace()}),
        )
    }

    /// Registers saved attempts with the live lookup lists; one that was not yet Confirmed when
    /// the process restarted is cancelled.
    fn ensure_live(&mut self) {
        let me = self.local_id().unwrap_or_default();
        let mut stale = Vec::new();
        {
            let mut map = live_map();
            let live = map.entry(me).or_default();
            // Forget live state of attempts that no longer exist.
            let gone: Vec<String> = live
                .ids
                .keys()
                .filter(|k| !self.attempts.contains_key(*k))
                .cloned()
                .collect();
            for k in gone {
                if let Some(id) = live.ids.remove(&k) {
                    live.disp.expire(id);
                }
                live.links.retain(|_, l| l.attempt != k);
            }
            for (key, a) in &self.attempts {
                if live.ids.contains_key(key) {
                    continue;
                }
                let local: [u8; 32] = match QrV2::from_payload(&a.local_qr.0) {
                    Ok(q) => q.bundle_hash,
                    Err(_) => continue,
                };
                // Not Confirmed and not registered by `scan`: the process restarted mid-exchange.
                if a.stage > 0 && a.stage < 3 {
                    stale.push(key.clone());
                    continue;
                }
                live.next += 1;
                let id = live.next;
                live.ids.insert(key.clone(), id);
                live.disp.show_qr(id, local);
                if a.stage >= 3 {
                    live.disp.confirm_shown();
                    live.disp.set_state(
                        id,
                        if a.stage == 4 {
                            AttemptState::Ready
                        } else {
                            AttemptState::Confirmed
                        },
                    );
                }
            }
        }
        for k in stale {
            let _ = self.cancel_attempt(&k);
        }
    }

    /// Deletes an attempt, its reserved pre-keys and any "finishing" contact (cancel).
    fn cancel_attempt(&mut self, id: &str) -> Result<()> {
        self.cancel_attempt_inner(id, false)
    }

    /// `keep_offer`: the attempt is being replaced by a new one, so the code on screen stays and
    /// is only freed (when the attempt had no contact that needs retiring).
    fn cancel_attempt_inner(&mut self, id: &str, keep_offer: bool) -> Result<()> {
        let Some(a) = self.attempts.remove(id) else {
            return Ok(());
        };
        if let Ok(me) = self.local_id() {
            trace(
                &me,
                format!(
                    "attempt {} cancelled at stage {} (keep code on screen: {keep_offer})",
                    s8(id),
                    a.stage
                ),
            );
        }
        let finishing = self.contacts.get(id).is_some_and(|c| !c.ready || c.hidden);
        self.cancel_jobs_of(id, &a);
        if finishing {
            self.retire(id)?;
        } else if keep_offer {
            if let Some(offer) = self.offers.get_mut(&a.offer_nonce) {
                offer.bound = None;
            }
        } else if let Some(offer) = self.offers.remove(&a.offer_nonce) {
            pairing::retire_offer_keys(&mut self.crypto, &offer.public.0)?;
            if self.current_offer.as_ref() == Some(&a.offer_nonce) {
                self.current_offer = None;
            }
        }
        if let Ok(me) = self.local_id()
            && let Some(live) = live_map().get_mut(&me)
        {
            if let Some(aid) = live.ids.remove(id) {
                live.disp.expire(aid);
            }
            live.links.retain(|_, l| l.attempt != id);
        }
        Ok(())
    }

    pub(super) fn prune_attempts(&mut self, now: u64) -> Result<()> {
        self.sweep_jobs(now)?;
        let due: Vec<String> = self
            .attempts
            .iter()
            .filter(|(_, a)| a.deadline <= now)
            .map(|(k, _)| k.clone())
            .collect();
        for id in due {
            // At the deadline every saved value is erased, whatever the state.
            let ready = self.contacts.get(&id).is_some_and(|c| c.ready);
            if ready {
                let hidden = self.contacts.get(&id).is_some_and(|c| c.hidden);
                if hidden {
                    // The session is not moved into the group yet (needs group keys); the
                    // record and its session go with the attempt.
                    self.retire(&id)?;
                }
                if let Some(a) = self.attempts.get(&id).cloned() {
                    self.cancel_jobs_of(&id, &a);
                }
                self.attempts.remove(&id);
                if let Ok(me) = self.local_id()
                    && let Some(live) = live_map().get_mut(&me)
                {
                    if let Some(aid) = live.ids.remove(&id) {
                        live.disp.expire(aid);
                    }
                    live.links.retain(|_, l| l.attempt != id);
                }
            } else {
                self.cancel_attempt(&id)?;
            }
        }
        Ok(())
    }

    /// The `PAIR_FIND`s due now: each link at most once per 10 seconds, for attempts that are
    /// Scanned or resuming.
    pub(super) fn pair_tick(&mut self, args: &Value, now: u64) -> Result<Value> {
        self.take_profile(args);
        self.ensure_live();
        let links: Vec<u32> = args
            .get("links")
            .and_then(Value::as_array)
            .map(|v| {
                v.iter()
                    .filter_map(|x| x.as_u64().map(|n| n as u32))
                    .collect()
            })
            .unwrap_or_default();
        let me = self.local_id()?;
        let mut map = live_map();
        let live = map.entry(me).or_default();
        let mut frames = Vec::new();
        for link in links.into_iter().take(64) {
            if live
                .last_find
                .get(&link)
                .is_some_and(|t| now < t.saturating_add(FIND_GAP_MS))
            {
                continue;
            }
            if live.trace.len() < 96 {
                live.trace.push(format!("tick: link {link} is due a find"));
            }
            let mut sent = false;
            for a in self.attempts.values() {
                if (matches!(a.stage, 0 | 3)
                    || a.stage == 4 && a.group_join.as_ref().is_some_and(JoinState::pending))
                    && let Ok(q) = QrV2::from_payload(&a.remote_qr.0)
                {
                    frames.push(out(link, PAIR_FIND, &find_body(&q.bundle_hash)));
                    sent = true;
                }
            }
            if sent {
                live.last_find.insert(link, now);
            } else if live.trace.len() < 96 {
                live.trace.push(format!(
                    "tick: link {link} nothing to find for (no attempt waiting)"
                ));
            }
        }
        for f in &frames {
            live.trace
                .push(format!("frame out: link {} kind {}", f["link"], f["kind"]));
        }
        let trace = std::mem::take(&mut live.trace);
        Ok(json!({"frames":frames,"trace":trace}))
    }

    /// A link went away: a link that never reached Confirmed cancels its attempt.
    pub(super) fn link_lost(&mut self, args: &Value, _now: u64) -> Result<Value> {
        let link = arg_u32(args, "link")?;
        let me = self.local_id()?;
        let attempt = {
            let mut map = live_map();
            let live = map.entry(me).or_default();
            live.last_find.remove(&link);
            live.seen_finds.remove(&link);
            live.disp.unbind_link(link);
            live.links.remove(&link).map(|l| l.attempt)
        };
        trace(
            &self.local_id()?,
            format!(
                "link {link} lost; attempt on it: {}",
                attempt.as_deref().map(s8).unwrap_or("none")
            ),
        );
        if let Some(id) = attempt
            && self.attempts.get(&id).is_some_and(|a| a.stage < 3)
        {
            self.cancel_attempt(&id)?;
            return Ok(json!({"cancelled":id,"trace":self.take_trace()}));
        }
        Ok(json!({"trace":self.take_trace()}))
    }

    /// One frame received on `link`. Returns the frames to send.
    pub(super) async fn link_frame(&mut self, args: &Value, now: u64) -> Result<Value> {
        self.take_profile(args);
        let link = arg_u32(args, "link")?;
        let kind = arg_u32(args, "kind")? as u8;
        let raw = bytes::decode(
            args.get("bytes")
                .and_then(Value::as_str)
                .ok_or_else(|| anyhow::anyhow!("missing bytes"))?,
            65_536,
        )?;
        self.ensure_live();
        trace(
            &self.local_id()?,
            format!("frame in: link {link} kind {kind} len {}", raw.len()),
        );
        let mut frames = Vec::new();
        match kind {
            PAIR_FIND => self.on_find(link, &raw, now, &mut frames)?,
            PAIR_HANDSHAKE => self.on_handshake(link, &raw, now, &mut frames)?,
            PAIR_DATA => self.on_data(link, &raw, now, &mut frames).await?,
            _ => {}
        }
        self.group_pump(link, now, &mut frames).await?;
        let notes: Vec<&'static str> = {
            let mut map = live_map();
            let me = self.local_id()?;
            std::mem::take(&mut map.entry(me).or_default().notes)
        };
        for f in &frames {
            trace(
                &self.local_id()?,
                format!("frame out: link {} kind {}", f["link"], f["kind"]),
            );
        }
        Ok(json!({"frames":frames,"notes":notes,"trace":self.take_trace()}))
    }

    fn attempt_for(&self, live: &Live, aid: AttemptId) -> Option<String> {
        live.ids
            .iter()
            .find(|(_, v)| **v == aid)
            .map(|(k, _)| k.clone())
    }

    fn on_find(&mut self, link: u32, body: &[u8], now: u64, frames: &mut Vec<Value>) -> Result<()> {
        let me = self.local_id()?;
        if body.len() == 33 {
            live_map()
                .entry(me.clone())
                .or_default()
                .seen_finds
                .insert(link, (body.to_vec(), now));
        }
        // A `PAIR_FIND` for the code on screen means someone scanned it: keep that code.
        if body.len() == 33
            && body[0] == FIND_VERSION
            && let Some(nonce) = self.current_offer.clone()
            && let Some(offer) = self.offers.get_mut(&nonce)
            && let Ok(b) = PublicBundle::decode(&offer.public.0)
            && let Ok(q) = b.qr_v2(offer.key.0.as_slice().try_into()?)
            && q.bundle_hash[..] == body[1..]
        {
            offer.handed = true;
        }
        let key = {
            let mut map = live_map();
            let live = map.entry(me.clone()).or_default();
            let found = live.disp.on_find(link, body);
            if live.trace.len() < 96 && !matches!(found, Find::NoMatch) {
                live.trace.push(format!(
                    "find: link {link} code {} -> {}",
                    h4(body.get(1..).unwrap_or(&[])),
                    match found {
                        Find::Bound(_) => "bound to an attempt of ours",
                        Find::AlreadyBound(_) => "link already bound to it",
                        Find::NoMatch => "no code or scan of ours matches",
                        Find::Refused => "refused",
                        _ => "ignored",
                    }
                ));
            }
            let (Find::Bound(aid) | Find::AlreadyBound(aid)) = found else {
                if live.notes.len() < 16 && !matches!(found, Find::NoMatch) {
                    live.notes.push(match found {
                        Find::NoMatch => "find: no match for a code or scan of ours",
                        Find::Refused => {
                            "find: refused (link already bound elsewhere, or too many links)"
                        }
                        _ => "find: ignored (wrong length or version)",
                    });
                }
                return Ok(());
            };
            let Some(key) = self.attempt_for(live, aid) else {
                return Ok(());
            };
            if live.notes.len() < 16 {
                live.notes.push("find: matched an attempt of ours");
            }
            key
        };
        let a = self.attempts.get(&key).cloned().unwrap();
        // The initiator starts the handshake on a bound link; the responder waits for it.
        if !a.initiator || a.deadline <= now {
            note(
                &me,
                if a.deadline <= now {
                    "find matched but the attempt is past its deadline"
                } else {
                    "find matched; we are the responder and wait for their handshake"
                },
            );
            return Ok(());
        }
        let (lq, rq) = (qr_of(&a.local_qr.0)?, qr_of(&a.remote_qr.0)?);
        let psk: [u8; 32] = a.psk.0.as_slice().try_into()?;
        let (prologue, resume) = match a.stage {
            // Stage 1 is a handshake that was started and has not finished: a new find starts it again.
            0 | 1 => (noise::original_prologue(&lq, &rq), false),
            3 | 4 if a.stage == 3 || a.group_join.as_ref().is_some_and(JoinState::pending) => {
                let h = a
                    .original_hash
                    .as_ref()
                    .ok_or_else(|| anyhow::anyhow!("missing original hash"))?;
                (noise::resume_prologue(&lq, &rq, &h.0), true)
            }
            _ => return Ok(()),
        };
        let mut hs = noise::build(true, &psk, &prologue);
        let mut buf = [0u8; noise::MAX_NOISE_MESSAGE];
        let n = hs.write_message(&[], &mut buf)?;
        let mut map = live_map();
        let live = map.entry(self.local_id()?).or_default();
        if let Some(old) = live.links.get(&link) {
            // A handshake with no answer for a full start gap may be started again on a new find.
            let unanswered = old.hs.is_some()
                && old.tr.is_none()
                && now >= old.started.saturating_add(FIND_GAP_MS);
            if !unanswered {
                return Ok(());
            }
            live.links.remove(&link);
        }
        live.links.insert(
            link,
            LinkRt {
                attempt: key.clone(),
                hs: Some(hs),
                tr: None,
                hash: [0; 32],
                phase: None,
                group_sent: false,
                started: now,
            },
        );
        let _ = resume;
        if !resume && let Some(a) = self.attempts.get_mut(&key) {
            a.stage = 1;
        }
        live.trace.push(format!(
            "handshake: link {link} we start it as initiator for {} ({})",
            s8(&key),
            if resume { "resume" } else { "original" }
        ));
        frames.push(out(link, PAIR_HANDSHAKE, &buf[..n]));
        Ok(())
    }

    fn on_handshake(
        &mut self,
        link: u32,
        msg: &[u8],
        now: u64,
        frames: &mut Vec<Value>,
    ) -> Result<()> {
        let me = self.local_id()?;
        if msg.len() != noise::HANDSHAKE_MESSAGE_LEN {
            note(&me, "handshake: wrong length, dropped");
            return Ok(()); // dropped before any cryptographic work
        }
        // Initiator waiting for message 2 on this link.
        let waiting = {
            let mut map = live_map();
            let live = map.entry(me.clone()).or_default();
            live.links
                .get(&link)
                .is_some_and(|l| l.hs.is_some() && l.tr.is_none())
        };
        if waiting {
            return self.finish_initiator(link, msg, now, frames);
        }
        let (key, resume) = {
            let mut map = live_map();
            let live = map.entry(me.clone()).or_default();
            match live.disp.on_handshake(link, msg, now) {
                Start::Original(aid) => (self.attempt_for(live, aid), false),
                Start::Resume(aid) => (self.attempt_for(live, aid), true),
                other => {
                    let why = match other {
                        Start::DropUnbound => {
                            "handshake: dropped, no find has bound this link to an attempt"
                        }
                        Start::DropRate => "handshake: dropped, one start per link per 10 s",
                        _ => "handshake: dropped, attempt not in a state to start",
                    };
                    if live.notes.len() < 16 {
                        live.notes.push(why);
                    }
                    live.trace.push(format!("link {link}: {why}"));
                    return Ok(());
                }
            }
        };
        let Some(key) = key else { return Ok(()) };
        let a = self.attempts.get(&key).cloned().unwrap();
        if a.initiator || a.deadline <= now {
            note(
                &me,
                "handshake: dropped, we are the initiator (or past the deadline)",
            );
            return Ok(()); // only the responder reads message 1
        }
        let (lq, rq) = (qr_of(&a.local_qr.0)?, qr_of(&a.remote_qr.0)?);
        let psk: [u8; 32] = a.psk.0.as_slice().try_into()?;
        let prologue = if resume {
            let Some(h) = a.original_hash.as_ref() else {
                return Ok(());
            };
            noise::resume_prologue(&lq, &rq, &h.0)
        } else {
            noise::original_prologue(&lq, &rq)
        };
        let mut hs = noise::build(false, &psk, &prologue);
        let mut scratch = [0u8; noise::MAX_NOISE_MESSAGE];
        if hs.read_message(msg, &mut scratch).is_err() {
            note(
                &me,
                "handshake: message did not open (wrong code pair or prologue)",
            );
            return Ok(()); // a wrong psk or prologue fails silently
        }
        let mut buf = [0u8; noise::MAX_NOISE_MESSAGE];
        let n = hs.write_message(&[], &mut buf)?;
        let hash: [u8; 32] = hs.get_handshake_hash().try_into()?;
        let tr = hs.into_transport_mode()?;
        frames.push(out(link, PAIR_HANDSHAKE, &buf[..n]));
        self.link_up(link, &key, tr, hash, resume, now, frames)
    }

    fn finish_initiator(
        &mut self,
        link: u32,
        msg: &[u8],
        now: u64,
        frames: &mut Vec<Value>,
    ) -> Result<()> {
        let me = self.local_id()?;
        let (hs, key) = {
            let mut map = live_map();
            let live = map.entry(me).or_default();
            let l = live.links.get_mut(&link).unwrap();
            (l.hs.take(), l.attempt.clone())
        };
        let Some(mut hs) = hs else { return Ok(()) };
        let mut scratch = [0u8; noise::MAX_NOISE_MESSAGE];
        if hs.read_message(msg, &mut scratch).is_err() || !hs.is_handshake_finished() {
            // A failed message 2 leaves the handshake unfinished: drop the link's state.
            live_map()
                .entry(self.local_id()?)
                .or_default()
                .links
                .remove(&link);
            return Ok(());
        }
        let hash: [u8; 32] = hs.get_handshake_hash().try_into()?;
        let tr = hs.into_transport_mode()?;
        let resume = self.attempts.get(&key).is_some_and(|a| a.stage >= 3);
        self.link_up(link, &key, tr, hash, resume, now, frames)
    }

    /// The handshake finished on `link`: the first transport messages go out.
    #[allow(clippy::too_many_arguments)]
    fn link_up(
        &mut self,
        link: u32,
        key: &str,
        tr: TransportState,
        hash: [u8; 32],
        resume: bool,
        _now: u64,
        frames: &mut Vec<Value>,
    ) -> Result<()> {
        let a = self.attempts.get(key).cloned().unwrap();
        let role = if a.initiator {
            Role::Initiator
        } else {
            Role::Responder
        };
        let phase = if resume {
            let peer = a
                .peer_confirmation
                .as_ref()
                .ok_or_else(|| anyhow::anyhow!("missing peer confirmation"))?;
            let m = Msg::decode(&[&[0x03u8][..], &peer.0[..]].concat())
                .map_err(|_| anyhow::anyhow!("corrupt saved confirmation"))?;
            Phase::resumed(role, &m)
        } else {
            Phase::new(role, Link::Original)
        };
        let phase = match &a.group_join {
            Some(js) => {
                let p = phase.with_group_join(js.to_phase()?);
                if resume && a.stage == 4 {
                    p.with_bootstrap_done()
                } else {
                    p
                }
            }
            None => phase,
        };
        let me = self.local_id()?;
        note(&me, "handshake: finished, link is up");
        {
            let mut map = live_map();
            let live = map.entry(me).or_default();
            live.links.insert(
                link,
                LinkRt {
                    attempt: key.to_owned(),
                    hs: None,
                    tr: Some(tr),
                    hash,
                    phase: Some(phase),
                    group_sent: false,
                    started: 0,
                },
            );
            if resume && let Some(&aid) = live.ids.get(key) {
                live.disp.resume_finished(aid, link);
            }
        }
        trace(
            &self.local_id()?,
            format!(
                "link up: link {link} attempt {} role {} {}",
                s8(key),
                if a.initiator {
                    "initiator"
                } else {
                    "responder"
                },
                if resume { "resume" } else { "original" }
            ),
        );
        if !resume {
            let attempt = {
                let a = self.attempts.get_mut(key).unwrap();
                a.stage = 2;
                a.original_hash = Some(Bytes(hash.to_vec()));
                a.clone()
            };
            // 01: our bundle and display name, first thing on the channel.
            let name = truncate_name(&self.pairing_name(&attempt));
            let offer = self
                .offers
                .get(&attempt.offer_nonce)
                .ok_or_else(|| anyhow::anyhow!("pairing offer missing"))?;
            let m = Msg::Bundle {
                bundle: offer.public.0.clone(),
                name,
            };
            self.send_msg(link, &m, frames)?;
        } else {
            // Resume: send whatever bootstrap step is missing, from the exact cached bytes.
            if a.initiator
                && a.stage == 3
                && let Some(c) = self.contacts.get(key)
                && let Some(b) = c.bootstrap.clone()
            {
                self.send_msg(link, &Msg::Bootstrap(b.0), frames)?;
            }
        }
        Ok(())
    }

    fn profile_name(&self) -> String {
        self.profile.clone()
    }

    /// The name sent in `PAIR_DATA` `01`. For a group join while real names are hidden it is the
    /// name chosen for that group (or nothing), never the real name: whoever lets this phone in
    /// then does not learn it through the link (group mechanics 2c).
    fn pairing_name(&self, attempt: &Attempt) -> String {
        match &attempt.group_join {
            Some(js) if self.groups.hide_names => {
                js.chosen_name(&self.groups.my_names).unwrap_or_default()
            }
            _ => self.profile_name(),
        }
    }

    /// A friend told us their name has changed. It is cleaned like a pairing name, an empty name
    /// changes nothing, and a contact that is not ready (or not there) is left alone. Contacts
    /// cannot be renamed locally yet; when they can, a local nickname must win over this.
    pub(super) fn set_contact_name(&mut self, id: &str, name: &str) {
        let cleaned: String = name.chars().filter(|c| !c.is_control()).collect();
        let name = truncate_name(cleaned.trim());
        if name.is_empty() {
            return;
        }
        if let Some(c) = self.contacts.get_mut(id)
            && c.ready
            && !c.hidden
        {
            c.name = name;
        }
    }

    fn take_profile(&mut self, args: &Value) {
        if let Some(n) = args.get("my_name").and_then(Value::as_str) {
            self.profile =
                truncate_name(&n.chars().filter(|c| !c.is_control()).collect::<String>());
        }
    }

    fn send_msg(&mut self, link: u32, m: &Msg, frames: &mut Vec<Value>) -> Result<()> {
        let plain = m
            .encode()
            .map_err(|_| anyhow::anyhow!("pairing message cannot be encoded"))?;
        let me = self.local_id()?;
        let mut map = live_map();
        let live = map.entry(me).or_default();
        let l = live
            .links
            .get_mut(&link)
            .ok_or_else(|| anyhow::anyhow!("link is not up"))?;
        l.phase
            .as_mut()
            .ok_or_else(|| anyhow::anyhow!("no phase"))?
            .sent(m)
            .map_err(|e| anyhow::anyhow!("pairing phase refused a send: {e:?}"))?;
        let tr =
            l.tr.as_mut()
                .ok_or_else(|| anyhow::anyhow!("link is not up"))?;
        let mut buf = vec![0u8; plain.len() + 16];
        let n = tr.write_message(&plain, &mut buf)?;
        frames.push(out(link, PAIR_DATA, &buf[..n]));
        Ok(())
    }

    async fn on_data(
        &mut self,
        link: u32,
        raw: &[u8],
        now: u64,
        frames: &mut Vec<Value>,
    ) -> Result<()> {
        let me = self.local_id()?;
        let (key, hash, plain) = {
            let mut map = live_map();
            let live = map.entry(me).or_default();
            let Some(l) = live.links.get_mut(&link) else {
                live.trace
                    .push(format!("data: link {link} has no handshake, dropped"));
                return Ok(());
            };
            let Some(tr) = l.tr.as_mut() else {
                live.trace
                    .push(format!("data: link {link} handshake not finished, dropped"));
                return Ok(());
            };
            let mut buf = vec![0u8; raw.len()];
            let Ok(n) = tr.read_message(raw, &mut buf) else {
                live.trace.push(format!(
                    "data: link {link} message did not decrypt, dropped"
                ));
                return Ok(()); // a refused read does not advance the counter
            };
            buf.truncate(n);
            (l.attempt.clone(), l.hash, buf)
        };
        let Ok(msg) = Msg::decode(&plain) else {
            trace(
                &self.local_id()?,
                format!("data: link {link} message could not be read; aborting"),
            );
            return self.abort_link(link, &key);
        };
        trace(
            &self.local_id()?,
            format!(
                "data: link {link} message type {:#04x} ({} bytes)",
                plain.first().copied().unwrap_or(0),
                plain.len()
            ),
        );
        if matches!(msg, Msg::Invitation(_) | Msg::JoinRequest(_)) {
            return match self.on_group_msg(link, &key, msg, now).await {
                Ok(()) => Ok(()),
                Err(_) => self.abort_link(link, &key),
            };
        }
        let verdict = {
            let mut map = live_map();
            let live = map.entry(self.local_id()?).or_default();
            let l = live.links.get_mut(&link).unwrap();
            l.phase.as_mut().unwrap().receive(&msg)
        };
        let outcome = match verdict {
            Ok(o) => o,
            Err(e) => {
                trace(
                    &self.local_id()?,
                    format!("data: phase table refused the message ({e:?}); aborting"),
                );
                return self.abort_link(link, &key);
            }
        };
        let repeat = outcome == crate::pair_link::Outcome::Repeat;
        match self
            .handle_msg(link, &key, hash, msg, repeat, now, frames)
            .await
        {
            Ok(()) => Ok(()),
            Err(e) => {
                trace(
                    &self.local_id()?,
                    format!("data: handling the message failed ({e}); aborting"),
                );
                self.abort_link(link, &key)
            }
        }
    }

    /// Any abort cancels an attempt that is not yet Confirmed, and drops the link otherwise.
    fn abort_link(&mut self, link: u32, key: &str) -> Result<()> {
        trace(
            &self.local_id()?,
            format!(
                "abort: link {link} attempt {} (cancelled unless confirmed)",
                s8(key)
            ),
        );
        live_map()
            .entry(self.local_id()?)
            .or_default()
            .links
            .remove(&link);
        if self.attempts.get(key).is_some_and(|a| a.stage < 3) {
            self.cancel_attempt(key)?;
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    async fn handle_msg(
        &mut self,
        link: u32,
        key: &str,
        hash: [u8; 32],
        msg: Msg,
        repeat: bool,
        now: u64,
        frames: &mut Vec<Value>,
    ) -> Result<()> {
        let a = self.attempts.get(key).cloned().unwrap();
        let rq = QrV2::from_payload(&a.remote_qr.0)?;
        match msg {
            Msg::Bundle { bundle, name } => {
                // Must match the bundle hash in the QR we scanned, and be the scanned identity.
                ensure!(
                    pairing::commitment(&bundle) == rq.bundle_hash,
                    "bundle does not match the scanned QR"
                );
                let remote = PublicBundle::decode(&bundle)?;
                ensure!(remote.identity == rq.identity, "bundle identity mismatch");
                ensure!(
                    remote.created <= now.saturating_add(300_000) && remote.expires > now,
                    "pairing offer expired or clock differs"
                );
                remote.validate()?;
                {
                    let at = self.attempts.get_mut(key).unwrap();
                    at.remote_bundle = Some(Bytes(bundle));
                    if at.name.is_empty() {
                        at.name = name.trim().to_owned();
                    }
                }
                if a.initiator {
                    let mut secret = [0u8; 32];
                    rand::Rng::fill(&mut OsRng.unwrap_err(), &mut secret);
                    let week = starting_week(now);
                    {
                        let at = self.attempts.get_mut(key).unwrap();
                        at.secret = Some(Bytes(secret.to_vec()));
                        at.week = week;
                    }
                    self.send_msg(link, &Msg::Secret { secret, week }, frames)?;
                    self.send_confirmation(link, key, hash, frames)?;
                }
            }
            Msg::Secret { secret, week } => {
                let own = accept_starting_week(now, week)
                    .map_err(|_| anyhow::anyhow!("Check your clock"))?;
                let _ = own;
                {
                    let at = self.attempts.get_mut(key).unwrap();
                    at.secret = Some(Bytes(secret.to_vec()));
                    at.week = week;
                }
                self.send_confirmation(link, key, hash, frames)?;
            }
            Msg::Confirm {
                identity,
                signature,
            } => {
                if repeat {
                    return Ok(());
                }
                let at = self.attempts.get(key).cloned().unwrap();
                let local = &self.offers[&at.offer_nonce].public.0.clone();
                let remote = at
                    .remote_bundle
                    .clone()
                    .ok_or_else(|| anyhow::anyhow!("confirmation before the bundle"))?;
                let secret: [u8; 32] = at
                    .secret
                    .as_ref()
                    .ok_or_else(|| anyhow::anyhow!("confirmation before the pair secret"))?
                    .0
                    .as_slice()
                    .try_into()?;
                let mut record = b"YPC1".to_vec();
                record.extend_from_slice(&identity);
                record.extend_from_slice(&signature);
                pairing::verify_confirmation_v2(
                    &record, local, &remote.0, &hash, at.week, &secret,
                )?;
                self.attempts.get_mut(key).unwrap().peer_confirmation = Some(Bytes(record));
                self.try_confirmed(link, key, now, frames).await?;
            }
            Msg::Bootstrap(b) => {
                // Responder: today's kind 03, now inside the channel.
                self.receive(&b, now).await?;
                let reply = self
                    .contacts
                    .get(key)
                    .and_then(|c| c.bootstrap.clone())
                    .ok_or_else(|| anyhow::anyhow!("no bootstrap reply"))?;
                if !repeat {
                    self.mark_stage(key, 4);
                }
                self.send_msg(link, &Msg::BootstrapReply(reply.0), frames)?;
            }
            Msg::BootstrapReply(b) => {
                if !repeat {
                    self.receive(&b, now).await?;
                    self.mark_stage(key, 4);
                }
            }
            // 06/07 need the group engine (decrypted by the pairwise session first); the phase
            // table already refuses them in `receive`, so they never reach this match.
            Msg::Invitation(_) | Msg::JoinRequest(_) => {
                anyhow::bail!("group join messages are handled by the group join steps")
            }
        }
        Ok(())
    }

    fn mark_stage(&mut self, key: &str, stage: u8) {
        let me = self.local_id().ok();
        if let Some(a) = self.attempts.get_mut(key) {
            if let Some(me) = &me {
                trace(
                    me,
                    format!("attempt {} stage {} -> {stage}", s8(key), a.stage),
                );
            }
            a.stage = stage;
        }
        if let Ok(me) = self.local_id()
            && let Some(live) = live_map().get_mut(&me)
            && let Some(&aid) = live.ids.get(key)
            && stage == 4
        {
            live.disp.set_state(aid, AttemptState::Ready);
        }
    }

    fn send_confirmation(
        &mut self,
        link: u32,
        key: &str,
        hash: [u8; 32],
        frames: &mut Vec<Value>,
    ) -> Result<()> {
        let at = self.attempts.get(key).cloned().unwrap();
        let local = self.offers[&at.offer_nonce].public.0.clone();
        let remote = at.remote_bundle.clone().unwrap();
        let secret: [u8; 32] = at.secret.as_ref().unwrap().0.as_slice().try_into()?;
        let record =
            pairing::confirmation_v2(&self.crypto, &local, &remote.0, &hash, at.week, &secret)?;
        self.attempts.get_mut(key).unwrap().own_confirmation = Some(Bytes(record.clone()));
        let m = Msg::decode(&[&[0x03u8][..], &record[..]].concat())
            .map_err(|_| anyhow::anyhow!("confirmation record"))?;
        self.send_msg(link, &m, frames)
    }

    /// Both confirmations are valid: the contact is saved as "finishing" and, for the
    /// initiator, the bootstrap message is made and sent as `04`.
    async fn try_confirmed(
        &mut self,
        link: u32,
        key: &str,
        now: u64,
        frames: &mut Vec<Value>,
    ) -> Result<()> {
        let at = self.attempts.get(key).cloned().unwrap();
        let (Some(own), Some(peer)) = (at.own_confirmation.clone(), at.peer_confirmation.clone())
        else {
            return Ok(());
        };
        {
            let mut map = live_map();
            let live = map.entry(self.local_id()?).or_default();
            live.links
                .get_mut(&link)
                .unwrap()
                .phase
                .as_mut()
                .unwrap()
                .mark_confirmed()
                .map_err(|e| anyhow::anyhow!("not confirmed: {e:?}"))?;
            if let Some(&aid) = live.ids.get(key) {
                live.disp.confirm_shown();
                live.disp.set_state(aid, AttemptState::Confirmed);
            }
        }
        let offer = self.offers[&at.offer_nonce].clone();
        let remote = at.remote_bundle.clone().unwrap();
        let remote_bundle = PublicBundle::decode(&remote.0)?;
        let id = key.to_owned();
        let name = if at.name.is_empty() {
            format!("Contact {}", &id[..8])
        } else {
            at.name.clone()
        };
        if at.group_join.is_none() {
            // Pairing in person again replaces a friend restored from a backup (spec 8, row 19).
            self.backup_scanned(&id);
        }
        self.contacts.insert(
            id.clone(),
            Contact {
                hidden: at.group_join.is_some(),
                name,
                local: offer.public.clone(),
                remote: remote.clone(),
                confirmation: own,
                remote_confirmation: Some(peer),
                ready: false,
                phase: "Establishing encrypted session".into(),
                setup_id: None,
                created: now,
                pair_secret: at.secret.clone().unwrap(),
                week: at.week,
                bootstrap: None,
                through: None,
                deadline: None,
                secrets: BTreeMap::new(),
            },
        );
        self.crypto.identity.pin(
            &pairing::address(&id),
            &IdentityKey::decode(&remote_bundle.identity)?,
        )?;
        self.mark_stage(key, 3);
        if at.initiator {
            let contact = self.contacts.get(&id).cloned().unwrap();
            process_prekey_bundle(
                &pairing::address(&id),
                &pairing::address(&self.local_id()?),
                &mut self.crypto.sessions,
                &mut self.crypto.identity,
                &remote_bundle.prekey_bundle()?,
                UNIX_EPOCH + Duration::from_millis(now),
                &mut OsRng.unwrap_err(),
            )
            .await?;
            let envelope = self.encrypt(&id, &contact, 3, &[], now).await?;
            let setup = envelope.header().id;
            self.queue(&id, envelope, 3, now)?;
            self.contacts.get_mut(&id).unwrap().setup_id = Some(setup);
            let bootstrap = self.contacts[&id].bootstrap.clone().unwrap();
            self.send_msg(link, &Msg::Bootstrap(bootstrap.0), frames)?;
        }
        Ok(())
    }
}

fn remote_payload(q: &QrV2) -> Vec<u8> {
    q.payload()
}

fn find_body(commitment: &[u8; 32]) -> Vec<u8> {
    let mut v = vec![FIND_VERSION];
    v.extend_from_slice(commitment);
    v
}

fn truncate_name(name: &str) -> String {
    name.chars().take(32).collect()
}

//! Friends flares, the engine side (flare engine specification, section 4): the policy flag, the
//! record of every flare manifest acknowledged, the class index that tells a flare's piece from an
//! ordinary one, the receipts' route, and the fan-out jobs that send one flare to many friends.
//!
//! The engine never touches files. It tells the vault what to delete (`flare_delete`), what to
//! hide (`flare_hide`) and what to show again (`flare_shown`) in the result of each call, and the
//! vault tells it what became of each manifest (`flare_outcome`).
use super::*;
use std::collections::{BTreeMap, BTreeSet};
use yap_core::attachment::{PIECE_MAX_BYTES, check_flare_manifest};

/// The `YEP1` kind of a friends flare's manifest.
pub const FLARE_KIND: u8 = 9;
/// A flare lasts 24 hours from the moment it was posted.
pub(super) const LIFE_MS: u64 = 86_400_000;
/// A poster's clock may be this far ahead of ours.
const SKEW_MS: u64 = 300_000;
/// Outgoing data rows that friends flares may hold (half of the 448 data rows).
pub(super) const ROW_ALLOWANCE: usize = 224;
/// Receipt rows that flare and unclassified-piece receipts may hold (half of the 64 control rows).
pub(super) const CONTROL_SHARE: usize = 32;
/// Acceptance records of class 1 and class 2 together (half of the 4,096).
const BUDGET: usize = 2_048;
const UNCLASSIFIED: usize = 1_024;
const UNCLASSIFIED_PER_CONTACT: usize = 128;
const HELD_PER_FRIEND: usize = 8;
const HELD_TOTAL: usize = 64;
const MAX_JOBS: usize = 4;
/// A friend who has not acknowledged this long after the first attempt is given up on.
const CONFIRM_MS: u64 = 600_000;
/// A friend not started this long after the post is never sent.
const NOT_STARTED_MS: u64 = 7_200_000;
/// One friends flare a minute.
const POST_GAP_MS: u64 = 60_000;
/// Finished jobs kept for the "n of m friends" display.
const KEEP_FINISHED: usize = 8;
/// The most friends a tick starts in one call.
const START_PER_TICK: usize = 8;
/// The most entries a post's `to` may list, repeats included: well above the 64 contacts a phone can
/// hold, and checked before the list is read.
const TO_MAX: usize = 256;
/// The refusal for anything in `to` that is not a current friend. It names nobody.
const NOT_AVAILABLE: &str = "One of the friends you chose is no longer available. Choose again.";

/// What the vault decided about a flare manifest the engine let through.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlareOutcome {
    /// Stored: nothing changes.
    Admitted,
    /// Not stored (no room, the ID belongs to another chat, a failed check): the record becomes `refused`.
    Refused,
    /// The ID is held by an ordinary attachment of the same contact: no flare record is kept.
    Collision,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum RecordState {
    Live,
    Deleted,
    Refused,
}

/// One flare manifest this phone acknowledged. It outlives the flare's media, to its wire expiry,
/// so a late piece or a fresh manifest is still classified and refused (4.4).
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Record {
    contact: String,
    attachment: String,
    state: RecordState,
    #[serde(default)]
    hidden: bool,
    #[serde(default)]
    off_hidden: bool,
    posted: u64,
    /// Local expiry `E`.
    local: u64,
    /// The envelope's expiry.
    wire: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Fan {
    Waiting,
    InFlight,
    Done,
    Unconfirmed,
    Skipped,
}

#[derive(Clone, Serialize, Deserialize)]
struct FriendJob {
    contact: String,
    fan: Fan,
    /// A row of this friend has been listed for sending at least once.
    #[serde(default)]
    attempted: bool,
    /// Time counted towards the 10 minutes (only while the internet setting is on).
    #[serde(default)]
    tried: u64,
}

#[derive(Clone, Serialize, Deserialize)]
struct Job {
    flare: String,
    posted: u64,
    expires: u64,
    /// Outgoing data rows one friend needs: the manifest and every piece.
    rows: usize,
    friends: Vec<FriendJob>,
    last_tick: u64,
}

impl Job {
    fn unfinished(&self) -> bool {
        self.friends
            .iter()
            .any(|f| matches!(f.fan, Fan::Waiting | Fan::InFlight))
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub(super) struct FlareState {
    /// `flare_on and not enhanced`, as the host last said. False until it speaks.
    allowed: bool,
    records: BTreeMap<String, Record>,
    /// (contact, attachment) to the class named by that contact's first manifest, with its wire expiry.
    index: BTreeMap<String, (u8, u64)>,
    jobs: Vec<Job>,
    last_post: u64,
}

/// What a call tells the vault and the host.
#[derive(Clone, Default)]
pub(super) struct FlareOut {
    delete: Vec<String>,
    hide: Vec<String>,
    shown: Vec<String>,
    /// (contact, attachment) of each flare manifest refused here, for the vault to drop that chat's
    /// early pieces (4.4). The vault takes the list out of the result.
    purge: Vec<(String, String)>,
}

/// A `YEP1` kind 9 body: the poster's time (seconds since 1970, big-endian `u32`), then the manifest
/// exactly as `Yam1::encode` writes it.
pub(super) struct Manifest {
    pub(super) posted_s: u32,
    pub(super) yam: Yam1,
    pub(super) bytes: Vec<u8>,
}

impl Manifest {
    pub(super) fn parse(body: &[u8]) -> Result<Manifest> {
        ensure!(body.len() >= 5, "truncated flare manifest");
        let posted_s = u32::from_be_bytes(body[..4].try_into()?);
        let yam = Yam1::decode(&body[4..])
            .map_err(|e| anyhow::anyhow!("invalid flare manifest: {e:?}"))?;
        ensure!(yam.equations_hold(), "invalid flare manifest");
        check_flare_manifest(&yam).map_err(|e| anyhow::anyhow!("not a flare manifest: {e:?}"))?;
        Ok(Manifest {
            posted_s,
            yam,
            bytes: body[4..].to_vec(),
        })
    }
}

/// The body of a kind 9 envelope.
pub fn flare_body(posted_s: u32, manifest: &[u8]) -> Vec<u8> {
    let mut body = posted_s.to_be_bytes().to_vec();
    body.extend_from_slice(manifest);
    body
}

fn key(contact: &str, attachment: &str) -> String {
    format!("{attachment}:{contact}")
}

fn rows_for(encrypted: u64) -> usize {
    1 + (encrypted as usize).div_ceil(PIECE_MAX_BYTES)
}

/// Why `send_flare` did not queue a friend's rows.
enum SendFailure {
    /// A limit was met: the friend stays waiting and is tried again.
    Capacity,
    /// Not for this friend: they are skipped for this flare.
    Permanent(anyhow::Error),
}

impl State {
    // ------------------------------------------------------------------ receiving

    pub(super) fn flare_record_exists(&self, contact: &str, attachment: &str) -> bool {
        self.flares.records.contains_key(&key(contact, attachment))
    }

    /// `0` ordinary, `1` flare, `2` a piece whose manifest has not been seen (4.4). The first
    /// manifest for a contact and ID fixes its class.
    pub(super) fn flare_class(&self, contact: &str, attachment: &str) -> u8 {
        let k = key(contact, attachment);
        match self.flares.index.get(&k) {
            Some((0, _)) => 0,
            Some(_) => 1,
            None if self.flares.records.contains_key(&k) => 1,
            None => 2,
        }
    }

    /// The shared 2,048 budget of class 1 and class 2 acceptance records and the 1,024 and 128
    /// limits of class 2. Past a limit the envelope is refused without acknowledgement.
    pub(super) fn flare_budget_allows(&self, contact: &str, class: u8) -> Result<()> {
        let prefix = format!("{contact}:");
        let (mut total, mut unknown, mut mine) = (0usize, 0usize, 0usize);
        for (k, a) in &self.texts {
            if a.class != 0 {
                total += 1;
            }
            if a.class == 2 {
                unknown += 1;
                if k.starts_with(&prefix) {
                    mine += 1;
                }
            }
        }
        ensure!(total < BUDGET, "flare acceptance records are full");
        if class == 2 {
            ensure!(
                unknown < UNCLASSIFIED && mine < UNCLASSIFIED_PER_CONTACT,
                "too many pieces without a manifest"
            );
        }
        Ok(())
    }

    /// The decision about a kind 9 manifest that passed parsing. Returns the event for the vault,
    /// or `Null` when the envelope is only acknowledged.
    pub(super) fn flare_decide(
        &mut self,
        contact: &str,
        m: &Manifest,
        header: &Header,
        now: u64,
    ) -> Result<Value> {
        let posted_ms = u64::from(m.posted_s) * 1000;
        ensure!(
            posted_ms <= now.saturating_add(SKEW_MS),
            "flare is dated in the future"
        );
        ensure!(
            posted_ms.checked_add(LIFE_MS) == Some(header.expires_ms),
            "flare expiry does not match its posting time"
        );
        let attachment = bytes::hex(&m.yam.id);
        let k = key(contact, &attachment);
        // A repeat, or an ID this contact already uses for an ordinary attachment: acknowledged only.
        if self.flares.records.contains_key(&k) || matches!(self.flares.index.get(&k), Some((0, _)))
        {
            return Ok(Value::Null);
        }
        let local = header.expires_ms.min(now.saturating_add(LIFE_MS));
        let record = |state| Record {
            contact: contact.to_owned(),
            attachment: attachment.clone(),
            state,
            hidden: false,
            off_hidden: false,
            posted: posted_ms,
            local,
            wire: header.expires_ms,
        };
        let held: Vec<&Record> = self
            .flares
            .records
            .values()
            .filter(|r| r.state == RecordState::Live)
            .collect();
        let mine: Vec<&Record> = held
            .iter()
            .copied()
            .filter(|r| r.contact == contact)
            .collect();
        // With eight held, the oldest goes only once the vault has found room for the newcomer
        // (`flare_outcome`).
        let refuse = !self.flares.allowed
            || if mine.len() >= HELD_PER_FRIEND {
                mine.iter().all(|r| posted_ms < r.posted)
            } else {
                held.len() >= HELD_TOTAL
            };
        if refuse {
            self.flares.records.insert(k, record(RecordState::Refused));
            self.flare_out
                .purge
                .push((contact.to_owned(), attachment.clone()));
            return Ok(Value::Null);
        }
        self.flares.records.insert(k, record(RecordState::Live));
        Ok(json!({"type":"manifest","contact":contact,"id":attachment,
            "kind":m.yam.kind,"plaintext":m.yam.plaintext_size,"encrypted":m.yam.encrypted_size,
            "segments":m.yam.segments,"manifest":bytes::encode(&m.bytes),
            "message":bytes::hex(&header.id),"created":header.created_ms,
            "flare":{"posted":m.posted_s,"expires":local,"wire":header.expires_ms}}))
    }

    /// A piece of a known flare: for a live flare it goes to the vault marked as a flare piece; for a
    /// deleted or refused one it is acknowledged and dropped before the vault is told anything.
    pub(super) fn flare_piece_event(&self, contact: &str, mut event: Value) -> Value {
        let id = event["id"].as_str().unwrap_or_default().to_owned();
        match self.flares.records.get(&key(contact, &id)) {
            Some(r) if r.state == RecordState::Live => {
                event["flare"] = json!(true);
                event
            }
            _ => Value::Null,
        }
    }

    /// An ordinary manifest was accepted: its class is 0, and the contact's unclassified pieces for
    /// the ID become ordinary and leave the flare budget.
    pub(super) fn flare_note_ordinary(&mut self, contact: &str, attachment: &[u8], expires: u64) {
        let hex = bytes::hex(attachment);
        self.flares
            .index
            .entry(key(contact, &hex))
            .or_insert((0, expires));
        self.reclassify(contact, attachment, 0);
    }

    /// A flare manifest was acknowledged: the contact's unclassified pieces for the ID become flare
    /// pieces. An existing ordinary entry is never overridden.
    pub(super) fn flare_note_manifest(&mut self, contact: &str, attachment: &[u8], expires: u64) {
        let hex = bytes::hex(attachment);
        let k = key(contact, &hex);
        if self.flares.records.contains_key(&k)
            && !matches!(self.flares.index.get(&k), Some((0, _)))
        {
            self.flares.index.insert(k, (1, expires));
            self.reclassify(contact, attachment, 1);
        }
    }

    fn reclassify(&mut self, contact: &str, attachment: &[u8], class: u8) {
        let prefix = format!("{contact}:");
        for (k, a) in self.texts.iter_mut() {
            if a.class == 2 && a.attachment.0 == attachment && k.starts_with(&prefix) {
                // The receipt keeps the route it was made with; only the class changes.
                a.class = class;
            }
        }
    }

    // ------------------------------------------------------------------ the sweep

    /// Run by `prune` in every call: flares past their local expiry are deleted (the record stays to
    /// its wire expiry), records and index entries past their wire expiry go, and jobs past the
    /// flare's expiry are cancelled with their rows.
    pub(super) fn prune_flares(&mut self, now: u64) {
        for r in self.flares.records.values_mut() {
            if r.state == RecordState::Live && r.local <= now {
                r.state = RecordState::Deleted;
                self.flare_out.delete.push(r.attachment.clone());
            }
        }
        self.flares.records.retain(|_, r| r.wire > now);
        self.flares.index.retain(|_, (_, expires)| *expires > now);
        let expired: Vec<String> = self
            .flares
            .jobs
            .iter()
            .filter(|j| j.expires <= now)
            .map(|j| j.flare.clone())
            .collect();
        for flare in expired {
            self.flare_drop_job(&flare);
        }
        let mut finished = 0;
        for j in self.flares.jobs.iter().rev() {
            if !j.unfinished() {
                finished += 1;
            }
        }
        if finished > KEEP_FINISHED {
            let mut drop = finished - KEEP_FINISHED;
            self.flares.jobs.retain(|j| {
                if drop > 0 && !j.unfinished() {
                    drop -= 1;
                    false
                } else {
                    true
                }
            });
        }
    }

    fn flare_rows_of(&mut self, flare: &str, contact: Option<&str>, unsent_only: bool) {
        let raw = bytes::unhex(flare).unwrap_or_default();
        self.outbox.retain(|_, p| {
            !(p.flare.0 == raw
                && contact.is_none_or(|c| p.contact == c)
                && (!unsent_only || p.last_sent == 0))
        });
    }

    fn flare_drop_job(&mut self, flare: &str) {
        self.flares.jobs.retain(|j| j.flare != flare);
        self.flare_rows_of(flare, None, false);
    }

    /// Outgoing data rows held by friends flares.
    pub(super) fn flare_rows(&self) -> usize {
        self.outbox
            .values()
            .filter(|p| !p.flare.0.is_empty())
            .count()
    }

    pub(super) fn flare_attempted(&mut self, flare: &str, contact: &str) {
        for j in self.flares.jobs.iter_mut().filter(|j| j.flare == flare) {
            for f in j.friends.iter_mut().filter(|f| f.contact == contact) {
                f.attempted = true;
            }
        }
    }

    /// A contact was retired: their flares go and their share of every job ends.
    pub(super) fn flare_contact_gone(&mut self, contact: &str) {
        for r in self.flares.records.values_mut() {
            if r.contact == contact && r.state == RecordState::Live {
                r.state = RecordState::Deleted;
                self.flare_out.delete.push(r.attachment.clone());
            }
        }
        for j in self.flares.jobs.iter_mut() {
            for f in j.friends.iter_mut().filter(|f| f.contact == contact) {
                if matches!(f.fan, Fan::Waiting | Fan::InFlight) {
                    f.fan = Fan::Skipped;
                }
            }
        }
    }

    /// The vault's decision about a manifest the engine let through (called before the snapshot).
    ///
    /// Returns the ID of the flare that an admission pushes out, for the vault to delete in the
    /// same transaction as the snapshot.
    pub fn flare_outcome(
        &mut self,
        contact: &str,
        attachment: &str,
        outcome: FlareOutcome,
    ) -> Option<String> {
        let k = key(contact, attachment);
        match outcome {
            FlareOutcome::Admitted => return self.flare_evict(contact, &k),
            FlareOutcome::Refused => {
                if let Some(r) = self.flares.records.get_mut(&k) {
                    r.state = RecordState::Refused;
                }
            }
            FlareOutcome::Collision => {
                self.flares.records.remove(&k);
                // The first manifest was an ordinary attachment's: fix the class as 0.
                let expires = self
                    .texts
                    .values()
                    .filter(|a| {
                        a.class == 1
                            && a.attachment.0 == bytes::unhex(attachment).unwrap_or_default()
                    })
                    .map(|a| a.expires)
                    .max()
                    .unwrap_or(u64::MAX);
                self.flares.index.insert(k, (0, expires));
            }
        }
        None
    }

    /// A friend's ninth flare has been admitted under `newcomer`: the oldest of the others goes.
    fn flare_evict(&mut self, contact: &str, newcomer: &str) -> Option<String> {
        let live = |r: &&mut Record| r.contact == contact && r.state == RecordState::Live;
        if self.flares.records.values_mut().filter(live).count() <= HELD_PER_FRIEND {
            return None;
        }
        let (_, oldest) = self
            .flares
            .records
            .iter_mut()
            .filter(|(k, r)| k.as_str() != newcomer && live(r))
            .min_by_key(|(_, r)| r.posted)?;
        oldest.state = RecordState::Deleted;
        Some(oldest.attachment.clone())
    }

    /// Clear history: every received flare is deleted, its record kept to the wire expiry, and
    /// every job of this phone's own posts is cancelled with its rows.
    pub(super) fn flare_clear_history(&mut self) {
        self.flare_cancel_all();
        self.flare_delete_held();
    }

    fn flare_delete_held(&mut self) {
        for r in self.flares.records.values_mut() {
            if r.state == RecordState::Live {
                r.state = RecordState::Deleted;
                self.flare_out.delete.push(r.attachment.clone());
            }
        }
    }

    /// A flare's file was lost after it was admitted (a later piece failed during publication): the
    /// record becomes `deleted` and keeps its expiries.
    pub fn flare_mark_deleted(&mut self, contact: &str, attachment: &str) {
        if let Some(r) = self.flares.records.get_mut(&key(contact, attachment)) {
            r.state = RecordState::Deleted;
        }
    }

    /// Moves what this call has to say about flares into its result.
    pub(super) fn flare_finish(&mut self, data: &mut Value) {
        let out = std::mem::take(&mut self.flare_out);
        if let Value::Object(map) = data {
            let once = |mut v: Vec<String>| {
                let mut seen = BTreeSet::new();
                v.retain(|x| seen.insert(x.clone()));
                v
            };
            for (name, list) in [
                ("flare_delete", out.delete),
                ("flare_hide", out.hide),
                ("flare_shown", out.shown),
            ] {
                let list = once(list);
                if !list.is_empty() {
                    map.insert(name.into(), json!(list));
                }
            }
            if !out.purge.is_empty() {
                map.insert("flare_purge".into(), json!(out.purge));
            }
        }
    }

    /// The live flares this phone holds and the jobs it is sending, for the view.
    pub(super) fn flare_view(&self) -> Value {
        let held: Vec<Value> = self
            .flares
            .records
            .values()
            .filter(|r| r.state == RecordState::Live)
            .map(|r| {
                json!({"id":r.attachment,"contact":r.contact,"posted":r.posted,"expires":r.local,
                    "hidden":r.hidden,"off_hidden":r.off_hidden})
            })
            .collect();
        let jobs: Vec<Value> = self
            .flares
            .jobs
            .iter()
            .map(|j| {
                let count = |f: Fan| j.friends.iter().filter(|x| x.fan == f).count();
                json!({"flare":j.flare,"posted":j.posted,"friends":j.friends.len(),
                    "done":count(Fan::Done),"waiting":count(Fan::Waiting),
                    "in_flight":count(Fan::InFlight),"unconfirmed":count(Fan::Unconfirmed),
                    "skipped":count(Fan::Skipped)})
            })
            .collect();
        json!({"allowed":self.flares.allowed,"held":held,"jobs":jobs})
    }

    // ------------------------------------------------------------------ switches (4.5)

    /// The host's word on whether Flare may work, with what a change of switch does to friends flares.
    /// The flags are applied first, in the fixed order (cancel sends, delete, hide), and the value
    /// last, so the final value never undoes a cancellation.
    pub(super) fn flare_policy(&mut self, args: &Value, _now: u64) -> Result<Value> {
        let flag = |name: &str| args.get(name).and_then(Value::as_bool).unwrap_or(false);
        let allowed = args
            .get("allowed")
            .and_then(Value::as_bool)
            .ok_or_else(|| anyhow::anyhow!("missing allowed"))?;
        if flag("cancel_sends") {
            self.flare_cancel_all();
        }
        if flag("delete_held") {
            self.flare_delete_held();
        } else if flag("hide_held") {
            // Flares still being received are not held: they are deleted, not hidden.
            let incomplete: BTreeSet<&str> = args
                .get("incomplete")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .collect();
            for r in self.flares.records.values_mut() {
                if r.state != RecordState::Live {
                    continue;
                }
                if incomplete.contains(r.attachment.as_str()) {
                    r.state = RecordState::Deleted;
                    self.flare_out.delete.push(r.attachment.clone());
                } else if !r.hidden && !r.off_hidden {
                    r.off_hidden = true;
                    self.flare_out.hide.push(r.attachment.clone());
                }
            }
        }
        self.flares.allowed = allowed;
        if allowed && flag("show_again") {
            for r in self.flares.records.values_mut() {
                if r.state == RecordState::Live && r.off_hidden && !r.hidden {
                    r.off_hidden = false;
                    self.flare_out.shown.push(r.attachment.clone());
                }
            }
        }
        Ok(json!({"allowed": self.flares.allowed}))
    }

    /// Every fan-out job and every outgoing flare row, including rows already encrypted.
    fn flare_cancel_all(&mut self) {
        self.flares.jobs.clear();
        self.outbox.retain(|_, p| p.flare.0.is_empty());
    }

    /// The host asks to delete or hide one flare (a received one by its contact, an own one by its ID).
    /// An own flare's job is cancelled first, in the same step, so no waiting friend reads a removed file.
    pub(super) fn flare_discard(&mut self, args: &Value) -> Result<Value> {
        let id = args
            .get("id")
            .and_then(Value::as_str)
            .ok_or_else(|| anyhow::anyhow!("missing id"))?
            .to_owned();
        let delete = args.get("delete").and_then(Value::as_bool).unwrap_or(false);
        let contact = args.get("contact").and_then(Value::as_str);
        self.flare_drop_job(&id);
        for r in self.flares.records.values_mut() {
            if r.attachment == id && contact.is_none_or(|c| r.contact == c) {
                if delete {
                    if r.state == RecordState::Live {
                        r.state = RecordState::Deleted;
                    }
                } else {
                    r.hidden = true;
                }
            }
        }
        Ok(json!({}))
    }

    /// Reconciles the records with what the vault actually holds: a record that is `live` for an ID
    /// the vault does not list becomes `deleted`; a job whose own copy is gone is cancelled. A record
    /// is never dropped (4.4).
    pub(super) fn flare_reconcile(&mut self, args: &Value) -> Result<Value> {
        let list = |name: &str| -> BTreeSet<String> {
            args.get(name)
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|v| v.as_str().map(str::to_owned))
                .collect()
        };
        let live = list("live");
        let own = list("own");
        for r in self.flares.records.values_mut() {
            if r.state == RecordState::Live && !live.contains(&r.attachment) {
                r.state = RecordState::Deleted;
            }
        }
        let orphans: Vec<String> = self
            .flares
            .jobs
            .iter()
            .filter(|j| !own.contains(&j.flare))
            .map(|j| j.flare.clone())
            .collect();
        for flare in orphans {
            self.flare_drop_job(&flare);
        }
        Ok(json!({}))
    }

    /// The person cancels a flare that is still sending: rows not yet offered are removed, rows already
    /// offered stay until they expire, and friends not yet started are not started.
    pub(super) fn flare_cancel(&mut self, args: &Value) -> Result<Value> {
        let flare = args
            .get("flare")
            .and_then(Value::as_str)
            .ok_or_else(|| anyhow::anyhow!("missing flare"))?
            .to_owned();
        self.flare_rows_of(&flare, None, true);
        let rows: BTreeSet<String> = self
            .outbox
            .values()
            .filter(|p| p.flare.0 == bytes::unhex(&flare).unwrap_or_default())
            .map(|p| p.contact.clone())
            .collect();
        for j in self.flares.jobs.iter_mut().filter(|j| j.flare == flare) {
            for f in j.friends.iter_mut() {
                match f.fan {
                    Fan::Waiting => f.fan = Fan::Skipped,
                    Fan::InFlight if !rows.contains(&f.contact) => f.fan = Fan::Skipped,
                    _ => {}
                }
            }
        }
        Ok(json!({}))
    }

    // ------------------------------------------------------------------ posting and fan-out (4.3)

    fn flare_friends(&self) -> Vec<String> {
        self.contacts
            .iter()
            .filter(|(_, c)| c.ready && !c.hidden)
            .map(|(id, _)| id.clone())
            .collect()
    }

    /// Who a post goes to, in the friends' own order: every friend where `to` is absent or null,
    /// otherwise exactly the friends it lists (repeats count once). Anything else is refused and
    /// never read as "every friend".
    fn flare_recipients(&self, to: Option<&Value>) -> Result<Vec<String>> {
        let friends = self.flare_friends();
        ensure!(
            !friends.is_empty(),
            "you have no friends to send a flare to yet"
        );
        let Some(to) = to.filter(|v| !v.is_null()) else {
            return Ok(friends);
        };
        let to = to
            .as_array()
            .ok_or_else(|| anyhow::anyhow!(NOT_AVAILABLE))?;
        ensure!(!to.is_empty(), "Choose at least one friend.");
        ensure!(to.len() <= TO_MAX, NOT_AVAILABLE);
        let current: BTreeSet<&str> = friends.iter().map(String::as_str).collect();
        let chosen = to
            .iter()
            .map(|v| v.as_str().filter(|id| current.contains(id)))
            .collect::<Option<BTreeSet<&str>>>()
            .ok_or_else(|| anyhow::anyhow!(NOT_AVAILABLE))?;
        Ok(friends
            .iter()
            .filter(|f| chosen.contains(f.as_str()))
            .cloned()
            .collect())
    }

    /// Whether a post to `args["to"]` may be made now: how many friends it would go to.
    pub(super) fn flare_post_check(&self, args: &Value, now: u64) -> Result<Value> {
        let friends = self.flare_post_to(args, now)?.len();
        Ok(json!({"friends": friends}))
    }

    /// Every check a post must pass, and the friends it goes to.
    fn flare_post_to(&self, args: &Value, now: u64) -> Result<Vec<String>> {
        ensure!(self.flares.allowed, "Flare is off");
        ensure!(
            self.flares.jobs.iter().filter(|j| j.unfinished()).count() < MAX_JOBS,
            "wait for your last flare to finish sending"
        );
        ensure!(
            self.flares.last_post == 0 || now.saturating_sub(self.flares.last_post) >= POST_GAP_MS,
            "you can send one flare a minute to your friends"
        );
        ensure!(
            u32::try_from(now / 1000).is_ok(),
            "this phone's clock is out of range"
        );
        self.flare_recipients(args.get("to"))
    }

    /// Creates the fan-out job for an own flare the vault has prepared. The friend list and its
    /// round-robin order are fixed here.
    pub(super) fn flare_job_new(&mut self, args: &Value, now: u64) -> Result<Value> {
        let recipients = self.flare_post_to(args, now)?;
        let flare = args
            .get("flare")
            .and_then(Value::as_str)
            .ok_or_else(|| anyhow::anyhow!("missing flare"))?
            .to_owned();
        let manifest = bytes::decode(
            args.get("manifest")
                .and_then(Value::as_str)
                .ok_or_else(|| anyhow::anyhow!("missing manifest"))?,
            4_096 + 512,
        )?;
        let yam = Yam1::decode(&manifest)
            .map_err(|e| anyhow::anyhow!("invalid flare manifest: {e:?}"))?;
        check_flare_manifest(&yam).map_err(|e| anyhow::anyhow!("not a flare manifest: {e:?}"))?;
        ensure!(bytes::hex(&yam.id) == flare, "manifest is not this flare's");
        ensure!(
            !self.flares.jobs.iter().any(|j| j.flare == flare),
            "this flare is already being sent"
        );
        let posted = (now / 1000) * 1000;
        let friends: Vec<FriendJob> = recipients
            .into_iter()
            .map(|contact| FriendJob {
                contact,
                fan: Fan::Waiting,
                attempted: false,
                tried: 0,
            })
            .collect();
        let count = friends.len();
        self.flares.jobs.push(Job {
            flare: flare.clone(),
            posted,
            expires: posted + LIFE_MS,
            rows: rows_for(yam.encrypted_size),
            friends,
            last_tick: now,
        });
        self.flares.last_post = now;
        Ok(json!({"flare":flare,"friends":count,"posted":posted,"expires":posted + LIFE_MS}))
    }

    /// One turn of the scheduler: progress of friends already started, then the next waiting friends
    /// (one per job per round, round-robin over the jobs in the order they were posted) while the
    /// 224-row allowance and the global limits leave room.
    pub(super) fn flare_tick(&mut self, args: &Value, now: u64) -> Result<Value> {
        let internet = args
            .get("internet")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let mut rows: BTreeSet<(Vec<u8>, String)> = BTreeSet::new();
        for p in self.outbox.values() {
            if !p.flare.0.is_empty() {
                rows.insert((p.flare.0.clone(), p.contact.clone()));
            }
        }
        let mut removals: Vec<(String, String)> = Vec::new();
        for j in self.flares.jobs.iter_mut() {
            let elapsed = now.saturating_sub(j.last_tick).min(30_000);
            j.last_tick = now;
            let raw = bytes::unhex(&j.flare).unwrap_or_default();
            for f in j.friends.iter_mut() {
                match f.fan {
                    Fan::InFlight => {
                        if !rows.contains(&(raw.clone(), f.contact.clone())) {
                            f.fan = Fan::Done;
                        } else if f.attempted && internet {
                            f.tried += elapsed;
                            if f.tried >= CONFIRM_MS {
                                f.fan = Fan::Unconfirmed;
                                removals.push((j.flare.clone(), f.contact.clone()));
                            }
                        }
                    }
                    Fan::Waiting if now >= j.posted.saturating_add(NOT_STARTED_MS) => {
                        f.fan = Fan::Unconfirmed;
                    }
                    _ => {}
                }
            }
        }
        for (flare, contact) in removals {
            self.flare_rows_of(&flare, Some(&contact), false);
        }
        let mut room = ROW_ALLOWANCE.saturating_sub(self.flare_rows());
        let mut data_room = 448usize.saturating_sub(self.text_count());
        let mut outbox_room = 512usize.saturating_sub(self.outbox.len());
        let mut chosen: Vec<(String, String)> = Vec::new();
        let mut taken: BTreeSet<(String, String)> = BTreeSet::new();
        'turns: loop {
            let mut progressed = false;
            for j in self.flares.jobs.iter() {
                if chosen.len() >= START_PER_TICK {
                    break 'turns;
                }
                let Some(f) = j.friends.iter().find(|f| {
                    f.fan == Fan::Waiting && !taken.contains(&(j.flare.clone(), f.contact.clone()))
                }) else {
                    continue;
                };
                if j.rows > room || j.rows > data_room || j.rows > outbox_room {
                    continue;
                }
                room -= j.rows;
                data_room -= j.rows;
                outbox_room -= j.rows;
                taken.insert((j.flare.clone(), f.contact.clone()));
                chosen.push((j.flare.clone(), f.contact.clone()));
                progressed = true;
            }
            if !progressed {
                break;
            }
        }
        let next: Vec<Value> = chosen
            .into_iter()
            .map(|(flare, contact)| json!({"flare":flare,"contact":contact}))
            .collect();
        Ok(json!({"next": next}))
    }

    /// Queues one friend's rows from a prepared flare: the manifest as kind 9 and every piece as kind 6,
    /// all internet-routed, all expiring `posted + 24 hours`. Never touches the shared source (4.3).
    pub(super) async fn flare_send(&mut self, args: &Value, now: u64) -> Result<Value> {
        let text = |name: &str| -> Result<&str> {
            args.get(name)
                .and_then(Value::as_str)
                .ok_or_else(|| anyhow::anyhow!("missing {name}"))
        };
        let (flare, contact) = (text("flare")?.to_owned(), text("contact")?.to_owned());
        let failed = args.get("fail").is_some();
        let manifest = if failed {
            Vec::new()
        } else {
            bytes::decode(text("manifest")?, 4_096 + 512)?
        };
        let pieces = if failed {
            Vec::new()
        } else {
            args.get("pieces")
                .and_then(Value::as_array)
                .ok_or_else(|| anyhow::anyhow!("missing pieces"))?
                .iter()
                .map(|v| bytes::decode(v.as_str().unwrap_or(""), PIECE_MAX_BYTES + 25))
                .collect::<Result<Vec<_>>>()?
        };
        let (posted, waiting) = {
            let job = self
                .flares
                .jobs
                .iter()
                .find(|j| j.flare == flare)
                .ok_or_else(|| anyhow::anyhow!("no such flare job"))?;
            let waiting = job
                .friends
                .iter()
                .any(|f| f.contact == contact && f.fan == Fan::Waiting);
            (job.posted, waiting)
        };
        ensure!(waiting, "this friend is not waiting for that flare");
        // The vault could not read the shared file for this friend: they are skipped, nothing else.
        if args.get("fail").is_some() {
            self.flare_set_fan(&flare, &contact, Fan::Skipped);
            return Ok(json!({"result":"skipped","why":args["fail"]}));
        }
        ensure!(self.flares.allowed, "Flare is off");
        // Everything runs on a copy: a failure leaves no staged row and no half-advanced session.
        let mut trial = self.clone();
        match trial
            .flare_rows_for(&flare, &contact, &manifest, &pieces, posted, now)
            .await
        {
            Ok(()) => {
                *self = trial;
                self.flare_set_fan(&flare, &contact, Fan::InFlight);
                Ok(json!({"result":"queued"}))
            }
            Err(SendFailure::Capacity) => Ok(json!({"result":"capacity"})),
            Err(SendFailure::Permanent(e)) => {
                self.flare_set_fan(&flare, &contact, Fan::Skipped);
                Ok(json!({"result":"skipped","why":e.to_string()}))
            }
        }
    }

    fn flare_set_fan(&mut self, flare: &str, contact: &str, fan: Fan) {
        for j in self.flares.jobs.iter_mut().filter(|j| j.flare == flare) {
            for f in j.friends.iter_mut().filter(|f| f.contact == contact) {
                f.fan = fan;
            }
        }
    }

    async fn flare_rows_for(
        &mut self,
        flare: &str,
        id: &str,
        manifest: &[u8],
        pieces: &[Vec<u8>],
        posted: u64,
        now: u64,
    ) -> std::result::Result<(), SendFailure> {
        let perm = SendFailure::Permanent;
        let m =
            Yam1::decode(manifest).map_err(|e| perm(anyhow::anyhow!("invalid manifest: {e:?}")))?;
        check_flare_manifest(&m)
            .map_err(|e| perm(anyhow::anyhow!("not a flare manifest: {e:?}")))?;
        if bytes::hex(&m.id) != flare || pieces.is_empty() || pieces.len() > 5 {
            return Err(perm(anyhow::anyhow!("a flare is 1 to 5 pieces")));
        }
        let mut total = 0u64;
        for raw in pieces {
            let piece = Piece::decode(raw, OuterKind::Contact, false)
                .map_err(|e| perm(anyhow::anyhow!("invalid piece: {e:?}")))?;
            if piece.id != m.id || piece.check_manifest(&m).is_err() {
                return Err(perm(anyhow::anyhow!("piece does not match its manifest")));
            }
            total += piece.bytes.len() as u64;
        }
        if total != m.encrypted_size {
            return Err(perm(anyhow::anyhow!("pieces do not cover the file")));
        }
        let expires = posted
            .checked_add(LIFE_MS)
            .ok_or_else(|| perm(anyhow::anyhow!("clock overflow")))?;
        if now >= expires {
            return Err(perm(anyhow::anyhow!("the flare has expired")));
        }
        let posted_s = u32::try_from(posted / 1000).map_err(|_| perm(anyhow::anyhow!("clock")))?;
        let contact = self
            .contacts
            .get(id)
            .cloned()
            .filter(|c| c.ready)
            .ok_or_else(|| perm(anyhow::anyhow!("this friend is not ready")))?;
        let need = 1 + pieces.len();
        if self.outbox.len() + need > 512
            || self.text_count() + need > 448
            || self.flare_rows() + need > ROW_ALLOWANCE
        {
            return Err(SendFailure::Capacity);
        }
        let raw_flare = m.id.to_vec();
        let body = flare_body(posted_s, manifest);
        let envelope = self
            .encrypt_until(id, &contact, FLARE_KIND, &body, now, Some(expires))
            .await
            .map_err(perm)?;
        self.queue_routed(id, envelope, FLARE_KIND, now, 1, &raw_flare)
            .map_err(|_| SendFailure::Capacity)?;
        for raw in pieces {
            let envelope = self
                .encrypt_until(id, &contact, 6, raw, now, Some(expires))
                .await
                .map_err(perm)?;
            self.queue_routed(id, envelope, 6, now, 1, &raw_flare)
                .map_err(|_| SendFailure::Capacity)?;
        }
        Ok(())
    }
}

impl State {
    /// The flares the engine holds as live, for the vault's start-up check.
    pub fn flare_live(&self) -> BTreeSet<String> {
        self.flares
            .records
            .values()
            .filter(|r| r.state == RecordState::Live)
            .map(|r| r.attachment.clone())
            .collect()
    }
}

#[cfg(test)]
mod limit_tests;

#[cfg(test)]
mod tests {
    use super::*;

    const T: u64 = 1_800_000_000_000;

    fn state_with_jobs(friends: usize, rows: usize, jobs: usize) -> State {
        let (mut s, _) =
            futures::executor::block_on(transact(None, "init", &json!({}), T)).unwrap();
        s.flares.allowed = true;
        for n in 0..jobs {
            s.flares.jobs.push(Job {
                flare: format!("{:032x}", n + 1),
                posted: T,
                expires: T + LIFE_MS,
                rows,
                friends: (0..friends)
                    .map(|i| FriendJob {
                        contact: format!("friend-{i:03}"),
                        fan: Fan::Waiting,
                        attempted: false,
                        tried: 0,
                    })
                    .collect(),
                last_tick: T,
            });
        }
        s
    }

    /// What the vault does for each friend the tick names: queue that friend's rows.
    fn start(s: &mut State, next: &[Value], rows: usize, serial: &mut u32) {
        for n in next {
            let flare = n["flare"].as_str().unwrap().to_owned();
            let contact = n["contact"].as_str().unwrap().to_owned();
            for _ in 0..rows {
                *serial += 1;
                s.outbox.insert(
                    format!("row-{serial}"),
                    Pending {
                        contact: contact.clone(),
                        bytes: Bytes::default(),
                        key: Bytes(serial.to_be_bytes().to_vec()),
                        kind: 6,
                        expires: T + LIFE_MS,
                        created: T,
                        last_sent: 0,
                        attempts: 0,
                        route: 1,
                        flare: Bytes(bytes::unhex(&flare).unwrap()),
                    },
                );
            }
            s.flare_set_fan(&flare, &contact, Fan::InFlight);
        }
    }

    #[test]
    fn at_most_eight_friends_start_a_turn_and_never_more_than_224_rows_are_held() {
        let mut s = state_with_jobs(100, 6, 1);
        let mut serial = 0;
        let first = s.flare_tick(&json!({"internet":true}), T).unwrap();
        let next = first["next"].as_array().unwrap().clone();
        assert_eq!(next.len(), START_PER_TICK);
        start(&mut s, &next, 6, &mut serial);
        for _ in 0..40 {
            let t = s.flare_tick(&json!({"internet":true}), T).unwrap();
            let next = t["next"].as_array().unwrap().clone();
            start(&mut s, &next, 6, &mut serial);
            assert!(s.flare_rows() <= ROW_ALLOWANCE);
        }
        assert_eq!(
            s.flare_rows(),
            37 * 6,
            "a 224-row allowance holds 37 friends of six rows"
        );
        assert_eq!(
            s.flares.jobs[0]
                .friends
                .iter()
                .filter(|f| f.fan == Fan::Waiting)
                .count(),
            63
        );
    }

    #[test]
    fn friends_take_turns_across_jobs_so_one_big_post_cannot_starve_the_next() {
        let mut s = state_with_jobs(30, 2, 2);
        let t = s.flare_tick(&json!({"internet":true}), T).unwrap();
        let next = t["next"].as_array().unwrap();
        let first = next
            .iter()
            .filter(|n| n["flare"] == format!("{:032x}", 1))
            .count();
        let second = next.len() - first;
        assert_eq!((first, second), (4, 4));
    }

    #[test]
    fn a_friend_not_started_in_two_hours_is_given_up_on() {
        let mut s = state_with_jobs(3, 2, 1);
        let later = T + NOT_STARTED_MS;
        // Room is gone, so nobody starts; the clock alone moves them.
        for i in 0..400 {
            s.outbox.insert(
                format!("pad-{i}"),
                Pending {
                    contact: "x".into(),
                    bytes: Bytes::default(),
                    key: Bytes(vec![i as u8, (i >> 8) as u8]),
                    kind: 6,
                    expires: later + 1,
                    created: T,
                    last_sent: 0,
                    attempts: 0,
                    route: 1,
                    flare: Bytes(vec![9; 16]),
                },
            );
        }
        let t = s.flare_tick(&json!({"internet":true}), later).unwrap();
        assert!(t["next"].as_array().unwrap().is_empty());
        assert!(
            s.flares.jobs[0]
                .friends
                .iter()
                .all(|f| f.fan == Fan::Unconfirmed)
        );
    }

    #[test]
    fn a_kind_9_body_needs_the_four_byte_prefix_and_a_manifest() {
        assert!(Manifest::parse(&[]).is_err());
        assert!(Manifest::parse(&[0, 0, 0, 1]).is_err());
        assert!(Manifest::parse(&[0, 0, 0]).is_err());
    }
}

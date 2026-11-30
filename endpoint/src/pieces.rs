//! Inbox keys, piece labels, the wrapped piece, the `YGB1` batch container and `YGC1` bodies
//! (group encryption §3.11, §5a). Pure byte rules: nothing here touches a store or a session.
//!
//! Open points the text leaves (nothing chosen beyond the plain reading):
//! - `YGC1` is written as tag, one kind byte, then the body, like the other tags in §5a; the text
//!   gives the bodies but not where the kind byte sits.
//! - A `YGC1` body with no log heads: the text says "count (1, at most `MAX_PARENTS`)" and does not
//!   say whether zero is allowed. Zero is accepted here.
use crate::ygk1;
use anyhow::{Result, bail, ensure};
use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use std::collections::BTreeSet;
use yap_core::outer;
use yap_groups::event::MAX_PARENTS;

/// A member keeps an old current inbox key for 7 days after replacing it, and at most 8.
pub const INBOX_KEEP_MS: u64 = 7 * 24 * 3_600_000;
pub const INBOX_KEEP_MAX: usize = 8;
/// Hours a piece's label may be from the receiver's clock: 25 before to 1 after.
pub const HOURS_BEFORE: u64 = 25;
pub const HOURS_AFTER: u64 = 1;

/// Most pieces in a batch, the most bytes in one piece, and the most in all of them.
pub const BATCH_MAX_PIECES: usize = 128;
pub const PIECE_MAX: usize = 4096;
pub const BATCH_MAX_TOTAL: usize = 56 * 1024;
const BATCH_TAG: &[u8; 4] = b"YGB1";
const DIR_ENTRY: usize = 28;

/// `label = HMAC-SHA256(inbox key, "Yap piece label v1" ‖ sender member key ‖ hour)[0..16]`.
pub fn piece_label(inbox_key: &[u8; 32], sender: &[u8; 32], hour: u64) -> [u8; 16] {
    let mut mac = Hmac::<Sha256>::new_from_slice(inbox_key).expect("any key length");
    mac.update(b"Yap piece label v1");
    mac.update(sender);
    mac.update(&hour.to_be_bytes());
    mac.finalize().into_bytes()[..16].try_into().unwrap()
}

fn wrap_key(
    inbox_key: &[u8; 32],
    group: &[u8; 16],
    sender: &[u8; 32],
    recipient: &[u8; 32],
    hour: u64,
) -> [u8; 32] {
    outer::derive_key(
        inbox_key,
        &outer::info(outer::KIND_INBOX, group, sender, recipient, hour),
    )
}

/// Wraps a libsignal message for `recipient` as a kind `0x02` piece under their inbox key.
/// Returns the label and the wrapped bytes. `nonce` is 24 random bytes from the system.
pub fn wrap_piece(
    inbox_key: &[u8; 32],
    group: &[u8; 16],
    sender: &[u8; 32],
    recipient: &[u8; 32],
    hour: u64,
    nonce: &[u8; outer::NONCE_BYTES],
    message: &[u8],
) -> ([u8; 16], Vec<u8>) {
    let label = piece_label(inbox_key, sender, hour);
    let key = wrap_key(inbox_key, group, sender, recipient, hour);
    let ad = outer::piece_ad(&label, hour);
    (
        label,
        outer::seal(&key, nonce, &ad, outer::CT_MESSAGE, message),
    )
}

/// Opens a piece with one candidate inbox key. The content must be a libsignal message.
pub fn open_piece(
    inbox_key: &[u8; 32],
    group: &[u8; 16],
    sender: &[u8; 32],
    recipient: &[u8; 32],
    label: &[u8; 16],
    hour: u64,
    wrapped: &[u8],
) -> Option<Vec<u8>> {
    let key = wrap_key(inbox_key, group, sender, recipient, hour);
    let ad = outer::piece_ad(label, hour);
    outer::open(&key, &ad, outer::KIND_INBOX, true, wrapped)
        .ok()
        .map(|(_, body)| body)
}

// ------------------------------------------------------------------ inbox keys

/// One member's inbox keys for one group (never shared between groups).
#[derive(Clone, Serialize, Deserialize)]
pub struct InboxKeys {
    /// Travels in the signed `JoinRequest`; kept as long as the member is one.
    pub fallback: [u8; 32],
    /// Newest first: (generation, key, when it was replaced).
    current: Vec<(u32, [u8; 32], Option<u64>)>,
}

impl InboxKeys {
    pub fn new(fallback: [u8; 32]) -> Self {
        Self {
            fallback,
            current: Vec::new(),
        }
    }

    /// A newer current inbox arrives (with a hand-over of that generation). An older or equal
    /// generation never replaces a newer one. The previous newest starts its 7 days.
    pub fn install(&mut self, generation: u32, key: [u8; 32], now: u64) -> bool {
        if self.current.first().is_some_and(|(g, ..)| *g >= generation) {
            return false;
        }
        if let Some(first) = self.current.first_mut() {
            first.2 = Some(now);
        }
        self.current.insert(0, (generation, key, None));
        self.current.truncate(INBOX_KEEP_MAX);
        true
    }

    /// Drops replaced keys at exactly `replaced + 7 days`.
    pub fn sweep(&mut self, now: u64) {
        self.current
            .retain(|(_, _, r)| r.is_none_or(|t| now < t + INBOX_KEEP_MS));
    }

    pub fn newest(&self) -> Option<&[u8; 32]> {
        self.current.first().map(|(_, k, _)| k)
    }

    /// Where an ordinary piece goes: the newest current inbox the sender knows, else the
    /// fallback. A catch-up piece also goes to the fallback (`self.fallback`).
    pub fn ordinary(&self) -> &[u8; 32] {
        self.newest().unwrap_or(&self.fallback)
    }

    /// Every key a receiver still holds for finding pieces: fallback, newest, then older ones.
    pub fn candidates(&self) -> Vec<[u8; 32]> {
        let mut keys = vec![self.fallback];
        keys.extend(self.current.iter().map(|(_, k, _)| *k));
        keys
    }
}

// ------------------------------------------------------------------ YGB1 batch

#[derive(Debug, PartialEq, Eq)]
pub enum BatchRefused {
    Tag,
    Count,
    Truncated,
    ZeroOrTinyPiece,
    PieceTooLong,
    TooManyBytes,
    Lengths,
    RepeatedLabel,
    HourOutsideWindow,
}

/// One entry of the batch directory with its wrapped piece.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BatchPiece {
    pub label: [u8; 16],
    pub hour: u64,
    pub wrapped: Vec<u8>,
}

/// Builds a batch. The decoder is the one definition of what is valid, so a batch that would be
/// refused is never built.
pub fn batch_encode(pieces: &[BatchPiece]) -> Result<Vec<u8>> {
    ensure!(
        (1..=BATCH_MAX_PIECES).contains(&pieces.len()),
        "a batch holds 1 to 128 pieces"
    );
    let mut v = BATCH_TAG.to_vec();
    v.push(pieces.len() as u8);
    for p in pieces {
        v.extend_from_slice(&p.label);
        v.extend_from_slice(&p.hour.to_be_bytes());
        v.extend_from_slice(&(p.wrapped.len() as u32).to_be_bytes());
    }
    for p in pieces {
        v.extend_from_slice(&p.wrapped);
    }
    if let Err(why) = batch_decode(&v, None) {
        bail!("batch would be refused: {why:?}");
    }
    Ok(v)
}

/// The public structural checks every phone applies at intake, before any piece is opened.
/// `now_hour` is the receiver's hour; `None` skips the hour window.
pub fn batch_decode(
    bytes: &[u8],
    now_hour: Option<u64>,
) -> std::result::Result<Vec<BatchPiece>, BatchRefused> {
    use BatchRefused::*;
    if bytes.len() < 5 || &bytes[..4] != BATCH_TAG {
        return Err(Tag);
    }
    let n = bytes[4] as usize;
    if !(1..=BATCH_MAX_PIECES).contains(&n) {
        return Err(Count);
    }
    let dir_end = 5 + DIR_ENTRY * n;
    if bytes.len() < dir_end {
        return Err(Truncated);
    }
    let mut entries = Vec::with_capacity(n);
    let mut total: usize = 0;
    let mut labels = BTreeSet::new();
    for i in 0..n {
        let e = &bytes[5 + DIR_ENTRY * i..5 + DIR_ENTRY * (i + 1)];
        let label: [u8; 16] = e[..16].try_into().unwrap();
        let hour = u64::from_be_bytes(e[16..24].try_into().unwrap());
        let len = u32::from_be_bytes(e[24..28].try_into().unwrap()) as usize;
        if len <= outer::OVERHEAD {
            return Err(ZeroOrTinyPiece);
        }
        if len > PIECE_MAX {
            return Err(PieceTooLong);
        }
        total = total.checked_add(len).ok_or(Lengths)?;
        if total > BATCH_MAX_TOTAL {
            return Err(TooManyBytes);
        }
        if !labels.insert(label) {
            return Err(RepeatedLabel);
        }
        if let Some(now) = now_hour
            && (hour.saturating_add(HOURS_BEFORE) < now || hour > now.saturating_add(HOURS_AFTER))
        {
            return Err(HourOutsideWindow);
        }
        entries.push((label, hour, len));
    }
    if bytes.len() - dir_end != total {
        return Err(Lengths);
    }
    let mut at = dir_end;
    Ok(entries
        .into_iter()
        .map(|(label, hour, len)| {
            let wrapped = bytes[at..at + len].to_vec();
            at += len;
            BatchPiece {
                label,
                hour,
                wrapped,
            }
        })
        .collect())
}

/// Most outer-layer decryptions in one opening attempt of an envelope.
pub const OPENINGS_PER_ATTEMPT: usize = 32;
/// Most candidate keys tried for one label.
pub const CANDIDATES_PER_LABEL: usize = 4;

/// Finds this phone's pieces in a batch. `table` gives the candidate keys for a label (empty if
/// the label is not ours); each is tried until one opens. At most [`OPENINGS_PER_ATTEMPT`]
/// decryptions in all, and only a piece that opens counts as "for me".
pub fn batch_find<K: Copy>(
    pieces: &[BatchPiece],
    table: &dyn Fn(&[u8; 16]) -> Vec<K>,
    open: &mut dyn FnMut(&BatchPiece, K) -> Option<Vec<u8>>,
) -> Vec<(usize, Vec<u8>)> {
    let mut found = Vec::new();
    let mut tries = 0;
    'pieces: for (i, p) in pieces.iter().enumerate() {
        for key in table(&p.label).into_iter().take(CANDIDATES_PER_LABEL) {
            if tries == OPENINGS_PER_ATTEMPT {
                break 'pieces;
            }
            tries += 1;
            if let Some(body) = open(p, key) {
                found.push((i, body));
                break;
            }
        }
    }
    found
}

// ------------------------------------------------------------------ YGC1

const YGC1: &[u8; 4] = b"YGC1";

/// `YGC1` kind 1 (step 2) or 2 (step 3): the sender's current signed bundle (purpose 2) and its
/// log heads, and nothing else.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ygc1 {
    pub kind: u8,
    pub bundle: Vec<u8>,
    pub heads: Vec<[u8; 32]>,
}

impl Ygc1 {
    pub fn encode(&self) -> Result<Vec<u8>> {
        ensure!(matches!(self.kind, 1 | 2), "YGC1 kind must be 1 or 2");
        ensure!(self.bundle.len() == ygk1::LEN, "bundle must be 1,784 bytes");
        ensure!(self.heads.len() <= MAX_PARENTS, "too many log heads");
        let mut v = YGC1.to_vec();
        v.push(self.kind);
        v.extend_from_slice(&(ygk1::LEN as u16).to_be_bytes());
        v.extend_from_slice(&self.bundle);
        v.push(self.heads.len() as u8);
        for h in &self.heads {
            v.extend_from_slice(h);
        }
        Ok(v)
    }

    /// Structure only. The bundle's own validity (purpose 2, signatures) is checked with
    /// `Ygk1::decode_on(.., Route::Ygc1)` when it is used.
    pub fn decode(b: &[u8]) -> Result<Self> {
        ensure!(
            b.len() >= 8 + ygk1::LEN && &b[..4] == YGC1,
            "not a YGC1 body"
        );
        let kind = b[4];
        ensure!(matches!(kind, 1 | 2), "unknown YGC1 kind");
        let len = u16::from_be_bytes([b[5], b[6]]) as usize;
        ensure!(len == ygk1::LEN, "bundle length must be 1,784");
        let bundle = b[7..7 + len].to_vec();
        let count = b[7 + len] as usize;
        ensure!(count <= MAX_PARENTS, "too many log heads");
        let rest = &b[8 + len..];
        ensure!(rest.len() == 32 * count, "log heads do not fill the body");
        Ok(Self {
            kind,
            bundle,
            heads: rest.chunks(32).map(|c| c.try_into().unwrap()).collect(),
        })
    }
}

// ------------------------------------------------------------------ YGR1 kind 3

const YGR1: &[u8; 4] = b"YGR1";
/// Most events in one reply, and the most bytes in one event (group 5a).
pub const YGR1_EVENTS_MAX: usize = 16;
pub const YGR1_EVENT_MAX: usize = 8192;

/// `YGR1` kind 3, a reply with log events: group, sender, then count (1, at most 16) and each
/// signed event as length (2) and bytes (at most 8,192). Written as tag, kind, then the body
/// (the same open point as `YGC1`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ygr1Reply {
    pub group: [u8; 16],
    pub sender: [u8; 32],
    pub events: Vec<Vec<u8>>,
}

impl Ygr1Reply {
    pub fn encode(&self) -> Result<Vec<u8>> {
        ensure!(
            !self.events.is_empty() && self.events.len() <= YGR1_EVENTS_MAX,
            "a reply holds 1 to 16 events"
        );
        let mut v = YGR1.to_vec();
        v.push(3);
        v.extend_from_slice(&self.group);
        v.extend_from_slice(&self.sender);
        v.push(self.events.len() as u8);
        for e in &self.events {
            ensure!(
                !e.is_empty() && e.len() <= YGR1_EVENT_MAX,
                "event size out of range"
            );
            v.extend_from_slice(&(e.len() as u16).to_be_bytes());
            v.extend_from_slice(e);
        }
        Ok(v)
    }

    pub fn decode(b: &[u8]) -> Result<Self> {
        ensure!(b.len() > 4 + 1 + 16 + 32 && &b[..4] == YGR1, "not a YGR1");
        ensure!(b[4] == 3, "only reply kind 3 is read here");
        let group = b[5..21].try_into()?;
        let sender = b[21..53].try_into()?;
        let count = b[53] as usize;
        ensure!((1..=YGR1_EVENTS_MAX).contains(&count), "event count");
        let mut at = 54;
        let mut events = Vec::new();
        for _ in 0..count {
            ensure!(b.len() >= at + 2, "truncated reply");
            let n = u16::from_be_bytes([b[at], b[at + 1]]) as usize;
            at += 2;
            ensure!(
                (1..=YGR1_EVENT_MAX).contains(&n) && b.len() >= at + n,
                "event length"
            );
            events.push(b[at..at + n].to_vec());
            at += n;
        }
        ensure!(at == b.len(), "trailing bytes");
        Ok(Self {
            group,
            sender,
            events,
        })
    }
}

//! The `YBK1` body and its exact, canonical parser (spec sections 3.1 to 3.4).
//!
//! All integers are big-endian. There are no optional fields. The reader works on a complete byte
//! string, makes no network call, writes nothing and never partly applies a body: it returns a
//! validated [`Parsed`] or one [`Refused`].
//!
//! **Build-time rules this module fixes (B1)**, where the spec says they are written at build:
//!
//! * *Control character*: a Rust `char::is_control` character (Unicode category Cc), as the
//!   `groups` crate already uses for names. The one exception is a group description, which may
//!   hold a line feed (`\n`), as `groups/src/event.rs` allows.
//! * *Heads*: 1 to 16, strictly ascending as bytes (so a duplicate is refused and the order is
//!   canonical). The writer sorts them.
//! * *Duplicate settings*: a repeated chat in the pins, in the archive list, in the mute list, or
//!   inside one tab is refused (not "first wins"). A repeated tab name is not an error.
//! * *Dangling chat references* (a chat that is not in the body) are dropped and counted, not
//!   refused; the check for duplicates comes first.
//! * *Pair-secret week*: at most the week of the body's `created` time. A later week is refused
//!   here ("future week"); the restore also refuses a week above the restoring phone's own week.
//! * *Member keys*: a rendezvous member is 33 bytes here (the libsignal identity key, type byte
//!   `0x05` first). The group log's `MemberKey` is the same key without that byte. [`member_key`]
//!   and [`identity_key_of`] convert both ways and refuse any other type byte.
//! * *Rendezvous*: never the restoring identity itself; no duplicates; each bundle is a `YGK1`
//!   of purpose 1 whose identity is the member's.
//! * *Own name in a group* may be empty (the person has not set one); every other name may not.
use crate::ygk1::{self, Route, Ygk1};
use libsignal_protocol::{IdentityKey, PrivateKey};
use sha2::{Digest, Sha256};
use std::{collections::BTreeSet, fmt};

pub const TAG: &[u8; 4] = b"YBK1";
pub const VERSION: u8 = 1;
/// The most a body may be (spec 3.4).
pub const BODY_MAX: usize = 2_097_152;
pub const PAD_STEP: usize = 4096;
pub const NAME_MAX: usize = 64;
pub const PHOTO_MAX: usize = 262_144;
pub const FRIENDS_MAX: usize = 64;
pub const GROUPS_MAX: usize = 64;
pub const PINS_MAX: usize = 3;
pub const LIST_MAX: usize = 1024;
pub const TABS_MAX: usize = 16;
pub const TAB_NAME_MAX: usize = 32;
pub const DESCRIPTION_MAX: usize = 500;
pub const HEADS_MAX: usize = 16;
pub const RENDEZVOUS_MAX: usize = 8;
/// A mute with no end.
pub const MUTE_ALWAYS: u64 = u64::MAX;
/// How far ahead of the reader's clock a `created` time may be (2 days).
pub const AHEAD_MS: u64 = 172_800_000;
const WEEK_MS: u64 = 604_800_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    TooLarge,
    Truncated,
    Tag,
    Version,
    Flags,
    Identity,
    PrivateKey,
    Text,
    Photo,
    Count,
    Duplicate,
    OwnFriend,
    FutureWeek,
    Heads,
    Rendezvous,
    FallbackKey,
    Bundle,
    ChatKind,
    Padding,
    Trailing,
    Inconsistent,
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Refused::TooLarge => "Backup too large.",
            Refused::Version => "This backup is from a newer Yap. Update Yap.",
            _ => "This backup is damaged or not one Yap can read.",
        })
    }
}

impl std::error::Error for Refused {}

/// SHA-256 of a padded body: what a read-back compares as "the intended content" (spec 6.3).
pub fn digest(padded: &[u8]) -> [u8; 32] {
    Sha256::digest(padded).into()
}

/// A contact ID: SHA-256 of the 33-byte identity key (the engine's `contact_id`, as bytes).
pub fn contact_id(identity: &[u8; 33]) -> [u8; 32] {
    Sha256::digest(identity).into()
}

/// The group log's 32-byte member key for a 33-byte identity key (type byte `0x05` removed).
pub fn member_key(identity: &[u8; 33]) -> Option<[u8; 32]> {
    (identity[0] == 0x05).then(|| identity[1..].try_into().expect("32"))
}

/// The 33-byte identity key for a 32-byte member key.
pub fn identity_key_of(member: &[u8; 32]) -> [u8; 33] {
    let mut out = [0u8; 33];
    out[0] = 0x05;
    out[1..].copy_from_slice(member);
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ChatRef {
    Friend([u8; 32]),
    Group([u8; 16]),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PairSecret {
    pub secret: [u8; 32],
    pub week: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Friend {
    pub identity: [u8; 33],
    pub name: String,
    pub verified: bool,
    pub paired_at: u64,
    /// Present for every friend when the body's flag says so, and for none otherwise.
    pub pair: Option<PairSecret>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rendezvous {
    pub member: [u8; 33],
    /// A `YGK1` of purpose 1, exactly 1,784 bytes.
    pub bundle: Vec<u8>,
    pub inbox: [u8; 32],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupRecord {
    pub id: [u8; 16],
    pub name: String,
    pub description: String,
    pub own_name: String,
    /// The fallback inbox key the group's log gives for this person (section 3.3, v1.4). It sits
    /// straight after the own name; never all zero bytes.
    pub own_fallback: [u8; 32],
    pub heads: Vec<[u8; 32]>,
    pub rendezvous: Vec<Rendezvous>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tab {
    pub name: String,
    pub chats: Vec<ChatRef>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Body {
    /// `flags` is `0` when true (friend records carry pair secrets), `1` when false.
    pub pair_secrets: bool,
    pub created_ms: u64,
    pub counter: u64,
    pub epoch: u64,
    pub backup_id: [u8; 16],
    pub identity_public: [u8; 33],
    pub identity_private: [u8; 32],
    pub name: String,
    pub photo: Vec<u8>,
    pub hide_names: bool,
    pub friends: Vec<Friend>,
    pub groups: Vec<GroupRecord>,
    pub pins: Vec<ChatRef>,
    pub archived: Vec<ChatRef>,
    pub mutes: Vec<(ChatRef, u64)>,
    pub tabs: Vec<Tab>,
}

/// A validated body, and how many chat references were dropped for naming a chat that is not in it.
#[derive(Debug, PartialEq, Eq)]
pub struct Parsed {
    pub body: Body,
    pub dropped_refs: u32,
}

// ---------------------------------------------------------------------------------------------
// Writing

struct Writer(Vec<u8>);

impl Writer {
    fn u8(&mut self, v: u8) {
        self.0.push(v);
    }
    fn u16(&mut self, v: u16) {
        self.0.extend_from_slice(&v.to_be_bytes());
    }
    fn u32(&mut self, v: u32) {
        self.0.extend_from_slice(&v.to_be_bytes());
    }
    fn u64(&mut self, v: u64) {
        self.0.extend_from_slice(&v.to_be_bytes());
    }
    fn raw(&mut self, v: &[u8]) {
        self.0.extend_from_slice(v);
    }
    fn short(&mut self, s: &str) {
        self.u8(s.len() as u8);
        self.raw(s.as_bytes());
    }
    fn chat(&mut self, c: &ChatRef) {
        match c {
            ChatRef::Friend(id) => {
                self.u8(1);
                self.raw(id);
            }
            ChatRef::Group(id) => {
                self.u8(2);
                self.raw(id);
            }
        }
    }
}

impl Body {
    /// The padded body. Every rule of the reader is checked by reading the result back, so the
    /// writer can never produce a body its own reader refuses. Refuses a body over 2,097,152
    /// bytes with [`Refused::TooLarge`]; it never drops a group to fit.
    pub fn encode(&self) -> Result<Vec<u8>, Refused> {
        // Counts that the single-byte and two-byte length fields cannot hold are refused first,
        // so nothing is silently cut.
        if self.name.len() > NAME_MAX
            || self.photo.len() > PHOTO_MAX
            || self.friends.len() > FRIENDS_MAX
            || self.groups.len() > GROUPS_MAX
            || self.pins.len() > PINS_MAX
            || self.archived.len() > LIST_MAX
            || self.mutes.len() > LIST_MAX
            || self.tabs.len() > TABS_MAX
        {
            return Err(Refused::Count);
        }
        let mut w = Writer(Vec::new());
        w.raw(TAG);
        w.u8(VERSION);
        w.u8(if self.pair_secrets { 0 } else { 1 });
        w.u64(self.created_ms);
        w.u64(self.counter);
        w.u64(self.epoch);
        w.raw(&self.backup_id);
        w.raw(&self.identity_public);
        w.raw(&self.identity_private);
        w.short(&self.name);
        w.u32(self.photo.len() as u32);
        w.raw(&self.photo);
        w.u8(u8::from(self.hide_names));
        w.u16(self.friends.len() as u16);
        for f in &self.friends {
            if f.name.len() > NAME_MAX {
                return Err(Refused::Text);
            }
            w.raw(&f.identity);
            w.short(&f.name);
            w.u8(u8::from(f.verified));
            w.u64(f.paired_at);
            match (&f.pair, self.pair_secrets) {
                (Some(p), true) => {
                    w.raw(&p.secret);
                    w.u64(p.week);
                }
                (None, false) => {}
                _ => return Err(Refused::Inconsistent),
            }
        }
        w.u16(self.groups.len() as u16);
        for g in &self.groups {
            if g.name.len() > NAME_MAX
                || g.description.len() > DESCRIPTION_MAX
                || g.own_name.len() > NAME_MAX
                || g.heads.len() > HEADS_MAX
                || g.rendezvous.len() > RENDEZVOUS_MAX
            {
                return Err(Refused::Count);
            }
            w.raw(&g.id);
            w.short(&g.name);
            w.u16(g.description.len() as u16);
            w.raw(g.description.as_bytes());
            if g.own_fallback == [0u8; 32] {
                return Err(Refused::FallbackKey);
            }
            w.short(&g.own_name);
            w.raw(&g.own_fallback);
            w.u8(g.heads.len() as u8);
            for h in &g.heads {
                w.raw(h);
            }
            w.u8(g.rendezvous.len() as u8);
            for r in &g.rendezvous {
                w.raw(&r.member);
                w.raw(&r.bundle);
                w.raw(&r.inbox);
            }
        }
        w.u8(self.pins.len() as u8);
        for c in &self.pins {
            w.chat(c);
        }
        w.u16(self.archived.len() as u16);
        for c in &self.archived {
            w.chat(c);
        }
        w.u16(self.mutes.len() as u16);
        for (c, until) in &self.mutes {
            w.chat(c);
            w.u64(*until);
        }
        w.u8(self.tabs.len() as u8);
        for t in &self.tabs {
            if t.name.len() > TAB_NAME_MAX || t.chats.len() > LIST_MAX {
                return Err(Refused::Count);
            }
            w.short(&t.name);
            w.u16(t.chats.len() as u16);
            for c in &t.chats {
                w.chat(c);
            }
        }
        let fixed = w.0.len() + 2;
        let pad = (PAD_STEP - fixed % PAD_STEP) % PAD_STEP;
        w.u16(pad as u16);
        w.0.resize(w.0.len() + pad, 0);
        if w.0.len() > BODY_MAX {
            return Err(Refused::TooLarge);
        }
        let out = w.0;
        // The writer's own rules are the reader's. A body that does not read back is refused.
        let back = Self::decode(&out)?;
        if back.body != *self || back.dropped_refs != 0 {
            return Err(Refused::Inconsistent);
        }
        Ok(out)
    }
}

// ---------------------------------------------------------------------------------------------
// Reading

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], Refused> {
        if self.0.len() < n {
            return Err(Refused::Truncated);
        }
        let (head, rest) = self.0.split_at(n);
        self.0 = rest;
        Ok(head)
    }
    fn array<const N: usize>(&mut self) -> Result<[u8; N], Refused> {
        Ok(self.take(N)?.try_into().expect("N bytes"))
    }
    fn u8(&mut self) -> Result<u8, Refused> {
        Ok(self.take(1)?[0])
    }
    fn u16(&mut self) -> Result<u16, Refused> {
        Ok(u16::from_be_bytes(self.array()?))
    }
    fn u32(&mut self) -> Result<u32, Refused> {
        Ok(u32::from_be_bytes(self.array()?))
    }
    fn u64(&mut self) -> Result<u64, Refused> {
        Ok(u64::from_be_bytes(self.array()?))
    }
    fn flag(&mut self) -> Result<bool, Refused> {
        match self.u8()? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(Refused::Flags),
        }
    }
    /// A count that must be at most `max` and must fit in what remains at `min_each` bytes each.
    fn count(&mut self, wide: usize, max: usize, min_each: usize) -> Result<usize, Refused> {
        let n = match wide {
            1 => usize::from(self.u8()?),
            _ => usize::from(self.u16()?),
        };
        if n > max {
            return Err(Refused::Count);
        }
        if n.checked_mul(min_each)
            .is_none_or(|need| need > self.0.len())
        {
            return Err(Refused::Truncated);
        }
        Ok(n)
    }
    fn text(
        &mut self,
        len: usize,
        min: usize,
        max: usize,
        newline: bool,
    ) -> Result<String, Refused> {
        if len < min || len > max {
            return Err(Refused::Text);
        }
        let s = std::str::from_utf8(self.take(len)?).map_err(|_| Refused::Text)?;
        if s.chars().any(|c| c.is_control() && !(newline && c == '\n')) {
            return Err(Refused::Text);
        }
        Ok(s.to_owned())
    }
    fn short(&mut self, min: usize, max: usize) -> Result<String, Refused> {
        let n = usize::from(self.u8()?);
        self.text(n, min, max, false)
    }
    fn chat(&mut self) -> Result<ChatRef, Refused> {
        match self.u8()? {
            1 => Ok(ChatRef::Friend(self.array()?)),
            2 => Ok(ChatRef::Group(self.array()?)),
            _ => Err(Refused::ChatKind),
        }
    }
}

fn week_of(ms: u64) -> u64 {
    ms / WEEK_MS
}

impl Body {
    /// Parses a complete padded body. Nothing is applied and no network is used.
    pub fn decode(bytes: &[u8]) -> Result<Parsed, Refused> {
        if bytes.len() > BODY_MAX {
            return Err(Refused::TooLarge);
        }
        let mut r = Reader(bytes);
        if &r.array::<4>()? != TAG {
            return Err(Refused::Tag);
        }
        if r.u8()? != VERSION {
            return Err(Refused::Version);
        }
        let pair_secrets = match r.u8()? {
            0 => true,
            1 => false,
            _ => return Err(Refused::Flags),
        };
        let created_ms = r.u64()?;
        let counter = r.u64()?;
        let epoch = r.u64()?;
        let backup_id = r.array::<16>()?;
        let identity_public = r.array::<33>()?;
        let identity_private = r.array::<32>()?;
        let own_key = IdentityKey::decode(&identity_public).map_err(|_| Refused::Identity)?;
        let private =
            PrivateKey::deserialize(&identity_private).map_err(|_| Refused::PrivateKey)?;
        let derived = private.public_key().map_err(|_| Refused::PrivateKey)?;
        if derived.serialize().as_ref() != own_key.public_key().serialize().as_ref() {
            return Err(Refused::PrivateKey);
        }
        let name = r.short(0, NAME_MAX)?;
        let photo_len = r.u32()? as usize;
        if photo_len > PHOTO_MAX {
            return Err(Refused::Photo);
        }
        let photo = r.take(photo_len)?.to_vec();
        let hide_names = r.flag()?;

        let friend_min = 33 + 1 + 1 + 1 + 8 + if pair_secrets { 40 } else { 0 };
        let n = r.count(2, FRIENDS_MAX, friend_min)?;
        let mut friends: Vec<Friend> = Vec::with_capacity(n);
        let mut seen = BTreeSet::new();
        for _ in 0..n {
            let identity = r.array::<33>()?;
            IdentityKey::decode(&identity).map_err(|_| Refused::Identity)?;
            if identity == identity_public {
                return Err(Refused::OwnFriend);
            }
            if !seen.insert(identity) {
                return Err(Refused::Duplicate);
            }
            let name = r.short(1, NAME_MAX)?;
            let verified = r.flag()?;
            let paired_at = r.u64()?;
            let pair = if pair_secrets {
                let secret = r.array::<32>()?;
                let week = r.u64()?;
                if week > week_of(created_ms) {
                    return Err(Refused::FutureWeek);
                }
                Some(PairSecret { secret, week })
            } else {
                None
            };
            friends.push(Friend {
                identity,
                name,
                verified,
                paired_at,
                pair,
            });
        }

        // id + name len + description len + own len + own fallback key + heads + rendezvous
        let group_min = 16 + 1 + 1 + 2 + 1 + 32 + 1 + 1 + 32 + (33 + ygk1::LEN + 32);
        let n = r.count(2, GROUPS_MAX, group_min)?;
        let mut groups: Vec<GroupRecord> = Vec::with_capacity(n);
        let mut seen = BTreeSet::new();
        for _ in 0..n {
            let id = r.array::<16>()?;
            if !seen.insert(id) {
                return Err(Refused::Duplicate);
            }
            let name = r.short(1, NAME_MAX)?;
            let d = usize::from(r.u16()?);
            let description = r.text(d, 0, DESCRIPTION_MAX, true)?;
            let own_name = r.short(0, NAME_MAX)?;
            let own_fallback = r.array::<32>()?;
            if own_fallback == [0u8; 32] {
                return Err(Refused::FallbackKey);
            }
            let heads_n = usize::from(r.u8()?);
            if heads_n == 0 || heads_n > HEADS_MAX {
                return Err(Refused::Heads);
            }
            let mut heads: Vec<[u8; 32]> = Vec::with_capacity(heads_n);
            for _ in 0..heads_n {
                let h = r.array::<32>()?;
                if heads.last().is_some_and(|last| *last >= h) {
                    return Err(Refused::Heads);
                }
                heads.push(h);
            }
            let rn = usize::from(r.u8()?);
            if rn == 0 || rn > RENDEZVOUS_MAX {
                return Err(Refused::Rendezvous);
            }
            let mut rendezvous: Vec<Rendezvous> = Vec::with_capacity(rn);
            for _ in 0..rn {
                let member = r.array::<33>()?;
                let bundle = r.take(ygk1::LEN)?.to_vec();
                let inbox = r.array::<32>()?;
                IdentityKey::decode(&member).map_err(|_| Refused::Identity)?;
                if member == identity_public || rendezvous.iter().any(|x| x.member == member) {
                    return Err(Refused::Rendezvous);
                }
                let decoded =
                    Ygk1::decode_on(&bundle, Route::JoinRequest).map_err(|_| Refused::Bundle)?;
                if decoded.identity != member {
                    return Err(Refused::Bundle);
                }
                rendezvous.push(Rendezvous {
                    member,
                    bundle,
                    inbox,
                });
            }
            groups.push(GroupRecord {
                id,
                name,
                description,
                own_name,
                own_fallback,
                heads,
                rendezvous,
            });
        }

        let known: BTreeSet<ChatRef> = friends
            .iter()
            .map(|f| ChatRef::Friend(contact_id(&f.identity)))
            .chain(groups.iter().map(|g| ChatRef::Group(g.id)))
            .collect();
        let mut dropped = 0u32;
        // One list of chat references: duplicates are refused, then the unknown ones are dropped.
        let mut list = |r: &mut Reader<'_>,
                        n: usize,
                        with_end: bool|
         -> Result<Vec<(ChatRef, u64)>, Refused> {
            let mut seen = BTreeSet::new();
            let mut out = Vec::new();
            for _ in 0..n {
                let c = r.chat()?;
                let until = if with_end { r.u64()? } else { 0 };
                if !seen.insert(c) {
                    return Err(Refused::Duplicate);
                }
                if known.contains(&c) {
                    out.push((c, until));
                } else {
                    dropped = dropped.saturating_add(1);
                }
            }
            Ok(out)
        };
        let n = r.count(1, PINS_MAX, 17)?;
        let pins = list(&mut r, n, false)?
            .into_iter()
            .map(|(c, _)| c)
            .collect();
        let n = r.count(2, LIST_MAX, 17)?;
        let archived = list(&mut r, n, false)?
            .into_iter()
            .map(|(c, _)| c)
            .collect();
        let n = r.count(2, LIST_MAX, 25)?;
        let mutes = list(&mut r, n, true)?;
        let tab_n = r.count(1, TABS_MAX, 1 + 1 + 2)?;
        let mut tabs = Vec::with_capacity(tab_n);
        for _ in 0..tab_n {
            let name = r.short(1, TAB_NAME_MAX)?;
            let n = r.count(2, LIST_MAX, 17)?;
            let chats = list(&mut r, n, false)?
                .into_iter()
                .map(|(c, _)| c)
                .collect();
            tabs.push(Tab { name, chats });
        }

        let pad = usize::from(r.u16()?);
        if pad > PAD_STEP - 1 {
            return Err(Refused::Padding);
        }
        let padding = r.take(pad).map_err(|_| Refused::Padding)?;
        if padding.iter().any(|b| *b != 0) {
            return Err(Refused::Padding);
        }
        if !r.0.is_empty() {
            return Err(Refused::Trailing);
        }
        if !bytes.len().is_multiple_of(PAD_STEP) {
            return Err(Refused::Padding);
        }
        Ok(Parsed {
            body: Body {
                pair_secrets,
                created_ms,
                counter,
                epoch,
                backup_id,
                identity_public,
                identity_private,
                name,
                photo,
                hide_names,
                friends,
                groups,
                pins,
                archived,
                mutes,
                tabs,
            },
            dropped_refs: dropped,
        })
    }
}

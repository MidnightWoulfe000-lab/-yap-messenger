//! `YGM1` kinds 7 (aged item) and 8 (group scramble command), group §5a. Hop signing and
//! verification are `yap-groups`' own `AgedItem`, unchanged. The `YGM1` header around the
//! payload is not built here (slice 1 covers the payloads only).
use yap_groups::{age::MAX_HOPS, AgedItem, Hop, MemberKey};

pub const HOP_LEN: usize = 104;

#[derive(Debug, PartialEq, Eq)]
pub enum Refused {
    Truncated,
    Trailing,
    TooManyHops,
    BadSignature,
    /// Q6: the same holder appears twice in one chain.
    DuplicateHolder,
}

/// Q6: a hop's time counts only if `is_member` says its holder is a current member; the
/// membership state is the caller's.
pub fn counted_age_ms(a: &AgedItem, is_member: impl Fn(&MemberKey) -> bool) -> Result<u64, Refused> {
    a.verified_age_ms(is_member).map_err(|_| Refused::BadSignature)
}

pub fn encode_hops(hops: &[Hop]) -> Vec<u8> {
    let mut o = Vec::new();
    for h in hops {
        o.extend_from_slice(&h.holder.0);
        o.extend_from_slice(&h.held_ms.to_be_bytes());
        o.extend_from_slice(&h.signature);
    }
    o
}

fn decode_hops(count: usize, b: &[u8]) -> Result<Vec<Hop>, Refused> {
    if count > MAX_HOPS {
        return Err(Refused::TooManyHops);
    }
    if b.len() < count * HOP_LEN {
        return Err(Refused::Truncated);
    }
    if b.len() > count * HOP_LEN {
        return Err(Refused::Trailing);
    }
    let hops: Vec<Hop> = b
        .chunks(HOP_LEN)
        .map(|c| Hop {
            holder: MemberKey(c[..32].try_into().unwrap()),
            held_ms: u64::from_be_bytes(c[32..40].try_into().unwrap()),
            signature: c[40..].try_into().unwrap(),
        })
        .collect();
    for (i, h) in hops.iter().enumerate() {
        if hops[..i].iter().any(|g| g.holder == h.holder) {
            return Err(Refused::DuplicateHolder);
        }
    }
    Ok(hops)
}

/// Kind 7 body: item hash (32), hop count (1), hops.
pub fn encode_kind7(a: &AgedItem) -> Vec<u8> {
    let mut o = a.item.to_vec();
    o.push(a.hops.len() as u8);
    o.extend(encode_hops(&a.hops));
    o
}

/// Decodes and checks every hop signature (whether a hop's time counts is the caller's rule).
pub fn decode_kind7(b: &[u8]) -> Result<AgedItem, Refused> {
    if b.len() < 33 {
        return Err(Refused::Truncated);
    }
    let item: [u8; 32] = b[..32].try_into().unwrap();
    let a = AgedItem { item, hops: decode_hops(b[32] as usize, &b[33..])? };
    a.verified_age_ms(|_| true).map_err(|_| Refused::BadSignature)?;
    Ok(a)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Kind8 {
    pub command_id: [u8; 16],
    pub target: [u8; 32],
    pub group: [u8; 16],
    pub revocation: [u8; 32],
    pub hops: Vec<Hop>,
}

pub fn encode_kind8(k: &Kind8) -> Vec<u8> {
    let mut o = k.command_id.to_vec();
    o.extend_from_slice(&k.target);
    o.extend_from_slice(&k.group);
    o.extend_from_slice(&k.revocation);
    o.push(k.hops.len() as u8);
    o.extend(encode_hops(&k.hops));
    o
}

/// The hops sign `ScrambleCommand::hash()` (trigger tag 2), which the caller supplies.
pub fn decode_kind8(b: &[u8], item_hash: impl Fn(&Kind8) -> [u8; 32]) -> Result<Kind8, Refused> {
    if b.len() < 97 {
        return Err(Refused::Truncated);
    }
    let k = Kind8 {
        command_id: b[..16].try_into().unwrap(),
        target: b[16..48].try_into().unwrap(),
        group: b[48..64].try_into().unwrap(),
        revocation: b[64..96].try_into().unwrap(),
        hops: decode_hops(b[96] as usize, &b[97..])?,
    };
    AgedItem { item: item_hash(&k), hops: k.hops.clone() }
        .verified_age_ms(|_| true)
        .map_err(|_| Refused::BadSignature)?;
    Ok(k)
}

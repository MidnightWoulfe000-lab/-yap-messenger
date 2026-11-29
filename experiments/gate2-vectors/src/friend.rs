//! Friend request, accept and route binding (encrypted pairing §5, "Exact layouts").
use libsignal_protocol::{IdentityKey, IdentityKeyPair};
use rand::{rngs::OsRng, TryRngCore};
use sha2::{Digest, Sha256};

#[derive(Debug, PartialEq, Eq)]
pub enum Refused {
    Truncated,
    Trailing,
    Version,
    NameLength,
    NameUtf8,
    BundleFlag,
    Identity,
    BadSignature,
    /// Q3: created >= expires, expires != created + 7 days.
    Times,
    /// Q3: requester == recipient.
    SamePeer,
    /// Q4: the carried bundle is too short to hold, or holds a different, identity key than the sender's.
    BundleIdentity,
}

pub const SEVEN_DAYS_MS: u64 = 7 * 24 * 3600 * 1000;

/// Q4: cheap check only (a broken bundle is caught when it is used, Q8): bytes 13..46 of a
/// `YGK1` record are its identity key and must be the sender's.
fn bundle_identity_ok(bundle: &Option<Vec<u8>>, sender: &[u8; 33]) -> bool {
    match bundle {
        None => true,
        Some(b) => b.len() >= 46 && &b[13..46] == sender,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub request_id: [u8; 16],
    pub requester: [u8; 33],
    pub recipient: [u8; 33],
    pub name: String,
    pub start_week: u64,
    pub created_ms: u64,
    pub expires_ms: u64,
    pub pair_secret: [u8; 32],
    pub bundle: Option<Vec<u8>>,
    pub signature: [u8; 64],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Accept {
    pub request_id: [u8; 16],
    pub requester: [u8; 33],
    pub recipient: [u8; 33],
    pub name: String,
    pub expires_ms: u64,
    pub bundle: Option<Vec<u8>>,
    pub signature: [u8; 64],
}

struct R<'a>(&'a [u8]);
impl<'a> R<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], Refused> {
        if self.0.len() < n {
            return Err(Refused::Truncated);
        }
        let (a, b) = self.0.split_at(n);
        self.0 = b;
        Ok(a)
    }
    fn arr<const N: usize>(&mut self) -> Result<[u8; N], Refused> {
        Ok(self.take(N)?.try_into().unwrap())
    }
    fn u64(&mut self) -> Result<u64, Refused> {
        Ok(u64::from_be_bytes(self.arr()?))
    }
    fn name(&mut self) -> Result<String, Refused> {
        let n = self.take(1)?[0] as usize;
        if n > 64 {
            return Err(Refused::NameLength);
        }
        String::from_utf8(self.take(n)?.to_vec()).map_err(|_| Refused::NameUtf8)
    }
    fn bundle(&mut self) -> Result<Option<Vec<u8>>, Refused> {
        match self.take(1)?[0] {
            0 => Ok(None),
            1 => {
                let n = u16::from_be_bytes(self.arr()?) as usize;
                Ok(Some(self.take(n)?.to_vec()))
            }
            _ => Err(Refused::BundleFlag),
        }
    }
}

fn put_name(o: &mut Vec<u8>, name: &str) {
    assert!(name.len() <= 64);
    o.push(name.len() as u8);
    o.extend_from_slice(name.as_bytes());
}
fn put_bundle(o: &mut Vec<u8>, b: &Option<Vec<u8>>) {
    match b {
        None => o.push(0),
        Some(b) => {
            o.push(1);
            o.extend_from_slice(&(b.len() as u16).to_be_bytes());
            o.extend_from_slice(b);
        }
    }
}

fn secret_digest(secret: &[u8; 32]) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(b"Yap friend secret v1\0");
    h.update(secret);
    h.finalize().into()
}

impl Request {
    fn body(&self, secret_field: &[u8; 32]) -> Vec<u8> {
        let mut o = vec![1u8];
        o.extend_from_slice(&self.request_id);
        o.extend_from_slice(&self.requester);
        o.extend_from_slice(&self.recipient);
        put_name(&mut o, &self.name);
        o.extend_from_slice(&self.start_week.to_be_bytes());
        o.extend_from_slice(&self.created_ms.to_be_bytes());
        o.extend_from_slice(&self.expires_ms.to_be_bytes());
        o.extend_from_slice(secret_field);
        put_bundle(&mut o, &self.bundle);
        o
    }
    pub fn signed_input(&self) -> Vec<u8> {
        let mut o = b"Yap friend request v1\0".to_vec();
        o.extend(self.body(&secret_digest(&self.pair_secret)));
        o
    }
    pub fn encode(&self) -> Vec<u8> {
        let mut o = self.body(&self.pair_secret);
        o.extend_from_slice(&self.signature);
        o
    }
    pub fn sign(mut self, id: &IdentityKeyPair) -> Self {
        self.signature = id.private_key().calculate_signature(&self.signed_input(), &mut OsRng.unwrap_err()).unwrap().as_ref().try_into().unwrap();
        self
    }
    /// Layout checks plus signature under the `requester` key in the message.
    pub fn decode(b: &[u8]) -> Result<Self, Refused> {
        let mut r = R(b);
        if r.take(1)?[0] != 1 {
            return Err(Refused::Version);
        }
        let m = Self {
            request_id: r.arr()?,
            requester: r.arr()?,
            recipient: r.arr()?,
            name: r.name()?,
            start_week: r.u64()?,
            created_ms: r.u64()?,
            expires_ms: r.u64()?,
            pair_secret: r.arr()?,
            bundle: r.bundle()?,
            signature: r.arr()?,
        };
        if !r.0.is_empty() {
            return Err(Refused::Trailing);
        }
        if m.created_ms >= m.expires_ms || m.expires_ms - m.created_ms != SEVEN_DAYS_MS {
            return Err(Refused::Times);
        }
        if m.requester == m.recipient {
            return Err(Refused::SamePeer);
        }
        if !bundle_identity_ok(&m.bundle, &m.requester) {
            return Err(Refused::BundleIdentity);
        }
        let ik = IdentityKey::decode(&m.requester).map_err(|_| Refused::Identity)?;
        if !ik.public_key().verify_signature(&m.signed_input(), &m.signature) {
            return Err(Refused::BadSignature);
        }
        Ok(m)
    }
}

impl Accept {
    fn body(&self) -> Vec<u8> {
        let mut o = vec![1u8];
        o.extend_from_slice(&self.request_id);
        o.extend_from_slice(&self.requester);
        o.extend_from_slice(&self.recipient);
        put_name(&mut o, &self.name);
        o.extend_from_slice(&self.expires_ms.to_be_bytes());
        put_bundle(&mut o, &self.bundle);
        o
    }
    pub fn signed_input(&self) -> Vec<u8> {
        let mut o = b"Yap friend accept v1\0".to_vec();
        o.extend(self.body());
        o
    }
    pub fn encode(&self) -> Vec<u8> {
        let mut o = self.body();
        o.extend_from_slice(&self.signature);
        o
    }
    pub fn sign(mut self, id: &IdentityKeyPair) -> Self {
        self.signature = id.private_key().calculate_signature(&self.signed_input(), &mut OsRng.unwrap_err()).unwrap().as_ref().try_into().unwrap();
        self
    }
    /// Signature is checked under the `recipient` key in the message.
    pub fn decode(b: &[u8]) -> Result<Self, Refused> {
        let mut r = R(b);
        if r.take(1)?[0] != 1 {
            return Err(Refused::Version);
        }
        let m = Self {
            request_id: r.arr()?,
            requester: r.arr()?,
            recipient: r.arr()?,
            name: r.name()?,
            expires_ms: r.u64()?,
            bundle: r.bundle()?,
            signature: r.arr()?,
        };
        if !r.0.is_empty() {
            return Err(Refused::Trailing);
        }
        if !bundle_identity_ok(&m.bundle, &m.recipient) {
            return Err(Refused::BundleIdentity);
        }
        let ik = IdentityKey::decode(&m.recipient).map_err(|_| Refused::Identity)?;
        if !ik.public_key().verify_signature(&m.signed_input(), &m.signature) {
            return Err(Refused::BadSignature);
        }
        Ok(m)
    }
}

/// Start of the authenticated plaintext of kind 03/04: 23 ASCII bytes, request ID, expires.
pub fn route_binding(request_id: &[u8; 16], expires_ms: u64) -> Vec<u8> {
    let mut o = b"Yap friend bootstrap v1".to_vec();
    o.extend_from_slice(request_id);
    o.extend_from_slice(&expires_ms.to_be_bytes());
    o
}

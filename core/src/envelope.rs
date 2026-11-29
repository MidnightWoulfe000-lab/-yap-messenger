//! Relay envelope, v3.1 layout (70-byte binding, 75-byte header). Ciphertext is opaque and NOT authenticated here.
use sha2::{Digest, Sha256};

pub const MAX_ENVELOPE_BYTES: usize = 65_536;
/// The immutable binding: magic and version, class, starting copies, ID, destination, hint, created, expires.
pub const BINDING_BYTES: usize = 70;
/// Binding, one mutable hop byte and a 4-byte ciphertext length.
pub const HEADER_BYTES: usize = 75;
/// Offset of the (mutable, unbound) hop byte.
pub const HOPS_AT: usize = BINDING_BYTES;
/// Magic `YAP` and version 2 (the v3.1 header).
pub const MAGIC: &[u8; 4] = b"YAP\x02";
/// Routing classes: 1 for one recipient, 2 for many.
pub const CLASS_ONE: u8 = 1;
pub const CLASS_MANY: u8 = 2;
/// Largest starting copies: 96 for class 1 (one-to-one), 255 for class 2 (group).
pub const MAX_COPIES_ONE: u8 = 96;
pub const MAX_COPIES_MANY: u8 = 255;
pub const MAX_HOPS: u8 = 8;
pub const MAX_LIFETIME_MS: u64 = 86_400_000;
pub type Token = [u8; 16];
pub type RelayKey = [u8; 48];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EnvelopeError {
    Size,
    Version,
    Length,
    Lifetime,
    Hops,
    /// A routing class other than 1 or 2.
    Class,
    /// Starting copies of 0, or above the class limit.
    Copies,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Header {
    /// 1 for one recipient, 2 for many. Part of the binding.
    pub class: u8,
    /// The copies the sender started with. Never changes; part of the binding.
    pub copies: u8,
    pub id: Token,
    pub destination: Token,
    pub sender_hint: Token,
    pub created_ms: u64,
    pub expires_ms: u64,
    pub hops: u8,
}

impl Header {
    /// Canonical immutable metadata to copy INSIDE authenticated plaintext.
    /// The crypto adapter must compare it before committing any staged state.
    pub fn binding(&self) -> [u8; BINDING_BYTES] {
        let mut bytes = [0; BINDING_BYTES];
        bytes[..4].copy_from_slice(MAGIC);
        bytes[4] = self.class;
        bytes[5] = self.copies;
        bytes[6..22].copy_from_slice(&self.id);
        bytes[22..38].copy_from_slice(&self.destination);
        bytes[38..54].copy_from_slice(&self.sender_hint);
        bytes[54..62].copy_from_slice(&self.created_ms.to_be_bytes());
        bytes[62..70].copy_from_slice(&self.expires_ms.to_be_bytes());
        bytes
    }

    /// A class other than 1 or 2, or starting copies of 0 or above the class limit, is refused.
    pub fn check_class(&self) -> Result<(), EnvelopeError> {
        let max = match self.class {
            CLASS_ONE => MAX_COPIES_ONE,
            CLASS_MANY => MAX_COPIES_MANY,
            _ => return Err(EnvelopeError::Class),
        };
        if self.copies == 0 || self.copies > max {
            return Err(EnvelopeError::Copies);
        }
        Ok(())
    }
}

/// Construction validates bounds, not identity, encryption or authenticity.
/// The caller must generate random IDs/tokens and supply real ciphertext.
#[derive(Clone, PartialEq, Eq)]
pub struct Envelope {
    header: Header,
    ciphertext: Vec<u8>,
}

impl Envelope {
    pub fn new(header: Header, ciphertext: Vec<u8>) -> Result<Self, EnvelopeError> {
        if ciphertext.is_empty() || ciphertext.len() > MAX_ENVELOPE_BYTES - HEADER_BYTES {
            return Err(EnvelopeError::Size);
        }
        header.check_class()?;
        if header.hops > MAX_HOPS {
            return Err(EnvelopeError::Hops);
        }
        if header.expires_ms <= header.created_ms
            || header.expires_ms - header.created_ms > MAX_LIFETIME_MS
        {
            return Err(EnvelopeError::Lifetime);
        }
        Ok(Self { header, ciphertext })
    }

    pub fn header(&self) -> Header {
        self.header
    }
    pub fn ciphertext(&self) -> &[u8] {
        &self.ciphertext
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(HEADER_BYTES + self.ciphertext.len());
        out.extend_from_slice(&self.header.binding());
        out.push(self.header.hops);
        out.extend_from_slice(&(self.ciphertext.len() as u32).to_be_bytes());
        out.extend_from_slice(&self.ciphertext);
        out
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, EnvelopeError> {
        if bytes.len() <= HEADER_BYTES || bytes.len() > MAX_ENVELOPE_BYTES {
            return Err(EnvelopeError::Size);
        }
        if &bytes[..4] != MAGIC {
            return Err(EnvelopeError::Version);
        }
        let length =
            u32::from_be_bytes(bytes[HOPS_AT + 1..HEADER_BYTES].try_into().unwrap()) as usize;
        if length != bytes.len() - HEADER_BYTES {
            return Err(EnvelopeError::Length);
        }
        Self::new(
            Header {
                class: bytes[4],
                copies: bytes[5],
                id: bytes[6..22].try_into().unwrap(),
                destination: bytes[22..38].try_into().unwrap(),
                sender_hint: bytes[38..54].try_into().unwrap(),
                created_ms: u64::from_be_bytes(bytes[54..62].try_into().unwrap()),
                expires_ms: u64::from_be_bytes(bytes[62..70].try_into().unwrap()),
                hops: bytes[HOPS_AT],
            },
            bytes[HEADER_BYTES..].to_vec(),
        )
    }

    /// Digest ALL immutable bytes. Mutating any outer metadata cannot poison the
    /// genuine copy's cache entry. The mutable hop byte is the only exclusion.
    pub fn relay_key(&self) -> RelayKey {
        let mut canonical = self.encode();
        canonical[HOPS_AT] = 0;
        let mut hash = Sha256::new();
        hash.update(b"Yap relay envelope v1\0");
        hash.update(canonical);
        let mut key = [0; 48];
        key[..16].copy_from_slice(&self.header.id);
        key[16..].copy_from_slice(&hash.finalize());
        key
    }

    pub fn forwarded(&self) -> Option<Self> {
        let hops = self.header.hops.checked_sub(1)?;
        let mut next = self.clone();
        next.header.hops = hops;
        Some(next)
    }
}

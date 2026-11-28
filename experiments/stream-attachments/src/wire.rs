//! Gate 5 (B9) byte layouts: the `YAM1` manifest (attachments-v1 section 1), the
//! `0x02` attachment piece inside the outer wrapper (group-encryption section 5a)
//! and the group label (group-encryption section 3.4). Written only to make test
//! vectors. Not linked into the app. Not reviewed.
//!
//! Where a proposal is silent this code does NOT choose: it checks only what the
//! text states, and each gap is listed in `README.md` under "Open questions".

use hmac::{Hmac, Mac};
use sha2::Sha256;

pub const TAG: &[u8; 4] = b"YAM1";
pub const KIND_PHOTO: u8 = 1;
pub const KIND_VOICE: u8 = 2;
pub const KIND_FILE: u8 = 3;
pub const CLASS_SMALL: u8 = 1;
pub const CLASS_BIG: u8 = 2;
pub const MAX_THUMB: usize = 4_096;
pub const MAX_MIME: usize = 127;
/// Offset of the kind byte: 4 + 16 + 32 + 19.
pub const KIND_AT: usize = 71;
/// Fixed part: everything up to and including the thumbnail length.
pub const FIXED: usize = 131;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Yam1 {
    pub id: [u8; 16],
    pub key: [u8; 32],
    pub nonce: [u8; 19],
    pub kind: u8,
    pub class: u8,
    pub plaintext_size: u64,
    pub encrypted_size: u64,
    pub segments: u32,
    pub sha256: [u8; 32],
    pub voice_ms: u32,
    pub thumb: Vec<u8>,
    pub name: String,
    pub mime: String,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Bad {
    Truncated,
    Tag,
    UnknownKind,
    UnknownClass,
    BigRefused,
    ThumbTooLong,
    MimeTooLong,
    NameTooLong,
    /// Thumbnail bytes on a non-photo manifest (approved answer Q2).
    ThumbNotPhoto,
    /// Non-zero voice length on a non-voice manifest (Q2).
    VoiceLengthNotVoice,
    /// Size class 1 (small) with an encrypted size over 262,144 (Q2).
    TooBigForSmall,
    NameNotUtf8,
    MimeNotAscii,
    Trailing,
}

impl Yam1 {
    /// Approved answer Q2: refuse what is not allowed, so one manifest has one encoding.
    fn check_kind_fields(&self) -> Result<(), Bad> {
        if self.kind != KIND_PHOTO && !self.thumb.is_empty() {
            return Err(Bad::ThumbNotPhoto);
        }
        if self.kind != KIND_VOICE && self.voice_ms != 0 {
            return Err(Bad::VoiceLengthNotVoice);
        }
        if self.class == CLASS_SMALL && self.encrypted_size > u64::from(SMALL_MAX_ENCRYPTED) {
            return Err(Bad::TooBigForSmall);
        }
        Ok(())
    }

    pub fn encode(&self) -> Result<Vec<u8>, Bad> {
        self.check_kind_fields()?;
        if self.thumb.len() > MAX_THUMB {
            return Err(Bad::ThumbTooLong);
        }
        if self.name.len() > 255 {
            return Err(Bad::NameTooLong);
        }
        if self.mime.len() > MAX_MIME {
            return Err(Bad::MimeTooLong);
        }
        let mut v = TAG.to_vec();
        v.extend_from_slice(&self.id);
        v.extend_from_slice(&self.key);
        v.extend_from_slice(&self.nonce);
        v.push(self.kind);
        v.push(self.class);
        v.extend_from_slice(&self.plaintext_size.to_be_bytes());
        v.extend_from_slice(&self.encrypted_size.to_be_bytes());
        v.extend_from_slice(&self.segments.to_be_bytes());
        v.extend_from_slice(&self.sha256);
        v.extend_from_slice(&self.voice_ms.to_be_bytes());
        v.extend_from_slice(&(self.thumb.len() as u16).to_be_bytes());
        v.extend_from_slice(&self.thumb);
        v.push(self.name.len() as u8);
        v.extend_from_slice(self.name.as_bytes());
        v.push(self.mime.len() as u8);
        v.extend_from_slice(self.mime.as_bytes());
        Ok(v)
    }

    /// Decode a whole body. This is also what a `YEP1` kind `05` body or a `YGM1`
    /// kind 2 payload is: self-delimiting, so any byte left over is refused.
    pub fn decode(b: &[u8]) -> Result<Yam1, Bad> {
        let mut r = Reader(b);
        if r.take(4)? != TAG {
            return Err(Bad::Tag);
        }
        let id = r.arr::<16>()?;
        let key = r.arr::<32>()?;
        let nonce = r.arr::<19>()?;
        let kind = r.arr::<1>()?[0];
        let class = r.arr::<1>()?[0];
        let plaintext_size = u64::from_be_bytes(r.arr()?);
        let encrypted_size = u64::from_be_bytes(r.arr()?);
        let segments = u32::from_be_bytes(r.arr()?);
        let sha256 = r.arr::<32>()?;
        let voice_ms = u32::from_be_bytes(r.arr()?);
        let tl = u16::from_be_bytes(r.arr()?) as usize;
        if tl > MAX_THUMB {
            return Err(Bad::ThumbTooLong);
        }
        let thumb = r.take(tl)?.to_vec();
        let nl = r.arr::<1>()?[0] as usize;
        let name = std::str::from_utf8(r.take(nl)?)
            .map_err(|_| Bad::NameNotUtf8)?
            .to_string();
        let ml = r.arr::<1>()?[0] as usize;
        if ml > MAX_MIME {
            return Err(Bad::MimeTooLong);
        }
        let mime_b = r.take(ml)?;
        if !mime_b.is_ascii() {
            return Err(Bad::MimeNotAscii);
        }
        let mime = String::from_utf8(mime_b.to_vec()).unwrap();
        if !r.0.is_empty() {
            return Err(Bad::Trailing);
        }
        if !(1..=3).contains(&kind) {
            return Err(Bad::UnknownKind);
        }
        match class {
            CLASS_SMALL => {}
            CLASS_BIG => return Err(Bad::BigRefused),
            _ => return Err(Bad::UnknownClass),
        }
        let m = Yam1 {
            id,
            key,
            nonce,
            kind,
            class,
            plaintext_size,
            encrypted_size,
            segments,
            sha256,
            voice_ms,
            thumb,
            name,
            mime,
        };
        m.check_kind_fields()?;
        Ok(m)
    }

    /// The segmenting equations from section 1, on the manifest's own numbers.
    pub fn equations_hold(&self) -> bool {
        let n = self.plaintext_size;
        let count = n.div_ceil(65_536).max(1);
        u64::from(self.segments) == count && self.encrypted_size == n + 16 * count
    }
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], Bad> {
        if self.0.len() < n {
            return Err(Bad::Truncated);
        }
        let (a, b) = self.0.split_at(n);
        self.0 = b;
        Ok(a)
    }
    fn arr<const N: usize>(&mut self) -> Result<[u8; N], Bad> {
        Ok(self.take(N)?.try_into().unwrap())
    }
}

// ---- content type byte and attachment piece (group section 5a) ----

pub const CT_LIBSIGNAL: u8 = 0x01;
pub const CT_PIECE: u8 = 0x02;
pub const PIECE_MAX_BYTES: usize = 60 * 1024;
pub const SMALL_MAX_ENCRYPTED: u32 = 262_144;

/// The outer-layer kinds as group-encryption section 5a words them. NOTE: the older
/// `experiments/outer-layer-vectors` uses `0x01` group and `0x02` pair, which does
/// not match this; see the README's open questions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OuterKind {
    Group = 0x01,
    Inbox = 0x02,
    Contact = 0x03,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Piece {
    pub id: [u8; 16],
    pub offset: u32,
    pub total: u32,
    pub bytes: Vec<u8>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum BadPiece {
    Empty,
    /// A piece with no bytes carries nothing (approved answer Q3).
    ZeroLength,
    /// The piece's total differs from the manifest's encrypted size (Q3).
    TotalMismatch,
    /// Not `0x02`. (`0x01`, a libsignal message, takes the ordinary path.)
    NotAPiece(u8),
    NotAllowedHere,
    Truncated,
    TooBig,
    OutOfRange,
}

impl Piece {
    pub fn encode(&self) -> Vec<u8> {
        let mut v = vec![CT_PIECE];
        v.extend_from_slice(&self.id);
        v.extend_from_slice(&self.offset.to_be_bytes());
        v.extend_from_slice(&self.total.to_be_bytes());
        v.extend_from_slice(&self.bytes);
        v
    }

    /// `plaintext` is what comes out of the outer layer; `kind` is the outer kind it
    /// came under; `in_batch` is whether it sat inside a `YGB1` batch.
    pub fn decode(plaintext: &[u8], kind: OuterKind, in_batch: bool) -> Result<Piece, BadPiece> {
        let ct = *plaintext.first().ok_or(BadPiece::Empty)?;
        if ct != CT_PIECE {
            return Err(BadPiece::NotAPiece(ct));
        }
        if in_batch || !matches!(kind, OuterKind::Group | OuterKind::Contact) {
            return Err(BadPiece::NotAllowedHere);
        }
        if plaintext.len() < 25 {
            return Err(BadPiece::Truncated);
        }
        let id = plaintext[1..17].try_into().unwrap();
        let offset = u32::from_be_bytes(plaintext[17..21].try_into().unwrap());
        let total = u32::from_be_bytes(plaintext[21..25].try_into().unwrap());
        let bytes = plaintext[25..].to_vec();
        if bytes.len() > PIECE_MAX_BYTES || total > SMALL_MAX_ENCRYPTED {
            return Err(BadPiece::TooBig);
        }
        if bytes.is_empty() {
            return Err(BadPiece::ZeroLength);
        }
        match offset.checked_add(bytes.len() as u32) {
            Some(end) if end <= total => {}
            _ => return Err(BadPiece::OutOfRange),
        }
        Ok(Piece { id, offset, total, bytes })
    }
}

impl Piece {
    /// Once the manifest is known (a held piece's claimed total is not trusted before
    /// then), the piece's total must equal the manifest's encrypted size (Q3).
    pub fn check_manifest(&self, m: &Yam1) -> Result<(), BadPiece> {
        if u64::from(self.total) != m.encrypted_size {
            return Err(BadPiece::TotalMismatch);
        }
        Ok(())
    }
}

// ---- group label (group section 3.4) ----

pub fn group_label(label_key: &[u8; 32], group_id: &[u8; 16], created_ms: u64) -> [u8; 16] {
    let hour = created_ms / 3_600_000;
    let mut m = Hmac::<Sha256>::new_from_slice(label_key).unwrap();
    m.update(b"Yap group label v1");
    m.update(&[0x00]);
    m.update(group_id);
    m.update(&hour.to_be_bytes());
    m.finalize().into_bytes()[..16].try_into().unwrap()
}

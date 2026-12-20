//! Attachments (attachments-v1): STREAM encryption of a file in 65,536-byte segments, the `YAM1`
//! manifest and the `0x02` attachment piece. Ported from the gate 5 experiments
//! (`experiments/stream-attachments`), which keep the byte vectors.
//!
//! STREAM is `StreamBE32` over XChaCha20-Poly1305 from the pinned `chacha20poly1305 = 0.10.1`
//! (19-byte stream nonce, final flag carried in the nonce).

use chacha20poly1305::aead::stream::{DecryptorBE32, EncryptorBE32};
use chacha20poly1305::{KeyInit, XChaCha20Poly1305};
use sha2::{Digest, Sha256};

pub const SEGMENT: usize = 65_536;
pub const TAG: usize = 16;
pub const SMALL_MAX_ENCRYPTED: usize = 262_144;
pub const KEY_LEN: usize = 32;
pub const NONCE_LEN: usize = 19;

/// `max(1, ceil(n / 65,536))`.
pub fn segment_count(n: usize) -> usize {
    n.div_ceil(SEGMENT).max(1)
}

/// `n + 16 * count`.
pub fn encrypted_size(n: usize) -> usize {
    n + TAG * segment_count(n)
}

/// The manifest fields that the segmenting rules constrain (attachments-v1 section 1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Manifest {
    pub plaintext_size: usize,
    pub encrypted_size: usize,
    pub segment_count: usize,
    pub encrypted_sha256: [u8; 32],
}

#[derive(Debug, PartialEq, Eq)]
pub enum Refused {
    /// The manifest's own numbers do not satisfy the segmenting equations.
    ManifestEquations,
    /// The bytes are not the announced size.
    WrongSize,
    /// The bytes do not hash to the announced SHA-256.
    WrongHash,
    /// A segment failed authentication (including a wrong final flag).
    Segment(usize),
}

impl Manifest {
    pub fn new(plaintext_len: usize, encrypted: &[u8]) -> Manifest {
        Manifest {
            plaintext_size: plaintext_len,
            encrypted_size: encrypted.len(),
            segment_count: segment_count(plaintext_len),
            encrypted_sha256: Sha256::digest(encrypted).into(),
        }
    }

    /// The equations alone, before any bytes are looked at.
    pub fn equations_hold(&self) -> bool {
        self.segment_count == segment_count(self.plaintext_size)
            && self.encrypted_size == self.plaintext_size + TAG * self.segment_count
    }
}

fn cipher(key: &[u8; KEY_LEN]) -> XChaCha20Poly1305 {
    XChaCha20Poly1305::new(key.into())
}

pub fn encrypt(key: &[u8; KEY_LEN], nonce: &[u8; NONCE_LEN], plaintext: &[u8]) -> Vec<u8> {
    let mut enc = EncryptorBE32::from_aead(cipher(key), nonce.into());
    let count = segment_count(plaintext.len());
    let mut out = Vec::with_capacity(encrypted_size(plaintext.len()));
    for i in 0..count {
        let start = i * SEGMENT;
        let end = (start + SEGMENT).min(plaintext.len());
        let chunk = &plaintext[start..end];
        if i + 1 == count {
            out.extend(enc.encrypt_last(chunk).expect("encrypt last"));
            return out;
        }
        out.extend(enc.encrypt_next(chunk).expect("encrypt next"));
    }
    unreachable!()
}

/// Receiver side: check the manifest, then decrypt using only the manifest's count to
/// decide which segment is last, as the proposal says.
pub fn decrypt(
    key: &[u8; KEY_LEN],
    nonce: &[u8; NONCE_LEN],
    manifest: &Manifest,
    encrypted: &[u8],
) -> Result<Vec<u8>, Refused> {
    if !manifest.equations_hold() {
        return Err(Refused::ManifestEquations);
    }
    if encrypted.len() != manifest.encrypted_size {
        return Err(Refused::WrongSize);
    }
    if Sha256::digest(encrypted).as_slice() != manifest.encrypted_sha256 {
        return Err(Refused::WrongHash);
    }
    decrypt_segments(key, nonce, manifest.segment_count, encrypted)
}

/// Segment decryption alone (no size or hash gate), so tests can show the final flag
/// does its own work when the other checks are bypassed.
pub fn decrypt_segments(
    key: &[u8; KEY_LEN],
    nonce: &[u8; NONCE_LEN],
    count: usize,
    encrypted: &[u8],
) -> Result<Vec<u8>, Refused> {
    let mut dec = DecryptorBE32::from_aead(cipher(key), nonce.into());
    let full = SEGMENT + TAG;
    let mut out = Vec::new();
    for i in 0..count {
        let start = i * full;
        if start > encrypted.len() {
            return Err(Refused::Segment(i));
        }
        let last = i + 1 == count;
        let end = if last { encrypted.len() } else { start + full };
        if end > encrypted.len() || (last && end - start > full) {
            return Err(Refused::Segment(i));
        }
        let seg = &encrypted[start..end];
        if last {
            return match dec.decrypt_last(seg) {
                Ok(p) => {
                    out.extend(p);
                    Ok(out)
                }
                Err(_) => Err(Refused::Segment(i)),
            };
        }
        match dec.decrypt_next(seg) {
            Ok(p) => out.extend(p),
            Err(_) => return Err(Refused::Segment(i)),
        }
    }
    Err(Refused::Segment(count))
}

pub const MAGIC: &[u8; 4] = b"YAM1";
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
        if self.class == CLASS_SMALL && self.encrypted_size > SMALL_MAX_ENCRYPTED as u64 {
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
        let mut v = MAGIC.to_vec();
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
        if r.take(4)? != MAGIC {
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

/// Largest plaintext of a friends flare photo (flare engine specification 4.1).
pub const FLARE_PHOTO_MAX: u64 = 102_400;
/// Largest plaintext of a friends flare clip (4.1): 4 segments, 256,064 encrypted bytes.
pub const FLARE_CLIP_MAX: u64 = 256_000;
pub const FLARE_MIME_WEBP: &str = "image/webp";
pub const FLARE_MIME_JPEG: &str = "image/jpeg";
pub const FLARE_MIME_MP4: &str = "video/mp4";

/// Why a manifest is not a friends flare.
#[derive(Debug, PartialEq, Eq)]
pub enum NotFlare {
    /// A flare is a photo (kind 1) or a clip held as a file (kind 3), in the small class.
    Kind,
    Thumbnail,
    VoiceLength,
    Name,
    Mime,
    Size,
    Equations,
}

/// The field contract of a friends flare's manifest (flare engine specification 4.1). Additive: it
/// changes neither `Yam1::encode` nor `Yam1::decode`.
pub fn check_flare_manifest(m: &Yam1) -> Result<(), NotFlare> {
    if m.class != CLASS_SMALL {
        return Err(NotFlare::Kind);
    }
    if !m.thumb.is_empty() {
        return Err(NotFlare::Thumbnail);
    }
    if m.voice_ms != 0 {
        return Err(NotFlare::VoiceLength);
    }
    if !m.name.is_empty() {
        return Err(NotFlare::Name);
    }
    let limit = match (m.kind, m.mime.as_str()) {
        (KIND_PHOTO, FLARE_MIME_WEBP | FLARE_MIME_JPEG) => FLARE_PHOTO_MAX,
        (KIND_FILE, FLARE_MIME_MP4) => FLARE_CLIP_MAX,
        (KIND_PHOTO | KIND_FILE, _) => return Err(NotFlare::Mime),
        _ => return Err(NotFlare::Kind),
    };
    if m.plaintext_size == 0 || m.plaintext_size > limit {
        return Err(NotFlare::Size);
    }
    if !m.equations_hold() {
        return Err(NotFlare::Equations);
    }
    Ok(())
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
        if bytes.len() > PIECE_MAX_BYTES || total as usize > SMALL_MAX_ENCRYPTED {
            return Err(BadPiece::TooBig);
        }
        if bytes.is_empty() {
            return Err(BadPiece::ZeroLength);
        }
        match offset.checked_add(bytes.len() as u32) {
            Some(end) if end <= total => {}
            _ => return Err(BadPiece::OutOfRange),
        }
        Ok(Piece {
            id,
            offset,
            total,
            bytes,
        })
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

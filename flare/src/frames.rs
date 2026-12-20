//! The five Flare frame types, 32 to 36 (specification 1.2). **Proposal, needs review.**
//!
//! A typed frame is the type byte followed by the payload. All integers are big-endian. The
//! parsers check the exact payload length for the type first ("a fatal framing error", closes the
//! link in the host) and then the content ("malformed", a strike).

use crate::FlareId;
use crate::limits::*;

pub const FLARE_OFFER: u8 = 32;
pub const FLARE_WANT: u8 = 33;
pub const FLARE_HEAD: u8 = 34;
pub const FLARE_CHUNK: u8 = 35;
pub const FLARE_STOP: u8 = 36;

pub type OfferId = [u8; 8];

pub const WANT_ANSWERED: u8 = 0;
pub const WANT_BUSY: u8 = 1;
pub const WANT_PARTIAL: u8 = 2;

pub const STOP_REFUSED: u8 = 0;
pub const STOP_BUSY: u8 = 1;
pub const STOP_HAVE: u8 = 2;
pub const STOP_HIDDEN_POSTER: u8 = 3;

/// Is `t` one of the flare types?
pub fn is_flare_type(t: u8) -> bool {
    (FLARE_OFFER..=FLARE_STOP).contains(&t)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OfferEntry {
    pub id: FlareId,
    pub size: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Frame {
    Offer {
        offer: OfferId,
        entries: Vec<OfferEntry>,
    },
    Want {
        offer: OfferId,
        status: u8,
        map: u32,
    },
    Head {
        offer: OfferId,
        entry: u8,
        header: [u8; HEADER_LEN],
        signature: [u8; SIGNATURE_LEN],
    },
    Chunk {
        offer: OfferId,
        entry: u8,
        index: u8,
        data: Vec<u8>,
    },
    Stop {
        offer: OfferId,
        entry: u8,
        reason: u8,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameError {
    /// Not a flare type.
    Type,
    /// The payload length is not allowed for the type: a fatal framing error.
    Length,
    /// Right length, wrong content (for example an offer count that disagrees with the length).
    Malformed,
}

/// The payload lengths allowed for a type (1.2), checked before anything is allocated.
pub fn payload_len_ok(frame_type: u8, len: usize) -> bool {
    match frame_type {
        FLARE_OFFER => {
            (OFFER_FIXED_LEN + OFFER_ENTRY_LEN
                ..=OFFER_FIXED_LEN + OFFER_ENTRY_LEN * OFFER_MAX_ENTRIES)
                .contains(&len)
                && (len - OFFER_FIXED_LEN).is_multiple_of(OFFER_ENTRY_LEN)
        }
        FLARE_WANT => len == 13,
        FLARE_HEAD => len == 8 + 1 + HEADER_LEN + SIGNATURE_LEN,
        FLARE_CHUNK => (11..=10 + CHUNK_SIZE).contains(&len),
        FLARE_STOP => len == 10,
        _ => false,
    }
}

/// Typed-frame length (type byte plus payload) of a maximum-size frame of this type.
pub fn max_typed_len(frame_type: u8) -> usize {
    match frame_type {
        FLARE_OFFER => 1 + OFFER_FIXED_LEN + OFFER_ENTRY_LEN * OFFER_MAX_ENTRIES,
        FLARE_WANT => 14,
        FLARE_HEAD => 160,
        FLARE_CHUNK => 1 + 10 + CHUNK_SIZE,
        FLARE_STOP => 11,
        _ => 0,
    }
}

/// Parse the payload (the bytes after the type byte).
pub fn parse(frame_type: u8, p: &[u8]) -> Result<Frame, FrameError> {
    if !is_flare_type(frame_type) {
        return Err(FrameError::Type);
    }
    if !payload_len_ok(frame_type, p.len()) {
        return Err(FrameError::Length);
    }
    let offer: OfferId = p[0..8].try_into().expect("8 bytes");
    match frame_type {
        FLARE_OFFER => {
            let count = usize::from(p[8]);
            let entries_len = p.len() - OFFER_FIXED_LEN;
            if count == 0 || count > OFFER_MAX_ENTRIES || count * OFFER_ENTRY_LEN != entries_len {
                return Err(FrameError::Malformed);
            }
            let entries = p[OFFER_FIXED_LEN..]
                .as_chunks::<OFFER_ENTRY_LEN>()
                .0
                .iter()
                .map(|c| OfferEntry {
                    id: c[0..16].try_into().expect("16 bytes"),
                    size: u32::from_be_bytes(c[16..20].try_into().expect("4 bytes")),
                })
                .collect();
            Ok(Frame::Offer { offer, entries })
        }
        FLARE_WANT => Ok(Frame::Want {
            offer,
            status: p[8],
            map: u32::from_be_bytes(p[9..13].try_into().expect("4 bytes")),
        }),
        FLARE_HEAD => Ok(Frame::Head {
            offer,
            entry: p[8],
            header: p[9..9 + HEADER_LEN].try_into().expect("86 bytes"),
            signature: p[9 + HEADER_LEN..].try_into().expect("64 bytes"),
        }),
        FLARE_CHUNK => Ok(Frame::Chunk {
            offer,
            entry: p[8],
            index: p[9],
            data: p[10..].to_vec(),
        }),
        FLARE_STOP => Ok(Frame::Stop {
            offer,
            entry: p[8],
            reason: p[9],
        }),
        _ => Err(FrameError::Type),
    }
}

impl Frame {
    pub fn frame_type(&self) -> u8 {
        match self {
            Frame::Offer { .. } => FLARE_OFFER,
            Frame::Want { .. } => FLARE_WANT,
            Frame::Head { .. } => FLARE_HEAD,
            Frame::Chunk { .. } => FLARE_CHUNK,
            Frame::Stop { .. } => FLARE_STOP,
        }
    }

    /// The typed frame: type byte, then payload.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = vec![self.frame_type()];
        match self {
            Frame::Offer { offer, entries } => {
                out.extend_from_slice(offer);
                out.push(entries.len() as u8);
                for e in entries {
                    out.extend_from_slice(&e.id);
                    out.extend_from_slice(&e.size.to_be_bytes());
                }
            }
            Frame::Want { offer, status, map } => {
                out.extend_from_slice(offer);
                out.push(*status);
                out.extend_from_slice(&map.to_be_bytes());
            }
            Frame::Head {
                offer,
                entry,
                header,
                signature,
            } => {
                out.extend_from_slice(offer);
                out.push(*entry);
                out.extend_from_slice(header);
                out.extend_from_slice(signature);
            }
            Frame::Chunk {
                offer,
                entry,
                index,
                data,
            } => {
                out.extend_from_slice(offer);
                out.push(*entry);
                out.push(*index);
                out.extend_from_slice(data);
            }
            Frame::Stop {
                offer,
                entry,
                reason,
            } => {
                out.extend_from_slice(offer);
                out.push(*entry);
                out.push(*reason);
            }
        }
        out
    }

    /// The wire record length: typed frame plus the four-byte length prefix `MeshHub` writes.
    pub fn wire_len(&self) -> usize {
        self.encode().len() + 4
    }
}

/// Number of chunks for a media size: `ceil(size / 16,384)`.
pub fn chunk_count(media_size: u32) -> usize {
    (media_size as usize).div_ceil(CHUNK_SIZE)
}

/// Length of chunk `index` of a media of `media_size` bytes, or 0 if the index is out of range.
pub fn chunk_len(media_size: u32, index: usize) -> usize {
    let n = chunk_count(media_size);
    if index >= n {
        0
    } else if index + 1 < n {
        CHUNK_SIZE
    } else {
        media_size as usize - CHUNK_SIZE * (n - 1)
    }
}

/// Cut media into chunk payloads (a raw helper; admission limits are applied elsewhere).
pub fn split_chunks(media: &[u8]) -> Vec<&[u8]> {
    media.chunks(CHUNK_SIZE).collect()
}

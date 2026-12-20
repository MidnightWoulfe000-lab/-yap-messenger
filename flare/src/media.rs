//! The engine's structural media gate (specification section 3, step 1).
//!
//! Pure and bounded. It reads container structure only and decodes no pixels. It is a structural
//! check, not a parser: the platform decoders do the real decoding, and the host inspection
//! (`Inspect`) compares the facts the platform reports with the signed header.

use crate::header::Container;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaError {
    Webp,
    Jpeg,
    Mp4,
}

/// Run the gate for a container.
pub fn structural_check(container: Container, media: &[u8]) -> Result<(), MediaError> {
    match container {
        Container::Webp => webp(media),
        Container::Jpeg => jpeg(media),
        Container::Mp4 => mp4(media),
    }
}

/// Simple lossy WebP: a RIFF `WEBP` file whose first and only chunk is `VP8 ` (no `VP8X`, no
/// animation, no lossless `VP8L`), with sizes that fill the file exactly.
fn webp(m: &[u8]) -> Result<(), MediaError> {
    if m.len() < 20 || &m[0..4] != b"RIFF" || &m[8..12] != b"WEBP" {
        return Err(MediaError::Webp);
    }
    let riff = u32::from_le_bytes(m[4..8].try_into().expect("4 bytes")) as u64;
    if riff != m.len() as u64 - 8 {
        return Err(MediaError::Webp);
    }
    if &m[12..16] != b"VP8 " {
        return Err(MediaError::Webp);
    }
    let chunk = u64::from(u32::from_le_bytes(m[16..20].try_into().expect("4 bytes")));
    let padded = chunk + (chunk & 1);
    if 20 + padded != m.len() as u64 {
        return Err(MediaError::Webp);
    }
    Ok(())
}

/// Baseline sequential single-scan JPEG, whole-file walk (at most 64 segments).
fn jpeg(m: &[u8]) -> Result<(), MediaError> {
    const BAD: MediaError = MediaError::Jpeg;
    if m.len() < 4 || m[0] != 0xFF || m[1] != 0xD8 || m[2] != 0xFF {
        return Err(BAD);
    }
    let mut pos = 2usize;
    let mut segments = 0usize;
    let (mut seen_sof, mut seen_app0) = (false, false);
    loop {
        if segments >= 64 {
            return Err(BAD);
        }
        if pos + 2 > m.len() || m[pos] != 0xFF {
            return Err(BAD);
        }
        let marker = m[pos + 1];
        let first = segments == 0;
        segments += 1;
        match marker {
            0xE0 if first && !seen_app0 => seen_app0 = true,
            0xDB | 0xC4 | 0xDD => {}
            0xC0 if !seen_sof => seen_sof = true,
            0xDA if seen_sof => {}
            _ => return Err(BAD),
        }
        if pos + 4 > m.len() {
            return Err(BAD);
        }
        let len = usize::from(u16::from_be_bytes([m[pos + 2], m[pos + 3]]));
        if len < 2 || pos + 2 + len > m.len() {
            return Err(BAD);
        }
        pos += 2 + len;
        if marker != 0xDA {
            continue;
        }
        // Entropy-coded data: `FF 00` and `FF D0` to `FF D7` stay in the scan; any other
        // `FF xx` ends it, and it must be `FF D9` as the last two bytes of the file.
        let mut i = pos;
        loop {
            if i >= m.len() {
                return Err(BAD);
            }
            if m[i] != 0xFF {
                i += 1;
                continue;
            }
            if i + 1 >= m.len() {
                return Err(BAD);
            }
            match m[i + 1] {
                0x00 | 0xD0..=0xD7 => i += 2,
                0xD9 => {
                    return if i + 2 == m.len() { Ok(()) } else { Err(BAD) };
                }
                _ => return Err(BAD),
            }
        }
    }
}

/// An `ftyp` box first, with a box size that fits.
fn mp4(m: &[u8]) -> Result<(), MediaError> {
    if m.len() < 16 || &m[4..8] != b"ftyp" {
        return Err(MediaError::Mp4);
    }
    let size = u32::from_be_bytes(m[0..4].try_into().expect("4 bytes")) as usize;
    if size < 16 || size > m.len() {
        return Err(MediaError::Mp4);
    }
    Ok(())
}

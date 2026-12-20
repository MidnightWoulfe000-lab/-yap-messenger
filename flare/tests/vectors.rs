//! Fixed vectors and the functional tests of specification 6.1, tests 1 to 5, 16 and 17.
//! These are functional checks, not a cryptographic assessment.

mod common;

use common::*;
use rand::SeedableRng;
use rand::rngs::StdRng;
use yap_flare::frames::{self, Frame, FrameError, OfferEntry};
use yap_flare::header::{self, Container, Header, HeaderError, Kind};
use yap_flare::limits::*;
use yap_flare::media::{self, MediaError};
use yap_flare::names;

fn key() -> [u8; 33] {
    let mut k = [7u8; 33];
    k[0] = 5;
    k
}

fn hdr() -> Header {
    Header {
        kind: Kind::Photo,
        container: Container::Webp,
        public_key: key(),
        posted_at: 1_800_000_000,
        captured_at: 1_799_999_950,
        media_size: 1000,
        media_hash: header::sha256(b"flare test media"),
        duration_ms: 0,
        width: 640,
        height: 480,
    }
}

const HEADER_VECTOR: &str = "0101010507070707070707070707070707070707070707070707070707070707070707076b49d2006b49d1ce000003e8682f0e29706768271d393a0987005eabc390abce40fac97532688ef66a27bb030000028001e0";
const ID_VECTOR: &str = "1beb6722d8a5b50b648026f8caaf1367";

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

// ---- 16: names ----

#[test]
fn name_lists_have_256_distinct_entries() {
    assert_eq!(names::ADJECTIVE_LIST.len(), 256);
    assert_eq!(names::NOUN_LIST.len(), 256);
    for list in [&names::ADJECTIVE_LIST, &names::NOUN_LIST] {
        let mut v: Vec<&str> = list.to_vec();
        v.sort();
        v.dedup();
        assert_eq!(v.len(), 256);
        assert!(
            list.iter()
                .all(|w| w.chars().all(|c| c.is_ascii_lowercase()))
        );
    }
}

#[test]
fn name_from_fixed_keys() {
    // Computed independently of this crate's code with SHA-256 and the shipped lists.
    let mut k = [0u8; 33];
    k[0] = 5;
    assert_eq!(names::name_from_key(&k), "Lanky Impala 16");
    let mut k = [1u8; 33];
    k[0] = 5;
    assert_eq!(names::name_from_key(&k), "Lunar Duck 34");
    let mut k = [0u8; 33];
    k[0] = 5;
    for (i, b) in k.iter_mut().enumerate().skip(1) {
        *b = (i - 1) as u8;
    }
    assert_eq!(names::name_from_key(&k), "Shaggy Crane 09");
    let mut k = [255u8; 33];
    k[0] = 5;
    assert_eq!(names::name_from_key(&k), "Astute Toucan 17");
}

#[test]
fn name_conversion_covers_high_bytes_and_the_modulus() {
    let cap = |w: &str| {
        let mut c = w.chars();
        c.next().unwrap().to_ascii_uppercase().to_string() + c.as_str()
    };
    for b0 in [0u8, 99, 100, 127, 128, 255] {
        for b1 in [0u8, 99, 100, 127, 128, 255] {
            for b2 in [0u8, 99, 100, 127, 128, 255] {
                let mut h = [0u8; 32];
                h[0] = b0;
                h[1] = b1;
                h[2] = b2;
                let want = format!(
                    "{} {} {:02}",
                    cap(names::ADJECTIVE_LIST[b0 as usize]),
                    cap(names::NOUN_LIST[b1 as usize]),
                    b2 % 100
                );
                assert_eq!(names::name_from_digest(&h), want);
            }
        }
    }
    // Spot checks of the number: 100 wraps to 00, 255 gives 55, 99 stays 99.
    let mut h = [0u8; 32];
    h[2] = 100;
    assert!(names::name_from_digest(&h).ends_with(" 00"));
    h[2] = 255;
    assert!(names::name_from_digest(&h).ends_with(" 55"));
    h[2] = 99;
    assert!(names::name_from_digest(&h).ends_with(" 99"));
}

#[test]
fn same_key_same_name_and_prefix_change_changes_the_vector() {
    let k = key();
    assert_eq!(names::name_from_key(&k), names::name_from_key(&k));
    let a = names::name_digest_with_prefix(names::NAME_PREFIX, &k);
    let b = names::name_digest_with_prefix(b"Yap flare name v2\0", &k);
    assert_ne!(a, b);
    // No test requires two different keys to give different names.
}

// ---- 1: header ----

#[test]
fn header_known_vector_round_trips() {
    let h = hdr();
    assert_eq!(hex(&h.encode()), HEADER_VECTOR);
    assert_eq!(Header::decode(&h.encode()).unwrap(), h);
    assert_eq!(h.encode().len(), 86);
}

#[test]
fn header_field_limits_just_in_and_just_out() {
    let ok = |h: &Header| Header::decode(&h.encode());
    // photo size 1 and 102,400 in; 0 and 102,401 out
    for (s, good) in [(1, true), (102_400, true), (0, false), (102_401, false)] {
        let mut h = hdr();
        h.media_size = s;
        assert_eq!(ok(&h).is_ok(), good, "photo size {s}");
    }
    // photo dimensions 1 and 1280 in; 0 and 1281 out
    for (w, good) in [(1, true), (1280, true), (0, false), (1281, false)] {
        let mut h = hdr();
        h.width = w;
        assert_eq!(ok(&h).is_ok(), good, "photo width {w}");
        let mut h = hdr();
        h.height = w;
        assert_eq!(ok(&h).is_ok(), good, "photo height {w}");
    }
    // photo duration must be 0
    let mut h = hdr();
    h.duration_ms = 1;
    assert_eq!(ok(&h), Err(HeaderError::Duration));
    // clip: size 1 and 256,000 in; 256,001 out; duration 1 and 15,000 in; 0 and 15,001 out
    let clip = || Header {
        kind: Kind::Clip,
        container: Container::Mp4,
        duration_ms: 5000,
        width: 854,
        height: 480,
        media_size: 256_000,
        ..hdr()
    };
    assert!(ok(&clip()).is_ok());
    let mut h = clip();
    h.media_size = 1;
    assert!(ok(&h).is_ok());
    h.media_size = 256_001;
    assert_eq!(ok(&h), Err(HeaderError::Size));
    h.media_size = 0;
    assert_eq!(ok(&h), Err(HeaderError::Size));
    for (d, good) in [(1, true), (15_000, true), (0, false), (15_001, false)] {
        let mut h = clip();
        h.duration_ms = d;
        assert_eq!(ok(&h).is_ok(), good, "clip duration {d}");
    }
    // clip orientation: 854x854 refused, 854x480 and 480x854 accepted, 855x480 refused
    for (w, h2, good) in [
        (854, 854, false),
        (854, 480, true),
        (480, 854, true),
        (855, 480, false),
        (481, 854, false),
        (1, 1, true),
    ] {
        let mut h = clip();
        h.width = w;
        h.height = h2;
        assert_eq!(ok(&h).is_ok(), good, "clip {w}x{h2}");
    }
}

#[test]
fn header_unknown_version_kind_container_refused() {
    let base = hdr().encode();
    for (i, v) in [(0usize, 0u8), (0, 2), (1, 0), (1, 3), (2, 0), (2, 4)] {
        let mut b = base;
        b[i] = v;
        assert!(Header::decode(&b).is_err(), "byte {i} = {v}");
    }
    let mut b = base;
    b[0] = 2;
    assert_eq!(Header::decode(&b), Err(HeaderError::Version));
    let mut b = base;
    b[1] = 9;
    assert_eq!(Header::decode(&b), Err(HeaderError::Kind));
    let mut b = base;
    b[2] = 9;
    assert_eq!(Header::decode(&b), Err(HeaderError::Container));
}

#[test]
fn header_container_matches_kind_and_jpeg_is_for_photos_only() {
    let mut h = hdr();
    h.container = Container::Jpeg;
    assert!(Header::decode(&h.encode()).is_ok());
    h.container = Container::Mp4;
    assert_eq!(Header::decode(&h.encode()), Err(HeaderError::KindContainer));
    let mut c = Header {
        kind: Kind::Clip,
        container: Container::Jpeg,
        duration_ms: 1000,
        width: 100,
        height: 100,
        ..hdr()
    };
    assert_eq!(Header::decode(&c.encode()), Err(HeaderError::KindContainer));
    c.container = Container::Webp;
    assert_eq!(Header::decode(&c.encode()), Err(HeaderError::KindContainer));
}

#[test]
fn header_capture_time_rules() {
    let mut h = hdr();
    h.captured_at = h.posted_at; // equal is fine
    assert!(Header::decode(&h.encode()).is_ok());
    h.captured_at = h.posted_at - 120;
    assert!(Header::decode(&h.encode()).is_ok());
    h.captured_at = h.posted_at - 121;
    assert_eq!(Header::decode(&h.encode()), Err(HeaderError::CaptureTime));
    h.captured_at = h.posted_at + 1;
    assert_eq!(Header::decode(&h.encode()), Err(HeaderError::CaptureTime));
}

#[test]
fn header_trailing_byte_and_short_refused() {
    let mut v = hdr().encode().to_vec();
    v.push(0);
    assert_eq!(Header::decode(&v), Err(HeaderError::Length));
    assert_eq!(Header::decode(&v[..85]), Err(HeaderError::Length));
    assert_eq!(Header::decode(&[]), Err(HeaderError::Length));
}

#[test]
fn header_key_must_parse() {
    let mut b = hdr().encode();
    b[3] = 0x42; // not a Curve25519 type byte
    assert_eq!(Header::decode(&b), Err(HeaderError::Key));
}

#[test]
fn head_size_must_equal_offered_size() {
    // A header whose size differs from the offered size is refused at the head (state machine in
    // state_machine.rs); here the decoded size is exactly what was signed.
    let h = hdr();
    assert_eq!(Header::decode(&h.encode()).unwrap().media_size, 1000);
}

// ---- 2: signature ----

#[test]
fn signature_verifies_and_every_flipped_bit_fails() {
    let mut rng = StdRng::seed_from_u64(1);
    let pair = libsignal_protocol::KeyPair::generate(&mut rng);
    let mut h = hdr();
    h.public_key.copy_from_slice(&pair.public_key.serialize());
    let hb = h.encode();
    let sig = header::sign(&pair, &hb, &mut rng);
    assert!(header::verify(&h.public_key, &hb, &sig));
    // one flipped bit anywhere in the header
    for byte in 0..86 {
        for bit in 0..8 {
            let mut b = hb;
            b[byte] ^= 1 << bit;
            assert!(!header::verify(&h.public_key, &b, &sig), "{byte}.{bit}");
        }
    }
    // or in the signature
    for byte in 0..64 {
        for bit in 0..8 {
            let mut s = sig;
            s[byte] ^= 1 << bit;
            assert!(!header::verify(&h.public_key, &hb, &s), "sig {byte}.{bit}");
        }
    }
    // a wrong length
    assert!(!header::verify(&h.public_key, &hb, &sig[..63]));
}

#[test]
fn signature_from_another_key_or_context_fails() {
    let mut rng = StdRng::seed_from_u64(2);
    let a = libsignal_protocol::KeyPair::generate(&mut rng);
    let b = libsignal_protocol::KeyPair::generate(&mut rng);
    let mut h = hdr();
    h.public_key.copy_from_slice(&a.public_key.serialize());
    let hb = h.encode();
    let sig_by_b = header::sign(&b, &hb, &mut rng);
    assert!(!header::verify(&h.public_key, &hb, &sig_by_b));
    // A signature over the bare header (a different prefix) fails.
    let wrong_ctx = a.private_key.calculate_signature(&hb, &mut rng).unwrap();
    assert!(!header::verify(&h.public_key, &hb, &wrong_ctx));
    let mut other = b"Yap flare sig v2\0".to_vec();
    other.extend_from_slice(&hb);
    let v2 = a.private_key.calculate_signature(&other, &mut rng).unwrap();
    assert!(!header::verify(&h.public_key, &hb, &v2));
}

#[test]
fn media_hash_is_covered_by_the_signed_header() {
    // One flipped media bit changes the hash the signature covers.
    let m = webp(1000);
    let mut m2 = m.clone();
    m2[500] ^= 1;
    assert_ne!(header::sha256(&m), header::sha256(&m2));
}

// ---- 3: flare ID ----

#[test]
fn flare_id_fixed_vector() {
    let id = header::flare_id(&hdr().encode(), &[0xAB; 64]);
    assert_eq!(hex(&id), ID_VECTOR);
    let id2 = header::flare_id(&hdr().encode(), &[0xAC; 64]);
    assert_ne!(id, id2);
}

// ---- 4: frames ----

fn offer_of(n: usize) -> Frame {
    Frame::Offer {
        offer: [9; 8],
        entries: (0..n)
            .map(|i| OfferEntry {
                id: [i as u8; 16],
                size: 1000 + i as u32,
            })
            .collect(),
    }
}

#[test]
fn frame_lengths_at_min_max_and_one_either_side() {
    // (type, min payload, max payload) from the table in 1.2
    let table = [
        (frames::FLARE_OFFER, 29usize, 649usize),
        (frames::FLARE_WANT, 13, 13),
        (frames::FLARE_HEAD, 159, 159),
        (frames::FLARE_CHUNK, 11, 16_394),
        (frames::FLARE_STOP, 10, 10),
    ];
    for (t, min, max) in table {
        assert!(frames::payload_len_ok(t, min), "type {t} min");
        assert!(frames::payload_len_ok(t, max), "type {t} max");
        assert!(!frames::payload_len_ok(t, min - 1), "type {t} min-1");
        assert!(!frames::payload_len_ok(t, max + 1), "type {t} max+1");
        // typed and wire lengths: max typed = 1 + max payload
        assert_eq!(frames::max_typed_len(t), max + 1, "type {t} typed");
    }
    // Offer lengths between valid steps are refused too.
    assert!(!frames::payload_len_ok(frames::FLARE_OFFER, 30));
    assert!(!frames::payload_len_ok(frames::FLARE_OFFER, 48));
    // And the wire lengths of the table.
    assert_eq!(offer_of(1).wire_len(), 34);
    assert_eq!(offer_of(32).wire_len(), 654);
    assert_eq!(
        Frame::Want {
            offer: [0; 8],
            status: 0,
            map: 0
        }
        .wire_len(),
        18
    );
    assert_eq!(
        Frame::Stop {
            offer: [0; 8],
            entry: 0,
            reason: 0
        }
        .wire_len(),
        15
    );
    assert_eq!(
        Frame::Chunk {
            offer: [0; 8],
            entry: 0,
            index: 0,
            data: vec![1]
        }
        .wire_len(),
        16
    );
    assert_eq!(
        Frame::Chunk {
            offer: [0; 8],
            entry: 0,
            index: 0,
            data: vec![0; 16_384]
        }
        .wire_len(),
        16_399
    );
    let f = make_flare(1, photo_request(1, 1000, 5, T0_WALL), T0_WALL);
    let head = Frame::Head {
        offer: [0; 8],
        entry: 0,
        header: f.header,
        signature: f.sig,
    };
    assert_eq!(head.wire_len(), 164);
    assert_eq!(head.encode().len(), 160);
}

#[test]
fn every_frame_round_trips_through_its_parser() {
    let f = make_flare(1, photo_request(1, 1000, 5, T0_WALL), T0_WALL);
    let all = [
        offer_of(1),
        offer_of(2),
        offer_of(32),
        Frame::Want {
            offer: [3; 8],
            status: 2,
            map: 0b101,
        },
        Frame::Head {
            offer: [4; 8],
            entry: 1,
            header: f.header,
            signature: f.sig,
        },
        Frame::Chunk {
            offer: [5; 8],
            entry: 1,
            index: 15,
            data: vec![9; 16_384],
        },
        Frame::Chunk {
            offer: [5; 8],
            entry: 1,
            index: 0,
            data: vec![9],
        },
        Frame::Stop {
            offer: [6; 8],
            entry: 0,
            reason: 3,
        },
    ];
    for fr in all {
        let b = fr.encode();
        assert_eq!(frames::parse(b[0], &b[1..]).unwrap(), fr);
    }
}

#[test]
fn offer_count_of_zero_or_33_and_disagreeing_counts_are_refused() {
    // count 0 and 33 cannot have an allowed length
    let mut p = vec![0u8; 9];
    assert_eq!(
        frames::parse(frames::FLARE_OFFER, &p),
        Err(FrameError::Length)
    );
    p = vec![0u8; 9 + 33 * 20];
    p[8] = 33;
    assert_eq!(
        frames::parse(frames::FLARE_OFFER, &p),
        Err(FrameError::Length)
    );
    // an allowed length whose count byte disagrees is malformed, not a framing error
    for bad in [0u8, 1, 3, 33, 255] {
        let mut p = offer_of(2).encode()[1..].to_vec();
        p[8] = bad;
        assert_eq!(
            frames::parse(frames::FLARE_OFFER, &p),
            Err(FrameError::Malformed)
        );
    }
}

#[test]
fn wrong_length_for_every_type_is_a_framing_error() {
    for t in 32u8..=36 {
        for len in [0usize, 1, 5, 9, 12, 14, 158, 160, 20_000] {
            if !frames::payload_len_ok(t, len) {
                assert_eq!(
                    frames::parse(t, &vec![0u8; len]),
                    Err(FrameError::Length),
                    "type {t} len {len}"
                );
            }
        }
    }
    assert_eq!(frames::parse(31, &[0; 13]), Err(FrameError::Type));
    assert_eq!(frames::parse(37, &[0; 13]), Err(FrameError::Type));
}

#[test]
fn want_parses_any_status_and_bit_rules_belong_to_the_state_machine() {
    for status in [0u8, 1, 2, 3, 255] {
        let f = Frame::Want {
            offer: [1; 8],
            status,
            map: 7,
        };
        let b = f.encode();
        assert_eq!(frames::parse(b[0], &b[1..]).unwrap(), f);
    }
}

// ---- 5: chunking ----

#[test]
fn chunk_counts_and_last_chunk_sizes() {
    let cases = [
        (1u32, 1usize, 1usize),
        (16_384, 1, 16_384),
        (16_385, 2, 1),
        (102_400, 7, 102_400 - 6 * 16_384),
        (256_000, 16, 10_240),
        (262_080, 16, 16_320), // a raw helper input only; no admission rule accepts it
    ];
    for (size, n, last) in cases {
        assert_eq!(frames::chunk_count(size), n, "size {size}");
        assert_eq!(frames::chunk_len(size, n - 1), last, "size {size}");
        assert_eq!(frames::chunk_len(size, n), 0);
        let total: usize = (0..n).map(|i| frames::chunk_len(size, i)).sum();
        assert_eq!(total, size as usize);
    }
}

#[test]
fn chunks_in_order_assemble_and_the_hash_matches() {
    for size in [1usize, 16_384, 16_385, 102_400, 256_000] {
        let media: Vec<u8> = (0..size).map(|i| (i * 7 + 3) as u8).collect();
        let chunks = frames::split_chunks(&media);
        assert_eq!(chunks.len(), frames::chunk_count(size as u32));
        let joined: Vec<u8> = chunks.concat();
        assert_eq!(joined, media);
        assert_eq!(header::sha256(&joined), header::sha256(&media));
        for (i, c) in chunks.iter().enumerate() {
            assert_eq!(c.len(), frames::chunk_len(size as u32, i));
        }
    }
}

#[test]
fn maximum_flare_wire_size_is_256_404() {
    let head = 164u64;
    let chunks: u64 = (0..16)
        .map(|i| 15 + frames::chunk_len(256_000, i) as u64)
        .sum();
    assert_eq!(head + chunks, MAX_FLARE_WIRE_BYTES);
    // And the gate arithmetic of 1.10 holds: 40 maximum flares fit the per-link allowance.
    const {
        assert!(40 * MAX_FLARE_WIRE_BYTES + 19_620 + 540 + 600 <= GATE_LINK_BYTES);
        assert!(40 * 17 + 100 <= GATE_LINK_FRAMES);
        assert!(120 * MAX_FLARE_WIRE_BYTES + 12 * 20_760 <= GATE_PHONE_BYTES);
        assert!(120 * 17 + 1_200 <= GATE_PHONE_FRAMES);
    }
}

// ---- structural media gate (section 3) ----

#[test]
fn webp_gate() {
    assert!(media::structural_check(Container::Webp, &webp(100)).is_ok());
    // lossless
    let mut m = webp(100);
    m[12..16].copy_from_slice(b"VP8L");
    assert_eq!(
        media::structural_check(Container::Webp, &m),
        Err(MediaError::Webp)
    );
    // extended / animated
    m[12..16].copy_from_slice(b"VP8X");
    assert!(media::structural_check(Container::Webp, &m).is_err());
    // RIFF size wrong
    let mut m = webp(100);
    m[4] = 0;
    assert!(media::structural_check(Container::Webp, &m).is_err());
    // chunk length does not fill the file
    let mut m = webp(100);
    m[16] = 10;
    assert!(media::structural_check(Container::Webp, &m).is_err());
    // not RIFF, not WEBP, too short
    assert!(media::structural_check(Container::Webp, b"RIFX").is_err());
    let mut m = webp(100);
    m[8] = b'X';
    assert!(media::structural_check(Container::Webp, &m).is_err());
    assert!(media::structural_check(Container::Webp, &[]).is_err());
}

#[test]
fn mp4_gate() {
    assert!(media::structural_check(Container::Mp4, &mp4(100)).is_ok());
    let mut m = mp4(100);
    m[4..8].copy_from_slice(b"moov");
    assert_eq!(
        media::structural_check(Container::Mp4, &m),
        Err(MediaError::Mp4)
    );
    // box size larger than the file
    let mut m = mp4(100);
    m[0..4].copy_from_slice(&1000u32.to_be_bytes());
    assert!(media::structural_check(Container::Mp4, &m).is_err());
    // box size too small to hold a brand
    let mut m = mp4(100);
    m[0..4].copy_from_slice(&8u32.to_be_bytes());
    assert!(media::structural_check(Container::Mp4, &m).is_err());
    assert!(media::structural_check(Container::Mp4, &[0; 8]).is_err());
}

fn seg(marker: u8, body: &[u8]) -> Vec<u8> {
    let mut v = vec![0xFF, marker];
    v.extend_from_slice(&((body.len() + 2) as u16).to_be_bytes());
    v.extend_from_slice(body);
    v
}

fn jpeg_with(extra_before_sos: &[Vec<u8>], scan: &[u8], tail: &[u8]) -> Vec<u8> {
    let mut v = vec![0xFF, 0xD8];
    v.extend(seg(0xE0, b"JFIF\0\x01\x01\0\0\x01\0\x01\0\0"));
    for s in extra_before_sos {
        v.extend_from_slice(s);
    }
    v.extend(seg(0xDB, &[0]));
    v.extend(seg(0xC0, &[8, 0, 8, 0, 8, 1, 1]));
    v.extend(seg(0xDA, &[1, 0]));
    v.extend_from_slice(scan);
    v.extend_from_slice(tail);
    v
}

#[test]
fn jpeg_gate_whole_file_walk() {
    let g = |m: &[u8]| media::structural_check(Container::Jpeg, m);
    assert!(g(&jpeg(500)).is_ok());
    // valid with stuffing and restart markers inside the scan
    let ok = jpeg_with(
        &[],
        &[1, 2, 0xFF, 0x00, 3, 0xFF, 0xD0, 4, 0xFF, 0xD7, 5],
        &[0xFF, 0xD9],
    );
    assert!(g(&ok).is_ok());
    // APP1 before the scan (metadata)
    let app1 = jpeg_with(&[seg(0xE1, b"Exif\0\0")], &[1, 2], &[0xFF, 0xD9]);
    assert!(g(&app1).is_err());
    // APP2 (an ICC profile)
    assert!(
        g(&jpeg_with(
            &[seg(0xE2, b"ICC_PROFILE\0")],
            &[1],
            &[0xFF, 0xD9]
        ))
        .is_err()
    );
    // APP1 or COM after the scan
    assert!(
        g(&jpeg_with(
            &[],
            &[1, 2],
            &[0xFF, 0xE1, 0, 4, 0, 0, 0xFF, 0xD9]
        ))
        .is_err()
    );
    assert!(
        g(&jpeg_with(
            &[],
            &[1, 2],
            &[0xFF, 0xFE, 0, 4, 0, 0, 0xFF, 0xD9]
        ))
        .is_err()
    );
    // a second SOS
    let mut two = jpeg_with(&[], &[1, 2], &[]);
    two.extend(seg(0xDA, &[1, 0]));
    two.extend_from_slice(&[3, 0xFF, 0xD9]);
    assert!(g(&two).is_err());
    // progressive SOF2
    let mut prog = jpeg(500);
    let i = prog.windows(2).position(|w| w == [0xFF, 0xC0]).unwrap();
    prog[i + 1] = 0xC2;
    assert!(g(&prog).is_err());
    // a scan with no FF D9
    assert!(g(&jpeg_with(&[], &[1, 2, 3], &[])).is_err());
    // truncated scan (ends on a lone FF)
    assert!(g(&jpeg_with(&[], &[1, 2, 0xFF], &[])).is_err());
    // bytes after FF D9
    assert!(g(&jpeg_with(&[], &[1, 2], &[0xFF, 0xD9, 0x00])).is_err());
    // a segment length that runs past the file
    let mut run = jpeg(500);
    run[4] = 0xFF;
    run[5] = 0xFF;
    assert!(g(&run).is_err());
    // an unterminated segment walk: no SOS at all
    let mut v = vec![0xFF, 0xD8];
    v.extend(seg(0xE0, b"JFIF\0\x01\x01\0\0\x01\0\x01\0\0"));
    v.extend(seg(0xDB, &[0]));
    assert!(g(&v).is_err());
    // SOS before SOF0
    let mut v = vec![0xFF, 0xD8];
    v.extend(seg(0xDA, &[1, 0]));
    v.extend_from_slice(&[1, 0xFF, 0xD9]);
    assert!(g(&v).is_err());
    // missing SOI
    assert!(g(&[0, 1, 2, 3]).is_err());
    assert!(g(&[]).is_err());
    // more than 64 segments
    let many: Vec<Vec<u8>> = (0..70).map(|_| seg(0xDD, &[0, 0])).collect();
    assert!(g(&jpeg_with(&many, &[1], &[0xFF, 0xD9])).is_err());
}

// ---- 17: interfaces and data sources ----

#[test]
fn engine_inputs_carry_no_identity_and_frames_carry_only_the_table_fields() {
    // The only random source is the one passed to Engine::new; the same seed gives the same key,
    // offer IDs and signatures' structure. (A functional check, not an anonymity proof.)
    let mut a = engine(5);
    let mut b = engine(5);
    start(&mut a, at(0));
    start(&mut b, at(0));
    assert_eq!(a.public_key(), b.public_key());
    let mut c = engine(6);
    start(&mut c, at(0));
    assert_ne!(a.public_key(), c.public_key());
    // No frame builder emits anything but the fields of 1.2 and 1.3: lengths are exact.
    let f = make_flare(1, photo_request(1, 1000, 5, T0_WALL), T0_WALL);
    assert_eq!(
        Frame::Head {
            offer: [0; 8],
            entry: 0,
            header: f.header,
            signature: f.sig
        }
        .encode()
        .len(),
        1 + 8 + 1 + 86 + 64
    );
}

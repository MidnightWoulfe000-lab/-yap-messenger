use std::fs;
use yap_stream_attachments::wire::*;

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// Compare with a recorded vector file. Set `YAP_WRITE_VECTORS=1` to (re)write them.
fn vector(name: &str, got: &str) {
    let path = format!("{}/vectors/{name}", env!("CARGO_MANIFEST_DIR"));
    if std::env::var("YAP_WRITE_VECTORS").is_ok() {
        fs::write(&path, format!("{got}\n")).unwrap();
    }
    assert_eq!(fs::read_to_string(&path).unwrap().trim(), got, "{name}");
}

fn sample() -> Yam1 {
    Yam1 {
        id: [0x11; 16],
        key: [0x22; 32],
        nonce: [0x33; 19],
        kind: KIND_PHOTO,
        class: CLASS_SMALL,
        plaintext_size: 65_537,
        encrypted_size: 65_569,
        segments: 2,
        sha256: [0x44; 32],
        voice_ms: 0,
        thumb: vec![0xaa; 5],
        name: "cat.jpg".into(),
        mime: "image/jpeg".into(),
    }
}

#[test]
fn round_trip_lengths_and_vectors() {
    let m = sample();
    let b = m.encode().unwrap();
    assert_eq!(b.len(), FIXED + 5 + 1 + 7 + 1 + 10);
    assert_eq!(Yam1::decode(&b).unwrap(), m);
    assert!(m.equations_hold());
    vector("yam1-photo.hex", &hex(&b));

    let mut v = sample();
    v.kind = KIND_VOICE;
    v.voice_ms = 60_000;
    v.thumb.clear();
    v.name.clear();
    v.mime = "audio/ogg".into();
    v.plaintext_size = 120_000;
    v.encrypted_size = 120_032;
    v.segments = 2;
    vector("yam1-voice.hex", &hex(&v.encode().unwrap()));

    let mut f = sample();
    f.kind = KIND_FILE;
    f.thumb.clear();
    f.plaintext_size = 0;
    f.encrypted_size = 16;
    f.segments = 1;
    f.name = "empty.txt".into();
    f.mime = "text/plain".into();
    assert!(f.equations_hold());
    vector("yam1-empty-file.hex", &hex(&f.encode().unwrap()));

    // Smallest possible record: nothing variable.
    let mut e = sample();
    e.thumb.clear();
    e.name.clear();
    e.mime.clear();
    let eb = e.encode().unwrap();
    assert_eq!(eb.len(), FIXED + 2);
    assert_eq!(Yam1::decode(&eb).unwrap(), e);
}

#[test]
fn manifest_refusals() {
    let good = sample().encode().unwrap();
    for n in 0..good.len() {
        assert!(Yam1::decode(&good[..n]).is_err(), "prefix {n}");
    }
    let mut t = good.clone();
    t.push(0);
    assert_eq!(Yam1::decode(&t), Err(Bad::Trailing));
    let mut t = good.clone();
    t[0] = b'X';
    assert_eq!(Yam1::decode(&t), Err(Bad::Tag));
    for k in [0u8, 4, 255] {
        let mut t = good.clone();
        t[KIND_AT] = k;
        assert_eq!(Yam1::decode(&t), Err(Bad::UnknownKind), "kind {k}");
    }
    let mut t = good.clone();
    t[KIND_AT + 1] = CLASS_BIG;
    assert_eq!(Yam1::decode(&t), Err(Bad::BigRefused));
    for c in [0u8, 3, 255] {
        let mut t = good.clone();
        t[KIND_AT + 1] = c;
        assert_eq!(Yam1::decode(&t), Err(Bad::UnknownClass), "class {c}");
    }
    // Thumbnail: 4,096 accepted, 4,097 refused (on encode, and on decode with the bytes present).
    let mut ok = sample();
    ok.thumb = vec![0; 4_096];
    assert!(Yam1::decode(&ok.encode().unwrap()).is_ok());
    let mut over = sample();
    over.thumb = vec![0; 4_097];
    assert_eq!(over.encode(), Err(Bad::ThumbTooLong));
    let mut raw = ok.encode().unwrap();
    raw[FIXED - 2..FIXED].copy_from_slice(&4_097u16.to_be_bytes());
    raw.insert(FIXED, 0);
    assert_eq!(Yam1::decode(&raw), Err(Bad::ThumbTooLong));
    // Name 255 accepted, 256 not encodable; MIME 127 accepted, 128 refused both ways.
    let mut n = sample();
    n.name = "n".repeat(255);
    assert!(Yam1::decode(&n.encode().unwrap()).is_ok());
    n.name = "n".repeat(256);
    assert_eq!(n.encode(), Err(Bad::NameTooLong));
    let mut m = sample();
    m.mime = "a".repeat(127);
    assert!(Yam1::decode(&m.encode().unwrap()).is_ok());
    m.mime = "a".repeat(128);
    assert_eq!(m.encode(), Err(Bad::MimeTooLong));
    let mut raw = sample().encode().unwrap();
    let ml_at = FIXED + 5 + 1 + 7;
    raw[ml_at] = 128;
    assert_eq!(Yam1::decode(&raw), Err(Bad::MimeTooLong));
    // Invalid UTF-8 name and non-ASCII MIME, by editing bytes in place.
    let mut raw = sample().encode().unwrap();
    raw[FIXED + 5 + 1] = 0xff;
    assert_eq!(Yam1::decode(&raw), Err(Bad::NameNotUtf8));
    let mut raw = sample().encode().unwrap();
    raw[ml_at + 1] = 0xc3;
    assert_eq!(Yam1::decode(&raw), Err(Bad::MimeNotAscii));
}

#[test]
fn manifest_equations_each_broken() {
    let breaks: [fn(&mut Yam1); 4] = [
        |m| m.segments = 1,
        |m| m.segments = 3,
        |m| m.encrypted_size += 1,
        |m| m.plaintext_size += 65_536,
    ];
    for f in breaks {
        let mut m = sample();
        f(&mut m);
        assert!(!m.equations_hold());
    }
}

#[test]
fn piece_vectors_and_rules() {
    let p = Piece { id: [0x55; 16], offset: 61_440, total: 70_000, bytes: vec![1, 2, 3] };
    let b = p.encode();
    assert_eq!(b.len(), 1 + 16 + 4 + 4 + 3);
    vector("piece-0x02.hex", &hex(&b));
    // Accepted under a contact's key and a group label's key, not in a batch.
    assert_eq!(Piece::decode(&b, OuterKind::Contact, false), Ok(p.clone()));
    assert_eq!(Piece::decode(&b, OuterKind::Group, false), Ok(p.clone()));
    assert_eq!(Piece::decode(&b, OuterKind::Inbox, false), Err(BadPiece::NotAllowedHere));
    assert_eq!(Piece::decode(&b, OuterKind::Group, true), Err(BadPiece::NotAllowedHere));
    assert_eq!(Piece::decode(&b, OuterKind::Contact, true), Err(BadPiece::NotAllowedHere));
    // Content type: 0x01 is not a piece; others are refused; empty is refused.
    for ct in [0x00u8, 0x01, 0x03, 0xff] {
        let mut t = b.clone();
        t[0] = ct;
        assert_eq!(Piece::decode(&t, OuterKind::Group, false), Err(BadPiece::NotAPiece(ct)));
    }
    assert_eq!(Piece::decode(&[], OuterKind::Group, false), Err(BadPiece::Empty));
    // Truncated header.
    for n in 1..25 {
        assert_eq!(Piece::decode(&b[..n], OuterKind::Group, false), Err(BadPiece::Truncated));
    }
    // Range: exactly to the end is fine; one past, and u32 overflow, are not.
    let at_end = Piece { id: [1; 16], offset: 262_144 - 10, total: 262_144, bytes: vec![0; 10] };
    assert!(Piece::decode(&at_end.encode(), OuterKind::Group, false).is_ok());
    let past = Piece { bytes: vec![0; 11], ..at_end.clone() };
    assert_eq!(Piece::decode(&past.encode(), OuterKind::Group, false), Err(BadPiece::OutOfRange));
    let wrap = Piece { id: [1; 16], offset: u32::MAX, total: 262_144, bytes: vec![0; 5] };
    assert_eq!(Piece::decode(&wrap.encode(), OuterKind::Group, false), Err(BadPiece::OutOfRange));
    // Sizes: 60 KiB accepted, 60 KiB + 1 refused; total over 262,144 refused.
    let full = Piece { id: [1; 16], offset: 0, total: 262_144, bytes: vec![0; PIECE_MAX_BYTES] };
    assert!(Piece::decode(&full.encode(), OuterKind::Group, false).is_ok());
    let fat = Piece { bytes: vec![0; PIECE_MAX_BYTES + 1], ..full.clone() };
    assert_eq!(Piece::decode(&fat.encode(), OuterKind::Group, false), Err(BadPiece::TooBig));
    let huge = Piece { total: 262_145, bytes: vec![0; 1], ..full };
    assert_eq!(Piece::decode(&huge.encode(), OuterKind::Group, false), Err(BadPiece::TooBig));
    // Approved answer Q3: a zero-length piece is refused.
    let zero = Piece { id: [1; 16], offset: 0, total: 100, bytes: vec![] };
    assert_eq!(Piece::decode(&zero.encode(), OuterKind::Group, false), Err(BadPiece::ZeroLength));
}

#[test]
fn group_label_vectors() {
    let key = [0x0a; 32];
    let gid = [0x0b; 16];
    let hour_ms = 3_600_000u64;
    let t = 1_000_000 * hour_ms;
    let a = group_label(&key, &gid, t);
    // Same hour, either end of it: same label; next hour: different.
    assert_eq!(a, group_label(&key, &gid, t + hour_ms - 1));
    let next = group_label(&key, &gid, t + hour_ms);
    assert_ne!(a, next);
    // Different key and different group each change it.
    assert_ne!(a, group_label(&[0x0c; 32], &gid, t));
    assert_ne!(a, group_label(&key, &[0x0d; 16], t));
    vector(
        "group-label.hex",
        &format!("{} {} {}", hex(&a), hex(&group_label(&key, &gid, t + hour_ms - 1)), hex(&next)),
    );
}

#[test]
fn q2_manifest_fields_must_match_kind_and_class() {
    for kind in [KIND_VOICE, KIND_FILE] {
        let mut m = sample();
        m.kind = kind;
        assert_eq!(m.encode(), Err(Bad::ThumbNotPhoto));
        m.thumb.clear();
        let mut raw = m.encode().unwrap();
        raw[FIXED - 2..FIXED].copy_from_slice(&5u16.to_be_bytes());
        for _ in 0..5 {
            raw.insert(FIXED, 0xaa);
        }
        assert_eq!(Yam1::decode(&raw), Err(Bad::ThumbNotPhoto));
    }
    let mut m = sample();
    m.voice_ms = 1;
    assert_eq!(m.encode(), Err(Bad::VoiceLengthNotVoice));
    let mut raw = sample().encode().unwrap();
    raw[FIXED - 6..FIXED - 2].copy_from_slice(&1u32.to_be_bytes());
    assert_eq!(Yam1::decode(&raw), Err(Bad::VoiceLengthNotVoice));
    // Size class 1 over 262,144: refused; exactly 262,144 fine.
    let mut m = sample();
    m.plaintext_size = 262_081;
    m.encrypted_size = 262_145;
    m.segments = 5;
    assert_eq!(m.encode(), Err(Bad::TooBigForSmall));
    let mut raw = sample().encode().unwrap();
    raw[KIND_AT + 10..KIND_AT + 18].copy_from_slice(&262_145u64.to_be_bytes());
    assert_eq!(Yam1::decode(&raw), Err(Bad::TooBigForSmall));
    let mut m = sample();
    m.plaintext_size = 262_080;
    m.encrypted_size = 262_144;
    m.segments = 4;
    assert!(Yam1::decode(&m.encode().unwrap()).is_ok());
    // Empty name and MIME stay allowed.
    let mut m = sample();
    m.name.clear();
    m.mime.clear();
    assert!(Yam1::decode(&m.encode().unwrap()).is_ok());
}

#[test]
fn q3_piece_total_must_match_the_manifest() {
    let m = sample(); // encrypted size 65,569
    let ok = Piece { id: [1; 16], offset: 0, total: 65_569, bytes: vec![0; 10] };
    assert_eq!(ok.check_manifest(&m), Ok(()));
    let bad = Piece { total: 65_570, ..ok.clone() };
    assert_eq!(bad.check_manifest(&m), Err(BadPiece::TotalMismatch));
    let bad = Piece { total: 65_568, ..ok };
    assert_eq!(bad.check_manifest(&m), Err(BadPiece::TotalMismatch));
}

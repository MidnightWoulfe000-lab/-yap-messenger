use yap_core::attachment::*;

const KEY: [u8; 32] = [7; 32];
const NONCE: [u8; 19] = [9; 19];

fn data(n: usize) -> Vec<u8> {
    (0..n).map(|i| (i * 31 + 7) as u8).collect()
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn vector(name: &str) -> String {
    std::fs::read_to_string(format!(
        "{}/tests/attachment-vectors/{name}",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap()
    .trim()
    .to_owned()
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
fn size_table_and_round_trip() {
    let rows = [
        (0usize, 1usize, 16usize, true),
        (1, 1, 17, true),
        (65_536, 1, 65_552, true),
        (65_537, 2, 65_569, true),
        (262_080, 4, 262_144, true),
        (262_081, 4, 262_145, false),
    ];
    for (n, count, enc, small) in rows {
        assert_eq!(segment_count(n), count);
        assert_eq!(encrypted_size(n), enc);
        assert_eq!(enc <= SMALL_MAX_ENCRYPTED, small);
        let p = data(n);
        let e = encrypt(&KEY, &NONCE, &p);
        assert_eq!(e.len(), enc);
        let m = Manifest::new(n, &e);
        assert_eq!(decrypt(&KEY, &NONCE, &m, &e).unwrap(), p);
    }
}

#[test]
fn tampering_cutting_and_wrong_final_flag_are_refused() {
    let p = data(131_073);
    let e = encrypt(&KEY, &NONCE, &p);
    let m = Manifest::new(p.len(), &e);
    let mut bad = e.clone();
    bad[70_000] ^= 1;
    assert_eq!(decrypt(&KEY, &NONCE, &m, &bad), Err(Refused::WrongHash));
    assert_eq!(
        decrypt(&KEY, &NONCE, &m, &e[..e.len() - 1]),
        Err(Refused::WrongSize)
    );
    // With the size and hash gates bypassed, a non-final segment presented as last fails on its own.
    assert!(decrypt_segments(&KEY, &NONCE, 2, &e[..65_552 * 2]).is_err());
    let wrong_count = Manifest {
        segment_count: 2,
        ..m.clone()
    };
    assert_eq!(
        decrypt(&KEY, &NONCE, &wrong_count, &e),
        Err(Refused::ManifestEquations)
    );
}

#[test]
fn manifest_and_piece_match_the_gate_5_vectors() {
    let m = sample();
    let b = m.encode().unwrap();
    assert_eq!(hex(&b), vector("yam1-photo.hex"));
    assert_eq!(Yam1::decode(&b).unwrap(), m);
    let p = Piece {
        id: [0x55; 16],
        offset: 61_440,
        total: 70_000,
        bytes: vec![1, 2, 3],
    };
    assert_eq!(hex(&p.encode()), vector("piece-0x02.hex"));
}

#[test]
fn manifest_rules() {
    let mut m = sample();
    m.kind = KIND_VOICE;
    assert_eq!(m.encode(), Err(Bad::ThumbNotPhoto));
    let mut m = sample();
    m.voice_ms = 1;
    assert_eq!(m.encode(), Err(Bad::VoiceLengthNotVoice));
    let mut m = sample();
    m.encrypted_size = 262_145;
    assert_eq!(m.encode(), Err(Bad::TooBigForSmall));
    let mut b = sample().encode().unwrap();
    b.push(0);
    assert_eq!(Yam1::decode(&b), Err(Bad::Trailing));
    let mut b = sample().encode().unwrap();
    b[KIND_AT + 1] = CLASS_BIG;
    assert_eq!(Yam1::decode(&b), Err(Bad::BigRefused));
}

#[test]
fn piece_rules() {
    let p = |bytes: Vec<u8>, offset, total| Piece {
        id: [1; 16],
        offset,
        total,
        bytes,
    };
    let ok = p(vec![1; 10], 0, 10).encode();
    assert!(Piece::decode(&ok, OuterKind::Contact, false).is_ok());
    assert_eq!(
        Piece::decode(&ok, OuterKind::Inbox, false),
        Err(BadPiece::NotAllowedHere)
    );
    assert_eq!(
        Piece::decode(&ok, OuterKind::Group, true),
        Err(BadPiece::NotAllowedHere)
    );
    assert_eq!(
        Piece::decode(&p(vec![], 0, 10).encode(), OuterKind::Contact, false),
        Err(BadPiece::ZeroLength)
    );
    assert_eq!(
        Piece::decode(&p(vec![1; 10], 5, 10).encode(), OuterKind::Contact, false),
        Err(BadPiece::OutOfRange)
    );
    assert_eq!(
        Piece::decode(
            &p(vec![1; 10], 0, 262_145).encode(),
            OuterKind::Contact,
            false
        ),
        Err(BadPiece::TooBig)
    );
    let mut m = sample();
    m.encrypted_size = 11;
    assert_eq!(
        p(vec![1; 10], 0, 10).check_manifest(&m),
        Err(BadPiece::TotalMismatch)
    );
}

//! The field contract of a friends flare's manifest (flare engine specification 4.1, 6.3.2).
use yap_core::attachment::*;

fn flare(kind: u8, mime: &str, plain: usize) -> Yam1 {
    let (key, nonce) = ([3u8; 32], [4u8; 19]);
    let body = vec![7u8; plain];
    let encrypted = encrypt(&key, &nonce, &body);
    let m = Manifest::new(plain, &encrypted);
    Yam1 {
        id: [9; 16],
        key,
        nonce,
        kind,
        class: CLASS_SMALL,
        plaintext_size: plain as u64,
        encrypted_size: encrypted.len() as u64,
        segments: m.segment_count as u32,
        sha256: m.encrypted_sha256,
        voice_ms: 0,
        thumb: vec![],
        name: String::new(),
        mime: mime.into(),
    }
}

#[test]
fn photo_and_clip_limits_are_just_in_and_just_out() {
    assert_eq!(
        check_flare_manifest(&flare(1, "image/webp", 102_400)),
        Ok(())
    );
    assert_eq!(check_flare_manifest(&flare(1, "image/jpeg", 1)), Ok(()));
    assert_eq!(
        check_flare_manifest(&flare(1, "image/webp", 102_401)),
        Err(NotFlare::Size)
    );
    assert_eq!(
        check_flare_manifest(&flare(3, "video/mp4", 256_000)),
        Ok(())
    );
    assert_eq!(
        check_flare_manifest(&flare(3, "video/mp4", 256_001)),
        Err(NotFlare::Size)
    );
    assert_eq!(
        check_flare_manifest(&flare(1, "image/webp", 0)),
        Err(NotFlare::Size)
    );
}

#[test]
fn a_maximum_clip_is_four_segments_and_five_pieces() {
    let m = flare(3, "video/mp4", 256_000);
    assert_eq!(m.segments, 4);
    assert_eq!(m.encrypted_size, 256_064);
    assert_eq!((m.encrypted_size as usize).div_ceil(PIECE_MAX_BYTES), 5);
    let p = flare(1, "image/webp", 102_400);
    assert_eq!(p.segments, 2);
    assert_eq!(p.encrypted_size, 102_432);
    assert_eq!((p.encrypted_size as usize).div_ceil(PIECE_MAX_BYTES), 2);
}

#[test]
fn the_fields_that_must_be_empty_or_exact_are_checked() {
    let mut m = flare(1, "image/png", 10);
    assert_eq!(check_flare_manifest(&m), Err(NotFlare::Mime));
    m = flare(3, "image/webp", 10);
    assert_eq!(check_flare_manifest(&m), Err(NotFlare::Mime));
    m = flare(1, "image/webp", 10);
    m.thumb = vec![1];
    assert_eq!(check_flare_manifest(&m), Err(NotFlare::Thumbnail));
    m = flare(1, "image/webp", 10);
    m.name = "x".into();
    assert_eq!(check_flare_manifest(&m), Err(NotFlare::Name));
    m = flare(1, "image/webp", 10);
    m.segments += 1;
    assert_eq!(check_flare_manifest(&m), Err(NotFlare::Equations));
    // A voice note is not a flare.
    let mut v = flare(2, "audio/mp4", 10);
    v.voice_ms = 5;
    assert!(check_flare_manifest(&v).is_err());
}

#[test]
fn the_unchanged_decoder_still_refuses_leftover_bytes() {
    let m = flare(1, "image/webp", 10);
    let mut b = m.encode().unwrap();
    assert_eq!(Yam1::decode(&b).unwrap(), m);
    b.push(0);
    assert_eq!(Yam1::decode(&b), Err(Bad::Trailing));
}

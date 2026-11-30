//! Slice 2: inbox keys, piece labels, wrapped pieces, the `YGB1` batch container and `YGC1`
//! (group encryption §3.11, §5a).
use yap_core::outer;
use yap_endpoint::pieces::*;
use yap_endpoint::ygk1;

const G: [u8; 16] = [7; 16];
const S: [u8; 32] = [1; 32];
const R: [u8; 32] = [2; 32];
const HOUR: u64 = 500_000;

fn wrapped(key: [u8; 32], sender: [u8; 32], hour: u64, body: &[u8]) -> BatchPiece {
    let (label, wrapped) = wrap_piece(&key, &G, &sender, &R, hour, &[9; 24], body);
    BatchPiece {
        label,
        hour,
        wrapped,
    }
}

#[test]
fn a_piece_is_found_by_its_label_and_opened_only_with_the_right_inbox_key() {
    let key = [3u8; 32];
    let p = wrapped(key, S, HOUR, b"hello");
    assert_eq!(p.label, piece_label(&key, &S, HOUR));
    // The label depends on the sender and the hour: other senders' pieces do not share it.
    assert_ne!(p.label, piece_label(&key, &[5; 32], HOUR));
    assert_ne!(p.label, piece_label(&key, &S, HOUR + 1));
    let open = |k: &[u8; 32], s: &[u8; 32], r: &[u8; 32], g: &[u8; 16], h: u64| {
        open_piece(k, g, s, r, &p.label, h, &p.wrapped)
    };
    assert_eq!(open(&key, &S, &R, &G, HOUR).unwrap(), b"hello");
    assert!(
        open(&[4; 32], &S, &R, &G, HOUR).is_none(),
        "wrong inbox key"
    );
    assert!(open(&key, &[5; 32], &R, &G, HOUR).is_none(), "wrong sender");
    assert!(
        open(&key, &S, &[6; 32], &G, HOUR).is_none(),
        "wrong recipient"
    );
    assert!(open(&key, &S, &R, &[8; 16], HOUR).is_none(), "wrong group");
    assert!(open(&key, &S, &R, &G, HOUR + 1).is_none(), "wrong hour");
    // The label and hour are in the associated data: a moved label fails.
    assert!(open_piece(&key, &G, &S, &R, &[0; 16], HOUR, &p.wrapped).is_none());
}

#[test]
fn an_attachment_piece_content_type_is_refused_under_an_inbox_key() {
    let key = [3u8; 32];
    let label = piece_label(&key, &S, HOUR);
    let k = outer::derive_key(&key, &outer::info(outer::KIND_INBOX, &G, &S, &R, HOUR));
    let sealed = outer::seal(
        &k,
        &[1; 24],
        &outer::piece_ad(&label, HOUR),
        outer::CT_PIECE,
        b"x",
    );
    assert!(open_piece(&key, &G, &S, &R, &label, HOUR, &sealed).is_none());
}

#[test]
fn inbox_keys_current_fallback_retention_and_order() {
    let mut k = InboxKeys::new([0xF; 32]);
    assert_eq!(k.ordinary(), &[0xF; 32], "no current key yet: the fallback");
    assert!(k.install(1, [1; 32], 100));
    assert!(k.install(2, [2; 32], 200));
    assert!(
        !k.install(2, [9; 32], 300),
        "an equal generation never replaces"
    );
    assert!(
        !k.install(1, [9; 32], 300),
        "an older generation never replaces"
    );
    assert_eq!(k.ordinary(), &[2; 32]);
    assert_eq!(k.candidates(), vec![[0xF; 32], [2; 32], [1; 32]]);
    // Generation 1 was replaced at 200: kept until exactly 200 + 7 days.
    k.sweep(200 + INBOX_KEEP_MS - 1);
    assert_eq!(k.candidates().len(), 3);
    k.sweep(200 + INBOX_KEEP_MS);
    assert_eq!(k.candidates(), vec![[0xF; 32], [2; 32]]);
    // The fallback and the newest are never swept.
    k.sweep(u64::MAX / 2);
    assert_eq!(k.candidates(), vec![[0xF; 32], [2; 32]]);
}

#[test]
fn at_most_eight_current_inbox_keys_are_kept() {
    let mut k = InboxKeys::new([0xF; 32]);
    for g in 1..=10u32 {
        assert!(k.install(g, [g as u8; 32], g as u64));
    }
    assert_eq!(k.candidates().len(), 1 + INBOX_KEEP_MAX);
    assert_eq!(k.ordinary(), &[10; 32]);
    assert!(!k.candidates().contains(&[1; 32]) && !k.candidates().contains(&[2; 32]));
}

fn batch(n: usize) -> Vec<BatchPiece> {
    (0..n)
        .map(|i| wrapped([3; 32], [i as u8 + 10; 32], HOUR, &[i as u8; 8]))
        .collect()
}

#[test]
fn a_valid_batch_round_trips_and_the_hour_window_is_25_before_to_1_after() {
    for n in [1, 2, 128] {
        let pieces = batch(n);
        let bytes = batch_encode(&pieces).unwrap();
        assert_eq!(batch_decode(&bytes, Some(HOUR)).unwrap(), pieces);
    }
    let bytes = batch_encode(&batch(1)).unwrap();
    assert!(batch_decode(&bytes, Some(HOUR + 25)).is_ok());
    assert_eq!(
        batch_decode(&bytes, Some(HOUR + 26)).unwrap_err(),
        BatchRefused::HourOutsideWindow
    );
    assert!(batch_decode(&bytes, Some(HOUR - 1)).is_ok());
    assert_eq!(
        batch_decode(&bytes, Some(HOUR - 2)).unwrap_err(),
        BatchRefused::HourOutsideWindow
    );
}

#[test]
fn every_structural_break_refuses_the_whole_batch() {
    use BatchRefused::*;
    let good = batch_encode(&batch(2)).unwrap();
    let d = |b: &[u8]| batch_decode(b, None).unwrap_err();
    // Tag, count, truncated directory.
    let mut b = good.clone();
    b[0] = b'X';
    assert_eq!(d(&b), Tag);
    let mut b = good.clone();
    b[4] = 0;
    assert_eq!(d(&b), Count);
    b[4] = 129;
    assert_eq!(d(&b), Count);
    assert_eq!(d(&good[..20]), Truncated);
    // Trailing bytes and missing bytes: lengths must add up exactly.
    let mut b = good.clone();
    b.push(0);
    assert_eq!(d(&b), Lengths);
    assert_eq!(d(&good[..good.len() - 1]), Lengths);
    // A zero length, a length of 44 or less, and one over 4,096.
    for (len, why) in [
        (0u32, ZeroOrTinyPiece),
        (outer::OVERHEAD as u32, ZeroOrTinyPiece),
        (4097, PieceTooLong),
    ] {
        let mut b = good.clone();
        b[5 + 24..5 + 28].copy_from_slice(&len.to_be_bytes());
        assert_eq!(d(&b), why, "length {len}");
    }
    // A repeated label.
    let mut b = good.clone();
    let first: Vec<u8> = b[5..21].to_vec();
    b[5 + 28..5 + 28 + 16].copy_from_slice(&first);
    assert_eq!(d(&b), RepeatedLabel);
}

#[test]
fn a_batch_over_56_kib_is_refused_before_any_piece_is_opened() {
    // 15 pieces of 4,096 bytes are 61,440 bytes: over the total limit.
    let big = |i: u8| BatchPiece {
        label: [i; 16],
        hour: HOUR,
        wrapped: vec![0; PIECE_MAX],
    };
    let pieces: Vec<_> = (0..15).map(big).collect();
    assert!(batch_encode(&pieces).is_err());
    let mut v = b"YGB1".to_vec();
    v.push(15);
    for p in &pieces {
        v.extend_from_slice(&p.label);
        v.extend_from_slice(&p.hour.to_be_bytes());
        v.extend_from_slice(&(PIECE_MAX as u32).to_be_bytes());
    }
    v.extend(std::iter::repeat_n(0u8, 15 * PIECE_MAX));
    assert_eq!(
        batch_decode(&v, None).unwrap_err(),
        BatchRefused::TooManyBytes
    );
    // 14 pieces (57,344 bytes) is also over 56 KiB (57,344): exactly at the limit is allowed.
    let ok: Vec<_> = (0..14).map(big).collect();
    assert!(batch_encode(&ok).is_ok());
}

#[test]
fn finding_pieces_only_a_piece_that_opens_counts_and_at_most_32_openings() {
    let mine = [3u8; 32];
    let pieces = batch(5);
    // Only piece 2's label is in my table; a copied label in another piece does not open.
    let table = |l: &[u8; 16]| -> Vec<[u8; 32]> {
        if *l == pieces[2].label || *l == pieces[4].label {
            vec![[0xAA; 32], mine]
        } else {
            vec![]
        }
    };
    let mut opened = 0;
    let found = batch_find(&pieces, &table, &mut |p, k| {
        opened += 1;
        // Piece 4's label is "known" but it was wrapped for someone else: nothing opens.
        if p.label == pieces[4].label {
            return None;
        }
        open_piece(&k, &G, &[2 + 10; 32], &R, &p.label, p.hour, &p.wrapped)
    });
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].0, 2);
    assert_eq!(
        opened,
        2 + 2,
        "piece 2 opened on its second candidate; piece 4 tried both"
    );

    // 33 matching candidates: the limit stops after 32 openings.
    let many = batch(9);
    let table = |_: &[u8; 16]| -> Vec<u8> { vec![1, 2, 3, 4] };
    let mut tries = 0;
    let found = batch_find(&many, &table, &mut |_, _| {
        tries += 1;
        None
    });
    assert!(found.is_empty());
    assert_eq!(tries, OPENINGS_PER_ATTEMPT);
}

fn bundle() -> Vec<u8> {
    vec![0x5A; ygk1::LEN]
}

#[test]
fn ygc1_round_trips_and_every_break_is_refused() {
    for kind in [1u8, 2] {
        for heads in [vec![], vec![[1u8; 32]], vec![[2u8; 32]; 16]] {
            let y = Ygc1 {
                kind,
                bundle: bundle(),
                heads,
            };
            let bytes = y.encode().unwrap();
            assert_eq!(Ygc1::decode(&bytes).unwrap(), y);
        }
    }
    let good = Ygc1 {
        kind: 1,
        bundle: bundle(),
        heads: vec![[1; 32]],
    }
    .encode()
    .unwrap();
    assert_eq!(good.len(), 4 + 1 + 2 + 1784 + 1 + 32);
    // Bad kind, bad tag, short bundle length, 17 heads, trailing and missing bytes.
    for kind in [0u8, 3] {
        let mut b = good.clone();
        b[4] = kind;
        assert!(Ygc1::decode(&b).is_err());
    }
    let mut b = good.clone();
    b[0] = b'Z';
    assert!(Ygc1::decode(&b).is_err());
    let mut b = good.clone();
    b[6] = 0;
    assert!(Ygc1::decode(&b).is_err());
    let mut b = good.clone();
    b[7 + 1784] = 17;
    assert!(Ygc1::decode(&b).is_err());
    let mut b = good.clone();
    b.push(0);
    assert!(Ygc1::decode(&b).is_err(), "nothing else after the heads");
    assert!(Ygc1::decode(&good[..good.len() - 1]).is_err());
    assert!(
        Ygc1 {
            kind: 1,
            bundle: vec![0; 10],
            heads: vec![]
        }
        .encode()
        .is_err()
    );
}

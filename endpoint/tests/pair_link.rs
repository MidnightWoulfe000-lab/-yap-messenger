use std::fs;
use yap_endpoint::noise_link::*;
use yap_endpoint::pair_link::*;

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// Compare with a recorded vector. `YAP_WRITE_VECTORS=1` rewrites the file.
fn vector(name: &str, got: &str) {
    let path = format!(
        "{}/tests/pair_link_vectors/{name}",
        env!("CARGO_MANIFEST_DIR")
    );
    if std::env::var("YAP_WRITE_VECTORS").is_ok() {
        fs::write(&path, format!("{got}\n")).unwrap();
    }
    let want = fs::read_to_string(&path).unwrap().replace("\r\n", "\n");
    assert_eq!(want.trim(), got, "{name}");
}

fn bundle(seed: u8) -> Vec<u8> {
    vec![seed; BUNDLE_LEN]
}
fn m01(seed: u8) -> Msg {
    Msg::Bundle {
        bundle: bundle(seed),
        name: "Sam".into(),
    }
}
fn m02() -> Msg {
    Msg::Secret {
        secret: [7; 32],
        week: 2_000,
    }
}
fn m03(seed: u8) -> Msg {
    Msg::Confirm {
        identity: [seed; 33],
        signature: [seed; 64],
    }
}

// ------------------------------------------------------------------ PAIR_DATA codec

#[test]
fn codec_vectors_and_refusals() {
    let msgs = [
        m01(1),
        m02(),
        m03(3),
        Msg::Bootstrap(vec![9; 5]),
        Msg::BootstrapReply(vec![8; 3]),
    ];
    let mut all = String::new();
    for m in &msgs {
        let b = m.encode().unwrap();
        assert_eq!(b[0], m.type_byte());
        assert_eq!(&Msg::decode(&b).unwrap(), m);
        // Every proper prefix is refused, and any trailing byte is refused.
        for n in 0..b.len() {
            assert!(Msg::decode(&b[..n]).is_err(), "type {} prefix {n}", b[0]);
        }
        let mut t = b.clone();
        t.push(0);
        assert_eq!(Msg::decode(&t), Err(BadMsg::Trailing));
        // Only record the short ones in full (the bundle one is 1,883 bytes of one value).
        all += &format!("{:02x} len {} sha {}\n", b[0], b.len(), hex(&sha(&b)));
    }
    // Exact lengths: type + 2 + 1883 + 2 + 3 for "Sam".
    assert_eq!(m01(1).encode().unwrap().len(), 1 + 2 + 1883 + 2 + 3);
    assert_eq!(m02().encode().unwrap().len(), 1 + 32 + 8);
    assert_eq!(m03(3).encode().unwrap().len(), 1 + 101); // type + YPC1 tag + identity 33 + signature 64 (endpoint/src/pairing.rs)
    vector("pair-data-lengths.txt", all.trim());
    // Short messages in full.
    vector("pair-data-02.hex", &hex(&m02().encode().unwrap()));
    vector(
        "pair-data-04.hex",
        &hex(&Msg::Bootstrap(vec![9; 5]).encode().unwrap()),
    );
    // Refusals: empty, unknown types (06 and 07 are out of scope and so unknown here).
    assert_eq!(Msg::decode(&[]), Err(BadMsg::Empty));
    for t in [0x00u8, 0x08, 0xff] {
        assert_eq!(Msg::decode(&[t, 0]), Err(BadMsg::UnknownType(t)));
    }
    // Bundle length must be exactly 1,883 (checked before the bytes are read).
    let mut b = m01(1).encode().unwrap();
    b[1..3].copy_from_slice(&1_882u16.to_be_bytes());
    assert_eq!(Msg::decode(&b), Err(BadMsg::BundleLength));
    b[1..3].copy_from_slice(&1_884u16.to_be_bytes());
    assert_eq!(Msg::decode(&b), Err(BadMsg::BundleLength));
    assert_eq!(
        Msg::Bundle {
            bundle: vec![0; 1_882],
            name: "x".into()
        }
        .encode(),
        Err(BadMsg::BundleLength)
    );
    // Name: 64 bytes fine, 65 refused, invalid UTF-8 refused, empty allowed (nothing forbids it).
    let nm = |n: &str| Msg::Bundle {
        bundle: bundle(1),
        name: n.into(),
    };
    assert!(Msg::decode(&nm(&"n".repeat(64)).encode().unwrap()).is_ok());
    assert_eq!(nm(&"n".repeat(65)).encode(), Err(BadMsg::NameTooLong));
    let mut raw = nm("ab").encode().unwrap();
    let at = raw.len() - 2;
    raw[at] = 0xff;
    assert_eq!(Msg::decode(&raw), Err(BadMsg::NameNotUtf8));
    let mut raw = nm("ab").encode().unwrap();
    let at = raw.len() - 4;
    raw[at..at + 2].copy_from_slice(&65u16.to_be_bytes());
    assert_eq!(Msg::decode(&raw), Err(BadMsg::NameTooLong));
    assert!(Msg::decode(&nm("").encode().unwrap()).is_ok());
    // A 04 whose length does not fit is refused; an oversize one is not encodable in one Noise message.
    assert_eq!(Msg::decode(&[0x04, 0, 5, 1, 2]), Err(BadMsg::Truncated));
    assert_eq!(
        Msg::Bootstrap(vec![0; MAX_TRANSPORT_PLAINTEXT]).encode(),
        Err(BadMsg::TooLong)
    );
    assert!(
        Msg::Bootstrap(vec![0; MAX_TRANSPORT_PLAINTEXT - 3])
            .encode()
            .is_ok()
    );
}

fn sha(b: &[u8]) -> [u8; 32] {
    use sha2::{Digest, Sha256};
    Sha256::digest(b).into()
}

// ------------------------------------------------------------------ phase table

fn pair_up() -> (Phase, Phase) {
    (
        Phase::new(Role::Initiator, Link::Original),
        Phase::new(Role::Responder, Link::Original),
    )
}

/// Walk the whole table in the proposal's order; returns both phases at Ready.
fn happy() -> (Phase, Phase) {
    let (mut i, mut r) = pair_up();
    i.sent(&m01(1)).unwrap();
    r.sent(&m01(2)).unwrap();
    assert_eq!(r.receive(&m01(1)), Ok(Outcome::Accepted));
    assert_eq!(i.receive(&m01(2)), Ok(Outcome::Accepted));
    i.sent(&m02()).unwrap(); // only after the initiator received the responder's 01
    assert_eq!(r.receive(&m02()), Ok(Outcome::Accepted));
    i.sent(&m03(1)).unwrap();
    r.sent(&m03(2)).unwrap();
    assert_eq!(i.receive(&m03(2)), Ok(Outcome::Accepted));
    assert_eq!(r.receive(&m03(1)), Ok(Outcome::Accepted));
    i.mark_confirmed().unwrap();
    r.mark_confirmed().unwrap();
    i.sent(&Msg::Bootstrap(vec![3; 40])).unwrap();
    assert_eq!(
        r.receive(&Msg::Bootstrap(vec![3; 40])),
        Ok(Outcome::Accepted)
    );
    r.sent(&Msg::BootstrapReply(vec![4; 10])).unwrap();
    assert_eq!(
        i.receive(&Msg::BootstrapReply(vec![4; 10])),
        Ok(Outcome::Accepted)
    );
    (i, r)
}

#[test]
fn phase_happy_path_and_repeats() {
    let (mut i, mut r) = happy();
    // Exact repeats of 03, 04 and 05 are accepted and change nothing.
    assert_eq!(i.receive(&m03(2)), Ok(Outcome::Repeat));
    assert_eq!(r.receive(&m03(1)), Ok(Outcome::Repeat));
    assert_eq!(r.receive(&Msg::Bootstrap(vec![3; 40])), Ok(Outcome::Repeat));
    assert_eq!(
        i.receive(&Msg::BootstrapReply(vec![4; 10])),
        Ok(Outcome::Repeat)
    );
    assert!(!i.is_dead() && !r.is_dead());
    // A repeat that differs by one byte aborts.
    let mut other = vec![3; 40];
    other[39] = 0;
    assert_eq!(
        r.receive(&Msg::Bootstrap(other)),
        Err(Abort::DifferentRepeat(0x04))
    );
    assert!(r.is_dead());
    assert_eq!(r.receive(&m03(1)), Err(Abort::Dead));
}

#[test]
fn phase_wrong_role_aborts() {
    // A responder never sends 02 or 04 (receiving them as an initiator aborts); an initiator never sends 05.
    let (mut i, _) = pair_up();
    i.receive(&m01(2)).unwrap();
    assert_eq!(i.receive(&m02()), Err(Abort::WrongRole(0x02)));
    let (mut i, _) = pair_up();
    assert_eq!(
        i.receive(&Msg::Bootstrap(vec![1])),
        Err(Abort::WrongRole(0x04))
    );
    let (_, mut r) = pair_up();
    assert_eq!(
        r.receive(&Msg::BootstrapReply(vec![1])),
        Err(Abort::WrongRole(0x05))
    );
    // The sender-side checks agree.
    let (mut i, mut r) = pair_up();
    assert!(r.sent(&m02()).is_err());
    assert!(i.sent(&Msg::BootstrapReply(vec![1])).is_err());
}

#[test]
fn phase_out_of_order_aborts() {
    // 02 before 01, 03 before 02, 04 before Confirmed, 05 before 04: each aborts.
    let (_, mut r) = pair_up();
    assert_eq!(r.receive(&m02()), Err(Abort::OutOfPhase(0x02)));
    let (_, mut r) = pair_up();
    r.receive(&m01(1)).unwrap();
    assert_eq!(r.receive(&m03(1)), Err(Abort::OutOfPhase(0x03)));
    let (_, mut r) = pair_up();
    r.receive(&m01(1)).unwrap();
    r.receive(&m02()).unwrap();
    assert_eq!(
        r.receive(&Msg::Bootstrap(vec![1])),
        Err(Abort::OutOfPhase(0x04))
    );
    let (mut i, _) = pair_up();
    i.receive(&m01(2)).unwrap();
    assert_eq!(
        i.receive(&Msg::BootstrapReply(vec![1])),
        Err(Abort::OutOfPhase(0x05))
    );
    // 01 not first, and 01 twice.
    let (_, mut r) = pair_up();
    r.receive(&m01(1)).unwrap();
    r.receive(&m02()).unwrap();
    assert_eq!(r.receive(&m01(1)), Err(Abort::Duplicate(0x01)));
    let (_, mut r) = pair_up();
    r.receive(&m01(1)).unwrap();
    assert_eq!(r.receive(&m01(1)), Err(Abort::Duplicate(0x01)));
    // 02 twice.
    let (_, mut r) = pair_up();
    r.receive(&m01(1)).unwrap();
    r.receive(&m02()).unwrap();
    assert_eq!(r.receive(&m02()), Err(Abort::Duplicate(0x02)));
    // The initiator cannot send 02 before it has received the responder's 01, or twice.
    let (mut i, _) = pair_up();
    assert!(i.sent(&m02()).is_err());
    let (mut i, _) = pair_up();
    i.receive(&m01(2)).unwrap();
    i.sent(&m02()).unwrap();
    assert!(i.sent(&m02()).is_err());
    // A confirmation cannot be sent before the secret exchange is done.
    let (mut i, mut r) = pair_up();
    i.sent(&m01(1)).unwrap();
    assert!(i.sent(&m03(1)).is_err());
    r.sent(&m01(2)).unwrap();
    r.receive(&m01(1)).unwrap();
    assert!(r.sent(&m03(2)).is_err()); // responder has not yet received 02
}

#[test]
fn phase_different_confirmation_repeat_aborts() {
    let (mut i, _) = happy();
    assert_eq!(i.receive(&m03(9)), Err(Abort::DifferentRepeat(0x03)));
}

#[test]
fn phase_resumed_link_accepts_only_03_04_05() {
    for role in [Role::Initiator, Role::Responder] {
        let mut p = Phase::resumed(role, &m03(2));
        assert_eq!(p.receive(&m01(1)), Err(Abort::OutOfPhase(0x01)));
        let mut p = Phase::resumed(role, &m03(2));
        assert_eq!(
            p.receive(&m02()),
            Err(if role == Role::Initiator {
                Abort::WrongRole(0x02)
            } else {
                Abort::OutOfPhase(0x02)
            })
        );
    }
    // Responder, resumed after a restart: 04 is accepted (the initiator repeats it), and a second copy is a repeat.
    let mut r = Phase::resumed(Role::Responder, &m03(1));
    assert_eq!(
        r.receive(&Msg::Bootstrap(vec![3; 40])),
        Ok(Outcome::Accepted)
    );
    assert_eq!(r.receive(&Msg::Bootstrap(vec![3; 40])), Ok(Outcome::Repeat));
    // Initiator resumed: 05 only after it has re-sent 04.
    let mut i = Phase::resumed(Role::Initiator, &m03(2));
    assert_eq!(
        i.receive(&Msg::BootstrapReply(vec![4])),
        Err(Abort::OutOfPhase(0x05))
    );
    let mut i = Phase::resumed(Role::Initiator, &m03(2));
    i.sent(&Msg::Bootstrap(vec![3; 40])).unwrap();
    assert_eq!(
        i.receive(&Msg::BootstrapReply(vec![4])),
        Ok(Outcome::Accepted)
    );
}

// ------------------------------------------------------------------ signed bytes

fn id(first: u8, rest: u8) -> [u8; 33] {
    let mut v = [rest; 33];
    v[0] = first;
    v
}

#[test]
fn confirm_v2_signed_bytes() {
    let (ia, ib) = (id(5, 0x10), id(5, 0x20));
    let (ba, bb) = (vec![0xa1; 1_883], vec![0xb2; 1_883]);
    let hash = [0xcc; 32];
    let secret = [0xdd; 32];
    let week = 2_912u64;
    let s = confirm_v2_bytes((&ia, &ba), (&ib, &bb), &hash, week, &secret);
    // 23 (domain + NUL) + 2 x (4 + 1,883) + 32 + 8 + 32.
    assert_eq!(&s[..23], b"Yap pairing confirm v2\0");
    assert_eq!(s.len(), 23 + 2 * (4 + 1_883) + 32 + 8 + 32);
    // Both phones build the same bytes whichever bundle they call first.
    assert_eq!(
        s,
        confirm_v2_bytes((&ib, &bb), (&ia, &ba), &hash, week, &secret)
    );
    // Bundles sit in identity order, each with a 4-byte big-endian length.
    assert_eq!(&s[23..27], &1_883u32.to_be_bytes());
    assert_eq!(s[27], 0xa1);
    // Every input is covered on its own.
    assert_ne!(
        s,
        confirm_v2_bytes((&ia, &bb), (&ib, &ba), &hash, week, &secret)
    ); // bundles swapped against identities
    assert_ne!(
        s,
        confirm_v2_bytes((&ia, &ba), (&ib, &bb), &[0xcd; 32], week, &secret)
    );
    assert_ne!(
        s,
        confirm_v2_bytes((&ia, &ba), (&ib, &bb), &hash, week + 1, &secret)
    );
    assert_ne!(
        s,
        confirm_v2_bytes((&ia, &ba), (&ib, &bb), &hash, week, &[0xde; 32])
    );
    let mut b2 = ba.clone();
    b2[1_000] ^= 1;
    assert_ne!(
        s,
        confirm_v2_bytes((&ia, &b2), (&ib, &bb), &hash, week, &secret)
    );
    // The v2 domain string is not the v1 one: a v1 signature (under "Yap pairing confirmation v1\0") signs other bytes.
    assert!(!s.starts_with(b"Yap pairing confirmation v1\0"));
    // A fixed vector: SHA-256 of the signed bytes, and the secret-commitment tail in full.
    vector("confirm-v2-sha256.hex", &hex(&sha(&s)));
    vector("confirm-v2-tail.hex", &hex(&s[s.len() - 72..]));
    // Week is 8 bytes big-endian, immediately before the 32-byte secret commitment.
    assert_eq!(&s[s.len() - 40..s.len() - 32], &week.to_be_bytes());
}

// ------------------------------------------------------------------ starting week

const BOUNDARY: u64 = 2_912 * WEEK_MS; // a week boundary

#[test]
fn starting_week_boundaries() {
    // The week containing (time - 5 minutes).
    assert_eq!(starting_week(BOUNDARY), 2_911); // exactly on the boundary: 5 minutes earlier is last week
    assert_eq!(starting_week(BOUNDARY + FIVE_MIN_MS - 1), 2_911);
    assert_eq!(starting_week(BOUNDARY + FIVE_MIN_MS), 2_912); // 5 minutes after: this week
    assert_eq!(starting_week(BOUNDARY - 1), 2_911);
    assert_eq!(starting_week(3), 0); // no underflow near zero
    assert_eq!(starting_week(0), 0);

    // Initiator just after the boundary (1 minute), responder just before (1 minute behind that = well inside 5).
    let start = starting_week(BOUNDARY + 60_000);
    assert_eq!(start, 2_911);
    assert_eq!(accept_starting_week(BOUNDARY - 60_000, start), Ok(2_911)); // responder steps to its own week
    assert_eq!(accept_starting_week(BOUNDARY + 60_000, start), Ok(2_912)); // steps forward
    // Responder exactly 5 minutes behind an initiator who is 5 minutes into the new week.
    let start = starting_week(BOUNDARY + FIVE_MIN_MS); // 2,912
    assert_eq!(accept_starting_week(BOUNDARY, start), Ok(2_912));
    // More than 5 minutes behind across the boundary: its week is earlier than the start, so it refuses.
    assert_eq!(accept_starting_week(BOUNDARY - 1, start), Err(CheckClock));
    // Initiator 5 min 30 s into the week, responder 6 minutes behind it (before the boundary).
    let init = BOUNDARY + 330_000;
    assert_eq!(starting_week(init), 2_912);
    assert_eq!(accept_starting_week(init - 360_000, 2_912), Err(CheckClock));
    // Own week later: one week later accepted, a second week later refused.
    assert_eq!(accept_starting_week(BOUNDARY + WEEK_MS, 2_912), Ok(2_913));
    assert_eq!(
        accept_starting_week(BOUNDARY + 2 * WEEK_MS, 2_912),
        Err(CheckClock)
    );
    assert_eq!(
        accept_starting_week(BOUNDARY + 2 * WEEK_MS - 1, 2_912),
        Ok(2_913)
    );
    assert_eq!(accept_starting_week(0, u64::MAX), Err(CheckClock)); // no overflow
}

// ------------------------------------------------------------------ PAIR_FIND dispatch

fn find(c: &Commitment) -> Vec<u8> {
    let mut v = vec![1];
    v.extend_from_slice(c);
    v
}
const HS: [u8; 48] = [0; 48];

#[test]
fn find_wrong_length_or_version_is_ignored_before_lookup() {
    let mut d = Dispatcher::default();
    d.show_qr(1, [1; 32]);
    let good = find(&[1; 32]);
    for n in [0usize, 1, 32, 34, 65] {
        let mut b = good.clone();
        b.resize(n, 0);
        assert_eq!(d.on_find(10, &b), Find::Ignored, "len {n}");
    }
    let mut v2 = good.clone();
    v2[0] = 2;
    assert_eq!(d.on_find(10, &v2), Find::Ignored);
    v2[0] = 0;
    assert_eq!(d.on_find(10, &v2), Find::Ignored);
    // One flipped bit of the commitment is no match (all 32 bytes compare).
    for bit in 0..256 {
        let mut c = [1u8; 32];
        c[bit / 8] ^= 1 << (bit % 8);
        assert_eq!(d.on_find(10, &find(&c)), Find::NoMatch);
    }
    assert_eq!(d.on_find(10, &good), Find::Bound(1));
}

#[test]
fn handshake_without_bound_attempt_does_no_work() {
    let mut d = Dispatcher::default();
    d.show_qr(1, [1; 32]);
    assert_eq!(d.on_handshake(10, &HS, 0), Start::DropUnbound);
    // Wrong lengths drop even on a bound link: 47, 49 and 0 bytes.
    assert_eq!(d.on_find(10, &find(&[1; 32])), Find::Bound(1));
    for n in [0usize, 47, 49, 149] {
        assert_eq!(d.on_handshake(10, &vec![0; n], 0), Start::DropLength);
    }
    // And on an unbound link a wrong length is still dropped as length.
    assert_eq!(d.on_handshake(99, &[0; 49], 0), Start::DropLength);
}

#[test]
fn handshake_start_rate_and_state_choice() {
    let mut d = Dispatcher::default();
    d.show_qr(1, [1; 32]);
    d.on_find(10, &find(&[1; 32]));
    // Scanned: the original handshake; a second start inside 10 seconds is dropped; at exactly 10 s it runs.
    assert_eq!(d.on_handshake(10, &HS, 1_000), Start::Original(1));
    assert_eq!(d.on_handshake(10, &HS, 10_999), Start::DropRate);
    assert_eq!(d.on_handshake(10, &HS, 11_000), Start::Original(1));
    // Handshake or Exchange states have neither start.
    d.set_state(1, AttemptState::Handshake);
    assert_eq!(d.on_handshake(10, &HS, 30_000), Start::DropState(1));
    d.set_state(1, AttemptState::Exchange);
    assert_eq!(d.on_handshake(10, &HS, 30_000), Start::DropState(1));
    // Confirmed and Ready: the resume handshake.
    d.set_state(1, AttemptState::Confirmed);
    assert_eq!(d.on_handshake(10, &HS, 40_000), Start::Resume(1));
    d.set_state(1, AttemptState::Ready);
    assert_eq!(d.on_handshake(10, &HS, 60_000), Start::Resume(1));
}

#[test]
fn at_most_three_lookup_values_and_two_retained() {
    let mut d = Dispatcher::default();
    // Three attempts reach Confirmed one after another; a new QR is open each time.
    for n in 1..=3u32 {
        d.show_qr(n, [n as u8; 32]);
        assert!(d.lookup_values() <= 3);
        d.confirm_shown();
    }
    assert_eq!(d.erased_early, vec![1]); // the oldest ended early
    d.show_qr(4, [4; 32]);
    assert_eq!(d.lookup_values(), 3); // shown + 2 retained
    assert_eq!(d.on_find(1, &find(&[1; 32])), Find::NoMatch); // attempt 1 is gone
    assert_eq!(d.on_find(2, &find(&[2; 32])), Find::Bound(2));
    assert_eq!(d.on_find(3, &find(&[3; 32])), Find::Bound(3));
    assert_eq!(d.on_find(4, &find(&[4; 32])), Find::Bound(4));
    // Opening a new QR did not remove the retained attempts (shown 4 replaced nothing else).
    d.show_qr(5, [5; 32]);
    assert_eq!(d.on_find(6, &find(&[2; 32])), Find::Bound(2));
    // The replaced shown QR (4) is no longer looked up.
    assert_eq!(d.on_find(7, &find(&[4; 32])), Find::NoMatch);
}

#[test]
fn bound_link_rules() {
    let mut d = Dispatcher::default();
    d.show_qr(1, [1; 32]);
    d.confirm_shown();
    d.show_qr(2, [2; 32]);
    assert_eq!(d.on_find(10, &find(&[1; 32])), Find::Bound(1));
    // The same attempt again on the same link is idempotent; another attempt on that link is refused.
    assert_eq!(d.on_find(10, &find(&[1; 32])), Find::AlreadyBound(1));
    assert_eq!(d.on_find(10, &find(&[2; 32])), Find::Refused);
    assert_eq!(d.is_bound(10), Some(1));
    // At most 4 bound links per attempt.
    for l in 11..=13 {
        assert_eq!(d.on_find(l, &find(&[1; 32])), Find::Bound(1));
    }
    assert_eq!(d.bound_count(1), 4);
    assert_eq!(d.on_find(14, &find(&[1; 32])), Find::Refused);
    assert_eq!(d.is_bound(14), None);
    // Two links both complete a resume handshake: the first wins, the rest are unbound.
    d.resume_finished(1, 12);
    assert_eq!(d.bound_count(1), 1);
    assert_eq!(d.is_bound(12), Some(1));
    assert_eq!(d.is_bound(10), None);
    assert_eq!(d.on_handshake(10, &HS, 0), Start::DropUnbound);
    // Deadline erases the attempt and its links.
    d.expire(1);
    assert_eq!(d.is_bound(12), None);
    assert_eq!(d.on_find(15, &find(&[1; 32])), Find::NoMatch);
}

// ------------------------------------------------------------------ queue hand-off

#[test]
fn queue_moves_and_resends_exact_bytes() {
    let mut q = Queue::new(1);
    q.push(b"kind03".to_vec());
    q.push(b"later".to_vec());
    assert_eq!(q.hand_over(), Some((1, b"kind03".to_vec())));
    // Link 1 is replaced by link 2 after a resume handshake.
    let out = q.move_to(2);
    // The packet already handed to link 1 is sent again, byte for byte, and the unsent one moves.
    assert_eq!(out, vec![(2, b"kind03".to_vec())]);
    assert_eq!(q.link, 2);
    // The unsent packet goes out on the new link, never the old one.
    assert_eq!(q.hand_over(), Some((2, b"later".to_vec())));
    assert_eq!(q.hand_over(), None);
}

// ------------------------------------------------------------------ Ready-responder loss and restart

fn qr(seed: u8) -> Qr {
    let mut identity = [seed; 33];
    identity[0] = if seed.is_multiple_of(2) { 0x02 } else { 0x03 };
    Qr {
        identity,
        nonce: [seed.wrapping_add(1); 16],
        bundle_hash: [seed.wrapping_add(2); 32],
        token: [seed.wrapping_add(3); 16],
        pairing_key: [seed.wrapping_add(4); 32],
    }
}

/// Run a resume handshake from saved state only (the objects of the first run are gone).
fn resume_from_saved(
    init: &Saved,
    resp: &Saved,
    a: &Qr,
    b: &Qr,
) -> Result<(snow::TransportState, snow::TransportState), snow::Error> {
    // Prologue: "Yap pairing v2 resume" + original hash + both identity keys in order,
    // rebuilt from the saved fields alone.
    let mut pro = b"Yap pairing v2 resume".to_vec();
    pro.extend_from_slice(&init.original_hash);
    pro.extend_from_slice(&init.identity_small);
    pro.extend_from_slice(&init.identity_large);
    let mut pro_r = b"Yap pairing v2 resume".to_vec();
    pro_r.extend_from_slice(&resp.original_hash);
    pro_r.extend_from_slice(&resp.identity_small);
    pro_r.extend_from_slice(&resp.identity_large);
    // And it must equal what the library function builds from the QRs.
    assert_eq!(pro, resume_prologue(a, b, &init.original_hash));
    let mut i = build(true, &init.psk, &pro);
    let mut r = build(false, &resp.psk, &pro_r);
    let (mut m1, mut m2, mut out) = ([0u8; 65_535], [0u8; 65_535], [0u8; 65_535]);
    let n1 = i.write_message(&[], &mut m1)?;
    assert!(length_gate(&m1[..n1]));
    r.read_message(&m1[..n1], &mut out)?;
    let n2 = r.write_message(&[], &mut m2)?;
    assert!(length_gate(&m2[..n2]));
    i.read_message(&m2[..n2], &mut out)?;
    Ok((i.into_transport_mode()?, r.into_transport_mode()?))
}

#[test]
fn ready_responder_restart_and_resume() {
    let (a, b) = (qr(10), qr(21));
    let (s, l) = ordered(&a, &b);
    let psk = derive_psk(&a, &b);
    let done = run(
        &psk,
        &original_prologue(&a, &b),
        &psk,
        &original_prologue(&a, &b),
    )
    .unwrap();
    let original_hash: [u8; 32] = done.hash_initiator.clone().try_into().unwrap();
    assert_eq!(done.hash_initiator, done.hash_responder);

    let cached_kind03 = vec![0x03; 64];
    let cached_kind04 = vec![0x04; 48];
    let mk = |role, local: [u8; 32], remote: [u8; 32], cache: Vec<u8>, peer03: [u8; 101]| Saved {
        psk,
        original_hash,
        identity_small: s.identity,
        identity_large: l.identity,
        role,
        local_commitment: local,
        remote_commitment: remote,
        cached_bootstrap: Some(cache),
        peer_confirmation: peer03,
        group_join: None,
        deadline_ms: 600_000,
    };
    let conf = |m: Msg| -> [u8; 101] { m.encode().unwrap()[1..].try_into().unwrap() };
    let init_saved = mk(
        Role::Initiator,
        [1; 32],
        [2; 32],
        cached_kind03.clone(),
        conf(m03(2)),
    );
    let resp_saved = mk(
        Role::Responder,
        [2; 32],
        [1; 32],
        cached_kind04.clone(),
        conf(m03(1)),
    );

    // First run: the responder reaches Ready (accepted 04 and sent 05), then both phones restart.
    let (i_phase, r_phase) = happy();
    assert!(i_phase.confirmed() && r_phase.confirmed());
    drop((i_phase, r_phase, done));

    // Saved state survives a restart byte for byte, and nothing else is needed.
    let init_bytes = init_saved.encode();
    let resp_bytes = resp_saved.encode();
    let init_back = Saved::decode(&init_bytes).unwrap();
    let resp_back = Saved::decode(&resp_bytes).unwrap();
    assert_eq!(init_back, init_saved);
    assert_eq!(resp_back, resp_saved);
    // Truncated or extended saved state is refused, not half-loaded.
    for n in 0..init_bytes.len() {
        assert!(Saved::decode(&init_bytes[..n]).is_none(), "prefix {n}");
    }
    let mut longer = init_bytes.clone();
    longer.push(0);
    assert!(Saved::decode(&longer).is_none());

    // The responder is Ready with no QR open; the initiator asks again with PAIR_FIND.
    let mut d = Dispatcher::default();
    d.show_qr(7, resp_back.local_commitment);
    d.confirm_shown();
    d.set_state(7, AttemptState::Ready);
    assert_eq!(
        d.on_find(1, &find(&resp_back.local_commitment)),
        Find::Bound(7)
    );
    assert_eq!(d.on_handshake(1, &[0; 48], 1_000), Start::Resume(7));

    // A fresh Noise handshake with the same psk, roles and the resume prologue.
    assert!(init_back.alive_at(599_999) && resp_back.alive_at(599_999));
    let (mut ti, mut tr) = resume_from_saved(&init_back, &resp_back, &a, &b).unwrap();

    // The initiator repeats 04 from its exact cached bytes; the responder, restarted, takes it as new
    // (it has no in-memory copy) and answers with its exact cached 05.
    let mut ip = Phase::resumed(Role::Initiator, &m03(2));
    // Q10: after the restart only an exact repeat of the saved 03 is accepted.
    assert_eq!(rp_check(&resp_back), Ok(Outcome::Repeat));
    let mut rp = Phase::resumed(Role::Responder, &m03(1));
    let m04 = Msg::Bootstrap(init_back.cached_bootstrap.clone().unwrap());
    ip.sent(&m04).unwrap();
    let mut buf = [0u8; 65_535];
    let mut out = [0u8; 65_535];
    let n = ti.write_message(&m04.encode().unwrap(), &mut buf).unwrap();
    let got = tr.read_message(&buf[..n], &mut out).unwrap();
    let rx = Msg::decode(&out[..got]).unwrap();
    assert_eq!(rx, Msg::Bootstrap(cached_kind03));
    assert_eq!(rp.receive(&rx), Ok(Outcome::Accepted));
    let m05 = Msg::BootstrapReply(resp_back.cached_bootstrap.clone().unwrap());
    rp.sent(&m05).unwrap();
    let n = tr.write_message(&m05.encode().unwrap(), &mut buf).unwrap();
    let got = ti.read_message(&buf[..n], &mut out).unwrap();
    let rx = Msg::decode(&out[..got]).unwrap();
    assert_eq!(rx, Msg::BootstrapReply(cached_kind04));
    assert_eq!(ip.receive(&rx), Ok(Outcome::Accepted));

    // A resume handshake with the wrong saved hash, or after the deadline, does not happen.
    let mut wrong = init_back.clone();
    wrong.original_hash[0] ^= 1;
    assert!(resume_from_saved(&wrong, &resp_back, &a, &b).is_err());
    assert!(!resp_back.alive_at(600_000));
    d.expire(7);
    assert_eq!(
        d.on_find(1, &find(&resp_back.local_commitment)),
        Find::NoMatch
    );
}

#[test]
fn restart_before_confirmed_leaves_nothing_to_resume() {
    // The proposal: a restart before Confirmed cancels the attempt. The dispatcher has no
    // retained entry for a Scanned attempt after a restart (the shown QR is gone with it).
    let d = Dispatcher::default();
    assert_eq!(d.lookup_values(), 0);
}

/// A restarted responder built from the saved state sees the peer's `03` again.
fn rp_check(saved: &Saved) -> Result<Outcome, Abort> {
    let saved03 = Msg::decode(&[&[0x03u8][..], &saved.peer_confirmation[..]].concat()).unwrap();
    let mut p = Phase::resumed(saved.role, &saved03);
    p.receive(&saved03)
}

#[test]
fn q10_restarted_phone_accepts_only_the_exact_saved_confirmation() {
    let mut p = Phase::resumed(Role::Responder, &m03(1));
    assert_eq!(p.receive(&m03(1)), Ok(Outcome::Repeat));
    // Any other confirmation, even a well-formed one, aborts.
    let mut p = Phase::resumed(Role::Responder, &m03(1));
    assert_eq!(p.receive(&m03(9)), Err(Abort::DifferentRepeat(0x03)));
    assert!(p.is_dead());
    // One flipped bit of the signature aborts.
    let mut other = match m03(1) {
        Msg::Confirm {
            identity,
            mut signature,
        } => {
            signature[63] ^= 1;
            Msg::Confirm {
                identity,
                signature,
            }
        }
        _ => unreachable!(),
    };
    let mut p = Phase::resumed(Role::Initiator, &m03(1));
    assert_eq!(p.receive(&other), Err(Abort::DifferentRepeat(0x03)));
    other = m03(1);
    let mut p = Phase::resumed(Role::Initiator, &m03(1));
    assert_eq!(p.receive(&other), Ok(Outcome::Repeat));
}

#[test]
fn q4_confirmation_record_is_101_bytes_with_the_ypc1_tag() {
    let b = m03(3).encode().unwrap();
    assert_eq!(b.len(), 102);
    assert_eq!(&b[1..5], b"YPC1");
    assert_eq!(Msg::decode(&b), Ok(m03(3)));
    let mut bad = b.clone();
    bad[1] = b'X';
    assert_eq!(Msg::decode(&bad), Err(BadMsg::ConfirmTag));
    assert_eq!(Msg::decode(&b[..101]), Err(BadMsg::Truncated)); // the 97-byte reading is refused
    // Saved state with a confirmation that lacks the tag is refused.
    let (a, c) = (qr(10), qr(21));
    let (s1, l1) = ordered(&a, &c);
    let good = Saved {
        psk: [1; 32],
        original_hash: [2; 32],
        identity_small: s1.identity,
        identity_large: l1.identity,
        role: Role::Responder,
        local_commitment: [3; 32],
        remote_commitment: [4; 32],
        cached_bootstrap: None,
        peer_confirmation: b[1..].try_into().unwrap(),
        group_join: None,
        deadline_ms: 5,
    };
    assert_eq!(Saved::decode(&good.encode()), Some(good.clone()));
    let mut no_tag = good.clone();
    no_tag.peer_confirmation[0] = 0;
    assert_eq!(Saved::decode(&no_tag.encode()), None);
}

#[test]
fn q5_bootstrap_bodies_refuse_zero_length_and_keep_the_noise_limit() {
    assert_eq!(Msg::decode(&[0x04, 0, 0]), Err(BadMsg::EmptyBootstrap));
    assert_eq!(Msg::decode(&[0x05, 0, 0]), Err(BadMsg::EmptyBootstrap));
    assert_eq!(Msg::Bootstrap(vec![]).encode(), Err(BadMsg::EmptyBootstrap));
    assert_eq!(
        Msg::BootstrapReply(vec![]).encode(),
        Err(BadMsg::EmptyBootstrap)
    );
    // A length that does not match the remaining bytes is refused either way.
    assert_eq!(Msg::decode(&[0x04, 0, 3, 1, 2]), Err(BadMsg::Truncated));
    assert_eq!(Msg::decode(&[0x04, 0, 1, 1, 2]), Err(BadMsg::Trailing));
    // The endpoint has no smaller bootstrap cap, so only Noise's limit applies.
    assert!(
        Msg::Bootstrap(vec![0; MAX_TRANSPORT_PLAINTEXT - 3])
            .encode()
            .is_ok()
    );
    assert_eq!(
        Msg::Bootstrap(vec![0; MAX_TRANSPORT_PLAINTEXT - 2]).encode(),
        Err(BadMsg::TooLong)
    );
}

#[test]
fn q7_a_second_find_for_another_attempt_keeps_the_first_binding() {
    let mut d = Dispatcher::default();
    d.show_qr(1, [1; 32]);
    d.confirm_shown();
    d.show_qr(2, [2; 32]);
    assert_eq!(d.on_find(10, &find(&[1; 32])), Find::Bound(1));
    assert_eq!(d.on_find(10, &find(&[2; 32])), Find::Refused);
    assert_eq!(d.is_bound(10), Some(1)); // not unbound, not re-bound
    assert_eq!(d.on_handshake(10, &HS, 0), Start::Resume(1));
}

#[test]
fn q9_no_cap_on_incoming_finds() {
    let mut d = Dispatcher::default();
    d.show_qr(1, [1; 32]);
    // The same link may send as many finds as it likes; none is dropped for rate.
    assert_eq!(d.on_find(10, &find(&[1; 32])), Find::Bound(1));
    for _ in 0..1_000 {
        assert_eq!(d.on_find(10, &find(&[1; 32])), Find::AlreadyBound(1));
    }
}

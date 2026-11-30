//! `PAIR_DATA` `06` and `07` (group join over the pairing link), encrypted-pairing section 3
//! "Group join over this link" and group-encryption section 5a. The libsignal message is opaque
//! test bytes here (type byte 2 or 3, then filler); real libsignal is not used in this file.

use std::fs;
use yap_endpoint::pair_link::*;

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn vector(name: &str, got: &str) {
    let path = format!(
        "{}/tests/pair_link_vectors/{name}",
        env!("CARGO_MANIFEST_DIR")
    );
    if std::env::var("YAP_WRITE_VECTORS").is_ok() {
        fs::write(&path, format!("{got}\n")).unwrap();
    }
    assert_eq!(fs::read_to_string(&path).unwrap().trim(), got, "{name}");
}

const G1: [u8; 16] = [0x61; 16];
const G2: [u8; 16] = [0x62; 16];

fn opaque(kind: u8, n: usize) -> Vec<u8> {
    let mut v = vec![kind];
    v.extend((0..n).map(|i| (i * 7) as u8));
    v
}
fn inv() -> Msg {
    Msg::Invitation(opaque(2, 40))
}
fn req() -> Msg {
    Msg::JoinRequest(opaque(3, 90))
}
fn y2(group: [u8; 16]) -> Ygj1 {
    Ygj1 {
        created_ms: 1_795_780_800_000,
        kind: 2,
        group,
        request: vec![],
    }
}
fn y1(group: [u8; 16], request: &[u8]) -> Ygj1 {
    Ygj1 {
        created_ms: 1_795_780_800_000,
        kind: 1,
        group,
        request: request.to_vec(),
    }
}
fn m03(seed: u8) -> Msg {
    Msg::Confirm {
        identity: [seed; 33],
        signature: [seed; 64],
    }
}
fn ident(first: u8, rest: u8) -> [u8; 33] {
    let mut v = [rest; 33];
    v[0] = first;
    v
}
fn cand_of(id: &[u8; 33]) -> [u8; 32] {
    id[1..].try_into().unwrap()
}

/// Both phones reach bootstrap complete (initiator received `05`, responder sent it).
/// `inviter_is_initiator` says who showed the group QR.
fn ready(inviter_is_initiator: bool, bound_joiner: bool) -> (Phase, Phase, [u8; 33], [u8; 33]) {
    let id_i = ident(0x02, 0x10); // smaller identity: the Noise initiator
    let id_r = ident(0x03, 0x20);
    let gj = |inviter: bool, peer: [u8; 33]| GroupJoin {
        inviter,
        peer_identity: peer,
        bound: if inviter || bound_joiner {
            Some(G1)
        } else {
            None
        },
        invited_sent: false,
        request: None,
    };
    let mut i =
        Phase::new(Role::Initiator, Link::Original).with_group_join(gj(inviter_is_initiator, id_r));
    let mut r = Phase::new(Role::Responder, Link::Original)
        .with_group_join(gj(!inviter_is_initiator, id_i));
    let b = |s: u8| Msg::Bundle {
        bundle: vec![s; BUNDLE_LEN],
        name: "n".into(),
    };
    i.sent(&b(1)).unwrap();
    r.sent(&b(2)).unwrap();
    r.receive(&b(1)).unwrap();
    i.receive(&b(2)).unwrap();
    let sec = Msg::Secret {
        secret: [7; 32],
        week: 1,
    };
    i.sent(&sec).unwrap();
    r.receive(&sec).unwrap();
    i.sent(&m03(1)).unwrap();
    r.sent(&m03(2)).unwrap();
    i.receive(&m03(2)).unwrap();
    r.receive(&m03(1)).unwrap();
    i.mark_confirmed().unwrap();
    r.mark_confirmed().unwrap();
    i.sent(&Msg::Bootstrap(vec![3; 8])).unwrap();
    r.receive(&Msg::Bootstrap(vec![3; 8])).unwrap();
    r.sent(&Msg::BootstrapReply(vec![4; 8])).unwrap();
    i.receive(&Msg::BootstrapReply(vec![4; 8])).unwrap();
    (i, r, id_i, id_r)
}

fn roles(
    p: (Phase, Phase, [u8; 33], [u8; 33]),
    inviter_is_initiator: bool,
) -> (Phase, Phase, [u8; 33]) {
    // (inviter, joiner, joiner's identity as the inviter knows it)
    let (i, r, id_i, id_r) = p;
    if inviter_is_initiator {
        (i, r, id_r)
    } else {
        (r, i, id_i)
    }
}

// ------------------------------------------------------------------ codec

#[test]
fn codec_06_07_vectors_and_refusals() {
    for m in [inv(), req()] {
        let b = m.encode().unwrap();
        assert_eq!(b[0], m.type_byte());
        let len = u16::from_be_bytes([b[1], b[2]]) as usize;
        assert_eq!(len, b.len() - 3); // the length covers the whole libsignal message
        assert_eq!(
            b[3],
            if matches!(m, Msg::Invitation(_)) {
                2
            } else {
                3
            }
        );
        assert_eq!(Msg::decode(&b).unwrap(), m);
        for n in 0..b.len() {
            assert!(Msg::decode(&b[..n]).is_err(), "prefix {n}");
        }
        let mut t = b.clone();
        t.push(0);
        assert_eq!(Msg::decode(&t), Err(BadMsg::Trailing));
    }
    vector("pair-data-06.hex", &hex(&inv().encode().unwrap()));
    vector("pair-data-07.hex", &hex(&req().encode().unwrap()));
    // Libsignal type byte: 2 and 3 only.
    for t in [0u8, 1, 4, 255] {
        assert_eq!(
            Msg::Invitation(opaque(t, 5)).encode(),
            Err(BadMsg::LibsignalType(t))
        );
        let mut raw = vec![0x06, 0, 6];
        raw.extend(opaque(t, 5));
        assert_eq!(Msg::decode(&raw), Err(BadMsg::LibsignalType(t)));
    }
    assert!(Msg::Invitation(opaque(2, 5)).encode().is_ok());
    assert!(Msg::JoinRequest(opaque(3, 5)).encode().is_ok());
    // Empty message refused.
    assert_eq!(Msg::Invitation(vec![]).encode(), Err(BadMsg::EmptyMessage));
    assert_eq!(Msg::decode(&[0x07, 0, 0]), Err(BadMsg::EmptyMessage));
    // A length that overruns, or leaves bytes over.
    assert_eq!(Msg::decode(&[0x06, 0, 9, 2, 1]), Err(BadMsg::Truncated));
    // A bare 29-byte YGJ1 (no libsignal) is refused: its first byte is `Y`.
    let mut bare = vec![0x06, 0, 29];
    bare.extend(y2(G1).encode().unwrap());
    assert_eq!(Msg::decode(&bare), Err(BadMsg::LibsignalType(b'Y')));
    // Fits one Noise message at the largest request (8,192) plus the YGJ1 prefix: 8,223 bytes plaintext.
    assert!(Msg::JoinRequest(opaque(3, 9_000)).encode().is_ok());
}

#[test]
fn ygj1_plaintext_codec() {
    let k2 = y2(G1).encode().unwrap();
    assert_eq!(k2.len(), 29);
    assert_eq!(&k2[..4], b"YGJ1");
    assert_eq!(k2[12], 2);
    assert_eq!(Ygj1::decode(&k2), Ok(y2(G1)));
    vector("ygj1-kind2.hex", &hex(&k2));
    let k1 = y1(G1, &[9; 100]).encode().unwrap();
    assert_eq!(k1.len(), 13 + 16 + 2 + 100);
    assert_eq!(Ygj1::decode(&k1), Ok(y1(G1, &[9; 100])));
    vector("ygj1-kind1.hex", &hex(&k1));
    // The stated largest plaintext: 13 + 16 + 2 + 8,192 = 8,223.
    assert_eq!(y1(G1, &vec![0; 8_192]).encode().unwrap().len(), 8_223);
    assert_eq!(
        y1(G1, &vec![0; 8_193]).encode(),
        Err(BadYgj::RequestTooLong)
    );
    // Refusals.
    for n in 0..k2.len() {
        assert!(Ygj1::decode(&k2[..n]).is_err());
    }
    for n in 0..k1.len() {
        assert!(Ygj1::decode(&k1[..n]).is_err(), "kind 1 prefix {n}");
    }
    let mut t = k2.clone();
    t.push(0);
    assert_eq!(Ygj1::decode(&t), Err(BadYgj::Trailing));
    let mut t = k1.clone();
    t.push(0);
    assert_eq!(Ygj1::decode(&t), Err(BadYgj::Trailing));
    let mut t = k2.clone();
    t[0] = b'X';
    assert_eq!(Ygj1::decode(&t), Err(BadYgj::Tag));
    for k in [0u8, 3, 255] {
        let mut t = k2.clone();
        t[12] = k;
        assert_eq!(Ygj1::decode(&t), Err(BadYgj::Kind));
    }
    assert_eq!(y2(G1).encode().map(|_| ()), Ok(()));
    let mut bad = y2(G1);
    bad.request = vec![1];
    assert_eq!(bad.encode(), Err(BadYgj::RequestOnInvitation));
}

// ------------------------------------------------------------------ phases

#[test]
fn normal_join_in_both_identity_orders() {
    for inviter_is_initiator in [true, false] {
        let (mut inviter, mut joiner, joiner_id) =
            roles(ready(inviter_is_initiator, false), inviter_is_initiator);
        // Inviter sends 06; the joiner binds on the first accepted one.
        assert!(
            joiner.clone().sent(&req()).is_err(),
            "joiner cannot send 07 before it is bound"
        );
        inviter.sent(&inv()).unwrap();
        assert_eq!(joiner.group_join().unwrap().bound, None);
        assert_eq!(
            joiner.receive_group(&inv(), &y2(G1), None),
            Ok(Outcome::Accepted)
        );
        assert_eq!(joiner.group_join().unwrap().bound, Some(G1));
        // The inviter resends (a fresh encryption: different libsignal bytes, same group): a repeat.
        let fresh = Msg::Invitation(opaque(3, 41));
        assert_eq!(
            joiner.receive_group(&fresh, &y2(G1), None),
            Ok(Outcome::Repeat)
        );
        // Joiner sends 07; the inviter checks the group and the candidate key.
        joiner.sent(&req()).unwrap();
        let cand = cand_of(&joiner_id);
        assert_eq!(
            inviter.receive_group(&req(), &y1(G1, b"signed request"), Some(&cand)),
            Ok(Outcome::Accepted)
        );
        // A resend with a fresh encryption of the same request is a repeat.
        let again = Msg::JoinRequest(opaque(2, 91));
        assert_eq!(
            inviter.receive_group(&again, &y1(G1, b"signed request"), Some(&cand)),
            Ok(Outcome::Repeat)
        );
    }
}

#[test]
fn nothing_before_the_bootstrap_completes() {
    // Fresh phones, bootstrap not done: 06 aborts.
    let gj = |inviter| GroupJoin {
        inviter,
        peer_identity: ident(2, 1),
        bound: if inviter { Some(G1) } else { None },
        invited_sent: false,
        request: None,
    };
    let mut inviter = Phase::new(Role::Initiator, Link::Original).with_group_join(gj(true));
    assert!(inviter.sent(&inv()).is_err());
    let mut joiner = Phase::new(Role::Responder, Link::Original).with_group_join(gj(false));
    assert_eq!(
        joiner.receive_group(&inv(), &y2(G1), None),
        Err(GroupError::Abort(Abort::OutOfPhase(0x06)))
    );
    assert!(joiner.is_dead());
}

#[test]
fn a_07_before_06_aborts() {
    for inviter_is_initiator in [true, false] {
        let (mut inviter, _joiner, joiner_id) =
            roles(ready(inviter_is_initiator, false), inviter_is_initiator);
        let cand = cand_of(&joiner_id);
        // The inviter has not sent 06 yet.
        assert_eq!(
            inviter.receive_group(&req(), &y1(G1, b"r"), Some(&cand)),
            Err(GroupError::Abort(Abort::OutOfPhase(0x07)))
        );
        assert!(inviter.is_dead());
        assert_eq!(inviter.receive(&Msg::Bootstrap(vec![1])), Err(Abort::Dead));
    }
}

#[test]
fn not_a_group_join_and_wrong_role_abort() {
    // An ordinary contact pairing (no group join) never accepts 06 or 07.
    let mut p = Phase::new(Role::Responder, Link::Original).with_bootstrap_done();
    assert_eq!(
        p.receive_group(&inv(), &y2(G1), None),
        Err(GroupError::Abort(Abort::NotGroupJoin(0x06)))
    );
    // The inviter receiving 06, and the joiner receiving 07, abort.
    let (mut inviter, mut joiner, _) = roles(ready(true, false), true);
    assert_eq!(
        inviter.receive_group(&inv(), &y2(G1), None),
        Err(GroupError::Abort(Abort::WrongRole(0x06)))
    );
    assert_eq!(
        joiner.receive_group(&req(), &y1(G1, b"r"), None),
        Err(GroupError::Abort(Abort::WrongRole(0x07)))
    );
    // The Noise type must match the YGJ1 kind.
    let (_, mut joiner, _) = roles(ready(false, false), false);
    assert_eq!(
        joiner.receive_group(&inv(), &y1(G1, b"r"), None),
        Err(GroupError::Abort(Abort::WrongYgj(0x06)))
    );
    // The plain receive path never takes 06/07 (they need their decrypted plaintext).
    let (_, mut joiner, _) = roles(ready(true, false), true);
    assert_eq!(joiner.receive(&inv()), Err(Abort::OutOfPhase(0x06)));
}

#[test]
fn changed_group_is_refused_only_after_binding() {
    let (mut inviter, mut joiner, joiner_id) = roles(ready(true, false), true);
    inviter.sent(&inv()).unwrap();
    // Before the first 06 the joiner is not bound; the first accepted 06 binds whichever group it names.
    assert_eq!(
        joiner.receive_group(&inv(), &y2(G1), None),
        Ok(Outcome::Accepted)
    );
    // After binding, a 06 for another group is refused (the attempt stays alive).
    assert_eq!(
        joiner.receive_group(&inv(), &y2(G2), None),
        Err(GroupError::Refused(Refusal::ChangedGroup))
    );
    assert!(!joiner.is_dead());
    assert_eq!(joiner.group_join().unwrap().bound, Some(G1));
    assert_eq!(
        joiner.receive_group(&inv(), &y2(G1), None),
        Ok(Outcome::Repeat)
    );
    // The inviter refuses a 07 for another group, a candidate that is not the peer, and a different request.
    joiner.sent(&req()).unwrap();
    let cand = cand_of(&joiner_id);
    assert_eq!(
        inviter.receive_group(&req(), &y1(G2, b"r"), Some(&cand)),
        Err(GroupError::Refused(Refusal::ChangedGroup))
    );
    let other = [0x99; 32];
    assert_eq!(
        inviter.receive_group(&req(), &y1(G1, b"r"), Some(&other)),
        Err(GroupError::Refused(Refusal::CandidateNotPeer))
    );
    assert_eq!(
        inviter.receive_group(&req(), &y1(G1, b"r"), None),
        Err(GroupError::Refused(Refusal::CandidateNotPeer))
    );
    assert!(!inviter.is_dead());
    assert_eq!(
        inviter.receive_group(&req(), &y1(G1, b"r"), Some(&cand)),
        Ok(Outcome::Accepted)
    );
    assert_eq!(
        inviter.receive_group(&req(), &y1(G1, b"different"), Some(&cand)),
        Err(GroupError::Refused(Refusal::DifferentRequest))
    );
}

// ------------------------------------------------------------------ resume and restart

fn saved_for(g: Option<GroupJoin>, role: Role) -> Saved {
    Saved {
        psk: [1; 32],
        original_hash: [2; 32],
        identity_small: ident(2, 0x10),
        identity_large: ident(3, 0x20),
        role,
        local_commitment: [3; 32],
        remote_commitment: [4; 32],
        cached_bootstrap: Some(vec![5; 10]),
        peer_confirmation: m03(7).encode().unwrap()[1..].try_into().unwrap(),
        group_join: g,
        deadline_ms: 600_000,
    }
}

/// A restarted phone: rebuilt from `Saved` alone, on a resumed link.
fn restart(saved: &Saved) -> Phase {
    let peer = Msg::decode(&[&[0x03u8][..], &saved.peer_confirmation[..]].concat()).unwrap();
    let mut p = Phase::resumed(saved.role, &peer).with_bootstrap_done();
    if let Some(g) = saved.group_join.clone() {
        p = p.with_group_join(g);
    }
    p
}

#[test]
fn resume_before_the_first_06_binds_the_joiner() {
    for joiner_role in [Role::Initiator, Role::Responder] {
        let joiner_state = GroupJoin {
            inviter: false,
            peer_identity: ident(2, 9),
            bound: None,
            invited_sent: false,
            request: None,
        };
        let saved = saved_for(Some(joiner_state), joiner_role);
        // Crash before the first 06: "group join, not yet bound" survives the encode/decode.
        let back = Saved::decode(&saved.encode()).unwrap();
        assert_eq!(back, saved);
        assert_eq!(back.group_join.as_ref().unwrap().bound, None);
        let mut p = restart(&back);
        // On the resumed link the first 06 binds, with no earlier binding needed.
        assert_eq!(
            p.receive_group(&inv(), &y2(G1), None),
            Ok(Outcome::Accepted)
        );
        assert_eq!(p.group_join().unwrap().bound, Some(G1));
        // A resumed link takes the 07 side next.
        p.sent(&req()).unwrap();
    }
}

#[test]
fn resume_after_binding_keeps_the_group_and_refuses_a_change() {
    let g = GroupJoin {
        inviter: false,
        peer_identity: ident(2, 9),
        bound: Some(G1),
        invited_sent: false,
        request: None,
    };
    let saved = saved_for(Some(g), Role::Responder);
    let back = Saved::decode(&saved.encode()).unwrap();
    let mut p = restart(&back);
    assert_eq!(p.group_join().unwrap().bound, Some(G1)); // a restart keeps the binding
    assert_eq!(
        p.receive_group(&inv(), &y2(G2), None),
        Err(GroupError::Refused(Refusal::ChangedGroup))
    );
    assert_eq!(
        p.receive_group(&Msg::Invitation(opaque(3, 44)), &y2(G1), None),
        Ok(Outcome::Repeat)
    );
    p.sent(&req()).unwrap();
    // The inviter side, restarted after sending 06 and accepting a 07.
    let id = ident(3, 0x20);
    let inviter = GroupJoin {
        inviter: true,
        peer_identity: id,
        bound: Some(G1),
        invited_sent: true,
        request: Some(b"signed request".to_vec()),
    };
    let saved = saved_for(Some(inviter), Role::Initiator);
    let back = Saved::decode(&saved.encode()).unwrap();
    assert_eq!(back, saved);
    let mut p = restart(&back);
    let cand = cand_of(&id);
    // The same request repeated after the restart is a repeat; a different one is refused.
    assert_eq!(
        p.receive_group(&req(), &y1(G1, b"signed request"), Some(&cand)),
        Ok(Outcome::Repeat)
    );
    assert_eq!(
        p.receive_group(&req(), &y1(G1, b"other"), Some(&cand)),
        Err(GroupError::Refused(Refusal::DifferentRequest))
    );
}

#[test]
fn resumed_inviter_that_never_sent_06_aborts_on_07() {
    let id = ident(3, 0x20);
    let g = GroupJoin {
        inviter: true,
        peer_identity: id,
        bound: Some(G1),
        invited_sent: false,
        request: None,
    };
    let mut p = restart(&saved_for(Some(g), Role::Initiator));
    assert_eq!(
        p.receive_group(&req(), &y1(G1, b"r"), Some(&cand_of(&id))),
        Err(GroupError::Abort(Abort::OutOfPhase(0x07)))
    );
}

#[test]
fn resumed_link_without_a_group_join_refuses_06_and_07_and_before_bootstrap_aborts() {
    let mut p = restart(&saved_for(None, Role::Responder));
    assert_eq!(
        p.receive_group(&inv(), &y2(G1), None),
        Err(GroupError::Abort(Abort::NotGroupJoin(0x06)))
    );
    // A group join whose bootstrap never completed cannot take 06 even on a resumed link.
    let g = GroupJoin {
        inviter: false,
        peer_identity: ident(2, 9),
        bound: None,
        invited_sent: false,
        request: None,
    };
    let peer = m03(7);
    let mut p = Phase::resumed(Role::Responder, &peer).with_group_join(g);
    assert_eq!(
        p.receive_group(&inv(), &y2(G1), None),
        Err(GroupError::Abort(Abort::OutOfPhase(0x06)))
    );
}

#[test]
fn saved_group_state_refuses_damage() {
    let g = GroupJoin {
        inviter: true,
        peer_identity: ident(3, 5),
        bound: Some(G1),
        invited_sent: true,
        request: Some(vec![1, 2, 3]),
    };
    let b = saved_for(Some(g), Role::Initiator).encode();
    for n in 0..b.len() {
        assert!(Saved::decode(&b[..n]).is_none(), "prefix {n}");
    }
    let mut longer = b.clone();
    longer.push(0);
    assert!(Saved::decode(&longer).is_none());
}

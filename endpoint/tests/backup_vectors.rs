//! Format vectors and canonical-parsing negatives for `YBK1`, `YBS1`, the recovery code and
//! `YNP1` (spec section 14, "Format and parsing" and "Encryption"; build tasks B1).
//!
//! The expected bytes come from `tests/backup_vectors/make_vectors.py`, an independent
//! pure-Python implementation (hashlib, hmac, and XChaCha20-Poly1305 and X25519 written out
//! from the RFCs). Nothing here is computed by the code under test.
use libsignal_protocol::PrivateKey;
use sha2::{Digest, Sha256};
use yap_endpoint::backup::{
    body::{self, Body, ChatRef, Friend, PairSecret, Refused, Tab},
    code::{self, RecoveryCode},
    notice::{self, Notice, Reply},
    seal::{self, KeySource},
};

fn file(name: &str) -> String {
    std::fs::read_to_string(format!(
        "{}/tests/backup_vectors/{name}",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap()
    .trim()
    .to_owned()
}

fn hex_file(name: &str) -> Vec<u8> {
    yap_endpoint::bytes::unhex(&file(name)).unwrap()
}

fn public_of(fill: u8) -> [u8; 33] {
    PrivateKey::deserialize(&[fill; 32])
        .unwrap()
        .public_key()
        .unwrap()
        .serialize()
        .as_ref()
        .try_into()
        .unwrap()
}

fn fixed_code() -> RecoveryCode {
    let mut s = code::ALPHABET.to_vec();
    s.extend_from_slice(&code::ALPHABET[..28]);
    RecoveryCode::from_symbols(&s).unwrap()
}

// ------------------------------------------------------------------------------ the code ---

#[test]
fn recovery_code_vectors() {
    let c = fixed_code();
    assert_eq!(c.display(), file("code-shown.txt"));
    assert_eq!(c.display()[c.display().len() - 4..], file("code-check.txt"));
    assert_eq!(yap_endpoint::bytes::hex(&c.root()), file("code-root.hex"));
    assert_eq!(RecoveryCode::parse(&file("code-shown.txt")).unwrap(), c);
}

#[test]
fn the_wrong_check_group_is_caught_before_any_derivation() {
    let shown = file("code-shown.txt");
    let mut bad = shown.clone().into_bytes();
    let n = bad.len();
    bad[n - 1] = if bad[n - 1] == b'2' { b'3' } else { b'2' };
    assert_eq!(
        RecoveryCode::parse(&String::from_utf8(bad).unwrap()),
        Err(code::CodeError::Check)
    );
}

// ----------------------------------------------------------------------------- the container ---

fn vector_body() -> Vec<u8> {
    (0..4096).map(|i| (i % 251) as u8).collect()
}

#[test]
fn container_vectors_kdf_2_and_kdf_1() {
    let c = fixed_code();
    let salt: [u8; 16] = std::array::from_fn(|i| i as u8);
    let nonce: [u8; 24] = std::array::from_fn(|i| 100 + i as u8);
    let sealed = seal::seal_with(seal::KDF_ROOT, &c.root(), &salt, &nonce, &vector_body()).unwrap();
    assert_eq!(sealed, hex_file("container-kdf2.hex"));
    assert_eq!(
        seal::open(KeySource::Code(&c), &sealed).unwrap(),
        vector_body()
    );
    assert_eq!(
        seal::open(KeySource::Root(&c.root()), &sealed).unwrap(),
        vector_body()
    );
    // The version 1 derivation, made independently: only the reader is tested against it.
    let v1 = hex_file("container-kdf1.hex");
    assert_eq!(seal::open(KeySource::Code(&c), &v1).unwrap(), vector_body());
    assert!(seal::open(KeySource::Root(&c.root()), &v1).is_err());
    // The key itself.
    let mut header = [0u8; 52];
    header.copy_from_slice(&sealed[..52]);
    assert_eq!(
        yap_endpoint::bytes::hex(&code::key_from_root(&c.root(), &salt, &header)),
        file("container-key-kdf2.hex")
    );
}

#[test]
fn a_container_above_the_cap_is_refused_before_any_work() {
    let c = fixed_code();
    assert!(seal::open(KeySource::Code(&c), &vec![0u8; seal::CONTAINER_MAX + 1]).is_err());
    assert_eq!(seal::CONTAINER_MAX, 2_097_220);
}

// ---------------------------------------------------------------------------- the YBK1 body ---

fn vector_struct() -> Body {
    let (f1, f2) = (public_of(8), public_of(9));
    let created = 1_800_000_000_000u64;
    let week = created / 604_800_000;
    Body {
        pair_secrets: true,
        created_ms: created,
        counter: 7,
        epoch: 1_799_999_000,
        backup_id: std::array::from_fn(|i| 16 + i as u8),
        identity_public: public_of(7),
        identity_private: [7; 32],
        name: "Ravi".into(),
        photo: b"photo".to_vec(),
        hide_names: true,
        friends: vec![
            Friend {
                identity: f1,
                name: "Asha".into(),
                verified: true,
                paired_at: 1_799_000_000_000,
                pair: Some(PairSecret {
                    secret: [0x31; 32],
                    week,
                }),
            },
            Friend {
                identity: f2,
                name: "Ben".into(),
                verified: false,
                paired_at: 1_799_100_000_000,
                pair: Some(PairSecret {
                    secret: [0x32; 32],
                    week: week - 1,
                }),
            },
        ],
        groups: vec![],
        pins: vec![ChatRef::Friend(body::contact_id(&f1))],
        archived: vec![ChatRef::Friend(body::contact_id(&f2))],
        mutes: vec![(ChatRef::Friend(body::contact_id(&f1)), body::MUTE_ALWAYS)],
        tabs: vec![Tab {
            name: "Close".into(),
            chats: vec![
                ChatRef::Friend(body::contact_id(&f1)),
                ChatRef::Friend(body::contact_id(&f2)),
            ],
        }],
    }
}

#[test]
fn the_keys_used_for_vectors_match_an_independent_x25519() {
    assert_eq!(
        yap_endpoint::bytes::hex(&public_of(7)),
        file("own-public.hex")
    );
}

#[test]
fn ybk1_body_vector_encodes_and_decodes_exactly() {
    let want = hex_file("ybk1-body.hex");
    let got = vector_struct().encode().unwrap();
    assert_eq!(got, want);
    assert_eq!(
        yap_endpoint::bytes::hex(&Sha256::digest(&got)),
        file("ybk1-body.sha256")
    );
    assert_eq!(got.len() % 4096, 0);
    let parsed = Body::decode(&want).unwrap();
    assert_eq!(parsed.body, vector_struct());
    assert_eq!(parsed.dropped_refs, 0);
}

/// Byte offsets in the vector body.
const NAME_LEN: usize = 111;
const FRIEND_COUNT: usize = 126;
const FRIEND1: usize = 128;

fn mutated(f: impl FnOnce(&mut Vec<u8>)) -> Result<(), Refused> {
    let mut b = hex_file("ybk1-body.hex");
    f(&mut b);
    Body::decode(&b).map(|_| ())
}

#[test]
fn the_reader_refuses_each_malformed_body() {
    use Refused::*;
    // Tag, version, flags.
    assert_eq!(mutated(|b| b[0] = b'X'), Err(Tag));
    assert_eq!(mutated(|b| b[4] = 2), Err(Version));
    assert_eq!(mutated(|b| b[4] = 0), Err(Version));
    assert_eq!(mutated(|b| b[5] = 2), Err(Flags));
    // A flag that says "no pair secrets" with pair-secret bytes still there cannot parse.
    assert!(mutated(|b| b[5] = 1).is_err());
    // The hide-names byte.
    assert_eq!(mutated(|b| b[125] = 2), Err(Flags));
    // The identity: a bad type byte, and a private key that does not make the public key.
    assert_eq!(mutated(|b| b[46] = 0x06), Err(Identity));
    assert_eq!(mutated(|b| b[90] ^= 1), Err(PrivateKey));
    // Strings: a name of 65 bytes is past its limit (the profile name allows 0 to 64).
    assert_eq!(
        mutated(|b| {
            b[NAME_LEN] = 65;
            b.splice(NAME_LEN + 1..NAME_LEN + 5, vec![b'a'; 65]);
        }),
        Err(Text)
    );
    // Invalid UTF-8 and a control character inside the name.
    assert_eq!(mutated(|b| b[NAME_LEN + 1] = 0xFF), Err(Text));
    assert_eq!(mutated(|b| b[NAME_LEN + 2] = 0x07), Err(Text));
    assert_eq!(mutated(|b| b[NAME_LEN + 2] = 0x7F), Err(Text));
    // A photo length past the limit.
    assert_eq!(
        mutated(|b| b[116..120].copy_from_slice(&(262_145u32).to_be_bytes())),
        Err(Photo)
    );
    // Counts: past the limit, and more than the bytes that remain.
    assert_eq!(
        mutated(|b| b[FRIEND_COUNT..FRIEND_COUNT + 2].copy_from_slice(&65u16.to_be_bytes())),
        Err(Count)
    );
    assert_eq!(
        mutated(|b| b[FRIEND_COUNT..FRIEND_COUNT + 2].copy_from_slice(&60u16.to_be_bytes())),
        Err(Truncated)
    );
    // Friends: a duplicate, one equal to oneself, an empty name, an invalid key.
    assert_eq!(
        mutated(|b| {
            let first: Vec<u8> = b[FRIEND1..FRIEND1 + 33].to_vec();
            let second = FRIEND1 + 33 + 1 + 4 + 1 + 8 + 40;
            b[second..second + 33].copy_from_slice(&first);
        }),
        Err(Duplicate)
    );
    assert_eq!(
        mutated(|b| {
            let own: Vec<u8> = b[46..79].to_vec();
            b[FRIEND1..FRIEND1 + 33].copy_from_slice(&own);
        }),
        Err(OwnFriend)
    );
    assert!(mutated(|b| b[FRIEND1 + 33] = 0).is_err());
    assert_eq!(mutated(|b| b[FRIEND1] = 0x09), Err(Identity));
    // A pair-secret week after the backup's own week.
    assert_eq!(
        mutated(|b| {
            let at = FRIEND1 + 33 + 5 + 1 + 8 + 32;
            let week = u64::from_be_bytes(b[at..at + 8].try_into().unwrap()) + 1;
            b[at..at + 8].copy_from_slice(&week.to_be_bytes());
        }),
        Err(FutureWeek)
    );
}

#[test]
fn padding_and_trailing_bytes() {
    use Refused::*;
    // Non-zero padding.
    assert_eq!(mutated(|b| *b.last_mut().unwrap() = 1), Err(Padding));
    // Any byte after the padding (a whole extra block, or one byte).
    assert_eq!(mutated(|b| b.extend_from_slice(&[0; 4096])), Err(Trailing));
    assert!(mutated(|b| b.push(0)).is_err());
    // A total length that is not a multiple of 4,096.
    assert!(
        mutated(|b| {
            b.pop();
        })
        .is_err()
    );
    // Above 2,097,152 bytes: refused before parsing.
    assert_eq!(
        Body::decode(&vec![0u8; body::BODY_MAX + 1]).map(|_| ()),
        Err(TooLarge)
    );
    // Truncated at every length near the end.
    for cut in 1..40 {
        assert!(mutated(|b| b.truncate(b.len() - cut)).is_err());
    }
}

#[test]
fn settings_rules_duplicates_unknown_kinds_and_dangling_references() {
    use Refused::*;
    let base = vector_struct();
    // A duplicate pin, archive, mute and tab chat are refused on writing (which reads back).
    let dup = ChatRef::Friend(body::contact_id(&base.friends[0].identity));
    let mut b = base.clone();
    b.pins = vec![dup, dup];
    assert_eq!(b.encode(), Err(Duplicate));
    let mut b = base.clone();
    b.archived = vec![dup, dup];
    assert_eq!(b.encode(), Err(Duplicate));
    let mut b = base.clone();
    b.mutes = vec![(dup, 5), (dup, 6)];
    assert_eq!(b.encode(), Err(Duplicate));
    let mut b = base.clone();
    b.tabs[0].chats = vec![dup, dup];
    assert_eq!(b.encode(), Err(Duplicate));
    // Pins: three at most.
    let mut b = base.clone();
    b.pins = vec![dup; 4];
    assert_eq!(b.encode(), Err(Count));
    // An unknown chat kind byte.
    let ok = hex_file("ybk1-body.hex");
    let marker = {
        let mut m = vec![1u8, 1];
        m.extend_from_slice(&body::contact_id(&base.friends[0].identity));
        m
    };
    let at = ok.windows(marker.len()).position(|w| w == marker).unwrap();
    let mut bad = ok.clone();
    bad[at + 1] = 3;
    assert_eq!(Body::decode(&bad).map(|_| ()), Err(ChatKind));
    // A reference to a chat that is not in the body is dropped and counted, not an error.
    let mut gone = ok.clone();
    gone[at + 2] ^= 0xFF;
    let parsed = Body::decode(&gone).unwrap();
    assert_eq!(parsed.dropped_refs, 1);
    assert!(parsed.body.pins.is_empty());
    // Tab names: 32 bytes fit, 33 do not; empty does not.
    let mut b = base.clone();
    b.tabs[0].name = "x".repeat(32);
    assert!(b.encode().is_ok());
    b.tabs[0].name = "x".repeat(33);
    assert!(b.encode().is_err());
    b.tabs[0].name = String::new();
    assert!(b.encode().is_err());
    // The tab count: 16 fit, 17 do not.
    let mut b = base.clone();
    b.tabs = (0..16)
        .map(|i| Tab {
            name: format!("t{i}"),
            chats: vec![],
        })
        .collect();
    assert!(b.encode().is_ok());
    b.tabs.push(Tab {
        name: "t".into(),
        chats: vec![],
    });
    assert_eq!(b.encode(), Err(Count));
}

#[test]
fn field_bounds_one_under_and_one_over() {
    let base = vector_struct();
    // Profile name: 0 and 64 bytes fit, 65 does not. Multi-byte text is counted in bytes.
    for (name, ok) in [
        ("", true),
        ("a", true),
        (&"a".repeat(64)[..], true),
        (&"a".repeat(65)[..], false),
        (&"é".repeat(32)[..], true),
        (&"é".repeat(33)[..], false),
    ] {
        let mut b = base.clone();
        b.name = name.into();
        assert_eq!(b.encode().is_ok(), ok, "name {} bytes", name.len());
    }
    // Photo: 262,144 fits, one more does not.
    let mut b = base.clone();
    b.photo = vec![9; 262_144];
    assert!(b.encode().is_ok());
    b.photo = vec![9; 262_145];
    assert!(b.encode().is_err());
    // Friend names: 1 to 64.
    for (name, ok) in [
        ("", false),
        ("a", true),
        (&"a".repeat(64)[..], true),
        (&"a".repeat(65)[..], false),
    ] {
        let mut b = base.clone();
        b.friends[0].name = name.into();
        assert_eq!(b.encode().is_ok(), ok);
    }
    // Control characters are refused in every string.
    let mut b = base.clone();
    b.name = "a\u{7}b".into();
    assert!(b.encode().is_err());
    let mut b = base.clone();
    b.friends[1].name = "a\nb".into();
    assert!(b.encode().is_err());
    // A pair secret flag that disagrees with the records.
    let mut b = base.clone();
    b.pair_secrets = false;
    assert_eq!(b.encode(), Err(Refused::Inconsistent));
    // The "no pair secrets" layout is the same format with the flag at 1 and shorter records.
    let mut b = base.clone();
    b.pair_secrets = false;
    for f in &mut b.friends {
        f.pair = None;
    }
    let bytes = b.encode().unwrap();
    assert_eq!(bytes[5], 1);
    assert_eq!(Body::decode(&bytes).unwrap().body, b);
    // A friend count of 64 fits and 65 does not.
    let mut b = base.clone();
    b.friends = (0..64u8)
        .map(|i| Friend {
            identity: public_of(20 + i),
            name: format!("f{i}"),
            verified: false,
            paired_at: 1,
            pair: Some(PairSecret {
                secret: [i; 32],
                week: 1,
            }),
        })
        .collect();
    b.pins = vec![];
    b.archived = vec![];
    b.mutes = vec![];
    b.tabs = vec![];
    assert!(b.encode().is_ok());
    b.friends.push(Friend {
        identity: public_of(99),
        name: "x".into(),
        verified: false,
        paired_at: 1,
        pair: Some(PairSecret {
            secret: [1; 32],
            week: 1,
        }),
    });
    assert_eq!(b.encode(), Err(Refused::Count));
}

#[test]
fn member_keys_convert_both_ways_and_refuse_other_type_bytes() {
    let id = public_of(5);
    let member = body::member_key(&id).unwrap();
    assert_eq!(member[..], id[1..]);
    assert_eq!(body::identity_key_of(&member), id);
    let mut other = id;
    other[0] = 0x06;
    assert_eq!(body::member_key(&other), None);
}

// -------------------------------------------------------------------- groups: rejoin records ---

mod groups {
    use super::*;
    use libsignal_protocol::IdentityKeyPair;
    use rand::{TryRngCore, rngs::OsRng};
    use yap_endpoint::{
        backup::body::{GroupRecord, Rendezvous},
        ygk1::Ygk1,
    };

    fn pair() -> IdentityKeyPair {
        IdentityKeyPair::generate(&mut OsRng.unwrap_err())
    }

    fn rendezvous(purpose: u8, who: &IdentityKeyPair) -> Rendezvous {
        let (b, _, _) = Ygk1::create(who, purpose, 4, 9, 1).unwrap();
        Rendezvous {
            member: who.identity_key().serialize().as_ref().try_into().unwrap(),
            bundle: b.encode(),
            inbox: [5; 32],
        }
    }

    fn record(members: Vec<Rendezvous>) -> GroupRecord {
        GroupRecord {
            id: [1; 16],
            name: "Climbers".into(),
            description: "Line one\nline two".into(),
            own_name: "".into(),
            own_fallback: [9; 32],
            heads: vec![[1; 32], [2; 32]],
            rendezvous: members,
        }
    }

    fn with(g: GroupRecord) -> Body {
        let mut b = vector_struct();
        b.pins = vec![];
        b.archived = vec![];
        b.mutes = vec![];
        b.tabs = vec![];
        b.groups = vec![g];
        b
    }

    /// The body of `ybk1-group-body.hex`: one rejoin record with an own name and an own fallback
    /// inbox key. A bundle holds random post-quantum keys, so the Python script cannot build one:
    /// the file was written once from Rust (`regenerate_the_group_vector`, run by hand), and
    /// `make_vectors.py` parses it independently and checks every field offset.
    fn group_vector_struct(bundle: Vec<u8>, member: [u8; 33]) -> Body {
        let mut g = record(vec![Rendezvous {
            member,
            bundle,
            inbox: [5; 32],
        }]);
        g.own_name = "Ravi G".into();
        g.own_fallback = [0x77; 32];
        with(g)
    }

    #[test]
    #[ignore = "writes tests/backup_vectors/ybk1-group-body.hex; run by hand"]
    fn regenerate_the_group_vector() {
        let m = pair();
        let r = rendezvous(1, &m);
        let bytes = group_vector_struct(r.bundle, r.member).encode().unwrap();
        std::fs::write(
            format!(
                "{}/tests/backup_vectors/ybk1-group-body.hex",
                env!("CARGO_MANIFEST_DIR")
            ),
            format!("{}\n", yap_endpoint::bytes::hex(&bytes)),
        )
        .unwrap();
    }

    /// Where the own fallback key starts in the vector: straight after the own name.
    fn key_offset(body: &[u8]) -> usize {
        body.windows(7)
            .position(|w| w == [6, b'R', b'a', b'v', b'i', b' ', b'G'])
            .unwrap()
            + 7
    }

    #[test]
    fn the_group_vector_decodes_and_encodes_to_the_same_bytes() {
        let want = hex_file("ybk1-group-body.hex");
        let parsed = Body::decode(&want).unwrap().body;
        let g = &parsed.groups[0];
        assert_eq!(g.own_name, "Ravi G");
        assert_eq!(g.own_fallback, [0x77; 32]);
        assert_eq!(g.heads, vec![[1; 32], [2; 32]]);
        assert_eq!(parsed.encode().unwrap(), want, "re-encoding is exact");
        // The field sits straight after the own name and before the head count.
        let at = key_offset(&want);
        assert_eq!(&want[at..at + 32], &[0x77; 32]);
        assert_eq!(want[at + 32], 2, "the head count follows");
    }

    #[test]
    fn the_own_fallback_key_is_refused_when_zero_and_counted_in_every_length() {
        let want = hex_file("ybk1-group-body.hex");
        let at = key_offset(&want);
        // All zero: refused for that reason alone. One non-zero byte is enough.
        let mut z = want.clone();
        z[at..at + 32].fill(0);
        assert_eq!(Body::decode(&z).map(|_| ()), Err(Refused::FallbackKey));
        z[at + 31] = 1;
        assert!(Body::decode(&z).is_ok());
        // The writer refuses it too.
        let mut b = Body::decode(&want).unwrap().body;
        b.groups[0].own_fallback = [0; 32];
        assert_eq!(b.encode(), Err(Refused::FallbackKey));
        // One byte short or long of the layout is refused.
        let mut short = want.clone();
        short.remove(at);
        assert!(Body::decode(&short).is_err());
        let mut long = want.clone();
        long.insert(at, 0x55);
        assert!(Body::decode(&long).is_err());
        // The reader's counts check now counts 32 more bytes per group: a body whose group count
        // needs more bytes than remain is refused before any group is read. The largest record is
        // 15,986 bytes (it was 15,954).
        let largest = 16
            + 65
            + 502
            + 65
            + 32
            + 1
            + 16 * 32
            + 1
            + 8 * (33 + yap_endpoint::ygk1::LEN + 32);
        assert_eq!(largest, 15_986);
        // A 64-group body of full records still pads to the stated largest body (467 blocks).
        assert_eq!(467 * 4096, 1_912_832);
        assert!(64 * largest < 1_912_832);
        // A group count past what the remaining bytes can hold is refused: claim 64 groups.
        let mut many = hex_file("ybk1-group-body.hex");
        let name_at = many.windows(8).position(|w| w == b"Climbers").unwrap();
        let id_at = name_at - 1 - 16;
        assert_eq!(&many[id_at..id_at + 16], [1u8; 16], "the group ID");
        assert_eq!(&many[id_at - 2..id_at], [0, 1], "the group count is 1");
        many[id_at - 1] = 64;
        assert_eq!(Body::decode(&many).map(|_| ()), Err(Refused::Truncated));
    }

    #[test]
    fn a_rejoin_record_round_trips() {
        let m = pair();
        let b = with(record(vec![rendezvous(1, &m)]));
        let bytes = b.encode().unwrap();
        assert_eq!(Body::decode(&bytes).unwrap().body, b);
    }

    #[test]
    fn each_rule_of_a_rejoin_record_is_enforced() {
        let (m1, m2) = (pair(), pair());
        let good = || record(vec![rendezvous(1, &m1)]);
        // The wrong purpose, a bundle that is not the member's, a duplicate member.
        assert!(with(record(vec![rendezvous(2, &m1)])).encode().is_err());
        let mut r = rendezvous(1, &m1);
        r.member = rendezvous(1, &m2).member;
        assert!(with(record(vec![r])).encode().is_err());
        assert!(
            with(record(vec![rendezvous(1, &m1), rendezvous(1, &m1)]))
                .encode()
                .is_err()
        );
        // A damaged bundle signature.
        let mut r = rendezvous(1, &m1);
        let n = r.bundle.len();
        r.bundle[n - 1] ^= 1;
        assert!(with(record(vec![r])).encode().is_err());
        // The restoring identity is never a rendezvous member.
        let own = IdentityKeyPair::new(
            libsignal_protocol::IdentityKey::decode(&public_of(7)).unwrap(),
            PrivateKey::deserialize(&[7; 32]).unwrap(),
        );
        assert!(with(record(vec![rendezvous(1, &own)])).encode().is_err());
        // Counts: none and nine members, no heads and seventeen heads.
        assert!(with(record(vec![])).encode().is_err());
        let nine: Vec<Rendezvous> = (0..9).map(|_| rendezvous(1, &pair())).collect();
        assert!(with(record(nine.clone())).encode().is_err());
        assert!(with(record(nine[..8].to_vec())).encode().is_ok());
        let mut g = good();
        g.heads = vec![];
        assert!(with(g).encode().is_err());
        let mut g = good();
        g.heads = (0..17u8).map(|i| [i + 1; 32]).collect();
        assert!(with(g).encode().is_err());
        let mut g = good();
        g.heads = (1..=16u8).map(|i| [i; 32]).collect();
        assert!(with(g).encode().is_ok());
        // Heads: a duplicate and a descending order are refused (canonical order is ascending).
        let mut g = good();
        g.heads = vec![[2; 32], [2; 32]];
        assert!(with(g).encode().is_err());
        let mut g = good();
        g.heads = vec![[3; 32], [2; 32]];
        assert!(with(g).encode().is_err());
        // Strings: an empty group name, a long description, a control character other than a line feed.
        let mut g = good();
        g.name = String::new();
        assert!(with(g).encode().is_err());
        let mut g = good();
        g.description = "d".repeat(500);
        assert!(with(g).encode().is_ok());
        let mut g = good();
        g.description = "d".repeat(501);
        assert!(with(g).encode().is_err());
        let mut g = good();
        g.description = "a\tb".into();
        assert!(with(g).encode().is_err());
        // Two groups with the same ID.
        let mut b = with(good());
        b.groups.push(good());
        assert_eq!(b.encode(), Err(Refused::Duplicate));
        // A chat reference to a group in the body is kept.
        let mut b = with(good());
        b.pins = vec![ChatRef::Group([1; 16])];
        let bytes = b.encode().unwrap();
        assert_eq!(Body::decode(&bytes).unwrap().body.pins, b.pins);
    }
}

// ----------------------------------------------------------------------------------- YNP1 ---

fn vector_notice() -> Notice {
    Notice {
        epoch: 1_800_000_000,
        created: 1_800_000_000_000,
        recipient: public_of(8),
        hint: [0x44; 16],
        bundle: vec![3; 1784],
        token: [0x55; 16],
        signature: [0x5A; 64],
    }
}

#[test]
fn ynp1_vectors() {
    let n = vector_notice();
    assert_eq!(n.encode(), hex_file("ynp1-notice.hex"));
    assert_eq!(n.signing_bytes(), hex_file("ynp1-notice-signing.hex"));
    assert_eq!(n.digest().to_vec(), hex_file("ynp1-digest.hex"));
    assert_eq!(Notice::decode(&hex_file("ynp1-notice.hex")).unwrap(), n);
    let r = Reply {
        epoch: 1_800_000_000,
        digest: n.digest(),
        hint: [0x66; 16],
        created: 1_800_000_000_005,
        signature: [0x5A; 64],
    };
    assert_eq!(r.encode(), hex_file("ynp1-reply.hex"));
    assert_eq!(r.signing_bytes(), hex_file("ynp1-reply-signing.hex"));
    assert_eq!(Reply::decode(&hex_file("ynp1-reply.hex")).unwrap(), r);
    assert_eq!(
        notice::superseded(&n.encode()).unwrap(),
        hex_file("ynp1-superseded.hex")
    );
}

#[test]
fn ynp1_refusals_for_length_tag_kind_and_trailing_bytes() {
    let good = hex_file("ynp1-notice.hex");
    let reply = hex_file("ynp1-reply.hex");
    let third = hex_file("ynp1-superseded.hex");
    use notice::Refused::*;
    let mut long = good.clone();
    long.push(0);
    assert_eq!(Notice::decode(&long), Err(Length));
    assert_eq!(Notice::decode(&good[..1933]), Err(Length));
    let mut b = good.clone();
    b[0] = b'X';
    assert_eq!(Notice::decode(&b), Err(Tag));
    let mut b = good.clone();
    b[4] = 2;
    assert_eq!(Notice::decode(&b), Err(Kind));
    // A reply: one byte more or fewer, a wrong kind.
    let mut long = reply.clone();
    long.push(0);
    assert_eq!(Reply::decode(&long), Err(Length));
    assert_eq!(Reply::decode(&reply[..132]), Err(Length));
    let mut b = reply.clone();
    b[4] = 1;
    assert_eq!(Reply::decode(&b), Err(Kind));
    // A kind 3: trailing bytes, one byte short, the wrong kind.
    let mut long = third.clone();
    long.push(0);
    assert_eq!(notice::unwrap_superseded(&long), Err(Length));
    assert_eq!(notice::unwrap_superseded(&third[..1938]), Err(Length));
    let mut b = third.clone();
    b[4] = 1;
    assert_eq!(notice::unwrap_superseded(&b), Err(Kind));
    assert_eq!(notice::unwrap_superseded(&third).unwrap(), &good[..]);
}

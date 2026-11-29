use yap_outer_layer_vectors::v31::*;
use yap_outer_layer_vectors::{LABEL_KEY, derive_key};

#[test]
fn committed_v31_vectors_match() {
    let committed = include_str!("../vectors-v3.1.txt").replace("\r\n", "\n");
    assert_eq!(
        render(),
        committed,
        "regenerate with `cargo run -- --v3.1 > vectors-v3.1.txt`"
    );
}

#[test]
fn binding_is_70_bytes_in_the_stated_order() {
    let h = header(2, 40, NOON_MS);
    let b = h.binding();
    assert_eq!(b.len(), 70);
    assert_eq!(&b[..4], b"YAP\x02");
    assert_eq!((b[4], b[5]), (2, 40));
    assert_eq!(&b[6..22], &[0x01; 16]);
    assert_eq!(&b[22..38], &[0x33; 16]);
    assert_eq!(&b[38..54], &[0x44; 16]);
    assert_eq!(&b[54..62], &NOON_MS.to_be_bytes());
    assert_eq!(&b[62..70], &(NOON_MS + 86_400_000).to_be_bytes());
}

#[test]
fn class_and_copies_are_bound_and_limits_hold() {
    let base = header(1, 8, NOON_MS).binding();
    assert_ne!(base, header(2, 8, NOON_MS).binding());
    assert_ne!(base, header(1, 9, NOON_MS).binding());
    assert!(header(1, 1, 0).valid() && header(1, 96, 0).valid());
    assert!(!header(1, 0, 0).valid() && !header(1, 97, 0).valid());
    assert!(header(2, 1, 0).valid() && header(2, 255, 0).valid());
    assert!(!header(2, 0, 0).valid());
    assert!(!header(0, 5, 0).valid() && !header(3, 5, 0).valid());
}

#[test]
fn every_vector_opens_and_fails_when_the_ad_changes() {
    for v in vectors() {
        assert_eq!(open_v(&v).as_deref(), Some(&v.plaintext[..]), "{}", v.name);
        let mut w = V {
            ad: v.ad.clone(),
            info: v.info.clone(),
            plaintext: v.plaintext.clone(),
            sealed: v.sealed.clone(),
            ..v
        };
        w.ad[5] ^= 1; // class/copies byte or label byte
        assert!(open_v(&w).is_none(), "{}", w.name);
    }
}

#[test]
fn the_contact_info_is_89_bytes_and_kinds_and_directions_differ() {
    let vs = vectors();
    let find = |s: &str| vs.iter().find(|v| v.name.starts_with(s)).unwrap();
    let c = find("contact envelope, kind 0x03");
    assert_eq!(c.info.len(), 1 + 16 + 32 + 32 + 8);
    assert_eq!(c.info[0], 0x03);
    assert_eq!(&c.info[1..17], &[0u8; 16]);
    assert_ne!(c.key, find("contact envelope, Bob").key);
    assert_ne!(c.key, find("inbox").key);
    assert_ne!(c.key, find("group envelope").key);
    assert_ne!(c.key, find("contact envelope, one millisecond").key); // hour boundary
    // Same info, same key: a content type does not enter the key.
    assert_eq!(c.key, find("contact attachment piece").key);
    assert_eq!(c.key, derive_key(&LABEL_KEY, &c.info));
}

#[test]
fn content_type_byte_comes_first_and_where_it_is_allowed() {
    for v in vectors() {
        assert!(v.plaintext[0] == 0x01 || v.plaintext[0] == 0x02);
        assert!(
            content_type_allowed(v.kind, v.plaintext[0], false),
            "{}",
            v.name
        );
    }
    // 0x02 under an inbox key or in a batch: refused. Unknown content types: refused.
    assert!(!content_type_allowed(KIND_INBOX, CT_PIECE, false));
    assert!(!content_type_allowed(KIND_GROUP, CT_PIECE, true));
    assert!(!content_type_allowed(KIND_CONTACT, CT_PIECE, true));
    assert!(content_type_allowed(KIND_CONTACT, CT_PIECE, false));
    for ct in [0x00u8, 0x03, 0xff] {
        for k in [KIND_GROUP, KIND_INBOX, KIND_CONTACT] {
            assert!(!content_type_allowed(k, ct, false));
        }
    }
    // An unknown outer kind allows nothing.
    assert!(!content_type_allowed(0x04, CT_MESSAGE, false));
}

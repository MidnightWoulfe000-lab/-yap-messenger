//! `core` is v3.1, so its header and outer layer must reproduce every vector here byte for byte.
use yap_core::envelope::Header;
use yap_core::outer;
use yap_outer_layer_vectors::LABEL_KEY;
use yap_outer_layer_vectors::v31::{header, vectors};

fn token<const N: usize>(b: &[u8]) -> [u8; N] {
    b.try_into().unwrap()
}

#[test]
fn core_binding_matches_the_local_header() {
    for (class, copies) in [(1, 8), (2, 40), (1, 96), (2, 255)] {
        let local = header(class, copies, 1_795_780_800_000);
        let core = Header {
            class,
            copies,
            id: local.id,
            destination: local.destination,
            sender_hint: local.sender_hint,
            created_ms: local.created_ms,
            expires_ms: local.expires_ms,
            hops: 8,
        };
        assert_eq!(core.binding(), local.binding());
    }
}

#[test]
fn core_reproduces_every_vector() {
    for v in vectors() {
        let key = outer::derive_key(&LABEL_KEY, &v.info);
        assert_eq!(key, v.key, "{}", v.name);
        let sealed = outer::seal(&key, &v.nonce, &v.ad, v.plaintext[0], &v.plaintext[1..]);
        assert_eq!(sealed, v.sealed, "{}", v.name);
        // Envelope vectors carry a 70-byte binding as their associated data: core's header must rebuild it.
        if v.ad.len() == 70 {
            let b = &v.ad;
            let core = Header {
                class: b[4],
                copies: b[5],
                id: token(&b[6..22]),
                destination: token(&b[22..38]),
                sender_hint: token(&b[38..54]),
                created_ms: u64::from_be_bytes(token(&b[54..62])),
                expires_ms: u64::from_be_bytes(token(&b[62..70])),
                hops: 0,
            };
            assert_eq!(core.binding().as_slice(), b.as_slice(), "{}", v.name);
        }
        let ct_allowed = outer::content_type_allowed(v.kind, v.plaintext[0], false);
        if ct_allowed {
            assert_eq!(
                outer::open(&key, &v.ad, v.kind, false, &v.sealed).map(|(c, _)| c),
                Ok(v.plaintext[0]),
                "{}",
                v.name
            );
        }
    }
}

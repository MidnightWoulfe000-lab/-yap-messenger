use yap_core::envelope::{Envelope, EnvelopeError, Header, HEADER_BYTES, MAX_ENVELOPE_BYTES};

fn envelope() -> Envelope {
    Envelope::new(
        Header {
            class: 1,
            copies: 96,
            id: [1; 16],
            destination: [2; 16],
            sender_hint: [3; 16],
            created_ms: 10,
            expires_ms: 1000,
            hops: 8,
        },
        vec![42; 1024],
    )
    .unwrap()
}

#[test]
fn envelope_roundtrip_and_hash_bind_all_immutable_bytes() {
    let original = envelope();
    let bytes = original.encode();
    assert!(Envelope::decode(&bytes).unwrap() == original);
    assert_eq!(bytes.len(), HEADER_BYTES + 1024);
    assert_eq!(
        original.forwarded().unwrap().relay_key(),
        original.relay_key()
    );
    for index in [6, 22, 38, 61, 69, 75, 1000] {
        let mut changed = bytes.clone();
        changed[index] ^= 1;
        let value = Envelope::decode(&changed).unwrap();
        assert_ne!(value.relay_key(), original.relay_key());
    }
}

#[test]
fn class_and_starting_copies_are_bound_and_limited() {
    let bytes = envelope().encode();
    // Class and copies are in the binding: changing a valid one changes the relay key.
    let original = envelope();
    let mut many = bytes.clone();
    many[4] = 2;
    assert_ne!(
        Envelope::decode(&many).unwrap().relay_key(),
        original.relay_key()
    );
    let mut fewer = bytes.clone();
    fewer[5] = 95;
    assert_ne!(
        Envelope::decode(&fewer).unwrap().relay_key(),
        original.relay_key()
    );
    // Class 0 or 3, copies 0, 97 for class 1, and 256 (not representable) for class 2.
    for (class, copies, error) in [
        (0u8, 5u8, EnvelopeError::Class),
        (3, 5, EnvelopeError::Class),
        (1, 0, EnvelopeError::Copies),
        (1, 97, EnvelopeError::Copies),
        (2, 0, EnvelopeError::Copies),
    ] {
        let mut b = bytes.clone();
        b[4] = class;
        b[5] = copies;
        assert_eq!(Envelope::decode(&b).err(), Some(error), "{class} {copies}");
    }
    for (class, copies) in [(1u8, 1u8), (1, 96), (2, 1), (2, 255)] {
        let mut b = bytes.clone();
        b[4] = class;
        b[5] = copies;
        assert!(Envelope::decode(&b).is_ok(), "{class} {copies}");
    }
    // The old v1 magic is refused outright.
    let mut old = bytes.clone();
    old[3] = 1;
    assert!(matches!(
        Envelope::decode(&old),
        Err(EnvelopeError::Version)
    ));
    // Fixed layout.
    assert_eq!(&bytes[..4], b"YAP");
    assert_eq!(original.header().binding().len(), 70);
    assert_eq!(bytes[70], 8); // hops, just after the binding
}

#[test]
fn envelope_parser_rejects_truncation_length_version_and_resource_attacks() {
    let bytes = envelope().encode();
    for length in 0..bytes.len() {
        assert!(Envelope::decode(&bytes[..length]).is_err());
    }
    let mut changed = bytes.clone();
    changed[3] = 3;
    assert!(matches!(
        Envelope::decode(&changed),
        Err(EnvelopeError::Version)
    ));
    let mut changed = bytes.clone();
    changed[71..75].copy_from_slice(&u32::MAX.to_be_bytes());
    assert!(matches!(
        Envelope::decode(&changed),
        Err(EnvelopeError::Length)
    ));
    let mut changed = bytes;
    changed[70] = 255;
    assert!(matches!(
        Envelope::decode(&changed),
        Err(EnvelopeError::Hops)
    ));
    assert!(Envelope::decode(&vec![0; MAX_ENVELOPE_BYTES + 1]).is_err());
}

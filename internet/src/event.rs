//! One sealed envelope as one Nostr event, and the checks on events that come back.
//!
//! The event is kind 4242, the content is the envelope in base64, one `t` tag holds the label
//! as 32 hex characters, a NIP-40 `expiration` tag carries the envelope's own expiry, and the
//! event is signed with a key made for this event alone and then dropped.

use base64::{Engine, engine::general_purpose::STANDARD};
use nostr::prelude::{Event, EventBuilder, FinalizeEvent, Keys, Kind, Tag, Timestamp};

/// A regular kind with no other meaning; the survey showed the reliable relays accept it.
pub const KIND: u16 = 4242;
/// The largest sealed envelope.
pub const MAX_ENVELOPE: usize = 65_536;
/// Base64 of [`MAX_ENVELOPE`] bytes.
pub const MAX_CONTENT: usize = MAX_ENVELOPE.div_ceil(3) * 4;

pub fn hex(label: &[u8; 16]) -> String {
    label.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn parse_hex_label(text: &str) -> Option<[u8; 16]> {
    if text.len() != 32 || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut out = [0u8; 16];
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[2 * i..2 * i + 2], 16).ok()?;
    }
    Some(out)
}

/// Builds the signed event for `envelope`, addressed to `label`, expiring at `expires_ms`
/// (the envelope's own expiry, in milliseconds since 1970).
pub fn build(envelope: &[u8], label: &[u8; 16], expires_ms: u64) -> Result<Event, String> {
    if envelope.is_empty() || envelope.len() > MAX_ENVELOPE {
        return Err("envelope size is outside the allowed range".into());
    }
    let tag = Tag::parse(["t".to_owned(), hex(label)]).map_err(|e| e.to_string())?;
    EventBuilder::new(Kind::Custom(KIND), STANDARD.encode(envelope))
        .tag(tag)
        .tag(Tag::expiration(Timestamp::from_secs(expires_ms / 1000)))
        .finalize(&Keys::generate())
        .map_err(|e| e.to_string())
}

/// Checks an event a relay returned for `label` and gives back the envelope bytes: the id and
/// signature must verify, the kind and `t` tag must be the ones asked for, and the content must
/// be base64 of at most [`MAX_ENVELOPE`] bytes. Whether the envelope is valid is `receive`'s job.
pub fn parse(event: &Event, label: &[u8; 16]) -> Result<Vec<u8>, String> {
    if event.kind != Kind::Custom(KIND) {
        return Err("wrong kind".into());
    }
    if event.content.len() > MAX_CONTENT {
        return Err("content too large".into());
    }
    event.verify().map_err(|_| "bad signature".to_owned())?;
    let wanted = hex(label);
    let tagged = event.tags.iter().any(|tag| {
        let parts = tag.as_slice();
        parts.len() == 2 && parts[0] == "t" && parts[1] == wanted
    });
    if !tagged {
        return Err("label tag does not match".into());
    }
    let bytes = STANDARD
        .decode(event.content.as_bytes())
        .map_err(|_| "content is not base64".to_owned())?;
    if bytes.is_empty() || bytes.len() > MAX_ENVELOPE {
        return Err("envelope size is outside the allowed range".into());
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LABEL: [u8; 16] = [0xab; 16];

    fn event(content: &[u8]) -> Event {
        build(content, &LABEL, 1_800_000_000_000).unwrap()
    }

    #[test]
    fn an_event_round_trips_through_json() {
        let envelope: Vec<u8> = (0..5000u32).map(|i| (i % 251) as u8).collect();
        let built = event(&envelope);
        assert_eq!(built.kind, Kind::Custom(4242));
        let json = built.as_json();
        let back = Event::from_json(&json).unwrap();
        assert_eq!(parse(&back, &LABEL).unwrap(), envelope);
        // Expiry is the envelope's, in seconds.
        let expiry = back
            .tags
            .iter()
            .find(|t| t.as_slice()[0] == "expiration")
            .map(|t| t.as_slice()[1].as_str())
            .unwrap();
        assert_eq!(expiry, "1800000000");
        // Exactly the label tag and the expiration tag, nothing identifying.
        assert_eq!(back.tags.len(), 2);
    }

    #[test]
    fn each_event_uses_a_fresh_key() {
        assert_ne!(event(b"x").pubkey, event(b"x").pubkey);
    }

    #[test]
    fn the_largest_envelope_fits() {
        let big = vec![0x5a; MAX_ENVELOPE];
        let built = event(&big);
        assert!(built.content.len() <= MAX_CONTENT);
        assert_eq!(parse(&built, &LABEL).unwrap().len(), MAX_ENVELOPE);
        assert!(build(&vec![0; MAX_ENVELOPE + 1], &LABEL, 0).is_err());
        assert!(build(&[], &LABEL, 0).is_err());
    }

    #[test]
    fn the_wrong_label_is_rejected() {
        assert!(parse(&event(b"hello"), &[0xcd; 16]).is_err());
    }

    #[test]
    fn a_tampered_event_is_rejected() {
        let mut value: serde_json::Value =
            serde_json::from_str(&event(b"hello").as_json()).unwrap();
        value["content"] = serde_json::Value::String(STANDARD.encode(b"other"));
        let tampered = Event::from_json(value.to_string()).unwrap();
        assert_eq!(parse(&tampered, &LABEL), Err("bad signature".to_owned()));
    }

    #[test]
    fn the_wrong_kind_and_bad_base64_are_rejected() {
        let keys = Keys::generate();
        let tag = || Tag::parse(["t".to_owned(), hex(&LABEL)]).unwrap();
        let other_kind = EventBuilder::new(Kind::Custom(1), STANDARD.encode(b"hi"))
            .tag(tag())
            .finalize(&keys)
            .unwrap();
        assert_eq!(parse(&other_kind, &LABEL), Err("wrong kind".to_owned()));
        let not_base64 = EventBuilder::new(Kind::Custom(KIND), "not base64 !!")
            .tag(tag())
            .finalize(&keys)
            .unwrap();
        assert!(parse(&not_base64, &LABEL).is_err());
        let too_big = EventBuilder::new(Kind::Custom(KIND), "A".repeat(MAX_CONTENT + 4))
            .tag(tag())
            .finalize(&keys)
            .unwrap();
        assert_eq!(parse(&too_big, &LABEL), Err("content too large".to_owned()));
        let untagged = EventBuilder::new(Kind::Custom(KIND), STANDARD.encode(b"hi"))
            .finalize(&keys)
            .unwrap();
        assert!(parse(&untagged, &LABEL).is_err());
    }

    #[test]
    fn labels_are_32_hex_characters() {
        assert_eq!(hex(&LABEL), "ab".repeat(16));
        assert_eq!(parse_hex_label(&"ab".repeat(16)), Some(LABEL));
        assert_eq!(parse_hex_label("abc"), None);
        assert_eq!(parse_hex_label(&"zz".repeat(16)), None);
    }
}

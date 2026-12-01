//! Group attachments (attachments-v1 section 1 and 2, group encryption 5a): the manifest crosses as
//! `YGM1` kind 2, each piece as its own class-2 envelope under the sender's group label key, and the
//! receiver hands the host the same manifest and piece events as a one-to-one attachment.
mod common;
use common::*;
use serde_json::{Value, json};
use yap_core::attachment::{
    self, CLASS_SMALL, KIND_FILE, KIND_VOICE, Manifest, PIECE_MAX_BYTES, Piece, Yam1,
};
use yap_endpoint::bytes;
use yap_groups::{BUNDLE_LEN, Body, Event, GroupId, Identity, JoinRequest, Origin, Settings};

fn run<F: std::future::Future>(f: F) -> F::Output {
    futures::executor::block_on(f)
}

const G: GroupId = GroupId([6; 16]);

fn who(p: &Phone) -> Identity {
    Identity::from_key_pair(p.state.crypto.identity.pair().unwrap())
}
fn hex(p: &Phone) -> String {
    bytes::hex(&who(p).key().0)
}
fn gid() -> String {
    bytes::encode(&G.0)
}
fn request(who: &Identity) -> JoinRequest {
    let k = who.key().0;
    JoinRequest::sign(who, G, vec![k[0]; BUNDLE_LEN], [k[1]; 32]).unwrap()
}

async fn pair_in_group() -> (Phone, Phone) {
    let now = now_ms();
    let (mut a, mut b) = (Phone::new(now).await, Phone::new(now).await);
    let (ia, ib) = (who(&a), who(&b));
    let k = ia.key().0;
    let genesis = Event::create(
        &ia,
        G,
        vec![],
        Body::Genesis {
            settings: Settings::new(1, true, true, true, false).unwrap(),
            second: request(&ib),
            author_bundle: vec![k[0]; BUNDLE_LEN],
            author_fallback: [k[1]; 32],
            origin: Origin::Ordinary,
        },
    )
    .unwrap();
    for p in [&mut a, &mut b] {
        p.call(
            "group_event",
            json!({"event": bytes::encode(&genesis.encode())}),
        )
        .await
        .unwrap();
    }
    let made = a
        .call(
            "group_key_new",
            json!({"group": gid(), "recipient": hex(&b)}),
        )
        .await
        .unwrap();
    b.call(
        "group_key_install",
        json!({"sender": hex(&a), "handover": made["handover"]}),
    )
    .await
    .unwrap();
    (a, b)
}

struct Prepared {
    manifest: Vec<u8>,
    pieces: Vec<String>,
    encrypted: Vec<u8>,
    key: [u8; 32],
    nonce: [u8; 19],
    plain: Vec<u8>,
}

fn prepare(kind: u8, size: usize, voice_ms: u32) -> Prepared {
    let plain: Vec<u8> = (0..size).map(|i| (i * 13 + 5) as u8).collect();
    let (id, key, nonce) = ([7u8; 16], [8u8; 32], [9u8; 19]);
    let encrypted = attachment::encrypt(&key, &nonce, &plain);
    let m = Manifest::new(plain.len(), &encrypted);
    let manifest = Yam1 {
        id,
        key,
        nonce,
        kind,
        class: CLASS_SMALL,
        plaintext_size: plain.len() as u64,
        encrypted_size: encrypted.len() as u64,
        segments: m.segment_count as u32,
        sha256: m.encrypted_sha256,
        voice_ms,
        thumb: vec![],
        name: "note.bin".into(),
        mime: "application/octet-stream".into(),
    }
    .encode()
    .unwrap();
    let mut offset = 0u32;
    let mut pieces = vec![];
    for chunk in encrypted.chunks(PIECE_MAX_BYTES) {
        let p = Piece {
            id,
            offset,
            total: encrypted.len() as u32,
            bytes: chunk.to_vec(),
        };
        offset += chunk.len() as u32;
        pieces.push(bytes::encode(&p.encode()));
    }
    Prepared {
        manifest,
        pieces,
        encrypted,
        key,
        nonce,
        plain,
    }
}

async fn send(from: &mut Phone, p: &Prepared) -> anyhow::Result<Value> {
    from.call(
        "group_send_attachment",
        json!({"group": gid(), "manifest": bytes::encode(&p.manifest), "pieces": p.pieces}),
    )
    .await
}

fn chat(p: &Phone) -> Vec<Value> {
    p.view()["groups"]["chats"][gid()]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// Delivers everything `from` has queued to `to` and returns every attachment event the receiver reported.
async fn carry(from: &mut Phone, to: &mut Phone) -> Vec<Value> {
    let mut events = vec![];
    for p in from.envelopes().await {
        let r = to
            .call("receive", json!({"bytes": p["bytes"]}))
            .await
            .unwrap();
        if r["attachment"].is_object() {
            events.push(r["attachment"].clone());
        }
    }
    events
}

#[test]
fn a_file_crosses_the_group_and_reassembles() {
    run(async {
        let (mut a, mut b) = pair_in_group().await;
        let p = prepare(KIND_FILE, 150_000, 0);
        send(&mut a, &p).await.unwrap();
        let events = carry(&mut a, &mut b).await;
        // One manifest and three pieces (150,000 bytes and tags in 61,440-byte pieces).
        assert_eq!(events.iter().filter(|e| e["type"] == "manifest").count(), 1);
        assert_eq!(events.iter().filter(|e| e["type"] == "piece").count(), 3);
        assert!(events.iter().all(|e| e["contact"] == gid()));
        // The chat shows it on both sides, with the manifest's details and no key.
        for phone in [&a, &b] {
            let c = chat(phone);
            assert_eq!(c.len(), 1);
            assert_eq!(c[0]["attachment"]["kind"], KIND_FILE);
            assert_eq!(c[0]["attachment"]["size"], 150_000);
            assert!(!c[0].to_string().contains("\"key\""));
        }
        assert_eq!(chat(&b)[0]["mine"], false);
        // The pieces the host receives rebuild the encrypted file exactly, and it opens.
        let mut file = vec![0u8; p.encrypted.len()];
        for e in events.iter().filter(|e| e["type"] == "piece") {
            let off = e["offset"].as_u64().unwrap() as usize;
            let part = bytes::decode(e["bytes"].as_str().unwrap(), 70_000).unwrap();
            file[off..off + part.len()].copy_from_slice(&part);
        }
        assert_eq!(file, p.encrypted);
        let y = Yam1::decode(
            &bytes::decode(
                events.iter().find(|e| e["type"] == "manifest").unwrap()["manifest"]
                    .as_str()
                    .unwrap(),
                5_000,
            )
            .unwrap(),
        )
        .unwrap();
        let manifest = Manifest::new(p.plain.len(), &file);
        assert_eq!(
            attachment::decrypt(&y.key, &y.nonce, &manifest, &file).unwrap(),
            p.plain
        );
        assert_eq!((y.key, y.nonce), (p.key, p.nonce));
    });
}

#[test]
fn a_voice_note_keeps_its_length_and_a_repeat_adds_nothing() {
    run(async {
        let (mut a, mut b) = pair_in_group().await;
        let p = prepare(KIND_VOICE, 90_000, 42_000);
        send(&mut a, &p).await.unwrap();
        carry(&mut a, &mut b).await;
        assert_eq!(chat(&b).len(), 1);
        assert_eq!(chat(&b)[0]["attachment"]["voice_ms"], 42_000);
        assert_eq!(chat(&b)[0]["text"], "Voice note");
        // The same envelopes again are refused or ignored: no second chat row.
        for e in a.envelopes().await {
            let _ = b.call("receive", json!({"bytes": e["bytes"]})).await;
        }
        assert_eq!(chat(&b).len(), 1);
        // The row survives a restart.
        b.restart();
        assert_eq!(chat(&b)[0]["attachment"]["voice_ms"], 42_000);
    });
}

#[test]
fn a_damaged_piece_is_dropped_and_a_bad_manifest_is_not_sent() {
    run(async {
        let (mut a, mut b) = pair_in_group().await;
        let p = prepare(KIND_FILE, 70_000, 0);
        send(&mut a, &p).await.unwrap();
        let mut seen_piece = false;
        for e in a.envelopes().await {
            let mut raw = bytes::decode(e["bytes"].as_str().unwrap(), 70_000).unwrap();
            let last = raw.len() - 1;
            raw[last] ^= 1;
            // Any flipped bit fails the outer layer's authentication: dropped, nothing reported.
            assert!(
                b.call("receive", json!({"bytes": bytes::encode(&raw)}))
                    .await
                    .is_err()
            );
            seen_piece = true;
        }
        assert!(seen_piece);
        assert!(chat(&b).is_empty());

        // A manifest whose size and count disagree, or pieces that do not cover the file, never go out.
        let mut bad = prepare(KIND_FILE, 70_000, 0);
        bad.pieces.pop();
        assert!(send(&mut a, &bad).await.is_err());
        let mut none = prepare(KIND_FILE, 1_000, 0);
        none.pieces.clear();
        assert!(send(&mut a, &none).await.is_err());
    });
}

#[test]
fn only_a_member_with_a_key_can_send_one() {
    run(async {
        let now = now_ms();
        let mut stranger = Phone::new(now).await;
        let p = prepare(KIND_FILE, 1_000, 0);
        assert!(send(&mut stranger, &p).await.is_err());
        let (mut a, _) = pair_in_group().await;
        // Five pieces at most.
        let big = prepare(KIND_FILE, 262_080, 0);
        assert_eq!(big.pieces.len(), 5);
        assert!(send(&mut a, &big).await.is_ok());
    });
}

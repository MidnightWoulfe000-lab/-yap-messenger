//! v3.1 outer-layer vectors: the three outer kinds, the content-type byte and the
//! 70-byte header binding, all implemented locally. `core/` is not touched and
//! still has the 68-byte v1 binding; `vectors.txt` keeps the "v1 (current core)" set.
//!
//! Sources (they agree, checked 28 November 2026):
//! - mesh v3.1 section 1.1: binding order is magic+version (4), routing class (1),
//!   starting copies (1), message ID (16), destination (16), sender hint (16),
//!   creation ms (8, BE), expiry ms (8, BE) = 70 bytes; hops stay outside it.
//! - group section 5a / rotating address labels section 5: outer kinds `0x01` group
//!   (sender's label key), `0x02` inbox (recipient's inbox key), `0x03` contact (same
//!   HKDF info, 89 bytes, 16 zero bytes for the group ID); the plaintext starts with a
//!   content-type byte, `0x01` libsignal message or `0x02` attachment piece; `0x02` is
//!   allowed only under kinds `0x01` and `0x03`, never under an inbox key or in a
//!   `YGB1` batch.
//!
//! READING: "version goes up by one" is taken as magic `YAP\x02` (v1 is `YAP\x01`).
//! Test code only. Not reviewed.

use crate::{LABEL_KEY, derive_key, hex, hour_of, info, open, piece_ad, seal};

pub const KIND_GROUP: u8 = 0x01;
pub const KIND_INBOX: u8 = 0x02;
pub const KIND_CONTACT: u8 = 0x03;
pub const CT_MESSAGE: u8 = 0x01;
pub const CT_PIECE: u8 = 0x02;

#[derive(Clone, Copy, Debug)]
pub struct Header70 {
    pub class: u8,
    pub copies: u8,
    pub id: [u8; 16],
    pub destination: [u8; 16],
    pub sender_hint: [u8; 16],
    pub created_ms: u64,
    pub expires_ms: u64,
}

impl Header70 {
    pub fn binding(&self) -> [u8; 70] {
        let mut b = [0u8; 70];
        b[..4].copy_from_slice(b"YAP\x02");
        b[4] = self.class;
        b[5] = self.copies;
        b[6..22].copy_from_slice(&self.id);
        b[22..38].copy_from_slice(&self.destination);
        b[38..54].copy_from_slice(&self.sender_hint);
        b[54..62].copy_from_slice(&self.created_ms.to_be_bytes());
        b[62..70].copy_from_slice(&self.expires_ms.to_be_bytes());
        b
    }

    /// Class 1 (one recipient): 1 to 96 copies; class 2 (many): 1 to 255.
    pub fn valid(&self) -> bool {
        match self.class {
            1 => (1..=96).contains(&self.copies),
            2 => self.copies >= 1,
            _ => false,
        }
    }
}

/// Where a content type is allowed. `in_batch` is a `YGB1` batch.
pub fn content_type_allowed(kind: u8, content_type: u8, in_batch: bool) -> bool {
    match content_type {
        CT_MESSAGE => matches!(kind, KIND_GROUP | KIND_INBOX | KIND_CONTACT),
        CT_PIECE => !in_batch && matches!(kind, KIND_GROUP | KIND_CONTACT),
        _ => false,
    }
}

pub const GROUP: [u8; 16] = [0x22; 16];
pub const ALICE: [u8; 32] = [0xaa; 32];
pub const BOB: [u8; 32] = [0xbb; 32];
pub const NOON_MS: u64 = crate::NOON_MS;

pub fn header(class: u8, copies: u8, created_ms: u64) -> Header70 {
    Header70 {
        class,
        copies,
        id: [0x01; 16],
        destination: [0x33; 16],
        sender_hint: [0x44; 16],
        created_ms,
        expires_ms: created_ms + 86_400_000,
    }
}

pub struct V {
    pub name: &'static str,
    pub kind: u8,
    pub ad: Vec<u8>,
    pub info: Vec<u8>,
    pub key: [u8; 32],
    pub nonce: [u8; 24],
    pub plaintext: Vec<u8>,
    pub sealed: Vec<u8>,
}

// A test-vector builder: one argument per vector field reads more clearly here.
#[allow(clippy::too_many_arguments)]
fn build(
    name: &'static str,
    kind: u8,
    group: &[u8; 16],
    sender: &[u8; 32],
    recipient: &[u8; 32],
    hour: u64,
    nonce: [u8; 24],
    ad: Vec<u8>,
    content_type: u8,
    body: &[u8],
) -> V {
    let info = info(kind, group, sender, recipient, hour);
    let key = derive_key(&LABEL_KEY, &info);
    let mut plaintext = vec![content_type];
    plaintext.extend_from_slice(body);
    let sealed = seal(&key, &nonce, &ad, &plaintext);
    V {
        name,
        kind,
        ad,
        info,
        key,
        nonce,
        plaintext,
        sealed,
    }
}

pub fn vectors() -> Vec<V> {
    let h = header(2, 40, NOON_MS);
    let hc = header(1, 8, NOON_MS);
    let hr = hour_of(NOON_MS);
    let zeros = [0u8; 16];
    let none = [0u8; 32];
    let piece_label = [0x55; 16];
    vec![
        build(
            "group envelope, kind 0x01, class 2, content type 0x01",
            KIND_GROUP,
            &GROUP,
            &ALICE,
            &none,
            hr,
            [0x71; 24],
            h.binding().to_vec(),
            CT_MESSAGE,
            b"Yap group message",
        ),
        build(
            "group attachment piece, kind 0x01, content type 0x02",
            KIND_GROUP,
            &GROUP,
            &ALICE,
            &none,
            hr,
            [0x72; 24],
            h.binding().to_vec(),
            CT_PIECE,
            b"piece bytes",
        ),
        build(
            "inbox hand-over piece, kind 0x02, content type 0x01",
            KIND_INBOX,
            &GROUP,
            &ALICE,
            &BOB,
            hr,
            [0x73; 24],
            piece_ad(&piece_label, hr),
            CT_MESSAGE,
            b"inner libsignal message",
        ),
        build(
            "contact envelope, kind 0x03, class 1, content type 0x01",
            KIND_CONTACT,
            &zeros,
            &ALICE,
            &BOB,
            hr,
            [0x74; 24],
            hc.binding().to_vec(),
            CT_MESSAGE,
            b"inner libsignal message",
        ),
        build(
            "contact envelope, Bob to Alice (other direction)",
            KIND_CONTACT,
            &zeros,
            &BOB,
            &ALICE,
            hr,
            [0x74; 24],
            hc.binding().to_vec(),
            CT_MESSAGE,
            b"inner libsignal message",
        ),
        build(
            "contact attachment piece, kind 0x03, content type 0x02",
            KIND_CONTACT,
            &zeros,
            &ALICE,
            &BOB,
            hr,
            [0x75; 24],
            hc.binding().to_vec(),
            CT_PIECE,
            b"piece bytes",
        ),
        build(
            "contact envelope, one millisecond before the hour",
            KIND_CONTACT,
            &zeros,
            &ALICE,
            &BOB,
            hour_of(NOON_MS - 1),
            [0x76; 24],
            header(1, 8, NOON_MS - 1).binding().to_vec(),
            CT_MESSAGE,
            b"inner libsignal message",
        ),
    ]
}

pub fn render() -> String {
    let mut s = String::from(
        "# Outer layer test vectors, v3.1: three outer kinds, content-type byte, 70-byte binding.\n\
         # Generated by `cargo run -- --v3.1`; do not edit by hand. v1 (current core, 68-byte) vectors are in vectors.txt.\n\
         # label key = 11 x 32, group ID = 22 x 16, Alice = aa x 32, Bob = bb x 32.\n",
    );
    for v in vectors() {
        s.push_str(&format!(
            "\n[{}]\nkind      = {:02x}\ninfo      = {}\nkey       = {}\nnonce     = {}\nad        = {}\nplaintext = {}\nsealed    = {}\n",
            v.name, v.kind, hex(&v.info), hex(&v.key), hex(&v.nonce), hex(&v.ad), hex(&v.plaintext), hex(&v.sealed)
        ));
    }
    s
}

pub fn open_v(v: &V) -> Option<Vec<u8>> {
    open(&v.key, &v.ad, &v.sealed)
}

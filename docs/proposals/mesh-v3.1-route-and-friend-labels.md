# Mesh v3.1: show how a message travelled, and name friends on the Network page

**Status: draft proposal. Nothing here is implemented.** It touches protected files (see
`AGENTS.md`), so it needs the owner's review and, for part B, a security review before any code.
Written on 27 November 2026 from a read of the code at commit `6075618`. Nothing was run on a phone.

**Audience: the owner and whoever builds mesh v3.1.** The Android screens are already done and wait
on the data described here. Section "What the UI does once the data exists" is the full list of
UI changes, so no UI redesign is needed.

Replaces `message-route-display.md`, which stopped at the UI side.

## What we want

- **A. Route on Message details.** For a received message: "Direct" or "Via N relays". For a message
  you sent: the same, as reported by the recipient.
- **B. Friend names on Mesh activity.** A live link to a paired friend shows their name and the radio
  ("Ravi · Wi-Fi Aware"). Links to anyone else stay "Nearby mesh node N".

Both must keep the v2 privacy rule: nothing sent to nearby strangers may be permanent or trackable.

---

## Part A: hop count

### What the code does today (checked)

| Fact | Where |
|---|---|
| The header has one hop byte, at offset 68, outside the 68-byte `binding()`. | `core/src/envelope.rs` |
| The sender creates every envelope with `hops: 8`. | `endpoint/src/engine.rs` `encrypt()` |
| The sender's own copy is sent from the outbox as stored, so it leaves at 8. | `SecureModel.pump()` → `call("pending")` |
| A carrier stores the envelope as received, and **every send from its relay store subtracts one** (`forwarded()`). | `core/src/relay.rs` `pending_for()` |
| The internet relay server also subtracts one when it forwards. | `relay-server/tests/tls_relay.rs` (8 → 7) |
| The relay key and the authenticated plaintext binding both ignore the hop byte, so carriers can change it without breaking decryption. | `envelope.rs` `relay_key()`, `binding()` |
| The recipient decodes the envelope in `receive()` and sees `header.hops`, then drops it. `StoredMessage` has no hop field. | `engine.rs` |
| A second copy of the same message is treated as a duplicate and ignored. | `engine.rs` `receive()` |

So at the final recipient:

| Path | Hop byte on arrival | Shown as |
|---|---|---|
| Sender straight to recipient | 8 | Direct |
| Via one carrier phone | 7 | Via 1 relay |
| Via the internet relay server | 7 | Via 1 relay (the server counts as a relay) |
| Via two carriers | 6 | Via 2 relays |

`relays = MAX_HOPS - hops_left`.

### Changes required

All of these are in protected files.

**1. `endpoint/src/engine.rs`, receive side**

- Add to `StoredMessage`: `#[serde(default)] pub hops_left: Option<u8>`. `serde(default)` lets old
  saved snapshots load, and `view()` already serialises `self.messages`, so the field reaches Kotlin
  with no extra work.
- In `receive()`, in the `kind == 1` branch where the incoming `StoredMessage` is built, set
  `hops_left: Some(header.hops)`.
- Use `core::envelope::MAX_HOPS` instead of the literal `8` in `encrypt()`, so there is one source of
  truth.

**2. `endpoint/src/engine.rs`, sent messages (receipt carries the forward count)**

The receipt that comes back to the sender is its own envelope. Its hop byte measures the **return**
path, which can differ from the forward path, so do not use it. Instead put the forward count inside
the authenticated receipt:

- In `receive()`, where the receipt is created (`self.encrypt(&id, &contact, 2, &header.id, now)`),
  send `header.id (16 bytes) || [header.hops]` as the payload.
- In the `kind == 2` branch, accept `payload.len() == 16 || payload.len() == 17`. If 17, store
  `payload[16]` in the matching sent message's `hops_left`.
- Dev builds only, so a version bump and re-pairing is acceptable (same stance as
  `rotating-address-labels.md`). If we keep 16 accepted, old receipts still work and the route shows
  as unknown.

**3. `android/.../SecureModel.kt`**

In `publish()`, read the new field and pass it on:
`hopsLeft = if (it.has("hops_left") && !it.isNull("hops_left")) it.getInt("hops_left") else null`.

**4. `android/.../ChatSession.kt`**

Add `val hopsLeft: Int? = null` at the end of `ChatMessage`. It is a defaulted last parameter, so
existing callers still compile.

**5. Native bridge (`NativeBridge.kt`, `native/android/src/lib.rs`)**

No change expected: the endpoint view is passed through as JSON. Confirm when building.

### Limits to state in the UI and the docs

- **The hop byte is not authenticated.** Any carrier can raise or lower it without detection. The
  screen says "reported", never "verified". For sent messages the number comes from the recipient
  (authenticated by the session) but the recipient itself read the unauthenticated byte.
- **It counts the first copy to arrive.** Later copies are discarded as duplicates, so it is not the
  shortest path.
- **"Relay" is not always a phone.** The internet relay server also subtracts one. The count cannot
  say which kind of relay it was. The wording "Via N relays" is correct for both.
- **It does not name who relayed.** A count only.
- **Senders must start at `MAX_HOPS`.** True for every current build because the literal is fixed.
  If a sender ever starts lower, the count is wrong.
- **Messages from before the change** have `hops_left = None` and show "Not recorded".

### What the UI does once the data exists

One function in `MessageRoute.kt`. Today it returns `Unknown` for live messages. After A:

```kotlin
internal fun messageRoute(message: ChatMessage, preview: Boolean): MessageRoute = when {
    preview -> /* unchanged sample logic */
    message.hopsLeft == null -> MessageRoute.Unknown
    message.hopsLeft >= MAX_HOPS -> MessageRoute.Direct
    else -> MessageRoute.Relayed(MAX_HOPS - message.hopsLeft)
}
```

with `const val MAX_HOPS = 8` mirrored in Kotlin and a unit test that fails if the Rust constant
changes. The rest of Message details (labels, "· sample" suffix, disclaimer) already exists. I will
also reword the disclaimer to say "reported by the network, not verified".

### Tests

- `core`: already covers 8 → 7 → 6 on forwarding. Add a case that the hop byte does not change the
  relay key (exists) and that `hops == 0` is refused (exists).
- `endpoint/tests/endpoint.rs`: send a message with the envelope's hop byte set to 8, 7 and 5 before
  `receive()`; assert `hops_left` in `view()`. Round-trip a receipt of 17 bytes and of 16 bytes.
  Load an old snapshot without the field.
- Android unit test: `messageRoute` for null, 8, 7, 5.
- Two phones: direct (expect Direct), one carrier in between (expect Via 1 relay), internet relay on
  one side (expect Via 1 relay). Record results here.

---

## Part B: naming friends on Mesh activity

### Why it is not just a UI change

A link is anonymous by design. After HELLO, the only thing a phone knows about the other end is a
random link ID that rotates, plus a per-link nonce (`local-mesh-v2.md`). `SecureModel` keeps a
`pairingLinks` map from contact route to link, but it is filled only while pairing and used only to
send confirmations. Nothing tells a phone, later, "this link is Ravi". Putting a name on the node means
adding a way for two **paired** phones to recognise each other that a stranger learns nothing from.

### Proposed design: a blinded recognition probe

Builds on `rotating-address-labels.md` (the per-pair `labelKey`). If that proposal is not taken, use
the same derivation (X25519 of the two identity keys, then HKDF with a different salt) for a separate
`linkKey`. Either way the key stays in the endpoint (Rust) and never reaches Kotlin.

1. After HELLO, both ends hold `nonceA` and `nonceB` (already exchanged, 8 bytes each) and each
   other's current link IDs.
2. Each phone sends one new frame, `PROBE`, holding a fixed number **K** of 16-byte tags (suggest
   K = 32, so 512 bytes). For each paired contact `c` it puts
   `tag_c = HMAC-SHA256(linkKey_c, "Yap link probe v1" || own link ID || peer link ID || nonceA || nonceB)[0..16]`.
   The remaining slots are random bytes.
3. The receiver recomputes, for each of its own contacts, the tag the other side would send, and
   checks it against the list. A match means "this link is contact `c`". No match means anonymous.
4. The result is kept **in memory on the link only** and dropped when the link closes. It is never
   written to disk, never sent on, never put in an envelope.

Why this keeps the v2 rule:

- A stranger sees K random-looking values. With no `linkKey` it cannot tell real tags from filler, so
  it learns neither who we are nor how many contacts we have (up to K).
- The tags depend on fresh nonces and link IDs, so two links to the same friend share nothing.
  Nothing permanent or trackable is sent.
- Only a holder of the pair's `linkKey` can verify a tag, which means only the friend.

### Changes required

| File | Change |
|---|---|
| `endpoint/src/engine.rs` | Store `linkKey` per contact (encrypted snapshot, with the contact). Add two operations: `link_probe(own_id, peer_id, nonce_a, nonce_b) → [tags]` and `link_match(tags, own_id, peer_id, nonce_a, nonce_b) → contact id or null`. Constant-time compares. |
| `native/android/src/lib.rs`, `NativeBridge.kt` | Expose those two operations. |
| `MeshHub.kt` | New frame type `PROBE`. `Peer` gets `@Volatile var contact: String?` (memory only, cleared on close). Send `PROBE` once after HELLO; ask the host to match on receipt. Frame size limit review for 512 bytes. |
| `SecureModel.kt` | Wire `Peer.contact` through. Change `localLinks` from `List<MeshLink>` to `List<LinkInfo(link: MeshLink, contactId: String?)>`. |
| Tests | `MeshHubTest`: PROBE only after HELLO; padded to K; no contact on mismatch; contact cleared on close. Endpoint tests: fixed vectors for tags; two endpoints match; a third does not; tags differ for different nonces. |

### What the UI does once the data exists

`NetworkScreen` already takes `meshLinks`. After B it takes `LinkInfo`s and the contacts list:

- Row title becomes the contact's name when `contactId` is set, else "Nearby mesh node N". Subtitle
  stays "Connected · <radio>". The row icon becomes the friend's avatar.
- The map node caption shows the name and the radio.
- Nothing is invented: no "via Ravi" arcs, no distances. Those exist only in the labelled sample
  preview.

### Limits and non-goals

- **Direct links only.** A friend two hops away is not a node on the map. Naming remote phones would
  need the neighbour exchange in `local-mesh-v4-topology.md`, which leaks who is near whom, so it is out
  of scope here and needs its own privacy review.
- **A friend whose phone is seized** reveals `linkKey`, so past and future probes with that friend
  become linkable. Same risk as in `rotating-address-labels.md` (item 3). Rotating the key with the
  Signal session would reduce it.
- **More than K contacts.** Needs a rule (send a random subset per link, rotating). Open question.
- **A name is a local label.** It is the name you stored for the contact, not something the link
  proves.

---

## Questions for the owner

1. Part A on its own is small and low risk. Ship it first, before Part B?
2. Part B: reuse the `labelKey` from the rotating-labels proposal, or derive a separate `linkKey`?
3. K = 32 probe slots (512 bytes per link setup): acceptable, and what happens above 32 contacts?
4. Should the UI say "relay" for the internet server too, or can the wire format carry "last hop was
   the internet relay" so the screen can say "Via the relay server"? That needs one more header bit and
   a decision about who sets it. It is not included above.
5. Is the first-copy-wins rule acceptable for the displayed count, or should a duplicate with a higher
   hop byte replace it? Replacing is unauthenticated and lets a carrier make a message look direct, so
   I recommend keeping first-copy-wins.

## Order of work

1. Part A steps 1, 3, 4, then the Kotlin `messageRoute` change and its tests. Receive-side only, so
   received messages show a route.
2. Part A step 2 (receipt carries the count), so sent messages show a route.
3. Part B after the security review.

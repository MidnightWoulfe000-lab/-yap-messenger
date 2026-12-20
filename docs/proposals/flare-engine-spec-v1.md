# Flare engine specification, version 2 (stage 2 design)

**Status: proposal, not reviewed; do not implement.** Version 2, 20 December 2026. It revises
version 1 after the outside check in
[the review of version 1](../audit/2026-12-20-flare-engine-spec-v1-check.md) (18 findings, 9
blockers, verdict "not ready"). The file keeps its old name so links still work.

**Audience: the owner and the reviewer.** This is the written specification that
[the Flare plan](flare-v1.md) asks for before any code. It is a document only. It follows
the owner's answers in that plan, which are binding, and the stage 1 results
([codec notes](flare-codec-notes.md), [spread simulation](../../experiments/flare-spread-sim/README.md)).

Marks used:

- **Owner decision**: already decided in the plan; repeated here for the reader.
- **Proposal, needs review**: mine, not decided. Every cryptographic choice carries this mark.
- **Starting value**: a number taken from the simulation or guessed, to be tuned on real
  phones. The simulation assumed its own radio speeds; nothing here is measured on a phone.
- **Pending owner answer**: I have assumed an answer so the design is complete. Section 7 lists
  each one with a recommendation.

No cryptographic or governance policy in this document is settled. Per `AGENTS.md` and
[SECURITY.md](../SECURITY.md), it needs its own review before stage 2 code. The outside review
covered functions, lengths and integration only; **it did not assess any cryptography, and no
cryptographic review has happened.** Stage 4 and the friends work item touch protected files and
need the owner's approval on top (section 5).

## Changes in v2

Each finding was checked against the code it cites (read only) before the change was made. All 18
are accepted; none is rejected. Where the code differed from the review's wording, the note says so.

| # | Finding (kind) | How version 2 addresses it |
| --- | --- | --- |
| 1 | Forwarding to later links (blocker) | The set of eligible links is taken when a flare enters the forwarding queue and never grows. Viewing lifetime (20 minutes) is separate from forwarding eligibility. Old Q5 removed. Sections 1.7, 1.8 |
| 2 | Enhanced security covers both modes (blocker) | Enhanced security turns off nearby and friends modes, including pending sends and incoming friends flares. Friends mode needs the internet setting, not a second nearby switch; the nearby prerequisite applies to nearby mode only. Sections 1.9, 4.5 |
| 3 | No route isolation for friends delivery (blocker) | A written route policy: `internet-only` rows live in their own vault table, never enter the mesh outbox, get no effort stamp, and cover manifest, pieces, retries and receipts. Changes named, with the test. Sections 4.2, 5.3, 6.3. Confirmed in code: `sync_outbox` copies every engine row into the table the mesh offers from, and `pump()` stamps every packet when a link is open |
| 4 | Attachment integration described wrongly (should fix) | Section 4.1 describes what the code does today (`Yam1` kinds 1 to 3, `YEP1` kinds 5 and 6, `send_attachment`, `endpoint/src/attachments.rs`). Flare adds manifest kinds 4 and 5 with a full field contract, a prefix decoder, and kind 9. Existing encodings and tests unchanged. Confirmed: `Yam1::decode` refuses leftover bytes, so a prefix decoder is needed. Sections 4.1, 5.3 |
| 5 | No storage or restart design for 24-hour expiry (blocker) | Checked timestamp rules, late arrival, restart sweep, a list of every stored reference to delete, release of reservations, scope of deletion, and four expiry tests. Section 4.4 |
| 6 | Per-friend upload unresolved (should fix) | Kept as a decision needed before friends code (Q1). Assumed for v1: per-friend upload and one friends flare a minute (a change to the owner's two a minute, awaiting approval). Cost calculated from piece count and labelled an estimate. Incremental fan-out with back-pressure, partial failure and cancellation, using the real outbox limits (448 data rows). Section 4.3 |
| 7 | A separate executor is not message priority (blocker) | Per-peer bounded flare queue, one serial flare writer per peer, a message-first rule checked before every chunk, a flare write watchdog, no occupation of the shared message workers by waiting flares, and conditional latency bounds. Confirmed in code: `Peer.write` holds `synchronized(output)`. Section 1.11 |
| 8 | Admission before work, also while Flare is off (blocker) | Exact receive order: size, then type byte, then the right gate before any allocation. Types 32 to 36 are charged to a flare gate (per link and phone-wide) and silently dropped, without closing the link, while Flare is off. A bounded callback queue. The message guard is unchanged. Section 1.10 |
| 9 | Two different maxima (should fix) | One set: 256,000 bytes for media. A single limits table gives payload, typed frame and wire record for every frame. 262,080 appears only as a chunking-helper test. Section 1.2 |
| 10 | WANT accounting and reservations incomplete (blocker) | Offer state, partial WANT, per-entry quota charge, slot and byte reservations released on every exit, a 15-second HEAD deadline, offered size must equal the head's size, atomic phone-wide allocation. Section 1.5 |
| 11 | Refusal handling not a state machine (should fix) | One transition table. Fatal framing errors versus strikes, unknown status, busy, trailing chunks, an explicit refusal frame `FLARE_STOP` (36, a new proposal), busy retry. Section 1.6 |
| 12 | Dedupe prohibits promised recovery (should fix) | Three entry states (reserved, received, hidden). A failed transfer releases its reservation so another link can supply it. A proof that the table cannot fill inside the window. Section 1.8 |
| 13 | Hiding a poster at offer stage impossible (should fix) | The check is at the head, with its cost stated. Hiding lasts six hours from the moment of hiding, which covers the rest of any key's life; the extra six hours are gone. Sections 1.6, 1.8 |
| 14 | Media checks come after forwarding (blocker) | Checks run before a flare becomes eligible to forward or view: a small structural check in the engine and bounded platform inspection by the host. A flare is held back until the host says it passed. Orientation limits fixed. Section 3 |
| 15 | Stage 4 host contract incomplete (should fix) | Typed inputs and actions, one flare thread, bounded buffers, media ownership. The session and its monotonic deadline stay in `SecureModel`; `MeshService` is not changed. The native `Cargo.toml` is listed. `FloodGuard.kt` and `endpoint/src/mesh.rs` untouched. Section 5.2 |
| 16 | Capability and default statements contradict (should fix) | The unsolicited offer is the capability probe; the "never send until they sent" rule is gone. Empty feeds and mixed on or off peers are described and tested. The off-after-start rule is reconciled with the owner's "no default-off setting". Sections 1.4, 1.9 |
| 17 | Simulation cannot support the test promises (should fix) | Every number is labelled with its assumptions. "Unaffected" and "never delayed" replaced by measurable criteria. Exact replay of a recorded workload is separated from comparison of two models. AAC sizes and the WebP check are marked pending. Friends work is a separate item, and stage 5 stays the real-phone trial. Sections 1.7, 3, 6 |
| 18 | Privacy wording too absolute (should fix) | Guarantees limited to named fields, local deletion and unchanged discovery. Frame types, content, timing, session continuity and the multi-friend burst are stated as visible or unmeasured. The byte-equality test is replaced. Sections 2, 4.6, 6.1 |

Also changed: "Hide me now" is now assumed to switch Flare off and clear everything (Q3); the
v1 open questions were reduced to what is still open (section 7).

## 0. What is already in the code (read-only check)

**Frame types in use** (`MeshFrames` in `MeshHub.kt`; `endpoint/src/mesh.rs` has the same
numbers): 1 `HELLO`, 4 `ENVELOPE`, 5 `ACK`, 6 `KEEPALIVE`, 7 `PAIR_FIND`, 8 retired
`DELIVERED` (never reused), 9 `GROUP_ENVELOPE`, 11 `OFFER`, 12 `WANT`, 17 `PAIR_HANDSHAKE`,
18 `PAIR_DATA`. The v3.1 proposal uses 10 for `PROBE` (not yet in the code's allowed list)
and the attachments proposal reserves 13 and 14 for direct transfer. 2, 3, 15, 16 and 19
upwards are unused.

**Facts that shape the design:**

1. **An unknown frame type closes the link.** After `HELLO`, `readLoop` checks the type
   against a whitelist; any other type fails `check` and the link closes. A phone running
   today's code would drop every link that carried a Flare frame. Owner-only, unreleased
   testing means no compatibility work (memory: "unreleased, keep it simple"). The capability
   rule is in section 1.4.
2. **The message gate would close links under flare traffic.** Each link has
   `AdmissionGate(240 frames, 1 MiB)` per 60 seconds and `check(frameBudget.allow(size))` runs
   before the type is read. A flare is up to about 256 KB on the wire, so five a minute
   would trip it. Flare needs its own gate and the type must be read first (section 1.10).
3. **Writes share two threads and one lock per link.** `MeshHub` writes through
   `ThreadPoolExecutor(2, 2, ArrayBlockingQueue(128))`; each `Peer.write` holds
   `synchronized(output)`; a stalled write is closed by `watch()` after 20 seconds, checked
   every few seconds. There is no per-peer message queue. A separate executor alone does not
   give message priority (section 1.11).
4. **The ordinary outbox is offered to the mesh.** `endpoint/src/vault.rs::sync_outbox` copies
   every new engine outbox row into the `outbox` table; `endpoint/src/mesh.rs` offers from that
   table (`own.next_offer(&mut self.outbox, ...)`); `SecureModel.pump()` makes an effort stamp for
   every pending packet when any link is open, and an entry without a stamp is skipped when sent
   but still listed in offers. So the attachment path is **not** internet-only today (section 4.2).
5. **Attachments are built** (debug app, 4 December 2026): `core/src/attachment.rs`
   (`Yam1`, `Piece`, kinds 1 to 3, `PIECE_MAX_BYTES` 61,440, `SMALL_MAX_ENCRYPTED` 262,144),
   `endpoint/src/attachments.rs` (file lifecycle, quota, crash recovery) and
   `endpoint/src/engine.rs::send_attachment` (manifest as one-to-one kind 5, pieces as kind 6,
   each friend's own session). Section 4.1.

**Cryptographic dependencies actually present** (checked in `Cargo.toml` files):
`libsignal-protocol` (pinned git rev `257105c5…`, in `endpoint/` and `groups/`; Curve25519
key pairs with XEdDSA signatures, 64-byte signatures, 33-byte public keys with a type byte),
`sha2 = 0.10.9`, `hkdf = 0.12.4`, `hmac = 0.12.1`, `chacha20poly1305 = 0.10.1` (with STREAM),
`rand = 0.9.4`, `snow = 0.10.0` (Noise), and `argon2` (`groups/`). **There is no BLAKE3 and
no standalone Ed25519 crate.** This spec uses only: libsignal Curve25519 key pairs and
signatures, SHA-256, and (friends mode) the existing attachment encryption. Nothing new.

## 1. Nearby mode: the engine

All of section 1 is **Proposal, needs review**, built on the owner's rules in the plan.

### 1.1 Throwaway name and key

- A **throwaway key pair** is a libsignal Curve25519 key pair generated from the system
  random source (the same call the identity uses).
  **Proposal, needs review.** It signs flares only. It is never used for anything else,
  never signs or encrypts a message, and is never derived from, stored beside, or
  cross-referenced with the identity key, contact keys, address labels, route tokens,
  link IDs or chats. It is generated from fresh randomness, so there is nothing to derive it from.
- **The throwaway name** is not stored or sent. Everyone computes it from the public key:
  take SHA-256 of `"Yap flare name v1\0" || public key`, then use bytes 0 to 1 to pick an
  adjective from a fixed list of 256, bytes 2 to 3 to pick a noun from a fixed list of 256,
  and byte 4 for a number 00 to 99 (byte 4 modulo 100). Example shape: "Quiet Heron 41".
  The word lists ship with the app and are the one thing both sides must share, so a
  list change needs a version change. It is only a label for people; **all rules use the
  full public key**, so a name collision (about 1 in 6.5 million pairs) has no
  effect on safety. **Proposal, needs review.**
- **When it changes (owner decision, question 2, answer B):**
  1. a new pair is generated every time nearby Flare is switched on;
  2. the pair is replaced **6 hours** after it was made (a timer in the engine);
  3. the pair is discarded on "Hide me now", which also switches Flare off and clears
     everything (sections 1.9 and 4.5; pending owner answer, Q3);
  4. Flare off, Enhanced security on, and app start all discard it too.
  The old private key is zeroised in memory and was never written to storage. Because the
  automatic switch-off is at 4 hours, the 6-hour timer only matters if a later change
  lengthens a session. It is kept because the owner chose it.
- **Never stored.** The key pair and the hidden lists live in memory only, so an app
  restart starts a new name. Nothing about them is put in the encrypted database, backups or logs.

### 1.2 Frame types and the one table of limits

**Proposal, needs review.** Five new types in a block of their own, apart from every number
used, retired or reserved above:

| Type | Name | Direction | Purpose |
| --- | --- | --- | --- |
| 32 | `FLARE_OFFER` | sender to receiver | lists flares the sender can pass on |
| 33 | `FLARE_WANT` | receiver to sender | says which of them the receiver lacks |
| 34 | `FLARE_HEAD` | sender to receiver | signed header for one wanted flare |
| 35 | `FLARE_CHUNK` | sender to receiver | one piece of the media |
| 36 | `FLARE_STOP` | receiver to sender | refuses one wanted entry; the sender stops (new in v2, section 1.6) |

Types 15, 16 and 19 to 31 stay free for the messaging side. Types 37 to 47 are held for
later Flare use. All integers are big-endian. Every frame starts with the type byte, as
all mesh frames do.

**Three ways to count a length, used everywhere in this document.** *Payload* is the bytes after
the type byte (what `readLoop` calls `bytes`). *Typed frame* is type plus payload (the number
in the length prefix, and what `MAX_FRAME = 65,555` limits). *Wire record* is the typed frame
plus the four-byte length prefix that `MeshHub` writes.

| Type | Payload | Typed frame | Wire record |
| --- | --- | --- | --- |
| `FLARE_OFFER` (32) | `9 + 20 × count`, count 1 to 32: 29 to 649 | 30 to 650 | 34 to 654 |
| `FLARE_WANT` (33) | exactly 13 | 14 | 18 |
| `FLARE_HEAD` (34) | exactly 159 | 160 | 164 |
| `FLARE_CHUNK` (35) | `10 + data`, data 1 to 16,384: 11 to 16,394 | 12 to 16,395 | 16 to 16,399 |
| `FLARE_STOP` (36) | exactly 10 | 11 | 15 |

All are far under `MAX_FRAME`, which does not change.

**One set of maxima (Starting value only where marked in 1.7).**

| What | Limit |
| --- | --- |
| Photo media | 1 to 102,400 bytes |
| Clip media | 1 to 256,000 bytes (the only clip ceiling; header, offer and gate all use it) |
| Chunk | 16,384 bytes of media; chunk count `ceil(size / 16,384)`: a maximum clip is 16 chunks (last 10,240 bytes), a maximum photo 7 |
| Maximum flare on the wire | 160 + 16 × 11 + 256,000 typed bytes, 256,336 in the length prefixes (about 256,400 as wire records) |
| Reassembly | 1 per link, 4 per phone, 1,024,000 reserved bytes per phone (4 × 256,000) |

(The number 262,080, used in v1, is only a test input for a raw chunking helper in 6.1 test 5. It
is not a media limit. Friends mode uses the same 256,000, which fits attachments' 262,144
encrypted limit; section 4.1.)

**`FLARE_OFFER` (32).** Offer ID (8 random bytes), entry count (1, from 1 to 32), then per
entry: flare ID (16) and media size (4, from 1 to 256,000). The sender lists only flares it holds
complete, verified, inspected, not hidden, not expired, in the forwarding snapshot of this link
(1.7) and not already offered, wanted or declined on this link. It never lists a flare this
link's phone sent to it. It sends no offer with zero entries.

**`FLARE_WANT` (33).** Offer ID (8), status (1: `0` answered, `1` busy), map (4): an
unsigned integer in which bit `i` (the value `1 << i`) means entry `i`. This copies the
bit rule of `WANT` in v3.1. Rules are in 1.5 and 1.6.

**`FLARE_HEAD` (34).** Offer ID (8), entry index (1), header (86), signature (64). Header
layout in 1.3. Sent only for a wanted entry, one entry at a time per link.

**`FLARE_CHUNK` (35).** Offer ID (8), entry index (1), chunk index (1), then 1 to 16,384 bytes of media.
The chunk count is derived, never sent.

**`FLARE_STOP` (36).** Offer ID (8), entry index (1), reason (1: `0` refused, `1` busy, `2` already
have, `3` hidden poster). The sender stops sending that entry and drops it from the link's
queue. A `FLARE_STOP` for an unknown or finished entry is ignored. The reason is advisory; the
sender acts the same for all of them. **Proposal, needs review:** the reviewer asked whether an
explicit refusal is needed. Without one, the sender's in-flight chunks look like violations, and a
hidden poster could not be refused cheaply. One 15-byte frame removes both problems.

### 1.3 The flare header, the flare ID and the signature

**Header (86 bytes), the signed part.** **Proposal, needs review.**

| Field | Bytes | Rule |
| --- | --- | --- |
| format version | 1 | `1`; anything else refused |
| kind | 1 | `1` photo, `2` clip; other refused |
| container | 1 | `1` WebP photo, `2` MP4 clip; must match kind (photo needs 1, clip needs 2) |
| throwaway public key | 33 | libsignal serialised public key, type byte first; must parse |
| posted at | 4 | seconds since 1970, poster's clock |
| captured at | 4 | seconds since 1970; must be at or before posted at, and posted at minus captured at must be 120 or less |
| media size | 4 | photo 1 to 102,400; clip 1 to 256,000; must equal the offered size |
| media SHA-256 | 32 | hash of the exact media bytes |
| duration, milliseconds | 2 | photo 0; clip 1 to 15,000 |
| width | 2 | photo 1 to 1,280; clip 1 to 854 |
| height | 2 | photo 1 to 1,280; clip 1 to 854 |

(1 + 1 + 1 + 33 + 4 + 4 + 4 + 32 + 2 + 2 + 2 = 86.) For a clip the orientation rule is stricter than
the per-field limits: the longer side is at most 854 and the shorter at most 480, whichever
way round (v1's header allowed 854 by 854, which the media table did not). A photo's longer
side is at most 1,280.

There is no caption, text, location, device field or free-form field. Fewer fields means
less to forge, less to moderate and less to leak.

**Signature (64 bytes):** a libsignal XEdDSA signature, by the throwaway private key, over
`"Yap flare sig v1\0" || header (86 bytes)`. Because the header holds the media hash, the
signature covers the whole flare: any changed byte of media, kind, key or time fails the
hash or the signature. This is the owner's "sign it" (question 3). **Proposal, needs review**:
the domain-separation prefix and the choice of the libsignal signature (the only signature
scheme in Yap's dependencies).

**Flare ID (16 bytes):** the first 16 bytes of SHA-256 of `"Yap flare id v1\0" || header || signature`.
It is not sent with the head; both sides compute it (offers carry it so a phone can say
"I have that"). A receiver checks the head's computed ID equals the offer entry's, or
refuses it. **Proposal, needs review**: 16 bytes of SHA-256.

**What the signature does and does not do.** It stops a passing phone altering a flare, or
building a flare from pieces of two. It does **not** say who posted: anyone can make a key.
It does not stop a flood of new keys (that is the per-link cap and the budget, 1.7). A phone
that copies a whole flare and re-posts it unchanged cannot be told apart from passing on,
which is harmless: same ID, deduped.

**Replay.** A captured flare can be replayed within its window, and the dedupe table
(1.8) drops it if the phone still remembers the ID. After the 20-minute window the
age check (1.6) refuses it. This is accepted.

### 1.4 When Flare frames may be sent

- Flare frames travel only on **links already open for messaging**. Flare opens no link,
  sends no advert, and adds nothing to `HELLO`, which stays exactly 24 bytes.
- **The unsolicited offer is the capability probe.** A phone with Flare on and at least one
  flare to offer sends a `FLARE_OFFER` on a link once its `HELLO` has been accepted. It sends
  nothing at all while Flare is off. A phone that holds no flare sends no offer, so two
  phones with empty feeds exchange nothing; the first phone to hold a flare starts the
  conversation. There is no "first frame from them" requirement (v1 had one, which could not
  work). A Flare frame arriving from the other side also tells us it speaks Flare.
- A phone with Flare **off** that receives types 32 to 36 **drops them without closing the
  link and without any answer**, after charging them to the flare gate (1.10). This is new
  behaviour in stage 4 (today's whitelist closes the link).
- At most one `FLARE_OFFER` is outstanding per link. If no `FLARE_WANT` comes in 10 seconds, the
  link is marked "no Flare" and one probe offer is sent again 60 seconds later, then every 60
  seconds, for as long as there is something to offer; receiving any Flare frame clears the
  mark. This covers a peer that has just switched Flare on, at the cost of one small frame
  a minute to a peer that has it off. No flare data is ever sent without a `FLARE_WANT`.

### 1.5 Offers, wants, reservations and reassembly

**Incoming offer handling (one engine step, no waiting).** For an offer of `n` entries on link `L`,
the engine walks the entries in order. An entry is a *candidate* unless: its ID is already
in the dedupe table in any state (1.8); its media size is 0 or over 256,000; this link
already failed it (a per-link list, at most 64, forgotten with the link); or its poster is hidden
(not knowable here, see 1.6). Then it **selects** candidates in order while all of these hold:

- the link's incoming quota has room: 20 flares a minute **charged per selected bit at the time
  the `FLARE_WANT` is built**, not per offer;
- a reassembly slot is free: 4 per phone, counting every reserved entry on every link;
- reserved bytes stay at or under 1,024,000 phone-wide, each reservation being the **offered
  media size**;
- the link has no more than 4 reserved entries itself (so one link cannot take every slot).

Selection is atomic because the engine is one deterministic state machine fed from one thread
(5.2). The reply is `FLARE_WANT` with: status `0` and the selected bits if at least one
candidate was selected or there were no candidates; status `1` (busy) with map 0 if candidates
existed but none could be selected. Bits at or above the entry count must be 0; a frame that sets
one is a strike (1.6). A reply is sent for every offer, even an all-zero one, so the sender can
settle it.

**Reservation lifecycle.** Each selected entry holds a slot and its offered bytes from the
moment the `FLARE_WANT` is built until one of: the flare completes and is inspected (the bytes
become the held copy), the entry is refused, the head deadline passes, the transfer times
out, or the link closes. Every exit releases the slot and the bytes, in the same step.

**Head deadline.** A reserved entry whose `FLARE_HEAD` has not arrived **15 seconds** after
the `FLARE_WANT` is released and the engine sends `FLARE_STOP`. No strike (a slow sender is not
necessarily bad), but the quota charge stays, so a slow or hostile sender cannot cycle slots
for free. **Size agreement:** the head's media size must equal the offered size, or the head
is refused with a strike.

**Sender side.** The sender records, per link, each entry as `offered`, `wanted` (bit set) or
`declined` (answered with bit 0). A *busy* answer settles nothing: the entries stay
unoffered and may be offered again after a back-off of 5 seconds, doubling to at most 60, and
at most 3 busy answers per entry per link, after which the entry is not offered again on that
link. `declined` and `wanted` entries are never offered again on that link; this is what "once
per link" means.

**Reassembly.** For each wanted entry the sender sends `FLARE_HEAD`, then chunks `0` to `n-1` in order, one
entry at a time. The receiver, per link:

1. Verifies the head (1.6). On any failure, refuses and sends `FLARE_STOP`.
2. Allocates a buffer of exactly the media size, never from a size read after the head. (The
   reservation already counted it.)
3. Accepts chunk `k` only if it is the next expected index and has exactly 16,384
   bytes, unless it is the last chunk (then exactly `media size − 16,384 × (n−1)`).
4. After the last chunk, checks SHA-256 of the buffer against the signed hash. Only a match
   moves the flare to *received*; it is not yet forwardable or viewable (media checks, section 3).

**Limits.**

| Limit | Value | On breach |
| --- | --- | --- |
| Flares reassembling per link | 1 active (up to 4 reserved) | a second head while one is active: refuse, `FLARE_STOP`, strike |
| Flares reserved per phone | 4 | `FLARE_WANT` busy or a smaller map |
| Reserved bytes per phone | 1,024,000 | as above |
| Head not seen | 15 seconds after the want | release, `FLARE_STOP`, no strike |
| No chunk for | 20 seconds | drop the partial flare, `FLARE_STOP`, strike |
| Whole flare from head to last chunk | 120 seconds | drop, `FLARE_STOP`, strike |

There is **no resume**: a link that drops mid-flare discards the partial flare and releases its
reservation. Nothing is passed on until it is complete, hash-checked and inspected (cut-through
is not possible, because the hash covers the whole media).

### 1.6 Refusal rules and the state machine

"Refuse" means the data is dropped and never stored or passed on. A **strike** counts against
that link; **3 strikes within 60 seconds close the link**. Strikes are per link and forgotten when the
link closes. Two kinds of failure only:

- **Fatal framing error (close at once, no strikes):** a payload length not allowed for its
  type (checked in `MeshHub` before the payload is allocated, 1.10), or a frame that does not fit in
  `MAX_FRAME`. This is the same behaviour as every existing frame.
- **Everything else is a strike or a silent drop**, as the table says.

**Per-entry state machine, one row per case.** States of an entry on link `L`: `W` wanted
(reserved, no head yet), `R` receiving (head accepted), `S` stopped (we sent `FLARE_STOP`, trailing
chunks tolerated), `D` done.

| State | Event | Action | Strike | Next |
| --- | --- | --- | --- | --- |
| none | `FLARE_WANT` for an offer we did not send, or one already answered | ignore | no | none |
| none | `FLARE_WANT` with status other than 0 or 1 | ignore, treat the offer as busy | yes | none |
| offer out | `FLARE_WANT` status 1 (busy), any map | settle nothing, back off (1.5), ignore the map | no | none |
| offer out | `FLARE_WANT` status 0, map bit at or above count | drop the answer, the offer stays unsettled | yes | none |
| offer out | `FLARE_WANT` status 0, valid | mark bits `wanted`, others `declined`; start heads | no | none |
| `W` | head, bad format, kind, key, signature, ID, limits, clock or size | refuse, `FLARE_STOP`, release | yes | `S` |
| `W` | head, poster hidden | refuse, `FLARE_STOP` (reason 3), release, record ID as hidden | no | `S` |
| `W` | head, flare ID already known | refuse, `FLARE_STOP` (reason 2), release | no | `S` |
| `W` | head, age check fails (too old or too new) | refuse, `FLARE_STOP`, release | no | `S` |
| `W` | head fine | allocate buffer, mark ID *reserved* in dedupe | no | `R` |
| `W` | 15 seconds without a head | release, `FLARE_STOP` | no | `S` |
| `W` | chunk before its head | drop the chunk | yes | `W` |
| `R` | chunk out of order, repeated, short, long, index at or above count | drop the flare, `FLARE_STOP`, release | yes | `S` |
| `R` | second head on the link | refuse the new one, `FLARE_STOP` for it | yes | `R` |
| `R` | no chunk for 20 s, or 120 s overall | drop, `FLARE_STOP`, release | yes | `S` |
| `R` | last chunk, hash mismatch | drop, `FLARE_STOP`, release, add ID to this link's failed list | yes | `S` |
| `R` | last chunk, hash matches | go to inspection (section 3); on pass the flare is *received* | no | `D` |
| `S` | chunk or head for the stopped entry, within the grace | drop | no | `S` |
| `S` | more such chunks than the entry's chunk count, or later than 5 seconds after the stop | drop | yes | `S` |
| any | `FLARE_STOP` from the peer for an entry we are sending | stop sending it; drop it from that link's queue | no | `D` |
| any | link closes | release everything held for the link, discard partial flares, forget strikes and the failed list | n/a | n/a |
| any | host overload drop (1.10) | cancel the link's active transfer, `FLARE_STOP` | no | `S` |
| any, Flare off | types 32 to 36 | charge the flare gate, drop silently, no answer, link stays open | no | n/a |

**Other refusal rules** (no entry state involved):

| Case | Result |
| --- | --- |
| **Too old at arrival:** `posted at` more than **20 minutes** before this phone's clock | refuse, no strike (honest delay or a replay) |
| **Too new:** `posted at` more than **5 minutes** after this phone's clock | refuse, no strike (the 5 minutes copies `MAX_FUTURE_SKEW_MS` in `mesh.rs`) |
| `captured at` later than `posted at`, or more than 120 s earlier | refuse, strike (an unmodified app cannot make one) |
| **Too old to keep:** 20 minutes after this phone received it | delete the held copy, never offer it again |
| Poster key hidden on this phone | refused **at the head** (see below) |

**Hidden posters are refused at the head, not at the offer.** An offer carries only the flare ID
and size, so a receiver cannot know the poster of an unseen flare when it answers the offer.
That check can only happen once the signed head arrives. The consequence is stated plainly: a
hidden poster's new flare costs one slot for a moment, one head frame and one `FLARE_STOP`, and
counts against the link's 20-a-minute quota; it never costs chunks. Moving the filter into the
offer would need a poster field in the offer entries, a wire change that has not been reviewed
and is not proposed.

At posting time the phone refuses media whose capture time is more than **2 minutes** before
`posted at` (owner decision), and checks it again from its own clock. The 2-minute test
is a good-faith rule that a modified app could skip; receivers refuse a header that
breaks it, which stops only unmodified senders. The clock rule needs phones to have roughly
right clocks; a phone with a clock more than 5 minutes out sees nothing and its flares
are seen by nobody. Mesh v3.1 already relies on clocks within about 5 minutes for envelopes
(`mesh.rs`); open question Q8.

### 1.7 Spreading budgets and the forwarding snapshot

All **Starting value**, from the simulation (seed 20261220), not from phones. The simulation
assumed free, instant offers, clips of about 190 KB, links that do not move, and its own message
demand; it did not model the head and chunk transfer or real messaging.

- **The forwarding snapshot (owner decision: "passed on at once to the phones it is linked
  to").** When a flare enters the forwarding queue (after it is received and inspected, or for
  an own post, when it is made), the engine records the set of links that are open **at that
  moment**, minus the link it came from. That set never grows. A link opened later is not in the
  set and is never offered this flare, however long the phone still holds it. A link in
  the set that closes is dropped from it. Link handles given by the host are never reused, so a
  link that closes and reopens to the same phone is a new link and gets nothing. (Link ID rotation,
  which closes and recreates every link every 10 to 20 minutes, therefore ends pending forwards. That is
  the owner's rule working as written, not a defect.) v1's proposal to offer a held flare to
  later links is withdrawn; it was store-and-forward, which the owner excluded.
- **Viewing and forwarding are separate.** A flare is held for **viewing** for 20 minutes
  after receipt. It is eligible for **forwarding** only until the first of: every link in its
  snapshot has been offered it, answered busy three times, or closed; or 60 seconds in the
  queue without being offered (it is then dropped from the queue, but stays for viewing).
- **Passing-on budget: 20 flares a minute per phone**, counted once per flare when it enters
  the forwarding queue (not once per link), **including the phone's own posts**. **Newest first**
  by *local receipt time*, not by `posted at` (a rogue could set `posted at` to look newest).
- **Per-link cap: 20 flares a minute accepted per link**, counted at each wanted bit (1.5);
  over that, answer busy.
- **30% of each link reserved for messages**, as a pacing rule: after sending a flare chunk that took
  `t` milliseconds to write, the link sends no further flare frame for `0.43 × t` milliseconds
  (so flares use at most 70% of its measured send time). The message-first rule is in 1.11.
- **Own posts:** 2 a minute (owner decision), counted against the budget.
- **What the numbers mean (simulation figures, with their assumptions above).** 50 phones at
  10% posting reached everyone at a budget of 10 to 20. At 500 phones and 10% posting, a budget of
  20 gave a median reach of 43%; 80 gave 98%. At 5,000 phones nearly every flare died near where it began at any budget up to
  80. That is the plan's "many nearby, not everyone". Data per phone was about 5 to 9 MB a minute at
  20 to 40, in the simulation. One rogue phone inventing 200 flares a minute in the simulation
  lowered honest median reach from 97% to 93 to 94% at caps of 10 to 40, and a cap of 5 collapsed it to 1%
  because it throttled honest traffic too. So the cap protects the radio and **does not leave honest
  reach unchanged**. Real figures need phones (the real-phone trial, plan stage 5). Do not claim more.
- Offered at most 32 entries per `FLARE_OFFER`, at most one offer outstanding per link,
  and at most one new offer per link per 2 seconds.

### 1.8 Dedupe, store and deletion

- **Dedupe entries have three states** and live in memory only, with the local time they were made:
  - *reserved*: the entry was wanted and its head accepted, or a want is outstanding. Held only
    while a transfer is live (at most 4 phone-wide), never evicted. **Released and deleted on any
    failure, timeout, refusal or link closure**, so the flare can be wanted again from another
    link. A failure from one link adds the ID to that link's failed list only (1.5).
  - *received*: complete, hash-checked and inspected. Kept for 20 minutes after receipt (past the
    media's own deletion if the flare was hidden or deleted earlier). A flare in this state is
    never accepted or passed on again.
  - *hidden*: a flare the user hid, or whose poster is hidden. Kept for 20 minutes from the time
    it was first received or refused, as for *received*.
- **Capacity: 8,192 entries (about 200 KB). The table cannot fill inside the 20 minutes.** The
  most entries one window can add is 12 links (the `MeshHub` limit `maximumLinks`) × 20 flares a
  minute × 20 minutes = 4,800, plus own posts 2 × 20 = 40, plus at most 4 reserved entries: about 4,844,
  under 8,192. Hidden-at-head entries also count against the 20-a-minute link quota, so the proof
  holds for them. If a later change breaks the proof and the table does fill, the oldest
  *received* or *hidden* entry goes first; the consequence is stated: that flare could be
  accepted again, but the age rule (1.6) bounds how long, and it is harmless.
- **The store is in memory.** A complete flare's media is held in RAM, in a map keyed by
  flare ID, for viewing and forwarding. Total held: at most **48 MiB** across the phone (about 190 clips at
  256 KB; starting value). If full, the oldest flare not currently being sent is deleted first.
- **Large clips and the player.** Android's players need a file or a data source. The host
  hands the player a read-only view over a copy of the media (5.2 on ownership). If a phone's
  player cannot use that, the app may write the clip to a **cache folder**
  (`cacheDir/flare/`) under these rules, the only ones permitted:
  - file names are random, never the flare ID or the poster's key;
  - the folder is private to Yap, outside the gallery and media scanner (no `MediaStore`),
    and not in the backup set (cache is excluded from Android backup);
  - **never** in the carrier store, the message store, the encrypted database, the
    attachment store or any path the user can browse;
  - the engine's `Delete` action removes the file; files are also deleted at 20 minutes after
    receipt, when nearby Flare is switched off, on "Hide me now", on Enhanced security, and
    **the whole folder is emptied at app start** (so a crash or kill leaves nothing for more than one restart).
- **Deletion at 20 minutes** is Yap's copy only: a screenshot or a "Save to my phone" (owner
  decision, question 1) is out of Yap's hands. Saving writes through the system's normal save
  path only when the user taps the button; Yap never saves on its own.
- **Hidden flares are never passed on** and are not offered. Hiding a flare deletes its media
  and keeps its dedupe entry as *hidden*, so it is not accepted again. Hiding a poster deletes that
  poster's held flares, refuses further ones at the head (1.6), and **lasts six hours from the moment
  of hiding, or until nearby Flare is switched off, whichever is first** (owner decision, question 4:
  "as long as the name does"). A throwaway key lives at most 6 hours from creation and the receiver
  cannot know when it was created, so six hours from hiding always covers the rest of that key's life.
  This is a measurable local rule; v1's "plus another six hours" is removed.
- **4-hour automatic switch-off** (owner decision, question 7): a timer started at
  switch-on switches **nearby Flare** off with the same clean-up as a manual switch-off. The user
  sees a notice; they may switch on again (new key). The timer is a monotonic deadline in
  the process-wide runtime (5.2) and is not tied to the screen being on.
- **Enhanced security: Flare fully off for both modes** (owner decision): no posting, receiving, passing
  on, no key, an empty nearby store, and the friends side dealt with in 4.5. It stays off for as long as
  Enhanced security is on, and the Flare switch cannot be turned on under it.

### 1.9 Switching off, "Hide me now", Enhanced security and app start

**One switch.** Flare adds no setting beside the existing "nearby messaging" switch except
Flare's own on/off (owner decision, question 7). That on/off, with its 4-hour timer, governs
**nearby mode**, which needs the nearby messaging switch on because it runs over that transport.
**Friends mode** does not use the nearby transport; it uses only the internet route chats
already use. It therefore needs the existing "messages over the internet" setting, not a nearby
switch, and adds no switch of its own. So there is still exactly one nearby switch and one Flare
on/off, and the posting screen offers the two modes inside the one tab. (Pending owner answer,
Q2: this reading, and that the 4-hour timer and a manual switch-off end nearby mode only and leave
friends flares to their own 24 hours.)

| Event | Nearby mode | Friends mode (section 4) |
| --- | --- | --- |
| Switch on | new key, empty store, 4 h timer starts | unaffected |
| Switch off (manual or 4 h) | key discarded, store, queue, dedupe and hidden lists cleared, off | unaffected: held friends flares stay until their 24 h |
| "Hide me now" (pending owner answer, Q3) | as switch off, and nearby Flare stays off until the user switches on | everything cleared: held and own friends flares deleted, pending sends cancelled; friends flares arriving afterwards are accepted again only after the user switches Flare on |
| Enhanced security on | as switch off; cannot be switched on | as "Hide me now"; posting disabled; incoming friends flares dropped; stays so while Enhanced security is on |
| Nearby messaging switched off | as switch off | unaffected |
| Internet messages setting off | unaffected | no posting; nothing queued; held flares stay to their expiry |
| App start | key and store gone (never persisted); cache folder emptied; **off until the user switches it on** | held flares kept to expiry; expiry sweep runs before anything is shown (4.4) |
| 6 hours after the key was made | key replaced; store kept; own old posts remain for their 20 minutes | n/a |

**Why "off after app start" is not a default-off setting.** The owner decided there is no
default-off *setting* (a preference that decides whether Flare starts off). An event is something
the user starts (question 7, answer A: "the user switches Flare on, and it switches itself off after
4 hours"), so Flare is off whenever no event is running, including after a restart, and the first
use shows the plain notice (question 8). v2 states this as the owner's own rule, not an added
setting; it is confirmed in Q4.

### 1.10 Receive order, admission and the callback queue

This is the exact order in `MeshHub.Peer.readLoop` for stage 4. It does not change what existing
frames are checked for; it reads the type earlier.

1. Read the four-byte size. `check(size in 1..MAX_FRAME)` as now.
2. Read the one type byte.
3. **If the type is 32 to 36** (and the link is past `HELLO`; before `HELLO` the existing first-frame
   check closes it): charge the **flare gate**, not the message gate. A frame over the flare gate
   closes the link, the same consequence as the message gate. Then check the size against the
   table in 1.2 (a wrong length is a fatal framing error) **before allocating anything**.
   - If Flare is **on**: allocate exactly `size − 1` bytes, read them, hand the frame to the
     flare callback queue.
   - If Flare is **off**: do not allocate the payload; read and discard it in 4 KiB pieces from a
     reused buffer, and `continue`. The link stays open. This still costs gate allowance, so an
     off-mode phone is bounded exactly as an on-mode one.
4. **Any other type:** `check(frameBudget.allow(size))` as today, then the existing path
   unchanged.

**The flare gate (a new class in a new file, not `FloodGuard.kt`).** Starting values:

| Gate | Per link, per 60 s | Phone-wide, all links, per 60 s |
| --- | --- | --- |
| Frames | 480 | 1,200 |
| Bytes (length-prefix sizes) | 6 MiB (6,291,456) | 12 MiB |

Reasoning: 20 maximum flares a minute on one link is 20 × (1 head + 16 chunks) = 340 frames and
about 5.13 MB, plus at most 30 offers and 30 wants, so an honest link stays under 480 frames and
6 MiB. The phone-wide limit is twice the per-link byte figure, so aggregate flare traffic from
12 links cannot occupy more than 12 MiB a minute. **Exhausting a gate closes that link** (flood).
The message gate is separate and untouched, and `FloodGuard.kt` is untouched, so message admission
does not draw on flare allowance. Flare adds no effort stamp (owner decision: effort proof only if
floods get through).

**The callback queue.** Accepted flare frames go to one queue in front of the flare thread, bounded
at **64 frames and 4 MiB**. If a frame does not fit, it is dropped and the host reports "overload" for
that link to the engine, which cancels that link's active transfer without a strike (table in 1.6).
The reader thread never blocks on the queue, so keepalives and messages on that link are not delayed.
Existing envelope handling (`SecureModel` effort stamp and `FloodGuard.allow()` before envelope
work) is not changed.

### 1.11 Message priority and flare writing

Messages are written exactly as now. Flare writing is added beside it with these rules (stage 4):

1. **Per-peer flare queue.** Each `Peer` has a bounded flare send queue (at most 4 frames, one
   flare entry in flight). The engine's `Send` actions fill it; a full queue refuses new actions
   (back-pressure to the engine, which delays the next head).
2. **One serial flare writer per peer.** Flare writes use a separate small pool (3 threads), and
   a peer's queue is drained by one thread at a time. A peer with nothing to send, or with a
   waiting message, uses no thread. **Waiting flares never occupy the shared message
   workers.** One stalled flare write cannot stop flare writes to other peers, because each
   peer's writer is independent and only that peer's lock is involved.
3. **Message-first rule, checked before every chunk.** A flare frame is written only if this
   peer has no message queued (a counter raised in `Peer.send` when a message is submitted and
   lowered when its write completes) **and** the shared write queue is empty. Otherwise the
   flare writer waits and tries again after the message writes finish.
4. **Pacing.** After a flare frame that took `t` ms, no further flare frame on that peer for
   `0.43 × t` ms.
5. **Write time is reported.** The writer reports each frame's write duration to the engine
   (`WriteDone`), so pacing, the rate figures and the stall rule use real timings.
6. **Flare stall watchdog.** A flare write that has run for **8 seconds** (starting value) closes
   that link, as the 20-second rule does for messages. A stall is the only way a blocked write
   can be cancelled. Queued message ciphertext is retried through the outbox as for any link close.
7. **Cancellation.** A `FLARE_STOP`, a link close, Flare switching off or an engine cancel
   removes that peer's flare queue contents; a frame already being written finishes or dies with
   the link.

**What can be promised, as conditions.** On a healthy link, a message submitted while a flare
chunk is being written waits for at most the rest of that chunk write (a chunk is 16,395 bytes at most, so about
0.4 s at 40 KB/s, an assumed Bluetooth rate, not measured) plus its own write. On a stalled
link the 8 and 20 second rules apply. One slow peer's chunk cannot hold more than that one
peer's message worker for that time, and flare writes never queue in the shared pool. These
bounds are the acceptance criteria for the real-phone trial; they are not proved by emulator tests.

## 2. What a stranger's phone can learn

**What goes over a link, in the clear to the phone at the other end.** A Flare frame is public by
design: whoever is at the other end of the link can read the flare. What a phone linked
to you can learn from Flare frames:

- The flare itself: media, kind, size, `posted at`, `captured at`, and the poster's
  **throwaway** public key and the name derived from it.
- That two flares carry the same throwaway key, so came from one poster within that key's
  6 hours, even across link-ID changes (link IDs change every 10 to 20 minutes; the key
  lives longer).
- The usual timing of any frame on a link they are part of.

**What an observer of the link's bytes can learn.** `HELLO` is unchanged, so Flare adds no new
advert, discovery frame or link. But Flare adds its own frame types (32 to 36) and public media to
the existing link, and the link is plain, so anyone able to read the link's bytes can tell that
Flare is in use on it and can read the flares. Flare does not hide that.

**What these specific fields cannot reveal:** the identity key, contacts, address labels,
route token and link ID history are not in any Flare frame, and no Flare frame repeats a
messaging value. This is a statement about the fields in the frames, not about timing or
content. Whether a forwarder can be told from a poster by what it sends is limited: a forwarder
sends the same bytes the poster did.

**What can leak, honestly:**

- **The first hop.** A phone that receives a brand-new flare from one link, and from no other,
  and soon after sees it nowhere else, may guess that the phone on that link posted it.
  There is no cover traffic and no delay hiding it. This is stated, not fixed.
- **The picture or the sound.** A filmer can be seen or heard. Yap cannot help.
- **Volume.** A neighbour sees that a link is busy with flare traffic.
- **Session continuity.** A new key at each switch-on and every 6 hours cuts the tie between
  sessions, but flares within one key's life are linkable by that key. A new session does not erase
  copies other phones already hold, nor recognisable media.
- **Posting both ways.** In "your friends" plus "nearby" mode, a friend who sees both learns
  which throwaway name is yours (owner decision, 5 December; no extra warning).

**How linking to the phone or its messages is limited (by design, stated as intent, not proof):**

1. Flare frames go only on links already open for messaging: no new adverts, no new
   discovery, no link made for Flare.
2. The throwaway key is generated apart from the identity and never signs a message.
   No message frame carries the throwaway key and no flare frame carries a message
   label, route token, `OFFER`/`WANT` entry key or envelope.
3. Flare offers are separate frames from message offers (`32`/`33`, not `11`/`12`), so a flare
   offer names no mailbox and cannot be used to ask whether a phone holds a message.
4. The key changes at least every 6 hours and on "Hide me now".
5. The existing link ID rotation (10 to 20 minutes) is untouched.
6. Nothing sent to strangers is permanent (the rule in `local-mesh-v2.md`): a flare is held 20
   minutes by Yap and never written to the stores that persist.
7. "Your friends" mode uses a different route (section 4), so friends-only media is not sent
   over nearby links, on the route policy in 4.2.

This is **not anonymity** (as the plan says and `SECURITY.md` requires). This review made no
assessment of the key, signature or ID cryptography.

## 3. Media container rules and checks before forwarding

Owner decision: the phone's built-in encoders and decoders; no codec library.

**Photo: WebP lossy (Proposal, needs review; recommended).** Reasons: the engine's scarce
resource is radio capacity, and WebP lossy files are usually smaller than JPEG at the same
visual quality (recalled from upstream reports, **not measured here**; the stage 1 note
measured only AVIF against a JPEG, not WebP); Android's own `Bitmap.compress(WEBP_LOSSY)` produces
it, with no library (minimum Yap SDK is 26), and `BitmapFactory` decodes it; re-encoding
strips EXIF and location. **The three-phone check of WebP encode size and time has not been
done; it is pending**, and JPEG is the fallback if it shows a poor WebP encoder (Q7). Receivers
accept **only** WebP (container `1`).

| Photo rule | Value |
| --- | --- |
| Container | simple lossy WebP: a RIFF `WEBP` file whose first and only chunk is `VP8 ` (no `VP8X`, no animation, no lossless `VP8L`) |
| Longest side | 1,280 pixels at most (resized before encoding) |
| Size ceiling | 102,400 bytes (the simulation assumed about 75 KB) |
| Metadata | none. The simple form has no place to put EXIF, XMP or ICC (those need a `VP8X` header and extra chunks), and the encoder is given a decoded bitmap |

**Clip: MP4 (Proposal, needs review).**

| Clip rule | Value |
| --- | --- |
| Container | MP4 (ISO base media), written by `MediaMuxer` |
| Video | exactly one track, H.264 (`video/avc`) or HEVC (`video/hevc`); HEVC where the phone has a hardware HEVC encoder, else H.264 (owner plan) |
| Audio | at most one track, AAC-LC (`audio/mp4a-latm`), mono or stereo, 16 to 24 kbit/s |
| Size | longer side at most 854, shorter at most 480 (either orientation), at most 15 frames a second |
| Length | at most 15 seconds (`duration` field at most 15,000 ms) |
| Video bitrate target | about 100 kbit/s, as in the codec notes |
| Size ceiling | **256,000 bytes**, whole file. If the encode comes out over it, the app re-encodes at a lower bitrate once, then offers a photo instead |
| Metadata | `setLocation` is never called; receivers refuse a clip whose platform metadata reports a location |

**Sound size is not measured.** The codec notes' 215 to 250 KB estimate for a 15-second clip
used desktop Opus figures. This design chooses AAC (the built-in encoder). **An AAC-on-phone size is
pending measurement** in the real-phone codec check; the 256,000 ceiling is the rule either way.

**Checks before a flare may be forwarded or viewed (change from v1).** A complete,
hash-verified flare goes through two steps and is held back, not offered, not shown, until both pass:

1. **Engine structural check (in `flare/`, pure, bounded).** The first bytes only: for a photo,
   the 12-byte RIFF header (`RIFF`, size field equal to the file length minus 8, `WEBP`), then
   the chunk name `VP8 ` and a chunk length that, with padding, fills the file exactly. For
   a clip, an `ftyp` box first, with a box size that fits. No other container parsing: this
   reads about 20 bytes, so it is a structural check, not a parser, and it settles the "no
   container parsing" conflict in v1 by not claiming more. Any failure: refuse, strike,
   `FLARE_STOP` not needed (the data is already complete), delete, and keep the ID as *hidden*.
2. **Host inspection (bounded platform, off the main thread).** The engine returns an `Inspect`
   action; the host answers with typed facts or a failure (5.2). The host uses only platform
   calls: for a photo, `BitmapFactory.Options.inJustDecodeBounds` to read width, height and MIME type; for a clip,
   `MediaExtractor` and `MediaMetadataRetriever` to read the track count, MIME types, width, height,
   duration and location tag. Both run with a **3-second** limit and a ceiling of one inspection at a time, so a slow decoder cannot stall
   the phone. The engine then compares the facts with the signed header:

   | Check | Rule |
   | --- | --- |
   | Dimensions | actual width and height equal the header's; orientation rule (longer 854, shorter 480; photo 1,280) |
   | Duration (clip) | actual at most 15,500 ms and within 500 ms of the header's value |
   | Tracks (clip) | exactly one video track of `video/avc` or `video/hevc`; at most one audio track of `audio/mp4a-latm`; nothing else |
   | MIME (photo) | `image/webp` |
   | Location (clip) | no location reported |

   Frame rate and bitrate are **not** verified by this step (the platform does not reliably report
   them); only the size ceiling, the length and the dimensions are enforced. Do not describe them as enforced.
   A failure or timeout is a refusal: strike (a signed header that disagrees with its own media is
   not an honest mistake), delete the media, keep the ID as *hidden*, and never forward. The poster's own
   media goes through the same two steps before it is posted.

Only after step 2 passes does the flare become *received*, enter the forwarding queue (taking its
snapshot, 1.7), and appear in the feed. The old promise "a decoder failure later stops
passing on" is kept for what the viewer finds (below) but is no longer the main guard: it cannot undo
forwarding already done.

**Decoder failure at view time.** When a viewer or thumbnail asks the platform to decode and it fails
(a codec the phone lacks, bad data, a timeout of 5 seconds for a thumbnail):

- the tile shows "Can't play this clip here" (owner plan wording);
- the host sends `Reject(flare)`: the engine deletes the media, purges the cache file and the playback
  copy (the engine's `Delete` action, 5.2), keeps the ID as *hidden*, and removes the flare from the
  forwarding queue if it was still there;
- nothing crashes: decoding runs only off the main thread and only after signature, hash,
  structural and inspection checks pass, and a failure is caught as an ordinary error.

Thumbnails are made lazily when the tile scrolls into view (the owner chose against hiding content
until tapped).

A flare that is hostile at the decoder level is a real risk of any app that plays
strangers' media. Mitigations: platform decoders only (Android runs media extractors and codecs in
restricted processes, recalled, to be confirmed in stage 3), the checks above, size and length caps,
no auto-play with sound. This is a risk the owner accepts by adding the feature, and it should be in the review.

## 4. "Your friends" mode

**Owner decisions:** only over the existing internet route, never the mesh; media encrypted
once and each friend sent the key over their existing end-to-end session, reusing the
attachment design (question 16, A, after its own review); lasts 24 hours (question 14, B);
all friends (question 13, A); replies open the chat (question 15); notifications like
messages (question 6). Posting limit 2 flares a minute across both modes (owner).

This section is for the **friends work item**, a separate piece of work from the mesh stages and
from the real-phone trial (plan stage 5). It needs the owner's approval for protected files
(5.3) and the answer to Q1 before any code.

### 4.1 What the attachment code does today, and what changes

**Today (checked in the code).**

- `core/src/attachment.rs`: `Yam1` manifest with kind `1` photo, `2` voice, `3` file
  (`decode` accepts only 1 to 3 and refuses leftover bytes, which is what makes a one-to-one
  kind 5 body "self-delimiting"); `check_kind_fields` allows a thumbnail only for photos and
  a voice length only for voice; `CLASS_SMALL` encrypted size at most 262,144
  (`SMALL_MAX_ENCRYPTED`); `Piece` carries at most 61,440 bytes (`PIECE_MAX_BYTES`), a piece's outer
  kind is `Group` or `Contact`.
- `endpoint/src/engine.rs::send_attachment`: validates the manifest and 1 to 5 pieces, checks the
  storage threshold (`messages.len() < 512` and `text_count() + 1 + pieces <= 448`), encrypts the
  manifest as one-to-one kind **5** in that contact's session and each piece as kind **6**, queues all
  in the ordinary outbox (`queue`, `is_data` covers kinds 1, 5, 6, 7, 8). The receive path matches
  kind 5 to the manifest (writes a message row and a `manifest` event) and any other kind to a piece
  event; kind 6 gets no message row.
- `endpoint/src/attachments.rs`: the file lifecycle (admit, write ranges, finish, publish,
  delete, crash recovery, quotas), keyed by a 16-byte attachment ID.

v1 said this code did not exist and described pieces as only "outer-wrapped envelopes". Both were wrong.
Each friend already gets the manifest and each piece in their own one-to-one session.

**What friends flares add (all Proposal, needs review).**

1. **`Yam1` manifest kinds `4` (flare photo) and `5` (flare clip).** `Yam1::decode` is not changed:
   it still accepts 1 to 3 only, so every existing manifest encoding and test stays as it is. A new
   function in the same file, `decode_flare_prefix`, decodes a manifest that may be followed by more
   bytes and returns how many bytes it used. It accepts kinds 4 and 5 only. Field contract for
   kinds 4 and 5: class `CLASS_SMALL`; thumbnail empty; voice length 0; MIME exactly `image/webp`
   (kind 4) or `video/mp4` (kind 5); plaintext size 1 to 102,400 (kind 4) or 1 to 256,000 (kind 5);
   encrypted size at most 262,144. A 256,000-byte clip is 4 segments and 256,064 encrypted bytes
   (64 tag bytes), and so 5 pieces of up to 61,440; a 102,400-byte photo is 2 segments, 102,432 encrypted bytes, 2 pieces.
   The segment and piece rules of attachments-v1 are unchanged.
2. **`YEP1` kind `9` (next free; check again when built):** the body is the manifest followed by
   **exactly eight bytes**: `posted at` (4) and `expires at` (4), both seconds since 1970. Parse: decode the
   prefix, then require exactly 8 bytes left. Pieces use the existing kind 6.
3. **Dispatch.** The engine's receive match gains kind 9 beside 5 (manifest event, message row,
   label from `attachment_label`, with the flare kinds labelled "Flare"); `is_data` gains 9; the
   data-message limits, pending-send counts and receipt handling treat 9 as kind 5 is treated. A new
   `send_flare` mirrors `send_attachment` (same checks, manifest as kind 9, pieces as kind 6) plus the
   route policy (4.2) and the expiry (4.4).
4. **Name and avatar** are the poster's real ones, shown by the chat the friend already has.
   No throwaway key, flare ID or signature is used in this mode; the end-to-end session
   authenticates the sender.

### 4.2 Route policy: friends flares never reach the mesh (blocker 3)

"Reuse the attachment path" is not enough, because that path **is** offered to the mesh today
(section 0, fact 4). The policy is one rule with five parts.

**Rule: every envelope that belongs to a friends flare is `internet-only`.** That means the
kind 9 manifest envelope, every kind 6 piece of a flare, every retry of either, the receipt the
friend returns for them, and the receipt the poster would return for a reply that quotes one (no
such reply exists: a reply opens an ordinary chat message, which is an ordinary envelope).

1. **Engine (`endpoint/src/engine.rs`).** `Pending` gains a field `route` (`any` or `internet`).
   `queue()` takes a route; `send_flare` queues its manifest and pieces as `internet`. When a
   receipt is made for a kind 9 message, or for a piece whose attachment ID already has a stored
   flare manifest, it is queued `internet`. `pending()` adds `"route":"internet"` to each such
   packet.
2. **Vault (`endpoint/src/vault.rs`).** `internet` rows are **not** written to the `outbox` table,
   which is the one the mesh offers from. They are written to a new table `outbox_internet` with the same
   columns, by a new `sync_internet_outbox`, and `pending` reads their bytes from there. The mesh
   code (`Store::attach(... Flavour::Outbox)`) never reads that table, so such a row can never be
   listed in an `OFFER`, never be given a stamp and never be sent.
3. **Host (`SecureModel.pump()`).** For a packet with `"route":"internet"`: no effort stamp, no
   `mesh_stamp` call, offered only to the internet route (`nostr.offer`). This is defence in depth
   in case parts 1 and 2 fail.
4. **Native (`native/android`).** No new call; the existing `pending`, `mesh_stamp` and
   `mesh_offer` already follow from the above. The native code is changed only by what the
   endpoint crate now does.
5. **Carrier admission.** Nothing in this path enters the carrier store: a friends flare is
   never received over the mesh, so `on_envelope` never sees one.

**Known limit.** A piece can reach a friend's phone before its manifest (the two are separate
envelopes). The receipt for that piece cannot yet be recognised as a flare receipt and travels
as an ordinary receipt. It is an encrypted receipt of an opaque envelope ID and carries no media or key; it is
listed rather than hidden. This is a bounded exception to "receipts never", not a gap in the
manifest, piece or retry rule.

**Test (6.3):** with internet **and** nearby messaging both on, post a friends flare to a contact
who is also a nearby link. Over the whole send, retry and receipt cycle, the fake mesh link must
see no `OFFER` entry whose key is any envelope of the flare, no `ENVELOPE`, and the mesh
outbox table must contain no flare row. A control run with an ordinary attachment must still
appear on the mesh as before (no regression).

### 4.3 Sending to many friends: fan-out, back-pressure and cost

**Posting and rate.** The owner's limit is 2 flares a minute across both modes and stays. **Pending owner
answer (Q1), assumed:** because every friend gets their own upload, v1 also allows **at most one friends
flare a minute**. This is a change to the owner's stated limit and needs approval; it is a proposal.

**Cost, as an estimate.** Encrypted once, but uploaded once per friend (v1 section 4.2 was right about this):
each friend receives 1 manifest envelope and `ceil(encrypted size / 61,440)` piece envelopes. For a maximum clip
(256,064 encrypted bytes) that is 5 pieces and about 256 KB of piece bytes per friend; for a maximum photo
2 pieces and about 102 KB. For 100 friends: about 25.6 MB (clip) or 10.2 MB (photo) of encrypted piece
bytes, **before** session and envelope overhead, event encoding, relay fan-out and retries, none of
which has been measured. Five pieces apply to a maximum clip only. Over Tor to public relays this is
slow and the attachments proposal notes relays may refuse envelopes near 80 KB. These are estimates,
not measurements, and the friends work item must measure them before release. Only a shared download
(one upload, many keys) would match the owner's literal "send each friend only the small key"; it
needs storage nobody has designed.

**Incremental fan-out (engine, one job per flare).** The existing queue cannot take a burst: a friend
costs `1 + pieces` data rows (up to 6) plus a `messages` row, while the outbox holds 512 rows with
`text_count() <= 448` shared with every other chat. So:

- A **fan-out job** holds the list of friends not yet queued. It queues friends one at a time, only while
  there is room for that friend's rows **and** friends flares hold at most **224 data rows** (half of
  448; Starting value), so ordinary messages always keep room. About 37 friends can be in flight; the
  rest wait.
- A friend's rows leave the outbox when their receipt arrives (or at expiry, 4.4). The job queues the
  next friend as rows free up. A friend who is offline holds their rows until the flare expires, so
  a job can stay partly done; that is shown as "n of m friends" with a plain progress line.
- **Partial failure:** a friend that cannot be queued (not ready, storage full) is skipped and counted;
  the others continue. **Cancellation:** the user may cancel; rows not yet sent to the relay are
  removed, rows already sent stay (the relay copy cannot be recalled).
- The job lives in the engine, so it survives the app being stopped (its friend list and progress are
  stored with the flare record, 4.4).

### 4.4 Expiry, storage and restart (blocker 5)

**Timestamps (checked arithmetic, all in seconds, `u64`).** `expires at` must equal `posted at + 86,400`
exactly, or the body is refused. On receipt, with `now` the receiver's clock:

- refuse if `posted at > now + 300` (more than 5 minutes ahead), as `MAX_FUTURE_SKEW_MS`;
- refuse, delete and show nothing if `now >= expires at` (late arrival after expiry);
- otherwise the **local expiry** is `E = min(expires at, now + 86,400)`. The second term means a
  badly set poster clock cannot make a flare live longer than 24 hours here. All sums use checked
  addition; an overflow refuses the body.

The v1 phrase "or on receipt if later" is replaced by this rule. The poster's own copy uses
`E = posted at + 86,400` from their own clock.

**Everything to delete at `E`** (receiver and poster alike), in one sweep:

1. the message row for the flare in chat history (its label and attachment info);
2. the attachment record, its **staging** file and its **published** file in
   `endpoint/src/attachments.rs` (`delete` removes both and the manifest);
3. the quota charge, and any reservation row, which `delete` releases;
4. unsent and unacknowledged outgoing rows for it: manifest and piece envelopes in the engine outbox
   and in `outbox_internet`, so retries stop; the fan-out job and its friend list;
5. pending incoming pieces for an incomplete transfer, and the receipt row for the manifest if unsent;
6. the cached playback copy and any cache-folder file (the host's `Delete` action).

The dedupe records in `texts` (which stop a repeat message being accepted twice) are **kept until
their own expiry**, so an expired flare cannot be accepted again from a relay copy. A flare gets one
`flare_expiry` column on the attachment record (a schema addition in `endpoint/src/attachments.rs`;
Yap is unreleased, so no migration is planned) and a flare record that lists the rows above.

**When the sweep runs.** `prune()` in the engine already runs periodically; it gains `prune_flares(now)`.
The sweep **also runs at engine start, after crash recovery and before the chat list is shown**, so an app that was
stopped past `E` deletes everything on its next launch and never displays an expired flare.
**Incomplete transfers** (pieces that never all arrive) are deleted at `E` as well, or sooner by
attachments' own staging limits. **A transfer being received or published at `E`** is cancelled and
deleted by the same sweep; the sweep takes the same lock the receive path uses.

**Scope of deletion.** This deletes Yap's local copies and stops Yap sending. It cannot recall relay
copies (encrypted events remain until the relay drops them) or a user's save or screenshot (owner
decision 1).

### 4.5 Other rules, including Enhanced security

- **Lasts 24 hours**, as 4.4. Saving works as for nearby (owner decision, question 1).
- **Capture rule:** the same in-app camera, 2-minute rule and re-encoding as nearby; the media
  passes the same two checks (section 3) before it is queued.
- **Posting in both modes** creates two independent flares: a signed one for the mesh and a
  `YEP1` kind `09` set for the friends, with the same media (owner decision).
- **Replies open the chat** with that friend, with nothing pre-filled that names the flare
  (owner decision, question 15). A reply is an ordinary message on the ordinary route.
- **Notifications:** like a message from that friend, with the same lock-screen privacy
  setting; the text never shows more than the message setting allows (owner decision,
  question 6). Nearby flares never notify.
- **Enhanced security turns friends mode fully off as well as nearby mode** (owner decision;
  v1 wrongly left it open). When it is switched on: posting is disabled; **pending sends** are cancelled
  (the fan-out job stops, unsent manifest and piece rows are removed, staged files deleted, as 4.4
  items 2 to 5); **held** friends flares, ours and received, are deleted; **incoming** kind 9 manifests
  are dropped without storing and a piece for an unknown attachment is dropped (the host sets a
  policy flag in the engine, `flare_allowed = false`, and the endpoint checks it on receive, 5.3).
  The dropped manifest is still acknowledged at the transport level, so the sender does not retry
  for 24 hours; this reveals only that a message arrived, as any message does. It stays so until
  Enhanced security is off, and nothing deleted is restored.
- **"Hide me now"** (pending owner answer, Q3): switches Flare off and clears everything, in both
  modes, exactly as the previous bullet does for held and pending friends flares.
- **Groups:** not in scope. "All friends" means paired contacts, never a group (owner, question 13).

### 4.6 What the relay learns

Using the internet route's own properties (public Nostr relays through Tor, internet-v2),
unchanged by this feature:

- It sees **encrypted events of the same kind and shape as an attachment's**: up to 5 piece
  events of up to 61,440 bytes (larger when encoded) and one small message event, per
  friend. It does not see what the media is or the friends' names.
- **Timing and size:** when you posted and roughly how big it was.
- **A multi-friend burst is a different traffic pattern from one attachment.** A burst of
  roughly `(1 + pieces) × friends` events at once suggests the number of friends flared. Whether
  bursts link to one sender depends on how internet-v2 hides the sender key and circuit; **that has not
  been checked, and no conclusion about sender or circuit is claimed here.**
- The incremental fan-out in 4.3 spreads the burst over time, which changes the pattern but is not
  designed as a privacy measure.

The relay never sees the key (inside the end-to-end session) or the media.

## 5. Where the code goes

### 5.1 New code (no protected files)

A **new Rust crate `flare/`** at the repository root, beside `core/`, `endpoint/`, `groups/`
(its own `Cargo.toml`, as the other crates have, no shared workspace). Not in `core/`,
`endpoint/`, `native/` or `groups/`.

- Package `yap-flare`, `publish = false`, licence AGPL-3.0-only (as `endpoint`).
- Dependencies, only ones Yap already pins, same versions: `libsignal-protocol` (same git
  rev) for the key pair and signature, `sha2 = "=0.10.9"`, `rand = "=0.9.4"`. No codec, no
  platform code, no network. Nothing else is added.
- A pure, deterministic engine: time and random numbers passed in, no clock, no threads,
  no files. It takes typed inputs and returns typed actions (5.2). That is what makes
  stage 2 testable without protected files.
- Modules: `header` (layout, signature, ID, structural media check), `frames` (the five types and
  their parsers), `reassembly` (offers, reservations, state machine), `store` (dedupe, in-memory
  store, hidden lists, deletion), `budget` (passing-on budget, per-link cap, snapshot queue, pacing),
  `session` (key, 6-hour and 4-hour timers, switch rules), `names` (the throwaway-name lists).
- **The per-link cap and the budgets live in this crate.** `FloodGuard.kt` is not touched.
- **Friends mode** is **not** in this crate: it lives in `core/` and `endpoint/` beside attachments
  (section 4, the friends work item).

Plan stage 3 (capture, tab, viewer) is UI under the open files in `AGENTS.md` (`*Screen.kt`,
`YapApp.kt`, `res/`, and a new `FlareScreen.kt` and capture class), which are not protected,
and works against a fake feed.

### 5.2 The host contract and the minimum hook points (plan stage 4; owner's approval first)

**The contract between the engine and the host** (what the native calls carry). One thread in the
host, the **flare thread**, makes every call, so the engine needs no locks and reservations are
atomic. All buffers are bounded as in 1.10.

*Inputs to the engine:* `Switch(on)`, `NearbyMessaging(on)`, `Enhanced(on)`, `HideMeNow`,
`LinkUp(link, transport)`, `LinkDown(link)`, `Frame(link, type, bytes)`, `Overload(link)`,
`WriteDone(link, bytes, millis, ok)`, `Tick(now_ms)`, `Post(kind, media, width, height, duration,
captured_at)`, `Inspected(flare, facts | failed)`, `Hide(flare | poster)`, `Reject(flare)` (viewer
could not decode), `Release(flare)` (the host has dropped its cache copy).

*Actions from the engine:* `Send(link, frame)`, `Close(link, reason)`, `Cancel(link)` (drop that
link's queued flare frames), `Inspect(flare, media)`, `Deliver(flare)` (a new item for the feed),
`Delete(flare)` (the host must drop its cache copy, cache file and any player view, and answer `Release`),
`Notice(autoOff | hidden | enhanced)`.

*Link handles* are issued by the host, are never reused, and are 1 to 12 at a time. *Time* comes
only from `Tick` and the host's monotonic clock (`SystemClock.elapsedRealtime`) except for header times,
which use the wall clock passed with the call.

*Media ownership.* The engine owns the media bytes. For playback the host calls `flare_media(flare)`, which
returns a copy; the host owns that copy and the cache file and must delete both when the engine sends
`Delete` or the viewer closes. "Delete this" therefore always means: the engine drops its bytes, and the
host is told to drop its own.

**Lifecycle (the smallest change).** The Flare session, its key and its 4-hour and 6-hour deadlines
(monotonic) live in the **process-wide runtime that already exists: `SecureModel.get()`**, which
`MeshService` already keeps alive in the background. So:

- an in-process service restart (stop and start of `MeshService`) **keeps the deadline** and the key;
- a process restart starts with Flare **off**, no key, an empty store and an emptied cache folder;
- **`MeshService.kt` is not changed.** (v1 listed it; starting a timer there would have restarted the
  deadline with each service start.)

| File | Exact change | Exact reason |
| --- | --- | --- |
| `MeshHub.kt` (`MeshFrames`) | add constants 32 to 36 | the numbers must exist where the readers can see them |
| `MeshHub.kt` (`readLoop`) | the receive order of 1.10: read the type before charging, flare gate for 32 to 36, per-type length checks before allocation, off-mode streaming discard, bounded callback queue; all other types unchanged | today an unknown type closes the link and the message gate is charged before the type is read |
| `MeshHub.kt` (`Peer`) | per-peer flare queue, serial flare writer on a small pool, message counter and the message-first rule, 8-second flare watchdog, `WriteDone` reports (1.11) | message priority cannot come from a separate executor alone |
| `LocalMesh.kt` | pass the flare callback and link up/down events through to `MeshHub` | `LocalMesh` builds `MeshHub` and owns the `record` callback |
| `FloodGuard.kt` | **no change** | the flare gate is a new class in a new file |
| `MeshService.kt` | **no change** | the runtime that owns the session already lives in `SecureModel` |
| `SecureModel.kt`, `NativeBridge.kt` | host glue: own the flare thread and session, call the engine, switch Flare off on Enhanced security, "Hide me now" and the nearby switch, issue link handles, run host inspection, own media copies | these own the switches and the Rust calls |
| `native/android/src` (JNI) | a small set of calls into `flare/`: `flare_input`, `flare_poll`, `flare_media`, `flare_release`, plus the typed inputs and actions above | the engine has to be reachable from Kotlin |
| `native/android/Cargo.toml` | add `yap-flare = { path = "../../flare" }`; `Cargo.lock` follows | omitted in v1 |
| `endpoint/src/mesh.rs` | **none**: the engine stays in `flare/` | adding Flare there would widen the protected surface for no gain |
| `AndroidManifest.xml` | none expected: the camera permission is held for pairing | listed only "if capture needs a new permission" |
| Tests in `android/app/src/test/` and `androidTest/` | existing ones unchanged; new ones added beside them; **new native and host tests** (`flare/` tests, a JNI round trip, host inspection tests) | AGENTS.md says existing tests must pass unchanged |

### 5.3 Friends work item: protected files (separate approval, after Q1)

| File | Exact change | Reason |
| --- | --- | --- |
| `core/src/attachment.rs` | `decode_flare_prefix`, kinds 4 and 5 field contract; `Yam1::decode` and every existing test unchanged | 4.1; v1 left this protected file off the list |
| `endpoint/src/engine.rs` | kind 9 receive and send (`send_flare`), `is_data`, `route` on `Pending`, receipt routing, `prune_flares`, fan-out job, `flare_allowed` policy | 4.1 to 4.5 |
| `endpoint/src/attachments.rs` | the `flare_expiry` column and its delete path | 4.4 |
| `endpoint/src/vault.rs` | `outbox_internet` table and `sync_internet_outbox`; `pending` reads it | 4.2 |
| `SecureModel.kt` (`pump()`) | skip stamping and the mesh for `"route":"internet"` packets; the Enhanced security policy call | 4.2 and 4.5 |
| `native/android/src` | pass the policy flag through | 4.5 |

## 6. Test lists

### 6.1 Plan stage 2: the engine (`flare/`, no protected files)

Test vectors are fixed byte strings in the crate's tests, so another implementation can check them.

1. Header: encode and decode a known header; every field limit (just in, just out); an unknown
   version, kind or container is refused; `captured at` after `posted at`, or 121 seconds
   before it, is refused; a trailing byte is refused; a clip of 854 by 854 is refused and 854 by 480 and 480 by 854 are accepted;
   a header whose size differs from the offered size is refused.
2. Signature: a valid flare verifies; one flipped bit anywhere in the header, the signature, or the
   media each fail; a signature made by a different key fails; a signature for another context
   (different prefix) fails. These are functional tests, not a cryptographic assessment.
3. Flare ID: a fixed vector; a head whose computed ID differs from the offered one is refused.
4. Frames: each of 32 to 36 at its minimum, maximum and one byte either side (payload, typed and wire
   lengths from the table in 1.2); an offer count of 0 or 33; a `FLARE_WANT` bit at or above the
   count; a wrong length for every type; an unknown `FLARE_WANT` status.
5. Chunking: media sizes of 1, 16,384, 16,385, 102,400 and 256,000 give the right chunk count and
   last-chunk size (256,000 gives 16 chunks, last 10,240); chunks in order assemble and the hash
   matches. A raw chunking helper is also tested at 262,080 bytes (16 chunks, last 16,320), but
   the admission rule refuses a 256,001-byte clip header.
6. State machine: one test per row of the table in 1.6, including trailing chunks after `FLARE_STOP`
   within and beyond the grace, a busy answer with a non-zero map, a busy back-off and the three-busy limit,
   and strikes: 3 in 60 seconds close the link, 2 do not.
7. Offers and reservations: a 32-entry offer with room for only some entries yields a partial map and the right
   quota charge per bit; two links offering at once never exceed 4 slots or 1,024,000 reserved bytes;
   a delayed head releases its slot after 15 seconds; a head whose size differs from the offer is refused;
   a link closing releases everything it held; an offer entry whose ID is known is declined.
8. Reassembly limits and timeouts: 20 seconds with no chunk, 120 seconds in total, a second
   head on a link mid-flare, a fifth reservation phone-wide, the memory cap; all with an injected clock.
9. Age: `posted at` 20 minutes and 1 second old is refused; exactly 20 minutes is accepted;
   5 minutes and 1 second in the future is refused; a flare is deleted 20 minutes after
   receipt; it is not offered after it is deleted.
10. Dedupe: a flare is never accepted twice, never offered back to the link it came from, never
    passed to a link twice; a **failed** transfer from link A can be received complete from link B;
    the *received* and *hidden* entries survive a hide and a delete and end at 20 minutes; the table cannot
    fill with 12 links at 20 flares a minute plus own posts over 20 minutes (a model test of the 4,844
    bound), and the oldest *received* entry is the one evicted when the cap is forced to 8.
11. Forwarding snapshot: a flare received while links A and B are open is offered to A and B only; a link
    C that opens after it enters the queue is **never** offered it; a link in the set that closes and
    reopens (new handle) is never offered it; the 60-second queue wait drops it from forwarding but not from
    viewing; link rotation ends pending forwards.
12. Budget: 21 flares in a minute pass 20, newest first by receipt time (a `posted at` set to look newest
    does not jump the queue); own posts count; the per-link cap answers busy at the 21st.
13. Hidden: a hidden flare is never offered or passed on; a hidden poster's flares are refused at the
    head with a `FLARE_STOP` and no chunk is ever requested; hiding lasts 6 hours from the hide, not
    longer; hiding a flare does not stop its dedupe entry.
14. Media checks: a head-level structural failure (a lossless or animated WebP header, a RIFF size that
    does not match, an `ftyp` that does not fit) never reaches the forwarding queue; a flare that has
    not yet passed `Inspected` is not offered and not delivered; an `Inspected` failure, a mismatched
    dimension, a duration over 15,500 ms, an extra track, a reported location, and a 3-second timeout
    each refuse, delete and mark *hidden*; `Reject` after viewing deletes, emits `Delete` and removes the
    flare from the queue.
15. Session: new key on every switch-on; replaced at 6 hours exactly; discarded on switch-off,
    "Hide me now", Enhanced security and nearby-off; 4-hour auto-off clears everything;
    the Flare switch cannot turn on under Enhanced security; nothing is written to any file.
16. Name: the same key always gives the same name; the lists have 256 entries; a changed key
    gives a different name.
17. Interfaces and data sources (replaces v1's byte-comparison test, which could not show
    unlinkability): the engine's API takes no identity, contact, label or route-token argument; the
    only random source it calls is the one passed for the throwaway key and offer IDs; no frame
    builder reads any field other than those in the tables of 1.2 and 1.3. This is a functional check
    that the intended interfaces are the only inputs, and is **not** an anonymity proof.
18. Rogue and fuzz: one link inventing 200 flares a minute is held to its cap and gate; a rogue with a new
    key per flare is limited by the cap, not the signature; random bytes into each frame parser never
    panic, never allocate more than the reservation, and never accept a flare whose hash is wrong.
19. Replay of a recorded workload, and comparison of models. These are two different tests:
    - **Exact replay:** the stage 1 simulation is extended to write out its event trace (post times,
      link up and down times, link speeds). The engine is fed the same trace by a test driver. Under the
      same inputs and the same rules the engine's decisions (who is offered what, who drops what)
      must match the simulator's, event for event, apart from documented model differences
      (free, instant offers in the simulation versus the head and chunk exchange here).
    - **Model comparison:** a separate run of the engine against the simulator's *settings* (seed and
      parameters only) is compared on the headline figures with a tolerance of 10 percentage points on
      median reach, and the reasons for any larger difference are written down. A bigger gap means
      one model is wrong or the assumptions differ, not that the engine is wrong.
    Neither claims anything about real radios.

Nothing here claims radio, battery, audit or anonymity results (`AGENTS.md`).

### 6.2 Plan stage 4: mesh wiring (protected files; owner approval first)

1. **The existing mesh and message tests pass unchanged**, JVM and instrumented.
2. A phone with Flare off receives types 32 to 36 and keeps the link open, answers nothing, stores
   nothing, and allocates no payload (the discard path). A flood of them still closes the link at
   the flare gate's limit.
3. A phone with Flare on accepts the new types; any other unknown type (for example 40) still closes the link.
4. The message gate (240 frames, 1 MiB) is unchanged for messages and does not count Flare frames;
   the flare gate is the only limit on flare frames, per link and phone-wide. Under saturated flare
   traffic from many links, messages are still admitted by their own gate.
5. **Message priority, as measurable criteria** (replacing "never delayed"): with a full flare queue on one
   link, an `ENVELOPE` submitted on that link is written no later than the end of the chunk then being
   written plus its own write; a stalled flare write on peer A (blocked output) does not delay
   messages or flare frames to a healthy peer B; the shared message workers are never all occupied by
   flare writes; a flare write stalled 8 seconds closes only that link. Timing limits in tests use an
   injected slow stream; the real figures come from the real-phone trial.
6. A flare is never sent twice to one link, never to the link it came from, and never to a link not in
   its snapshot.
7. No `FLARE_OFFER` is sent before the link's `HELLO` is accepted, none when Flare is off, and a phone
   with no flare to offer sends none. Two phones with Flare on and empty feeds send nothing; the first
   flare posted is offered to both ways; a phone with Flare off beside a phone with it on stays
   connected, the offer gets no answer, and the on-phone retries a probe at 60 seconds.
8. Enhanced security on: nearby Flare off, store empty, no Flare frame sent or accepted; the switch cannot
   be turned on. "Hide me now": Flare off, key discarded, store empty. Turning nearby messaging off does the
   same for nearby mode. (Friends effects are tested in 6.3.)
9. `HELLO` is byte-for-byte unchanged, and a test confirms no new advert or discovery frame is sent when Flare is on.
10. The 4-hour deadline survives the screen turning off and an in-process service restart; a process
    restart leaves Flare off with an empty cache folder.
11. A flare and a message through the same link at the same time both arrive intact, with
    the sizes at their maxima (65,555-byte frame and 16,395-byte flare chunk).
12. Host contract: link handles are not reused; a bounded callback queue overflow cancels only that
    link's transfer, with no strike; `Delete` always produces a `Release`; a `flare/` JNI round trip works.
13. Real-phone checks (plan stage 5, not tests): heat, battery, message latency, throughput with several
    phones, the camera-only rule, deletion after a kill. An emulator proves none of these (`AGENTS.md`).

### 6.3 The friends work item (separate from plan stage 5, the real-phone trial)

Depends on attachments being as described in 4.1 and on Q1.

1. **Route isolation:** the test in 4.2, with internet and nearby messaging both on; a control with an ordinary attachment still reaches the mesh.
2. **Wire:** kind 9 encode and decode; exactly 8 trailing bytes; kinds 4 and 5 accepted only through
   `decode_flare_prefix` and only in kind 9; `Yam1::decode` still refuses them; all existing attachment
   encodings and tests unchanged; field-contract limits just in and just out; 256,064 encrypted bytes is 5 pieces.
3. **Expiry** (4.4): expiry during receiving (cancelled and deleted), during publication, across a
   restart after the expiry time (swept before the chat list shows), and with sends still queued (rows,
   fan-out job, staged files and quota all gone); a late-arriving flare is dropped; a poster clock far
   ahead is refused and one far behind cannot extend life beyond 24 hours.
4. **Fan-out:** 100 friends queue incrementally; friends flares never hold more than 224 data rows;
   one friend failing does not stop the others; cancel removes unsent rows only.
5. **Enhanced security:** posting disabled; pending sends cancelled; held flares deleted; incoming kind 9
   dropped with no stored row; stays so until switched off.
6. A reply opens the chat; the notification follows the lock-screen setting.
7. Upload counts follow `1 + ceil(encrypted size / 61,440)` per friend. Upload bytes are reported as
   measured figures, not asserted.

## 7. Open questions for the owner, each with a recommended answer

The first six are assumed in this document so that the design is complete. Answer them before
the work that depends on them.

| # | Question | Recommended answer |
| --- | --- | --- |
| 1 | **Friends mode uploads once per friend** (4.3), unlike the owner's "send each friend only the small key". 100 friends is about 25.6 MB of piece bytes for a maximum clip, before overhead (an estimate). Accept that for v1, with **one friends flare a minute** (a change to the 2-a-minute posting limit)? | **Accept per-friend pieces for v1**, with the one-a-minute friends limit, half the outbox for friends flares and a plain "n of m friends" progress. Design a shared download only if real use shows the cost. Do not promise "key only" until it exists |
| 2 | **Friends mode and the one switch** (1.9): friends flares need the internet setting, not the nearby switch; the Flare on/off and its 4-hour timer, and the nearby switch, end **nearby mode only**; Enhanced security and "Hide me now" end both. Agree? | **Yes.** The 4-hour timer limits mesh battery use, which friends mode does not use. Ending friends flares at 4 hours would delete stories people were meant to have for 24 hours |
| 3 | **"Hide me now"**: switch Flare off and clear everything in both modes (assumed), or only change the key and keep Flare running? | **Off and cleared in both modes**; the user switches back on for a new key. It matches the plan's stage 4 text and is the safer reading |
| 4 | **Off after app start** (1.9): Flare is off whenever no event is running, because the owner chose "the user switches it on". Is that the owner's intent, given "no default-off setting"? | **Yes.** There is no setting; the state follows from "the user switches Flare on". If the owner meant Flare should start on, say so and the notice and key rules change |
| 5 | **Hide poster lasts six hours from the hiding** (1.8) because a receiver cannot know when the key was made. Agree? | **Yes.** It always covers the rest of the key's life and can be tested |
| 6 | **A new frame, `FLARE_STOP` (36)** (1.2): one 15-byte frame to refuse an entry. It is a new wire element. Accept? | **Yes.** The alternatives are strikes for innocent chunks or a free way to waste a link's quota. It needs the same cryptography-free review as the other frames |
| 7 | **Photo format**: WebP lossy (recommended) or JPEG? The three-phone WebP size and time check has **not** been done | **WebP lossy**; do the check at the real-phone codec stage; fall back to JPEG if a phone's WebP encoder is poor |
| 8 | **Clock skew**: refuse flares whose `posted at` is more than 5 minutes ahead or 20 minutes behind | **Keep the clock check.** It limits a replay or a very old flare re-injected into a crowd; v3.1 already assumes it |
| 9 | **Captions or text on a flare?** (none in this spec) | **None for v1.** Text invites abuse and needs moderation tools Yap does not have. A friends flare can be replied to in chat |
| 10 | **Where media is held**: memory only, or the cache folder for large clips? | **Memory first**; use the cache folder only if a phone's player cannot play from memory, under the 1.8 rules |
| 11 | **Budget, cap, gate and store numbers** (20 a minute, 30% pacing, 60-second wait, 8,192 entries, 48 MiB, gate sizes, 8-second flare stall, 224 friends rows) | **Keep as starting values**, set from the real-phone trial; do not publish them as promises |
| 12 | **Sign with the libsignal signature** (this spec) or another scheme already in the dependencies? | **The libsignal signature**, as the only scheme in Yap's dependencies. It needs a cryptographic review of the domain prefix and the 86-byte header, which has not happened |

Settled since v1 and removed from the list: the frame numbers (32 to 36), where the per-link cap
lives (in `flare/`), Enhanced security for friends flares (now decided: both modes off), the
old Q5 (offering to later links, withdrawn), and decoder-failure handling (now part of section 3).

## 8. What this spec does not do

It does not choose or add any codec, change any code, claim any measurement on a phone,
claim an audit, a cryptographic review or anonymity. It does not alter the nearby messaging
system. It does not decide any cryptographic policy as final: the signature, the header, the flare
ID and the throwaway key are proposals for review, and every one needs that review before stage 2 code.
The outside review of version 1 did not assess cryptography either.

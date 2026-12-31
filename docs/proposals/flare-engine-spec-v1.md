# Flare engine specification, version 12 (stage 2 design)

**Status: proposal, not reviewed; do not implement.** Version 12, 20 December 2026. It revises
version 11 after the outside check in
[the review of version 11](../audit/2026-12-20-flare-engine-spec-v11-check.md) (no blockers; 1 should fix,
verdict "not ready") and applies the owner's answers in
[the Flare plan](flare-v1.md) ("Owner answers to the engine spec questions", "Further owner
answers ... after the v3 review", the answers on switching Flare back on, on the reboot rule for hidden posters and
on the test-only rename fault, all 20 December 2026), which are binding. The file keeps its old name so
links still work. **Source baseline:** the code at `afa3ef8` (items A and B merged; B's change is `7413afc`).

**Audience: the owner and the reviewer.** This is the written specification that
[the Flare plan](flare-v1.md) asks for before any code. It is a document only. It follows
the owner's answers in that plan and the stage 1 results
([codec notes](flare-codec-notes.md), [spread simulation](../../experiments/flare-spread-sim/README.md)).

Marks used:

- **Owner decision**: decided in the plan; repeated here for the reader.
- **Proposal, needs review**: mine, not decided. Every cryptographic choice carries this mark.
- **Starting value**: a number taken from the simulation, the owner's worst-case rule or a guess, to
  be tuned on real phones. Nothing here is measured on a phone.
- **Open owner questions**: section 7 lists the one that remains (clip captions). **No build rule rests on
  it.** Where a rule is needed before an answer, the text says which existing owner rule it follows.

No cryptographic or governance policy in this document is settled. Per `AGENTS.md` and
[SECURITY.md](../SECURITY.md), it needs its own review before stage 2 code. The outside reviews
covered functions, lengths and integration only; **they did not assess any cryptography, and no
cryptographic review has happened.** Stage 4 and the friends work item touch protected files and
need the owner's approval on top (section 5).

## Changes in v12

The one finding in [the v11 review](../audit/2026-12-20-flare-engine-spec-v11-check.md) is accepted; nothing is
rejected. It was checked against the merged code, read only: `endpoint/src/attachments.rs` (`delete`, `finish_delete`,
`retry_row`, `retry_deleting`, `retry_all`, `recover`) and `endpoint/tests/attachment_store.rs`. What the check
confirmed:

- `Store::delete` marks both names, tries both and counts only not-found as removed. On an unlink failure it returns
  `Err::Io` and **keeps** the `Deleting` row, both marks and the whole charge. Only success removes the row, the marks
  and the charge, in one transaction. A repeated call on a `Deleting` row is safe (the merged tests make it).
- `Store::recover` runs `retry_all` first and tolerates its failures. Its orphan walk treats the names in every
  attachment row, and every surviving mark, as named. `Store::retry_deleting` retries 16 rows a call and has **no
  caller** yet, so B2 stays separate.
- A row leaves the store only once both files are gone, so **an absent attachment row means both files are removed**.
- **A consequence the review did not spell out:** v11's hold folder is now wrong, not only out of date. A name the
  vault moved into `flare-hold/` reads as not-found to the store's retry, which counts that as removed, drops the marks
  and releases the charge while the file still exists.

### The finding in the v11 review

| # | Finding | How version 12 addresses it |
| --- | --- | --- |
| 1 | Reconcile Flare cleanup with merged item B (should fix) | The baseline is `afa3ef8` and item B is marked done (5.3). **Option (a) is chosen: the flare row stays `deleting` while the store owns the outstanding deletion.** (b), where the vault carries on with its own removal after the error while the store keeps its row and marks, puts two owners on one file: a name removed or moved by the vault is read by the store as already removed, and its charge goes early. (a) has one owner for the files and the charge, so the `cleanup` state, the saved filenames (`file_a`, `file_b`) and `flare-hold/` are removed. 4.4 now reads: save the charge as `cleanup_bytes`, mark the flare row `deleting`, call `Store::delete` after the fallible owner check; `Ok` removes the flare row; `Err::Io` leaves it `deleting` with nothing removed, moved or released; `NoSuchAttachment` is re-checked; database errors keep everything; an absent row means the store finished. The pre-recovery pass saves the charge and sets the attachment row `Deleting`, so open no longer fails on an obstructed Flare file. **Counting:** the flare share counts a flare once, from `flare_items` (`cleanup_bytes` once `deleting`); the store's own charge is the larger counter that the share is part of, and the two are never added; the store releases its charge when it removes its row, the vault releases `cleanup_bytes` only after seeing that. Tests 6.3.4, 6.3.13, 6.3.16 (including (c)) and 6.3.17 (a) to (c) now follow the store contract; the absent-row resumption case uses a genuinely successful deletion. 4.4 (cleanup, resuming, counting, start-up order, deletion paths, sweeps), 5.3 (baseline, vault and `attachments.rs` rows, items B, B2, C), 6.3 |

### Item C

**Retired.** It proposed that the orphan walk skip an obstructed orphan. With B merged the walk already treats every name
in any row and every surviving mark as named, and the pass keeps every Flare file named by its row until both files are
gone, so Flare creates no orphan. What remains is an unmarked file in `files/` that no row names and that cannot be
unlinked, which neither Flare nor B produces. That is an ordinary-store matter with no Flare dependency, so this
specification no longer tracks it.

### Contradictions found in the final consistency pass, and fixed

1. 4.4 said `Store::delete` ignores unlink errors and that the store's counter understates disk use "until item B
   lands"; 5.3 said B was being built. Both now describe merged B.
2. Several places named the `cleanup` state, saved filenames or `flare-hold/` (4.4 cleanup, start-up order and sweeps; the
   5.3 vault row; tests 6.3.4, 6.3.16, 6.3.17). All now use the `deleting` state and the store's row.
3. Tests said "none of these needs B or C", and test 13 said an ordinary test "records the weakness until B lands".
   They now run against merged B.
4. Section numbers, test numbers (6.3.1 to 6.3.17), cross-references and the limits are unchanged and agree.

**Findings I think are wrong:** none. One precision: the review's option (b) cannot be taken as written, because the
hold-and-move step would release the store's charge early (above); (a) is the option that keeps the charge until both
files are gone.

**New owner question:** none. The clip-caption question (section 7) stays open. The vault changes are in protected
`vault.rs` and need the friends work item's approval (5.3) like the rest; B2 still needs approval; nothing in Flare's
contract rests on it. Every cryptographic item stays marked "Proposal, needs review". No cryptographic review has
happened and none is claimed.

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
   each friend's own session). Section 4.1. **Items A and B are merged** (`db24d6a` and `7413afc`, 5.3). A: a piece is only written into an
   attachment of the chat it came from, and early pieces are kept per chat. B: deletion tries both file names and keeps a
   retryable `Deleting` row until both are gone.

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
- **The throwaway name** is not stored or sent. Everyone computes it from the public key.
  **Conversion contract (Proposal, needs review):** let `h` be `SHA-256("Yap flare name v1\0" || public key)`.
  The adjective is entry `h[0]` of the adjective list, the noun is entry `h[1]` of the noun list (each
  byte read as an unsigned number from 0 to 255 and used directly as the index, so there is no byte-order
  question and no reduction), and the number is `h[2] mod 100`, written with two digits. Example shape:
  "Quiet Heron 41". Both lists have exactly 256 entries, ship with the app in a fixed order, and are
  the one thing both sides must share, so a list change needs a version change (the prefix string above
  gains a new version). The name is only a label for people. **All rules use the full public key.** Two
  different keys can share a name (about 1 in 6.5 million pairs, 256 × 256 × 100 = 6,553,600), which
  has no effect on safety, and no rule or test may assume names are unique.
- **When the key changes (owner decisions):**
  1. a new pair is generated each time nearby mode becomes active (section 1.9: Flare allowed and the nearby switch on);
  2. the pair is replaced **6 hours** after it was made (a timer in the engine, on the monotonic clock);
  3. the pair is discarded when nearby mode stops being active for any reason, on "Hide me now",
     on Enhanced security and at app start.
  The old private key is zeroised in memory and was never written to storage.
- **Never stored, with one owner-approved exception.** The key pair lives in memory only, so an app
  restart starts a new name. Nothing about it is put in the encrypted database, backups or logs. The
  exception is the **hidden-poster list** (1.8): other people's throwaway public keys and times only,
  kept across restarts for the 6 hours and then deleted.

### 1.2 Frame types and the one table of limits

**Proposal, needs review.** Five new types in a block of their own, apart from every number
used, retired or reserved above:

| Type | Name | Direction | Purpose |
| --- | --- | --- | --- |
| 32 | `FLARE_OFFER` | sender to receiver | lists flares the sender can pass on |
| 33 | `FLARE_WANT` | receiver to sender | says which of them the receiver wants now |
| 34 | `FLARE_HEAD` | sender to receiver | signed header for one wanted flare |
| 35 | `FLARE_CHUNK` | sender to receiver | one piece of the media |
| 36 | `FLARE_STOP` | receiver to sender | refuses one wanted entry; the sender stops (owner decision Q6) |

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

All are far under `MAX_FRAME`, which does not change. A **sender** puts at most 2 entries in an
offer (1.5); the receiver still accepts counts up to 32, which is the parser's limit.

**One set of maxima.**

| What | Limit |
| --- | --- |
| Photo media | 1 to 102,400 bytes |
| Clip media | 1 to 256,000 bytes (the only clip ceiling; header, offer and gate all use it) |
| Chunk | 16,384 bytes of media; chunk count `ceil(size / 16,384)`: a maximum clip is 16 chunks (last 10,240 bytes), a maximum photo 7 |
| Maximum flare on the wire | head 164 + 16 chunks × 15 bytes of framing + 256,000 media = **256,404 bytes** as wire records (used for every gate figure below) |
| Reassembly | 1 active per link, 4 reserved per phone, 1,024,000 reserved bytes per phone (4 × 256,000) |

(The number 262,080 is only a test input for a raw chunking helper in 6.1 test 5. It is not a media
limit. Friends mode uses the same 256,000, which fits attachments' 262,144 encrypted limit; 4.1.)

**`FLARE_OFFER` (32).** Offer ID (8 random bytes), entry count (1, from 1 to 32), then per
entry: flare ID (16) and media size (4, from 1 to 256,000). The sender lists only flares it holds
complete, verified, inspected, not hidden, not expired, in the forwarding snapshot of this link
(1.7) and not already offered, wanted or declined on this link. It never lists a flare this
link's phone sent to it. It sends no offer with zero entries, and **never more than 2 entries**.

**`FLARE_WANT` (33).** Offer ID (8), status (1: `0` answered, `1` busy, `2` partly answered), map (4): an
unsigned integer in which bit `i` (the value `1 << i`) means entry `i`. This copies the
bit rule of `WANT` in v3.1. Status 0 settles every clear bit as declined; status 1 selects nothing; status 2
selects the set bits and leaves the clear bits **unsettled** (some may only be deferred). Rules are in 1.5
and 1.6.

**`FLARE_HEAD` (34).** Offer ID (8), entry index (1), header (86), signature (64). Header
layout in 1.3. Sent only for a wanted entry, one entry at a time per link.

**`FLARE_CHUNK` (35).** Offer ID (8), entry index (1), chunk index (1), then 1 to 16,384 bytes of media.
The chunk count is derived, never sent.

**`FLARE_STOP` (36).** Offer ID (8), entry index (1), reason (1: `0` refused, `1` busy, `2` already
have, `3` hidden poster). The sender stops sending that entry and drops it from the link's
queue. A `FLARE_STOP` for an unknown or finished entry is ignored. The reason is advisory; the
sender acts the same for all of them. Owner-accepted (Q6); a new wire element that still needs the
same review as the other frames.

### 1.3 The flare header, the flare ID and the signature

**Header (86 bytes), the signed part.** **Proposal, needs review.**

| Field | Bytes | Rule |
| --- | --- | --- |
| format version | 1 | `1`; anything else refused |
| kind | 1 | `1` photo, `2` clip; other refused |
| container | 1 | `1` WebP photo, `2` MP4 clip, `3` JPEG photo (the owner's fallback, section 3); must match kind (photo needs 1 or 3, clip needs 2) |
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

There is no caption, text, location, device field or free-form field. A caption (owner decision Q9) is
drawn into the picture before the hash is made, so it needs no field and the header does not change.
Fewer fields means less to forge, less to moderate and less to leak.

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
- **The unsolicited offer is the capability probe.** A phone with nearby mode active (1.9) and at least one
  flare to offer sends a `FLARE_OFFER` on a link once its `HELLO` has been accepted. It sends
  nothing at all while nearby mode is inactive. A phone that holds no flare sends no offer, so two
  phones with empty feeds exchange nothing; the first phone to hold a flare starts the
  conversation. There is no "first frame from them" requirement (v1 had one, which could not
  work). A Flare frame arriving from the other side also tells us it speaks Flare.
- A phone whose nearby mode is **inactive** (Flare off, Enhanced security on, or the nearby switch off)
  that receives types 32 to 36 **drops them without closing the
  link and without any answer**, after charging them to the flare gate (1.10). This is new
  behaviour in stage 4 (today's whitelist closes the link).
- At most one `FLARE_OFFER` is outstanding per link. If no `FLARE_WANT` comes in 10 seconds, the
  link is marked "no Flare" and one probe offer is sent again 60 seconds later, then every 60
  seconds, for as long as there is something to offer; receiving any Flare frame clears the
  mark. This covers a peer that has just switched Flare on, at the cost of one small frame
  a minute to a peer that has it inactive. No flare data is ever sent without a `FLARE_WANT`.

### 1.5 Offers, wants, reservations and reassembly

**Sender policy.** A sender puts **at most 2 entries** in an offer and has at most one offer
awaiting its answer per link, a new one no sooner than 2 seconds after the last. Two entries every
2 seconds is 60 entries a minute, above the per-link cap of 40, so the limit is never the offer rate.
The receiver's limits below are what the sender's policy is built to fit; a rogue sender that offers
more simply gets a partial answer.

**Incoming offer handling (one engine step, no waiting).** For an offer of `n` entries on link `L`,
the engine walks the entries in order. For each entry it decides one of four outcomes:

- **declined** (bit 0, settled): the ID is in the dedupe table in state *received* or *hidden* (1.8);
  its media size is 0 or over 256,000; the link's failed list holds it (at most 64, forgotten with the link);
  or the entry is a repeat of an ID earlier in this same offer.
- **deferred** (bit 0; the answer is status 1 if nothing was selected, status 2 if something was): the ID is *reserved*
  by another owner (another link or offer), or a limit below is full.
- **selected** (bit 1): every condition holds:
  - Flare is allowed and nearby mode is active (1.9), and the inspector is not paused (section 3);
  - the link's incoming quota has room: **40 flares a minute**, charged per selected bit at the moment the
    `FLARE_WANT` is built, not per offer;
  - the phone-wide **new-ID quota** has room: 120 selected entries a minute across all links (1.8). It
    does not give back anything when a link closes, so a run of short-lived links cannot reset it;
  - a reassembly slot is free: 4 per phone, counting every reserved entry on every link;
  - reserved bytes stay at or under 1,024,000 phone-wide, each reservation being the **offered media size**;
  - the link holds fewer than **2** reserved entries (queued, active or receiving), so one link can
    never take more than half of the four slots, and two links together can take them all only if both
    are working;
  - the dedupe table has room (1.8).

A **selected entry creates its reservation in the same step, with its owner: the link, the offer ID
and the entry index.** An ID can therefore have at most one reservation, which makes repeats inside one
offer, and simultaneous offers on two links, safe: the second sees an existing reservation and is
deferred. The reply is `FLARE_WANT` with status `0` and the selected bits if every entry was selected or
declined (none deferred); status `2` and the selected bits if at least one entry was selected and at least one
deferred; status `1` (busy), map 0, if at least one entry was deferred and none was selected. Bits at or above the entry count must be 0; a frame that sets one is a strike (1.6). A
reply is sent for every offer, even an all-zero one, so the sender can settle it. The engine is one
deterministic state machine fed from one thread (5.2), so every step above is atomic.

**Active and queued entries.** The sender sends wanted entries one at a time. The receiver therefore
marks the first reserved entry on a link **active** (`W`) and the other **queued** (`Q`). A queued entry
becomes active when the entry before it on that link leaves `W` and `R`, that is when its last chunk is
processed (hash checked; host inspection continues separately and holds the slot, not the turn), or
when it is refused, stopped or released. **The 15-second head deadline starts when an entry becomes
active, not at the `FLARE_WANT`.** On a healthy link at an assumed 40 KB/s a maximum clip takes about
6.4 s to write (256,404 / 40,000), and 9.2 s with the 30% pacing gap (1.7), so the second head
arrives within a few seconds of the first entry finishing, well inside its own 15 seconds, and no honest
delay becomes a refusal. A head for a queued entry is out of order: refuse it with a strike.

**Reservation lifecycle.** Each selected entry holds a slot and its offered bytes from the moment
the `FLARE_WANT` is built until one of: the flare completes and passes inspection (the bytes become the
held copy), the entry is refused, a deadline passes, the transfer times out, or the link closes. Every
exit releases the slot, the bytes and the reservation, in the same step, and promotes the next queued
entry on that link.

**Head deadline.** An active entry whose `FLARE_HEAD` has not arrived **15 seconds** after it became
active is released and the engine sends `FLARE_STOP`. No strike (a slow sender is not necessarily bad),
but the quota charges stay, so a slow or hostile sender cannot cycle slots for free. **Size agreement:**
the head's media size must equal the offered size, or the head is refused with a strike.

**Sender side.** The sender records, per link, each entry as `offered`, `wanted` (bit set) or
`declined` (answered with bit 0 in a status 0 answer). A *busy* answer (status 1), and the clear bits of a
status 2 answer, settle nothing: those entries stay unoffered and may be offered again after a back-off of
5 seconds, doubling to at most 60, and at most 3 such answers per entry per link, after which the entry is
not offered again on that link. So an entry that was only deferred behind another selected entry is retried,
and the cost of retrying one that was in fact declined is at most three small entries in an offer. `declined`
and `wanted` entries are never offered again on that link; this is what "once per link" means.

**Reassembly.** For each wanted entry the sender sends `FLARE_HEAD`, then chunks `0` to `n-1` in order,
one entry at a time. Before every chunk it checks that no `FLARE_STOP` has arrived for the entry. The
receiver, per link:

1. Verifies the head (1.6). On any failure, refuses and sends `FLARE_STOP`.
2. Allocates a buffer of exactly the media size, never from a size read after the head. (The
   reservation already counted it.)
3. Accepts chunk `k` only if it is the next expected index and has exactly 16,384
   bytes, unless it is the last chunk (then exactly `media size − 16,384 × (n−1)`).
4. After the last chunk, checks SHA-256 of the buffer against the signed hash. Only a match
   moves the flare on to inspection (section 3); it is not yet forwardable or viewable.

**Limits.**

| Limit | Value | On breach |
| --- | --- | --- |
| Flares reassembling per link | 1 active (up to 2 reserved) | a second head while one is active: refuse, `FLARE_STOP`, strike |
| Flares reserved per phone | 4 | deferred; `FLARE_WANT` busy or a smaller map |
| Reserved bytes per phone | 1,024,000 | as above |
| Head not seen | 15 seconds after the entry became active | release, `FLARE_STOP`, no strike |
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
- **Everything else is a strike or a silent drop**, as the tables say.

**Duplicate rule at the head.** A head is refused as a duplicate only if the flare ID is in state
*received* or *hidden*, or is *reserved* by an owner **other than this entry**. A head that matches its
own reservation (same link, offer and entry) is the normal case and consumes it.

**Per-entry state machine, one row per case.** States of an entry on link `L`: `Q` queued
(reserved, not yet its turn), `W` active, waiting for its head, `R` receiving (head accepted), `S`
stopped (we sent `FLARE_STOP`; trailing frames tolerated, with no strike, for 120 seconds and at most the head and the entry's chunk count), `D` done (last chunk
processed, or never wanted), `none` (no entry).

| State | Event | Action | Strike | Next |
| --- | --- | --- | --- | --- |
| none | `FLARE_WANT` for an offer we did not send, or one already answered | ignore | no | none |
| offer out | `FLARE_WANT` status 1 (busy), any map | settle nothing, back off (1.5), ignore the map | no | none |
| offer out | `FLARE_WANT` status 0 or 2, map bit at or above count | drop the answer, the offer stays unsettled | yes | none |
| offer out | `FLARE_WANT` status 0, valid | mark bits `wanted`, others `declined`; start heads | no | none |
| offer out | `FLARE_WANT` status 2, valid | mark set bits `wanted`; clear bits stay unsettled and are retried with the busy back-off (1.5); start heads | no | none |
| any | `FLARE_WANT` with a status other than 0, 1 or 2 (in any state) | ignore, treat the offer as busy | yes | unchanged |
| none or `D` | `FLARE_HEAD` or `FLARE_CHUNK` we did not ask for | drop | yes | unchanged |
| `Q` | `FLARE_HEAD` or `FLARE_CHUNK` (not its turn) | refuse the head, drop the chunk | yes | `Q` |
| `W` | head, bad format, kind, container, key, signature, ID, limits, size, or `captured at` rule | refuse, `FLARE_STOP`, release | yes | `S` |
| `W` | head, `posted at` too old or too new (the clock rows below) | refuse, `FLARE_STOP`, release | **no** | `S` |
| `W` | head, poster hidden | refuse, `FLARE_STOP` (reason 3), release, record ID as *hidden* | no | `S` |
| `W` | head, ID *received* or *hidden*, or *reserved* by another owner | refuse, `FLARE_STOP` (reason 2), release | no | `S` |
| `W` | head fine | allocate buffer; the entry's own reservation becomes *receiving* (the dedupe state stays *reserved*, owner unchanged) | no | `R` |
| `W` | 15 seconds without a head | release, `FLARE_STOP` | no | `S` |
| `W` | chunk before its head | drop the chunk | yes | `W` |
| `R` | chunk out of order, repeated, short, long, index at or above count | drop the flare, `FLARE_STOP`, release | yes | `S` |
| `R` | second head on the link | refuse the new one, `FLARE_STOP` for it | yes | `R` |
| `R` | no chunk for 20 s, or 120 s overall | drop, `FLARE_STOP`, release | yes | `S` |
| `R` | last chunk, hash mismatch | drop, `FLARE_STOP`, release, add ID to this link's failed list | yes | `S` |
| `R` | last chunk, hash matches | go to inspection (section 3); on pass the flare is *received* | no | `D` |
| `S` | head or chunk for the stopped entry, within 120 s of the stop and within `1 +` the entry's chunk count frames in all | drop | no | `S` |
| `S` | more such frames than that, or any later than 120 seconds after the stop | drop | yes | `S` |
| any | `FLARE_STOP` from the peer for an entry we are sending | stop sending it; cancel its queued frames (1.11); drop it from that link's queue | no | `D` |
| any | link closes | release everything held for the link, discard partial flares, forget strikes and the failed list | n/a | n/a |
| any | host overload or shared-gate drop (1.10) | cancel the link's active transfer, `FLARE_STOP` | no | `S` |
| any, nearby mode inactive | types 32 to 36 | charge the flare gate, drop silently, no answer, link stays open | no | n/a |

**Other refusal rules** (no entry state involved):

| Case | Result |
| --- | --- |
| **Too old at arrival:** `posted at` more than **20 minutes** before this phone's clock | refuse, no strike (honest delay or a replay) |
| **Too new:** `posted at` more than **5 minutes** after this phone's clock | refuse, no strike (the 5 minutes copies `MAX_FUTURE_SKEW_MS` in `mesh.rs`) |
| `captured at` later than `posted at`, or more than 120 s earlier | refuse, strike (an unmodified app cannot make one) |
| **Too old to keep:** 20 minutes after this phone received it | delete the held copy, never offer it again |
| Poster key hidden on this phone | refused **at the head** (see below) |

**Hidden posters are refused at the head, not at the offer.** An offer carries only the flare ID
and size, so a receiver cannot know the poster of an unseen flare when it answers the offer. That check
can only happen once the signed head arrives. A `FLARE_WANT` already authorises the sender to send the
whole entry, and it does not wait for a head to be accepted. The cost is therefore **bounded, not
zero, and not five chunks**: one slot for a moment, one head, one `FLARE_STOP`, a quota charge, and
**up to the whole wanted entry**, at most 16 chunks and 256,404 wire bytes. Four send credits bound the
frames outstanding at one instant, but each written frame returns a credit, and the receiver's own queue
may hold a whole entry before the engine reaches its head, so the `FLARE_STOP` can arrive after every chunk
has been written. It shortens the transfer when it is early; nothing promises that it is. The receiver
discards the frames in state `S` with no strike: state `S` allows the head and up to the entry's chunk count (at
most 17 frames) for **120 seconds after the stop**, which is the whole-transfer limit of 1.5. At the assumed paced
40 KB/s a maximum entry takes about 9 seconds, so a delayed `FLARE_STOP` cannot turn an honest sender's trailing
chunks into strikes, whichever side of 5 seconds they fall on; a frame beyond the count, or after 120 seconds, is a strike. The cost stays inside limits already charged at the
`FLARE_WANT`: 40 selected entries a minute a link and 120 a phone, so a hidden poster's flares can cost
at most what 1.7 and the gates in 1.10 already allow. A tighter bound would need an acknowledgement
exchange (a new wire element), which is not proposed.
Moving the filter into the offer would need a poster field in the offer entries, a wire change that
has not been reviewed and is not proposed.

At posting time the phone refuses media whose capture time is more than **2 minutes** before
`posted at` (owner decision), and checks it again from its own clock. The 2-minute test
is a good-faith rule that a modified app could skip; receivers refuse a header that
breaks it, which stops only unmodified senders. The clock rule (owner decision Q8: 5 minutes ahead, 20
behind) needs phones to have roughly right clocks; a phone with a clock more than 5 minutes out sees
nothing and its flares are seen by nobody. Mesh v3.1 already relies on clocks within about 5 minutes
for envelopes (`mesh.rs`).

### 1.7 Spreading budgets and the forwarding snapshot

Numbers in this section follow the owner's rule to **prepare for the worst** (Q11): each is the highest
the owner expects to be needed. They are Starting values to be tuned, from the simulation (seed
20261220) where it covers them and otherwise from the arithmetic shown. The simulation assumed free,
instant offers, clips of about 190 KB, links that do not move, and its own message demand; it did not
model the head and chunk transfer or real messaging.

- **The forwarding snapshot (owner decision: "passed on at once to the phones it is linked
  to").** When a flare enters the forwarding queue (after it is received and inspected, or for
  an own post, when it is made), the engine records the set of links that are open **at that
  moment**, minus the link it came from. That set never grows. A link opened later is not in the
  set and is never offered this flare, however long the phone still holds it. A link in
  the set that closes is dropped from it. Link handles given by the host are never reused, so a
  link that closes and reopens to the same phone is a new link and gets nothing. (Link ID rotation,
  which closes and recreates every link every 10 to 20 minutes, therefore ends pending forwards. That is
  the owner's rule working as written, not a defect.)
- **Viewing and forwarding are separate.** A flare is held for **viewing** for 20 minutes
  after receipt. It is eligible for **forwarding** only until the first of: every link in its
  snapshot has been offered it, answered busy three times, or closed; or 60 seconds in the
  queue without being offered (it is then dropped from the queue, but stays for viewing).
- **Passing-on budget: 40 flares a minute per phone** (owner), counted once per flare when it enters
  the forwarding queue (not once per link), **including the phone's own posts**. **Newest first**
  by *local receipt time*, not by `posted at` (a rogue could set `posted at` to look newest).
- **Per-link cap: 40 flares a minute accepted per link** (owner), counted at each wanted bit (1.5);
  over that, answer busy.
- **Phone-wide new-ID quota: 120 a minute** (mine, derived, Starting value): three links each at the
  cap. It is what bounds the dedupe table (1.8) and the gates (1.10) however many links come and go.
- **30% of each link reserved for messages** (owner), as a pacing rule: after sending a flare chunk that
  took `t` milliseconds to write, the link sends no further flare frame for `0.43 × t` milliseconds
  (so flares use at most 70% of its measured send time). The message-first rule is in 1.11.
- **Own posts:** nearby 2 a minute (owner), friends 1 a minute (owner, Q1), at most 2 captures a minute
  in all; nearby posts count against the budget.
- **Arithmetic for the worst case.** A maximum flare costs 256,404 bytes on the wire (1.2). 40 of them is
  10,256,160 bytes a minute, 9.78 MiB, an average 171 KB/s on one link. At an assumed 40 KB/s
  Bluetooth rate with the 30% reserve a link can carry 40,000 × 0.7 × 60 = 1,680,000 bytes a minute,
  which is 6.55 maximum flares. So on Bluetooth the budget and cap are ceilings that the radio and the
  pacing rule reach first; only a faster link (Wi-Fi) can approach 40 a minute. Nothing here is measured.
- **What the simulation showed (its assumptions above).** 50 phones at 10% posting reached everyone at
  a budget of 10 to 20. At 500 phones and 10% posting, a budget of 20 gave a median reach of 43%; 80 gave
  98% (so 40 lies between). At 5,000 phones nearly every flare died near where it began at any budget
  up to 80. That is the plan's "many nearby, not everyone". Data per phone was about 5 to 9 MB a minute
  at 20 to 40. One rogue phone inventing 200 flares a minute lowered honest median reach from 97% to
  93 to 94% at caps of 10 to 40, and a cap of 5 collapsed it to 1%. So the cap protects the radio and
  **does not leave honest reach unchanged**. Real figures need phones. Do not claim more.

### 1.8 Dedupe, store and deletion

- **Dedupe entries have three states** and live in memory only, each with its owner and creation time on
  the **monotonic** clock (a wall-clock change cannot shorten retention):
  - *reserved*: created at the `FLARE_WANT` with its owner (1.5), and for an own post when it is made.
    Held only while a transfer or inspection is live (at most 4 phone-wide). **Deleted on any failure,
    timeout, refusal or link closure**, so the flare can be wanted again. A failure from one link also
    adds the ID to that link's failed list (1.5).
  - *received*: complete, hash-checked and inspected.
  - *hidden*: a flare the user hid, or whose poster is hidden, or one that failed a media check.
  - **Retention: 25 minutes from creation** for *received* and *hidden*, and for an own post. Why 25: a
    flare passes the age rule only while `posted at` is at most 20 minutes old, and it may be up to 5 minutes
    in the future when first seen, so no copy can pass the rule more than 25 minutes after the first sighting.
    The media itself is deleted at 20 minutes, earlier if hidden; the entry outlives it.
  - A flare in state *received* or *hidden*, or *reserved*, is never accepted or passed on again.
- **Capacity 4,096 entries (about 100 KB), and the proof does not depend on how many links come and go.**
  Entries are created only by a selected entry (1.5), and selection is limited by the **phone-wide
  new-ID quota of 120 a minute**, which counts selections, not links, and is not reset when a link closes.
  In the 25-minute retention window that allows at most 120 × 25 = 3,000 entries, plus own posts
  (2 a minute × 25 = 50), plus the 4 reserved: **at most 3,054**, under 4,096. Hidden-at-head entries are
  selections too, so they are counted. **No unexpired entry is ever evicted.** If a fault or a clock
  change still fills the table, the engine refuses every new selection (answers busy) until entries
  expire, and reports it; it never admits a flare by forgetting one it holds, so "never accepted twice"
  holds even then.
- **Recovery from another link is best-effort.** If link A's transfer fails, the ID is released and may
  be wanted from a later offer on any link. A different link that offered the same ID while A held it
  was *deferred* (answered busy, or left clear in a status 2 answer; retried up to three times at 5, 10 and 20 seconds), so it can supply the
  flare only if A fails within about 35 seconds; otherwise a later offer is needed. This is stated as the
  honest limit, not a promise.
- **The store is in memory.** A complete flare's media is held in RAM, in a map keyed by flare ID,
  for viewing and forwarding. **Size: the worst case of the owner's numbers is 40 flares a minute for 20
  minutes, 800 flares, 204,800,000 bytes (195 MiB) at 256,000 bytes each.** The cap is the lower of
  195 MiB and a quarter of the app's heap limit (`ActivityManager.getMemoryClass()`, so a 256 MiB class
  holds 64 MiB), counted in bytes (owner answer: a quarter of the heap, oldest deleted first). The count
  includes any cache-folder copy and any copy held by a wedged inspector call (section 3). If full, the
  oldest flare not currently being sent is deleted first, which shortens its viewing time; never a flare
  mid-transfer. So on most phones **a flare can disappear before its 20 minutes** in a very busy crowd; the
  screen says nothing invented about it, and the plan's "many nearby, not everyone" already covers it.
- **Large clips and the player.** Android's players need a file or a data source. The host
  hands the player a read-only view over a copy of the media (5.2 on ownership). If a phone's
  player cannot use that, the app may write the clip to a **cache folder**
  (`cacheDir/flare/`) under these rules, the only ones permitted:
  - file names are random, never the flare ID or the poster's key;
  - the folder is private to Yap, outside the gallery and media scanner (no `MediaStore`),
    and not in the backup set (cache is excluded from Android backup);
  - **never** in the carrier store, the message store, the encrypted database, the
    attachment store or any path the user can browse;
  - the files count against the same quarter-of-heap cap as memory copies;
  - the engine's `Delete` action removes the file; files are also deleted at 20 minutes after
    receipt, when nearby mode stops being active, on "Hide me now", on Enhanced security, and
    **the whole folder is emptied at app start** (so a crash or kill leaves nothing for more than one restart).
- **Deletion at 20 minutes** is Yap's copy only: a screenshot or a "Save to my phone" (owner
  decision, question 1) is out of Yap's hands. Saving writes through the system's normal save
  path only when the user taps the button; Yap never saves on its own.
- **Hidden flares are never passed on** and are not offered. Hiding a flare deletes its media
  and keeps its dedupe entry as *hidden*, so it is not accepted again. Hiding a poster deletes that
  poster's held flares and refuses further ones at the head (1.6). **It lasts 6 hours from the moment of
  hiding** (owner decision Q5); a throwaway key lives at most 6 hours from creation and the receiver
  cannot know when it was created, so six hours from hiding covers the rest of that key's life.
  **The hidden-poster list survives app restarts for those full 6 hours** (owner, after the v3 review). It holds
  **at most 256 entries**, each only the 33-byte throwaway public key and the wall-clock time the hide ends
  (about 10 KB in all). When it is full the entry **hidden longest ago is dropped** to make room; the owner
  approved this eviction, so it is not a defect. Rules:
  - The engine sends `HiddenSave(list)` after every change (a whole, replace-in-full write, at most 256
    entries); the host stores it in the app's private storage, **excluded from backup**, and sends
    `HiddenLoad(list)` at start (5.2). Nothing else about a stranger is ever stored.
  - Entries are deleted at their 6 hours: the engine drops expired entries on load, on every `Tick` and before
    each check, and saves the shorter list. The stored copy therefore holds no key past its 6 hours except
    while the app is not running; the next start drops it first.
  - **Time contract (new 7).** In a running process every hide ends on a **monotonic** deadline
    (`mono_ms`), so a wall-clock change cannot move it. Each save also records the boot count
    (`Settings.Global.BOOT_COUNT`), the monotonic time of the save and, for each entry, its **remaining
    monotonic time** at the save, besides the wall-clock end. At load: if the boot count is the same and the
    monotonic time has not gone backwards, the entry's remaining time is the saved remaining time less the
    monotonic time since the save, so a hide ends **exactly 6 hours from the hide**, whatever the wall clock did. After
    a **reboot** the monotonic clock restarts, so only the wall clock survives: the entry ends at its saved
    wall-clock end, clamped to at most `now + 6 hours` (a bound, not a promise of exactness). The stated limits
    of that fallback: a clock moved back before the reboot makes a hide run longer than 6 hours from the hide
    (never beyond 6 hours from the restart), and a clock moved forward ends it early. The clamp is **not** claimed
    to stop extension. **Owner decision (20 December 2026): accepted.** After a reboot the saved end time is used,
    limited to 6 hours from loading, and a changed clock can end a hide a little early or late.
  - The list is **kept when Flare or nearby mode is switched off and on again**, so switching off and on does
    not bring a hidden poster back. It is cleared, **including the stored copy**, by "Hide me now" and
    Enhanced security (they clear everything, Q3).
- **There is no automatic switch-off.** (The 4-hour timer of earlier versions was removed by the owner, Q4.)

### 1.9 Switches, "Hide me now", Enhanced security and app start

**Inputs (owner decisions).** Four things decide what Flare does, and they are independent:

- `flare_on`: the user's Flare on/off choice. **Stored, default on, kept across restarts until the user
  changes it** (Q4). The first-use notice shows the first time the Flare tab is opened.
- `enhanced`: Enhanced security. While it is on, Flare is off in both modes (Q4, Q2). It **overrides** the
  stored `flare_on` without changing it, and when it is switched off Flare **returns to the stored choice**
  (on if it was on before). This is the owner's answer after the v3 review, not an interpretation.
- `nearby_on`: the existing "nearby messaging" switch. It ends nearby mode only (Q2).
- `internet_on`: the existing "messages over the internet" setting. Friends mode needs it.

**Derived:** `allowed = flare_on and not enhanced`. **Nearby mode is active** when `allowed and nearby_on`.
**Friends mode is active** when `allowed and internet_on`. There is still exactly one nearby switch and one
Flare on/off; friends mode adds no switch.

| Event | Nearby mode | Friends mode (section 4) |
| --- | --- | --- |
| App start | `flare_on`, `enhanced` and the hidden-poster list read from storage (entries past 6 hours dropped, 1.8). Key, store, queue and dedupe gone (never persisted); cache folder emptied. Active if allowed and `nearby_on` | crash reconciliation and the expiry sweep run before anything is shown (4.4); held flares kept to expiry; flares with `off_hidden` stay hidden while Flare is off and are shown if it is on; active if allowed and `internet_on` |
| Flare switched off by the user | stops being active: key, store, forwarding queue and cache cleared; the hidden-poster list and dedupe kept | stops being active: no posting, **pending sends cancelled**, no incoming accepted (kind 9 refused as in 4.5); flares still being received are deleted; held flares, **received and own**, get `off_hidden` **at once, host copies dropped (4.4)**, and stay in storage until they expire |
| Flare switched on | active if `nearby_on` and not `enhanced`; new key | active if `internet_on` and not `enhanced`; flares hidden by an earlier switch-off (`off_hidden`), received **and own**, that have not expired are **shown again** (owner answer; own copies by the vault, 4.4); sends that were cancelled are not restarted; flares individually hidden, deleted or refused stay so |
| "Hide me now" | as the previous row, and `flare_on` is set to off and stored; **everything cleared**, including the hidden-poster list (stored copy too) and dedupe | everything cleared: held and own friends flares deleted, pending sends cancelled, incoming dropped; stays off until the user switches Flare on |
| Enhanced security on | as "Hide me now" except `flare_on` is left as the user set it (overridden, not changed); cannot post | as "Hide me now" except `flare_on` is left as it was; posting disabled, incoming kind 9 refused |
| Enhanced security off | **Flare returns to the stored `flare_on`**: active if it is on and `nearby_on`; new key; nothing deleted is restored. After "Hide me now" the stored value is off, so Flare stays off | active if the stored `flare_on` is on and `internet_on`; nothing deleted is restored (Enhanced security on deleted every held friends flare, so no `off_hidden` flare is left to show) |
| Nearby messaging switched off | stops being active as for a Flare switch-off; the hidden list and dedupe kept | **unaffected** |
| Nearby messaging switched on | active if allowed | unaffected |
| Internet messages setting off | unaffected | no posting; nothing newly queued; held flares stay to their expiry |
| 6 hours after the key was made | key replaced; store kept; own old posts remain for their 20 minutes | n/a |

The Flare switch is shown disabled while `enhanced` is on, as today's settings pattern does. That the
Flare tab, the Flare switch and "Hide me now" are all in the one tab is a UI matter (stage 3).

### 1.10 Receive order, admission and the callback queue

This is the exact order in `MeshHub.Peer.readLoop` for stage 4. It does not change what existing
frames are checked for; it reads the type earlier.

1. Read the four-byte size. `check(size in 1..MAX_FRAME)` as now.
2. Read the one type byte.
3. **If the type is 32 to 36** (and the link is past `HELLO`; before `HELLO` the existing first-frame
   check closes it): first check the size against the table in 1.2 (a wrong length is a fatal framing
   error, **before allocating anything**), then charge the **flare gate**, not the message gate. The
   gate returns one of three verdicts:
   - **`ok`**: this link and the phone-wide allowance both have room.
   - **`linkOver`**: this link has used its **own** allowance. The link is closed: the sender is flooding.
   - **`sharedOver`**: this link is within its own allowance but the phone-wide allowance is used up by
     all links together. **The link stays open and nothing is blamed on it.** The payload is read and
     discarded in 4 KiB pieces from a reused buffer, the frame is not queued, and the host reports
     `Overload(link)` once (a flag, not a queue entry) so the engine cancels that link's active transfer
     and sends `FLARE_STOP` without a strike (1.6).
   If the verdict is `ok` and nearby mode is active, allocate exactly `size − 1` bytes, read them and hand the
   frame to the flare callback queue. If the verdict is `ok` and nearby mode is **not** active, read and
   discard in 4 KiB pieces (no allocation) and continue; the link stays open and the frame still
   costs gate allowance, so an inactive phone is bounded exactly as an active one.
4. **Any other type:** `check(frameBudget.allow(size))` as today, then the existing path
   unchanged. Envelopes, offers and acknowledgements on the same link are therefore never touched by
   a `sharedOver` verdict.

**The flare gate (a new class in a new file, not `FloodGuard.kt`).** Starting values, from the owner's
worst case (Q11), per 60-second window:

| Gate | Per link | Phone-wide, all links |
| --- | --- | --- |
| Frames | 800 | 3,300 |
| Bytes (length-prefix sizes) | 11 MiB (11,534,336) | 32 MiB (33,554,432) |

Arithmetic. *Per link:* 40 maximum flares a minute is 40 × 17 (1 head + 16 chunks) = 680 data frames and
40 × 256,404 = 10,256,160 bytes; at most 30 offers (one per 2 s, 654 bytes at the parser maximum) and
30 wants, and at most 40 stops: 100 more frames and 19,620 + 540 + 600 bytes. Total 780 frames and
10,276,920 bytes (9.80 MiB); the limits give about 3% and 12% margin. *Phone-wide:* the new-ID quota is
120 flares a minute: 120 × 17 = 2,040 data frames and 120 × 256,404 = 30,768,480 bytes; plus 12 links ×
100 control frames = 1,200 frames and 12 × 20,760 = 249,120 bytes. Total 3,240 frames and 31,017,600 bytes
(29.6 MiB); the limits give about 2% and 8% margin. A phone-wide rate this high is a ceiling, not an
expectation (it is 517 KB/s). The message gate (240 frames, 1 MiB) is separate and untouched, and
`FloodGuard.kt` is untouched, so message admission never draws on flare allowance. Flare adds no
effort stamp (owner decision: effort proof only if floods get through).

**The callback queue.** Accepted flare frames go to one queue in front of the flare thread, bounded
at **64 frames and 4 MiB**. If a frame does not fit, it is dropped and the host reports `Overload` for
that link, with the same effect as above. The reader thread never blocks on the queue, so keepalives and
messages on that link are not delayed. Existing envelope handling (`SecureModel` effort stamp and
`FloodGuard.allow()` before envelope work) is not changed.

### 1.11 Message priority and flare writing

**What is wrong today and what stays.** `MeshHub` writes messages through
`ThreadPoolExecutor(2, 2, ArrayBlockingQueue(128))`, and each `Peer.write` holds `synchronized(output)`.
Adding flare writes that take the same lock on the same pool would let two stalled flare writes (peers A
and B) occupy both message workers, so a message to a healthy peer C would wait. The design below
removes every wait on a lock that a flare write can hold. A stalled **message** write can still hold one
worker until the 20-second watchdog closes the link; that is today's behaviour and is left unchanged.

**Design: one write token per peer, which messages try and never wait for.**

1. **The token.** Each `Peer` has a non-reentrant write token (a `Semaphore(1)`) in place of
   `synchronized(output)`. Whoever holds it is the peer's only writer; nothing else touches `output`
   (the `HELLO` is written by the reader thread before the peer is listed, and nothing else can write to
   it until then).
2. **Messages, bounded.** `Peer.send()` first does the in-flight key check and mark (as today, but at
   queueing instead of at writing), then puts the message in a per-peer queue and submits a drain task to the
   existing `writes` pool. The queues are **bounded by frames and bytes: 32 frames and 1 MiB per peer, and
   128 frames and 8 MiB across all peers**, which is today's 128 pool tasks at the 65,555-byte maximum. A
   message that does not fit, or whose drain task is rejected (`RejectedExecutionException`), is **taken out of
   the queue again, its in-flight mark undone, and dropped**: the outbox keeps the ciphertext and retries, as
   today. Nothing refused is kept for a later drain, and a repeat of a key already marked within 10 seconds is
   dropped before it is queued, so retries cannot pile up copies. The drain task loops: `tryAcquire`; if it
   fails, **return at once** (the holder will drain the queue); if it succeeds, write every queued message,
   then release and recheck (rule 3). A message worker therefore **never blocks on a flare write**.
3. **No lost message (release, then recheck).** A submitter queues the message, then tries the token. Every
   holder, message drain or flare writer, ends the same way: **release the token, then look at the queue; if
   it is not empty, `tryAcquire` again and continue, otherwise stop.** If the submitter's try failed, it came
   after its insert and before the holder's release, so the holder's look, which comes after the release,
   sees the message. A flare writer runs the same drain before every flare frame (rule 5) and the same
   release-then-recheck when it finishes.
4. **Flare writes.** A flare frame is written by a **per-peer flare writer**: one task per peer at most,
   on a separate cached pool (so at most 12, the link limit, and a fourth blocked peer cannot starve a
   fifth). The peer has a bounded flare queue of 4 frames, tagged with offer and entry. The writer
   `tryAcquire`s the token **without waiting**; if a message holds it, the writer reschedules itself on
   the existing timer (a 10 ms hand-off, no thread sleeps) and returns its thread. Only the I/O of one
   frame occupies a flare thread.
5. **Message-first.** Before every flare frame the writer checks the peer's message queue and drains it
   first. A message submitted while a flare frame is being written waits for at most the rest of that frame
   (a chunk is 16,399 wire bytes at most, about 0.4 s at 40 KB/s, an assumed Bluetooth rate, not measured)
   and then is written by the flare writer's own drain, not by a worker.
6. **Pacing.** After a flare frame that took `t` ms, the peer's next flare frame is not written for
   `0.43 × t` ms (a timer, not a sleep).
7. **Credits and reports.** The engine may have at most 4 frames outstanding per link (section 5.2). When a
   frame is written the writer reports `Written(link, frame, millis, ok)`; a frame removed before writing
   is reported `Dropped(link, frame)`. Both return one credit.
8. **Flare stall watchdog.** The write records `writeKind` (message or flare) beside `writeStarted`.
   `watch()` closes a link whose **flare** write has run for 8 seconds and whose **message** write has run for
   20 seconds. `watch()` runs every 5 seconds (`scheduleWithFixedDelay`), so a stalled flare write is
   closed between 8 and 13 seconds after it started and a stalled message write between 20 and 25
   seconds. Closing closes the stream, which unblocks the write. Queued message ciphertext is retried through the
   outbox as for any link close.
9. **Cancellation.** `FLARE_STOP` for an entry, hiding it, a link close, Flare switching off or an engine
   cancel removes the matching frames from the peer's flare queue and reports `Dropped` for each; a frame
   already being written finishes or dies with the link.

**Proof against the shared pool and the locks.** (a) No message worker waits on a flare writer or on any
lock a flare writer can hold: it uses `tryAcquire` and returns. So blocked flare writes on A and B leave
both message workers free, and a message to a healthy C is written. (b) A message to A while A's flare
write is blocked is not written (its stream is blocked) but occupies no worker; it is retried through the
outbox when the watchdog closes the link. (c) Flare writes never use the `writes` pool, so they cannot
fill its 128-slot queue. (d) A flare thread is blocked only inside the I/O of one frame, at most one per
peer, so no blocked peer can prevent another peer's flare frame from getting a thread.

**What can be promised, as conditions.** On a healthy link, a message submitted while a flare chunk is
being written waits for at most the rest of that chunk write plus its own write. On a stalled link
the 8 and 20 second rules apply. These bounds are the acceptance criteria for the real-phone trial; they
are not proved by emulator tests.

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
   minutes by Yap and never written to the stores that persist. The one thing kept about strangers is the
   hidden-poster list (1.8): throwaway public keys and times, at most 256, each deleted at 6 hours (owner-approved).
7. "Your friends" mode uses a different route (section 4), so friends-only media is not sent
   over nearby links, on the route policy in 4.2.

This is **not anonymity** (as the plan says and `SECURITY.md` requires). This review made no
assessment of the key, signature or ID cryptography.

## 3. Media container rules and checks before forwarding

Owner decision: the phone's built-in encoders and decoders; no codec library.

**Photo: WebP lossy, with a JPEG fallback (owner decision Q7).** Reasons for WebP first: the engine's
scarce resource is radio capacity, and WebP lossy files are usually smaller than JPEG at the same
visual quality (recalled from upstream reports, **not measured here**; the stage 1 note
measured only AVIF against a JPEG, not WebP); `BitmapFactory` decodes it on every supported Android
version, and re-encoding strips EXIF and location. **The three-phone check of WebP encode size and
time has not been done; it is pending.** Receivers accept container `1` (WebP) and container `3` (JPEG)
for photos.

**The encoder path, valid at the app's minimum SDK (26).** `Bitmap.CompressFormat.WEBP_LOSSY` exists
only from API 30. On API 26 to 29 the only WebP option is `WEBP`, which is lossy below quality 100; from
API 29 a quality of 100 gives **lossless** output, which this wire contract refuses. So:

1. Decode the source, scale so the longest side is at most 1,280, draw the caption (below) and flatten
   the result onto an **opaque** bitmap (`ARGB_8888`, background filled black, `setHasAlpha(false)`), so
   the encoder never writes an alpha chunk or a `VP8X` header.
2. Encode: `if (Build.VERSION.SDK_INT >= 30) WEBP_LOSSY else WEBP`, at quality 80, **never 100**.
   If the result is over 102,400 bytes, lower the quality by 10 and try again, down to 40.
3. Run the structural gate below on the output. A file that fails it (for example a lossless `VP8L`
   on a phone that ignores the quality) or is still over 102,400 bytes at quality 40 counts as a poor
   WebP encoder for this phone.
4. **Fallback:** encode JPEG (`Bitmap.CompressFormat.JPEG`, quality 80 down to 50 in steps of 10), container `3`,
   checked by the JPEG gate below.
   Each format is first tried again at smaller sizes (longest side 1,120, 960, 800, then 640), because a
   very detailed picture can be over the ceiling at 1,280. If that is also over 102,400 bytes the app refuses to post the photo
   and says so; it never sends an oversize or unchecked file.

| Photo rule | Value |
| --- | --- |
| Container 1 | simple lossy WebP: a RIFF `WEBP` file whose first and only chunk is `VP8 ` (no `VP8X`, no animation, no lossless `VP8L`) |
| Container 3 | **baseline sequential, single-scan JPEG** with only the segments listed in the JPEG gate; no EXIF, XMP, ICC or comment, and nothing after the end marker |
| Longest side | 1,280 pixels at most (resized before encoding) |
| Size ceiling | 102,400 bytes (the simulation assumed about 75 KB) |
| Metadata | none: WebP's simple form has no place for EXIF, XMP or ICC, and the encoder is given a decoded bitmap |

**Clip: MP4 (Proposal, needs review).**

| Clip rule | Value |
| --- | --- |
| Container | MP4 (ISO base media), written by `MediaMuxer` |
| Video | exactly one track, H.264 (`video/avc`) or HEVC (`video/hevc`); HEVC where the phone has a hardware HEVC encoder, else H.264 (owner plan) |
| Audio | at most one track, AAC-LC (`audio/mp4a-latm`), mono or stereo, 16 to 24 kbit/s |
| Size | longer side at most 854, shorter at most 480 (either orientation), at most 15 frames a second |
| Length | at most 15 seconds (`duration` field at most 15,000 ms) |
| Video bitrate target | chosen from the length so that the file fills most of the 256,000 bytes: about 100 kbit/s at 15 seconds, more for a shorter clip. Constant bitrate, because Android 12 and later raise a low variable bitrate to a floor that breaks the size ceiling |
| Size ceiling | **256,000 bytes**, whole file. If the encode comes out over it, the app re-encodes once at a lower bitrate (and, if it was far over, a smaller picture), then offers a photo instead |
| Metadata | `setLocation` is never called; receivers refuse a clip whose platform metadata reports a location |

**Sound size is not measured.** The codec notes' 215 to 250 KB estimate for a 15-second clip
used desktop Opus figures. This design chooses AAC (the built-in encoder). **An AAC-on-phone size is
pending measurement**; the 256,000 ceiling is the rule either way.

**Captions (owner decision Q9).** The poster may add a caption in both modes. It is **drawn onto the photo
or clip during the re-encode, not sent as a field**, so the frame format, the header and the manifest do
not change, and the signed media hash covers the picture as drawn.

- At most **80 characters** (Unicode scalar values after trimming), no control characters (a line
  break becomes a space), laid out in one or two lines in a band at the bottom with the system font through
  `StaticLayout` and `Canvas`, scaled to the media width.
- It is drawn **before** the size ceilings are tested, so the ceilings apply to the finished file.
- **Photos:** one extra `Canvas` draw before step 2 above. No other cost.
- **Clips:** the caption must be on every frame, so a captioned clip needs a transcode pass built from
  platform classes only: `MediaCodec` decoder to a `SurfaceTexture`, a `GLES20` pass (via `EGL14`) that
  draws the frame and the caption texture (rendered once with `Canvas`), to the encoder's input
  `Surface`, then `MediaMuxer`. A clip with no caption does not need this pass. **The extra heat and
  time of the pass are unmeasured**; they are a named item of the real-phone codec check. If the pass
  proves too slow, see open question 1.
- Nothing about the caption is checked by receivers, because it is pixels. Text drawn into a picture is
  not moderated by Yap, as with any other content in a flare (section 2).

**Checks before a flare may be forwarded or viewed.** A complete, hash-verified flare goes through two
steps and is held back, not offered, not shown, until both pass:

1. **Engine structural gate (in `flare/`, pure, bounded).** Reads only the first bytes:
   - WebP: the 12-byte RIFF header (`RIFF`, size field equal to the file length minus 8, `WEBP`), then
     the chunk name `VP8 ` and a chunk length that, with padding, fills the file exactly.
   - JPEG (a **whole-file walk**, bounded by the 102,400-byte ceiling, no pixel decoding): starts `FF D8 FF`.
     Marker segments are read one at a time (at most 64) and may be only `APP0` (once, first), `DQT`, `SOF0`
     (once; `SOF2` and every other frame type are refused, so progressive files are not accepted), `DHT` and
     `DRI`, up to **exactly one** `SOS`. After the `SOS` segment the entropy-coded data is scanned byte by
     byte: `FF 00` (stuffing) and `FF D0` to `FF D7` (restart) are allowed and any other `FF xx` is the end
     of the scan. That marker must be `FF D9`, and **it must be the last two bytes of the file**. Any other
     marker there (a second `SOS`, `APPn`, `COM`, `DHT`, `DNL` and the rest), any byte after `FF D9`, a scan
     with no `FF D9`, or a segment length that runs past the file is refused. So metadata is excluded from the
     whole file, not only from a prefix. An encoder that writes anything else (for example an ICC `APP2`)
     fails the gate, counts as a poor encoder and the photo is refused at posting (step 4 above); how common
     that is on real phones is part of the pending three-phone check.
   - Clip: an `ftyp` box first, with a box size that fits.
   No other container parsing, so this is a structural check, not a parser. Any failure: refuse, strike,
   `FLARE_STOP` not needed (the data is already complete), delete, and keep the ID as *hidden*.
2. **Host inspection (bounded platform, off the main thread).** The engine returns
   `Inspect(session, op, flare, media)`; the host answers with typed facts or a failure (5.2). The host
   uses only platform calls: for a photo, `BitmapFactory.Options.inJustDecodeBounds` to read width,
   height and MIME type; for a clip, `MediaExtractor` and `MediaMetadataRetriever` to read the track
   count, MIME types, width, height, duration and location tag. The engine then compares the facts with
   the signed header:

   | Check | Rule |
   | --- | --- |
   | Dimensions | actual width and height equal the header's; orientation rule (longer 854, shorter 480; photo 1,280) |
   | Duration (clip) | actual at most 15,500 ms and within 500 ms of the header's value |
   | Tracks (clip) | exactly one video track of `video/avc` or `video/hevc`; at most one audio track of `audio/mp4a-latm`; nothing else |
   | MIME (photo) | `image/webp` for container 1, `image/jpeg` for container 3 |
   | Location (clip) | no location reported |

   Frame rate and bitrate are **not** verified by this step (the platform does not reliably report
   them); only the size ceiling, the length and the dimensions are enforced. Do not describe them as enforced.
   A failure or timeout is a refusal: strike (a signed header that disagrees with its own media is
   not an honest mistake), delete the media, keep the ID as *hidden*, and never forward. The poster's own
   media goes through the same two steps before it is posted.

**Inspection ownership, cancellation and stale results.** A blocking platform call cannot be interrupted,
so the contract is:

- The host owns **one inspector thread** and a queue of at most 4 requests (the engine cannot ask for
  more: each request holds one of the 4 reservation slots until it is answered, 1.5). Requests run one at
  a time.
- The **3-second deadline starts when the inspector takes the request**, not when it is queued. A host
  timer, not the flare thread, enforces it. On the deadline the host answers the engine with a failure,
  calls `release()` on the retriever or extractor (best effort, it may unblock the call), frees its media
  copy, and marks that thread **wedged**.
- A wedged thread is never reused. The host starts a replacement only while fewer than 2 wedged threads
  exist. **At 2 wedged threads the host stops dispatching: it starts no replacement and takes nothing more from
  its queue.** It tells the engine `InspectorPaused(true)` and answers **every request still queued, at once,
  with `Paused`** (received media, own posts and, on the other worker, thumbnails). On `Paused` for a received
  flare the engine releases the reservation, deletes the media copy, adds no strike and does not mark the
  flare hidden, so it can be wanted again later; an own post is refused with "try again shortly"; a thumbnail
  shows its placeholder and the flare is not rejected. While paused the engine selects no new offer entries
  (answers busy) and accepts no own post. When a wedged thread returns, the host sends `InspectorPaused(false)`
  and resumes. So there are never more than 2 wedged threads and one live one (at most 3), and **the media held by
  wedged calls is at most 2 x 256,000 bytes, counted in the store cap (1.8) until each call returns**, because a
  timeout cannot free a copy a running call still owns. A hostile file that wedges the decoder slows Flare
  down and does not accumulate workers, queued work or memory.
- Every request carries the **session** (a number the engine increments on every switch-on,
  "Hide me now", Enhanced security and nearby-mode stop) and a unique **operation number**. A result
  whose session or operation the engine no longer holds (late success after the timeout, or after a hide,
  a switch-off and on, or a deletion) is ignored, and the host frees any copy it made. Nothing is
  resurrected, delivered or forwarded from an ignored result.
- Thumbnail and playback requests follow the same rule: tagged with the session, the flare and an
  operation number, run on a separate worker with a queue of 8 and the same two-wedge limit (the same stop
  at 2, the same `Paused` answers, its own count of held copies), and a result
  is shown only if the tile still holds that session and flare. `Delete` invalidates both, and the host
  must drop copies and cache files in answer (`Release`, 5.2).

Only after step 2 passes does the flare become *received*, enter the forwarding queue (taking its
snapshot, 1.7), and appear in the feed.

**Decoder failure at view time.** When a viewer or thumbnail asks the platform to decode and it fails
(a codec the phone lacks, bad data, a timeout of 5 seconds for a thumbnail):

- the tile shows "Can't play this clip here" (owner plan wording);
- the host sends `Reject(session, flare)`: the engine deletes the media, purges the cache file and the
  playback copy (the engine's `Delete` action, 5.2), keeps the ID as *hidden*, and removes the flare from
  the forwarding queue if it was still there;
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
attachment design (question 16, A, after its own review); **uploaded once per friend for v1, one friends
flare a minute** (Q1); lasts 24 hours (question 14, B); all friends or chosen friends
(question 13, B; see below); **replies only on friends' flares** (Q9); notifications like messages (question 6). Posting limit: nearby 2 a minute,
friends 1 a minute, 2 captures a minute in all.

**Chosen friends (31 December 2026).** The owner chose option B of question 13, chosen friends, on
31 December 2026. This replaces "A to start". Where this document says a flare goes to "every friend",
read "every friend it was posted to". The rules:

- `flare_post` takes an optional `to`: a list of contact IDs as the engine's view gives them
  (`contacts[].id`). Absent or JSON `null` means every friend. A list means exactly those friends and
  nobody else.
- Anything else is refused whole and never read as "every friend". An empty list: "Choose at least one
  friend." A value that is not a list, an entry that is not a string, or an ID that is unknown, retired or
  otherwise not a current friend (paired, ready and not a hidden record): "One of the friends you chose is
  no longer available. Choose again." The refusal names nobody.
- Repeated IDs count once. A list of more than 256 entries, repeats included, is refused with the second
  message before it is read.
- `to` is checked before the media is prepared, so a refused post leaves no own copy, row or job and does
  not start the one-a-minute wait. It is checked again when the job is made.
- The job's friends are fixed at posting. Someone added later never receives the flare.
- Nothing else changes: the rate and job limits, sizes, 24-hour life, encryption, round-robin sending,
  cancelling and the own copy. The wire format is unchanged and no envelope carries a list or count of
  recipients. The relay sees the same pattern as in 4.6, for fewer friends.

This section is for the **friends work item**, a separate piece of work from the mesh stages and
from the real-phone trial (plan stage 5). It needs the owner's approval for protected files (5.3).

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
- `endpoint/src/vault.rs`: `prepare_attachment` (kinds 1 to 3 only, one contact, a new key per call);
  `apply_event` decodes the manifest with `Yam1::decode` and admits it; a piece for an unknown
  attachment goes to `early.<chat>.<id>.<offset>` rows, `<chat>` being the event's `contact` string unchanged
  (at most 40 in all, kept one hour, `EARLY_KEEP_MS`); `drain_early(chat, id, hex)` writes and deletes only that
  chat's rows when that chat's manifest is admitted; `write_piece(chat, ...)` reads the stored owner with a fallible
  query and writes only if it equals `chat`; chat-less rows from before item A are deleted at open (after
  `Store::recover`). `write_piece` and `open_attachment` decode the stored manifest again with `Yam1::decode`.
- `endpoint/src/attachments.rs`: the file lifecycle (admit, write ranges, finish, publish,
  delete, crash recovery, quotas), keyed by a 16-byte attachment ID.

**What friends flares add (all Proposal, needs review). The design adds no new manifest kind and changes
no existing decoder**, so the three vault decode sites keep working on the stored manifest unchanged.

1. **A flare's manifest is an ordinary `Yam1`.** A flare photo is kind `1` (photo) and a flare clip is
   kind `3` (file), both `CLASS_SMALL`. Field contract, checked by a new function
   `check_flare_manifest(&Yam1)` in `core/src/attachment.rs` (additive; `Yam1::encode`, `decode` and every
   existing test are untouched): thumbnail empty; voice length 0; name empty; MIME exactly `image/webp` or
   `image/jpeg` with kind 1, or exactly `video/mp4` with kind 3; plaintext size 1 to 102,400 for a photo and
   1 to 256,000 for a clip; `equations_hold()`. A 256,000-byte clip is 4 segments and 256,064 encrypted bytes
   (64 tag bytes), so 5 pieces of up to 61,440; a 102,400-byte photo is 2 segments, 102,432 encrypted bytes,
   2 pieces. The segment and piece rules of attachments-v1 are unchanged.
2. **`YEP1` kind `9` (next free; check again when built):** the body is **`posted at` (4 bytes, seconds since
   1970, big-endian `u32`) followed by the manifest exactly as `Yam1::encode` writes it.** Parse: require at
   least 5 bytes, read the prefix, pass the rest to the unchanged `Yam1::decode` (which still refuses
   leftover bytes), then `check_flare_manifest`. Pieces use the existing kind 6. (Version 2 put eight bytes
   after the manifest and a separate prefix decoder; both are gone. The second timestamp is carried by the
   envelope header, 4.4.)
3. **Receive dispatch (`engine.rs`).** The kind match gains `9` beside `5`: it runs the checks of 4.4 and 4.5,
   emits the existing `manifest` event with an extra field `"flare":{"posted":<seconds>,"expires":<ms>}`,
   writes **no `StoredMessage`** (so a flood of flares cannot use up the 512 history rows or the
   `messages.len()` check), and records the flare in the `flares` record list in `State` (4.4). Receipts, the
   `texts` dedupe record and the cached-receipt path are the same as kind 5. `is_data` gains 9.
   **History check (v11, new 1).** Today the receive path refuses a kind 5 or kind 6 envelope when
   `messages.len() >= 512`. A kind 9, and a kind 6 piece of a known flare (class 1, 4.4), **do not apply that check**:
   they add no history row, so a full history neither refuses nor delays them. They keep every other check (the
   `texts` budget of 4.3, `control_count() < 32` and the flare limits). A kind 6 piece of an unknown attachment
   (class 2) and every ordinary attachment keep today's checks unchanged, history check included, so ordinary
   attachment policy does not change; a refused early piece is retried by its sender.
4. **Send (`engine.rs`, `vault.rs`).** `send_flare` mirrors `send_attachment` for one friend (same
   checks **except `messages.len() < 512`**, which it does not apply because it adds no history row (v11, new 1); it
   checks the outbox limits only, 4.3; manifest as kind 9, pieces as kind 6) with a route and an expiry (4.2, 4.4), and creates
   **no `StoredMessage`**. In the vault, a new op `prepare_flare` calls the existing `prepare_attachment`
   **once** for the whole flare (with `keep_on_failure`, 4.4 "Deletion paths"), under a chat ID that no real contact can have (`flare.own`), so the
   file is encrypted once, stored once as the poster's own copy, and is the single prepared media object
   that the fan-out job (4.3) reads. Its quota charge is the poster's own copy and is released with it. **One owner
(v9, new 2):** the own copy belongs to its own `flare_items` row (chat `flare.own`); a fan-out job and each
`send_flare` call only **read** it, and none of them can delete it (4.3 "Failure of one friend", 4.4).
5. **Playback.** `attachment_get` (`open_attachment`) works on a flare unchanged, because the stored manifest
   is a plain `Yam1`; it additionally refuses a flare whose expiry has passed (4.4).
6. **Name and avatar** are the poster's real ones, shown by the chat the friend already has.
   No throwaway key, flare ID or signature is used in this mode; the end-to-end session
   authenticates the sender.

### 4.2 Route policy: friends flares never reach the mesh

"Reuse the attachment path" is not enough, because that path **is** offered to the mesh today
(section 0, fact 4): `sync_outbox` copies every engine row into `outbox`, which `mesh.rs` offers from.

**Rule: every envelope that belongs to a friends flare is `internet`-routed.** That means the kind 9
manifest envelope, every kind 6 piece of a flare, every retry of either, and the receipts for them,
**with one stated exception** (below).

1. **Engine (`endpoint/src/engine.rs`).** `Pending` gains `route` (`0` any, `1` internet) and `flare`
   (the 16-byte flare ID, empty if none), both `#[serde(default)]` so they are saved in the snapshot and
   survive a restart. `queue()` takes both. `send_flare` queues its manifest and pieces with route 1.
   `Accepted` (the stored receipt record) also gains `route`, set when the receipt is made, and
   `cached_response()` queues the stored bytes **with that route**, so a receipt regenerated after a
   duplicate delivery or a restart is routed as the first one was. The receipt is made with route 1
   when the message is a kind 9, or a kind 6 piece whose attachment ID has a **flare record** (4.4), whether
   that flare is live, hidden, deleted or refused. A record outlives the flare's media, so a piece that first
   arrives after the flare was hidden or deleted is still classified, and its receipt, and any later
   regeneration of it by `cached_response`, stays internet-only.
   `NewOutbox` gains `route`; `take_new_outbox()` copies it from `Pending`; `pending()` adds
   `"route":"internet"` to each such packet.
2. **Vault (`endpoint/src/vault.rs`).** `sync_outbox` partitions the new rows: route 0 goes to `outbox` and
   `outbox_state` exactly as now; route 1 goes to a new table `outbox_internet` (`relay_key` primary key,
   `chat_id`, `message_id`, `created_ms`, `expires_ms`, `envelope`; no copy counters, since the mesh
   never spends them). The pass that deletes rows the engine no longer lists runs over **both** tables
   against the same `kept` key set. `fill_pending` reads the table named by the packet's route, so a
   restored `Pending` (bytes are not saved in the snapshot) is refilled from the right place.
   `Store::attach(... Flavour::Outbox)` in the mesh code never reads `outbox_internet`, so such a row can
   never be listed in an `OFFER`, never be given a stamp and never be sent.
3. **Host (`SecureModel.pump()`).** For a packet with `"route":"internet"`: no effort stamp, no
   `mesh_stamp` call, offered only to the internet route (`nostr.offer`). This is defence in depth
   in case parts 1 and 2 fail.
4. **Native (`native/android`).** No new call; `pending`, `mesh_stamp` and `mesh_offer` already follow.
5. **Receive side.** Nothing in the honest sending path enters the carrier store. **This is a statement
   about what an honest phone sends, not an enforced boundary on arrival:** a modified sender could put a
   flare envelope on the mesh, and the receiver would treat it as any envelope. Section 4.2 does not claim
   inbound carrier enforcement.

**The stated exception.** A piece can reach a friend's phone before its manifest (they are separate
envelopes). Until the manifest has arrived the receiver cannot know the piece belongs to a flare, so the
receipt for that early piece (class 2, counted and bounded in 4.4) is made with route 0 and **may travel on the mesh**. It is an encrypted
receipt of an opaque envelope ID and carries no media or key. This is the one case. The route is fixed when
the receipt is made and is not changed by a later reclassification; **capacity is a separate matter**: a class 2
receipt is charged to the same 32-control share as a flare receipt (4.3, 4.4). The alternative of
sending pieces only after the manifest's receipt was rejected: it would need the poster's phone to be
online for the second step, and today's design lets relays hold everything up front.

**Test (6.3):** with internet **and** nearby messaging both on, post a friends flare to a contact
who is also a nearby link. Over the whole send, retry, restart and receipt-regeneration cycle, the fake
mesh link must see no `OFFER` entry whose key is a manifest or piece envelope of the flare, no `ENVELOPE`
carrying one, and the mesh `outbox` table must contain no flare row. The **receipts for early pieces**
(delivered before the manifest) are the only flare-related envelopes the test allows on the mesh, and it
asserts that they are only those; every other receipt must stay off it, **including the receipt for a piece
that first arrives after its flare was hidden, refused or evicted for room (the record survives to the wire
expiry), and receipts regenerated after a restart**. A control run with an ordinary
attachment must still appear on the mesh as before (no regression).

### 4.3 Sending to many friends: fan-out, back-pressure and cost

**Posting and rate.** One friends flare a minute (owner, Q1), at most 2 captures a minute in all. At most
**4 fan-out jobs** may be unfinished at once; a fifth post is refused with "wait for your last flare to
finish sending".

**Cost, as an estimate.** Encrypted once, but uploaded once per friend: each friend receives 1 manifest
envelope and `ceil(encrypted size / 61,440)` piece envelopes. For a maximum clip (256,064 encrypted bytes)
that is 5 pieces and about 256 KB of piece bytes per friend; for a maximum photo 2 pieces and about
102 KB. For 64 friends (the supported contact limit, below): about 16.4 MB (clip) or 6.6 MB (photo) of
encrypted piece bytes, **before** session and envelope overhead, event encoding, relay fan-out and
retries, none of which has been measured. Over Tor to public relays this is slow and the attachments
proposal notes relays may refuse envelopes near 80 KB. These are estimates, not measurements, and the
friends work item must measure them before release. A shared download (one upload, many keys) is for later
if real use shows the cost (owner, Q1).

**Limits that decide the design.** `State::check()` allows **at most 64 contacts**, so 64 is the real
maximum number of friends. The outbox holds 512 rows, of which data rows are limited to 448
(`text_count() < 448`) and control rows (receipts) to 64. A friend costs `1 + pieces` data rows (up to 6).
Because flares create no message rows (4.1), they do not touch the 512-message history limit, and **that limit is not
a Flare capacity limit** (v11, new 1): `messages.len() < 512` counts history, not outbox rows, and receipts cannot
free it. Flare capacity is only the 512 outbox rows, the 448 data rows and the 224-row Flare allowance, all of which
receipts and sent messages do free. With 512 delivered ordinary messages and an empty outbox, a flare queues and
completes, and no ordinary history is deleted.

**Accounting, kept separate.**

| What | Limit |
| --- | --- |
| Outgoing data rows held by friends flares | 224 (half of 448; Starting value), so ordinary messages always keep 224 |
| Outgoing rows overall | the existing 512 outbox and 448 data-row limits still apply first; the 512-message history limit does not apply to Flare (above) |
| Incoming receipts for flares and unclassified pieces | a kind 9 envelope or a kind 6 piece of class 1 or class 2 is accepted at first receipt, and its receipt **regenerated** by `cached_response`, only while `control_count() < 32` (half of 64), **whatever the receipt's route**, so ordinary receipts keep at least 32 rows; a refused envelope is retried by its sender. The test uses the record's class at that moment: a piece reclassified as ordinary (class 0) is thereafter tested as any ordinary piece |
| Flare and unknown acceptance records (`texts`) | class 1 (flare) and class 2 (unclassified piece) records together at most **2,048** of the 4,096 (Starting value, half), held to the wire expiry whether or not the media is hidden or evicted; class 2 at most 1,024 phone-wide and 128 per contact; ordinary messages always keep 2,048. Past a limit the envelope is refused without acknowledgement (4.4). Own posts have no `texts` record |
| Attachment slots (`Store::admit`: 8 incomplete per chat, 64 per phone) | **flare share at the vault:** at most 32 incomplete flares phone-wide (received and own) and 4 in one friend's chat; ordinary attachments keep at least 32 phone-wide and 4 per chat. Checked by the vault before the intent row (5.3); a flare refused here is refused and acknowledged as "no room", and no ordinary attachment is deleted to admit one |
| Attachment bytes | flare files (incomplete and held, received and own, found through `flare_items` and chat `flare.own`) at most **one quarter of the attachment space limit**; ordinary attachments keep three quarters. An own post that would pass it is refused with "wait for flares to expire" |
| History rows | none: flares create no `StoredMessage` |
| Unfinished fan-out jobs | 4 |
| Incoming flares held | 8 per friend, 64 in all (4.4) |

**Incremental, fair fan-out (engine, one job per flare).** The job holds the friend list in a fixed
round-robin order and a state per friend: *waiting*, *in flight* (rows queued, with the time of the first
send attempt), *done* (receipt for the manifest and all pieces), *unconfirmed*, *skipped*.

- The engine reports `flare_next(now)`: the next *waiting* friends, in order, while the 224-row allowance
  and the global limits leave room for each friend's rows. The vault (which holds the file) supplies the
  manifest and pieces and the engine queues that friend's rows (`send_flare`). **Not enough room is
  temporary back-pressure: the friend stays *waiting*** (the same rule applies when a row limit is met while
  queuing: see "Failure of one friend" below). A friend that is not ready, or whose encryption
  fails, is **skipped** for this flare and counted; that is permanent for this flare.
- A friend's rows leave the outbox when their receipts arrive (*done*). **A friend who has not
  acknowledged within 10 minutes of the first send attempt becomes *unconfirmed*:** their rows are removed
  so the room is reused, and no more retries are sent. The envelopes already offered to relays stay there
  until their expiry, so an offline friend can still fetch the flare later; only Yap's own retrying stops.
  The 10 minutes count only while the internet setting is on and an attempt has been made, so a poster
  who is offline does not run the clock down.
- **One scheduler serves all unfinished jobs.** It visits the jobs in the order they were posted and
  takes one waiting friend from each per turn (round-robin across jobs, then across friends), while the
  224-row allowance has room. The allowance is shared by the four jobs; ordinary messages are not in it.
- **Bound for the worst case.** Four jobs of 64 friends, every friend offline, with maximum clips: each
  friend needs 6 rows, so 224 rows hold 37 friends, and 4 x 64 = 256 friends need
  ceil(256 / 37) = 7 waves of 10 minutes; the last friend starts about 60 minutes after the first wave
  begins, counting only time with the internet setting on. A friend still not started **2 hours** after
  its job was posted becomes *unconfirmed* ("not sent") and is never sent: the delivery is best effort, and the
  envelope's own 24-hour expiry would end it anyway. One failing friend does not stop the others.
- **Failure of one friend, and who owns the shared source (v9, new 2).** The poster's own copy is one object with
  one owner, its `flare_items` row; the job borrows it. `send_flare` returns one of two typed
  failures (an additive result type; `send_attachment` keeps its plain error). **A permanent failure** (an
  encryption error, a friend who is not ready or no longer a contact, a read of the file that fails after the file
  has gone, a friend reached at or after the flare's expiry) is handled for that friend only: the engine drops that
  friend's staged rows, so nothing of theirs is left half queued, marks them *skipped* and carries on. **A capacity
  failure (v10, new 2)** (the 224-row allowance, the 448 data rows or the 512 outbox rows is met while queuing,
  for example because ordinary messages took the room between `flare_next` and the call; the 512-message history
  check is **not** one of these, 4.1) is **not** a failure of
  that friend: the engine drops the friend's staged rows, leaves them *waiting*, keeps the shared source and the
  job, and tries again at the next scheduler turn once receipts or sent messages have freed rows. It is saved with
  the job, so a restart changes nothing. Only the 2-hour not-started rule above ends it, as "not sent". **It never deletes,
  resets or releases the shared attachment, its quota charge or the own row**, so friends still *waiting* read the
  same file and the poster keeps viewing it until `E`. The own copy is removed only by (a) **abandoned creation**: the
  op order is: check the 4-job limit, then `prepare_flare` (own row not `live`), then create the job and store the
  snapshot with the row set `live` in the same transaction; a failure or crash before that commit leaves a row
  that is not `live`, which the pre-recovery pass and the sweep roll back (4.4); and (b) the **own-copy deletion
  policy**: expiry `E`, the poster deleting or hiding it individually, "Hide me now", Enhanced security. Each of
  these **cancels the job first, in the same step**, before the cleanup runs, so no waiting friend ever reads a
  removed file. The last reader needs no count: when the job has finished or been cancelled nothing reads the
  file, and the own row waits for `E` or the policy. A friend whose read of the file fails after the file has
  gone is skipped.
- The progress shown is "n of m friends" with *unconfirmed* and *skipped* counted separately.
- **Cancellation:** the user may cancel; rows whose first attempt has not happened are removed, rows already
  offered stay until their hold ends (the relay copy cannot be recalled).
- The job lives in the engine's state, so it survives the app being stopped; its friend list and
  states are saved with the job itself (not in the received-flare list, 4.4).

### 4.4 Expiry, storage and restart

**Clock types and conversions.** The engine's clock and all stored times are `u64` milliseconds; the wire
`posted at` is a `u32` of seconds (valid to 2106). Conversions: wire to engine `posted_ms = u64::from(posted_s) *
1000` (cannot overflow); engine to wire `posted_s = u32::try_from(now_ms / 1000)`, and a poster whose clock does
not fit refuses to post. Every addition is `checked_add`; an overflow refuses the body.

**The envelope carries the expiry.** Every envelope of a friends flare (manifest and pieces, for every friend,
however late the friend is queued) is made with `expires_ms = posted_ms + 86,400,000` exactly, through a new
expiry argument to the engine's `encrypt`. That is never more than 24 hours after the envelope's own
creation (`MAX_LIFETIME_MS`), because the envelope is made after `posted at`. A job that reaches a friend at or
after that time skips them. The existing receive check `header.expires_ms > now` then refuses **any**
envelope of the flare, including a late piece that was never seen, once the flare has expired, before
anything is decrypted or stored.

**On receipt of a kind 9**, with `now` the receiver's clock in milliseconds:

- refuse if `posted_ms > now + 300,000` (more than 5 minutes ahead), as `MAX_FUTURE_SKEW_MS`;
- refuse if the envelope's `expires_ms` is not exactly `posted_ms + 86,400,000`;
- the **local expiry** is `E = min(expires_ms, now + 86,400,000)`, so a badly set poster clock cannot make a
  flare live longer than 24 hours here;
- refuse if the policy is off (4.5), the friend already holds 8 flares and the new one is older than all of
  them, or the store has no room; otherwise, if the friend holds 8, the oldest of theirs is deleted first
  (and its record becomes `deleted`, below);
- a manifest refused for any of those reasons is still **acknowledged** (so the sender does not retry for 24
  hours), gets a **flare record** in state `refused` (below) and that chat's early pieces for the ID are purged.
  The one exception is an ID collision with an ordinary attachment, which gets `Collision` instead (below) and no
  flare record;
- **a manifest that finds the flare acceptance quota full (2,048 records, below) is neither stored nor
  acknowledged and gets no record**: the sender retries until space returns or the envelope expires.

The poster's own copy uses `E = posted_ms + 86,400,000` from their own clock.

**Where the truth lives.** Three records, written in this order for a received flare.

1. The vault's **`flare_items`** table: `attachment_id`, `expires_ms` (local `E`), `state` (`pending`,
   `live` or `deleting`) and a `hidden` flag. It is the list of what to delete. For a received flare the
   vault **inserts the row as `pending` and commits it before the attachment is admitted** (the manifest
   gives the ID before `Store::admit` runs); `live` is set in the same transaction as the snapshot. For
   the poster's own copy the marker is the dedicated chat `flare.own` that `prepare_flare` uses (4.1), so
   an own flare file can always be told from any other attachment even before it has a row.
   **The ownership lookup (v7, new 1).** The vault gets one new function, `attachment_owner(id) ->
   Result<Option<Owner>>`, where `Owner` is the stored chat and the SHA-256 of the stored manifest bytes. It runs
   `SELECT chat_id, manifest FROM attachments WHERE attachment_id=?` through the store's existing connection
   (`Store::conn` is public) and uses `.optional()`, so **a database error is an `Err` and only a successful query
   with no row is `Ok(None)`**. `Store::state` is not used for any ownership or absence decision, because it turns
   every error into `None`. `attachments.rs` is not changed for this.
   **Ownership rule.** The vault takes the intent row only under its serial step, and only after
   `attachment_owner(id)` returns `Ok(None)`: no attachment with that ID exists in any chat.
   - `Err`: nothing is written, the manifest is not acknowledged and the outcome is `Failed` (the sender retries).
   - `Ok(Some)`: the ID is taken. The flare is **not** admitted: no row, no file, no change to the existing
     attachment or its quota. The vault never deletes the existing attachment, whatever its chat. The outcome is
     `Collision` (below) if the stored chat is **the sender's own**, so the contact's ordinary attachment keeps its
     progress, and `Refused` if it is another contact's, so the sender's later pieces for that ID are dropped under
     the sender's own (contact, ID) key.
   The intent row stores the chat (the contact) and the SHA-256 of the manifest bytes. A file is only ever
   deleted for a row whose stored attachment has the same chat **and** the same manifest hash, so recovery can
   never delete an attachment this flare did not create.
   **Failure after the commit (v7, new 1 and new 2).** `Store::admit` commits the attachment row and the quota
   counter and only then creates and syncs the staging file (`attachments.rs`), so an error does not prove that
   nothing was created. The vault never removes the intent row on the strength of an error. After **any** `admit`
   result other than `Ok` (including `Duplicate`), it calls `attachment_owner(id)` again, still inside the serial
   step:
   - **`Err`**: the vault cannot tell. The intent row **stays** (`pending`), the outcome is `Failed`, nothing is
     acknowledged, and the open sweep and the periodic sweep repeat the lookup until it succeeds;
   - **`Ok(None)`**: `admit` failed before its commit (for example `NoSpace` or a slot limit). Only now is the
     intent row removed and the flare refused and acknowledged as "no room";
   - **`Ok(Some(owner))` with the intent's chat and manifest hash**: it is this flare's. The vault runs the cleanup
     below, and only after that finishes (or the flare row is `deleting` with the store owning an outstanding deletion) refuses the flare and
     acknowledges it as "no room";
   - **`Ok(Some(owner))` with a different chat or hash**: it is not this flare's (it cannot be, because the
     precheck found none, but the check is made rather than assumed). The vault removes the intent row only,
     touches nothing else and returns `Collision` (stored chat is the sender's) or `Refused` (another chat), as above.
   **Cleanup through the merged store deletion (v7 new 2, rewritten in v12 new 1).** Item B is merged (`7413afc`).
   `Store::delete(id)` marks both the staging and the final name, tries **both**, counts only not-found as removed and,
   when both are gone, removes the attachment row, the marks and the one quota charge in a single transaction and
   returns `Ok`. If either removal fails it returns `Err::Io` and **keeps** the row as `Deleting`, both marks and the
   whole charge; a repeated call on that row is safe. `Store::recover` retries every `Deleting` row at open (a failure
   never stops start-up, and its orphan walk never removes a file that a row or a mark still names), and
   `Store::retry_deleting` retries 16 rows a call for a later periodic caller (item B2, not built). **A row therefore
   leaves the store only after both files are gone, and an absent attachment row means both are already removed.**
   The vault does no file work of its own for a flare. A name it removed or moved would read as not-found to the
   store, which counts that as removed and would release the charge while a file still existed. The store owns the
   files and the charge while its row exists; the vault records the amount, asks the store to finish and waits. A
   database or ownership error stays distinct from an unlink failure, and the owner checks stay fallible:
   1. read the row's `charged_bytes` with `attachment_owner` and a fallible query; on `Err`, stop and keep the intent
      row (retry later);
   2. in one transaction, set the `flare_items` row to `deleting` and store the charge in it (`cleanup_bytes`). From
      here the amount owed is tracked even if the process dies;
   3. call `Store::delete(id)` **only if** `attachment_owner(id)` returns `Ok(Some)` with this flare's chat and
      manifest hash; `Ok(None)` skips the call (see "Resuming" below);
   4. act on the result of the call:
      - `Ok(())`: the store has removed both files, the marks, its row and its charge. The vault deletes the
        `flare_items` row and releases `cleanup_bytes` in one transaction;
      - `Err(Err::Io)` (an unlink failure): **option (a), chosen.** The flare row **stays `deleting`**. The store keeps
        its `Deleting` row, both marks and the charge and owns the outstanding deletion. The vault removes, renames and
        moves nothing, drops no row and releases nothing. It asks again at the next sweep (a repeated `Store::delete`
        is safe) and at every open, where `Store::recover` has already retried the row;
      - `Err(Err::NoSuchAttachment)`: re-check with `attachment_owner` and treat it as absent only if that now
        succeeds with no row;
      - `Err(Err::Db)` or any other error: it says nothing about the files. Keep everything, change nothing and retry
        at the next sweep or open.
   **Why (a) and not (b).** Option (b) would let the vault go on to its own removal or hold folder after `Err::Io`
   while the store's row and marks remain. That puts two owners on one file: a name the vault moved or removed is
   not-found to the store's next retry, which then drops its marks and releases its charge while a file may still
   exist; and a vault removal racing the store's retry has no safe order. (a) has one owner, needs no hold folder, no
   `cleanup` state and no saved filenames, and cannot stop open, because the store's orphan walk skips named files.
   **Resuming (v8 new 2, v12 new 1).** A crash right after `Store::delete` returned `Ok` leaves a `deleting` flare row
   and no attachment row. A repeat always begins with `attachment_owner(id)`:
   - `Ok(None)`: the attachment row is gone, so the store finished and both files are removed. Skip `Store::delete`;
     delete the flare row and release `cleanup_bytes` in one transaction. The vault does no file work;
   - `Ok(Some)` with this flare's chat and manifest hash: call `Store::delete` and act on its result as in step 4;
   - `Ok(Some)` with a different chat or hash: never call `Store::delete` for it. The flare row alone is removed and
     its `cleanup_bytes` released, because nothing of Flare's remains;
   - `Err`: keep everything, change nothing, retry at the next sweep or open.
   **How the share counts it (v12 new 1).** The flare byte share (4.3) is computed from `flare_items` alone and counts
   each flare row once: its stored size while it is live, its `cleanup_bytes` once it is `deleting`. The store's
   per-chat charge for the same attachment belongs to the store's own counter of everything in use, of which the flare
   share is the part that belongs to flares. The two are **never added**, so the bytes are counted once in each, as
   they are today. Neither is released early: the store releases its charge in the transaction that removes its row,
   after both files are gone, and the vault releases `cleanup_bytes` only after it has seen `Ok(())` or `Ok(None)`. A
   crash between the two leaves the flare row counting for a little longer, so the share can be overstated for a
   moment and is never understated. While a row is `deleting` the flare is never served, listed or counted as a
   flare, and the byte share bounds how many outstanding deletions there can be.
   After `admit` returns `Ok` the vault sets `owned` on the row in the step's transaction.
   **Where this runs.** `apply_event` returns `()` and runs after the snapshot and view are prepared, so it
   cannot report an outcome, and its ordinary manifest arm stays unchanged. Kind 9 manifests are handled by a new
   vault function, `admit_flare`, called from `Vault::step` for each kind 9 manifest event **before** the snapshot
   is stored and the view is built. It runs the lookup and precheck, the flare share check (4.3), the intent row,
   `admit`, the drain below and the rules above, and returns for each ID `Admitted`, `Refused`, `Collision` or
   `Failed`. The vault passes the result to the engine (`flare_outcome`), before its snapshot is stored:
   `Refused` sets the record to `refused`; `Collision` is handled as in "ID collision with an ordinary
   attachment" below; `Admitted` changes nothing. For `Failed` (a lookup or storage error that left a decision
   or cleanup unfinished) the step returns the error without acknowledging, so the sender retries and the sweep
   finishes whatever was left.
   **The early-piece drain (v7 new 3, v8 new 3).** After a successful `admit` and `owned`, and still inside the serial
   step, `admit_flare` does what item A's `drain_early(chat, id, hex)` does but without deleting (`read_early`, below), with `chat` the authenticated contact string of the
   envelope (the same value the engine puts in the event's `contact` field) and the ID from the plain manifest. It
   does this **before** the outcome is returned, before the snapshot is stored and before the view is built, and the
   intent row stays in force throughout. Only that chat's early rows are read; another chat's rows with the same ID
   are untouched.
   **The drain copies, it does not consume (v8, new 3).** The early rows were acknowledged to the sender in earlier
   committed steps, and an exact replay is answered from `cached_response` without a piece event, so they are the
   only copy. For a flare the drain therefore **reads the rows and leaves them in place**, writes them through the
   fallible helper below, and deletes them in **the same transaction that sets the row `live` and stores the
   snapshot**, and not before. (Item A's `drain_early`, now merged, keeps its deleting behaviour for ordinary attachments; the flare
   path uses a read-only variant of the same query, `read_early(chat, id)`, in the same file.) Until that commit, a
   failure, a crash or a failed snapshot can be rolled back by the cleanup above without losing any acknowledged
   piece: the retried manifest finds the same rows and drains them again. The one-hour keep of early rows and the 40-row
   limit are unchanged, so a retry after an hour has the pre-existing limit of 4.4 and nothing more.
   **A fallible helper (v8, new 3).** The flare path does not use `write_piece`, which returns `()` and hides every
   error. A new `write_flare_piece(chat, id, offset, total, piece) -> Result<PieceResult>` does the same checks
   (stored chat equals `chat`, total equals the manifest's encrypted size) and returns `Written`, `Complete` (the
   file is published), `Dropped` (a failed check, nothing written), `WholeFileFailed` or `Err` (any storage error).
   When `complete(id)` becomes true the vault runs the whole-file check **itself, on the staged bytes, before it calls
   `Store::finish`**; only if it passes does it call `finish`, whose own check then passes, so `finish` never reaches
   its internal `reset` or `delete` for a flare. If it fails, the result is `WholeFileFailed` and the vault runs the
   cleanup above at once (no second try: a flare has one chance). Later pieces after admission use the same helper.
   Results:
   - **drain writes some pieces, flare incomplete**: the outcome is `Admitted`; the row becomes `live` with the
     snapshot, the early rows that were drained are deleted in that transaction, and later pieces arrive normally;
   - **drain completes and publishes the flare**: the outcome is `Admitted`; the row becomes `live` and the early
     rows are deleted in the same transaction as the snapshot, and `flare_media` serves it once the view is built;
   - **`Err` from any write, range commit or `publish`**: the whole admission is rolled back by the cleanup above
     (names are read from the row, which no helper has deleted), **every early row is still in place**, the outcome is
     `Failed` and nothing is acknowledged, so the sender retries and the retried manifest drains the same rows
     again; a crash anywhere before the commit is the same, finished by the open sweep;
   - **publication succeeds but the snapshot commit fails**, or the process dies before it: the same, because the
     early rows go only in the snapshot's transaction;
   - **a later piece fails during publication (v10, new 1):** when `write_flare_piece` on a later piece returns `Err`
     from `finish` or `publish` (the attachment may now be `Publishing` with its final name recorded), the vault runs the
     tracked cleanup **in the same step**, without waiting for the next open: the charge is saved, the
     `flare_items` row becomes `deleting`, the ID is returned in `flare_gone`, and the engine record becomes `deleted`
     (contact, ID and both expiries kept, so later pieces and a fresh manifest are still refused and acknowledged). If
     the cleanup cannot finish, the row stays `deleting` and the pass at the next open (selectors (a) and
     (d)) finishes it, **before** `Store::recover`. An `Err` from an earlier stage of a later piece (a range write)
     leaves the flare `live` and `Receiving`, as before.
   - **the drain leads to deletion** (`WholeFileFailed`, or the flare's expiry `E` has passed by the time the drain
     runs): the attachment is removed by the cleanup above, the outcome is `Refused` (acknowledged, record
     `refused`), and that chat's early rows for the ID are purged.
   A manifest refused for any other reason purges that chat's early rows for the ID and nothing else.
2. The engine's **flare record list** `flares` (below): the decisions about caps, routing and suppression. It holds
   **received flares only**. An own post has no engine record: it is a `flare_items` row in chat `flare.own`
   (item 1) and a fan-out job, and its cost is bounded by the flare byte share in 4.3.
3. The attachment store's own rows and files (`Store::admit`, `publish`, `delete`).

**Deletion paths (v8, new 4).** The shared helpers delete in places the vault does not see, so the cleanup above
could start after the last reference to the filenames was gone. The paths reachable for a flare, from received-piece
completion and from own preparation, are these (read from `attachments.rs` and `vault.rs`):

| Path | Reached by | What a flare does instead |
| --- | --- | --- |
| `Store::finish`, second failed whole-file check, calls `delete` (`attachments.rs`) | the last piece of a received flare, from the drain or a later piece | `write_flare_piece` runs the check first (above); `finish` is called only when it will pass |
| `Store::finish`, first failed check, calls `reset` | same | same; never reached |
| `prepare_attachment`, failed write or finish, calls `delete` (`vault.rs`) | own preparation, `prepare_flare` | `prepare_attachment` takes a `keep_on_failure` argument (true only for `prepare_flare`): on failure it returns the error and **leaves the row and both files**, and `prepare_flare` then reads the charge with a fallible query and runs the tracked cleanup |
| `Vault::execute`, failed `send_attachment` or `group_send_attachment` | ordinary sends only | unchanged; `send_flare` is not in that list. **A failed `send_flare` for one friend never runs cleanup (v9, new 2):** it rolls back that friend's staged rows and, for a **permanent** failure only, marks the friend *skipped*; a **capacity** failure leaves the friend *waiting* (4.3); either way the shared own copy stays. The tracked cleanup runs for the own copy only for an abandoned creation (a row that never became `live`) or under the own-copy deletion policy, which cancels the job first |
| `doomed`, `removed_attachments` and the other `Store::delete` calls in `vault.rs` (message delete, clear chat, retire, group send failure) | message-linked attachments; a flare has no message row, so these should never name one | every such call goes through one vault wrapper, `delete_attachment(id)`: if `flare_items` has a row for the ID (or the stored chat is `flare.own`) it runs the tracked cleanup, otherwise it calls `Store::delete` as now; a `flare_items` read error keeps the attachment and logs nothing else |
| `Store::recover`, `Publishing` branch: if the final name is absent and the staging file exists, `fs::rename(&staging, &final_path)?` (`attachments.rs`; an existing final name only marks the row `Published`) | every open, for an attachment whose `publish` committed its final name and did not finish (`PublishRowCommitted`, or a rename that failed) | **runs before the orphan walk and returns an error that fails open.** The pre-recovery pass (below) therefore sets the attachment row of **every flare-owned attachment in `Publishing`** (selector (d): a pending admission, an own preparation, **and a `live` received flare completing on a later piece**) to `Deleting`, and recovery then meets only a `Deleting` row, which `retry_all` handles (item B: both names tried, the row, marks and charge kept if either removal fails, and open not stopped); it never renames (v9 new 1, v10 new 1, v12 new 1) |
| `Store::recover` (other branches, delete marks, orphan walk) | every open | ordered before the flare sweep and fed by the pre-recovery pass (below) |
| `Store::publish` rename failure | publication in either path | `publish` commits the **new final name** to the row before it renames, so the row holds both the staging name and the new final name when the rename fails; no helper deletes the row, and `Store::delete` (B) tries both names |

**The rule.** For a flare, no helper that can remove the attachment row (`Store::delete`, `Store::finish` with a
check that can fail, `prepare_attachment`'s failure path) is ever called except by the vault's tracked cleanup, which
records the charge in `flare_items` first. The attachment row is the record of the names until the store removes it,
including the newly assigned publication name, so no separate "capture on every rename" and no saved filenames are
needed. Item B is merged and the vault relies on it (4.4): the vault never removes or moves a Flare file itself. If a
future change adds a new caller of `Store::delete`, it must go through `delete_attachment`.

**Start-up order and who owns what (v8 new 1, v9 new 1, v10 new 1).** `Store::recover()` first handles every attachment row by
state, and its `Publishing` branch calls `fs::rename(&staging, &final_path)?` when the final name is absent and the
staging file exists; it then removes every file in `files/` that no `attachments` row and no delete mark names and
returns an error if one cannot be unlinked. `Vault::open` turns either error into a failed open. With item B merged, a
file named by a `Deleting` row or a surviving mark is neither removed as an orphan nor a reason to fail open, but a
flare whose publication was interrupted is still exactly such a `Publishing` row, so recovery must not meet one. The
order at open is fixed:

1. **Vault pre-recovery pass** (owns the `flare_items` charge records and the fate of every interrupted flare attachment).
   After the store is constructed and **before** `Store::recover()`, it selects four kinds of row:
   - (a) every `flare_items` row in `deleting`;
   - (b) every `flare_items` row in `pending` (a received admission that never reached `live`: the attachment may be
     `Receiving`, `Publishing` with the final name recorded but not renamed, or `Publishing` with a rename that failed);
   - (c) every attachment whose stored chat is `flare.own` and which has no `live` row (an own preparation
     interrupted before its row was `live`: it has no `flare_items` row yet, so the pass inserts one as `deleting`);
   - (d) **(v10, new 1)** every attachment owned by Flare whose row is in state `Publishing`, **whatever its
     `flare_items` state**: a `live` received flare (admitted on its manifest, completed by a later piece, so neither
     pending nor an own preparation), or any other flare row in that state. Found by a fallible query joining the
     `attachments` rows in `Publishing` to `flare_items` (or chat `flare.own`). Healthy `live` flares (`Receiving` or
     `Published`) and every ordinary attachment are **not** selected.

   This is one rule: **`Store::recover` never meets a `Publishing` row that belongs to Flare.** (a) to (c) remain
   because they also carry saved charges, pending admissions and incomplete own preparations; (d) is the rule itself,
   chosen by the attachment's state, so a route to `Publishing` that a flare's own state does not reveal cannot slip
   past it.

   For each, in this order, every step durable and safe to repeat after a crash:
   1. read the attachment row's `charged_bytes` with `attachment_owner` and a fallible query. **Ownership:** for (a), (b) and (d), proceed only on `Ok(Some)` with this flare's chat and manifest hash (an own
      row of (d) has chat `flare.own` as the proof); for (c) the chat `flare.own` is the proof. `Ok(None)`: the attachment row has gone, so (item B) both files are already removed: use the charge
      already saved in the `flare_items` row, delete that row and release the charge (a `pending` row with no attachment row has no file: remove only the intent row). A
      different owner: touch nothing. `Err`: change nothing and leave the row (a database that cannot be read
      stops `Store::recover` too, as today);
   2. in one transaction, set the `flare_items` row to `deleting` (a `live` row too: the flare is dropped and never
      served again) and store the charge in it. From here the amount owed is tracked even if the process dies;
   3. set the attachment row to `Deleting` with one `UPDATE` through `Store::conn`. The pass **does not unlink, rename or
      move any file**, never calls `Store::delete`, never drops the attachment row or a `flare_items` row, and never
      touches an early row (the early rows stay for the manifest retry).

   Because recovery handles a `Deleting` row through `retry_all` (it marks both names, tries both, and keeps the row,
   the marks and the charge if either removal fails; a failure never stops start-up), and its orphan walk treats the
   names of every row and mark as named, **it cannot recreate files for, or fail on, a flare the pass has rolled
   back**, even when one of its files is obstructed. For a
   `live` row rolled back by (d) the engine record is not dropped: the sweep's live list (below) omits the ID, so the
   record becomes `deleted`, with contact, ID and both expiries kept. A late piece for it is acknowledged and dropped
   by that record; nothing resurrects it. Its early rows were already deleted when it went `live`, so none remain. A
   crash between steps 2 and 3 is finished by the next open, which repeats them. Rows of other owners and ordinary
   attachments are never selected.
2. **`Store::recover()`** (owns the ordinary attachment rows, delete marks, orphan files and the charge recount). It
   is unchanged. A flare whose attachment row the pass set to `Deleting` is retried by it (item B): both files are
   removed and then the row, marks and charge are released together, or, if a removal fails, all three are kept and
   open still succeeds.
3. **Vault flare sweep** (below), which finishes the `deleting` rows by the resumable rules above (where the store has
   finished, the attachment row is gone and it takes the `Ok(None)` path; where it has not, it calls `Store::delete`
   again), then the other reconciliation,
   then the expiry sweep, before the first view.

An obstructed Flare file no longer stops open. The pass leaves every name in its attachment row, the store marks both
names and keeps the row, marks and charge while either removal fails, and the orphan walk skips named files. The only
open failure that remains is an unmarked file in `files/` that no row names and that cannot be unlinked; Flare creates
none, because a flare's names leave its row only after both files are gone. Item C (5.3) is retired for that reason.
Tests (6.3.16) use two fixtures that must not be confused. **A non-empty directory in place of a name** shows the
unlink failure, the retained store row, marks and charge, and repeated opens; it does **not** reach the `Publishing`
rename, because an existing final name makes `Store::recover` mark the row `Published` without renaming. **The
rename-failure fixture** has the final name absent, the staging file present and the store's rename made to fail by the
test-only fault of 5.3, so recovery really attempts `fs::rename(&staging, &final_path)`. A control run of the unchanged
store without the pass fails open there.

**Crash reconciliation.** Because the intent row comes first, no flare file can exist without a mark. At
vault open, in step 3 above (after `Store::recover()` and before the first view is built), the vault sweeps in **both
directions**: it deletes (with the cleanup above, through `Store::delete`) every attachment named by a `flare_items` row that
is expired, `deleting`, `pending`, or not listed as live by the engine, **only where the ownership rule above holds**
(`attachment_owner` returns the same chat and manifest hash; a mismatch removes the row alone; an `Err` keeps the row
and retries at the next sweep); it finishes every `deleting` row (the charge is in the row, so nothing depends on an attachment row
that has gone, and the resumable rules above apply); it deletes every attachment whose chat is
`flare.own` and which has no `live` row. It then passes the list of live flare IDs to the engine
(`flare_reconcile(live)`), and the engine **changes** every record it holds as `live` for an ID not in that list to
`deleted` (or `refused` if never published). **It never drops the record**: contact, attachment ID, local expiry
and wire expiry are kept, so a later piece, a fresh manifest envelope and a regenerated receipt are classified and
routed as before, and the flare's live work and owned media are cancelled. If a step fails before its snapshot is
stored (a storage error), the vault removes the `pending` rows it created in that step and the files its own
successful `admit` calls created, before returning the error; a crash during that is finished by the next sweep. Test (6.3.4) injects a crash after each of: the intent row, `admit`, each
`write_range`, `publish`, the snapshot commit and the `live` update, and for `prepare_flare` after the file is
published and before the row is `live`, then reopens after `E` and checks files, `flare_items` rows and quota (the engine record is checked at its wire expiry, below).

**Everything to delete at `E`** (receiver and poster alike), in one sweep:

1. the attachment record, its **staging** file and its **published** file, through the cleanup in the failure
   rules above: the vault records the charge in its `flare_items` row and calls `Store::delete`, which (item B)
   removes both files, the row and the quota charge, or keeps its `Deleting` row, marks and charge if a removal
   fails; the flare row then stays `deleting` with its bytes counted until the store has finished;
2. the `flare_items` row and any early rows of that flare (`early.<chat>.<id>.%`, 5.3 item A);
3. unsent and unacknowledged outgoing rows: manifest and piece envelopes in the engine outbox (found by
   `Pending.flare`) and in `outbox_internet`, so retries stop; the fan-out job and its friend list;
4. the flare's live state in the `flares` list: the record itself **stays as `deleted` until its wire expiry** (below);
5. **host plaintext, at once** (new 13): the step result carries `flare_gone`, the list of attachment IDs deleted,
   hidden or expired. `SecureModel` handles it **before the view is handed to the screen**, in the same
   call: it raises a per-attachment generation number, closes any open viewer of the flare, drops decoded
   images and held byte arrays, deletes temporary and cache files it made for it, and **discards the result
   of any `attachment_get`, image or file retrieval that started under an older generation, deleting what it
   produced**. "Hide me now", Enhanced security and a Flare switch-off report done to the screen only after
   this has run. A viewer open at `E` is closed by a host timer at `E` through the same call. The vault also
   refuses to serve a deleted, hidden or expired flare. (Refusing a later request cannot take back a copy
   already returned; that is why the host may hold none past the call.)

The `texts` records (which stop a repeat message being accepted twice) are **kept until their own
envelope expiry** (the wire expiry, which is later than `E` when the poster's clock was ahead), so a flare
cannot be accepted again from a relay copy.

**How the engine reaches the files.** `engine.rs` cannot delete vault files, so the engine's `prune_flares(now)`
and the deleting actions of 4.5 return a list of flare IDs to delete (like `doomed` for
`retire`). `Vault::step` then, in this order: marks each `flare_items` row `deleting` inside the transaction
that stores the snapshot; commits; runs the cleanup (`Store::delete`) for each; removes the flare row once the store has finished, or leaves it
`deleting` if a removal is outstanding; and only then builds
and returns the view with `flare_gone` (item 5). An interrupted step is finished at start-up by the
reconciliation above. A view, `attachment_get` or `flare_media` never returns a flare whose row is `deleting`,
hidden or expired. A Flare switch-off sets the `off_hidden` flag (stored in the `flare_items` row, and in the engine record for a received flare, so it
survives a restart) instead of deleting; the row and files go at `E`. The flag is separate from `hidden`
(an individual or poster hide, which is never undone by switching on). On switch-on the engine clears
`off_hidden` for every received record that is still `live` and not `hidden`, returns the IDs as `flare_shown`, and the
vault clears the flag in the same step before the view is built; an expired flare was already swept and is not
shown. **Own copies (new 6):** an own post has no engine record, so its visibility lives only in its `flare_items`
row (chat `flare.own`). At switch-off the vault sets `off_hidden` on every `live` own row in the same step and
drops host copies; the fan-out jobs are cancelled (4.5) but the own copy is kept to its expiry `E`. At switch-on,
**after the expiry sweep and subject to individual hiding or deletion**, the vault clears `off_hidden` on every own
row that is `live`, not `hidden` and unexpired and adds its ID to `flare_shown`, whether its send completed, was
cancelled or its job has already finished. **No job and no unsent row is revived.** Own rows are counted in the
flare byte share (4.3), never in the engine's received list. Enhanced security and "Hide me now" delete own
copies (1.9), so nothing is restored after them. Flares still being received at switch-off are not held, so they are deleted and the record becomes
`deleted`. Hiding by Enhanced security or "Hide me now" is deletion, not `off_hidden`.

**When the sweep runs.** `prune()` gains `prune_flares(now)` and runs periodically (Flare's own sweep, in its own
`flare_pump`; it asks `Store::delete` again only for Flare's own `deleting` rows; the store's `retry_deleting` has a separate caller, B2, not built). The same sweep **also
runs when the vault opens, after `Store::recover()` and before the first view is built**, so an app that was
stopped past `E` deletes everything on its next launch and never displays an expired flare. **A transfer
being received or published at `E`** is cancelled and deleted by the same sweep, under the same lock the
receive path uses.

**Flare records: suppression that cannot be evicted while it is live** (replaces version 3's tombstones;
new 3 and 4). The engine's `flares` list keeps **one record for every flare manifest it has acknowledged**:
attachment ID (16), contact (the record's key is the pair contact and attachment ID, so one contact's record
never classifies another contact's attachment), `state` (`live`, `deleted` or `refused`), a `hidden` flag, an
`off_hidden` flag, local `E`, and the
**wire expiry** (the envelope's `expires_ms`, up to 5 minutes later than `E` when the poster's clock ran ahead).
A record is removed **only at its wire expiry**, never for room, and a hidden or deleted flare keeps its record.
The engine consults it:

- **a manifest** (kind 5 or 9) whose (contact, attachment ID) already has a `flares` record is refused and
  acknowledged, so a fresh manifest envelope for a deleted flare cannot reopen it. **Precedence (v7, new 4): the
  first manifest for a (contact, ID) fixes its class.** An existing class 0 index entry (an ordinary kind 5
  manifest) is never overridden by a later kind 9, and an existing `flares` record is never overridden by a later
  kind 5; the same order is used for the index, the suppression lookup and the restart, because the index and the
  records are both in the engine snapshot;
- **a piece** whose (contact, attachment ID) has a `flares` record **and no class 0 index entry** is classified
  as a flare piece before any receipt is made (route 1, counted in the quota below); if the state is `deleted` or
  `refused` it is acknowledged and dropped **before the vault is told anything**, so it never reaches the early
  store. A piece whose index entry is class 0 is an ordinary piece and goes to the vault as before, whatever
  rejected kind 9 envelopes the same contact has since sent;
- **`cached_response`**, which takes the route from the stored acceptance record, so a regenerated receipt is
  internet-only, also after deletion and a restart.

The record lives in the engine snapshot, so the vault's `tomb.*` rows of version 3 are not used.

**ID collision with an ordinary attachment (v7, new 4).** A kind 9 whose attachment ID is already held by an
ordinary attachment **of the same contact** (the vault's lookup finds a row whose chat is the sender's, or the
engine's index already has a class 0 entry for that contact and ID) is **not** a refused new flare. The vault
returns `Collision` and the engine:

- acknowledges the kind 9 envelope and keeps **its own acceptance record** (class 1, route 1, `attachment` set),
  which is what the 8-per-friend, 2,048-budget and `control_count() < 32` rules and the replay dedupe need; a
  regenerated receipt for it is internet-only;
- installs **no `flares` record** and makes **no change to the index entry** for that (contact, ID), so the
  ordinary attachment's later pieces are still classified class 0 and reach the vault, which checks the chat
  (item A) and writes them. Nothing in the vault changes: no intent row, no ownership transfer, no change to the
  existing attachment, its file or its quota;
- a kind 9 from a **different** contact that reuses the ID is `Refused`, as before: it gets a `refused` record under
  its own (contact, ID) key, which cannot classify the first contact's pieces, and the first contact's attachment
  is left alone.

A genuinely refused new flare (policy off, store full, cap, share) is still `Refused` and still gets a `refused`
record, so its late pieces are dropped as before. The precedence rule above makes the order of arrival irrelevant:
a kind 5 manifest that follows a kind 9 for the same (contact, ID) is refused as a duplicate of the flare record.

**Space is reserved, so nothing has to be evicted (new 2).** Every acknowledged envelope leaves a `texts`
acceptance record until its wire expiry, whatever happens to the media. `Accepted` gains `attachment` (16
bytes, for kind 5, 6 and 9) and `class`: `0` ordinary, `1` flare, `2` **unclassified piece**, all
`#[serde(default)]`. The engine keeps an index from (contact, attachment ID) to the class named by that
contact's manifest record (kind 5 gives 0, kind 9 gives 1). A kind 6 piece takes the class of its index entry,
or **2 if the index has none yet**.

- **One shared budget:** records of class 1 and class 2 together stay **at or below 2,048** of the 4,096 cap
  (Starting value, half), so ordinary messages and ordinary pieces always keep 2,048.
- **Unclassified allowance:** class 2 is at most **1,024 phone-wide and 128 per contact** (Starting values).
  Past either limit, or past the shared budget, the piece is **refused without acknowledgement and without a
  record**; the sender retries until space returns or the envelope expires. This is the same behaviour as the
  existing "incoming text storage is full" refusal: an **unacknowledged** piece is retried by its sender, so the new
  engine limits do not lose an ordinary piece. **The limit of that claim (new 7):** a piece that was acknowledged
  and then arrives while the vault already holds 40 early rows is dropped quietly by `apply_event`, and an exact
  replay is answered from `cached_response` without replaying the piece event. That is a pre-existing limit of
  the ordinary early store. Flare adds pressure to the same 40 rows (an early flare piece is held there too) and
  reserves no space in it, so this spec promises nothing about ordinary early pieces surviving a flood of early
  pieces. Test 6.3.5 exercises the overflow and asserts the drop, not a guarantee.
- **Control share (new 3):** the receipt of a class 1 or class 2 acceptance, first made or regenerated, is
  allowed only while `control_count() < 32`, whatever its route. Class 1 and class 2 receipt rows together can
  therefore never exceed 32 of the 64 control rows, and ordinary receipts keep at least 32. Past 32 the envelope is
  refused without acknowledgement and without a record (back-pressure; the sender retries). A receipt row already
  made is not removed when its piece is reclassified; it keeps its route, and a later regeneration is tested by
  the new class (class 0: the ordinary rule).
- **Reclassification:** when a kind 5 manifest arrives, the contact's class 2 records for that ID become class 0
  and leave the budget. When a kind 9 manifest arrives, they become class 1 and the manifest needs room for
  itself **and** them; if the budget cannot hold them, the manifest is refused without acknowledgement, with
  no record, and the pieces stay class 2 until they expire.
- **Flare records:** a kind 9 manifest or a piece of a known flare (class 1) is accepted only while the budget
  has room, with the same unacknowledged refusal otherwise; held flares stay viewable. Each `flares` record has
  a class 1 manifest record with the same wire expiry, and reclassified pieces and later pieces add class 1
  records, so **the list never exceeds 2,048 records** and, with class 2, **the budget is never exceeded**
  (about 80 KB of the snapshot at roughly 40 bytes each, to be measured). The list covers received flares
  only: own posts have no record in it or in `texts` (they are sent, not accepted), so own posts cannot break
  the bound and are limited by the byte share (4.3).
- **Arithmetic.** A maximum clip is 1 manifest and 5 pieces, 6 records, so 341 clips fit the budget in a day
  with every manifest present. The day of 820 clips with every manifest delayed gives 4,100 early pieces; at
  most 1,024 are accepted as class 2 and the rest are refused unacknowledged until manifests arrive and the
  records reclassify or expire. A friend who posts faster than the budget allows is refused until old records
  expire; ordinary acceptance is never starved.

The vault's early store is a separate, smaller bound on **stored** pieces (40 rows phone-wide, 2,457,600 bytes,
one hour). It is not the acceptance bound and the proof above does not use it.

**What stays on the mesh, stated plainly:** the receipt for a class 2 piece (a piece that arrives before its
manifest, for a flare this phone has never heard of) is made with route 0 and may use the mesh (4.2, the one
exception). The piece is bounded as above, cannot be viewed, ages out of the early store in an hour and is
purged at once if its manifest arrives refused.

**Scope of deletion.** This deletes Yap's local copies and stops Yap sending. It cannot recall relay
copies (encrypted events remain until the relay drops them) or a user's save or screenshot (owner
decision 1).

### 4.5 Other rules, including Enhanced security

- **Lasts 24 hours**, as 4.4. Saving works as for nearby (owner decision, question 1).
- **Capture rule:** the same in-app camera, 2-minute rule, caption and re-encoding as nearby; the media
  passes the same two checks (section 3) before it is queued.
- **Posting in both modes** creates two independent flares: a signed one for the mesh and a
  `YEP1` kind `9` set for the friends, with the same media (owner decision).
- **Replies exist only on friends' flares** (owner, Q9). The viewer of a friend's flare has a Reply
  action that opens the ordinary chat with that friend, with nothing pre-filled that names the flare
  (owner decision, question 15). A reply is an ordinary message on the ordinary route. A nearby flare has
  no reply action: its poster is a throwaway name with no route to answer.
- **Notifications:** friends flares notify like a message from that friend, with the same lock-screen
  privacy setting; the text never shows more than the message setting allows (owner decision, question 6).
  Nearby flares never notify.
- **The policy flag.** The host calls `flare_policy(allowed)` at start from the stored settings and on
  every change (1.9). The engine starts with `allowed = false` until it is told otherwise, so a message
  that arrives before the host has spoken is refused, not accepted. `allowed` is `flare_on and not
  enhanced`, where `flare_on` is the stored choice (Enhanced security never rewrites it, so when Enhanced
  security is switched off, `allowed` follows the stored choice again: owner answer).
- **When `allowed` is false** (Flare switched off, Enhanced security on, or after "Hide me now"):
  posting is disabled; **pending sends** are cancelled (the fan-out job stops, unsent manifest and piece
  rows are removed, as 4.4 items 3 and 4; the poster's own copy is hidden or deleted as 4.4 says). The
  cancellation is latched in the settings record (5.2), so it also happens when `allowed` was false only
  briefly between two merged changes. A **kind 9** manifest is parsed, **acknowledged
  but not stored**, given a `refused` flare record, with no event. **Nothing else is dropped:** a kind 6 piece
  for an unknown attachment is handled by the ordinary early-piece path, because it may belong to an ordinary
  attachment whose manifest has not arrived yet; ordinary attachments are not affected in any way. The pieces
  of a refused flare are caught by its record, or age out of the early store in an hour.
  The acknowledgement reveals only that a message arrived, as any message does.
- **Held friends flares** are deleted when Enhanced security is switched on or on "Hide me now", never
  restored. A plain Flare switch-off cancels sends still pending and **hides** held flares at once (`off_hidden`, host
  copies dropped, 4.4); **when Flare is switched on again they are shown again if they have not expired** (owner
  answer; 1.9). Cancelled sends are not restored. Enhanced security off returns Flare to the stored `flare_on`,
  nothing more.
- **Groups:** not in scope. "All friends" and chosen friends mean paired contacts, never a group (owner,
  question 13).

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
  `session` (key, 6-hour timer, the policy of 1.9), `names` (the throwaway-name lists).
- **The per-link cap and the budgets live in this crate.** `FloodGuard.kt` is not touched.
- **Friends mode** is **not** in this crate: it lives in `core/` and `endpoint/` beside attachments
  (section 4, the friends work item).

Plan stage 3 (capture, tab, viewer) is UI under the open files in `AGENTS.md` (`*Screen.kt`,
`YapApp.kt`, `res/`, and a new `FlareScreen.kt` and capture class), which are not protected,
and works against a fake feed.

### 5.2 The host contract and the minimum hook points (plan stage 4; owner's approval first)

**The contract between the engine and the host** (what the native calls carry). One thread in the
host, the **flare thread**, makes every call, so the engine needs no locks and every step in 1.5 is
atomic. All buffers are bounded as in 1.10.

**Time, typed.** Every input carries `now: Clock { mono_ms: u64, wall_ms: u64 }`. `mono_ms` is
`SystemClock.elapsedRealtime()` and is the only time used for deadlines, rates, retention and the 6-hour
key. `wall_ms` is `System.currentTimeMillis()` and is used only to judge `posted at` and `captured at`
(1.6), to stamp own posts, and for the saved hidden-poster list after a reboot (the fallback in 1.8; in the same
boot the list uses `mono_ms`). Header seconds are `u32`; comparisons convert with `u64::from(s) * 1000` and
`checked_sub`, and a `wall_ms` that does not fit a `u32` of seconds refuses to post. A wall clock that moves
backwards cannot shorten or lengthen any retention in a running process, because retention uses `mono_ms`.
The one exception is the hidden-poster list after a reboot (1.8, accepted by the owner).

*Inputs to the engine:* `Settings(flare_on, enhanced, nearby_on, flags)` (the merged record above), `HideMeNow`, `LinkUp(link, transport)`,
`LinkDown(link)`, `Frame(link, type, bytes)`, `Overload(link)`, `Written(link, frame, millis, ok)`,
`Dropped(link, frame)`, `Tick`, `Post(kind, media, width, height, duration_ms, captured_at_s: u32)`,
`Inspected(session, op, flare, facts | failed | paused)`, `InspectorPaused(bool)`, `Hide(flare | poster)`,
`HiddenLoad(list)` (the stored hidden-poster list, sent once at start before `Settings`),
`Reject(session, flare)` (viewer could not decode), `Release(flare)` (the host has dropped its cache copy).

*More inputs and actions for friends mode:* `flare_reconcile(live)` at start (4.4); the step result also carries
`flare_gone` (4.4) and `flare_shown` (IDs shown again on switch-on, 1.9).

*Actions from the engine:* `Send(link, frame_id, tag, frame)` where `tag` is the offer and entry or none,
`CancelEntry(link, offer, entry)`, `Cancel(link)` (every queued frame of the link), `Close(link, reason)`,
`Inspect(session, op, flare, media)`, `Deliver(flare)` (a new item for the feed), `Delete(flare)` (the host
must drop its cache copy, cache file and any player view, and answer `Release`),
`Notice(hidden | enhanced)`, `Session(n)` (the new session number, 4.4 and section 3),
`HiddenSave(list)` (the whole hidden-poster list, at most 256 entries, after every change; 1.8).

**Back-pressure: credits.** The engine holds **4 credits per link** (the size of the peer's flare queue,
1.11). `Send` costs one credit; `Written` and `Dropped` each return one. The engine emits a `Send` only
with a credit, so the host queue can never be full and needs no refusal result. A frame is therefore in
exactly one of *queued* (sent, not yet reported), *written* or *dropped*. When credits return, the next
step emits more frames, so no separate wake-up is needed; a link whose credit has not come back for 30
seconds is closed with `Close` (a host bug cannot strand a reservation). `CancelEntry` and hiding remove the
queued frames of that entry and each is reported `Dropped`, so a hidden entry's already queued data is
cancelled and does not defeat `FLARE_STOP`; frames already *written* cannot be recalled (the bound in 1.6).

**Control lane (bounded however fast links come and go).** Control inputs (`LinkUp`, `LinkDown`, `Overload`,
`Written`, `Dropped`, `Settings`, `HideMeNow`, `Tick`) go through a small structure that the engine always
drains before the frame queue. It holds **state, not a history of events**, so it cannot grow with churn:

- **One record per link handle the engine has not finished with.** A handle that goes up and down before the
  engine has consumed its `LinkUp` is deleted outright, with its queued frames and reports; the engine never
  needs to hear of it. Handles are never reused, and events are consumed in the order they happened, so the
  engine's known handles are a past state of at most 12 live links, and at most 12 more can be live and not
  yet consumed: **at most 24 records** (live, or closed and waiting for `LinkDown`).
- **Each record holds** the `Overload` flag (set twice, seen once) and the pending `Written`/`Dropped`
  reports keyed by frame ID (at most 4, one per credit, applied once and then removed). A record that the
  engine has finished (`LinkDown` consumed) is removed with its reports and its queued frames, and a late
  report for a handle the engine no longer knows is ignored, so credits return exactly once.
- **`Settings` and `HideMeNow` keep the latest value and latch their actions (new 3, v6 new 1).** The record holds the
  latest `(flare_on, enhanced, nearby_on)` and a set of **latched flags** that are only ever added to until the
  engine consumes the record. Each is set by the events named, **whether or not nearby mode or friends mode was
  active at the time**:
  - `clear_nearby`: nearby mode went inactive at any time (key, store, queue and cache cleared);
  - `cancel_friends_sends`: the user switched Flare off, Enhanced security went on, or "Hide me now" was used.
    The engine cancels every fan-out job and every pending outgoing row of a flare (rows found by
    `Pending.flare`, in the engine outbox and in `outbox_internet`), including rows already encrypted;
  - `hide_friends`: the user switched Flare off (held flares, received and own, get `off_hidden`);
  - `delete_friends`: Enhanced security on or "Hide me now" (held friends flares, received and own, are deleted);
  - `clear_hidden_list`: the same two events as `delete_friends`;
  - `new_session`: any of the above.
  Each change is merged into the record on the host side, synchronously, so no change is lost. The engine
  consumes the record by applying the flags **first**, in a fixed order (clear nearby, cancel friends sends,
  delete, hide, clear hidden list, new session; deletion wins over hiding for one flare), and then the value (which
  may start nearby mode with a new key, or show `off_hidden` flares again). **The final value never undoes a
  cancellation**: applying `allowed = true` does not restart a cancelled job or row. Merging changes this way gives
  the same state as applying them one after the other: off then on leaves "cleared, then active with a new key";
  Enhanced on then off leaves "sends cancelled, held flares deleted and the hidden list cleared, then active again if
  the stored `flare_on` is on"; "Hide me now" then Flare on leaves the same, with `flare_on` then set on by the user;
  Flare off then on leaves "sends cancelled, held flares hidden, then shown again". `HideMeNow` and `Tick` are
  flags. The set of flags is fixed, so the lane is still **at most 24 x (1 + 1 + 4) = 144 entries plus the one
  settings record and its flags**, whatever the churn, and the ordinary mesh readers never wait on it beyond a
  short lock.
- **Ordering.** Every queued frame and every lane record carries a sequence number from one counter. When a
  settings record with `clear_nearby` is consumed, the engine discards every queued data frame with a lower
  sequence (all of it is being cleared anyway) and replaces the session, so a result for an older session is
  ignored (section 3) even if the final value is "active". Frames for a handle after its `LinkDown` are ignored.

An overflowing frame queue therefore cannot hide the report that it overflowed.

*Link handles* are issued by the host, are never reused, and are 1 to 12 at a time.

**Sessions and stale results.** The engine increments a session number whenever nearby mode starts,
"Hide me now" is used, Enhanced security is switched on, or nearby mode stops. Every `Inspect` carries the
session and a unique operation number; `Inspected` and `Reject` for an operation or session the engine no
longer holds are ignored, and the host frees what it made for them (section 3).

*Media ownership.* The engine owns the media bytes. For playback the host calls `flare_media(flare)`, which
returns a copy; the host owns that copy and the cache file and must delete both when the engine sends
`Delete` or the viewer closes. "Delete this" therefore always means: the engine drops its bytes, and the
host is told to drop its own. Thumbnail and playback callbacks check their session and flare before
touching the screen.

**Lifecycle (the smallest change).** The Flare session and its key and 6-hour deadline (monotonic) live
in the **process-wide runtime that already exists: `SecureModel.get()`**, which `MeshService` already
keeps alive in the background. The two stored switches (`flare_on`, default on, and `enhanced`) live in
the app's settings, are read at start, and are sent to the engine as `Settings` before the first link or
message is handled. **Start-up sequence** (the one order, owner answer on Enhanced security): (1) the vault
opens, runs the vault's pre-recovery pass, then `Store::recover()`, then the flare reconciliation and expiry sweep (4.4, "Start-up order"); (2) the host reads the
stored `flare_on`, `enhanced`, `nearby_on`, `internet_on` and the hidden-poster list; (3) it sends
`HiddenLoad`, then `Settings`, and calls `flare_policy(allowed)` with `allowed = flare_on and not enhanced`
(so Enhanced security on at start overrides a stored `flare_on` of true **without rewriting it**, and a later
Enhanced-off returns Flare to the stored value); (4) only then is the first view built and the first link or
message handled. So:

- an in-process service restart (stop and start of `MeshService`) **keeps the key and its deadline**;
- a process restart reads the stored switches, so Flare is **on again if it was on** (and by default),
  with no key until nearby mode is active, an empty store and an emptied cache folder;
- **`MeshService.kt` is not changed.**

| File | Exact change | Exact reason |
| --- | --- | --- |
| `MeshHub.kt` (`MeshFrames`) | add constants 32 to 36 | the numbers must exist where the readers can see them |
| `MeshHub.kt` (`readLoop`) | the receive order of 1.10: read the type before charging, three-way flare gate for 32 to 36, per-type length checks before allocation, streaming discard, bounded callback queue; all other types unchanged | today an unknown type closes the link and the message gate is charged before the type is read |
| `MeshHub.kt` (`Peer`, `watch`) | the write token in place of `synchronized(output)`, the bounded per-peer message queue and drain (32 frames and 1 MiB a peer, 128 and 8 MiB in all), the per-peer flare queue and writer on a separate pool, pacing, `Written` and `Dropped` reports, `writeKind` and the 8-second flare watchdog (1.11) | message priority cannot come from a separate executor alone |
| `LocalMesh.kt` | pass the flare callback and link up/down events through to `MeshHub` | `LocalMesh` builds `MeshHub` and owns the `record` callback |
| `FlareGate.kt` (new file) | the per-link and phone-wide gate with its three verdicts | `FloodGuard.kt` stays untouched |
| `FloodGuard.kt` | **no change** | |
| `MeshService.kt` | **no change** | the runtime that owns the session already lives in `SecureModel` |
| `SecureModel.kt`, `NativeBridge.kt` | host glue: own the flare thread, session and credits, call the engine, send `Settings` and `HideMeNow`, issue link handles and the bounded control lane, run host inspection (one inspector thread, 3 s timer, stop at two wedges), own media copies, store and load the hidden-poster list (private storage, no backup) | these own the switches and the Rust calls |
| `native/android/src` (JNI) | a small set of calls into `flare/`: `flare_input`, `flare_poll`, `flare_media`, `flare_release`, plus the typed inputs and actions above | the engine has to be reachable from Kotlin |
| `native/android/Cargo.toml` | add `yap-flare = { path = "../../flare" }`; `Cargo.lock` follows | the native crate must depend on it |
| `endpoint/src/mesh.rs` | **none**: the engine stays in `flare/` | adding Flare there would widen the protected surface for no gain |
| `AndroidManifest.xml` | none expected: the camera permission is held for pairing | listed only "if capture needs a new permission" |
| Tests in `android/app/src/test/` and `androidTest/` | existing ones unchanged; new ones added beside them; **new native and host tests** (`flare/` tests, a JNI round trip, host inspection tests) | AGENTS.md says existing tests must pass unchanged |

### 5.3 Friends work item: protected files (separate approval)

No open owner question blocks this item. It needs the owner's approval for the protected files only. **Item A below is a separate approval and a separate piece of work.**

| File | Exact change | Reason |
| --- | --- | --- |
| `core/src/attachment.rs` | `check_flare_manifest` only; `Yam1::encode`, `decode` and every existing test unchanged | 4.1 |
| `endpoint/src/engine.rs` | kind 9 receive and `send_flare`; the `Collision` outcome (own acceptance record kept, no `flares` record, no change to the index) and the first-manifest-wins precedence of 4.4; `is_data` gains 9; `route` and `flare` on `Pending`; `route` on `Accepted` and `NewOutbox`; route-aware `queue`, `cached_response`, `take_new_outbox`, `pending`; an expiry argument to `encrypt`; the `flares` record list (received flares only; live, hidden, `off_hidden`, deleted, refused; keyed by contact and attachment ID; kept to the wire expiry, also through `flare_reconcile`), the `class` and `attachment` fields of `Accepted`, the attachment-class index, and the shared 2,048 budget with the 1,024 and 128 unclassified limits; fan-out jobs with one scheduler; `flare_next`, `prune_flares`; no `messages.len() < 512` test for kind 9 and class 1 pieces on receive, and none in `send_flare` (4.1; ordinary and class 2 paths unchanged); the `control_count() < 32` test on the first receipt and in `cached_response` for every class 1 and class 2 acceptance, whatever the route (the route stays as made at creation); `flare_outcome`, and the `cancel_friends_sends`, `hide_friends` and `delete_friends` actions; the `flare_policy` flag (default false); the deletion list returned from `step` | 4.1 to 4.5 |
| `endpoint/src/vault.rs` | `prepare_flare` (one call to `prepare_attachment`, chat `flare.own`); `admit_flare` (the lookup and precheck, share check, intent row, `admit`, the post-commit cleanup, the non-consuming read of the chat's early rows (`read_early`, deleted only in the snapshot's transaction), the fallible `write_flare_piece` with its own whole-file check, and the four outcomes `Admitted`, `Refused`, `Collision` and `Failed` of 4.4, called from `step` before the snapshot and view); `attachment_owner(id) -> Result<Option<Owner>>` (one query on `attachments` through the store's existing connection); the pre-recovery pass before `Store::recover`, covering `deleting`, `pending` and incomplete own rows **and every flare-owned attachment in `Publishing`, a `live` received flare included (v10)**, and setting the attachment row to `Deleting` through `Store::conn` (4.4 "Start-up order"); the runtime cleanup when a later piece's `finish` or `publish` returns `Err`; the own-copy rules of 4.3 (a friend's permanent failure skips that friend only, a capacity failure leaves the friend waiting, and neither touches the shared copy; the cancel-first deletion policy); the `delete_attachment` wrapper that sends flare IDs to the tracked cleanup; `prepare_attachment`'s `keep_on_failure` argument for `prepare_flare`; the tracked cleanup through the merged `Store::delete` (`cleanup_bytes` and the `deleting` state in `flare_items`, retried by the periodic sweep and at open, bytes counted once in the flare share, the flare row kept while the store's row exists); `outbox_internet` table; partition in `sync_outbox` and `outbox_keys` pass over both tables; `fill_pending` by route; `flare_items` table (`pending`, `live`, `deleting`, `hidden`, `off_hidden`, chat, manifest hash, `owned`, cleanup bytes), the `attachment_owner` ownership check (`Store::state` is not used for it), the intent row committed before `admit` and the matching-ownership sweep at open; `flare_reconcile`; the flare share of attachment slots and bytes (4.3) checked before the intent row; `flare_shown` on switch-on, for received and own rows (own `off_hidden` set at switch-off and cleared at switch-on after the sweep); early-row purge; `flare_pump`; deletion order in `step` and the `flare_gone` list; expiry and hidden checks in `attachment_get` | 4.1 to 4.4. The piece-ownership check is **not** in this table: it is item A. Flare needs no change to `attachments.rs` beyond the test-only hook below; items A and B are merged, B2 is separate and item C is retired |
| `endpoint/src/attachments.rs` | **no production change for Flare** (the deletion list and the charge record are the vault's `flare_items` table; ownership uses the public `Store::conn` and deletion uses the public `Store::delete`; the flare share is counted by the vault). The pre-existing deletion weakness was item B, which is merged. **One test-only addition (v10, new 3; owner decision, 20 December 2026, v11 new 3):** a `#[cfg(test)]` switch that makes the store's rename (in `publish` and in `recover`'s `Publishing` branch) return an error while set, so test 6.3.16 can reach the recovery rename. **The owner has allowed it**: it is compiled out of every build that ships and changes no production code. It stands apart from item B, which is merged, and no other change to `attachments.rs` is covered by that answer | smaller than version 2's `flare_expiry` column |
| `SecureModel.kt` (`pump()`) | skip stamping and the mesh for `"route":"internet"` packets; the `flare_policy` call and `flare_pump` call (**placed before the `local.isEmpty() && !nostrOn` return in `pump()`**, as B2's tick must be, so expiry deletion also runs with no links and internet off while the app is awake); handle `flare_gone` and `flare_shown` before showing any view (viewer, decoded images, temporary files, generation check on retrievals) | 4.2, 4.4 and 4.5 |
| `native/android/src` | pass `flare_policy`, `prepare_flare` and `flare_pump` through the existing operation path | 4.5 |

**Item A: piece ownership in ordinary attachments. DONE: built and merged in `db24d6a` (v10, new 4).** It was a
separate approval and a fix to a pre-existing problem, not a Flare feature. It is kept here as completed prerequisite
coverage, and the friends work item depends on it. Before A, `apply_event` checked only that an attachment with the ID
existed before `write_piece`; `write_piece` and `drain_early` did not compare the sending contact with the
attachment's chat; and early pieces were held as `early.<id>.<offset>` with no contact. No cryptographic weakness was
claimed.

What the merged code does (`endpoint/src/vault.rs`, checked read-only):

| Where | What it does now |
| --- | --- |
| `apply_event`, piece arm | takes `chat` from the event's `contact` field and drops the piece if it is empty; if the attachment exists it calls `write_piece(chat, ...)`; otherwise, if fewer than 40 early rows exist, it stores `early.<chat>.<id>.<offset>` (`<chat>` is the contact string **as carried, not hex-encoded**), kept one hour |
| `write_piece(chat, id, ...)` | reads the stored owner with a fallible query and writes only if the stored chat equals `chat`; an `Err` or another chat drops the piece and deletes nothing |
| `drain_early(chat, id, hex)` | reads and **deletes** only the rows under that chat's prefix and writes them through `write_piece`; returns nothing. Flare uses its own non-consuming `read_early` (4.4) |
| `Vault::open` | `Store::recover` first, then deletes early rows in the old form (a key with exactly two dots) |
| tests in `vault.rs` | direct and early pieces, restart, legacy rows, the 40-row limit and one-hour keep, failed ownership reads, opaque group chat IDs |

**The group chat ID is preserved.** For group attachments `group_keys.rs` puts the **group chat ID** in the event's
`contact` field. `<chat>`, the check and the stored `attachments.chat_id` compare that field as one opaque string and
never replace it with a member's contact ID. This is an existing event contract, not group governance. The Flare path
keeps the same meaning (`write_flare_piece` and `read_early` take the same `chat`).

**Item B: ordinary attachment deletion keeps both filenames. DONE: built and merged (`7413afc`, merge `afa3ef8`; v12, new 1).**
It was a separate approval and a fix to a pre-existing problem, not a Flare feature. The earlier weakness (one name
removed, unlink errors ignored, the charge released regardless, a failed publication rename leaving the staging file
untracked) is gone. What the merged code does (`endpoint/src/attachments.rs`, checked read-only):

| Where | What it does now |
| --- | --- |
| `Store::delete` | commits the row as `Deleting` with a delete mark for each name (staging and final), tries **both**, counts only not-found as removed. Both gone: removes the row, the marks and the one charge in a single transaction and returns `Ok`. Otherwise returns `Err::Io` and keeps the row, the marks and the charge. A repeated call is safe |
| `Store::recover` | first retries every `Deleting` row and every mark no row accounts for, and never stops start-up on a failure; its orphan walk treats every name in any row, and every surviving mark, as named; the charge is recounted from the rows that remain |
| `Store::retry_deleting(&mut self) -> R<usize>` | public; at most 16 `Deleting` rows a call, in attachment-ID order after an in-memory cursor, wrapping; the cursor moves past every row attempted, so an obstructed row cannot hold the batch; returns how many remain. **Nothing in production calls it** |
| `endpoint/tests/attachment_store.rs` | a failed unlink keeps marks and charge, by direct retry and by reopen; a failed publication rename then delete; bounded, fair `retry_deleting` |

B changes neither `vault.rs`, `SecureModel.kt` nor the native bridge, and it promises retry **at open** and **when
`retry_deleting` is called**, not periodic retry. Flare relies on this contract (4.4) and needs no further change to
`attachments.rs` for it.

**Item B2: the periodic caller of `Store::retry_deleting` (separate, small, owner approval needed; B is merged;
not a dependency of Flare).** `Store::retry_deleting` exists, but nothing calls it; B2 supplies the caller.

There is **no existing vault maintenance to extend** (v10, new 4). The only `prune` is the engine's `State::prune`
(`engine.rs:310`), which holds no attachment store, and `Vault::open` is the only place that runs `Store::recover`.
B2 therefore adds a new, additive operation.

| File | Exact change | Reason |
| --- | --- | --- |
| `endpoint/src/vault.rs` | a **new vault maintenance operation** (for example `maintain`), handled by `Vault::execute` under the serial step like any other operation. It calls `Store::retry_deleting` at most once a minute by the vault's own clock and ignores the result except to log a count. Nothing else runs in it | ordinary deletions that failed are retried while the app runs, not only at the next open |
| `SecureModel.kt` (`pump()`) | call that operation from the existing three-second timer path **before** the `local.isEmpty() && !nostrOn` return (`pump()` returns there with no local links and internet off, and calls `pending` only when something is queued), so it runs with no queued packets and with transports off. It runs only while the process is alive, the endpoint is open and the host is awake (the timer at `SecureModel.kt:278-284` runs only `if (awake && initialized && !closed)`). It promises no progress while the app is stopped | today nothing runs the vault between messages |
| `native/android/src` | **no change**: `lib.rs:104-109` already forwards any operation to `Vault::execute` | no new JNI entry point |
| tests | with Flare absent: an initially failing unlink, the obstruction removed, **no reopen, no queued packet, no local link and internet off, run through the host and vault path rather than a direct call**, and the quota released only after both names are removed; **with more than 16 `Deleting` rows, the first batch permanently obstructed and a later row unblocked, successive ticks (no reopen) retry that later row within `ceil(n / 16)` ticks**; the once-a-minute limit holds across calls | proves the actual caller and its progress |

B2 touches protected files and is not built until the owner approves it. Until it lands, ordinary deletion is retried
only at open, and Flare's own sweep retries its own `deleting` rows.

**Item C: retired (v12, new 1).** It proposed that `Store::recover`'s orphan walk skip an obstructed orphan so that one
stuck file could not stop the app opening. With B merged the walk treats every name in any attachment row, and every
surviving mark, as named, so an obstructed file of a `Deleting` row no longer stops open. The pre-recovery pass keeps
every Flare file named by its row until both files are gone, so Flare creates no orphan. What would remain is an unmarked
file in `files/` that no row names and that cannot be unlinked, which neither Flare nor B produces. That is an
ordinary-store matter with no Flare dependency, and this specification no longer tracks it.

## 6. Test lists

### 6.1 Plan stage 2: the engine (`flare/`, no protected files)

Test vectors are fixed byte strings in the crate's tests, so another implementation can check them.

1. Header: encode and decode a known header; every field limit (just in, just out); an unknown
   version, kind or container is refused; container 3 (JPEG) accepted for a photo only; `captured at`
   after `posted at`, or 121 seconds before it, is refused; a trailing byte is refused; a clip of 854 by
   854 is refused and 854 by 480 and 480 by 854 are accepted; a header whose size differs from the
   offered size is refused.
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
   the admission rule refuses a 256,001-byte clip header. A maximum flare is 256,404 bytes as wire records.
6. State machine: one test per row of the table in 1.6, including the rows added in version 3 (an unsolicited
   head or chunk in `none` and `D`, a head or chunk for a queued entry, an unknown status in every state, the
   no-strike clock rows against the strike `captured at` row), trailing chunks after `FLARE_STOP` within and
   beyond the allowance of 1.6 (a paced maximum clip with the `FLARE_STOP` delayed: chunks arriving on both sides of 5 seconds give no strike; the 18th frame, or one at 121 seconds, is a strike), a busy answer with a non-zero map, a busy back-off and the three-busy limit, and strikes:
   3 in 60 seconds close the link, 2 do not.
7. Offers and reservations: a sender never puts more than 2 entries in an offer; a link never holds more than
   2 reservations and one link never takes more than 2 of the 4 slots; **mixed answer:** entry X selected
   and entry Y reserved on another link gives status 2 with X set, Y is not declined, is offered again with the
   busy back-off, and is received on the original link after the other link's transfer fails (within the three
   retries); an offer with no deferred entry still answers status 0 and its clear bits are declined; two links offering at once never exceed
   4 slots or 1,024,000 reserved bytes; **the ordinary path from `FLARE_WANT` to its own `FLARE_HEAD` succeeds
   (the head consumes its own reservation)**; a head for an ID reserved by a different owner is refused; the
   same ID twice in one offer selects once; the same ID offered at the same instant on two links is selected on
   one and deferred on the other; a delayed head releases its slot 15 seconds after the entry **became
   active**, not after the want; two maximum clips on a paced 40 KB/s injected stream both pass their head
   deadlines (the second head arrives after the first clip, about 9 s, and its deadline starts then); a head
   whose size differs from the offer is refused; a link closing releases everything it held and promotes
   nothing; an offer entry in state *received* or *hidden* is declined.
8. Reassembly limits and timeouts: 20 seconds with no chunk, 120 seconds in total, a second
   head on a link mid-flare, a fifth reservation phone-wide, the memory cap; all with an injected clock.
9. Age: `posted at` 20 minutes and 1 second old is refused; exactly 20 minutes is accepted;
   5 minutes and 1 second in the future is refused; a flare is deleted 20 minutes after
   receipt; it is not offered after it is deleted. Clock input: a `wall_ms` that does not fit a `u32` of
   seconds is refused; a wall clock that jumps does not change any retention.
10. Dedupe: a flare is never accepted twice, never offered back to the link it came from, never
    passed to a link twice; a **failed** transfer from link A can be received complete from a later offer on
    link B, and an offer on B made while A held it is deferred, not declined; the *received* and *hidden*
    entries survive a hide and a delete and end 25 minutes after creation; **link turnover:** 25 successive
    link handles a minute, each offering 20 entries, are limited by the phone-wide quota to 120 selections
    a minute, the table never exceeds 3,054 entries in a 25-minute model, and no unexpired entry is evicted;
    a table forced full refuses new selections (busy) and never forgets an entry; a replay at 24 minutes
    after first sighting of a flare first seen 5 minutes in the future is still caught.
11. Forwarding snapshot: a flare received while links A and B are open is offered to A and B only; a link
    C that opens after it enters the queue is **never** offered it; a link in the set that closes and
    reopens (new handle) is never offered it; the 60-second queue wait drops it from forwarding but not from
    viewing; link rotation ends pending forwards.
12. Budget: 41 flares in a minute pass 40, newest first by receipt time (a `posted at` set to look newest
    does not jump the queue); own posts count; the per-link cap answers busy at the 41st; the phone-wide
    quota answers busy at the 121st selection across links.
13. Hidden: a hidden flare is never offered or passed on; a hidden poster's flares are refused at the
    head with a `FLARE_STOP`; **with the head processed late, the `FLARE_STOP` delayed and credits returned
    after every write, every chunk of the entry may arrive (at most 16, 256,404 wire bytes): all are
    discarded in state `S` with no strike, none is stored, and the bytes stay inside the quotas and gates**
    (no test asserts five chunks), **and the same with the `FLARE_STOP` delayed past 5 seconds on a paced
    maximum clip: no strike**; hiding lasts 6 hours from the hide, not longer; switching Flare off and on
    does not clear the hidden list, "Hide me now" and Enhanced security do (including the stored copy); hiding
    a flare does not stop its dedupe entry.
14. Media checks: a structural failure (a lossless or animated WebP header, a RIFF size that
    does not match, an `ftyp` that does not fit, a JPEG with an `APP1` segment or an unterminated segment walk;
    **and, for JPEG, whole-file cases: an `APP1` or `COM` after the scan, a second `SOS`, a progressive
    `SOF2` file, a scan with no `FF D9`, a truncated scan, bytes after `FF D9`, `FF 00` stuffing and restart
    markers inside a valid scan accepted**)
    never reaches the forwarding queue; a flare that has not yet passed `Inspected` is not offered and not
    delivered; an `Inspected` failure, a mismatched dimension, a duration over 15,500 ms, an extra track, a
    reported location, and a 3-second timeout each refuse, delete and mark *hidden*; `Reject` after viewing
    deletes, emits `Delete` and removes the flare from the queue. **Stale results:** an `Inspected` for an old
    session, an answered operation, or a deleted flare is ignored and creates nothing.
15. Policy (the table in 1.9): every row, including start with stored `flare_on` true and false, **Enhanced on
    and off returning Flare to the stored `flare_on` (on if it was on, off if it was off), unchanged in storage
    throughout; Enhanced on at start with a stored `flare_on` of true leaves Flare off and the stored value
    true**, "Hide me now" setting `flare_on` off (so Enhanced off afterwards leaves Flare off), the nearby switch
    affecting nearby mode only, and both orders of switching Flare and Enhanced; a new key each time nearby mode
    becomes active; replaced at 6 hours exactly (monotonic); discarded when nearby mode stops, on "Hide
    me now" and on Enhanced security; **no timer ends Flare**; the only thing the engine asks the host to
    store is the hidden-poster list (`HiddenSave`).
16. Name: the conversion of 1.1 on fixed keys, including digests whose bytes 0, 1 and 2 are 0, 99, 100,
    127, 128, 255 (so values above 127 and the `mod 100` step are covered); the same key always gives the
    same name; the lists have 256 entries; a version prefix change changes the vectors. **No test requires two
    different keys to give different names.**
17. Interfaces and data sources: the engine's API takes no identity, contact, label or route-token
    argument; the only random source it calls is the one passed for the throwaway key and offer IDs; no frame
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
      median reach, and the reasons for any larger difference are written down.
    Neither claims anything about real radios.
20. Host contract in the engine: credits (never more than 4 `Send` outstanding per link; `Written` and
    `Dropped` each return one; no report for 30 s closes the link); `CancelEntry` emits no further frames for
    that entry; a full frame queue plus an `Overload` flag still delivers the overload; `Delete` always
    produces an expected `Release`; link handles are never reused. **Control lane:** 1,000 handles opened and
    closed while the engine is held up leave at most 24 records and 144 entries; a handle closed before its
    `LinkUp` was consumed never reaches the engine; a late `Written` for a finished handle is ignored and each
    credit returns once; a settings record with `clear_nearby` discards earlier-numbered queued
    frames. **Latched transitions (new 3), each with the consumer held up, media, queued frames and a pending
    inspection already present:** Flare off then on; nearby off then on; Enhanced on then off; "Hide me now"
    then Flare on; each leaves the clearing done (media, key, queued frames, cancelled and hidden state, hidden
    list as the table in 1.9 says), a new session, a stale `Inspected` ignored, the final value applied, and the
    lane at its bound. Applying the merged record gives the same state as applying the changes one by one. **Cancellation (v6 new 1), with friends fan-out jobs and already encrypted pending rows queued, and with nearby messaging off as well as on:** Enhanced on then off; "Hide me now" then Flare on; Flare off then on. In each, every job and pending row is gone and none restarts after the final value is applied; the full endpoint state equals that of applying the changes one at a time.
21. **Hidden-poster list:** `HiddenLoad` of a list with expired and live entries keeps only the live; a hide
    survives a simulated restart (`HiddenSave` then `HiddenLoad`) for its full 6 hours and ends at 6 hours;
    the 256th and a 257th hide: the 257th drops the entry hidden longest ago and keeps all others; **hidden time (new 7):** a hide made at 12:00 with the wall
    clock moved back to 10:00 at real 14:00 and the process restarted (same boot) still ends at real 18:00; repeated
    rollbacks and restarts do not move it; a forward jump does not end it early; after a simulated **reboot** the
    entry ends at its saved wall-clock end clamped to `now + 6 hours`, and the test records the actual elapsed time
    and that the fallback may exceed 6 hours from the hide after a backward jump and end early after a forward jump (the owner-accepted behaviour; the expected result follows it and never goes beyond 6 hours from loading); "Hide me now" and Enhanced security
    save an empty list; only keys and times are in the saved list.

Nothing here claims radio, battery, audit or anonymity results (`AGENTS.md`).

### 6.2 Plan stage 4: mesh wiring (protected files; owner approval first)

1. **The existing mesh and message tests pass unchanged**, JVM and instrumented.
2. With nearby mode inactive (Flare off, Enhanced on, or the nearby switch off) a phone receives types 32 to
   36 and keeps the link open, answers nothing, stores nothing, and allocates no payload (the discard
   path). A flood of them still closes the link at the per-link gate's limit.
3. With nearby mode active the phone accepts the new types; any other unknown type (for example 40) still closes the link.
4. **Gate verdicts.** The message gate (240 frames, 1 MiB) is unchanged for messages and does not count
   Flare frames. Links A and B use up the phone-wide flare allowance with frames each within their own
   per-link allowance. Then link C, compliant, sends a small offer: the frame is discarded, the host reports
   `Overload(C)` once, **link C stays open**, and an ordinary `ENVELOPE` sent on C immediately afterwards is
   admitted, acknowledged and recorded. The same is repeated **with Flare off**. A link that exceeds its **own**
   allowance is closed. Per-link and phone-wide counters are tested separately.
5. **Message priority, as measurable criteria** (using an injected slow stream, never real radios):
   - with a full flare queue on one link, an `ENVELOPE` submitted on that link is written no later than the
     end of the chunk then being written plus its own write;
   - **two blocked flare writes (A and B), then messages to A, B and a healthy C:** C's message is written
     promptly, neither message worker is occupied, and A's and B's messages are written after the watchdog
     closes the links or retried through the outbox;
   - **three blocked flare writers, then flare work for a fourth peer:** the fourth peer's frame is written;
   - a message submitted at the instant the token is released is never lost (a stress test of the
     queue-then-try and release-then-recheck order, many iterations);
   - a flare write stalled 8 seconds closes only that link, between 8 and 13 seconds after it started;
     a message write stalled 20 seconds closes only that link, between 20 and 25 seconds;
   - the `writes` pool's queue never holds a flare frame;
   - **bounded queues:** with a flare write blocking one peer, repeated sends of the same key and of new keys
     never retain more than 32 frames and 1 MiB for that peer or 128 frames and 8 MiB in all; a rejected drain
     submission removes its message and its in-flight mark, and the outbox retry later succeeds; a message
     queued while the flare writer finishes is written (release-then-recheck, many iterations, for both a
     message drain and a flare writer as the holder), with healthy C's latency unchanged.
6. A flare is never sent twice to one link, never to the link it came from, and never to a link not in
   its snapshot.
7. No `FLARE_OFFER` is sent before the link's `HELLO` is accepted, none when nearby mode is inactive, and a
   phone with no flare to offer sends none. Two phones with Flare on and empty feeds send nothing; the first
   flare posted is offered to both ways; a phone with Flare off beside a phone with it on stays
   connected, the offer gets no answer, and the on-phone retries a probe at 60 seconds.
8. Switches: Enhanced security on: nearby mode inactive, store empty, no Flare frame sent or accepted;
   **Enhanced security off: Flare is on again if the stored `flare_on` is on (and off if it was off or "Hide me
   now" was used)**, with a new key and nothing restored.
   "Hide me now": key discarded, store empty, hidden list cleared, `flare_on` stored as off. Turning nearby
   messaging off stops nearby mode only. (Friends effects are tested in 6.3.)
9. `HELLO` is byte-for-byte unchanged, and a test confirms no new advert or discovery frame is sent when Flare is on.
10. **Default and persistence:** a fresh install has Flare on; a stored off survives a process restart; the
    stored Enhanced state survives it, and with Enhanced on and `flare_on` stored true a restart leaves Flare
    off and the stored value true; a hidden poster survives a restart for its 6 hours (1.8); an in-process service restart keeps the key and its deadline; a
    process restart leaves an empty cache folder and no key until nearby mode is active; nothing switches
    Flare off by time.
11. A flare and a message through the same link at the same time both arrive intact, with
    the sizes at their maxima (65,555-byte frame and 16,395-byte flare chunk).
12. **Host contract:** a bounded callback queue overflow cancels only that link's transfer, with no
    strike; queue-full recovery by credits; `CancelEntry` and hide with chunks already queued (the queued
    frames are reported `Dropped`; frames already written are counted); late `Written` after a link closes is
    ignored; `Delete` always produces a `Release`; a `flare/` JNI round trip works; **inspection:** a
    deliberately blocked inspector yields a failure at 3 seconds and a wedged thread, a second block gives
    `InspectorPaused(true)` **and answers all four queued hostile inspections (received media and own posts)
    with `Paused` at once: reservations released, copies deleted, no strike, nothing marked hidden, no third
    dispatch; the same on the thumbnail worker with placeholders; media held by the two wedged calls is counted
    in the store cap until they return; pause, resume, cancellation and delayed returns do not exceed the
    thread or reservation bounds**, no more than 3 inspector threads ever exist, and a delayed success after the
    timeout, after a hide, after switch-off and on, and after a deletion is ignored with no resurrection;
    thumbnail and playback callbacks for an old session never reach the screen; clock boundaries
    (`wall_ms` at the `u32` second limit, a backwards wall clock).
13. Real-phone checks (plan stage 5, not tests): heat, battery, message latency, throughput with several
    phones, the camera-only rule, deletion after a kill, the clip-caption transcode cost. An emulator
    proves none of these (`AGENTS.md`).

### 6.3 The friends work item (separate from plan stage 5, the real-phone trial)

Depends on attachments being as described in 4.1.

1. **Route isolation:** the test in 4.2, with internet and nearby messaging both on, across send, retry, a
   process restart (the `Pending` rows are refilled from `outbox_internet`), a duplicate delivery and
   receipt regeneration; both tables checked; the early-piece receipts are the only allowed exception and
   are asserted to be only those; a control with an ordinary attachment still reaches the mesh.
2. **Wire:** kind 9 encode and decode: 4-byte prefix then a `Yam1`, a prefix-only or empty body refused; the
   unchanged `Yam1::decode` still refuses leftover bytes; `check_flare_manifest` field limits just in and
   just out (photo 102,400, clip 256,000, wrong MIME, thumbnail present, name present); all existing
   attachment encodings and tests unchanged; 256,064 encrypted bytes is 5 pieces.
3. **Vault path end to end (v9, new 4):** prepare (one prepared file for many friends); receive admission through
   `admit_flare` and `read_early` called from `Vault::step`, pieces out of order (some early, some late), publication
   through `write_flare_piece`, restart, and playback through `attachment_get` and the JNI, each on a flare. An
   **ordinary attachment control** goes through `apply_event` and `write_piece` as before and completes. Assert that
   a flare never reaches `apply_event`'s manifest arm, `write_piece` or the ordinary completion helper (the test
   fails if either is entered for a kind 9), and that the ordinary control never enters `admit_flare`.
4. **Expiry and crash reconciliation** (4.4): **ownership (new 5):** an ordinary attachment, published and
   still receiving, with a reused ID in a kind 9 from the same contact (`Collision`) and from another contact (`Refused`) is refused with
   no intent row, and neither it, its file, its rows nor its quota change, including after a crash at the intent
   boundary, after `admit` returns `Duplicate`, and after a snapshot failure; recovery deletes a flare file only for
   a row with the same chat and manifest hash. **Failure after commit (v6 new 2, v7 new 1 and 2):** fault injection makes `File::create` and then `sync_all` fail inside `Store::admit` after its commit; the vault looks with `attachment_owner`, cleans up the row it finds (same chat and manifest hash), and only then removes the intent row; where `Store::delete` returns `Err::Io` as well the intent row stays as `deleting` and the store row stays `Deleting` with its marks and charge; once the obstruction is removed and the store reopened, no attachment row, file, mark or quota charge survives, before and after the expiry; the precheck never deletes a foreign attachment. **Lookup failures (v7 new 1):** `attachment_owner` is made to return `Err` (a) at the precheck, (b) after an `admit` that committed its row and then failed, and (c) in the open sweep. In (a) no intent row is written, nothing is acknowledged and the outcome is `Failed`; in (b) the intent row stays, nothing is acknowledged and the sweep finishes the cleanup once the lookup works; in (c) the row is kept and retried. Reopen before and after the expiry: no foreign attachment, file or quota changes, no owned attachment loses its marker, and an existing row with a **different** chat or manifest hash is never deleted (the intent row alone is removed). **File removal (v7 new 2):** (i) a real unlink failure (the staging or final file is replaced by a non-empty directory of the same name so `remove_file` fails with an error other than not-found) during a flare deletion: `Store::delete` returns `Err::Io`, the store row stays `Deleting` with both marks and its charge, the `flare_items` row stays `deleting` with its bytes in the flare share, the vault removes and moves nothing, and the next sweep (which calls `Store::delete` again) or a reopen (`Store::recover`) finishes the store's deletion once the obstruction is removed, after which the flare row goes; (ii) a failed publication rename (fault after the final name is recorded) followed by deletion in the same process: `Store::delete` removes the staging file named in the row and nothing is left behind; (iii) a not-found name counts as removed (the store's rule); (iv) **bytes counted once (v12, new 1):** throughout (i) the flare share counts the attachment once (`cleanup_bytes`) and the store's counter keeps its charge, neither is released until both files are gone, and the two are never added. In every case, after the retries, neither a staging nor a final file is left that no row names, and no flare row is dropped while the store's row exists. **Reconciliation (new 6):** a live record with no row becomes
   `deleted` or `refused`, keeps its wire expiry, and a previously unseen piece, a fresh manifest envelope and a
   regenerated receipt are still classified and routed (internet-only) before and after another restart.
   Crash injection after the intent row, `admit`, each
   `write_range`, `publish`, the snapshot commit and the `live` update, for a received flare, **and for the publish of
   a later piece of a flare already `live` (v10, new 1; see 6.3.16 (e3))**, and after
   publication for `prepare_flare`; each is reopened after `E` and files, `flare_items` rows and quota are all gone, and the engine record is gone once the wire expiry has also passed (equal to `E` with aligned clocks, up to 5 minutes later with a poster clock ahead), with no file left that no row names, and a failed snapshot store rolls back
   the `pending` row and file; the envelope expiry equals `posted + 24 h` for every friend including one queued late;
   expiry during receiving (cancelled and deleted), during publication, across a restart after the expiry
   time (swept before the first view), with sends still queued (rows in both tables, fan-out job, staged
   files and quota all gone); an interrupted deletion (a step stopped after the snapshot) is finished at
   open; a poster clock far ahead is refused and one far behind cannot extend life beyond 24 hours; a
   piece arriving after expiry is refused by the envelope check and creates no row.
5. **Flare records:** after a flare is deleted or hidden before expiry (hide-all, Enhanced, Hide me now, cap
   eviction, Flare switch-off) or refused, a previously unseen kind 6 piece never creates an `early.*` row, is
   acknowledged with an **internet-only** receipt, and a fresh manifest envelope for the same ID is refused,
   also after a restart and after a duplicate-receipt regeneration; **the 2,049th flare-or-unknown acceptance record is
   refused without acknowledgement while ordinary messages are still accepted, no record is ever evicted before
   its wire expiry (tested with a poster 5 minutes ahead, so wire expiry is 5 minutes after local `E`), and
   after eviction pressure (many refusals and 8-per-friend cap evictions) the same new piece and new manifest
   are still refused**; a piece before any manifest is held by the early store and gone within the hour, and
   purged if its manifest is refused. **Unclassified pieces (new 2):** a day of 820 maximum clips whose
   manifests are all delayed (4,100 pieces) never takes more than 1,024 class 2 records phone-wide or 128 for
   one contact, the rest are refused unacknowledged and accepted after their manifests arrive; a late kind 5
   manifest moves its pieces to class 0 and frees budget; a late kind 9 manifest moves them to class 1 and is
   refused unacknowledged if the budget cannot hold it with them; the early store overflowing at 40 rows
   does not change the engine count; **receipt route and class are different things (new 7):** a receipt made for a class 2 piece keeps route 0 after its manifest arrives, after a restart and on replay, while a piece that arrives after a known flare manifest gets route 1; reclassification changes only the acceptance class and the capacity test; **control share (new 3):** with manifests withheld, unknown pieces from many contacts stop being accepted at `control_count() = 32`, and regenerated class 2 receipts stop there too, before and after reclassification to class 1 and to class 0 and across a restart, while an ordinary message still gets its receipt; **early-store limit (new 7):** with 40 early rows held, one more acknowledged piece is dropped and its replay does not restore it (asserted as the pre-existing limit, not a guarantee);
   ordinary messages keep 2,048 records while incoming flares, unknown pieces and the 2,048 budget are full;
   received flares at the budget while own posts are made (own posts add no record).
6. **Policy:** with `flare_policy(false)`, a kind 9 is acknowledged and not stored, a **`refused` flare record is kept** to its wire expiry (so late pieces and a fresh manifest are still refused), there is no event and nothing viewable, and an **ordinary attachment whose piece arrives before its manifest is completed
   normally** (the same test with Flare on); flare pieces are caught by the flare record; before the host has
   called `flare_policy` the engine refuses kind 9. Enhanced on: posting disabled, pending sends cancelled,
   held flares deleted, nothing restored when it is switched off, **and Flare back on if the stored `flare_on`
   was on (off if it was off)**. Flare switched off by the user: pending sends cancelled, held flares hidden
   at once (`off_hidden`) and **shown again when Flare is switched on if not yet expired** (owner answer); tested for
   off then on, off then restart then on, expiry while off (swept, never shown), a flare hidden individually
   before the switch-off (stays hidden), a flare still being received at switch-off (deleted, not shown),
   cancelled sends (stay cancelled) and Enhanced security (deletes held flares; nothing shown afterwards). **Own copies (new 6):** a completed own post and a cancelled own send are each hidden at switch-off and shown again at switch-on, across off then on, off then restart then on, expiry while off (swept, not shown), Enhanced security and "Hide me now" (deleted, not shown), and an individually hidden own post (stays hidden); an own row whose fan-out job has already finished is restored too, and no job or unsent row comes back.
7. **Fan-out:** 64 friends, the first 37 offline and the rest online: the later friends receive within the
   10-minute hold of the first wave; friends flares never hold more than 224 data rows; the history stays
   under 512 with no flare rows; incoming flares stop being accepted at `control_count() = 32` while ordinary
   receipts still fit; one friend failing does not stop the others; a friend skipped for a permanent failure
   is counted; **capacity is not failure (v10, new 2):** with the outgoing data rows filled by ordinary messages so that
   a friend's rows no longer fit, that friend stays *waiting* (not *skipped*), their staged rows are rolled back, the
   shared source, own row and quota charge are untouched, and no cleanup runs; when receipts free rows the friend is
   queued and completes, also with a restart between the two; **full history (v11, new 1):** with 512 delivered
   ordinary messages and an empty outbox, a flare is queued for every friend and completes, no ordinary message is
   deleted, a kind 9 and a known-flare kind 6 piece are accepted and receipted on the receiving side, while an
   early (class 2) piece and an ordinary attachment piece are still refused by today's check; with the outbox
   genuinely full the friend waits and resumes when receipts free rows, also across a restart; a friend still not started 2 hours after posting is
   marked "not sent"; **shared source (v9, new 2):** friend A succeeds, friend B's send fails and friend C is still *waiting*:
   B is *skipped*, C is sent from the same file, the own row stays `live`, the file and its quota charge are
   untouched, and the poster can still view the own copy and have it restored by a Flare switch-on, also across a
   restart between scheduling turns, until `E`; cancel removes unsent rows only; a fifth unfinished job is refused; **four jobs of 64 friends
   with every friend offline: the scheduler serves the jobs round-robin, the last friend starts within the
   7-wave bound, a friend not started in 2 hours is marked "not sent", and ordinary messages keep their 224
   data rows, 32 control rows and 2,048 acceptance records; a full day of friends flares (683 maximum clips)
   never exceeds the 2,048 shared budget; regenerated flare and class 2 receipts stop at `control_count() = 32`**. **100 friends is a
   scheduler-only unit test** of the round-robin function on a synthetic list; no endpoint is built with
   more than 64 contacts.
8. A reply opens the chat on a friend's flare and there is no reply on a nearby flare; the notification
   follows the lock-screen setting.
9. **Host plaintext:** expiry, hide, cap eviction, Hide me now, Enhanced security on and a Flare switch-off
   each close an open viewer, drop decoded images and temporary files, and ignore a retrieval that was in
   flight (its late success is deleted, not shown), before the screen reports done; a viewer open at `E` is
   closed at `E`.
10. **Attachment share (new 8):** with 32 incomplete flares on the phone (and separately 4 from one friend), an
   ordinary attachment is prepared, received and sent normally and no ordinary file is deleted; with ordinary
   attachments filling the slots, a flare is refused as "no room" and acknowledged; the flare byte share of one
   quarter of the limit holds for received and own flares, incomplete and held, and ordinary attachments keep
   three quarters.
11. Upload counts follow `1 + ceil(encrypted size / 61,440)` per friend. Upload bytes are reported as
   measured figures, not asserted.
12. **Piece ownership (item A, done and merged in `db24d6a`; these tests exist in `vault.rs` and are kept as the completed prerequisite list; runs without Flare):** an ordinary attachment from contact X receiving pieces: (a) pieces from X after the manifest are written, and the same bytes from contact Y with the same ID are refused and change nothing; (b) pieces from X **before** the manifest are held as early rows under X and drained when X's manifest arrives, while pieces from Y before X's manifest are held under Y, are not drained into X's attachment, and are dropped if Y's own manifest never comes; (c) a manifest from Y with the same ID is refused by the existing duplicate check and does not drain X's rows; (d) each case again with a restart between every step; (e) early rows in the old form (no chat) are deleted at open and never drained; (f) the 40-row limit and the one-hour keep still hold; (g) **group regression:** a group attachment, whose event `contact` field carries the group chat ID, receives its pieces before and after its manifest through the same helper and completes, and a piece from another group chat or contact with the same ID is refused; the key and the stored chat use the field's value unchanged; (h) a failed read of the stored chat (an `Err`) writes nothing and drops the piece without deleting anything.

13. **Cleanup against the merged store (v7 new 2, v12 new 1):** covered with 6.3.4 and 6.3.16. The merged item B tests (`endpoint/tests/attachment_store.rs`: a failed unlink and a failed publication rename then delete, each retried by a direct `Store::retry_deleting` call and by reopen, and the bounded, fair retry of 40 `Deleting` rows with the first 16 obstructed) cover the store on **ordinary** attachments and are not repeated. Flare's runs assert that the vault agrees with that contract: an `Err::Io` leaves the store row, marks and charge and the flare row `deleting`; `Ok` has released the store's charge before the flare row goes; no untracked file and no early release of either count. Periodic retry through `retry_deleting` is tested only under item B2, because no production caller exists; Flare's own sweep is tested here.
14. **Early-piece drain at admission (v7 new 3):** with Flare on and no other change: (a) all 5 pieces of a maximum clip arrive before the manifest, then the manifest: the flare is admitted, drained, published and viewable after the view, and the early rows are gone; (b) mixed order (2 pieces early, the manifest, 3 pieces late); (c) the drain completes the file during `admit_flare` and the process restarts before the snapshot stores, so the open sweep removes the half-admitted file with the intent row still in force and no unmarked file, **the early rows are still present**, and the retried manifest drains them again and the flare completes and publishes **with no new piece event**; (d) a storage error injected on the third of five drained pieces (after two succeeded) returns `Failed`, acknowledges nothing, leaves all five early rows, and the retried manifest is admitted cleanly with no leftover file or quota and completes from the same rows; (d2) `publish` succeeds and the snapshot commit then fails: the same result; (d3) a write error from `write_flare_piece` is distinguished from `Dropped` and from `WholeFileFailed` in the returned result; (e) the drain completes a file that fails the whole-file check, or the flare's `E` has passed: the outcome is `Refused`, the file is cleaned up, the record is `refused`, that chat's early rows for the ID are purged; (f) a refused manifest (policy off, cap, share, no room) purges only that chat's early rows; (g) in every case a **second chat's early rows with the same ID are untouched**, are not drained into the first chat's flare and age out normally; (h) an exact replay of an acknowledged piece does not recreate the piece event, so the order tests above are the only route to completion.
15. **ID collision with an ordinary attachment (v7 new 4):** an ordinary kind 5 manifest from contact X with ID I, one piece, then a kind 9 from X with the same ID I, then the remaining pieces: the kind 9 is acknowledged (its own record class 1, route 1, internet-only receipt) and no `flares` record and no flare intent exist; the ordinary attachment completes and publishes normally, its file, rows and quota unchanged by the collision, before and after a restart between each step; no ownership transfer. The same sequence with the kind 9 arriving **before** the ordinary manifest is refused as a duplicate by the flare record (first manifest wins), also after a restart. Repeat with the kind 9 from another contact Y: it is `Refused` with a record under Y's key, X's remaining pieces still complete, and Y's pieces for the ID are dropped. Also: the index entry is expired but the attachment is still held: the vault's lookup gives `Collision`, with the same result. Known deleted-flare suppression tests (6.3.5) still pass.
16. **Start-up order and resumable cleanup (v8 new 1 and 2, v9 new 1, v10 new 1 and 3):** (a) an outstanding unlink failure (the staging or final name replaced by a non-empty directory) during a flare deletion, so `Store::delete` returned `Err::Io` and the store row is `Deleting`: reopen **while the obstruction remains**, repeatedly; each open completes, ordinary messaging works, the flare is unavailable, the flare row stays `deleting` with its bytes in the flare share, the store row, both marks and the store charge are unchanged and no file is moved, and once the obstruction is removed the next open or sweep ends the store's deletion (both files, row, marks and charge) and then the flare row and its `cleanup_bytes`; (b) an `Err::Db` from the call, or a failed `attachment_owner`, is not taken for an unlink failure or for absence: the flare row, the store row and the charge are kept and nothing is moved or released; an injected `Err::NoSuchAttachment` is re-checked with `attachment_owner` and ends the flare row only if that now returns no row; (c) crash injection after each of cleanup steps 2, 3 and 4. For **step 3 with a genuinely successful deletion** (no obstruction; crash immediately after `Store::delete` returns `Ok`, before the flare row is removed), reopen: the `deleting` row has no attachment row, `Store::delete` is skipped, no file work is done, the flare row goes and `cleanup_bytes` is released, and the store holds no row, mark or charge. For **step 3 with an unlink failure** (crash after `Store::delete` returns `Err::Io`), reopen with the obstruction still there and then without it: the first open keeps the flare row `deleting` and the store row, marks and charge, the second ends the store's deletion and then the flare row. After step 2 and after step 4 each repeat the same; at no point is the flare share below the bytes the store still charges for the same attachment; (d) a lookup `Err` during the repeat keeps the flare row and the charge; a different current owner for the ID is never deleted: the flare row alone is removed and its `cleanup_bytes` released; **(e) interrupted publication (v9, new 1):** for a received flare and, separately, for `prepare_flare`, process death (i) immediately after `PublishRowCommitted` (final name recorded, nothing renamed) and (ii) after a publication rename error, before any cleanup began; each reopened **with the fault still active** (see (e2) for the fixtures): open succeeds, the pass has saved the charge and set the attachment row `Deleting`, `Store::recover` removes both files and then the row, marks and charge, ordinary messaging works, and with an obstruction (the directory fixture) the row, marks and charge stay across repeated opens until it is removed; **early rows for the ID are still present** and the retried manifest drains them again; an ordinary attachment in the same database is untouched and an ordinary attachment mid-publication still recovers as before. **(e2) Fixtures (v10, new 3):** (i) *directory fixture*: the final name is occupied by a non-empty directory. This tests unlink failure, the retained store row and repeated opens, and nothing about the recovery rename (recovery sees the final name and marks the row `Published`); (ii) *rename-failure fixture*: the final name is **absent**, the staging file is **present**, and the test-only fault of 5.3 makes the store's rename fail, so recovery really calls `fs::rename`. **Control:** the unchanged store with no pass fails `Vault::open` with the "attachment recovery" error at that rename. With the pass: before `Store::recover` the attachment row is `Deleting` (or gone), open succeeds, ordinary messaging works, no file is recreated, and cleanup completes where removal is possible. Run (ii) for a pending received flare, for an incomplete own preparation, and for **(e3) the live later-piece case (v10, new 1):** the manifest arrives first and the flare goes `live` and `Receiving` with some pieces; later pieces arrive; the last one is made to die at `PublishRowCommitted`, and separately to fail its rename; reopen with the fault still active in each of **three explicit clock cases (v11, new 2)**, `E` the local expiry and `W` the wire expiry (4.4; the envelope check `header.expires_ms > now` runs before the acceptance cache): **(1) `now < E`** (poster clock aligned): open succeeds, selector (d) has saved the charge, the row is `deleting` and then gone, the engine record is `deleted` with both expiries kept, a late piece and a fresh manifest for the ID are acknowledged and dropped, no file is recreated, and a healthy `live` flare and an ordinary attachment beside it are untouched; **(2) `E <= now < W`**, which exists only with a poster clock up to five minutes ahead (`E = now_at_receipt + 24 h`, `W` later): the same suppression holds and the media stays unavailable, the record and acknowledgements as in (1); **(3) `now >= W`**: the record and its acceptance entries are removed at `W`, a late piece and a fresh manifest are refused by the envelope check **without acknowledgement and without a vault event**, and nothing is recreated. Case (2) uses its own fixture (poster five minutes ahead) and is not asserted for an aligned clock. Suppression retention is not extended and the envelope check is not weakened to fit these cases. The same failure **without a restart** (a later piece whose `publish` returns `Err`) runs the tracked cleanup in the same step and reports the ID in `flare_gone`. No part of (e2) or (e3) needs C (retired); they run against merged B. The owner has allowed the test-only fault (5.3), so the control and every rename-failure case of (ii) and (e3) are **required**, not optional; (f) crash between the pass's steps 2 and 3 (charge saved, attachment row not yet `Deleting`): the next open finishes it; (g) a file that nothing can remove (the directory fixture, with every removal failing): open **succeeds**, because the store keeps the row `Deleting` with its marks and its orphan walk skips the named file; the row, marks and charge stay and nothing is released, and a later open removes them once the obstruction is gone. An unnamed, unmarked obstructed file is not produced by Flare and is not tested; (h) an `attachment_owner` `Err` and a different owner leave the attachment row and its files alone. None of these needs C (retired); they run against merged B.
17. **Helper deletions (v8 new 4):** (a) late-piece whole-file failure: the last piece of a flare fails the whole-file check, with an unlink failure injected: `Store::finish` deletes no attachment row, the vault's tracked cleanup calls `Store::delete`, which returns `Err::Io`; the store row stays `Deleting` with both marks and its charge, the flare row stays `deleting` and its bytes stay counted, in the same process and after a restart, and once the obstruction is removed the next sweep or open ends both and releases each count once; (b) own preparation failure with an unlink obstruction, the same states, and (c) with a failed publication rename (staging name and new final name both in the row): `prepare_flare` leaves the row, the cleanup calls `Store::delete`, which tries both names (removing both on success, or keeping the `Deleting` row and marks under an obstruction), with no file left that no row names; (d) **a failed `send_flare` for one friend runs no cleanup (v9, new 2, v10, new 2, v11, new 1):** a permanent failure leaves the own row, file and charge, marks only that friend *skipped*, and a capacity failure (including the outbox full while history is also full) marks nobody and leaves them *waiting*; a full history alone causes neither; and later friends are sent from the same file; the tracked cleanup runs after `prepare_flare` only for an **abandoned creation** (a crash or failure before the row is `live`, rolled back at once or at open) and for the own-copy deletion policy (expiry, individual delete, "Hide me now", Enhanced security), where the job is cancelled first so a waiting friend never reads a removed file; (e) every `Store::delete` call in `vault.rs` is checked to go through `delete_attachment`, and a flare ID passed to it runs the tracked cleanup while an ordinary ID behaves as before; (f) these run against the merged store (item B) and need no further store change.

### 6.4 Plan stage 3: capture and encoders (UI files)

1. **WebP on each API level:** an instrumented run on API 26, 29 and a level 30 or higher emulator encodes a
   photo through the path in section 3 and the output passes the structural gate (one `VP8 ` chunk) on all
   three; a forced `VP8L` or oversize output triggers the JPEG fallback and its whole-file gate (a progressive or ICC-bearing output is refused); quality 100 is never used.
2. A caption of 80 characters, of 81 (refused), with a line break and with an emoji; the caption is in
   the pixels and absent from every header and manifest field; the size ceilings apply after it is drawn.
3. Old or gallery images are refused; metadata is gone.

## 7. Open questions for the owner, each with a recommended answer

One question remains. **No rule in this document depends on the answer**; the text says which existing
owner rule stands until it is answered. (The reboot rule for hidden posters and the test-only rename fault were
answered on 20 December 2026 and are recorded as owner decisions in 1.8 and 5.3.)

| # | Question | Recommended answer |
| --- | --- | --- |
| 1 | **Clip captions need a decode and encode pass** (section 3), which is more heat and time than a caption on a photo. If the three-phone check shows it too slow or too hot, may captions on clips be dropped while photos keep them? Until then captions stay on both, as decided (Q9) | **Yes, as a fallback only** if the measured cost is bad; otherwise keep captions on both, as you decided |

## 8. What this spec does not do

It does not choose or add any codec, change any code, claim any measurement on a phone,
claim an audit, a cryptographic review or anonymity. It does not alter the nearby messaging
system. It does not decide any cryptographic policy as final: the signature, the header, the flare
ID and the throwaway key are proposals for review, and every one needs that review before stage 2 code.
The outside reviews of versions 1 to 6 did not assess cryptography either.

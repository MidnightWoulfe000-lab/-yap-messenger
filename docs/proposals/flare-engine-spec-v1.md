# Flare engine specification (stage 2 design)

**Status: proposal, not reviewed; do not implement.**

**Audience: the owner and the reviewer.** This is the written specification that
[the Flare plan](flare-v1.md) asks for before any code. It is a document only. It follows
the owner's answers in that plan, which are binding, and the stage 1 results
([codec notes](flare-codec-notes.md), [spread simulation](../../experiments/flare-spread-sim/README.md)).

Marks used:

- **Owner decision**: already decided in the plan; repeated here for the reader.
- **Proposal, needs review**: mine, not decided. Every cryptographic choice carries this mark.
- **Starting value**: a number taken from the simulation or guessed, to be tuned on real
  phones. The simulation assumed its own radio speeds; nothing here is measured on a phone.

No cryptographic or governance policy in this document is settled. Per `AGENTS.md` and
[SECURITY.md](../SECURITY.md), it needs its own review before stage 2 code. Stage 4 touches
protected files and needs the owner's approval on top (section 6).

## 0. What is already in the code (read-only check)

**Frame types in use** (`MeshFrames` in `MeshHub.kt`; `endpoint/src/mesh.rs` has the same
numbers): 1 `HELLO`, 4 `ENVELOPE`, 5 `ACK`, 6 `KEEPALIVE`, 7 `PAIR_FIND`, 8 retired
`DELIVERED` (never reused), 9 `GROUP_ENVELOPE`, 11 `OFFER`, 12 `WANT`, 17 `PAIR_HANDSHAKE`,
18 `PAIR_DATA`. The v3.1 proposal uses 10 for `PROBE` (not yet in the code's allowed list)
and the attachments proposal reserves 13 and 14 for direct transfer. 2, 3, 15, 16 and 19
upwards are unused.

**Three facts that shape the design:**

1. **An unknown frame type closes the link.** The check after `HELLO` is a whitelist; any
   other type fails it and the link is closed. So a phone running today's code would drop
   every link that carried a Flare frame. Unreleased, owner-only testing (memory:
   "unreleased, keep it simple") means no compatibility work, but stage 4 must never send
   Flare frames to a phone that has not first sent one itself (section 1.4).
2. **The per-link admission gate would close links under flare traffic.** Each link has
   `AdmissionGate(240 frames, 1 MiB)` per 60 seconds, and a failure closes the link. One
   flare is up to 262,080 bytes, so four a minute would trip it. Flare needs its own gate
   (section 6).
3. **Writes share two threads.** `MeshHub` writes through a pool of 2 threads and a queue of
   128. A slow Bluetooth write of a flare chunk could hold up messages on other links. Flare
   writes need their own small executor (section 6).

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
  link IDs or chats. It is generated from fresh randomness, not from any other key, so
  there is nothing to derive it from.
- **The throwaway name** is not stored or sent. Everyone computes it from the public key:
  take SHA-256 of `"Yap flare name v1\0" || public key`, then use bytes 0 to 1 to pick an
  adjective from a fixed list of 256, bytes 2 to 3 to pick a noun from a fixed list of 256,
  and byte 4 for a number 00 to 99 (byte 4 modulo 100). Example shape: "Quiet Heron 41".
  The word lists ship with the app and are the one thing both sides must share, so a
  list change needs a version change. It is only a label for people; **all rules use the
  full public key**, so a name collision (about 1 in 6.5 million pairs) has no
  effect on safety. **Proposal, needs review.**
- **When it changes (owner decision, question 2, answer B):**
  1. a new pair is generated every time Flare is switched on;
  2. the pair is replaced **6 hours** after it was made (a timer in the engine);
  3. the pair is discarded on "Hide me now". "Hide me now" also switches Flare off for
     that session and clears the store and queue (section 1.9). The plan's stage 4 line
     ("Hide me now switching Flare off") and question 2 agree this way: the next switch-on
     makes a new key. Question for the owner: section 7, Q3.
  4. Flare off, Enhanced security on, and app start all discard it too.
  The old private key is zeroised in memory and was never written to storage. Because the
  automatic switch-off is at 4 hours, the 6-hour timer only matters if a later change
  lengthens a session. It is kept because the owner chose it.
- **Never stored.** The key pair and the hidden lists live in memory only, so an app
  restart starts a new name. Nothing about them is put in the encrypted database, backups or logs.

### 1.2 Frame types

**Proposal, needs review.** Four new types in a block of their own, apart from every number
used, retired or reserved above:

| Type | Name | Direction | Purpose |
| --- | --- | --- | --- |
| 32 | `FLARE_OFFER` | sender to receiver | lists flares the sender can pass on |
| 33 | `FLARE_WANT` | receiver to sender | says which of them the receiver lacks |
| 34 | `FLARE_HEAD` | sender to receiver | signed header for one wanted flare |
| 35 | `FLARE_CHUNK` | sender to receiver | one piece of the media |

Types 15 and 16 and 19 to 31 stay free for the messaging side. Types 36 to 47 are held for
later Flare use. All integers are big-endian. Every frame starts with the type byte, as
all mesh frames do. Lengths below exclude that byte.

**`FLARE_OFFER` (32).** Offer ID (8 random bytes), entry count (1, from 1 to 32), then per
entry: flare ID (16) and media size (4). Length is exactly `9 + 20 × count`, at most 649.
The sender lists only flares it holds complete, verified, not hidden, not expired and
not already sent or offered on this link. It never lists a flare this link's phone sent to it.

**`FLARE_WANT` (33).** Offer ID (8), status (1: `0` answered, `1` busy), map (4): an
unsigned big-endian integer in which bit `i` (the value `1 << i`) means entry `i`.
Exactly 13 bytes. Bits at or above the entry count must be 0 or the frame is refused. This
copies the bit rule of `WANT` (§1.4 of v3.1). A `FLARE_WANT` for an unknown or already
answered offer is ignored. A busy answer wants nothing (a phone at its per-link cap,
section 1.7, answers busy).

**`FLARE_HEAD` (34).** Offer ID (8), entry index (1), header (86), signature (64): exactly
159 bytes. Header layout in section 1.3. Sent only for an entry the receiver wanted, and for
one entry at a time per link (no second head until the first flare is complete, refused or
timed out).

**`FLARE_CHUNK` (35).** Offer ID (8), entry index (1), chunk index (1), then 1 to 16,384
bytes of media. Longest frame 16,395 bytes (under today's `MAX_FRAME` of 65,555; `MAX_FRAME`
does not change). Chunks are **16 KiB (16,384 bytes)**, so a 262,080-byte clip is 16 chunks.
Small chunks matter: a message waits behind at most one chunk, about 0.4 s at the
simulation's assumed 40 KB/s Bluetooth speed.

The offer ID and entry index tie head and chunks to one offer. The chunk count is
derived, not sent: `ceil(media size / 16,384)`.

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
| media size | 4 | photo 1 to 102,400; clip 1 to 256,000 (section 3) |
| media SHA-256 | 32 | hash of the exact media bytes |
| duration, milliseconds | 2 | photo 0; clip 1 to 15,000 |
| width | 2 | 1 to 1,280 (photo) or 1 to 854 (clip) |
| height | 2 | 1 to 1,280 (photo) or 1 to 854 (clip) |

There is no caption, text, location, device field or free-form field. Fewer fields means
less to forge, less to moderate and less to leak (open question 10).

**Signature (64 bytes):** a libsignal XEdDSA signature, by the throwaway private key, over
`"Yap flare sig v1\0" || header (86 bytes)`. Because the header holds the media hash, the
signature covers the whole flare: any changed byte of media, kind, key or time fails the
hash or the signature. This is the owner's "sign it" (question 3). **Proposal, needs review**:
the domain-separation prefix and the choice of the libsignal signature (the only signature
scheme in Yap's dependencies).

**Flare ID (16 bytes):** the first 16 bytes of SHA-256 of `"Yap flare id v1\0" || header || signature`.
It is not sent with the head; both sides compute it (offers carry it so a phone can say
"I have that"). A receiver checks the head's computed ID equals the offer entry's, or
refuses it. Including the signature in the ID means an altered header with a valid
signature by another key gives a different ID. A repeat posting of byte-identical flare
data has the same ID, which is wanted. **Proposal, needs review**: 16 bytes of SHA-256
(128 bits, collisions not a concern at tens of thousands of IDs).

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
  sends no advert, and adds nothing to `HELLO` (which stays exactly 24 bytes). There is no
  capability field to add and none is wanted.
- A phone sends its first `FLARE_OFFER` on a link **only when Flare is switched on** (and
  only if the link had been up and its HELLO accepted, as for any frame). It sends no
  Flare frame at all when Flare is off. This is also the capability signal: a phone that
  has received a Flare frame knows the other side speaks Flare.
- A phone with Flare **off** that receives types 32 to 35 **drops them without closing the
  link and without any answer**. This must be new behaviour in stage 4 (today's whitelist
  closes the link). Phones running the old whitelist are not catered for (unreleased).
- A phone sends at most one `FLARE_OFFER` to a link until the peer has answered it with a
  `FLARE_WANT`. If no answer comes in 10 seconds, the engine marks the link "no Flare" and
  sends nothing more on it for the life of the link. No flare data is ever sent without a
  `FLARE_WANT` first.

### 1.5 Chunking and reassembly

For each wanted entry the sender sends `FLARE_HEAD`, then chunks `0` to `n-1` in order. The
receiver, per link:

1. Verifies the head (1.6). On any failure, refuses (the chunks that follow are dropped as "no head").
2. Allocates a buffer of exactly the media size. Never more, never from a size read after the head.
3. Accepts chunk `k` only if it is the next expected index, and has exactly 16,384
   bytes unless it is the last chunk (then exactly `media size − 16,384 × (n−1)`).
   Anything else is **refused**: out of order, repeated, short, long, an index at or above `n`.
4. After the last chunk, checks SHA-256 of the buffer against the signed hash. Only a match
   moves the flare to "complete". A mismatch discards the buffer and is a **strike** (1.6).

**Limits.**

| Limit | Value | On breach |
| --- | --- | --- |
| Flares reassembling per link | 1 | a second head is refused |
| Flares reassembling per phone | 4 | `FLARE_WANT` busy |
| Reassembly memory per phone | 4 × 256,000 bytes at most (about 1 MiB) | `FLARE_WANT` busy |
| No chunk for | 20 seconds | drop the partial flare, strike |
| Whole flare from head to last chunk | 120 seconds | drop, strike |
| Head without a matching wanted offer entry | immediate | refused |
| Chunk without a head | immediate | refused |

There is **no resume**: a link that drops mid-flare discards the partial flare. A flare
that fails reassembly can be received again from another link. Nothing is passed on until it
is complete and hash-checked (cut-through is not possible, because the hash is of the whole media).

### 1.6 Refusal rules

"Refuse" means the data is dropped and never stored or passed on. A **strike** counts
against that link; **3 strikes within 60 seconds close the link** (the mesh already
closes links on a protocol violation; this just keeps one honest mistake from doing it).
Strikes are per link and forgotten when the link closes.

| Case | Result |
| --- | --- |
| Frame length wrong for its type, unknown format or kind, bit set above entry count | refuse, strike |
| Public key does not parse | refuse, strike |
| Signature does not verify | refuse, strike |
| Computed flare ID differs from the offered ID | refuse, strike |
| Media size, duration, width or height outside the header limits | refuse, strike |
| Chunk out of order, repeated, or the wrong length | refuse the flare, strike |
| Chunk total size or hash does not match the header | refuse the flare, strike |
| Reassembly timeout (1.5) | drop the partial flare, strike |
| `captured at` later than `posted at`, or more than 120 s earlier | refuse, strike (a rogue app) |
| **Too old at arrival:** `posted at` more than **20 minutes** before this phone's clock | refuse, no strike (honest delay or a replay) |
| **Too new:** `posted at` more than **5 minutes** after this phone's clock | refuse, no strike (the 5 minutes copies `MAX_FUTURE_SKEW_MS` in `mesh.rs`) |
| **Too old to keep:** 20 minutes after this phone received it | delete, never offer again (1.8) |
| Already in the dedupe table | ignore; offer entry is declined in `FLARE_WANT` |
| Poster key or flare hidden on this phone | decline in `FLARE_WANT`; if it arrives anyway, drop |
| Link at its cap, or the phone's reassembly full | busy `FLARE_WANT` |
| Flare off, Enhanced security on | drop frames, no answer |

At posting time the phone refuses media whose capture time is more than **2 minutes** before
`posted at` (owner decision), and checks it again from its own clock. The 2-minute test
is a good-faith rule that a modified app could skip; receivers refuse a header that
breaks it, which stops only unmodified senders. The clock rule needs phones to have roughly
right clocks; a phone with a clock more than 5 minutes out sees nothing and its flares
are seen by nobody. Mesh v3.1 already relies on clocks within about 5 minutes for envelopes
(`mesh.rs`); open question 6.

### 1.7 Spreading budgets (starting values)

All **Starting value**, from the simulation (seed 20261220), not from phones:

- **Passing-on budget: 20 flares a minute per phone**, counted once per flare admitted to
  the pass-on queue (not once per link), **including the phone's own posts**. **Newest
  first** by *local receipt time*, not by `posted at` (a rogue could set `posted at` to look
  newest). A flare that waits **60 seconds** in the queue without being offered is dropped.
- **Per-link cap: 20 flares a minute accepted per link** (counted at the `FLARE_WANT`);
  over that, answer busy. The simulation showed a cap of 5 lets a rogue crowd out honest
  flares; 10 to 40 held (section C of `results.md`).
- **30% of each link reserved for messages.** Rule: after sending a flare chunk that took `t`
  milliseconds to write, the link sends no further flare frame for `0.43 × t` milliseconds
  (so flares use at most 70% of its send time); and **no flare frame is written while a
  message frame for that link is queued**. A message therefore waits for at most one
  16 KiB chunk. The simulation had no squeezing at 30%.
- **Own posts:** 2 a minute (owner decision), counted against the budget.
- **What the numbers mean.** In the simulation, 50 phones at 10% posting reached everyone at
  a budget of 10 to 20. At 500 phones and 10% posting, a budget of 20 gave a median reach of 43%;
  80 gave 98%. At 5,000 phones nearly every flare died near where it began at any budget up to
  80. That is the plan's "many nearby, not everyone". Raising the budget raises data: about
  5 to 9 MB per phone a minute at 20 to 40, in the simulation. The real figures need
  phones (stage 5). Do not claim more.
- Offered at most 32 entries per `FLARE_OFFER`, at most one offer outstanding per link,
  and at most one new offer per link per 2 seconds.

### 1.8 Dedupe, store and deletion

- **Dedupe memory: 20 minutes**, in memory only. It stores the 16-byte flare ID and the
  local receipt time (about 24 bytes an entry), capped at **8,192 entries** (about 200 KB).
  If full, the oldest entry goes first; the per-link cap (1.7) bounds how fast this happens.
  The entry is added when a head is accepted (before the media completes) and stays after
  the flare is hidden, deleted or fails. A flare is never accepted or passed on twice.
- **The store is in memory.** A complete flare's media is held in RAM, in a map keyed by
  flare ID. Total held: at most **48 MiB** across the phone (about 190 clips at 256 KB;
  starting value). If full, the oldest flare not currently being sent is deleted first.
- **Large clips and the player.** Android's players need a file or a data source. The engine
  hands the app a read-only `MediaDataSource`-style view over the in-memory bytes for
  playback. If a phone's player cannot use that, the app may write the clip to a **cache
  folder** (`cacheDir/flare/`) under these rules, the only ones permitted:
  - file names are random, never the flare ID or the poster's key;
  - the folder is private to Yap, outside the gallery and media scanner (no `MediaStore`,
    no `.nomedia` needed because it is in private app storage), and not in the backup
    set (cache is excluded from Android backup);
  - **never** in the carrier store, the message store, the encrypted database, the
    attachment store or any path the user can browse;
  - files are deleted at 20 minutes after receipt, when Flare is switched off, on "Hide
    me now", on Enhanced security, and **the whole folder is emptied at app start**
    (so a crash or kill leaves nothing for more than one restart).
- **Deletion at 20 minutes** is Yap's copy only: a screenshot or a "Save to my phone" (owner
  decision, question 1) is out of Yap's hands. Saving writes through the system's
  normal save path only when the user taps the button; Yap never saves on its own.
- **Passing on once, then forget.** A flare is offered to each current link once. **Proposal,
  needs review:** a link that opens later is also offered the flare, once, while the phone
  still holds it (20 minutes at most). The plan says "passed on at once to the phones it is
  linked to"; this adds links that open before the 20 minutes end, because otherwise a phone
  that moves loses everything it holds. The budget still applies. Open question 5.
- **Hidden flares are never passed on** and are not offered. Hiding a flare deletes its media
  and keeps the dedupe entry (so it is not accepted again). Hiding a poster deletes that
  poster's held flares, declines further ones in `FLARE_WANT`, and lasts until the key's
  6-hour life would end plus 6 hours, or Flare is switched off (owner decision, question 4:
  "as long as the name does").
- **4-hour automatic switch-off** (owner decision, question 7): a timer started at
  switch-on switches Flare off with the same clean-up as a manual switch-off. The user
  sees a notice that Flare has switched off; they may switch on again (new key). The
  timer is in the engine and not tied to the screen being on.
- **Enhanced security: Flare fully off** (owner decision): no posting, receiving, passing
  on, no key, and an empty store. It stays off for as long as Enhanced security is on, and
  the Flare switch cannot be turned on under it. Stage 4 wires this.

### 1.9 Switching off, "Hide me now" and app start

| Event | Key | Store, queue, dedupe, hidden lists | Flare after |
| --- | --- | --- | --- |
| Switch on | new | empty | on, 4 h timer starts |
| Switch off (manual or 4 h) | discarded | all cleared | off |
| "Hide me now" | discarded | all cleared | off (user may switch on, new key) |
| Enhanced security on | discarded | all cleared | off, cannot be switched on |
| App start | none | cache folder emptied; nothing was persisted | off until the user switches on |
| 6 hours after the key was made | replaced | store kept; own old posts remain for their 20 minutes | on |
| Nearby messaging switched off | discarded | all cleared | off (Flare needs that switch) |

Flare adds no setting beside the "nearby messaging" switch (owner decision, question 7)
except Flare's own on/off, which needs nearby messaging on. This matches the one-switch rule
in [local-mesh-v2.md](local-mesh-v2.md).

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

**What it cannot learn from Flare frames:** your identity key, contacts, address labels,
route token, link ID history, or whether you are the poster or just passing it on (a forwarder sends
the same bytes the poster did and adds nothing). Flare frames carry no field that
repeats a messaging value.

**What can leak, honestly:**

- **The first hop.** A phone that receives a brand-new flare from one link, and from no other,
  and soon after sees it nowhere else, may guess that the phone on that link posted it.
  Spread makes this weaker with more links, not impossible. There is no cover traffic and no
  delay hiding it. This is stated, not fixed.
- **The picture or the sound.** A filmer can be seen or heard. Yap cannot help.
- **Volume.** A neighbour sees that a link is busy with flare traffic.
- **Posting both ways.** In "your friends" plus "nearby" mode, a friend who sees both learns
  which throwaway name is yours (owner decision, 5 December; no extra warning).

**How linking to the phone or its messages is limited:**

1. Flare frames go only on links already open for messaging: no new adverts, no new
   discovery, no link made for Flare. `HELLO` is unchanged, so Flare adds no
   new thing for a radio observer to recognise.
2. The throwaway key is generated apart from the identity and never signs a message.
   No message frame carries the throwaway key and no flare frame carries a message
   label, route token, `OFFER`/`WANT` entry key or envelope.
3. Flare offers are separate frames from message offers (`32`/`33`, not `11`/`12`), so a phone
   cannot be asked "do you hold this message?" through a flare offer, and a flare offer
   names no mailbox.
4. The key changes at least every 6 hours and on "Hide me now", so a flare cannot be tied to
   an earlier session.
5. The existing link ID rotation (10 to 20 minutes) is untouched.
6. Nothing sent to strangers is permanent (the rule in `local-mesh-v2.md`): a flare is held 20
   minutes and never written to the stores that persist.
7. A chosen "friends" posting uses a different route (section 4), so a nearby
   observer never sees friends-only media.

This is **not anonymity** (as the plan says and `SECURITY.md` requires).

## 3. Media container rules

Owner decision: the phone's built-in encoders and decoders; no codec library.

**Photo: WebP lossy (Proposal, needs review; recommended).** Reasons: the engine's scarce
resource is radio capacity, and WebP lossy files are usually smaller than JPEG at the same
visual quality (recalled from upstream reports, **not measured here**; the stage 1 note
measured only AVIF against a JPEG, not WebP); Android's own `Bitmap.compress(WEBP)` produces
it, with no library, from API level 14 (minimum Yap SDK is 26), and `BitmapFactory` decodes
it on every supported phone; re-encoding strips EXIF and location. JPEG is the fallback
if the stage 5 phone test shows a phone with a poor WebP encoder. Receivers accept
**only** WebP (container `1`): one format, one decoder, fewer parser risks.

| Photo rule | Value |
| --- | --- |
| Container | WebP, lossy only (a lossless or animated file is refused) |
| Longest side | 1,280 pixels at most (resized before encoding) |
| Size ceiling | 102,400 bytes (the simulation assumed about 75 KB) |
| Metadata | none: the encoder is given a decoded bitmap, so no EXIF, XMP or ICC is carried; the receiver checks no `EXIF` or `XMP ` chunk exists in the RIFF, refusing if one does |

**Clip: MP4 (Proposal, needs review).**

| Clip rule | Value |
| --- | --- |
| Container | MP4 (ISO base media), written by `MediaMuxer` |
| Video | exactly one track, H.264 (`video/avc`) or HEVC (`video/hevc`); use HEVC where the phone has a hardware HEVC encoder, else H.264 (owner plan) |
| Audio | at most one track, AAC-LC (`audio/mp4a-latm`), mono or stereo, 16 to 24 kbit/s |
| Size | at most 854 by 480 pixels (either orientation), at most 15 frames a second |
| Length | at most 15 seconds (`duration` field at most 15,000 ms) |
| Video bitrate target | about 100 kbit/s, as in the codec notes |
| Size ceiling | **256,000 bytes**, whole file. It is under 262,080, so the same file also fits the "small attachment" limit friends mode uses (section 4), and about 15 to 20 KB above the codec notes' 215 to 250 KB estimate. If the encode comes out over the ceiling, the app re-encodes at a lower bitrate once, then offers a photo instead |
| Metadata | none beyond what the muxer writes; location is not set (`setLocation` never called); the app writes no creation time other than the muxer default zero where it can; receiver checks for a `udta`/`meta` location (`©xyz`) atom and refuses if found |

(The metadata checks in the receivers are cheap string checks, not a parser. Exact atoms
to check are left to the stage 2 test list.)

**Where the format is checked.** The engine (stage 2, Rust) checks only the **header
fields and the ceilings**, plus a short byte-level check of the first bytes: a WebP is `RIFF`
`....WEBP`; an MP4 has an `ftyp` box first. It does **not** decode or parse tracks. Track,
codec and length checks are made by the Android side before playback, through the platform
(`MediaExtractor`), see below.

**Decoder failure.** When a viewer or thumbnail asks the platform to decode and it fails
(a codec the phone lacks, bad data, a timeout of 5 seconds for a thumbnail):

- the tile shows "Can't play this clip here" (owner plan wording);
- the media is deleted from Yap's store and never retried;
- **that flare is no longer passed on** (the phone does not spread what it could not
  decode), and the dedupe entry stays so it is not taken again;
- nothing crashes: decoding runs only off the main thread and only after signature, hash and
  header checks pass, and a failure is caught as an ordinary error. No decode is done
  on receipt: a flare is passed on without being decoded, except that thumbnails are made
  lazily when the tile scrolls into view (the owner chose against hiding content
  until tapped).

A flare that is hostile at the decoder level is a real risk of any app that plays
strangers' media. Mitigations: platform decoders only (Android runs media codecs in a
restricted process, recalled, to be confirmed in stage 3), size and length caps, no
container parsing in Yap's own code, keeping the system updated, and no auto-play with sound.
This is a risk the owner accepts by adding the feature, and it should be in the review.

## 4. "Your friends" mode

**Owner decisions:** only over the existing internet route, never the mesh; media encrypted
once and each friend sent the key over their existing end-to-end session, reusing the
attachment design (question 16, A, after its own review); lasts 24 hours (question 14, B);
all friends (question 13, A); replies open the chat (question 15); notifications like
messages (question 6).

### 4.1 How it works (Proposal, needs review)

Friends mode is the existing **small attachment** path with a new message kind. Nothing
new is invented:

1. The media is the same file as nearby (WebP photo or MP4 clip, ceilings above), so it is
   at most 256,000 bytes and fits the attachment design's 262,144-byte encrypted limit
   ([attachments-v1.md](attachments-v1.md) §2).
2. **Encrypted once**: a fresh 32-byte file key and 19-byte stream nonce, XChaCha20-Poly1305
   STREAM, exactly as attachments §1 (the file is one encrypted file for all friends).
3. A **manifest** (`YAM1`, attachments §1) goes to each friend inside their existing
   end-to-end session as a new one-to-one `YEP1` kind. Kind `05` is the manifest, `06` a
   piece, `07` and `08` message extras; **`09` (next free; check again at stage 5)** is
   "flare": the `YAM1` manifest, then `posted at` (4) and `expires at` (4, `posted at` plus
   86,400). The manifest's kind byte gains the value `4` (flare); attachments allows only
   1 to 3 today, so that is a small change to the attachment parser. **Proposal, needs review.**
4. The friend's phone fetches and checks the pieces exactly as attachments §2 and §4 say
   (up to 5 pieces of up to 61,440 bytes, hash and per-segment checks, nothing shown until
   everything verifies).
5. Name and avatar are the poster's **real** ones, shown by the chat the friend already has.
   No throwaway key, no flare ID and no signature are used in this mode; the end-to-end
   session authenticates the sender.

### 4.2 A gap against question 16

The owner's text says "send each friend only the small key". The attachment design does not
have a shared download: **its pieces are separate envelopes, each addressed with that
friend's own label and wrapped with their own outer layer** (attachments §2). So the media is
**encrypted once** but **uploaded once per friend**: 5 piece envelopes plus one message per
friend. At 100 friends that is about 26 MB of upload for one 256 KB flare, over Tor to
public relays, and the attachments proposal itself notes that relays may refuse envelopes of
about 80 KB (internet-v2 stage 1). Only a shared blob (one upload, many keys) would
be "key only", and that needs storage nobody has designed. This is an open question for the
owner (section 7, Q1), with a recommended answer. It is a **finding, not a decision**.

### 4.3 Other rules

- **Lasts 24 hours.** The receiving phone deletes the media and the manifest 24 hours after
  `posted at` (or on receipt if later and there is no clock agreement problem; `expires at`
  decides). A flare's media is not kept in the gallery. Saving works as for nearby (owner
  decision, question 1). Pieces that never all arrive expire as in attachments.
- **The poster's own copy** is deleted at 24 hours too.
- **Capture rule:** the same in-app camera, 2-minute rule and re-encoding as nearby (the
  poster may choose nearby, friends, or both).
- **Posting in both modes** creates two independent flares: a signed one for the mesh and a
  `YEP1` kind `09` for each friend, with the same media (owner decision).
- **Posting limit:** 2 flares a minute (owner decision) and, **Proposal**, a ceiling of
  one friends flare a minute to bound uploads until the shared blob question is settled.
- **Replies open the chat** with that friend, with nothing pre-filled that names the flare
  (owner decision, question 15).
- **Notifications:** like a message from that friend, with the same lock-screen privacy
  setting; the text never shows more than the message setting allows (owner decision,
  question 6). Nearby flares never notify.
- **Enhanced security:** not stated by the owner for friends mode. Recommendation in Q7.
- **Groups:** not in scope. "All friends" means paired contacts, never a group (owner,
  question 13).

### 4.4 What the relay learns

Using the internet route's own properties (public Nostr relays through Tor, internet-v2),
unchanged by this feature:

- It sees **encrypted events of the same kind and shape as any attachment**: about 5 piece
  events of up to 61,440 bytes (larger when encoded) and one small message event, per
  friend, in a burst, addressed to rotating labels. It does not see that they are a flare,
  what the media is, or the friends' names.
- **Timing and size:** when you posted and roughly how big it was.
- **How many friends:** a burst of about `6 × friends` events at once suggests the number
  of friends flared. Whether bursts link to one sender depends on how internet-v2 hides the
  sender key and circuit; **I have not rechecked that and no claim is made**.
- It learns nothing from Flare that it does not already learn from an attachment.

It never sees the key (which is inside the end-to-end session) or the media.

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
  no files. It takes frames and a link ID and returns actions ("send this frame on that link",
  "deliver this flare to the UI", "delete this", "close this link"). That is what makes
  stage 2 testable without protected files.
- Modules: `header` (layout, signature, ID), `frames` (the four types and their parsers),
  `reassembly`, `store` (dedupe, in-memory store, hidden lists, deletion), `budget`
  (passing-on budget, per-link cap, reserve), `session` (key, 6-hour and 4-hour timers, switch rules),
  `names` (the throwaway-name lists).
- **Friends mode** (kind `09`) is **not** in this crate: it lives in the endpoint beside
  attachments, in stage 5, and needs the attachment code to exist first (it is "proposed, not
  built").

Stage 3 (capture, tab, viewer) is UI under the open files in `AGENTS.md` (`*Screen.kt`,
`YapApp.kt`, `res/`, and a new `FlareScreen.kt` and capture class), which are not protected,
and works against a fake feed.

### 5.2 The minimum hook points in protected files (stage 4; the owner's approval first)

The list is the plan's table, made exact. Each hook is the smallest change that does the
job; the Flare logic stays in `flare/`.

| File | Exact change | Exact reason |
| --- | --- | --- |
| `MeshHub.kt` (`MeshFrames`) | add constants 32 to 35 | the frame numbers must exist somewhere the readers can see |
| `MeshHub.kt` (`readLoop` whitelist and size checks, around the `check(type in ...)` and `when (type)` block) | allow types 32 to 35 with their length checks (`FLARE_WANT` exactly 13, `FLARE_HEAD` exactly 159, `FLARE_OFFER` from 29 to 649 and `(size − 9) % 20 == 0`, `FLARE_CHUNK` from 11 to 16,394); route them to a flare callback **only if Flare is on**, otherwise drop and `continue` | today an unknown type fails `check` and closes the link; this is the one place that decides what a link may carry |
| `MeshHub.kt` (`readLoop`, `frameBudget.allow(size)` ) | do not charge types 32 to 35 against the 240 frame / 1 MiB per minute gate; charge a separate flare gate (about 480 frames and 6 MiB a minute: 20 flares of about 270 KB, plus offers) | the existing gate would close the link at about four flares a minute (finding 2, section 0) |
| `MeshHub.kt` (`Peer.send` and `writes` pool) | a separate low-priority send path with its own one-thread executor; it writes a flare frame only when the peer's message queue is empty, then waits `0.43 × t` | messages must never wait behind flares, and the shared 2-thread pool must not be held by slow chunk writes (finding 3) |
| `LocalMesh.kt` | pass the flare callback through to `MeshHub` and expose "links up/down" to the engine (it already calls `hub.connections()`) | `LocalMesh` builds `MeshHub` and owns the `record` callback, so this is where the callback is passed in |
| `FloodGuard.kt` | **no change** to its message logic; at most one new, separate `allowFlare(link)` method with the per-link cap of 20 a minute | the plan lists it (question 11); the cap could instead live in the `flare/` crate, which is preferable, so this change should be avoided unless the review wants one shared guard |
| `MeshService.kt` | start the Flare timer and keep passing on with the screen off; stop it on the nearby switch | the plan's background rule; the service owns the nearby switch lifecycle |
| `SecureModel.kt`, `NativeBridge.kt` | host glue only: switch Flare off on Enhanced security and "Hide me now" (and with the nearby switch), add Flare calls into the native library | these own the switches and the Rust calls |
| `native/android/src` (JNI) | a small set of calls into `flare/`: `flare_on`, `flare_off`, `flare_frame`, `flare_post`, `flare_tick`, `flare_hide` | the Rust engine has to be reachable from Kotlin; this follows how `endpoint` is reached today |
| `endpoint/src/mesh.rs` | **none** if Flare is not run inside the endpoint; the engine stays in `flare/` | adding Flare there would widen the protected surface for no gain |
| `AndroidManifest.xml` | none expected: the camera permission is held for pairing; no new permission, service or receiver | listed in the plan only "if capture needs a new permission" |
| Tests in `android/app/src/test/` and `androidTest/` | existing ones unchanged; new ones added beside them | AGENTS.md says existing tests must pass unchanged |

Stage 5 (friends mode, not mesh) adds, in `endpoint/`: the `YEP1` kind `09` and the
manifest kind `4`. That is a separate approval; it is unrelated to the mesh hooks.

## 6. Test lists

### 6.1 Stage 2: the engine (`flare/`, no protected files)

Test vectors are fixed byte strings in the crate's tests, so another implementation can check them.

1. Header: encode and decode a known header; every field limit (just in, just out); an unknown
   version, kind or container is refused; `captured at` after `posted at`, or 121 seconds
   before it, is refused; a trailing byte is refused.
2. Signature: a valid flare verifies; one flipped bit anywhere in the header, the signature, or the
   media each fail; a signature made by a different key fails; the domain-separation prefix
   is tested (a signature for another context fails).
3. Flare ID: a fixed vector; a head whose computed ID differs from the offered one is refused.
4. Frames: each of 32 to 35 at its minimum, maximum and one byte either side; an offer count
   of 0 or 33; a `FLARE_WANT` bit at or above the count; a wrong length for every type.
5. Chunking: a media size of 1, 16,384, 16,385, 262,080 and 256,000 gives the right chunk count
   and last-chunk size; chunks in order assemble and the hash matches.
6. Refusals: out-of-order, repeated, short, long and extra chunks; a chunk with no head; a
   head with no `FLARE_WANT`; a changed byte in the last chunk (hash mismatch); a chunk
   count over the limit; each refusal is a strike and 3 in 60 seconds closes the link.
7. Reassembly limits and timeouts: 20 seconds with no chunk, 120 seconds in total, a second
   head on a link mid-flare, a fifth flare phone-wide (busy), the memory cap; all tested with an
   injected clock.
8. Age: `posted at` 20 minutes and 1 second old is refused; exactly 20 minutes is accepted;
   5 minutes and 1 second in the future is refused; a flare is deleted 20 minutes after
   receipt; it is not offered after it is deleted.
9. Dedupe: a flare is never accepted twice, never offered back to the link it came from, never
   passed to a link twice; the entry survives a hide and a delete; it ends at 20 minutes;
   the 8,192 cap evicts the oldest.
10. Budget: 21 flares in a minute pass 20, newest first by receipt time (a `posted at`
    set to look newest does not jump the queue); own posts count; a flare queued over 60
    seconds is dropped; the per-link cap answers busy at the 21st.
11. Reserve: after a chunk taking `t`, no flare frame for `0.43 × t`; a queued message
    frame always goes first; the store never holds more than 48 MiB and evicts the oldest not
    being sent.
12. Hidden: a hidden flare is never offered or passed on; a hidden poster's flares are declined
    and deleted; hides end as specified; hiding a flare does not stop its dedupe entry.
13. Session: new key on every switch-on; replaced at 6 hours exactly; discarded on switch-off,
    "Hide me now", Enhanced security and nearby-off; 4-hour auto-off clears everything;
    the Flare switch cannot turn on under Enhanced security; nothing is written to any file.
14. Name: the same key always gives the same name; the lists have 256 entries; a changed
    key gives a different name; no field of a flare frame equals any identity-derived value
    (a test builds an identity and a session and compares every byte sent).
15. Rogue: one link inventing 200 flares a minute is held to its cap; honest flares on other
    links are unaffected; a rogue with a new key per flare is limited by the cap, not the
    signature.
16. Crowd: a deterministic in-crate replay of the stage 1 simulation (same seed, same settings) gives
    reach within a stated tolerance of `results.md`. (The simulation and this engine
    are two implementations; large disagreement means one is wrong.)
17. Fuzz and property tests: random bytes into each frame parser never panic, never
    allocate more than the media size, and never accept a flare whose hash is wrong.

Nothing here claims radio, battery or audit results (`AGENTS.md`).

### 6.2 Stage 4: mesh wiring (protected files; owner approval first)

1. **The existing mesh and message tests pass unchanged**, JVM and instrumented.
2. A phone with Flare off receives types 32 to 35 and keeps the link open, answers nothing,
   stores nothing.
3. A phone with Flare on accepts the new types; any other unknown type (for example 40)
   still closes the link.
4. The existing per-link gate (240 frames, 1 MiB) is unchanged for messages and does not
   count Flare frames; a flood of Flare frames is limited by the Flare gate and does not
   close the link until its own limit.
5. **A message is never delayed by a flare flood**: with a flare queue full on a link, an
   `ENVELOPE` is written within one chunk time; the 30% reserve holds; the shared write
   threads are never all held by Flare writes.
6. A flare is never sent twice to one link, and never to the link it came from.
7. No `FLARE_OFFER` is sent before the first message `HELLO` is accepted, and none when Flare is off.
8. Enhanced security on: Flare off, store empty, no Flare frame sent or accepted; the
   switch cannot be turned on. "Hide me now": Flare off, key discarded, store empty. Turning
   nearby messaging off does the same.
9. `HELLO` is byte-for-byte unchanged, and an observer test confirms no new advert or
   discovery frame is sent when Flare is on.
10. The 4-hour timer survives the screen turning off and the service restarting; killing the
    app deletes the cache folder contents at next start.
11. A flare and a message through the same link at the same time both arrive intact, with
    the sizes at their maxima (65,555-byte frame and 16,395-byte flare chunk).
12. Real-phone checks (stage 5 of the plan, not tests): heat, battery, message latency,
    throughput with several phones, the camera-only rule, deletion after a kill. An
    emulator proves none of these (`AGENTS.md`).

### 6.3 Later (friends mode, stage 5 of this spec)

Kind `09` encode and decode; manifest kind `4` accepted only for kind `09`; 24-hour expiry;
the same media for nearby and friends; per-friend upload counts match 5 pieces plus one;
a reply opens the chat; the notification follows the lock-screen setting. These depend on
attachments being built.

## 7. Open questions, each with a recommended answer

| # | Question | Recommended answer |
| --- | --- | --- |
| 1 | **Friends mode uploads once per friend** (4.2): the attachment design has no shared download, so 100 friends cost about 26 MB per flare. Accept that for the first release, or design a shared blob? | **Accept per-friend pieces for v1**, with the one-a-minute friends limit and a plain upload progress. Design a shared blob only if real use shows the cost. Do not promise "key only" until it exists |
| 2 | **Photo format**: WebP lossy (recommended here) or JPEG? | **WebP lossy**, confirmed by measuring size and encode time on three phones in the stage 1 phone test; fall back to JPEG if a phone's WebP encoder is poor |
| 3 | **"Hide me now"**: switch Flare off and clear everything (this spec), or only change the key and keep Flare running? | **Off and cleared**; the user switches back on for a new key. It matches the plan's stage 4 text and is the safer reading |
| 4 | **Link frame number block**: 32 to 35 (this spec) or 15, 16, 19, 20? | **32 to 35**, leaving the low gaps for messaging growth |
| 5 | **Offer a held flare to links that open later** (1.8), within its 20 minutes? | **Yes**, once per link; otherwise a phone that moves loses everything it holds. The budget still applies |
| 6 | **Clock skew**: refuse flares whose `posted at` is more than 5 minutes ahead or 20 minutes behind, so a badly wrong phone clock sees and posts nothing. Alternative: no clock check and use only receipt time | **Keep the clock check.** It limits a replay or a very old flare re-injected into a crowd. The cost is a clock more than 5 minutes out, rare on phones with network time; v3.1 already assumes this |
| 7 | **Enhanced security and friends flares**: the owner said Flare is "fully off" for nearby. Does that include "Your friends" mode? | **Yes: fully off for both**, as one switch is simpler, and friends flares can wait. Ask the owner; this one changes the privacy promise |
| 8 | **Per-link gate for flares**: where does the 20 a minute cap live: in `flare/` (recommended) or `FloodGuard.kt` (plan)? | **In `flare/`**, so `FloodGuard.kt` stays untouched; one fewer protected change |
| 9 | **Sign with the libsignal XEdDSA signature** (this spec) or another scheme already in the dependencies? | **The libsignal signature**, as the only signature scheme Yap's dependencies expose, and the one the identity already uses. Needs a cryptographic review of the domain prefix and the 86-byte header |
| 10 | **Captions or text on a flare?** (none in this spec) | **None for v1.** Text invites abuse and needs moderation tools Yap does not have. A friends flare can be replied to in chat |
| 11 | **Where media is held**: memory only, or the cache folder for large clips? | **Memory first**; use the cache folder only if a phone's player cannot play from memory, under the 1.8 rules |
| 12 | **Decoder failure stops passing on** (section 3). | **Yes.** A phone should not spread what it could not play. Consider the cost: a flare that fails on a minority of phones still spreads through the rest |
| 13 | **Budget and cap numbers** (20 a minute, 30% reserve, 60-second wait): | **Keep as starting values**, to be set from the stage 5 real-phone trial; do not publish them as promises |
| 14 | **Dedupe entry limit** of 8,192 and the 48 MiB store | **Keep as starting values**; revisit after the real-phone trial |

## 8. What this spec does not do

It does not choose or add any codec, change any code, claim any measurement on a phone,
claim an audit, or claim anonymity. It does not alter the nearby messaging system. It does
not decide any cryptographic policy as final: the signature, the header and the throwaway
key are proposals for review, and every one needs that review before stage 2 code.

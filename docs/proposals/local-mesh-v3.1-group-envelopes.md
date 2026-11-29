# Local mesh v3.1: group messages, message routes and friend names

**Status: revised after two reviews, then updated after Codex's fifth to fourteenth and Gemini's fifteenth to seventeenth reviews (28 November
2026; the seventeenth removed the nearby clock note from Part 3's clock rule; the twenty-second, by Codex (group only), added the `PAIR_DATA` join, attempt-scoped completion and merged-removal cases to the Gate 6 vectors; the twenty-first, by Codex (group only), widened the Gate 6 vectors for the old-generation exception and `YGJ1`; the twentieth, by Codex, recorded the owner's decision to start gates 1, 4 and 5 and aligned the Gate 6 line with the old-generation label rule; the nineteenth, by Codex, added regression lines to the gate checklists; the eighteenth, by Codex, fixed `WANT` and `ACK` framing in §1.4, the starting-week note in §3.4, and the gate checklists (explicit vector assignments, B15, Gate 6 wording); the fifteenth added the gate checklists and the sixteenth extended them; the fourteenth labelled the size table as measured on the old layout; the thirteenth added the own quota and the low-storage switch scope to "What the limits really are" and §3.9; the tenth changed only the gates note, the eleventh nothing, and the twelfth the privacy summaries in §1.3 and §3.9); do not implement yet and it needs another review.** Codex reviewed this
proposal and [rotating address labels](rotating-address-labels.md) twice on 27 November
2026: five High and nine Medium findings the first time, nine High and six Medium the
second. This revision answers the second review and records the owner's decisions of
the same day; [the first response](../audit/2026-11-27-local-mesh-v3.1-response.md) and
[the second response](../audit/2026-11-27-local-mesh-v3.1-second-response.md) map each
finding to its change. It needs another review. Part 3 adds new cryptography
(recognition tags) and needs a security review before any code. Builds on v3. It
changes v2's copy rules (§1.3) and retires v2's `DELIVERED` frame (§1.2).

Mesh v4 (link topology) is shelved: in simulation it made delivery worse and no fix has
been found yet (project owner, 27 November 2026). Nothing here depends on it.

**Audience: the project owner, coding agents and maintainers.** Read with
[local-mesh-v2.md](local-mesh-v2.md) (store and forward, spray and wait, carrier
storage, flood slow mode), [local-mesh-v3-proximity-wifi.md](local-mesh-v3-proximity-wifi.md),
the [group encryption proposal](group-encryption-v1.md) §3.4, §3.7 and §3.9,
[rotating-address-labels.md](rotating-address-labels.md),
[encrypted pairing](encrypted-pairing.md) and the
[endpoint contract](../android-endpoint-v1.md). Every file this touches is protected
(see `AGENTS.md`).

## One update

v3.1 ships in a single update together with rotating address labels (including the
outer wrapper for one-to-one messages), encrypted pairing, group encryption,
[local storage](local-storage-v1.md), [small photos, voice notes and files](attachments-v1.md)
(big attachments, sent directly between two phones, move to a later update; owner, 28
November 2026), the 128-contact limit, the clean-ups listed under "Also in this update" and the screen
changes. Every phone is updated and re-paired: there is
no compatibility with older builds (owner, 27 November 2026; all test phones belong to
the owner). The envelope format version goes up by one. An older envelope or frame is
refused, and on upgrade the carrier store and any unsent outbox envelopes in the old
format are deleted rather than converted.

The internet relay server is switched off in this update. The app shows it as "Coming
soon". It gets its own design later (see "Not covered"). Today's code still uses the
relay if an address was saved: `SecureModel.pump()` reads `relay_url`, reconnects,
polls, offers outbox packets and carried packets, and `InternetRelay` callbacks receive
and acknowledge traffic. Every one of those paths is switched off in code, and a saved
address is ignored. A "Coming soon" screen alone does not turn it off.

### Also in this update (owner, 27 November 2026)

- **One device per person, for good.** Multiple devices per identity are no longer
  planned. A lost or replaced phone starts a new identity and re-pairs. The `AddDevice`
  and own-device revocation events in `groups/` are removed, with their tests
  ([GROUP_MECHANICS](../GROUP_MECHANICS.md) §5).
- **A private signing key.** Today every build is signed with the public
  `android/app/debug.keystore`, so anyone can make an app Android treats as Yap.
  Android does support signing-key rotation (APK Signature Scheme v3), but this update
  moves to a fresh private key instead of a rotation lineage, because everyone
  reinstalls anyway and a clean start is simpler. This update moves to a private key: the owner creates it, keeps an offline backup and may keep one encrypted cloud copy (see `docs/signing.md`),
  and stores it as a GitHub Actions secret that CI writes out only while building. The
  public keystore is deleted from the repository. The debug updater keeps checking
  that an update carries the same key. Note that `DebugUpdater.checkSignature()` skips
  its pre-check on Android 8.0 and 8.1 (API 26 and 27); Android's installer still
  enforces the signature there. Because everyone reinstalls for this update
  anyway, no one loses data twice. Losing the private key would mean no further
  updates, so the backup is not optional.
- **The old unencrypted Bluetooth chat is removed** (`YapBluetooth.kt` and its use in
  `MainActivity.kt`, its screens and tests). All messaging goes through the encrypted
  endpoint. `AGENTS.md` and `SECURITY.md` are updated to match.
- **Nearby messaging survives reboots and battery savers.** A `BOOT_COMPLETED`
  receiver restarts `MeshService` after the phone restarts, only if the user's saved
  nearby setting is on, after storage is ready and the permissions allow it, and with
  the existing foreground notification and a reliable way to stop it (to confirm on
  Android 12 to 15, which limit what may start from boot). The first
  time nearby messaging is switched on, the app asks once to be left out of battery
  optimisation (`REQUEST_IGNORE_BATTERY_OPTIMIZATIONS`), explaining why. If the service
  is still being killed, Settings shows a short guide for that phone maker.
- **The clock rule:** a clock that goes backwards no longer locks the app. Yap's
  working time never goes back (one accepted exception: by up to 1 hour after the carrier store is recreated, local storage §8) and keeps ticking on the phone's stopwatch; a forward
  jump of more than 2 days waits for the user to confirm before anything is expired or
  deleted; nearby phones play no part in the clock, and links never send or ask for
  clock time (seventeenth review; [local storage](local-storage-v1.md) §8).

| Part | What it adds | Main files |
| --- | --- | --- |
| 1. Delivering to many | Group envelopes reach every member; no phone is sent what it already has; nobody can ask a phone whether a message is for it | `MeshHub.kt`, `SecureModel.kt`, `core/src/envelope.rs`, `core/src/relay.rs` |
| 2. Message routes | Message details shows a reported route | `endpoint/src/engine.rs`, `SecureModel.kt`, `ChatSession.kt` |
| 3. Friend names | Mesh activity recognises a live link to a paired friend | `endpoint/src/engine.rs`, `MeshHub.kt`, `SecureModel.kt`, native bridge |

All three keep the v2 rule: nothing sent to nearby strangers may be permanent or
trackable.

---

## Part 1: delivering to many

### Why

Today every envelope has **one** recipient, and the nearby mesh is built around that:
- Spray and wait: a carrier holding its last copy offers it only to the recipient.
- `DELIVERED`: when the recipient has the envelope, carriers delete their copies.

A group message has up to 127 recipients, and so does a batch of key hand-overs after
someone is removed (group encryption §3.9). Under the current rules the first member to
receive one would send `DELIVERED`, and every carrier would delete it before the other
members got it. Carriers also cannot tell who the members are: group envelopes carry
hourly labels only members can recognise.

Both of today's ways of finding the recipient also tell others who it is. A carrier
with a last copy learns which phone took it, and `DELIVERED` announces "this was for
me". This part replaces both, for one-to-one and group envelopes alike.

### What the limits really are

A phone carrying nearby messages holds up to **10,000 envelopes and 64 MB**, oldest
(by local acceptance time) deleted first when full. The byte limit counts envelope
bytes, not database overhead. The native carrier also accepts at most 256 KB per
connection per minute and 1 MB per minute in total (`native/android/src/lib.rs`).
**Own-only rows** (a one-to-one last copy kept only because this phone recognises it)
have their own quota, 1,000 rows and 32 MB, outside these limits, and never cause
carrier eviction (local storage §5, thirteenth review). If it is full, a new own-only
last copy is dropped and `ACK`ed as a stranger would.
(The internet relay server's limits, 1,024 envelopes and 8 MB, do not apply here.)

*Measured on the layout before the creation-time field (group encryption §5), until
the encoder is remeasured in gate 1:*

| Event, group of 128 | Envelopes | Size | Share of one phone's carrier store |
| --- | --- | --- | --- |
| Removal, every session open, 1 event | 127 | about 7.3 MB | about 10% of the space |
| Removal, every session open, 16 events | about 381 | about 14.9 MB | about a fifth |
| Removal, new sessions, 1 event | about 635 | about 34 MB | about half |
| Removal, new sessions, 16 events | about 762 | about 41 MB | about two thirds |

These are the largest cases measured (group encryption §3.9), not proven maximums;
limits are enforced from actual encoded bytes. At 1 MB a minute, taking in the last
row takes a carrier over half an hour.

### 1.1 The envelope header

Two new bytes go into the authenticated part of the header:

- **Routing class:** 1 for one recipient, 2 for many.
- **Starting copies:** the number of copies the sender started with, 1 to 96 for class
  1 and 1 to 255 for class 2. It never changes after sending.

`Header::binding()` grows from 68 to **70 bytes**, in this order:

| Offset | Bytes | Field |
| --- | --- | --- |
| 0 | 4 | magic and version (version goes up by one). **Magic `YAP\x02`**: the planner's reading of "version goes up by one", approved by the owner for the vectors; not stated before |
| 4 | 1 | routing class |
| 5 | 1 | starting copies |
| 6 | 16 | message ID |
| 22 | 16 | destination label |
| 38 | 16 | sender hint |
| 54 | 8 | creation time (ms, big-endian) |
| 62 | 8 | expiry time (ms, big-endian) |

The hop byte stays outside the binding, straight after it (encoded byte 70), and the
relay key still zeroes it before hashing. The four-byte ciphertext length stays as it
is today, so it takes bytes 71 to 74 and the new envelope header is **75 bytes**
(73 today). The Rust decoder, `core::relay::peek_stored()` and the Kotlin offsets all
move with it. Because both new bytes are in the binding,
they are covered by the relay key, by the effort stamp and by the outer wrapper's
associated data (rotating address labels §5, group encryption §3.4, both updated to 70
bytes). Changing either one gives a different relay key and breaks the stamp. The Rust
decoder, `core::relay::peek_stored()`, the Kotlin code that reads hops, destination and ID at fixed offsets
(`SecureModel.kt` `envelopeKey()` and `receive()`), the size checks and the outer-layer
test vectors all change together. A phone checks the class and starting copies before
doing anything that depends on them: a class other than 1 or 2, or starting copies of
0 or above the class limit, is refused.

Nearby, a group envelope travels in a new frame, `GROUP_ENVELOPE` (9), laid out like
`ENVELOPE` (§1.4). A phone refuses a frame whose type disagrees with the envelope's
class, and stores the class with the envelope in the same write. Every later rule reads
the stored class, never the incoming frame. A second arrival with the same relay key
but a different class is refused; this is a check against inconsistent data, since a
different class already means a different relay key.

The class says only that an envelope has many recipients. It does not say which group,
who sent it, or whether it holds chat or keys. Carriers check the stamp and the
structure; they cannot check who wrote an envelope.

*What strangers can still see:* a phone sends or carries group traffic. Over time
they can also guess at group activity from sizes, bursts, how long envelopes stay and
how they move, and a large hand-over batch may stand out by size. They cannot tell
which group, or read anything. This is the accepted cost of group messaging working at
all.

### 1.2 `DELIVERED` is retired

No phone sends `DELIVERED` (frame type 8) any more, for either class, and a phone
ignores one if it arrives. Frame type 8 is not reused. A carried envelope is deleted
when it expires (24 hours), when it is evicted, or when its copies are used up (§1.3),
never because the recipient has it. The sender still stops offering a one-to-one
envelope once the encrypted receipt arrives.

This costs storage, since carriers keep copies for the full 24 hours. The copy-count
simulation found storage far below the limit at today's load (§1.3).

### 1.3 Copies

The same rules apply to both classes (owner, 27 November 2026):

- **Starting copies:** **96** for one-to-one (up from 12) and **255** for group
  envelopes, the most one byte allows (owner, 27 November 2026). The sender writes
  this into the header (§1.1). Rust `MAX_COPIES` and Kotlin `Spray.MAX_COPIES` become
  limits per class.
- **Splitting.** A holder with `n` copies, `n` of 2 or more, gives `floor(n / 2)` to a
  phone that wants it and keeps the rest. A phone refuses an allocation larger than
  the envelope's starting copies.
- **No hops left.** A holder cannot tell a recipient from a stranger, so a split
  allocation with no hops left is sent as a last copy: to any phone not yet sent a last
  copy, the holder keeping its own allocation (nothing is debited); the recipient or
  member keeps it, a stranger drops it.
- **The last copy.** A holder with one copy offers it, marked as a last copy, to every
  phone it meets that has not seen the envelope, and **keeps its own copy** until it
  expires. The phone that receives it decides privately what to do.
  - the one-to-one recipient reads it and stores the message as its own;
  - a member of the group reads it and keeps it as a last-copy holder itself, so
    members carry group messages to each other;
  - anyone else drops it without storing it, and remembers its relay key for 24 hours
    so it is not sent another last copy (§1.4). It still accepts a split allocation
    of that envelope later and carries it like anyone else. (In simulation, refusing
    those too cut delivery noticeably, because phones that had seen a last copy could
    no longer help spread the split copies.)

  In every case the receiving phone sends the same `ACK` bytes at the same step: after
  the label lookup and the store-or-drop decision, before any inner (libsignal)
  decryption. A batch matched only through its piece directory first needs a bounded
  outer-layer opening to decide (group encryption §3.11, which gives the full receive
  order). So the `ACK`
  itself does not say which of the three happened, and nobody is asked whether an
  envelope is theirs. The `ACK` means "handled", never "stored". The time taken
  differs between storing and dropping, and between a plain envelope and a batch (up
  to 128 label lookups); this proposal does not claim the paths are indistinguishable
  by timing, which needs measuring once built.
- **The recipient behaves like everyone else.** A one-to-one recipient given a split
  allocation carries it like any carrier, so its later behaviour on links does not
  show that the message was for it. **Two named exceptions** (twelfth review): a group
  member that receives a last copy offers it onwards, which discloses group membership
  (§1.4, group encryption §3.11 "Last copies, by class"); and when storage is nearly
  full the phone may keep only envelopes it recognises, unless the separate low-storage
  switch is on (local storage §5, "The write class").

So, with honest phones, at most 96 strangers store a one-to-one envelope and at most
255 a group envelope, plus the members themselves. Every phone those holders meet
receives a last copy once and drops it. Junk nobody recognises is never stored by
those phones and never travels further than one step from a holder. Duration is still
bounded by the 24-hour lifetime, and depth by 8 hops.

**The cost.** A last-copy holder sends the envelope once to every new phone it meets
for up to 24 hours. In the corrected [copy-count simulation](../../experiments/copy-count-sim/FINDINGS.md)
this delivered about as well as asking each phone whether a message was its own (within
a few per cent in every scenario, which five seeds cannot tell apart from noise), but
sent each message about as many times as unlimited flooding does: nearly every phone
near a holder is sent it once. Those phones store nothing and pass nothing on. In the simulation's
busiest scenario (`crowd`, 800 phones, about one message per phone per day) the busiest
phone held 208 envelopes on average across seeds and 232 at most, against the 10,000
limit; these count envelopes only, with no bytes and no eviction. That occupancy is a
sample at light load, not a bound: the resource caps (10,000 envelopes, 64 MB, the
per-minute intake limits) bound storage, and nothing here replaces them. At
light load every link stayed within its limits; under heavy chat load this traffic
would fill links sooner. Real phones must confirm that it fits within the link and
native limits. *For the reviewer:* if it does not, a holder could send a last copy to
at most a fixed number of new phones, at some cost to delivery.

**What the copy limit assumes.** The limits above hold only while phones follow the
rules. A modified app can:
- keep a last copy it should drop, and spray it onwards;
- claim more copies than it was given, up to the envelope's starting copies, and
  spread captured envelopes as well as its own. (v2's claim that copy lies spread only
  the liar's own messages is wrong.)

The starting-copies byte stops anyone raising an envelope above what its sender chose,
but it does not stop a liar spending that allowance again and again: it bounds one
allocation, not the total across the network. Every phone's own storage, ingress and
egress limits stay the real defence, and they do not depend on anyone's honesty. There
is no membership or recipient proof: designing one would need its own reviewed
proposal, and it would itself reveal who receives what.

**Why these numbers.** The corrected [copy-count simulation](../../experiments/copy-count-sim/FINDINGS.md)
of 27 November 2026 tested 12 to 96 copies for one-to-one and 32 to 255 for groups, one
at a time, under these rules, in six invented towns. Where everyone passes through the
same busy places, every count reached everyone. Where people stay in their own
neighbourhoods, 12 copies reached 75 to 78% of recipients, 64 reached 96 to 97% and 96
reached 97 to 99%; for a group of 30, 32 copies got a message to every member only
about 40% of the time, 192 did so 81 to 97% and 255 85 to 97%. These are results from
an idealised model, not an optimum: they support
trying higher counts, and must be checked on real phones. A rule where every phone
passes an envelope on a fixed number of times was considered and rejected: in the
simulation, 4 times each spread junk to nearly every phone.

### 1.4 Offers, wants and copy accounting

Before sending envelopes on a link, a phone says which ones it means to send, and the
other phone says which it has not seen. This applies to both classes. No destination
label is sent in an offer, so an offer cannot be used to ask a phone whether a label
is its own.

**Frames.**
- `OFFER` (11): an offer ID (8 random bytes), an entry count (1, at most 64), then per
  entry the relay key (48), the routing class (1) and what is given (1): `0` for a last
  copy, otherwise the number of copies to carry. 3,209 bytes at most.
- `WANT` (12): the offer ID (8), a status (1: `0` answered, `1` busy) and a 64-bit map
  of the entries wanted (8), **an unsigned big-endian integer in which bit `i` (the value
  `1 << i`) means entry `i` of the `OFFER`, counting from 0** (eighteenth review A3). Bits
  at or above the offer's entry count must be 0, or the frame is refused. The payload is
  exactly 17 bytes (offer ID, status, map); any other length is refused. A busy `WANT` answers nothing: every entry goes back to
  Not offered, to be offered again later (see "Budget"). A `WANT` for an unknown offer
  ID, or a second `WANT` for the same offer, is ignored. A phone
  declines a split allocation of an envelope it already holds a split allocation of,
  and declines a last copy (`0`) of an envelope it has been sent a last copy of in the
  last 24 hours. Otherwise it wants the entry. A phone that was sent only a last copy
  answers the same way whether it was the recipient, a member or a stranger: it
  declines another last copy and wants a split allocation (which a recipient or member
  then carries like anyone else), so the answer does not show which it was. An entry
  with a class other than 1 or 2, or a
  "given" number above that class's limit, is not wanted.
- `ENVELOPE` (4, as today; type 1 is `HELLO`) and `GROUP_ENVELOPE` (9): offer ID (8), entry
  index (1), what is given (1), effort stamp (8), envelope. The class, the given number and the relay key must
  match the offer entry, and the given number must not exceed the envelope's starting
  copies; otherwise the frame is refused.
  The longest frame is a full 65,536-byte envelope plus offer ID (8), index (1), given
  (1), stamp (8) and type (1): **65,555 bytes**. Today's `MAX_FRAME` is 65,537, so it
  rises to 65,555 in this update, and every frame decoder, size check and native bound
  that depends on it changes together (even today's smaller prefix leaves a mismatch at
  a full-size envelope). A test sends and receives an envelope of exactly the maximum
  size in an `ENVELOPE` and a `GROUP_ENVELOPE` frame, and refuses one byte more.
- `ACK` (5): exactly **9 bytes** after the frame type: the offer ID (8) and the entry
  index (1, counting from 0) (eighteenth review A3). Any other length is refused. An
  `ACK` whose index is at or above the offer's entry count is refused. A duplicate or
  unknown `ACK` is ignored.

**States, per link and envelope.**

| State | Meaning | Next |
| --- | --- | --- |
| Not offered | | Offered when it comes up in the page |
| Offered | Copies reserved, `OFFER` sent, waiting for `WANT` | Answered `WANT` within 10 s: wanted entries go to Sending, unwanted ones to Settled and their reservations are released. Busy `WANT`, or no `WANT`: reservations released, back to Not offered, retried after 30, 60, 120 s and so on, up to 10 minutes |
| Sending | Envelope sent | `ACK` within 30 s: Settled, reservation spent. No `ACK`, or the link closes: Uncertain |
| Uncertain | It may or may not have arrived | The reservation counts as **spent**. Offered again later; if not wanted, Settled |
| Settled | Never offered on this link again | |

**Reserving copies.** An allocation is fixed **when it is put in an `OFFER`**: the
native store moves the given copies from "available" to "reserved" in one write before
the `OFFER` is sent, and works each split out from what is still available. So twelve
offers sent at once from 96 copies promise 48, 24, 12 and so on, never 48 each, and
whatever the other phone answers, the data always matches what was offered.
- Releasing a reservation is safe only while no envelope data has been sent for it:
  on an unwanted entry, a busy `WANT`, or no `WANT`.
- Once data is sent, an `ACK` turns the reservation into spent copies, and anything
  uncertain is spent, never released: losing a few copies is safe, and releasing them
  could create copies that already exist elsewhere.
- A last copy (`0`) reserves nothing, since the holder keeps it.
- Each link has at most one `OFFER` outstanding. There is no cap on the number of links; reservations are capped at **768 in total** (owner decision, 29 November 2026), and a further `OFFER` waits until rows are free.
  Spent reservation records are deleted once the transfer is settled.
- When available and reserved copies are both zero, the carrier deletes the envelope.

A phone that keeps wanting allocations and then dropping them can waste a holder's
copies; uncertain transfers are spent, which does not prove anyone kept them. That is
an accepted cost: it slows spreading but never creates extra copies. Two links can
also deliver the same envelope to one phone at once, spending two allocations for one
kept copy.

**What is kept.** Copy counts and reservations are stored with the envelope, so they
survive a restart, and the sender's own counts are stored with its outbox envelope
instead of in memory (replacing v2's accepted development limit). A reservation left
over from a crash counts as spent. Link states (Offered, Settled and so on) are memory
only and cleared when the link closes; a new link starts afresh.

**Paging.** The host asks the native store for candidates page by page, in order of
acceptance time and then relay key, so a page boundary does not move when envelopes
are added or expire. It starts each link where that link's last page stopped and skips
settled ones before applying the send limit. Each link's settled list keeps the **full 48-byte relay key**, not its first 16 bytes:
those bytes are the sender-chosen message ID, so two different envelopes can share
them, and a copied ID would settle the real envelope. A long-lived link can settle more
envelopes than the store holds at once, as the store turns over, so each list is
capped at **20,000** keys (about 960 KB). When full, the oldest settled key is
forgotten. An envelope whose key was forgotten may be offered once more on that link,
and the other phone's `WANT` then declines it if it still has it. So the rule is "not
offered again while remembered", and the only cost of forgetting is one extra offer
entry. The seen-last-copy table (local storage §5, at most 200,000) works the same way:
when full, the oldest record is dropped, and the cost is that a phone may be sent a
last copy it already dropped.

If an envelope is evicted from the store while it is offered, its entries are answered
as unavailable: no data is sent and its reservation is released.

**"Already has it"** means "as far as the other phone knew when it answered". If a
second link delivers the same envelope between `WANT` and the data, the phone `ACK`s
the extra copy and drops it.

**Budget.** A phone answers at most 600 offer entries a minute across all its links,
counted over a rolling minute. Over that, it sends a busy `WANT`, which settles
nothing, and the offer is retried later. **Taking turns** (fifth review finding 9;
this replaces the earlier equal-shares rule): an offer is answered whole or not at all
(up to 64 entries; there are no partial answers). A link that gets a busy answer joins
a **waiting line**, once, and retries every 5 seconds while it is in it. **The line's
transitions** (sixth review finding 7):
- **The front link's turn.** Budget that comes free (entries answered more than a
  minute ago drop out of the count) is held for the front link only, and keeps
  building up until it covers that link's whole offer (at most 64 entries, which the
  600 always allows). While it is short, the front link's retries get busy answers and
  it keeps its place; there is no deadline yet.
- **Once enough is held,** the front link has 10 seconds to retry. If it does, its
  offer is answered and it **leaves the line**; if it is busy again later, it joins at
  the back. If it does not retry in time, it goes to the back and the held budget
  passes to the new front link.
- **Retry timers.** While a link is in the line, its 5-second retry replaces the
  30, 60, 120-second back-off in the state table above. Outside the line, the back-off
  applies.
- While anyone is waiting, a link not in the line gets busy answers. A link that
  closes leaves the line, and budget held for it passes to the next.

So every link that stays connected and keeps retrying is answered in turn; under heavy
load each one moves slowly. This is best-effort progress, not a promise of speed.
600, 64 entries, 5 and 10 seconds are starting values. Tests, with a deterministic
scheduler: twelve links each offering 64 entries, links arriving and leaving while
others wait, the front link closing while budget is held, and one fast link against a
slow retrying link.

*A bounded-cache cost:* if a link's settled list has forgotten an envelope **and** the
other phone has also forgotten that it saw it (its own caps), the envelope may be sent
again in full, not just offered. Both caps keep this bounded; it is not a once-only
cost.

**What is still revealed, stated plainly** (accepted for this update, listed for
review):
- *Which envelopes a phone has seen.* Anyone can offer the relay key of an envelope
  they have observed, with no stamp needed, and see from the `WANT` whether a phone has
  seen it. Someone who once delivered a particular envelope to a phone can reuse that
  same envelope, without a new stamp, to check later whether a phone under a new link
  ID is the same one. The budget limits how fast, not whether.
- *Group membership, through behaviour.* A member keeps and re-offers a last copy
  where a stranger drops it. Someone who handed a phone a last copy, and later sees it
  offered again, can tell that phone is a member of that envelope's group, though not
  which group. Waiting for a link-ID change before re-offering would not hide this
  from someone watching for that envelope, and could help them link the two link IDs,
  so it is not proposed.
- *Timing,* as in §1.3.
- The answer no longer shows whether an envelope is a phone's own, and no destination
  label is ever asked about.

### 1.5 Batches stay whole

A carrier stores a key batch as one envelope, with one relay key, and never takes
pieces out, so duplicate detection keeps working. Each member acknowledges its own piece
to the sender inside the encryption (group encryption §3.9); carriers never see those
acknowledgements. The sender resends only unacknowledged pieces in a new, smaller batch.

A member that finds its piece in a batch both reads its piece and keeps the whole
batch as a carrier, under the rules in §1.3. Reading a piece never edits or
deletes the stored batch. Today the host treats "mine" and "carry" as either-or; for
class 2 envelopes it does both.

Because a phone now decides after receiving the whole envelope (§1.3), a newcomer no
longer needs to recognise a label before the batch is sent to it. It still needs a
way to find its piece inside a batch.

**The container** is specified in [group encryption §3.11](group-encryption-v1.md):
the batch's wire format, a bounded scan of up to 128 piece labels for a phone that is
not up to date, inbox keys so a newcomer or a member who has fallen behind still finds
its piece, and separate acknowledgements for storing the envelope and installing a
piece. A phone that finds a piece of its own in a batch counts as a member for §1.3 and
keeps the batch.

### 1.6 Eviction and loss

When the carrier store is full, the oldest envelopes go first, whatever their class.
Group envelopes get no priority, because carriers cannot tell key batches from chat
without revealing which is which.

Anyone with phones can push old mail out by sending enough new, stamped envelopes:
filling 64 MB with 56 KiB envelopes takes about 1,116 of them and about 293 million
hashes, slowed by the native limits above. So:
- a batch lost to eviction is usually repaired by the resynchronisation in group
  encryption §3.7, but only if that exchange and a new hand-over get through later;
- under continued flooding, repair can keep failing;
- a message whose key never arrived before that key was erased is lost for good.

This proposal does not promise delivery under a sustained attack.

### 1.7 Flood slow mode

A removal makes up to 127 members each send a batch within a short time. A phone in the
middle of a crowd can exceed the phone-wide limit (100 envelopes a minute) and go into
slow mode, and the native byte limits also apply. Last copies sent to every phone a
holder meets (§1.3) add to this. Refused envelopes get no `ACK` and are offered again
(§1.4), so this usually only delays them, but an envelope can still expire or be
evicted while it waits. The limits stay as they are until a simulation shows whether
the delay matters.

### 1.8 Effort stamps

Each group envelope needs its own stamp (18 bits, about 0.3 to 1 second on a phone).
Batching keeps this small: a removal costs each member 1 to 5 stamps in the one-event case, not 126, and at least
six batches (six stamps) in the 16-event new-session case (group encryption §3.9).

*For the reviewer, not decided:* since a sender picks its own starting copies, spam
always takes the maximum. Because starting copies are now in the binding, and so in
the relay key the stamp covers, the required stamp could grow with them: for example 1
more bit for each doubling above 12, so a 255-copy envelope needs 4 more bits, 16 times
the expected hash work. How long that takes on real phones, and what it does to
battery, is not measured. This would raise the cost of making junk with a big
allowance. It would not stop a carrier that ignores the copy rules (§1.3).

---

## Part 2: message routes

Message details shows, for a received message, whether it came straight from the
sender's phone or through how many relays, as reported by the network. For a
one-to-one message you sent, it shows the same, as reported back by the recipient.

### What the code does today

Checked against the code on 27 November 2026 and confirmed by both reviews:

| Fact | Where |
| --- | --- |
| The header has one hop byte, outside the 68 bytes of `binding()` (70 after §1.1). The relay key zeroes it before hashing. | `core/src/envelope.rs` |
| The sender creates every envelope with `hops: 8`, and its own copy leaves the outbox as stored. | `endpoint/src/engine.rs` `encrypt()` |
| Every send from a carrier's relay store lowers the byte by one (`forwarded()`), down to 0. A carrier refuses to store an envelope at 0. | `core/src/relay.rs` `pending_for()`, `envelope.rs` |
| The recipient sees `header.hops` in `receive()` and then drops it. `StoredMessage` has no hop field. | `engine.rs` |
| An exact repeat of a received envelope returns the stored result and the stored receipt; it adds nothing to the history. | `engine.rs` `receive()` |

So the number of relays is `MAX_HOPS - hops_left`: 8 on arrival is direct, 7 is one
relay, and so on down to 0, which is eight relays. With the internet relay off, every
relay is a phone.

### 2.1 Changes

1. **`endpoint/src/engine.rs`, receiving.** Add `#[serde(default)] pub hops_left:
   Option<u8>` to `StoredMessage`. Set it to `Some(header.hops)` where `receive()`
   builds an incoming message, for one-to-one and group messages alike. The value comes
   from the first copy to arrive and is never rewritten. `view()` already serialises
   the messages, so the field reaches Kotlin. Use `core::envelope::MAX_HOPS` instead of
   the literal `8` in `encrypt()`.
2. **`endpoint/src/engine.rs`, receipts.** The recipient puts the forward count inside
   the authenticated receipt: payload `header.id (16) || [header.hops]`, exactly 17
   bytes. A sender refuses any other length, refuses a count above `MAX_HOPS`, still
   checks the receipt against the right contact and message, and saves the first
   receipt's exact bytes and the route together. A repeat receipt cannot change the
   saved route. The receipt's own hop byte describes the return path and is ignored.
   Every phone is re-paired in this update (see "One update"), so there is no 16-byte
   receipt to accept. The [endpoint contract](../android-endpoint-v1.md) is updated at
   the same time.
3. **`SecureModel.kt`.** In `publish()`, read `hops_left` (null when missing) and pass
   it on.
4. **`ChatSession.kt`.** Add `val hopsLeft: Int? = null` as the last parameter of
   `ChatMessage`.
5. **Native bridge** (`NativeBridge.kt`, `native/android/src/lib.rs`). The endpoint
   view passes through as JSON, so no change is expected. Confirm by building, and
   check every constructor, snapshot loading and the Kotlin mapping.

### 2.2 Group messages

Received group messages get a route like any other. Sent group messages do not: group
envelopes have no receipts (members acknowledge inside the encryption, §1.5), and 127
members would report 127 different routes. Message details shows "Not reported".

### 2.3 Limits, stated in the UI and the docs

- **The hop byte is not authenticated.** A carrier can set any value on the first copy
  it passes on, including 8. The screen shows the value as reported and unverified,
  for example "Reported direct · route unverified". It must never suggest closeness,
  trust, privacy, an internet-free path or guaranteed delivery.
- **The route says what the recipient was told.** For sent messages the number is
  authenticated by the session, but the recipient itself read the unauthenticated byte.
- **It counts the first copy to arrive**, not the shortest path. Keeping the first copy
  is a display rule, not protection.
- **It names nobody.** A count only.
- **It tells the sender something new**: roughly how far its message travelled. Only
  the sender learns it, because the receipt is encrypted. A carrier that controls the
  forward byte could use it to send a small signal to a sender working with it. The
  count is coarse and names no relay.
- **Senders must start at `MAX_HOPS`.** True for every build.

### 2.4 What the UI does with it

One function in `MessageRoute.kt` (on the UI branch) changes:

```kotlin
internal fun messageRoute(message: ChatMessage, preview: Boolean): MessageRoute = when {
    preview -> /* unchanged sample logic */
    message.hopsLeft == null -> MessageRoute.Unknown
    message.hopsLeft !in 0..MAX_HOPS -> MessageRoute.Unknown
    message.hopsLeft == MAX_HOPS -> MessageRoute.Direct
    else -> MessageRoute.Relayed(MAX_HOPS - message.hopsLeft)
}
```

with `const val MAX_HOPS = 8` in Kotlin and a unit test that fails if the Rust constant
changes. Labels read "Reported direct" and "Reported via N relays", and the disclaimer
says "reported by the network, not verified".

---

## Part 3: friend names on Mesh activity

A live link to a paired friend is shown as **"Ravi recognised"**, with the link's
radio. Links to anyone else stay "Nearby mesh node N".

### Why it needs the mesh

A link is anonymous by design. After `HELLO` a phone knows only a random link ID that
rotates and a per-link nonce (v2). `SecureModel` keeps a `pairingLinks` map, but only
while pairing. Nothing later tells a phone "this link is Ravi", so two paired phones need
a way to recognise each other that teaches a stranger nothing.

### 3.1 What recognition proves, and what it does not

Recognition proves that the other end of this link could compute a tag with the
secret you share with Ravi, during this link. It does **not** prove Ravi is nearby.
Two people working together can relay a link between two places: one near you, one
near Ravi, passing everything unchanged. Both phones then see genuine tags and show
each other's names. There is no key to steal and nothing to forge, so no tag design
stops it; only a separately reviewed distance-measuring design could.

So:
- the screen says "recognised", never "here", "nearby" or "connected to Ravi";
- recognition is never used for routing, permissions, safety decisions or temporary
  groups. In this update it puts a name on a row and nothing more: **it starts no
  transfer** (big attachments and their direct channel are a later update; owner, 28
  November 2026, [attachments](attachments-v1.md) §3). A later update that adds direct
  transfers would change traffic after a match and needs its own review. Recognition is
  never taken as evidence of distance.

### 3.2 The recognition probe

After `HELLO`, each phone sends exactly one `PROBE` (10) frame of **128** tags of 16
bytes (2,048 bytes; 2,049 with the type, well inside `MAX_FRAME`). For each paired
contact `c`, the phone making the tag (the *tagger*) computes:

```
tag_c = HMAC-SHA256(linkKey_c,
          "Yap link probe v1"          (17 bytes, ASCII)
       || tagger link ID              (16 bytes)
       || other link ID               (16 bytes)
       || tagger HELLO nonce          (8 bytes)
       || other HELLO nonce           (8 bytes))[0..16]
```

All values are the raw bytes exactly as sent in the two `HELLO` frames, fixed for the
link's lifetime. The other slots are fresh random bytes from the operating system's
secure random source, and all 128 slots are shuffled with that source.

The receiver computes, for each of its own contacts, the tag that contact would make
**as tagger** (its link ID and nonce first), and compares it with all 128 slots.

Rules:
- A phone refuses a link where both link IDs are equal, or where the other link ID is
  one of its own.
- Exactly one `PROBE`, of exactly 2,048 bytes, after `HELLO`. A `PROBE` before
  `HELLO`, a second one, or one of the wrong size is ignored. Ignoring a second `PROBE`
  leaves the link's existing result, name or no name, unchanged.
- Exactly one matching contact names the link. No match, or more than one, leaves it
  anonymous.
- The result is kept in memory on the link only and dropped when the link closes.
  Nothing is written to disk, sent on, or put in an envelope.

Because the tagger's own values come first, a phone that echoes back the other's
`PROBE` does not match: the receiver expects the order reversed. Because each phone's
fresh nonce is in every tag, a `PROBE` recorded on an earlier link matches only if the
nonce happens to repeat, which at 8 random bytes is negligible but not impossible.

Why a stranger learns nothing from the frame: it sees 128 random-looking values.
Without a `linkKey` it cannot tell real tags from filler, so it learns neither who we
are nor how many contacts we have. Tags change with every link.

**Considered and rejected:** one shared "recognise me" key per phone, given to every
friend, so a phone sends one tag instead of a list. It is smaller, but removing a
friend would mean making a new key and sending it to every other friend. With one key
per friend, removing a friend just deletes that key.

### 3.3 Keeping the work bounded and invisible

**The property required:** the time between receiving `HELLO` and sending the `PROBE`,
and the time spent on a received `PROBE`, must not depend on how many contacts the phone
has, which ones, or whether one matched. Counting HMACs is not enough; the whole
operation has to be fixed. So:

- **A fixed key table** with two parts, both 128 places:
  - **sending keys** (current week only): a contact's `linkKey`, or a random throwaway
    key where there is no contact or you have hidden from that contact (§3.9);
  - **matching keys** (previous, current and next week, §3.4): a contact's `linkKey` for
    each week, or a throwaway key where there is no contact or no secret for that week
    (a contact paired this week has no previous week). **Hiding does not remove
    matching keys**, so a hidden phone still recognises friends who have not hidden.

  The table is rebuilt in the background when the week turns or a contact is added,
  removed or hidden, and swapped in whole, never during a link: a link already open
  keeps the table it started with, and the next link (after the link-ID change that
  hiding forces) uses the new one. Making and checking a probe
  only read this table, so loading contacts, deriving keys and handling missing keys
  never happen while a link is waiting.
- **No old sending keys after hiding or removing** (fifth review finding 3). The phone
  keeps a **sending generation** number. Hiding from a friend, turning on "Hide me now"
  or removing a contact raises it in the same store transaction as the change itself,
  before the link-ID change closes the old links. Each sending table records the
  generation and the week it was built for. A probe may use real sending keys only if
  the published table's generation is the current one and its week is the current
  working week. Otherwise the phone sends a filler `PROBE` from the pre-generated pool,
  exactly as over a cap, until the new table is published. Probe-making work already
  queued records the generation it started under and, if that has changed by the time
  it finishes, sends filler instead. So a link that opens before the background rebuild
  finishes can never send the withdrawn tag: friends just stay anonymous for that link.
  Matching keys are not affected, so recognising friends who have not hidden carries
  on.
- Tests: the table worker deliberately stalled while hiding; a probe queued before
  hiding; an immediate reconnect after hiding; deleting a contact; a link opened across
  the week boundary.
- **Making a probe** computes 128 HMACs from the sending keys, then replaces the filler
  places with random bytes and shuffles, as in §3.2.
- **Checking a probe** computes 384 expected tags (the matching keys) and compares every
  one with all 128 slots, using constant-time comparisons with no early exit, then
  picks the result with a fixed-time selection.
- **Caps**, phone-wide, separate for making and checking: at most 30 of each in any
  rolling 60 seconds, one at a time on the endpoint worker, with at most 4 waiting.
  Over a cap, the phone sends a `PROBE` of filler taken from a pre-generated pool of
  random bytes, or leaves the received one unchecked, and the link stays anonymous.
  The link itself is unaffected.
- A match changes nothing a stranger could see on that link. In this update it starts
  no transfer; a later update that adds direct transfers of big attachments would be
  the one exception and needs its own review (§3.1).
- 30, 4 and the table size are starting values. The complete exchange is to be timed
  on real phones with 0, 1 and 128 contacts, with and without a match, before this is
  relied on.

*Accepted limit:* the caps are shared and nobody is authenticated before them, so a
stranger making many links can use them up. Friends then stay anonymous for a while,
and recognition names are delayed. Messages are not affected.

### 3.4 The link key

`linkKey` is made from the pair's pair secret for the current week, from
[rotating-address-labels.md](rotating-address-labels.md) §1:

```
linkKey = HKDF-SHA256(ikm = pairSecret_week, salt = "Yap link key v1", info = "")  -> 32 bytes
```

The tagger uses the current week of its own working clock. It always holds a secret for
that week, because a contact's starting week is never later than either phone's current
week at pairing (rotating address labels §1, eighteenth review A5). The receiver checks the
previous, current and next week (§3.3), so whichever phone is ahead across a week
boundary, both recognise each other. Weeks before the contact's pairing week have no
secret and use throwaway keys. Derived keys live only in the endpoint's in-memory table
(§3.3) and are never written to disk, sent, or passed out of the endpoint (Rust). The separate salt means the same secret is never used directly for two
jobs. It does not protect the others if the pair secret itself leaks: whoever has the
pair secret has every key made from it.

### 3.5 Contacts and capacity

The endpoint's contact limit goes up from 64 to **128** (owner, 27 November 2026),
matching the 128 probe slots and the group size limit. A full probe then always
contains every contact, so recognition never depends on chance. Group members you have
not paired with are not contacts and never take a probe slot.

Raising one number is not enough. Today's code has these related limits, each to be
reviewed and changed together, not simply doubled:

| Limit today | Where | For 128 contacts |
| --- | --- | --- |
| 64 contacts in validation and in pairing admission | `endpoint/src/engine.rs` | 128 |
| 64 bootstrap records, 68 offers | `engine.rs` | to review against 128 |
| 64 outgoing control slots | `engine.rs` | to review |
| `pairingLinks` map of 64 | `SecureModel.kt` | to review; pending pairings stay at 4 |
| 512 saved messages (448 text) in total | `engine.rs`, endpoint contract | see below |
| 512 KB per session, 8 MB snapshot | `endpoint/src/store.rs`, `engine.rs`, `EndpointRepository.kt` | see below |

At the 512 KB ceiling, 128 sessions cannot fit in one 8 MB snapshot. Real sessions
are usually far smaller, but the code must not depend on that. The snapshot, which is
rewritten whole on every change, also holds every saved message. How a phone stores its
own chats and sessions for 128 contacts is the job of the SQLCipher store in
[local storage](local-storage-v1.md).

### 3.6 Changes

| File | Change |
| --- | --- |
| `endpoint/src/engine.rs` | Contact limit 128 and the related limits in §3.5. Derive `linkKey` from the contact's pair secret when needed. Add `link_probe(own_id, peer_id, own_nonce, peer_nonce) → 128 tags` and `link_match(tags, own_id, peer_id, own_nonce, peer_nonce) → contact ID or null`, following §3.2 and §3.3. |
| `native/android/src/lib.rs`, `NativeBridge.kt` | Expose both operations. |
| `MeshHub.kt` | Frame type `PROBE` (10) and the rules in §3.2. `Peer` gets `@Volatile var contact: String?`, memory only, cleared on close. The caps and queue in §3.3, applied before the call into native code. |
| `SecureModel.kt` | Pass `Peer.contact` through: `localLinks` becomes a list of `LinkInfo(link, contactId)`. |

### 3.7 What the UI does with it

`NetworkScreen` takes the `LinkInfo` list and the contacts, and gets the "Hide me now"
button (§3.9). A row with a `contactId`
shows "<name> recognised" and the contact's avatar, with the link's radio as the
subtitle; the map node shows the same. Every other row stays "Nearby mesh node N". No
"via Ravi" arcs and no distances outside the labelled sample preview. A short note on
the screen says recognition does not prove someone is nearby.

### 3.8 Limits

- **Direct links only.** A friend two hops away is not on the map. Naming them would need
  a neighbour exchange, which leaks who is near whom; that was part of the shelved mesh
  v4.
- **Relayed links** can show a recognised friend who is far away (§3.1).
- **A friend's phone in the wrong hands.** Whoever holds a friend's phone, or a copy of
  its data, holds that pair's current secret. Because each week's secret is made from
  the last (rotating address labels §1), they can work out every later week's secret
  too: they can recognise you on any link and pass as that friend in recognition, until
  you remove that friend. They cannot work out earlier weeks' secrets. Hiding from that
  friend (§3.9) stops your phone sending them tags in the meantime.
- **A name is a local label**: the name you stored for the contact, not something the
  link proves.

### 3.9 Hiding from friends (Enhanced security)

Recognition means a friend's phone, or whoever has taken it, can tell when you are on
the other end of a link (§3.8). Someone at a protest may not want that. **Enhanced
security** lets them stop it (owner, 27 November 2026).

- **"Let friends recognise me nearby"**, on by default. Switched off, the phone sends
  no real tags at all.
- **Per friend:** the same switch on each contact, for when one friend's phone may have
  been taken. That friend's tag is left out; everyone else still recognises you.
- **"Hide me now"**, a button on the Network screen and in Enhanced security, switches
  recognition off in one tap.
- **"Refuse all messages when storage is nearly full"**, a separate switch under
  Enhanced security, **off by default and independent of "Hide me now"** and of the
  two switches above: hiding does not turn it on. When it is on, below the carrier
  storage line the phone refuses all envelope intake, recognised or not, with no
  `ACK` ([local storage](local-storage-v1.md) §5). The switch refuses ordinary envelope
  intake only: QR pairing, `HELLO`, keepalive and `PROBE` keep their own admission
  rules, and none of them can carry a routed message around the switch. When it is off, a phone with nearly
  full storage may still keep envelopes it recognises, so a stranger who can see
  that difference could tell that it recognised a label. Hiding is therefore not a
  claim that recognition can never show in any way: this exception and the group
  last-copy re-offer (§1.4) are the two stated.

How it works:
- While hidden, the phone still sends its `PROBE`, with all 128 slots (or that friend's
  slot) filled with random bytes, after the same 128 HMACs (§3.3). To a stranger, and
  to a friend, the probe looks exactly like one from a phone with no friends nearby.
  In this update nothing else can hint at hiding, because recognition starts no
  transfer. A later update with direct transfers of big attachments would need to say
  how a transfer that never starts is shown ([attachments](attachments-v1.md) §3).
- Hiding takes effect at once: the sending generation goes up first (§3.3), so no new
  link can send the withdrawn tag, then the phone changes its link ID straight away, as
  it already does every 10 to 20 minutes, which closes its links and opens new ones
  under the new rules. A friend's phone loses the name with the old link. A tag already
  sent on an old link before the switch cannot be taken back.
- **Later update only:** a direct transfer would check both local switches (hidden, and
  whether the friend is still a contact) again immediately before its handshake starts
  and before a paused transfer resumes ([attachments](attachments-v1.md) §3). Nothing in
  this update starts one.
- Nothing is deleted. The keys behind recognition are made from the secret you share
  with each friend for your chats (§3.4), so deleting them would break the chats too.
  They are not needed: someone holding a friend's phone can only recognise tags you
  send, and while hidden you send none. Switching recognition back on uses the same
  keys.
- While hidden, your phone still recognises friends who have not hidden. That happens
  only on your phone and sends nothing.
- The switches are stored on the phone only. Friends are not told.

What it does not hide:
- Messages between you and a friend. That friend's phone, or whoever holds it, can still
  recognise envelopes the two of you exchange (rotating address labels §3).
- That a phone running Yap is nearby (v2).
- Whatever is already on a taken phone: your chats with that friend and your shared
  secret. To cut that phone off for good, remove the friend.

---

## How the parts fit together

- **Frame types:** `GROUP_ENVELOPE` 9, `PROBE` 10, `OFFER` 11, `WANT` 12. `ENVELOPE`
  (4) and `ACK` gain the offer fields in §1.4. `DELIVERED` (8) is retired and not
  reused. Today's parser refuses 9 and above; that changes in this update. Frame types
  13 and 14, which the direct transfer channel would use, are **not used** in this
  update.
- **Flood and stamps:** `PROBE`, `OFFER` and `WANT` carry no envelope and need no
  stamp. `PROBE` has its own caps (§3.3). `OFFER` and `WANT` count towards the link's
  existing frame budget, and `WANT` answers have a phone-wide budget (§1.4).
- **Routes and groups:** see §2.2.
- **Group members and friends** are separate lists. Being in a group with someone does
  not name their link: only paired contacts take part in the probe. How group members
  who are not paired contacts address their one-to-one pieces is in rotating address
  labels §7.

## Not covered

- **The internet relay server.** Off in this update and shown as "Coming soon". Its
  return needs its own design: it stores envelopes by a fixed mailbox, which would link
  rotating labels, it has no way to deliver to a group, and a fixed mailbox must never
  reach nearby traffic. Until then nothing in the app sends to or fetches from it.
- **A membership or recipient proof** for carriers (§1.3). Not planned.
- **Tor.** Not designed.
- **Measurement.** The copy counts, last-copy traffic, flood limits under a removal
  burst, and carrier storage in a busy crowd all need fuller simulation, then real
  phones.
- **Proving closeness.** See §3.1.

## Decisions (project owner, 27 November 2026)

1. Group envelopes are marked as group traffic (§1.1): **accepted**.
2. ~~Group envelopes start with 32 copies.~~ **Replaced:** one-to-one envelopes start
   with 96 copies and group envelopes with 255, after the copy-count simulation, and
   group envelopes follow the same copy rules as one-to-one ones (§1.3): **decided**.
3. Message routes and friend names are part of v3.1, and everything ships in one update
   (see "One update"): **decided**.
4. Friend names use one key per friend and a fixed list of 128 tags (§3.2):
   **decided**.
5. The friend-names key is made from the pair secret when needed and not stored
   (§3.4): **decided**.
6. **No phone is sent an envelope it already has, for group and one-to-one envelopes
   alike** (§1.4): **decided**.
7. The screen says "recognised", never that a friend is nearby (§3.1): **decided**.
8. No compatibility with older builds; every phone is re-paired (see "One update"):
   **decided**.
9. The contact limit goes up to 128 (§3.5): **decided**.
10. The internet relay is off in this update and shown as "Coming soon": **decided**.
11. Enhanced security can stop friend recognition, for everyone or per friend, with a
    one-tap "Hide me now" (§3.9): **decided**.
12. The copy limit is stated as holding only for honest phones, and the sender's
    starting copies are fixed in the header (§1.1, §1.3): **decided** (after the second
    review).
13. Nobody answers whether an envelope is theirs: a last copy goes to every phone met,
    only the recipient or members keep it, and `DELIVERED` is retired (§1.2, §1.3,
    §1.4): **decided** (after the second review).

## Tests required

Part 1:
- The 70-byte binding: fixed vectors; changing the class or starting copies changes
  the relay key and fails the stamp; class 0 or 3, starting copies 0, 97 (class 1) and
  above 255 are refused; old-format envelopes are refused and old stores are cleared
  on upgrade.
- A group envelope reaches all members of a simulated group of 5, 30 and 128 through
  carriers.
- A captured envelope re-sent under the other frame type is refused; a duplicate with
  a different class is refused.
- Splitting: 2 and 3 copies split to a stranger (1 kept, 1 given; 2 kept, 1 given); an
  allocation above the starting copies is refused.
- Last copy: the recipient keeps it, a member keeps and re-offers it, a stranger drops
  it; all three send the same `ACK` at the same point, decline another last copy for
  24 hours and want a later split allocation; the holder keeps its copy. A junk last
  copy is stored by nobody it reaches.
- A `DELIVERED` frame is ignored.
- Copy accounting: twelve links offered at once get 48, 24, 12 and so on; a lost
  `WANT`, a lost `ACK`, a link closing mid-send, a duplicate `ACK`, a second link
  delivering between `WANT` and data, and a restart with a reservation outstanding
  never increase the total copies; a crash at each step leaves counts no higher than
  before.
- An envelope the other phone already has is not offered to it while that is
  remembered, for both classes; a settled envelope is not offered again on that link
  while it is remembered (cap 20,000 keys, §1.4); once forgotten it may be offered
  again, a bounded-cache cost; state clears on close.
- Paging: a link sees every eligible envelope in a store holding more than 128 settled
  ones, with envelopes added and expiring during the walk. Two envelopes with equal
  message IDs but different bytes (destination, ciphertext, class, creation time) are
  tracked separately: settling one does not settle the other.
- The `WANT` budget: over 600 entries a minute gets busy `WANT` answers (status 1,
  settling nothing), and offers resume.
- A member reads its piece of a batch and still carries the whole batch.
- A removal burst from 127 senders through one carrier: slow mode (§1.7, local mesh v2 FloodGuard) and the native
  limits delay delivery.
- Sustained eviction, expired old generations, a sleeping phone and lost recovery
  traffic, reporting what is recovered and what is lost.
- Large junk envelopes, lying phones (keeping last copies, inflating counts) and rapid
  link churn in simulation.
- With a saved internet relay address, nothing connects to, polls, sends to or
  receives from the relay.

Part 2:
- `endpoint/tests/endpoint.rs`: messages arriving with hop bytes 8, 7, 1 and 0 show
  `hops_left` 8, 7, 1 and 0 in `view()`; a received group message records its hops.
- A 17-byte receipt sets the sent message's route; 16 bytes, 18 bytes and a count of 9
  are refused; a repeat receipt, including after restart, does not change the route.
- An old snapshot without the field loads.
- Android: `messageRoute` for null, 0, 7, 8 and 9.
- Two phones: direct (reported direct), one carrier between (reported via 1 relay).
  Results recorded here.

Part 3:
- Fixed test vectors for tags, including the byte order.
- Two paired endpoints match each other; a third matches neither; tags differ for
  different nonces and link IDs.
- An echoed `PROBE`, a `PROBE` from an earlier link, swapped roles, equal link IDs, a
  wrong size and a `PROBE` before `HELLO` leave the link anonymous; a second `PROBE`
  leaves the first result unchanged.
- Two phones connecting to each other at the same moment both recognise each other.
- Two phones either side of a week boundary recognise each other.
- Making and checking a probe take the same time with 1 and with 128 contacts, and
  with and without a match; a match changes nothing on the wire, and starts no
  transfer in this update (§3.1).
- Over either cap, links stay anonymous and keep working.
- Hidden (for everyone or for one friend): the `PROBE` is still 128 slots, sent at the
  same point and of the same size; the friend's phone shows "Nearby mesh node N"; "Hide
  me now" changes the link ID and closes links at once; switching back on recognises
  again with the same keys; a hidden phone still recognises friends. All four
  combinations of A and B hiding from each other: recognition is as stated in §3.9.
  (The check that a direct transfer never starts when either has hidden belongs to the
  later update that adds direct transfers.)
- A two-site relay test: two phones far apart, joined by two relaying phones, show each
  other as recognised. This documents §3.1; it is expected to "succeed".

## Gates before integration

Codex's eighth review (28 November 2026) ordered the first checks. Each is a small
stand-alone test on the pinned versions, and each must pass before the work that
depends on it starts. Passing a gate is not a security audit, and it does not approve
the integrated design. Gates 1, 4 and 5 are being started now as stand-alone experiments
in `experiments/` (owner, 28 November 2026). Other proposals refer to these numbers.

**Owner decision, 28 November 2026 (twentieth review): building starts now, gate by
gate.** Gates **1 (storage), 4 (QR pairing) and 5 (small attachments)** go ahead as
**isolated gate work**, because those areas have no open design blockers. The remaining
**group blockers** are fixed in the text and **checked in focused group-only reviews
before any group code is built** (the group parts of gates 2, 3 and 6). **Nothing
integrated into the app is approved by this decision**, and it is not an audit.

| # | What it must show | What waits for it |
| --- | --- | --- |
| 1 | Pin `rusqlite`, SQLCipher/SQLite, the crypto provider, page size and settings. On both Android ABIs: raw-key opening, integrity checks, FULL/WAL and the commit hook work. Run the record and whole-operation estimates against the frames and peak space actually written, with cache spill, rollback, WAL reuse, checkpoints, full sessions, group state and retirement. Failed or uncertain commits are handled without pretending a hook error rolled one back. **First output (eighteenth review A1): the typed schema** for every ordinary local table, reviewed before anything relies on it (local storage §2a), and the small-request native API | Storage, carrier and admission code. If the estimate fails, the layout is revised first |
| 2 | On libsignal `257105c5…`, show reusable last-resort pre-keys with durable base-key state; exact replay after session loss and restart; provisional and winner selection in both identity orders; repeated discarded set-ups; lost set-up, lost reply and full-list cases; delayed losing traffic; the monthly friend-bootstrap key retention and contact/group session separation | Catch-up and group-friend work. Restart cases need gate 1's store or a clearly bounded test adapter |
| 3 | Run the catch-up and monthly set-up capture, deletion and later-compromise experiment (initial payloads, hand-overs, ratchets, deleted history and keys, retained pre-keys kept apart). Report exactly what recorded content stays readable, and get the separate cryptographic composition review | Any claim about old messages staying unreadable. A size sample cannot stand in for it. Also measures how long a deleted key can stay in the write-ahead log (eighteenth review A8). **Part 3's own security review (§3) is separate and is not satisfied by this gate** |
| 4 | Pin and build `snow` 0.10.0 on Android. QR-derived PSK, prologue and confirmation vectors; full original and resume exchanges; Ready-responder loss and restart; bounded dispatch; malformed and maximum-size Noise messages | Encrypted QR pairing, the pairing-link queue and pair-secret installation. Independent of gates 2 and 3 |
| 5 | Pin the STREAM support built into `chacha20poly1305` 0.10.1 (not `aead-stream`). STREAM boundary, final-flag and size vectors; outer-wrapper vectors for the new header and inbox inputs; manifest checks. Then, on gate 1's store, chunk/range ACK, reset, publication, cleanup crash tests and quota reconciliation | Small-attachment work and display. Needs no direct channel |
| 6 | With the relevant prerequisite suites passing (the gates each test depends on, not every gate above; gate 6 may need its own integration code written to run): admission epoch and outer-budget tests, retirement and full-store tests, OFFER/WANT/reservation and deterministic waiting-line tests. Keep full group derivation as the reference and compare any shortcut against it before enabling it. Only then measure whole recognition timing, removal bursts, real radios and energy | Relying on those behaviours, or enabling the shortcut. Radio, timing and energy claims need real devices |


**First run of gates 1, 4 and 5** (28 November 2026; desktop Windows and the x86_64
Android 9 emulator; not a real phone; arm64 built but not run). *Gate 1*
(`experiments/sqlcipher-store/`): raw key, integrity check, WAL, FULL and the hook work;
56 of 56 estimate runs passed on seven cases. Still needed: history rows, sender-key and
group state, retirement, full session plus history, WAL reuse, LibTomCrypt speed, real
flash and power loss. *Gate 4* (`experiments/noise-pairing/`): original and resume
exchanges, wrong `psk` or prologue, truncated and flipped messages, and the 65,535-byte
maximum all behave as written. Still needed: signed confirmations, Ready-responder loss
and restart, bounded dispatch and `PAIR_FIND`. *Gate 5* (`experiments/stream-attachments/`):
size table, final-flag and manifest checks pass, and the built-in STREAM and `aead-stream`
give identical bytes. Still needed: outer-wrapper vectors, chunk and range ACK, crash
tests and quota reconciliation, which need gate 1's store. Gates 2, 3 and 6 have not
been started. Codex's ninth review (28 November 2026) approved gate work continuing as
stand-alone code, not the integrated design; the gate 1 harness (which could
report failure while its command succeeded) and gate 4's message-2 corruption tests
have since been repaired (the tenth review's finding about a stale passing gate 1 report is repaired too: every run starts with an "INCOMPLETE" marker, the exact 56-tuple matrix is checked before a passing report is written, an early exit leaves the marker or a FAILED report, and an empty result is refused; 16 gate 1 tests pass on desktop and the x86_64 emulator): gate 1 now needs a successful truncating checkpoint and an
empty log, runs the 56-case matrix inside an asserting test, exits 1 on any failure and
has an expected-failure test for a too-small estimate (9 tests, 56 of 56, on desktop and
the x86_64 emulator); gate 4 uses a fresh matching pair and its own waiting initiator
for each mutation, with an unchanged control (12 tests, same two places). None of this is an audit.

**Gate checklists** (fifteenth review, by Gemini, 28 November 2026; B1 to B14 in
[the response](../audit/2026-11-28-v3.1-update-fifteenth-response.md)). The table above
stands; these are what each gate must also cover:
- **Gate 1:** encoded maxima and whole-operation page and peak-space costs for every
  record type and operation not yet measured (history, group log, state, sessions,
  pre-keys, keys, inboxes, pending, accepted, received, friend requests, attachments);
  the own-quota operations and startup batches of 128 (B1, B2); every group inner
  payload with the 8-byte creation time on the pinned encoder, replacing the old-layout
  sizes (B3); 512 KB sessions with history, WAL reuse, `wal_autocheckpoint` against the
  hook, cache spill, rollback peak space, uncertain hook errors,
  `cipher_integrity_check` on the pinned Android build, both ABIs, LibTomCrypt speed and
  real flash and power loss (B4). The eighteenth review adds: **the typed schema** (tables,
  columns, types, keys, schema version; libsignal records as opaque blobs) as the gate's
  **first output**; the byte formats of the wrapped key files and cached records
  (local storage §2a); the small-request native API; and the **`YGK1` size** (1,784
  bytes) on the pinned encoder. The nineteenth review adds to **B3**: the chosen group
  text grammar (`YGM1` kind 1 inherits the `YEP1` text body: 4-byte length, 1 to 4,096
  bytes of valid UTF-8; empty, invalid and trailing bytes refused) and the fresh
  `AcceptOffer` and `Genesis` sizes with maximum heads; and to **B4**: checkpoint
  recovery after a crash before the 60-second checkpoint, an I/O failure, and the
  below-floor case (the erasure-pending marker).
- **Gate 2:** reusable last-resort keys with durable used state, replay after loss and
  restart, selection in both identity orders, recovery past 2,000 steps, the 25 pins and
  session separation (B5); every row of the storage §5 completion table, including
  28-day reissues, the 32-day and 2-day boundaries, wrong sender clocks, duplicates with
  no record, the replay list against the 7-day reply record, and restart-durable
  reply-rate limits (B6). The eighteenth review makes explicit that **`YGK1` validation
  vectors and the friend request, accept and route-binding vectors belong here**, with
  tests for the re-sent group key rules (group §3.6: exact digest only, full set
  replacement, a different key for one generation, a lower generation lost, rejoin),
  and (nineteenth review, **B6**) a fresh reissue of a generation whose keys are
  already erased (matching and differing comparison data), excess hand-over pieces over the
  4-per-hour cap dropped with no acknowledgement and the count surviving a restart, and
  two pieces in reverse generation order; and vectors for `YGM1` kinds 7 and 8 (hop chains of 0, 1 and 64 hops, bad signature,
  65 hops, trailing bytes).
- **Gate 3:** the capture, deletion and later-compromise experiment and the independent
  composition review (B7), and the time a deleted key stays in the write-ahead log
  (eighteenth review A8), and (nineteenth review, **B7**) the erasure-pending marker's
  restart recovery. Part 3's own security review is a separate requirement.
- **Gate 4:** signed confirmations, Ready-responder loss and restart, bounded `PAIR_FIND`
  dispatch, queue hand-off across resume links, and arm64 and real-device runs (B8);
  the `PAIR_DATA` phase table, the `Yap pairing confirm v2` signed bytes, and the
  starting-week boundary cases (initiator just after a week boundary, responder just
  before; a responder more than 5 minutes behind) (eighteenth review A3, A5).
- **Gate 5:** outer-wrapper vectors including the content-type byte, negative STREAM
  receiver tests, and the storage-backed range, reset, publication, cleanup and quota
  tests (B9). The sixteenth review added vectors for the `YAM1` manifest, the `YGK1`
  bundle and the friend layouts; the eighteenth review makes the assignment explicit:
  **`YAM1` and `YEP1` kind `05` vectors are in gate 5; `YGK1` sizes in gate 1;
  `YGK1` validation and the friend vectors in gate 2**, and adds the group label
  vectors (group §3.4) to gate 5, and (nineteenth review) the group-label, outer-kind and associated-data mapping for `YGM1` kind 7 (B1 to B9 keep their numbers).
- **Gate 6:** the admission cursor and reserved tries (B10); the canary, own-quota,
  promotion, low-storage and 0/1/32-trial controls (B11); offer, want, reservation and
  waiting-line accounting with paging and removal bursts (B12); the group-state shortcut
  against full derivation (B13), including aged-item and scramble-command handling
  across relays and a stopped and restarted phone; **(nineteenth review, B13)** founder
  bootstrap (every founder's material in signed founding events), the kind 7 and kind 8 carriers (group
  label, class 2, group associated data, never batched), the scramble ordering
  (revocation, then command, then new keys) and the removed phone decrypting both under
  the retained earlier generation, including when they arrive after the new keys, with
  the pre-removal generation's labels still indexed and only the removal's own revocation
  (kind 3), its kind 8 command and that command's kind 7 age items accepted under it,
  never from the removed member's own sender key, two removals with distinct forwarding
  generations, and refusal of an unrelated kind 3 or 7 (twentieth and twenty-first
  review A1, A2), and that `DeviceKey` equals the
  member key as an invariant; vectors for `YGJ1` kinds 1 and 2 (wrong group ID, bad signature,
  trailing bytes, a second kind 2 with another group ID, an ordinary second founder and a
  sponsor's joiner; twentieth and twenty-first review A1, A4), and **(twenty-first and
  twenty-second review A2, B6)** the `YGJ1` row: a crash after the session advance and
  before the `Propose` or `Genesis`, a different request in one attempt, a fresh encryption
  of the same request, a new attempt and rejoining, an attempt that expires before the job
  publishes (cancelled, never published later), a late copy within the 24-hour evidence,
  and storage below the floor; **(twenty-second review A1, B8)** the `PAIR_DATA` types `06`
  and `07`: after the bootstrap only, resumed links, a `07` before `06`, group content while
  unbound, either role as inviter, a restart keeping the binding, a replacing attempt, and a
  candidate that is not the paired peer; **(twenty-second review A3)** a voted removal's
  proposal and carrying votes under the old generation, a missing vote refused and
  retried, and **several removals merged into one key change** (the generation's set of
  proposals); **(twenty-third review A1, A2, B1 to B3)** encoder and decoder vectors for all
  `PAIR_DATA` types (libsignal type byte `2` and `3`, no content-type byte, a length that
  does not cover the message), both inviter and identity orders, Ready-to-group resume by
  either phone and after a restart, two replacing attempts, candidate and peer mismatch,
  wrong group, an early `07`, same and changed group ID in invitations, exact replay against
  fresh encryption, storage refusal and deadline races; a removed sponsor before the
  follow-on runs (no publish), the publish, cancel and evidence transaction with a restart on
  either side, and the final deadline check; removal sets with real vote logs: merged and
  distinct removals, 129 removals of recurring identities (oldest dropped, one entry per
  identity, a rejoined identity dropping its entry), missing-parent rollback, evidence
  order, key and label deletion, the carried-vote wipe guard, and ordinary incremental
  storage of proposals and votes below the threshold; **(twenty-fourth review A1, B1, B3)** the
  first `06` lost, and a crash before its acceptance, in **both identity orders** (the unbound
  Ready initiator included), then resume and binding by the first accepted `06`; **129
  distinct identities still removed** (real overflow, oldest dropped) against **129 removals
  of one recurring identity** (replacement and rejoin, no overflow); and real-phone radio, timing, battery and route
  reporting (B14). The eighteenth review adds `WANT` bit-order and `ACK` length vectors
  here (§1.4), and the low-storage own-only table (local storage §5).
- **B15 (gates 4, 5 and 6, eighteenth review):** codec and migration integration, end to
  end: every relay pump, callback and saved-URL path disabled; the old clear and
  file-pairing fallbacks gone; the coordinated frame, offset, receipt and native API
  changes; the staged file lifecycle; and truthful UI, metadata removal and decoder
  limits. It includes the starting-week activation cases once built, and (nineteenth
  review) the group text grammar end to end.

## Order of work

All three parts ship in one update. **Owner decision, 28 November 2026 (twentieth
review): building starts now, gate by gate**, with gates 1, 4 and 5 as isolated gate work
first; group code waits for the focused group-only reviews described under "Gates before
integration"; nothing integrated is approved. Within it:
**No work that depends on a gate starts before that gate passes** (see "Gates before
integration"; ninth review). Gate work itself may go on in parallel as stand-alone code.
1. Encrypted pairing, then rotating address labels and the one-to-one outer wrapper,
   since Part 3 and in-person contact bootstrap need the pair secret. Group encryption
   does not need it for every piece: member-to-member group pieces use inbox keys
   even between contacts ([labels](rotating-address-labels.md) §7, group encryption
   §3.11). Storage, pairing, catch-up and attachment steps wait for gates 1, 4, 2
   and 5 as that list says.
2. Part 1, then its simulation.
3. Part 2.
4. Part 3, once its security review is done.

The screen changes (§2.4, §3.7, and "Coming soon" for the internet relay) are made on
the UI branch once the data exists.


## Owner-approved answers to the gate 3 and gate 6 questions (29 November 2026)

The build agents' open questions were answered by the owner on 29 November 2026. Each item below is owner-approved, 29 November 2026 unless it says otherwise.

- **Last copy and removal (§1.3, gate 6 B Q1).** Say which event empties an envelope with available and reserved both zero: a last copy dropped by a stranger, or expiry.
- **Split rule (§1.3, B Q2).** Write the formula down: the holder gives floor(available / 2) and keeps the rest; one copy is a last copy and gives 0.
- **"Offered again later" (§1.4, B Q3).** An Uncertain envelope is offered again on new links only, as link state is cleared on close.
- **Front-link window (§1.4, B Q4, Q5, Q6).** The 10-second window starts the first instant enough budget is held, and restarts if the front link's size changes. A front link that misses its window with the line otherwise empty moves to the back. A busy answer keeps the link's place; a link that closes and reconnects joins at the back.
- **Settled cap (§1.4, B Q7).** Add one sentence: once a link's list is full, each re-offer pushes out the next 64 oldest, an accepted cost.
- **Slow mode (§1.7, B Q8 and gate 6 A Q8 note).** Slow mode is defined in §1.7 above and in [local mesh v2](local-mesh-v2.md), "Flood slow mode (FloodGuard)". The removal-burst test line should point to those. Nothing further is invented here.
- **Outbox (B Q9).** An own envelope whose copies are all spent is deleted by expiry and receipt only.
- **12-link limit (B Q10).** Decided (owner decision, 29 November 2026): there is no cap on the number of links; reservations are capped at 768 in total (§1.4).
- **Rollover order (§3.3, gate 6 A Q3).** Say "service order" explicitly when the window wraps round the key range, not "identity order".
- **Refused frame (§3.9, A Q5).** Add one line: a frame refused by the carrier switch gets no ACK.
- **Below the carrier line (A Q6).** A recognised envelope already held as a transferable row is left as it is, with no conversion.
- **Seen key comparison (A Q7).** The canary compares the oldest carried envelope; the seen key a stranger keeps for a dropped last copy lives in `seen_last_copies` (storage schema §1.11).
- **Essential and ordinary admission limits (A, not covered).** Decided (owner decision, 29 November 2026): the bound is derived from existing numbers in local storage §5 (admission order); no new numbers.
- **Unit for the stores (A Q1).** Decided: 1 KB = 1,000 bytes and 1 MB = 1,000,000 bytes everywhere (owner decision, 29 November 2026). The own quota is 32 MB = 32,000,000 bytes and the carrier quota 64 MB = 64,000,000 bytes.

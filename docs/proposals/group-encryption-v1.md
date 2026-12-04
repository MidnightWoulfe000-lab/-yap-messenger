# Proposal: group encryption

**Current status (4 December 2026): built and in the debug app, not independently audited. Differences are in its "As built" note; parts listed as later work in the README are not built. The status line below is kept as the review history.**

**Status: revised after review; do not implement yet.** A Codex design review on 26 November 2026 found 16 problems. A second Codex review on 27 November 2026 found 6 more, a third found 4 and a fourth found 2; all are answered here too. This version answers all of them (see the [review](../audit/2026-11-26-group-encryption-v1-codex-review.md) and the [response](../audit/2026-11-26-group-encryption-v1-response.md)), but the changes need a second review, and part of finding 7 waits for the mesh design. Codex's fifth review of the v3.1 update (28 November 2026) led to further changes in §§3.2 and 3.11 (catch-up sessions, replay list, batch handling), and Codex's sixth review (28 November 2026) to more in §§3.2, 3.6, 3.11, 6 and 7 (saved catch-up record, set-up work order); Codex's seventh review (28 November 2026) led to further changes in §§3.2 and 3.11 (order of selection, charges, friend-bootstrap pre-keys); Codex's eighth review (28 November 2026) led to a further change in §3.2 (which monthly bundle a friend request pins and how long its keys are kept), and Codex's ninth review (28 November 2026) to more in §3.2 and §3.11 (one bundle rule and release point, the receive table), and Codex's tenth review (28 November 2026) to more in §3.2 and §3.11 (pins counted on their own, the `ACK` independent of the outer budget); Codex's eleventh review (28 November 2026) to a further change in §3.11 (opening work, custody that never depends on recognition), and Codex's twelfth review (28 November 2026) to more in §3.11 (custody independent of decryption, public batch checks, last copies by class), and Codex's thirteenth review (28 November 2026) to more in §§3.4, 3.6 and 3.11 (a creation time in every piece, record retention, retry versus terminal), and Codex's fourteenth review (28 November 2026) to more in §§3.4, 3.7, 3.9 and 5 (the creation-time field in every layout, the exact age rule, the 28-day reissue, sizes labelled as the old layout), and the fifteenth review, by Gemini (28 November 2026), to §3.6 and a new §5a (inner formats, the re-keyed accepted-piece record), and the sixteenth review, also by Gemini (28 November 2026), to §3.2 (the signed bundle encoding), §3.4 and §5a (content type, event discriminants); the seventeenth review, also by Gemini (28 November 2026), to §3.2 only (where the pinned libsignal tree sits, outside the repository), and the eighteenth review, by Codex (28 November 2026), to §3.4 (the exact group label), §3.6 (re-sent group keys, erasure and the write-ahead log), §3.10 (who keeps or dissolves a temporary group) and §5a (temporary-group bootstrap fields, the temporary-groups setting); the nineteenth review, by Codex (28 November 2026), to §3.6 (reissue comparison data, the hand-over processing cap, the erasure checkpoint recovery) and §5a (the group text body, the carrier for aged items), and the twenty-second review, by Codex (28 November 2026, group only), to §3.3, §3.4, §3.6 and §5a (the group invitation and join request carried over the pairing link, completion scoped to the attempt, voted-removal evidence and merged removals), and the twenty-first review, by Codex (28 November 2026, group only), to §3.3, §3.6, §4 and §5a (the group ID invitation, the narrowed old-generation exception, its confidentiality wording, durable completion of a join request), and the twentieth review, by Codex (28 November 2026), to §3.4 and §3.6 (old-generation labels after a removal, the cap after decryption), §3.10 and §5a (founder consent checks, the second founder's `JoinRequest` in `YGX1` kind 2); these also need another review.

**Status: proposal for review. Not implemented. No security audit.** Per `AGENTS.md`,
encryption is not built from assumptions. The project owner has decided the
choices in section 2. Section 5 records a review of the open
points by Claude, which also wrote this proposal: it is **not an independent
review**, and the design still needs one before release.

**Audience:** the project owner, who decides the choices in section 2, and
reviewers and coding agents, who check the design in section 3.

The group rules (who is in, who can vote, removals, splits) are built in
[`groups/`](../../groups/README.md) and specified in
[GROUP_MECHANICS.md](../GROUP_MECHANICS.md). Nothing yet stops an outsider, or a
phone carrying messages through the mesh, from reading what a group says. This
proposal covers how group messages are locked so that only current members can
read them.

## 1. The short version

- **Built on Signal's library, with one new layer.** Yap already uses Signal's library
  (libsignal) for one-to-one chats. The same library has Signal's group method,
  called *sender keys*, and this proposal uses it unchanged. The one new piece is an outer layer of
  encryption around each message (3.4), built from standard parts; it needs its
  own review.
- **Each member has their own sending key.** When you send to the group, your
  phone locks the message once with your sending key. Every member who holds a
  copy of your sending key can unlock it. Phones that only carry the message
  through the mesh never get the key.
- **Sending keys are handed over privately.** Your phone gives your sending key
  to each member separately, through an encrypted one-to-one channel with that
  member. Nobody else can read the hand-over.
- **When someone is kicked, everyone changes keys.** Every remaining member
  makes a new sending key and hands it to the others, but not to the person who
  was kicked. Anything they already received they keep; anything sent after the
  change they cannot read, **except the removal evidence, the wipe command and the age
  material sent under the old generation, which they can still read (§4)**.
- **A new member gets current keys only**, so they cannot read messages from
  before they joined.
- **The invite QR holds no keys.** It starts the same in-person pairing Yap uses
  for contacts, and every QR is new and works once.

## 2. Choices for the project owner

All eleven choices are decided (26 November 2026). Choice 11 came out of the review in section 5.

1. **Can new members read messages from before they joined?**
   Decided (proposed by Claude, accepted by user, 26 November 2026): **no**. Sender keys make this the natural result: a newcomer
   receives each sending key at its current position and cannot step it back.
   Letting them read older messages would mean someone re-sending the history,
   which also re-sends whatever was said about them before they joined.

2. **What happens to a message from a kicked member that reaches your phone
   after your phone knows they are out?**
   Decided (proposed by Claude, accepted by user, 26 November 2026): **your phone drops it.** This matches the decided rule that a
   member is out once the removal reaches a phone. Messages your phone already
   had stay. The catch: a message they really sent before being kicked, but that
   was slow to arrive through the mesh, is dropped too, because a phone cannot
   tell when a message was really sent.

3. **How long does a group invite QR work?**
   Decided (proposed by Claude, accepted by user, 26 November 2026): **once, and for 10 minutes at most.** The phone shows a fresh QR
   each time the invite screen opens. A photo of an old QR is useless. Joining
   also needs the inviter and the joiner to scan each other, so someone who
   photographs a fresh QR still cannot join in the joiner's place.

4. **Does joining a group make you and the person who invited you contacts?**
   Decided (proposed by Claude, accepted by user, 26 November 2026): **no.** The channel set up while joining is used for the group
   only. Either of you can still pair as contacts separately.

5. **Besides kicks, when do keys change?**
   Decided (proposed by Claude, accepted by user, 26 November 2026): **on every removal
   and once a week for each member's own sending key.** (Marking a device as lost was
   dropped with multiple devices, 27 November 2026: a lost phone's owner is removed and
   rejoins with a new identity.) The weekly change
   is routine practice. *Corrected after the Codex review (finding 11):* it does
   not, on its own, limit how long someone who copied a phone can keep reading,
   because the new key travels over one-to-one sessions the copier may also be
   able to read (see 3.6). Each change means that member hands a new key to everyone else, so more
   frequent changes cost more mesh traffic.

6. **Accept the cost of a kick in a large group?**
   In a full group of 128, a kick means each of the 127 remaining members hands a
   new key to the 126 others: about 16,000 small private messages spreading
   through the mesh. Decided (proposed by Claude, accepted by user, 26 November 2026): **accept this for now and measure it on real
   phones** before deciding whether large groups need a cheaper method (section
   3.9).

7. **When does a phone count as cut off, for temporary groups (3.10)?**
   **Decided (user, 26 November 2026): it has not heard from more than half of
   the group's active members for 24 hours.** 6 hours was too short: a night's
   sleep alone could set it off.

8. **Who is in charge inside a temporary group?**
   **Decided (user, 26 November 2026): nobody: it runs as a collective**,
   whatever type the original group was, because no one chose a leader for it. It keeps the original
   group's other toolkit settings.

9. **What does "nearby" mean?**
   **Decided (user, 26 November 2026): reachable through the local mesh right
   now**, not only in direct radio range. **Revised (user, 27 November 2026):**
   what matters is being cut off from the main group, whatever the reason.
   Having internet does not mean being connected to the group: no relay or Tor
   may be set up, or relay messaging may be switched off. And if the rest of the
   group is offline, a phone and its neighbours are cut off from it either way.
   So whether phones have internet is not checked; the trigger is not hearing
   from the main group (choice 7).

10. **What if two temporary groups from the same original group come into reach
    of each other?**
    **Decided (user, 26 November 2026): everyone in both gets a notification
    offering to merge.** How, proposed in 3.10: the merge is a new temporary
    group offered to the members of both, each person accepts or not, and each
    old temporary group's messages stay in its own chat.

11. **Can a newcomer see who has voted in a vote that is still open?**
    To work out the result of a vote that started before they joined, a
    newcomer's phone needs to know who has already voted in it (3.3). They
    cannot vote in it themselves, because its list of voters was fixed when it
    started. **Decided (proposed by Claude, accepted by user, 26 November
    2026): yes.** An open vote is the group's current business,
    not its history, and the newcomer is a member now. The alternative hides the
    voters behind hashes. (Since the Codex review, newcomers receive the full
    governance log anyway, so they see open votes as every member does.)

## 3. Design for review

### 3.1 Building blocks

All from libsignal at the revision already pinned for `endpoint/` and `groups/`
(`257105c`). No primitive is written by hand. The only key derivation Yap adds
is the outer layer's (3.4), which uses standard HKDF and needs its own review.

- **One-to-one sessions** (PQXDH set-up, then the Double Ratchet with SPQR), as
  used by the paired endpoint. Here they carry sending keys and private group
  traffic between two members.
- **Sender keys:** `create_sender_key_distribution_message`,
  `process_sender_key_distribution_message`, `group_encrypt` and `group_decrypt`.
  A sending key is a chain key that moves forward with each message and a
  signing key pair. Each message is encrypted with the next key in the chain and
  signed, so members can tell which member sent it and that it was not altered.
  The *distribution message* is what hands a sending key to someone.
- **Identity keys:** the libsignal identity key that already signs governance
  events.

Caveat carried over from the [protocol proposal](../protocol-proposal.md):
libsignal's maintainers do not support its use outside Signal, and the Rust crate
is not a supported public API. The sender-key functions add to that maintenance
commitment.

**Scope:** one device per member, permanently (owner, 27 November 2026).

### 3.2 Pre-key bundles in the group log

Members of a group are not necessarily contacts, so they need a way to open a
one-to-one session with each other without meeting. Each member publishes a
**signed pre-key bundle** in the group log: a signed pre-key and a signed
post-quantum (Kyber) last-resort pre-key. Measured with the pinned library, a
bundle is 1,775 bytes of key material (4 + 33 + 4 + 33 + 64 + 4 + 1,569 + 64), so it
fits within the 8,192-byte event limit.

**Encoding of a signed bundle** (sixteenth review A2). One record, all integers
big-endian, with the exact serialised widths of the pinned libsignal
(the pinned libsignal tree at `../.tools/libsignal-v0.104.0/rust/protocol`, relative to the repository root: it sits **outside the repository**, one folder above it, so a reader needs their own copy of that release to check these widths; an identity key and an EC public key are
33 bytes with their type byte, a Kyber 1024 public key is 1,568 + 1 = 1,569 bytes as
`kem.rs` states, signatures are 64 bytes, key IDs and the registration ID are `u32`),
with no one-time pre-key:

| Field | Bytes |
| --- | --- |
| tag `YGK1` | 4 |
| purpose: 1 catch-up, 2 monthly | 1 |
| bundle ID | 4 |
| registration ID | 4 |
| identity key | 33 |
| signed pre-key ID | 4 |
| signed pre-key public key | 33 |
| signed pre-key signature | 64 |
| Kyber pre-key ID | 4 |
| Kyber public key | 1,569 |
| Kyber pre-key signature | 64 |

The total is **1,784 bytes**: the 1,775 bytes measured earlier plus the tag, purpose and
bundle ID (9). The measurement figure is therefore correct as key material; wherever a
"signed bundle" travels (`JoinRequest.catch_up_bundle`, the monthly bundle event, `YGC1`
kinds 1 and 2, and the named bundle in friend requests and accepts) it is this record,
and sizes that count the bundle use 1,784, not 1,775.

**Purpose byte rule** (owner decision, 29 November 2026; table entries marked * are the
planner's reading of the existing text, 29 November 2026, and the owner did not decide
them). The purpose byte is not covered by the bundle's own signatures. Each route
accepts exactly one purpose and refuses any other value; no signature and no size change
is added.

| Route | Purpose |
| --- | --- |
| `JoinRequest.catch_up_bundle` (including the second founder's in `Genesis`) | 1 |
| `AcceptOffer.catch_up_bundle` | 1 |
| `Genesis` author's own bundle | 1 |
| `ReplaceBundle` (event 18) | 2 |
| Friend request and accept (the responder's named bundle) | 2* |
| `YGC1` kinds 1 and 2 | 2* |

- The joiner's bundle travels in their `JoinRequest`. A new event lets a member
  replace their bundle, for example on a schedule.
- There are no one-time pre-keys, because a shared log cannot hand each one out
  to exactly one person. Libsignal accepts a bundle without them (the one-time
  pre-key is optional in `PreKeyBundle::new`). A replayed first message is still
  refused: libsignal's store records each base key used with a last-resort
  pre-key pair (`mark_kyber_pre_key_used`). The size measurement in 3.9 does not
  test this (each of its calls makes a fresh message); a separate replay and
  restart test against the pinned library is still required. Yap's store must keep that record permanently, not just in
  memory.
- A member replaces their bundle monthly with a new event. Pre-key IDs are
  never reused. The old pre-keys are kept for 24 hours after replacement (deleted at exactly 24 hours: at replacement time + 24 h the key is gone, and the same holds at a pin's retention end; owner-approved, 29 November 2026), for
  set-up messages still in the mesh, and then deleted together with their
  record of used base keys: a set-up message for a deleted pre-key fails anyway.
  This keeps the record bounded. Storing it durably is Yap's job; libsignal only
  calls the store. If the sender of a set-up message is unknown to the store adapter, the decrypt is refused and nothing is stored (owner-approved, 29 November 2026). **One extension** (seventh and eighth reviews): a monthly
  bundle that a friend request has pinned ([encrypted pairing](encrypted-pairing.md)
  §5) keeps its private pre-keys and used-base-key record until that pin is
  released, which is exactly at the pin's retention end (the request's signed expiry
  plus 2 days of allowed clock skew, ninth review finding 4). At most 25 pins exist
  at once, counted separately from pending requests, since a pin outlives a cancelled
  or losing request (pairing §5). *Cost, stated:* recorded monthly set-ups can
  carry sender-key hand-overs, unlike catch-up's restricted first payload, so keeping
  a monthly pre-key longer also lengthens how long a later capture of the phone could
  open those recorded set-ups. The capture/deletion experiment (§3.11, gate 3 in [gates before integration](local-mesh-v3.1-group-envelopes.md#gates-before-integration)) covers retained monthly keys as well as catch-up keys, and §4's claims about old
  messages hold only once every key still able to open them has been deleted.
- **Set-up limits** (Codex finding 13). A set-up message carries the sender's
  identity key in the clear, so a phone first checks, cheaply, that the sender
  is an active member, and refuses anyone else. It then accepts at most 4 new
  sessions from one member per day before doing the expensive post-quantum
  work. A member who needs more (after a restore, say) waits a day. This
  allowance counts **attempts, not successes**, and covers every set-up, whether
  it names a monthly pre-key, a catch-up pre-key or an unknown one: see "Work
  before an answer" in 3.11 for the exact order (sixth review finding 2).
- When two members both open a session at once, the one with the smaller
  identity key (comparing bytes) is the initiator, as in contact pairing, and
  the other session is dropped. This rule compares only set-ups that **both
  phones can read**. A set-up the receiver cannot open (its pre-key is gone) is
  never a candidate, so it can never beat a working catch-up session (fifth
  review finding 1). The recovery transitions are in 3.11.

### 3.3 Joining

1. **Invite QR.** The inviter's phone shows a fresh QR in the format of a contact
   pairing attempt (format version, identity key, random attempt nonce, and a
   commitment to the bundle sent over the local link). It holds no group key and
   no group ID. It is single use and expires (choice 3).
2. **In-person pairing.** Both phones scan and confirm, as for contacts. The
   result is a one-to-one session marked for this group only (choice 4). **The inviter
   records at QR time that this session is for that group.** After the pairing
   bootstrap has completed in the same attempt, the inviter sends a `YGJ1` kind 2,
   invitation, carrying the group ID, **over the in-person Noise link** as `PAIR_DATA`
   type `06`, not as a group piece (encrypted pairing §3; twenty-second review A1). The
   joiner records the binding when it arrives. **Either phone holding the saved, still-pending
   join may resume it inside the deadline, whichever identity is smaller and whichever is the
   inviter**, **including a joiner the first `06` has not yet bound** (it holds "group join, not
yet bound" from the QR scan, and the group is bound only by the first accepted `06`;
twenty-third and twenty-fourth review A1, owner decision; encrypted pairing §3).
3. **Join request.** The joiner signs a `JoinRequest` for **the
   bound group ID** with their bundle and sends it in a `YGJ1` kind 1 as `PAIR_DATA`
   type `07` (§5a, twentieth review A4; twenty-second review A1). The inviter (the sponsor)
   publishes the `Propose` event. The candidate's request never travels in the
   clear.
4. **Admission** follows the built rules (`Admit`, or `AdminAdd` in a normal
   group).
5. **Starting state for the newcomer.** Decided after the Codex review (user,
   26 November 2026): the sponsor sends the newcomer, over their session, the
   **full governance log** from the group's first event. The newcomer's phone
   checks every event with the same rules as every other member, so it relies on
   signatures and rules, not on anyone's summary. It never receives earlier chat,
   which stays unreadable because of sender keys. The app shows the newcomer only
   history from their own join onwards; this is enforced by the app, not by
   encryption, so a modified app could show the earlier governance history.

   **Trust still starts with the sponsor.** A newcomer who knows no other member
   cannot tell a real group from one the sponsor made up with invented members.
   The app should say who introduced them, and mark members the newcomer has
   also verified in person.
6. **Keys.** When a member's phone processes the admission, it opens a session
   with the newcomer from the newcomer's bundle and hands over its current
   sending key. The newcomer does the same towards every member. Received keys
   start at their current position, so earlier messages stay unreadable
   (choice 1).

### 3.4 Sending a group message

- The plaintext starts with a canonical header: group ID, sender's member key,
  a random 128-bit message ID, the sending key's distribution ID, and the hashes
  of the governance events the sender had seen (its log heads). The receiver
  rejects a message whose header does not match how it was received.
- **Every group piece's libsignal plaintext also carries its creation time**
  (thirteenth review finding 1), because an outer wrapper can be replaced and its
  dates prove nothing about the inner message. The field is an 8-byte unsigned
  big-endian time in milliseconds straight after the 4-byte tag (§5, item 4). With
  `now` the receiver's working time, a piece is refused when `now > creation + 32
  days`, or when `creation > now + 2 days`: the exact rule, with its equality
  and future check, is in local storage §5, "The field and the rule, exactly". The
  completion records, and what is retried or terminal for each inner type, are in the
  table there. This only adds a field to Yap's own plaintext.
- The heads let a receiver see which group state the sender was in. A receiver
  accepts a message only from a member who is active in its own current state
  (choice 2).
- The encrypted message travels in an envelope with the same mesh rules as
  one-to-one envelopes (size cap, lifetime, hop budget, deduplication).
- **Address label.** The envelope needs a label so members can spot their group's
  mail without trying to decrypt everything. Each member's phone makes a random
  32-byte label key and hands it over together with its sending key. Labels
  rotate every hour from that key. A receiver
  works out the current label for each member: at most 127 cheap calculations
  an hour. **The exact derivation** (eighteenth review A2):

  ```
  hour = floor(created_ms / 3_600_000)                       (unsigned 64-bit, big-endian)
  tag  = HMAC-SHA256(groupLabelKey,
                     "Yap group label v1" || 0x00 || group ID (16) || hour)[0..16]
  ```

  `groupLabelKey` is the sender's random 32-byte label key for that generation, the
  same key that feeds the outer layer below. There is **no direction byte**: a group
  envelope has one destination and many recipients, so the sender's own key already
  separates one member's labels from another's. The domain string and the group ID
  keep a group label from ever equalling a pair label (which are made from a pair
  secret, with the string `dest`) or the label of another group. The truncation (16
  bytes) and the HMAC are the same as for pair labels
  ([rotating address labels](rotating-address-labels.md) §3, which points here for
  groups); nothing new is introduced. The header's `destination` carries `tag`.
  - **What a receiver indexes.** For every member active in its state, for **every
    retained generation** of that member's keys (up to 8 and 24 hours, "Keeping old
    keys" in §3.6), the tag for every hour from 25 hours before the receiver's current
    hour to 1 hour after it, inclusive (27 hours), the same window as pair labels. So
    a delayed message under a retained older generation still matches. Each entry
    holds the group, the sender and the generation.
  - **Collisions.** If entries share a tag, up to 4 are kept and tried in turn; more
    than 4 is treated as no match, as for pair labels.
  - **When entries go** (twentieth review A1). A generation's entries are removed when its
    retention ends (24 hours after a newer generation replaces it, or earlier if it is
    pushed out by the 8-generation limit). **When a removal replaces the key, the
    pre-removal generation's labels stay indexed until that retention ends**, so a
    continuing member can still recognise and forward the removal's control messages
    (§3.6, "Group scramble"). After the removal, only the narrow set of messages in §3.6
    ("Group scramble", the old-generation exception) is accepted under that generation,
    **never from the removed member's own sender key**; everything else under it is
    refused, with no state change. The removed member's own entries are dropped at once.
  - **After decryption** the receiver recomputes the tag from the authenticated
    creation time, the group and the sender's key for the generation that decrypted,
    and refuses the envelope if it differs from the header's `destination`.
  - Test vectors for this derivation belong to Gate 5 (B9) and its composition review
    to Gate 3 (B7).
- **Outer layer** (Codex finding 5, specified after the second review).
  Libsignal leaves some fields readable: a group message shows its distribution
  ID, chain ID and step number, a one-to-one message its ratchet key, and a
  session set-up message the sender's identity key. Any relay could follow
  those across label changes, so the whole libsignal message is encrypted once
  more before it goes in the envelope. Its plaintext begins with a 1-byte **content
  type**: `0x01` a libsignal message, `0x02` an attachment piece (§5a, sixteenth review
  A4):
  - **Cipher:** XChaCha20-Poly1305 from the maintained RustCrypto
    `chacha20poly1305` crate, pinned like libsignal. Its 24-byte nonces are
    **chosen at random** for every message, so there is no counter to store or
    restore after a crash, and many senders can share a key safely. (RFC 8439
    requires a nonce never to repeat under one key; at 24 random bytes a repeat
    is negligible.)
  - **Key:** HKDF-SHA256 with, as input, the sender's label key for a group
    message (`0x01`), the **recipient's inbox key** for a one-to-one piece
    (`0x02`, see 3.11) or the contact's key for a one-to-one libsignal message (`0x03`), the salt
    `Yap outer layer v1`, and as info: the kind (1 byte: `0x01` for a group
    message, `0x02` for an inbox-key piece, `0x03` for a contact message; the three outer kinds,
    twenty-fourth review, build question 1), the
    group ID (16), the sender's member key (32), the recipient's member key (32,
    zeros for group messages) and the hour number (8, big-endian); 32 bytes
    out. Naming sender
    and recipient separates the two directions of a pair, so the two phones
    never use the same key.
  - **Which hour** (revised after the third review). A receiver does not guess:
    - for an envelope, the hour is taken from the envelope's own creation time,
      which is in `Header::binding()` and so is checked by the cipher;
    - for a hand-over piece, the hour it was wrapped in travels in the clear
      next to its label (8 bytes) and is part of its associated data.

    A receiver derives the one key for that hour, and accepts hours from
    25 hours before its own current hour to 1 hour after it, inclusive, the
    same window as address labels: 24 hours of envelope lifetime plus room for
    clock differences. The window is coarse (a piece can be almost 26 hours
    old), so an envelope must also pass its own exact expiry and lifetime
    checks.
  - **Associated data:** for an envelope, exactly the bytes of
    `Header::binding()` in `core/src/envelope.rs`: 68 today, 70 once local mesh
    v3.1 §1.1 adds the routing class and starting copies. They already include the
    label (as the destination) and the creation time, and leave out the hop
    count that relays change. For a hand-over piece (3.9), its label (16) then
    its hour (8, big-endian), so a piece can move to a new batch unchanged.
  - **Format:** `YGO1`, nonce (24), ciphertext with its 16-byte tag.
  - **Retries** resend the stored bytes unchanged until the piece has waited
    20 whole hours since it was last wrapped. From exactly 20 hours it is
    **re-wrapped** before it is sent again: the libsignal message inside is kept
    exactly as it was, so its session is not disturbed, and only the outer
    layer is redone, under the current hour, with that hour's label and a fresh
    random nonce. The new wrapper is saved before it is sent. A phone that slept
    for longer re-wraps before sending anything. The receiver ignores a repeat of a generation it
    already has, so a re-wrapped copy is harmless.

  **Test vectors:** [`experiments/outer-layer-vectors/`](../../experiments/outer-layer-vectors/README.md)
  (27 November 2026) gives fixed inputs and exact outputs for these rules,
  checks the two libraries against their published test examples in full, and
  tests the receive window and re-wrapping rules with a supplied clock. A Codex
  review the same day recomputed every vector independently and found no
  critical or high problems. Its code is
  a reference for the vectors only, not the app's implementation.

  **`YGJ1` does not use this layer** (twenty-second review A1): the invitation and the
  join request travel inside the in-person Noise link (`PAIR_DATA` types `06` and `07`),
  with no outer wrapper, group label or inbox key, because the joiner has no inbox key yet.

  This layer is new and **needs its own review before it is relied on**; until then, the privacy claims in section 4 hold only without
  it.

### 3.5 Governance events travel encrypted

Governance events (proposals, votes, reasons, removals) are as sensitive as
messages. Between members, they travel as group messages under sending keys. A
non-member relay sees only labelled ciphertext. The signed event inside is
unchanged, so the rules in `groups/` work as built.

### 3.6 Removal and key changes

Each of a member's sending keys has a **generation number**, counting up from 1.
A change of keys is either:
- **justified by the group log:** any removal (by vote, by an admin, or of the
  SuperAdmin). The hand-over names the governance events it answers, so
  receivers can check the reason; or
- **weekly:** the routine change (choice 5); or
- **recovery:** a fresh generation for receivers that fell too far behind
  (below).

**Leaving** (owner decision, 29 to 30 November 2026). A member leaves with one signed
governance event of its own, `Leave`, which names nothing and carries no vote. The other
members drop that member at once, because a member may remove only themselves without a vote.
It is handled exactly as a removal for the keys: the leaver's departure is a justified key
change (the hand-over names the `Leave` event it answers, as it names a removal proposal),
and each continuing member sends the signed event, then changes keys, as above. The group
scramble command is not sent for a leave (it follows a group vote, group mechanics §6). If the
leaver is the SuperAdmin, the existing rule applies: the group runs as a collective until a
new SuperAdmin is chosen. No new cryptography: the event is signed like every other one.

**Group scramble: send before the key change** (owner decision, 28 November 2026;
nineteenth review A2). When a removal **by group vote** passes in a group with group
scramble on, the phone that sends the removal sends, **in this order**: (1) the signed
**removal evidence** (`YGM1` kind 3: the proposal and the votes that carry it, below), then
(2) the scramble command (`YGM1` kind 8, §5a),
both as **ordinary group messages under the generation in use before the removal**
(sender key, the sender's group label, outer kind `0x01`, class 2, the normal group
associated data, a single piece, never batched); and only then (3) hands over the new
generation. The removed phone still holds that earlier generation, and receivers keep
earlier generations for reading (8 generations, 24 hours, "Keeping old keys" below), so
it can decrypt the revocation and the command even if they arrive after the new keys have
gone out. **The key change is not delayed waiting for delivery.** A member who forwards
the command adds its hop and re-sends it under the same rules as kind 7 (§5a), as an
exception to "sends only with the new key", **under that earlier generation**, so the
removed phone can still read it. **The old-generation exception, exactly** (twentieth review A1, narrowed by the
twenty-first review A2, planner decision). The pre-removal generation's labels stay
indexed until its normal retention ends (§3.4), so a continuing member that receives the
removal first can still open, age and forward a command that arrives later. After a
removal, a message under **the generation that removal replaced** is accepted only if,
once libsignal has authenticated it and **its body has been validated**, it is one of
(twenty-second review A3, planner decision):
- `YGM1` **kind 3 carrying the removal proposal P** (`ProposeRevoke`) **or a
  `VoteRevoke` that references P**: P and the votes that carry it past its threshold are
  the allowed evidence, each a signed governance event sent as a kind 3, and each must
  reference P;
- **kind 8 whose revocation hash is P's hash**, as `scramble.rs` and `state.rs` use it
  today (the revocation of a voted removal is identified by its proposal's hash);
- **kind 7 whose item hash is the hash of that P's kind 8 command**
  (`ScrambleCommand::hash()`).

**The target wipes only when its own synced log shows P carried**, using the existing
carried-vote check (`ScrambleGuard`); a correctly signed copy of P alone, or a kind 3 that
is merely well formed, never wipes. Evidence with **missing parents or votes is refused
and can come again later**. If the target never receives enough evidence within the
retention, **the wipe is lost** (a stated limit). **Ordinary storage is unaffected**
(twenty-third review B3): individually valid proposals and votes are stored incrementally
on the normal receive path, and support below the threshold is kept, so votes can
accumulate. The refusal for missing votes applies **only to evidence under a generation
that an already-known removal replaced**, and a missing parent follows the parent-wait
rule of local storage §5.
**Evidence under a replaced generation is judged as one bundle** (owner decision, 29
November 2026): a removal's evidence is the proposal P plus its `VoteRevoke` events, as the
originator already sends them, before the command and the new keys. A piece that arrives
alone is held, like an ordinary event waiting for parents, within the waiting-for-parents
bounds of local storage §5 (the governance-event row: at most 256 events and 2 MB per group,
kept up to 30 days, nothing evicted when full), and is then judged together with the rest
in one transaction. If the bundle does not complete within those bounds, the held pieces
are dropped: the accepted best-effort loss. A named proposal the receiver does not have is
refused until it arrives (owner-approved, 29 November 2026). An entry is dropped on rejoin
only when the receiver's log shows the removal carried and the identity active again
(owner-approved, 29 November 2026). An identity removed, rejoined and removed again within one key
change keeps only the newest entry (owner-approved, 29 November 2026).

**It is never accepted from the removed member's own sender key.** Each retained
generation **records the set of removal proposals its single key change covered**; the
one-key-change rule is kept: several removals handled together still produce one change.
**The set is bounded** (twenty-third review A2, owner decision, option A): per replaced
generation, **at most one entry per removed identity, and only for identities still
removed**. An identity that rejoined drops its entry, and a later removal of the same
identity replaces the earlier entry with the newest proposal. The set holds **at most 128
entries**; if it would exceed 128, the **oldest entries are dropped**, and the wipe and
old-generation control for those dropped removals are **lost**: the same best-effort loss
as above, accepted in the twenty-second review (C3). No key generation is made per
historical removal, and the current-member checks and retention caps are unchanged. Kinds
3, 7 and 8 under a generation are accepted **for any proposal in its set**, each
generation answering only to its own set. A kind 3, 7 or 8
that references an event the receiver does not have yet (the proposal, a vote, or the
command) is **refused and can come again later**. A refusal for missing referenced material is decided **without
recording the message**: it is evaluated in a transaction that is rolled back, so no received
iteration or record is committed and the same ciphertext can come again (twenty-second review
B3). The body is always validated: **the kind number
alone never decides**, so an old-generation kind 3 carrying an unrelated `Propose`, or a
kind 7 for an unrelated objection proposal, is refused. Each forwarder uses the
generation **it** was using before that removal, one per removal. This is best effort: a
forwarder that never held that generation, or whose copy has been deleted (24 hours, or
pushed out by the 8-generation limit), cannot forward, and its copy of the command
may simply not arrive; the locally derived wipe on a verified revocation is the primary
behaviour, and this adds no delay to the key change and keeps no secret longer. The
general promise that messages sent after a removal are unreadable to the removed member
(section 4 and GROUP_MECHANICS §6) is qualified: **after a removal, the removed member can
still read the revocation, the scramble command and the age material sent under the old
generation, including forwarders' copies sent after the key change, and nothing else.**
The target still checks the signed revocation in its own
synced log, and the 24-hour expiry still applies. Removal by an admin never triggers
scramble.

When a phone processes a removal, it makes a new sending key under a new random
distribution ID and hands it over, with a new label key, to every member active
in its state. It never sends it to the removed member. From then on it sends
only with the new key. Several removals processed together produce **one**
change, not one each.

**Limits** (Codex finding 10, revised after the second review). Justified
changes are never refused, because refusing one could keep a removed member
in. They are merged and scheduled instead. Each governance event can justify one
change per sender: naming an event that sender already answered does not count.
The other kinds have **separate** budgets, so one cannot use up another's.
These are rules for **senders**, by the generation's creation time, which the
hand-over carries:
- weekly: at most one per sender in any 6 days;
- recovery: at most one per sender per hour, however many receivers ask, and
  never counted against the weekly limit.

**Receivers do not refuse generations for coming too often** (revised after the
fourth review). Delayed hand-overs can arrive together after a mesh delay even
from a sender who kept to its budget, and refusing the newest would leave its
messages unreadable. Instead a receiver bounds its own work:
- **the cap applies after decryption** (twentieth review A2). A hand-over is inside the
  same one-to-one libsignal channel as acknowledgements, resynchronisation, friendship
  and catch-up messages, and the receiver cannot tell which it is before libsignal has
  decrypted it. So decrypting pairwise messages stays bounded by the **existing outer
  and inner rate limits** (local storage §5), and the cap counts **hand-overs acted
  on**: at most 4 per sender per hour, by its own clock. The hour is a fixed clock hour
  (owner-approved, 29 November 2026). The count is committed in the
  same transaction as the session change, so it survives a restart;
- **a decrypted hand-over over the cap is dropped with no acknowledgement**, and its
  session change is **committed with it**, so the chain never rolls back. It is not
  installed and no record is made. An exact resend is a libsignal duplicate and is
  refused, so the generation comes back only through the sender's reissue (3.7) or the
  receiver's own recovery request ("A receiver that falls too far behind", below). There
  is **no queue**, and nothing is chosen "newest" from pieces whose generation has not
  been read. Among hand-overs acted on, the rules below decide: the highest generation
  is installed, and a lower one with no record is dropped. Each piece's session change,
  input and record are committed together;
- a piece whose digest **exactly equals a saved digest** (including a re-wrapped copy)
  never calls libsignal and so never uses up any allowance (see "Repeated pieces" below);
- if a sender's own creation times show it breaking its budget, the app warns.
  Among the hand-overs it acts on it still installs the newest generation, because a
  hostile member can only waste the work above, which is bounded; a fifth hand-over in an
  hour is dropped as above, whatever its generation (twenty-first review B1).

At worst a hostile member makes each receiver process 4 pieces an hour from
them.

**Repeated pieces** (added after the fourth review). After libsignal has
accepted a message once, it refuses the identical message again
(`DuplicatedMessage`). So a re-sent or re-wrapped hand-over, whose libsignal
message inside is unchanged, cannot simply be decrypted again to find its
generation. Instead, when a receiver accepts a piece, it saves, in the same
commit, a record **keyed on (sender, group, generation)** (fifteenth review A3):
the set of accepted hand-over digests (SHA-256 of the exact libsignal message) for
that generation, at most 4 since a reissue (3.7) comes every 28 days, and the
acknowledgement it sent. When a piece
arrives later, the receiver first removes the outer layer, which proves it
came from someone holding the recipient's inbox key (3.11). If the digest of the libsignal
message inside **exactly equals a saved digest** for that sender, it resends the stored
acknowledgement, at most once an hour per piece (kept per record; owner-approved,
29 November 2026), and does not call libsignal. **Only an
exact saved digest may take this fast path** (eighteenth review A6). Any other piece,
including one that claims a known generation, is decrypted by libsignal first, because
the generation is inside the libsignal plaintext and the outer layer proves only that
the sender knew the group's inbox key, not who sent it. Its result, the session and
reply state are committed together, and the authenticated generation is read
**inside that same transaction**, before it commits, never as a step afterwards:
- **The same generation reissued.** The record for (sender, group, generation) keeps,
  besides the digests and the acknowledgement, **non-secret comparison data** (nineteenth
  review A1): the distribution ID (16), the generation (4) and the sender's sender-key
  **signing public key** (33), 53 bytes in all. All three are public, and no hash of
  any secret is kept. These three fields **define "the same hand-over"**; the label key
  and inbox material follow from the hand-over and are not compared. A fresh
  (non-digest) piece is authenticated by libsignal as usual. **If its distribution
  ID, generation and signing public key equal the record's**, it is re-acknowledged
  from the record and **nothing is installed again**. Its digest is added to the set.
  Such a re-acknowledgement counts against the 4-an-hour cap (owner-approved, 29 November 2026).
  **When the set already holds 4 digests, the new digest replaces the oldest** and
  the piece is re-acknowledged; it is never reinstalled. (This is the full-set rule:
  the newest digest replaces the oldest; owner-approved, 29 November 2026.) **This works after the
  generation's keys have been erased** (for example a day-28 reissue of a generation
  that a newer one replaced): the comparison needs only the record, so no erased secret
  distribution material is kept for it.
- **A different hand-over for a recorded generation** (any of the three fields
  differs from the record) is **refused with no acknowledgement**: the record is kept and
  the piece is logged. If the generation is still installed, the installed key is
  kept as well.
- **A generation lower than the sender's highest installed, with no record,** is
  **dropped and deliberately lost**: the libsignal step stays committed (it cannot be
  undone), nothing is installed and no acknowledgement is sent. Delayed messages under
  that never-received generation cannot be read.
- Otherwise a higher generation is installed as usual.

The receiver keeps, for the
whole membership, each sender's **highest generation installed** (8 bytes per
sender); a hand-over for a generation at or below it with no record is dropped and
never installed again, even after its record has been deleted. **This state belongs to
one membership:** if the receiver or the sender leaves and rejoins, it starts again
from none, because rejoining gives fresh sender keys. Rejoining leaves the current
hour's hand-over cap count unchanged (owner-approved, 29 November 2026).
A `DuplicatedMessage` error with no matching
record is never treated as proof of acceptance; the piece is dropped and
logged, with no reply. This holds even when an older record exists for the generation but
the piece's digest was evicted from its set (owner-approved, 29 November 2026). **A record is kept until `now > latest accepted creation + 32 days`**
(local storage §5), independent of the generation cache and of when a generation
retires (thirteenth review finding 1; local storage §5, "What handled means"), so
deleting one can never let an old piece be processed again.

**Keeping old keys.** Old sending keys, its own and others', are kept for 24
hours, so slow messages can still be read, with at most 8 generations per
member. A generation only becomes a member's current one if its number is
higher than the current one; a delayed older generation **that was already installed**
is kept for reading only. An older generation that was **never received** before a
higher one was installed is not kept: it is dropped and lost (see "Repeated pieces"; owner decision,
28 November 2026, eighteenth review A6). If a member goes past 8 within a day, the oldest is deleted early and
messages still in flight under it are lost. That loss is accepted and shown.

**Erasure** (Codex finding 12). Deleting a generation deletes its chain key, the
skipped message keys libsignal kept for out-of-order messages, and any copy of
its distribution message. A distribution message is not kept after it has been
processed. **After a key-erasure step** (deleting a generation's keys, a retired
contact's or group's secrets, or a deleted pair secret), the phone runs a **truncating
checkpoint of the database's write-ahead log within 60 seconds while the app is
running**, and retries it every minute while readers block it or an I/O error stops it.
A durable "erasure pending" marker, set in the same transaction as the deletion, makes
the next start run it too (local storage §5, "After a key-erasure step"; eighteenth
review A8, nineteenth review A3). **Until that checkpoint succeeds, the deleted key may still sit in the
database's working file** and can be read by anyone who holds the store key. After it
succeeds, the live copy is gone; older copies on flash may remain, and SQLCipher pages
written before the deletion can still be read from an old copy of the file by someone
who also has the store key. This is **not secure flash erasure**, and the claim is
limited to what section 4 says. Gate 3 measures how long the exposure lasts.

**A receiver that falls too far behind** (Codex finding 8). Resending the same
distribution message does not help: at the pinned revision, processing one for
a chain the receiver already has keeps the receiver's old position. A receiver
that cannot decrypt because it is more than 2,000 steps behind, or has no key
for that generation, asks the sender over their one-to-one session. The sender
answers with a **fresh generation** for everyone, at most once an hour however
many ask; it counts as recovery, not as the weekly change. Messages in the gap stay lost for that
receiver. This needs a test against the pinned library before it is relied on.

**Copied phones** (Codex finding 11). A new sending key does not shut out
someone who copied a member's phone, if they can still read that member's
one-to-one sessions. Those sessions recover on their own once each side has
sent a message with a fresh ratchet key that the copier did not see; a copier
who only listens cannot follow that step, but one who can act in the session
can. A member who knows their phone was copied should be removed and rejoin
with a new identity, or re-pair.

A removed member's phone deletes the group's keys. With group scramble on, it also
wipes the group (§6). Like scramble, this is best effort on a phone that may be
modified.

### 3.7 Splits and reconnecting

- Each side changes keys for the removals it sees, as above.
- On reconnecting, a phone that learns a removal it had not seen changes keys
  once after it has processed all the new events, not once per event. This
  avoids a storm of changes after a long split. The replaced generation's set of
  removals is bounded as in §3.6 (one entry per identity still removed, at most 128,
  oldest dropped), so a long absence with much churn cannot grow it without limit.
- A newcomer admitted on the other side gets the current sending keys of every
  member who learns of them, with no key change.
- **Resynchronising** (Codex finding 9). A member who missed a hand-over also
  misses the new label key, so it cannot recognise the messages that would tell
  it something is missing. So each pair of members also keeps a check that does
  not use group labels. When two members' phones first hear from each other
  after a gap, they send each other, over their one-to-one session, the current
  generation number of their sending key. A phone that is behind asks for the
  missing hand-over. A pending hand-over is kept until it is acknowledged or the
  recipient stops being a member; when a newer generation exists, only the
  newest is resent. **A pending hand-over that reaches 28 days old is reissued**:
  the same content is encrypted again as a new libsignal message with a new creation
  time and sent instead (fourteenth review finding 1; local storage §5). It is the
  same generation, so it uses no generation budget, and the receiver's per-generation
  record treats it as the same hand-over.
- **Accepted limit:** while a removal has not yet reached one side, members there
  still hand keys to, and send to, the removed person. They can read that side's
  messages until the removal arrives. This is the same gap as the decided rule
  that a member is out once the removal reaches a phone; encryption cannot close
  it.

### 3.8 Rejoining

A member who is kicked and invited back (decided: same phone, new invite) goes
through 3.3 again. They get current keys only, so messages sent while they were
out stay unreadable. Messages they kept on their phone from before stay, unless
scramble removed them.

### 3.9 Cost, and the alternative considered

**Measured sizes, on the layout before the creation-time field**
(fourteenth review; each piece is now 8 bytes longer inside libsignal's plaintext, and
the figures are remeasured when the encoder is, in gate 1), with the pinned libsignal, using the program in
[`experiments/sender-key-sizes/`](../../experiments/sender-key-sizes/README.md)
(one desktop run on 28 November 2026, no mesh). It encodes the hand-over as laid
out in section 5, and adds the bytes each piece carries outside libsignal: its
label, hour, the outer layer and its four-byte length in a batch (72 bytes per
piece, exact by construction, plus a five-byte `YGB1` prefix once per batch). The
hand-over now includes the 32-byte inbox key of 3.11. Each figure is the largest seen in that case: evidence, not a
proven maximum.

| Item | Bytes |
| --- | --- |
| Pre-key bundle | about 1,775 |
| Sender-key distribution message | 95–96 |
| Piece, new session before any reply, naming 0 / 1 / 16 events | 2,070 / 2,102 / 2,582 |
| Piece, open session, naming 0 / 1 / 16 events | 421 / 453 / 933 |
| Group message carrying 100 bytes of text, before the outer layer's 44 | 204–205 |
| Group message carrying 1,024 bytes of text, before the outer layer's 44 | 1,133–1,134 |

**Batching by size** (Codex finding 6). A removal in a full group of 128 means
127 × 126 = 16,002 hand-overs. One per envelope would be 16,002 envelopes. A
phone carrying nearby messages holds at most 10,000 envelopes and 64 MB
(local mesh v2, "Carrier storage"; the 1,024 envelopes and 8 MB once cited here
are the internet relay server's limits). So each member packs its pieces into as few envelopes as their actual
sizes allow:
- at most 56 KiB of pieces per envelope, leaving room in the 64 KiB limit for
  the header and outer layer;
- at most 128 pieces per envelope, each under 4 KiB;
- each piece is encrypted to its recipient over their session and marked with
  a label from the recipient's inbox key (3.11), so a recipient finds its piece
  without trying the others.

| Event, group of 128 | Envelopes | Total size |
| --- | --- | --- |
| Removal, every session open, naming 1 event (453-byte pieces) | 127, one per remaining member | about 7.3 MB |
| Removal, every session open, naming 16 events (933-byte pieces) | about 381, three per member | about 14.9 MB |
| Removal, new sessions (none open yet), naming 1 event (2,102-byte pieces) | about 635, five per member | about 34 MB |
| Removal, new sessions (none open yet), naming 16 events (2,582-byte pieces) | about 762, at least six per member | about 41 MB |
| A newcomer joins | about 127 to the newcomer, and 5 batches back | about 530 KB |
| One member's weekly key change | 1 | about 53 KB |

The first row is about a tenth of one phone's carrier storage and the new-session,
16-event row about two thirds. That row is the largest case measured, not a proven
maximum: 126 pieces of 2,582 bytes are 325,332 bytes, beyond five batches' 286,720-byte
piece budget, so each sender needs at least six batches (127 × 6 = 762 envelopes),
before fallback copies and retries. Event lists matter as much as session state, so
the one-event, five-batch row is not the worst case. Limits are enforced from the
actual encoded bytes of each batch, never from these sampled sizes. One removal fits; several at once, or a busy crowd, can still
push batches out, and resynchronising (3.7) repairs that more slowly. Sessions
are normally opened when a member joins, which keeps removals near the first
row.

**Carrying a batch** (Codex finding 7). A batch has many recipients, so the
one-recipient custody rules do not fit. Proposed:
- relays treat a batch as one envelope with one digest, and never take pieces
  out, so deduplication still works;
- a relay keeps it until it expires or its limits force it out, not until one
  recipient has it;
- each recipient acknowledges its own piece to the sender over their session;
  the sender resends only unacknowledged pieces, in a new, smaller batch;
- each piece states inside its own encryption the group, the recipient and the
  generation, so it is checked on its own and does not depend on the batch.

How nearby carriers handle group envelopes (no `DELIVERED`, more copies,
batches kept whole, eviction and flood limits) is proposed in
[local mesh v3.1](local-mesh-v3.1-group-envelopes.md), awaiting review.

**MLS** (the IETF Messaging Layer Security standard) makes a removal cost far
less in large groups. It is not proposed for version 1 because it needs every
member to agree on one order of key changes, which a split mesh cannot give
without a coordinator. Two sides of a split would end up with two key states and
no standard way to join them. It is also a further dependency, outside the
library already reviewed for Yap. Revisit it if measurements show removals in
large groups are too costly.

### 3.11 Inbox keys and the batch container

Written for the second review of local mesh v3.1 (its findings 7 and 13), 28 November
2026. Needs review.

**The problem.** A piece (a hand-over, an acknowledgement, a resynchronisation or
recovery message between two members) must be findable and wrapped with a key its
recipient already holds. Two recipients hold none of the sender's group keys: a
**newcomer**, who has not received any yet, and a **member who fell behind**, who missed
the hand-over that carried the new ones. Members may also never have paired with each
other in person, so there is no pair secret to use either.

**Inbox keys.** Every member makes random 32-byte **inbox keys** of their own, one set
per group (never shared between groups, so pieces in two groups cannot be linked):
- the **fallback inbox** travels in the member's signed `JoinRequest` (3.3). The
  signature covers it, the group ID and that membership. It is in the governance log,
  which members receive encrypted (3.5) and newcomers receive from their sponsor, so
  every member knows every other member's fallback inbox, and a newcomer knows its own
  from the start. A member keeps its fallback inbox for as long as it is a member, and
  a returning member who rejoins makes a new one;
- the **current inbox** is replaced at every key change of the member's own (3.6). The
  new one travels inside the same hand-over pieces as their new sending key and label
  key, numbered with the hand-over's generation, so a removed member never learns it
  and a receiver never accepts an older one in place of a newer one;
- a member keeps an old current inbox for 7 days after replacing it, and at most 8.

Ordinary pieces go to the newest current inbox the sender knows. **Catch-up pieces**
(resynchronisation, recovery requests and answers, and any retry of a piece that has had
no acknowledgement for 24 hours) also go to the fallback inbox. So the **address** always works:
two members who both missed each other's key changes, however long ago, can still reach
each other. Whether they can then open each other's messages is covered by the catch-up
bundle below. There is no time limit on being away while both stay members (owner, 28
November 2026).

The cost: someone removed from the group still knows the fallback inbox keys from
before. With a modified app near the mesh, they can recognise catch-up traffic from S
to R, hour after hour, and see its size. They cannot read it, and they cannot tell
where R is from the address alone, because every nearby phone receives a last copy.
This traffic is not unlinkable to them, though, and the other observations in local
mesh v3.1 §1.4 (which envelopes a phone has seen, re-offering) still apply.

**The catch-up bundle** (decided, owner, 28 November 2026). The bundle in a member's
signed `JoinRequest` is its **catch-up bundle**: its signed pre-key and post-quantum
last-resort pre-key are kept for as long as the member is in the group, used only for
catch-up set-ups, and never replaced by the monthly bundle change (3.2). Because it is
in the signed log, every member always has it, however far behind they are.

**Catching up when sessions are gone.** Suppose S and R have no working session, and
S opens one from a bundle R has since replaced, so R cannot read S's set-up message:
1. R finds the piece by its label, but cannot authenticate it, so it treats it only as
   a hint that S may need catching up.
2. R opens a fresh session to **S's catch-up bundle** and sends S, to S's fallback
   inbox, a catch-up piece holding **only** R's current signed bundle and log heads
   (the permitted first payload: see "The cost of keeping catch-up pre-keys").
3. S can always read it (its catch-up pre-keys are kept), learns R's current bundle,
   and replies over that session. Only after R has decrypted S's reply do the two
   resynchronise the missing log, sender keys and pieces over it (3.7). Until then R
   sends nothing else on that session.
4. If R is the one behind, the same happens the other way round.

**Which session survives** (fifth review finding 1). These rules use only libsignal's
own session record, which keeps one current session per peer and archives older ones:
- **One side behind.** S's failed set-up was never readable, so R's catch-up set-up is
  the only candidate, whatever the identity order. When S processes it, libsignal makes
  it S's current session and archives S's own unanswered session to R. S stops
  retrying its failed set-up from then on, and drops every piece it had queued for R
  under the old session. It does not re-send those pieces. What R is missing is worked
  out again from the log heads in step 2 and sent fresh over the new session (3.7).
  Installing the new session, dropping that queue and recording the base key happen
  in one store transaction, so a restart sees either the old state or the new one.
- **Both behind at once.** Each phone fails to read the other's set-up, so each sends a
  catch-up set-up to the other's catch-up bundle. Both of these are readable, so the
  ordinary rule in 3.2 applies: the catch-up session opened by the smaller identity
  key wins. The other phone archives its own catch-up session and sends its step 2
  payload again over the winner. Nothing beyond step 2 has been sent on the losing
  session, because step 3 waits for a reply.
- **The order of selection** (seventh review finding 1). A catch-up session a phone
  has opened itself is **provisional** until either a reply on it is handled or a
  competing set-up has been compared with it. When an authenticated catch-up set-up
  arrives from a member while a provisional session to that member exists, in one
  store transaction: (1) authenticate it (libsignal processing, not yet committed);
  (2) compare the two by identity key; (3a) if the incoming one wins, install it,
  archive the provisional one, retire its queue, save the catch-up record and reply as
  above, and commit; (3b) if the provisional one wins, commit nothing from the
  incoming set-up and keep waiting for a reply on the provisional one (the other phone
  will receive this phone's set-up, lose the comparison and reply on it). The chosen-
  session rule below applies only after this selection, so it can never stop the
  winner being installed.
- **Lost replies.** R resends its step 2 piece, unchanged and on the same session, at
  most once an hour (inside the answer limits below) until a reply arrives or 7 days
  pass. Then R shows "Out of step with <member>: ask to be re-invited". A further hint
  from S during that time does not start a second session. R keeps its exact set-up
  bytes, retry count and deadline in the store, so a restart carries on the same retry.
- **A saved catch-up record** (sixth review finding 1). libsignal refuses a set-up it
  has already processed, so a repeat cannot simply be decrypted again. When S accepts
  R's catch-up set-up, **one store transaction** holds: the installed session, the
  retired queue, the replay record, the SHA-256 of the exact inner set-up bytes, and
  the exact reply S encrypted to it, with a 7-day deadline. S keeps at most one such
  record per member; a newly accepted catch-up from that member replaces it. When a
  set-up arrives whose digest matches a saved record, **that is looked up first**,
  before the allowance, the replay list and libsignal: S re-sends the saved reply in a
  fresh outer layer for the current hour, at most once an hour per member, and uses no
  allowance, no replay slot and no new session. This applies even when that member's
  replay list is full. A duplicate that does not match a saved record is never treated
  as accepted: it is refused as a replay. After the deadline the record is deleted and
  a repeat is refused like any replay. Because the reply is saved in the same
  transaction as the session, a restart after installing it still sends that reply.
- **Keeping to the chosen session.** libsignal makes a newly processed set-up the
  current session, and can switch to an archived session if a message decrypts under
  it. So Yap saves which session it chose for catch-up (by its base key) and, until
  the first reply on it has been handled, does not commit a message from that member
  that decrypts only under a different session. This applies to the phone that
  **opened** the chosen session, and ends when its first reply is handled. The phone
  that **accepted** a catch-up set-up has already installed it as current and
  needs no such rule. A competing catch-up set-up is handled by "The order of
  selection" above, never by this rule.
- **Tests:** both identity orders, both behind at once, a lost step 2 piece, a lost
  reply answered from the saved record (including when the replay list is full), a
  repeat after the record's deadline, repeated hints, set-ups naming a monthly or an
  unknown pre-key counted against the allowance, the allowance surviving a restart,
  and a restart at each step: after the catch-up set-up is
  sent, after it is installed, and after the first reply. All against the pinned
  libsignal.

So end-to-end catch-up is expected to work as long as both are still members: the
address (fallback inbox) always reaches them, and the catch-up bundle is kept. That
is a design intention, not a guarantee from key availability alone, until the tests
above pass. If one of them has been removed in the meantime, a phone lost its catch-up
keys (a reset), or the replay list below is full, the app shows "Out of step with
<member>: ask to be re-invited".

**Limits on step 1:** a failed set-up proves nothing about who sent it. A removed member
still knows fallback inboxes and could fake failed set-ups naming active members to make
phones do catch-up work. So a phone sends at most one catch-up answer per claimed sender
per hour and at most 10 an hour in total, and the answer goes only to the claimed
sender's own catch-up bundle and inbox, so a faker gets nothing readable.

**Work before an answer** (fifth review finding 4, sixth review finding 2). For
**every** incoming set-up, whether it names a monthly pre-key, a catch-up pre-key or an
unknown one, in this order: (1) the outer layer opens (proving knowledge of the inbox
key); (2) the cheap check that the clear identity key belongs to an active member;
(3) the saved catch-up record lookup above, and an exact repeat is answered from it
and stops here; (4) one unit is taken from that member's allowance of 4 set-up
attempts a day (3.2), **whether or not the set-up then succeeds**, and the set-up is
dropped if the allowance is used up; (5) a phone-wide limit of 64 set-up attempts an
hour across all groups and contacts, checked at the same point; (6) only then the
libsignal processing. A set-up whose pre-key is missing or unknown fails before the
post-quantum work. The allowance is one counter per member identity on this phone,
shared across all groups, and saved in the store, so a restart does not reset it.
**The charge is its own transaction** (seventh review finding 2): steps (4) and (5)
commit the charge in a small transaction of their own **before** step (6) starts,
and it is never refunded. Step (6) then runs as an ordinary all-or-nothing operation
(local storage §4): if libsignal refuses the set-up, every session, pre-key, history
and outbox change from it is discarded, but the charge stays. If the charge itself
cannot be committed (storage full), the set-up is dropped without any libsignal work.
The same applies to the answer limits in step 2: a reply's rate charge is committed
before the reply is made.
Only a set-up that libsignal authenticates writes a replay record, so a faked set-up
can never fill another member's replay list. Answers (step 2) are then limited as
above.

*Stated limit:* the identity key is not authenticated until libsignal succeeds, so a
removed member who keeps faking set-ups naming S can use up S's allowance on this
phone every day, for as long as the attack goes on, and honest new sessions from S
then wait. Existing working sessions and saved catch-up records are not affected. This
is a denial-of-service limit, not a way to get a replay accepted; a stronger admission
rule would need its own reviewed design.

**The replay list** (decided, owner, 28 November 2026). Base keys used with my catch-up
pre-keys are recorded for the whole membership, so a replayed catch-up set-up is
refused (3.2). The list cannot be trimmed while the catch-up key exists, so it is
capped at **256 records per other member** (about 20 KB; about 2.6 MB for a full
128-member group), counted in the endpoint store's byte accounting (local storage §5).
Records are never evicted. A 257th catch-up record for one member is refused, so that set-up is refused (owner-approved, 29 November 2026). When one member's list is full, further catch-up set-ups
from that member are refused before any libsignal work and the app shows "Out of step
with <member>: ask to be re-invited". Catch-up should be rare, since it only follows
long absences. If a record cannot be written (storage full), the set-up is refused,
never accepted without its record. Tests: repeated failed hints, many valid distinct
catch-up set-ups up to the cap and one past it, an exact replay after the session was
lost and after a restart, and a full store.

Today's endpoint adapter deletes a post-quantum pre-key when it is used, and the pinned
libsignal in-memory store keeps its used-base-key list only in memory. Neither is the
durable, kept-for-the-membership store described here. That store is new Yap code.

**The cost of keeping catch-up pre-keys** (accepted, owner, 28 November 2026). Someone
who records catch-up set-up messages from the air and later takes the whole phone, with
its identity key and catch-up pre-keys, can open those recorded set-ups, including ones
whose sessions and chats were deleted long ago. To keep that exposure small, **the only
content allowed before the other phone's reply is step 2's payload**: the sender's
signed bundle at that time (public keys, already shared with the group) and its log
heads (which show how far it had got in the group log, not what the log says). Sender
keys, missing log events and pieces are sent only after the reply, when the session
has moved on to keys made fresh by both phones (libsignal's ratchet), which are not
kept. That those later messages stay unreadable to such an attacker is expected from
how libsignal works but **not yet shown**: a test against the pinned library must
record catch-up traffic, the later hand-overs, deletion of keys and history, and then
use the kept catch-up secrets, and report what can still be read. The separate
cryptographic review of this trade-off is still needed. §4's claims about old messages
apply to everything except the recorded step 2 payloads.

**Held pre-keys also open later set-ups** (gate 3 finding 3, owner-approved, 29 November 2026). A catch-up pre-key that is still held also opens set-ups recorded after a capture, not only those recorded before it, until the bundle is replaced and deleted.

**When a catch-up bundle is replaced** (owner decision, 29 November 2026). A catch-up bundle is marked replaced when the join completes, and the existing 24-hour deletion of replaced bundles then applies.

**Hand-over timing** (owner decision, 29 November 2026). A group key hand-over is sent only after the receiver's first reply in that session. This extends the existing "restricted first payload" rule above.

**Piece labels and wrapping.** A piece from S to R:
```
label = HMAC-SHA256(inbox key of R, "Yap piece label v1" || S's member key (32) || hour (8))[0..16]
```
and is wrapped as kind `0x02` (3.4) with that inbox key as the input. R finds its pieces
by working out, for each member S of each of its groups and each hour in the usual
window (25 before to 1 after), the label it would receive under each inbox key it still
holds: its fallback inbox, its newest current inbox and any older current inboxes it
keeps. That is at most 27 × 127 × 10 = 34,290 entries per group, about 550 KB of tags.
The table is updated as soon as membership changes, an inbox key is added or dropped,
or the hour turns; collisions keep up to 4 candidates, as for address labels. Because
the sender's key is in the label, pieces for one recipient from different senders do
not share a label, so strangers cannot link batches by a repeated recipient.

So:
- a **newcomer** finds its first pieces with its own inbox key and the member keys in
  the log its sponsor gave it, with no new primitive and no clear identity key: the
  libsignal set-up message, which shows the sender's identity, is inside the outer
  layer. This replaces the option of encrypting a newcomer's first piece with HPKE.
- a **member who fell behind** still holds its fallback inbox, so it still finds
  resynchronisation and recovery messages addressed to it, however long it was away.
- the **cheap admission check** in 3.2 now runs after the outer layer is removed (one
  AEAD decryption), which also proves the sender knew the recipient's inbox key.

*What other members learn:* every member knows every other member's inbox keys, so a
member could recognise and unwrap pieces addressed to someone else and learn their
sizes, timing and who sent them, but not read them: the inside is a one-to-one
libsignal message. Unwrapping the outer layer therefore proves only that the sender
knew the inbox key, not which member it is: the inner libsignal session, group,
recipient and generation checks decide that. A removed member keeps the fallback
inboxes it knew, and the current inboxes until each member's next key change, which
follows the removal. Signed governance logs keep fallback inboxes for as long as the
log is kept, so they are never claimed as erased.

**A single piece** (an acknowledgement, a resynchronisation request) travels as a
class 1 envelope whose destination is the piece label and whose ciphertext is the
wrapped piece.

**A batch** travels as one class 2 envelope (local mesh v3.1 §1.1) whose destination is
the sender's current group label, so members who are up to date recognise it straight
away. Its ciphertext is:

| Bytes | Field |
| --- | --- |
| 4 | `YGB1` |
| 1 | piece count `n`, 1 to 128 |
| 28 × `n` | per piece: label (16), hour (8, big-endian), length (4, big-endian) |
| rest | the wrapped pieces, in the same order, back to back |

Rules:
- Each length is at most 4,096 bytes, the pieces together at most 56 KiB, and the
  lengths add up exactly to the rest of the envelope. A batch that breaks any of these
  is refused whole, before any piece is opened.
- The count must be 1 to 128 and the whole directory present; lengths are added with
  checked arithmetic before anything is sliced or allocated; a zero length, a length
  of 44 bytes or less (the outer layer alone, with nothing inside), trailing bytes, or an hour outside the
  window makes the batch invalid, refused whole.
- A phone that is not up to date with the destination label scans the `n` labels
  against its piece table: at most 128 lookups. For each match it tries to remove that
  piece's outer layer with each candidate key for that label (up to 4), stopping at the
  first that opens. **Only a piece whose outer layer opens counts as "for me"** under
  local mesh v3.1 §1.3, so a copied label in an invalid batch does not make the phone
  keep it. Labels must be unique within one batch's directory; a repeated label makes
  the batch invalid, refused whole.
- **Total work per envelope** (fifth review finding 10): at most **32 outer decryptions
  per opening attempt**, counting both the opening before the `ACK` (step 3 below)
  and any on the worker (step 7). A piece whose outer layer opened is not opened
  again in the same run; after a crash, opening may start again from the carrier
  row, so an envelope can see up to 32 more trials per crash (local storage §5, "A
  trial is not journalled"). When the 32 are used up: if at
  least one piece opened, the phone keeps the envelope and processes the pieces that
  opened; if none did, the envelope counts as not for this phone.
- **The receive order** for any class 2 envelope, also referred to by local mesh v3.1
  §1.3: (1) frame, stamp and flood checks; (2) label lookup, destination first, then
  the batch directory; (3) for a batch matched only through the directory, the bounded
  outer-layer opening above; (4) keep, drop or own message; (5) commit the carrier
  store or seen record; (6) mesh `ACK`; (7) later, on the worker, inner libsignal
  processing; (8) later still, the piece acknowledgement. Nothing in (7) or (8) changes
  the `ACK` already sent. Outer tries in steps 3 and 7 are charged and limited as in
  local storage §5's receive table (ninth and tenth reviews). The `ACK` in step 6
  never depends on whether outer tries are left, and neither does custody: an
  envelope kept in step 4 by its destination label is carried exactly as it would be
  without recognition, with only a local own mark, and opened in step 7 when tries
  are available; a directory-only batch that opened nothing is handled as not for
  this phone. Step 5 commits the carrier row first; the endpoint's small work record
  follows the `ACK` and is rebuilt at start if missing (local storage §5, eleventh
  review). So neither the `ACK` nor later offers reveal which labels a phone
  recognises, except in the stated nearly-full-storage case.
- An envelope kept because its destination matched a **current group label** is kept
  without opening (step 3 is skipped). **Its custody never depends on what this
  member's decryption finds** (twelfth review finding 1): otherwise a member could
  send junk under a group label and learn, from later `WANT` answers or onward
  offers, which phones dropped it. So:
  - **A missing sender or generation is a retry, not a terminal failure** (thirteenth
    review): a piece whose sender or generation is not yet known from the log leaves
    its work record Queued, to be tried again when the log or key arrives, until the
    piece is too old or the carrier row ends.
  - an **ordinary group message** (one sender-key ciphertext) that this member fails
    to decrypt in step 7 only loses its local own mark and work record; the carried
    copy stays under the ordinary carrier rules, exactly as on a phone that never
    recognised it;
  - a **batch** (`YGB1`): its directory rules above are **public structural checks**
    that every phone, member or stranger, applies at intake in step 1, so an invalid
    directory is refused by everyone alike. A valid batch is then carried for its
    lifetime whatever happens to this member's own piece.

  *Stated cost:* a copied group label can make members, like strangers, carry junk
  until it expires or is evicted, within the carrier's caps.
- **Last copies, by class** (twelfth review finding 1). A **one-to-one recipient**
  keeps a last copy as an own row and does not offer it onwards, as v3.1 §1.3 says. A
  **group member** that receives a last copy becomes a last-copy holder and offers it
  onwards to other phones (v3.1 §1.3), which keeps member-to-member carrying working;
  the already accepted disclosure that re-offering reveals group membership (v3.1
  §1.4) applies here and is the one exception to "custody never depends on
  recognition" outside the nearly-full-storage case.
- Tests: a copied label in an invalid batch; a valid outer layer with invalid inner
  content; a collision candidate that opens only on a later key; a current-label batch
  with no piece for this member; a directory with a repeated label; and 33 matching
  candidates in one envelope.
- Each piece found is then opened on its own. A piece that fails its inner checks is
  skipped and logged; the other pieces are unaffected. A phone that kept the batch
  carries it unchanged, whatever happened to its piece.
- **Two acknowledgements, kept apart:** the mesh `ACK` means "this phone has handled
  the envelope": it is sent both after storing and after dropping a last copy (local
  mesh v3.1 §1.3), so a sender never treats it as proof that anyone holds the batch.
  The piece acknowledgement
  means "this member installed this generation" and travels later, as a single piece
  back to the sender, after the commit in 3.6 ("Repeated pieces").
- Pieces carry their label and hour in their own associated data (3.4), so a sender
  can move unacknowledged pieces into a new, smaller batch unchanged. A **single
  piece** in its own class 1 envelope uses the same piece associated data (label and
  hour), not the envelope header, so the same bytes are valid in either form.
- An authenticated piece acknowledgement settles that recipient's pending piece even if
  the mesh `ACK` was lost. It settles nothing for other recipients, and never lets a
  carrier delete a batch.

*What strangers see:* a class 2 envelope with a batch's structure, its piece count and
each piece's size and hour. That shows a key change is happening, as its size already
did (local mesh v3.1 §1.1). Padding the count is possible but not proposed.

The kind `0x02` vectors in
[`experiments/outer-layer-vectors/`](../../experiments/outer-layer-vectors/README.md)
change to use the recipient's inbox key, and piece-label vectors are added.

**Temporary groups** (3.10) are new groups: every member makes a new fallback inbox and
catch-up bundle for them, carried in their `AcceptOffer` (§5a), and a new current inbox
as for any member; nothing is reused from the original group.

**Tests also required:** two members who both missed each other's key changes for 30
days, and for 8 rapid changes, still catch up through fallback inboxes; a set-up
message to a deleted pre-key gets a catch-up answer; an older inbox is never accepted
over a newer one; a copied label in an invalid batch is not kept.

**Test:** a newcomer with no group keys receives its first piece, through a stranger,
inside a batch from a member it has never paired with; a member that missed one
generation recovers through resynchronisation; a batch with a bad length is refused
whole; a batch with one corrupted piece still delivers the other pieces.

### 3.10 Temporary groups for cut-off members

Decided by the project owner (GROUP_MECHANICS.md §9): temporary groups are a
toolkit setting; they form automatically, with no one picking members or
starting them; every member in reach is asked whether to move; no new QR codes
are scanned; and it only happens with at least 2 members of the group nearby.
This section proposes the mechanics.

**When.** A phone offers a temporary group when all three hold:
- the original group has the setting on;
- the phone counts as cut off: it has not heard from more than half of the
  group's active members for 24 hours (choice 7);
- at least one other active member is reachable through the local mesh right
  now, making at least 2 (choice 9);
- whether any phone has internet is not checked: being cut off from the main
  group is what counts, whatever the reason (choice 9, revised 27 November
  2026).

**One group per cut-off part.** Every phone in the part would otherwise make its
own. The phones in reach of each other agree on one to do the paperwork: the one
whose member key is smallest (comparing bytes). This is a fixed rule, not a
person's choice, and that phone's owner is asked like everyone else.

**The offer.** That phone makes a fresh group ID and sends an offer over the
one-to-one sessions members already have from the original group (3.2), so no
QR is needed. Those sessions are tied to identity keys that were checked in
person when each member joined. Each phone shows a notification: the original
group has lost contact with most members; move to a temporary group with the
people nearby? Accepting is the person's own explicit consent, as §9 requires.

**Starting it.** The temporary group starts when 2 people have accepted; their
phones sign its first event, as the two founders of any group do: the one with the smaller
member key authors `Genesis`, and the other's signed acceptance is carried inside it
(§5a, nineteenth review A4). Each later
acceptance admits that person without a vote, because the offer only goes to
active members of the original group. Every phone checks that against its own
current state of the original group (Codex finding 14): a removal the phone
already knows about always blocks the person, whatever an offer says.

**Someone arriving later.** Decided (user, 26 November 2026): when another
member of the original group comes into reach of a temporary group that has
already formed, the members get a notification saying so and asking whether to
invite them. **One member's tap is enough**; the person then gets the offer and
joins by accepting. There is no vote: everyone in the temporary group is cut off,
so a vote would have no more to go on than the person tapping. The accepted risk
is that the late arrival may be someone removed elsewhere.

**Keys and contents.** Fresh sending keys and label keys, made as in 3.3–3.4.
Nothing is copied from the original group: no keys, messages or governance
history. The temporary group lists its members from the acceptances alone, not
from the original's roster. It shows as a separate chat.

**Two temporary groups meeting.** Decided: when two temporary groups from the
same original group come into reach, everyone in both is offered a merge. The
phones can recognise each other because they all belong to the original group.
Proposed mechanics:
- The merge is a **new** temporary group, made and offered as above to every
  member of both. Each person accepts or not; nobody is moved without agreeing.
- Each old temporary group's messages stay in its own chat, which can be kept or
  dissolved. They are not copied in, because the people from the other group
  never had them.
- If the two parts together now hear from more than half of the original
  group's active members, the phones are no longer cut off. The original group
  works again, so no merge is offered; each temporary group is kept or
  dissolved as on reconnecting.

**Reconnecting.** Decided: each temporary group can be kept as a separate chat or
dissolved, and is never merged into the original. **Who decides** (owner, 28 November
2026; eighteenth review A10): **each member, for their own phone only.** There is no vote
and the creator has no special power. **Dissolve** means the existing leave operation
(§3.6 and the leave rules) **plus deleting that temporary group's local history and
pending sends on that phone**; nothing is sent to anyone else beyond what leaving
already sends. **Keep** means staying. The temporary group carries on for whoever keeps
it, so one member dissolving never ends it for the others.

**Limit.** A member removed elsewhere is still an active member as far as the
cut-off part knows, so they receive the offer like anyone else. A QR scan would
not reveal that either. The app must say that it cannot know who was removed
elsewhere, and never call the temporary group safe.

**Review of the mechanics (see section 5, and the Codex findings named):**
- **Who is in reach** (finding 15). Having a message from someone proves who
  wrote it, not where they are or when: a relay can deliver an old message
  late, or carry fresh ones between distant meshes. So a phone checks reach
  directly: it sends a fresh random challenge, encrypted to the group, over the
  local mesh only, and counts a member as in reach if their answer, which must
  include that challenge, comes back within 30 seconds. This shows the member
  answered just now through the local mesh. It does not prove physical
  closeness, and a relay that tunnels traffic between meshes can still make two
  places look like one. Strangers see only ordinary labelled envelopes; the
  group's ID never goes over the air.
- **Hearing from members** (finding 15, revised after the second review). For
  "not heard from in 24 hours" to mean something in a quiet group, every
  member's phone sends a small encrypted heartbeat every 6 hours, which leaves
  room for delays and missed ones. Being cut off is still a judgement, never
  certain, and the app says so; it does not claim that nobody has internet.
- **Two phones both doing the paperwork** (finding 16, revised after the
  second review). The phone with the smallest member key does the paperwork,
  with a deadline at every step:
  1. the offer goes out within 2 minutes;
  2. the first two acceptances are followed within 2 minutes by the founding
     event, signed by those two;
  3. everyone who has accepted has the first sending keys within 5 minutes of
     their acceptance.

  If any step is missed, the attempt is abandoned and any phone that accepted
  may start a fresh one. A fresh attempt always needs fresh consent, because
  each acceptance is bound to one offer. While an attempt is keeping to its
  deadlines, it is never replaced because a smaller key turns up. Two attempts
  that have both formed are two temporary groups meeting, and the merge offer
  applies.
- **Binding consent** (finding 16). An acceptance names the exact temporary
  group ID, the original group, the member's current membership in it (the
  event that admitted them, which changes if they left and rejoined), the
  settings and the offer it answers. It cannot be reused for another formation
  or merge.
- **New events.** The temporary group's first event (`Genesis`) records the original
  group's ID and the log heads of the phone that made the offer (seen only by
  members, since it is encrypted); the exact fields are in §5a (eighteenth review A4).
  `AcceptOffer`, signed by the person
  accepting, is valid only if they are active in the original group both at
  those heads and in the checking phone's own current state (finding 14). It also
  carries the accepter's **fresh fallback inbox key and fresh catch-up bundle**, so the
  rest of the temporary group can reach and catch up the accepter without touching any
  secret of the original group (§5a).
  `InviteNearby`, from any member, offers the group to a late arrival, who then
  sends `AcceptOffer`.

## 4. What this protects, and what it does not

Narrowed after the Codex review (findings 5, 11 and 12).

**Protects:**
- message and governance content from non-member phones carrying it, and from
  internet relays;
- messages sent after a removal (once the removal has reached the sender's phone)
  from the removed member, **with one qualified exception**: after a removal, the removed
  member can still read the revocation, the scramble command and the age material sent
  under the old generation, including forwarders' copies sent after the key change, and
  nothing else (3.6, twenty-first review A2);
- messages sent before a newcomer joined, from that newcomer;
- old **ciphertext**, on a phone seized later, whose keys have really been
  erased (3.6). It does not protect chat history kept on the phone.

**Does not protect:**
- anything a member already read or copied, including a kicked member's copies;
- chat history stored on a phone that is seized unlocked;
- the window during a split before a removal reaches the other side (3.7);
- delayed messages under a generation the receiver never received before a higher one
  arrived: they are lost (3.6, eighteenth review A6);
- a scramble wipe, if the target never receives enough removal evidence (the proposal
  and its carrying votes) within the retention: it is lost (3.6, twenty-second review A3);
- the wipe and old-generation control for removals dropped from a replaced generation's
  set when it holds more than 128 (3.6, twenty-third review A2);
- against someone who copied a member's phone, until that member's one-to-one
  sessions recover or they re-pair (3.6). The weekly key change alone does not
  end it;
- metadata. Relays see envelope sizes, timing and which phones pass envelopes
  on, and that a label recurs within its hour. Until the outer layer (3.4) is
  reviewed and built, they can also read libsignal's own headers and follow a
  sending key across label changes for as long as it lasts;
- any of this on a phone running a modified app.

## 5. Review of the open points

Done by Claude on 26 November 2026, against libsignal's source at the pinned
revision and the measurement in 3.9. This is the proposal's own author checking
it: **not an independent review**.

1. **No one-time pre-keys.** *Resolved:* replay of a first message is refused
   by libsignal's record of used base keys, according to its source. The size
   measurement did not test it: a separate replay and restart test against the
   pinned library is still required. Yap must store that record permanently and
   replace bundles monthly (3.2).
2. **Checkpoints and concurrent branches.** *Replaced after the Codex review:*
   newcomers receive the full governance log instead (3.3, step 5).
3. **Knowing a hand-over arrived.** *Proposed, revised after Codex findings 8
   and 9:* the recipient acknowledges each piece over their session, naming the
   generation. The sender resends unacknowledged pieces, batched, until they are
   acknowledged or the recipient stops being a member, resending only the
   newest generation (reissued at 28 days old, 3.7). A receiver answers a repeat of a piece it already
   accepted from its saved record, without libsignal (3.6, "Repeated pieces"). Members compare generations over their one-to-one
   sessions when they reconnect (3.7). A receiver too far behind gets a fresh
   generation rather than a resend (3.6).
4. **Encodings.** *Proposed layouts.* Every field has a fixed size or a length
   limit, and each kind starts with its own tag. A hash covers a tag naming its
   purpose as well as the bytes.
   - **Every inner layout is `tag | creation | kind | body`** and is defined in §5a,
     which controls. Exact limits and test vectors come with the code review.
5. **Storage.** *Proposed:* the SQLCipher store of the
   [local storage proposal](local-storage-v1.md), extended with a
   sender-key store (staged commits stay as in the
   [protocol proposal](../protocol-proposal.md)). Advancing a sending key is committed together with the
   outgoing envelope, and retries resend the stored bytes. Old sending keys are
   deleted by local elapsed time, never by the sender's clock. Everything stays
   excluded from backups.
6. **Limits against a hostile member.** *Proposed:*
   - at most 127 sessions per group, following the member cap;
   - at most 8 sending-key generations kept per member, for 24 hours (3.6);
   - changes justified by the group log are never refused; the weekly change is
     limited to one per sender in any 6 days, and recovery to one per sender
     per hour, each limit separate (3.6, Codex findings 10 and, from the second
     review, 2). These bind senders. Receivers do not refuse the newest
     generation for its rate, except that a hand-over over the hourly cap is dropped; they act on at most 4 hand-overs per sender per hour,
     counted after decryption, drop the rest with no acknowledgement, and warn when a
     sender breaks its budget (fourth review, 2; twentieth review A2);
   - at most 4 new sessions accepted from one member per day, after a cheap
     membership check (3.2, Codex finding 13);
   - libsignal lets a message skip up to 25,000 chain steps
     (`MAX_FORWARD_JUMPS`), so a hostile member can make every phone do that
     work per message. Yap should drop a message more than 2,000 steps ahead of
     the last one seen from that sender, before handing it to libsignal. The
     pinned API makes this possible: `SenderKeyMessage::iteration` reads the
     step number without decrypting.
7. **Multiple devices.** ~~A planned future feature.~~ **Dropped (owner, 27
   November 2026):** one device per member, permanently. Hand-overs stay one per
   member.

Also still open: the review in 3.10, which depends on the local mesh design, and
an independent review of the whole design.

### 5a. Inner formats

*Proposed, fifteenth review A2.* Every group inner payload, the plaintext of one
libsignal message, is

```
tag (4) | creation (8, unsigned big-endian milliseconds) | kind (1) | body
```

All integers and lengths are big-endian. Every length is checked with checked
arithmetic against what remains. A receiver refuses an unknown tag, an unknown kind,
a body that is shorter or longer than its layout, and any trailing bytes. The age
rule on `creation` is in local storage §5. Where the prose elsewhere already defines
a field the body takes it from there. Every body below is now specified (the last
ones by the planner after the fifteenth review) and needs review with the rest.
Variable-length items use a 1-byte count and a 2-byte big-endian length; these
widths are part of the format, and the stated maxima bound them.

| Tag | Use | Kinds |
| --- | --- | --- |
| `YGH1` | Hand-over | 1 justified, 2 weekly, 3 recovery |
| `YGA1` | Piece acknowledgement | none (kind 0) |
| `YGM1` | Group message | 1 text, 2 attachment manifest, 3 governance event, 4 heartbeat, 5 reachability challenge, 6 reachability answer, 7 aged item, 8 group scramble command |
| `YGC1` | Catch-up | 1 step 2 set-up payload (signed bundle and log heads), 2 step 3 reply |
| `YGR1` | Resynchronisation | 1 generation exchange, 2 request, 3 reply |
| `YGT1` | Not used (the generation hint is `YGR1` kind 1) | none |
| `YGF1` | Friendship over a one-to-one group session | 1 request, 2 accept, 3 bootstrap carrier for kind 03/04 |
| `YGX1` | Temporary-group offers | 1 offer, 2 accept, 3 decline, 4 invite nearby |
| `YGJ1` | Group join over the in-person pairing link (`PAIR_DATA` `06`/`07`) | 1 join request, 2 invitation |

**`YGH1` body** (fields as defined in §5 item 4 before this section):

| Field | Bytes |
| --- | --- |
| group ID | 16 |
| recipient's member key | 32 |
| generation number | 4 |
| the hour the generation was created (sender's clock; budgets and warnings only; **not** the creation time above) | 8 |
| count of governance events answered (at most 16; none unless kind 1) | 1 |
| each event hash answered | 32 each |
| distribution ID | 16 |
| label key | 32 |
| new inbox key (3.11) | 32 |
| distribution message length | 2 |
| distribution message (at most 256) | length |

**`YGA1` body:** group ID (16), the hand-over sender's member key (32), generation
number (4). Kind 0.

**`YGM1` body:**

| Field | Bytes |
| --- | --- |
| group ID | 16 |
| sender's member key | 32 |
| message ID (random 128 bits) | 16 |
| distribution ID | 16 |
| count of log heads (at most `MAX_PARENTS`) | 1 |
| each log head | 32 each |
| payload (the rest of the plaintext, meaning set by the kind) | remainder |

For kind 3 the payload is one signed governance event in its own encoding. Kind 1 is
**exactly the `YEP1` text body of the [endpoint contract](../android-endpoint-v1.md)**
(nineteenth review A5): a 4-byte big-endian length, then 1 to 4,096 bytes of valid
UTF-8, and nothing after them. Empty text, invalid UTF-8, a length that does not match
and trailing bytes are refused. Kind 2 is the `YAM1` manifest of
[attachments](attachments-v1.md) §1. The remaining payloads
(3.10), written by the planner after the fifteenth review:
- **kind 4, heartbeat:** empty (a zero-length payload). The `YGM1` itself is the
  heartbeat; its creation time says when it was sent.
- **kind 5, reachability challenge:** a 16-byte random challenge.
- **kind 6, reachability answer:** the 16-byte challenge being answered, then the
  challenger's member key (32). An answer counts only if its challenge was sent by
  this phone within the last 30 seconds (3.10).
- **kind 7, aged item** (eighteenth review A3 (e); the carrier for the existing age
  counter of `groups/src/age.rs`, used by objection windows, GROUP_MECHANICS §3 and §6):
  item hash (32), hop count (1, at most `MAX_HOPS`, 64), then each hop: holder's member
  key (32), `held_ms` (8, unsigned big-endian), signature (64): **104 bytes per hop**.
  The maximum body is 32 + 1 + 64 × 104 = **6,689 bytes**. The signatures and the chain
  are exactly the existing `yap-groups/v1/age-hop` and `yap-groups/v1/age-chain`
  contexts in `age.rs`, unchanged (the hop's index is part of what it signs, but is not
  sent: it is its position in the list). A receiver refuses more than 64 hops, any hop
  with a bad signature, and trailing bytes. A hop's time counts only if its holder is a
  member in the receiver's own state (as `verified_age_ms` already does).
- **kind 8, group scramble command** (eighteenth review A3 (e); the carrier for
  `groups/src/scramble.rs`): command ID (16), target key (32), group ID (16),
  revocation hash (32), hop count (1, at most 64), then the hops as in kind 7 (104 bytes
  each). Its **item hash is not sent**: it is `ScrambleCommand::hash()` over the ID,
  the target, the trigger tag `2` (group revocation), the group ID and the revocation
  hash, as `scramble.rs` defines it, so the hops sign that value. The maximum body is
  96 + 1 + 64 × 104 = **6,753 bytes**. The target wipes **only after verifying the
  signed revocation in its own synced log** (a revocation by group vote, in a group with
  group scramble on), and drops the command once its verified age reaches the existing
  24 hours (`SCRAMBLE_LIFETIME_MS`); `ScrambleGuard` already refuses a repeated ID.
  **The target key** is the target's member key (owner decision, 29 November 2026). The scramble target is the member key itself, which follows from the one-device-per-person decision (the device events 8 and 9 were removed). `DeviceKey` in the code is to be removed or made a thin alias when `groups/` is changed at integration; the kind 8 wire format is unchanged (32 bytes).
- **Kind 7 is an ordinary group message** (nineteenth review A2). It is encrypted with the
  sender's **sender key** (libsignal group mode, not an inbox session), addressed to the
  **sender's group label** (§3.4), under outer kind `0x01` with the normal group associated
  data (`Header::binding()`), in a **class 2** envelope (local mesh v3.1 §1.1). It is a
  single message in its own envelope, **never inside a `YGB1` batch**: its longest body
  is over the 4,096-byte batch piece limit, and with the `YGM1` header (94 + 32H bytes, at
  most 606) and libsignal's overhead it still fits inside one envelope. It reaches every
  member like a text. **A member that holds or forwards an aged item adds its own hop
  and re-sends it as a new kind 7 under its own sender key**; the original sender's
  signed hops are unchanged. (An earlier draft called this a "class 1" single piece
  "like kind 3": that was wrong. Kind 3, a governance event, is also an ordinary group
  message, §3.5, so it is class 2 under the group label too. Class 1 single pieces
  are for one recipient, such as acknowledgements and `YGR1`, and use a piece label and a
  recipient session.)
- **Kind 8 is an ordinary group message too** (owner decision, 28 November 2026; nineteenth
  review A2): sender key, the sender's group label, outer kind `0x01`, **class 2**, the
  normal group associated data, a single piece and never batched, exactly as kind 7. It
  is sent **straight after the signed revocation (kind 3) and before the new generation is
  handed over**, under the generation in use before the removal (§3.6, "Group scramble:
  send before the key change"), so the removed phone can decrypt it under the earlier
  generation it still holds and receivers keep. Forwarders add hops as for kind 7, also
  under that earlier generation.
- **Not carried in v3.1:** the **owner-triggered password command** (`Trigger::Owner`)
  is out of scope and is never sent. **Group wiping** on a revocation is derived locally
  from the signed revocation event in the member's own log; only the command above
  and its age chain cross the wire.

**`YGC1`:** (the bundle's purpose is 2: see the purpose byte rule in §3.2.) Kind 1 body is R's current signed bundle (a `YGK1` record, length 2, then
1,784 bytes) followed by its log heads (count 1, at most `MAX_PARENTS`, then 32 each),
and **nothing else**, as
the permitted first payload (3.11). Kind 2, S's reply in step 3, has the same
layout: S's current signed bundle and S's log heads, and nothing else. What is
missing is then exchanged with `YGR1` and `YGH1` over the new session.

**`YGR1`** (3.7). Group ID (16) and the sender's member key (32) come first in
every kind, then:
- **kind 1, generation exchange:** the sender's current sending generation (4),
  then its log heads (count 1, then 32 each, at most `MAX_PARENTS`);
- **kind 2, request:** a 1-byte subject. Subject 1 is a missing hand-over: the
  generation wanted (4) of the member it is sent to. Subject 2 is missing log events:
  count (1, at most 16) and each event hash (32), including the parents of an event
  that waits in the log (local storage §5);
- **kind 3, reply with log events:** count (1, at most 16), then each signed event
  as length (2) and its bytes (at most 8,192, the existing event cap). A missing
  hand-over is answered by sending the pending `YGH1` itself, not by a `YGR1`.

`YGR1` replies are always sent as **single pieces** (a class 1 envelope of their
own, as for any single piece), never inside a batch, so the 4,096-byte batch piece
limit does not apply; a reply that would not fit one envelope is split into several
replies. A signed event carried in a `YGR1` or `YGM1` keeps its own validity rules.

**`YGT1`** is **not used**. The "generation hint" is `YGR1` kind 1, and there is no
separate state hint payload; the completion table in local storage §5 maps hints
to `YGR1` kind 1.

**`YGF1`:** kind 1 and 2 carry the signed request and the signed accept exactly as
[encrypted pairing](encrypted-pairing.md) §5 lays them out (version, IDs, identity
keys, name, week, times, secret, optional `YGK1` bundle, signature); kind 3 carries the
exact kind 03 or kind 04 bootstrap bytes, whose authenticated plaintext begins with
the 23-byte route binding there.

**`YGX1`** (3.10), sent over the original group's one-to-one sessions. Every kind
starts with the temporary group ID (16) and the original group ID (16), then:
- **kind 1, offer:** the offering phone's log heads of the original group (count 1,
  then 32 each), the settings (length 2, then the settings encoding, at most 1,024),
  and an offer ID (16, random);
- **kind 2, accept:** the offer ID it answers (16), then the signed `AcceptOffer`
  event (length 2, then its bytes, at most 8,192), which names the temporary group,
  the original group, the accepter's admitting event, the settings and the offer
  (3.10, "Binding consent"), **then the acceptor's own signed `JoinRequest`** (length 2,
  at most 8,192; twentieth review A4), whose bundle and fallback must equal the
  `AcceptOffer`'s. **Each acceptor sends both**, because either may end up as the
  `second` founder. The offering phone, which collects acceptances (3.10), passes each
  complete kind 2 it holds to the acceptor with the smaller member key, who authors
  `Genesis` and takes the other founder's `AcceptOffer` and `JoinRequest` from it. The
  largest kind 2 plaintext is 13 (tag, creation, kind) + 32 (two group IDs) + 16 +
  2 + 2,534 (an `AcceptOffer` event with 16 parents) + 2 + 1,930 (an extended
  `JoinRequest`) = **4,529 bytes**: it fits one envelope easily but is **over the 4,096-byte
  batch piece limit**, so it is always sent as a **single piece**, never inside a batch;
- **kind 3, decline:** the offer ID (16). Declining is optional and changes nothing
  but the offering phone's count;
- **kind 4, invite nearby:** the signed `InviteNearby` event (length 2, then at most
  8,192), after which the invited person answers with kind 2.

**`YGJ1`** (twentieth review A4; carriage and completion revised by the twenty-second
review A1 and A2, planner decisions) is carried **over the in-person Noise link** as
`PAIR_DATA` types `06` (kind 2) and `07` (kind 1) of [encrypted pairing](encrypted-pairing.md)
§3, **not as a group piece**: each is `06` or `07`, a 2-byte length covering the whole
serialised libsignal message (type byte `2` or `3`, then library bytes, as the endpoint
contract), whose decrypted plaintext is the `YGJ1` bytes with the common prefix **directly:
no content-type byte on this route and no outer wrapper** (twenty-third review A1). The
content-type byte described under "Small attachment pieces" below belongs to the outer
wrapper only. Either phone with a saved, still-pending join may resume it inside the
deadline, **also before the first `06` has bound the joiner**; the same-group check and the
refusal of a changed group apply only after binding (encrypted pairing §3, twenty-fourth
review A1). The sponsor publishing is the sponsor-side completion; there is no join-request
reply, and publication is not admission. They are allowed
only after the bootstrap (`04`/`05`) has completed in the same attempt, under the same
10-minute attempt deadline, on resumed links too; either identity-order role may be the
inviter (the role comes from who showed the group QR); a `07` before `06`, or group
content while unbound, aborts the attempt.

**Kind 2, invitation** (inviter to joiner, `06`): the group ID (16), nothing else (29
bytes with the common prefix). The inviter records at QR time that the attempt is for that
group; **the joiner records the binding when it arrives**, and a **second kind 2 with a
different group ID in the same attempt is refused**. The binding is saved in the pairing
attempt record with the session changes (encrypted pairing §3), so a restart keeps it.
The inviter resends kind 2 until kind 1 arrives, each resend a **new** libsignal message
with a new creation time and the same group ID, within the attempt's 10-minute deadline.
After that the attempt fails on the link (internally); the joiner's join screen closes after "Request sent" and the group shows in the chat list as **"Waiting to be let in"** until it arrives by the ordinary route, when it becomes the normal group chat automatically (the only success signal); the user can remove the waiting entry, and trying again means scanning a new QR (owner-approved, 29 November 2026). The same applies
to an ordinary group's second founder, with the first founder sending kind 2.

**Kind 1, join request** (joiner to inviter, `07`): the group ID (16), which **must equal
the bound group**, then the joiner's signed `JoinRequest` (length 2, at most 8,192). The
inviter (the sponsor, or the first founder for an ordinary group's second founder)
refuses it if the request's group ID differs from the outer one, its signature is invalid,
its **candidate key does not equal the paired peer's identity** (member key = identity
without the leading `0x05`), or there are trailing bytes. Largest plaintext: 13 (tag,
creation, kind) + 16 + 2 + 1,930 (an extended `JoinRequest`) = **1,961 bytes**, and 8,223
at the stated 8,192-byte bound on the request: far inside one Noise message (65,535).
Vectors in B13.

**Durable completion of kind 1, scoped to the attempt** (twenty-second review A2).
Accepting a valid kind 1 **atomically saves the verified request's exact bytes** in a
durable record keyed by **(group ID, candidate member key, attempt ID)**, together with the
libsignal session advance. The attempt ID is the pairing attempt's own identifier (the QR's
attempt nonce). Within one attempt: an exact ciphertext duplicate is libsignal's duplicate;
a **fresh encryption of the same verified request is accepted with no new effect**; a
**different request is refused**. These comparisons of repeated request bytes apply
**while the request is pending** (the saved bytes exist); once the job publishes or is
cancelled the bytes are deleted, and **the terminal outcome in the completion evidence
governs any late copy** (twenty-third review B1). A late copy meets the completion-evidence check before the comparison with the saved request (owner-approved, 29 November 2026). The libsignal session step is committed for every message that decrypts, including one that is then refused (owner-approved, 29 November 2026). Every period here is end-exclusive: the attempt is alive while `now < start + 10 minutes`, and the evidence while `now < deadline + 24 hours` (owner-approved, 29 November 2026). A **new paired attempt is a new key**, so fresh material
is accepted: **rejoining (§3.8) works unchanged**, with a fresh fallback inbox. The
follow-on operation (publishing the `Propose`, or embedding the request in `Genesis` as
`second`) is an ordinary work record that resumes after a restart from the saved bytes and
**must publish before the attempt deadline**. **It publishes only a governance-valid event**
(twenty-third review B2): if the sponsor was removed, or otherwise lacks authority, before the
follow-on runs, the job is cancelled; the `Log::insert` returning a hash is not enough, because
it can store a governance-invalid event with an invalid flag. The authority and the
deadline are checked again inside the same transaction as the publish, cancel and evidence
write. **Owner-approved, 29 November 2026:** the job kind is derived from the log (no `Genesis` yet means a `Genesis` job, otherwise a `Propose`); a `Genesis` job takes its settings from the group-creation request (storage §4 `group_create`), not from the saved join request; and a stored `Propose` that is not governance-valid is cancelled with no retry. **If the attempt is cancelled or expires
first, the saved job is cancelled and never published later**, and the joiner's screen stays as above: it closed after "Request sent" and the chat-list entry **"Waiting to be let in"** remains until the group arrives or the user removes it (owner-approved, 29 November 2026). The saved request bytes are **deleted when the job publishes or is
cancelled**. Small completion evidence (group, candidate, attempt ID, outcome) is kept for
**24 hours after the attempt deadline**, so a late copy is refused. This is an **explicit
exception to the general 32-day completion retention** in local storage §5, and the record
is independent of carrier rows and of pairing-link cleanup. A bad signature or group
mismatch is terminal: nothing is saved and no reply is sent. Storage below the floor is
retryable: the message is dropped before libsignal runs and the joiner resends a new one
within the deadline (local storage §5).

**The age rule and signed events.** The 32-day rule in local storage §5 applies to
the creation time of the carrying `YGM1` or `YGR1`, **not to the signed log events
inside it**: old events delivered by a resynchronisation or a join log are not
refused for their age.

**Small attachment pieces, inside the outer wrapper.** The first plaintext byte after
the outer layer is a **content type**: `0x01` is a libsignal message (everything
above) and `0x02` is an attachment piece: attachment ID (16), offset (4), total
encrypted size (4), then the piece's bytes. An attachment piece has **no libsignal
layer**: the outer layer protects it in transit and the manifest hash authenticates
it ([attachments](attachments-v1.md) §1). Any other content type is refused.
**Where `0x02` is allowed:** only under a contact's outer key (outer kind `0x03`) or a
group label's outer key (kind `0x01`). It is **refused inside a `YGB1` batch and under
an inbox key** (outer kind `0x02`).

**Log event extensions in `groups/`** (encoding only; the `groups/` code is not
changed here). The existing encoding in `groups/src/event.rs` uses a 1-byte `Body`
discriminant, big-endian integers, fixed-width fields and a 2-byte length for
variable data (`Writer::var`); a member key is 32 bytes, a group ID 16, a hash 32. The
highest discriminant in use is 17 (`ElectSuperAdmin`); 8 and 9 belonged to removed
device events and are **not reused**. The new events take the next numbers:

- **`JoinRequest`** (embedded in `Genesis` 1, `Propose` 2, `AdminAdd` 11): after the
  existing group (16), candidate (32) and signature (64) it gains, in this order,
  `catch_up_bundle` (length 2, then one `YGK1` record of purpose 1, 1,784 bytes) and
  `fallback_inbox_key` (32). The request signature covers these two fields as well.
- **`18` `ReplaceBundle`** (the monthly bundle replacement): `bundle` (length 2, then
  one `YGK1` record of purpose 2, 1,784 bytes) and `current_inbox_key` (32).
- **`19` `AcceptOffer`:** temporary group ID (16), original group ID (16), the
  accepter's admitting event hash in the original group (32), the settings
  (`Settings` encoding, 9 bytes today), the offer ID (16), then (eighteenth review A4)
  `catch_up_bundle` (length 2, then one **fresh** `YGK1` record of purpose 1, 1,784
  bytes) and `fallback_inbox_key` (32, **fresh**). Both are inside the signed event, so
  the accepter's signature covers them. Neither may be a value used in the original
  group or in any earlier temporary group.
- **`Genesis`, for ordinary and temporary groups** (`1`; eighteenth and nineteenth review
  A4). **Every founder's fresh material and consent sits inside signed events of the
  founding log.** Body, in order, after the discriminant:
  1. `settings` (9);
     **Owner decision, 29 November 2026:** when the temporary-origin byte (item 4) is `0`, the `settings` must have rejection review **off**; a `Genesis` with it on is refused as not governance-valid. An ordinary group becomes a collective only later, by the existing switch. A temporary group (byte `1`) still starts as a collective, as already decided.
  2. `second`: the **second founder's** `JoinRequest`, with its two extension fields
     (group 16, candidate 32, signature 64, `catch_up_bundle` length 2 and `YGK1` 1,784,
     `fallback_inbox_key` 32: 1,930 bytes). Its signature is the second founder's own
     consent and carries their fresh bundle and fallback;
  3. the **Genesis author's own material**: `catch_up_bundle` (length 2, one `YGK1` of
     purpose 1, 1,784 bytes) and `fallback_inbox_key` (32). They are under the Genesis
     signature, so the author's publication and consent are the signed event itself;
  4. a **temporary-origin byte**: `0` for an ordinary group (nothing follows), `1` for a
     temporary one, and then: the original group ID (16), the **offer ID** (16), the
     offering phone's log heads of the original group (count 1, then 32 each, 1 to
     `MAX_PARENTS`, 16), and the **second founder's signed `AcceptOffer`** as the
     complete event (length 2, then its bytes: its 114-byte envelope plus up to 16
     parents, and the body in this section).
  **Who is who.** For a temporary group the two founders are the first two acceptors;
  **the one with the smaller member key authors `Genesis`** (the same fixed rule §3.10 uses
  for the phone that does the paperwork), and the other is `second`. An ordinary
  group's creator authors it and the person they pair with is `second`.
  **Checks when `Genesis` is validated:** the usual signature and size rules; for a
  temporary group also: the heads count is 1 to 16; the original group ID is not its own
  group; the embedded `AcceptOffer` is authored by `second.candidate`, has a valid
  signature, and carries the **same** bundle and fallback as `second`'s `JoinRequest`; the
  `JoinRequest`'s group is the temporary group; and (twentieth review A3) **everything the
  embedded `AcceptOffer` names is compared with `Genesis`, and any mismatch refuses
  `Genesis`**: its **Settings** must equal `Genesis`'s `settings`, its original group must
  equal `Genesis`'s, its **offer ID** must equal `Genesis`'s, its temporary group ID must
  equal the group of `Genesis`, and its **admission event hash** must equal the event that
  admitted `second.candidate` into the original group as derived at the offered heads,
  **and** equal the one derived in the checking phone's own current state of the original
  group, so a founder who left and rejoined between the two states is refused. The
  **author** has no `AcceptOffer` (the Genesis signature is the author's consent), so the
  same continuity check applies to the author: the admitting event derived at the offered
  heads must equal the one in the checker's own state, and the author must be active at
  both (finding 14). A `Genesis` with byte `0`
  has nothing after it. The second founder's material is therefore present twice in a
  temporary `Genesis` (planner decision: the `JoinRequest` shape is not changed).
  **Largest temporary `Genesis`** (against the 8,192-byte signed-event limit,
  `MAX_EVENT_BYTES`): envelope 114 (version 1, group 16, author 32, parent count 1, no
  parents, signature 64) + discriminant 1 + settings 9 + `second` 1,930 + author bundle
  and fallback 1,786 + 32 + origin byte 1 + original group 16 + offer ID 16 + heads 1 +
  512 + embedded `AcceptOffer` (length 2 + envelope 114 + 512 for 16 parents +
  discriminant 1 + body 1,907 = 2,536) = **6,954 bytes**, which leaves 1,238 bytes
  inside the limit. (With no parents on the embedded event the total is 6,442.)
- **Settings gain a flag** (eighteenth review A4): *temporary groups enabled*, **bit 4
  (`0b10000`) of the existing flags byte**. The nine-byte encoding (objection window in
  minutes, 8, then the flags byte) does not grow: bits 0 to 3 are today's four flags, so
  decoding now refuses unknown bits above bit 4 rather than above bit 3.
- **No version marker.** These changes alter signed bytes, and the update is a fresh
  start with no migration (local storage §9), so no old event is read under a new
  grammar and there is no marker or old-format decoder. This is stated, not an oversight.
- **`20` `InviteNearby`:** temporary group ID (16), original group ID (16), the invited
  person's member key (32) and the offer ID (16).

## 6. Tests required before release

- A non-member relay holds every envelope and decrypts none.
- After a removal, the removed member cannot decrypt anything sent with the new
  keys, including governance events.
- A newcomer cannot decrypt messages sent before their admission.
- A split where each side removes someone: on reconnecting, every phone ends
  with keys that exclude both removed people, after one change per phone.
- Duplicate, reordered, tampered and replayed messages, and messages carrying a
  sender header that does not match how they were received.
- A message from a removed member arriving after the removal is dropped
  (choice 2).
- A replayed first hand-over is refused after a restart (the base-key record
  survives).
- A removal in a group of 128 with open sessions produces envelopes that are
  each under the envelope limit; the total is measured against the relay limits.
- A newcomer who receives the full governance log reaches the same state as
  existing members, including after splits.
- A message skipping more than 2,000 chain steps is dropped before decryption.
- After the Codex review:
  - the outer layer hides every libsignal header from a relay (once reviewed);
  - five removals in an hour all take effect, merged into one change each;
  - a receiver held more than 2,000 steps behind recovers through a fresh
    generation, against the pinned library;
  - a member who missed a hand-over, and its label key, catches up through the
    one-to-one check on reconnecting;
  - batches stay under the size limits for new, unacknowledged, open and
    ratcheting sessions, and a relay never splits one;
  - after an erased generation, a truncating checkpoint runs within 60 seconds (retried
    every minute while readers block it), and until it succeeds the text's warning about the
    working file holds (eighteenth review A8);
  - a phone that knows of a removal refuses that person's `AcceptOffer`, even
    with old heads;
  - an old message delivered late does not make its author count as in reach;
  - a paperwork phone that stays silent is replaced after 2 minutes, and an
    accepted formation is never displaced.
- After the second Codex review:
  - outer-layer test vectors, including both directions of a pair and a piece
    moved to a new batch;
  - more than two recoveries in one day, alongside a weekly change, with
    requests from different receivers at different times;
  - reordered hand-overs, mismatched acknowledgements, and one governance event
    named twice;
  - a paperwork phone that sends its offer and then disappears, at each of the
    three steps.
- After the third Codex review:
  - an envelope delivered 3 and 23 hours after it was made, and one made just
    before an hour boundary by a phone whose clock runs ahead;
  - a delayed hand-over piece moved into a new batch, and one re-wrapped after
    20 hours;
  - more than two recoveries in one day accepted by receivers under the same
    rules senders follow.
- After the fourth Codex review:
  - a lost acknowledgement, then a re-sent, a re-wrapped (after 20 hours) and
    a re-batched copy, each answered from the saved record without libsignal;
  - the same after the receiver restarts between accepting and acknowledging;
  - a tampered retry, and a `DuplicatedMessage` with no saved record, both
    dropped;
  - two recovery generations made an hour apart and delivered together, in
    both orders, and two weekly ones a week apart delivered together: the
    newest is installed either way;
  - a restart straight after the fourth hand-over of an hour, and a fifth hand-over over
    the cap dropped with no acknowledgement while an acknowledgement and a
    resynchronisation request from the same sender in that hour are still handled;
  - an old generation arriving just before the newest.
- Old keys are deleted after the envelope lifetime. **Accepted limit, shown by a
  test:** restoring an older copy of the whole store brings erased keys back, and the
  test restores one and records exactly what can be opened again, so the limit is
  documented rather than assumed away (sixth review finding 9; the restored-store
  limit in local storage §8).
- Hand-over counts and sizes measured in 5-, 30- and 128-member groups.

## 7. Order of work, once approved

*Subordinate to the gates:* these steps do not start until the gates they depend on pass (local mesh v3.1, "Gates before integration").

1. Record the answers to section 2 in GROUP_MECHANICS.md.
2. Settle the open points in section 5, with review.
3. Add bundle publication, sending the full governance log to newcomers, and
   the new events to `groups/`,
   with tests.
4. Build the encryption layer in a separate crate on the sender-key functions,
   with the tests in section 6 run on simulated phones.
5. Measure the costs in 3.9.
6. Connect it to the mesh envelope and the Android app.


## Owner-approved answers to the gate 3 and gate 6 questions (29 November 2026)

The build agents' open questions were answered by the owner on 29 November 2026. Each item below is owner-approved, 29 November 2026 unless it says otherwise.

- **Ordinary groups and collectives** (gate 6 C Q1). An ordinary group cannot start as a collective; the rule is already in the text. It is enforced in the create-group flow, and `groups/` needs the check added at integration.
- **`DeviceKey` equals the member key** (gate 6 C Q6). Decided (owner decision, 29 November 2026): the scramble target is the member key; see §5a.
- **Handled command IDs after a restart** (gate 6 C Q3). Store handled command IDs for 24 hours together with the wipe (see storage schema §2.10).
- **Time while a phone is stopped** (gate 6 C Q4). A parked command's age counts only as far as the stored working time moves; the age rule says so.
- **Command before its evidence** (gate 6 C Q5). The carrier store keeps the command until it expires, and the guard is asked again whenever the log changes.

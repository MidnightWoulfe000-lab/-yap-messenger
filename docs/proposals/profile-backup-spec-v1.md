# Specification: profile backup, restore and moving to a new phone (version 1)

**Status: draft specification for owner decisions and outside review. Not implemented. No
security audit.** Written on 3 December 2026 by Claude, an AI model, for the planner session (not
an independent reviewer). Per `AGENTS.md` and [SECURITY.md](../SECURITY.md),
nothing here may be built until the open questions in section 16 are answered and the text
has been reviewed. No code, byte format or group rule in this document is fixed until then.

**Version 1.1 (7 December 2026).** This revision answers the outside review of 7 December,
[2026-12-03-profile-backup-v1-review.md](../audit/2026-12-03-profile-backup-v1-review.md)
(verdict "not ready", blockers A1 to A12), as set out in
[2026-12-07-profile-backup-v1-response.md](../audit/2026-12-07-profile-backup-v1-response.md).
Sections marked "Changed in v1.1" are Claude's own proposals and **need a second review**.
Five points are real choices for the owner and are left open as Q15 to Q19 in section 16:
nothing built may depend on them until they are answered. Nothing here has been built, tested
on a phone, audited or shown to be secure. Owner decisions of 7 December: Easy stays in
scope; one outside review has been done; friends are added only in person; messages,
attachments and ratchet state are not backed up in version 1; there is no iPhone version.

**Version 1.2 (7 December 2026).** This revision answers the outside check of 7 December,
[2026-12-07-profile-backup-v1.1-check.md](../audit/2026-12-07-profile-backup-v1.1-check.md)
(verdict "not ready"; A5, A7, A9 and A11 still blockers), as set out in the "Second response (v1.2)" section of the
[response](../audit/2026-12-07-profile-backup-v1-response.md). Text marked "Changed in v1.2 (7 December 2026,
answering check A#)" is Claude's own proposal and **needs a third review**: late kind 2 replies (sections 9.2 and 9.4),
membership terms and the `YGH2` binding to the selected return (section 10.2), and the new phone's proof to the old phone
(section 12.3). The owner also asked that a move can start with an NFC tap (section 12.4); it adds no new
cryptography. Q15 to Q19 were answered by the owner (option 1 each). No new open question is added. Nothing here has been built, tested on a phone,
audited or shown to be secure.

**Version 1.3 (7 December 2026).** This revision answers the outside check of 7 December,
[2026-12-07-profile-backup-v1.2-check.md](../audit/2026-12-07-profile-backup-v1.2-check.md)
(verdict "not ready"; A5, A7 and A11 resolved; A9 and the NFC addition still blockers), as set out in the "Third
response (v1.3)" section of the [response](../audit/2026-12-07-profile-backup-v1-response.md). Text marked "Changed in v1.3
(7 December 2026, answering check A9 / NFC)" is Claude's own proposal and **needs a fourth review**: every
return-related record is keyed by the return hash as well as the epoch and generation (section 10.2), and the
phone-to-phone check no longer uses a secret at all: each phone's code carries a public binding to its own Noise
handshake hash, and each phone checks the other's, so recording both exchanges gives an interposer nothing
(sections 12.2 to 12.4). The second exchange of v1.2 becomes two, so a move has three taps or scans instead of two.
No new cryptography is added, and no new open question. Nothing here has been built, tested on a phone, audited or
shown to be secure.

**Version 1.4 (8 December 2026).** This revision answers three gaps the stage 3 build (groups, section 10) stopped on,
after the v1.3 check (7 December 2026, "ready to build") had passed the text. The owner approved fixing the specification
on 8 December 2026 and preferred the fix for the first gap. It is set out in the "Fourth response (v1.4)" section of the
[response](../audit/2026-12-07-profile-backup-v1-response.md). Text marked "Changed in v1.4 (8 December 2026)" is Claude's
own proposal and **needs a fifth review**: (1) the rejoin record also carries the returning member's own **fallback inbox
key**, so the answer to the first catch-up payload can reach a restored phone (sections 3.3, 3.4 and 10.3.1); (2) a restored
phone's first payload carries **zero log heads**, and the member answers with the full log (section 10.3.2); (3) the
`MemberReturn` reaches every member, in person or by backup, by existing mechanisms only (sections 10.3.3 and 10.5); and
the exact byte layout of `YGH2` is settled (section 10.2). No new cryptography, no new key kind and no new owner question
is added. One reading of group encryption section 3.11 (which inbox a catch-up **answer** is sent to) is flagged for the
reviewer in section 10.3.1. The stage 2 `YBK1` group record gains one 32-byte field, so the stage 2 code and vectors change
(section 17). Nothing here has been built, tested on a phone, audited or shown to be secure.

**Version 1.5 (8 December 2026).** This revision answers the outside check of 8 December 2026,
[2026-12-08-profile-backup-v1.4-check.md](../audit/2026-12-08-profile-backup-v1.4-check.md) (verdict "not ready"; blockers A1
and A2, and build-stage items B1 to B6), as set out in the "Fifth response (v1.5)" section of the
[response](../audit/2026-12-07-profile-backup-v1-response.md). Text marked "Changed in v1.5 (8 December 2026)" is Claude's own
proposal and **needs a sixth review** ([request](../audit/2026-12-08-profile-backup-v1.5-review-request.md)): (1) **A1, the
owner's decision of 8 December 2026:** the restored phone keeps listening on its old fallback inbox **until every active
member has shown that it has applied the return**, or has left or been removed, with no time limit, replacing the fixed
seven days of v1.4 (new section 10.3.4, with sections 10.3.1, 10.3.3 and 10.5 brought into line); (2) **A2:** the exposure
statement of the old fallback key is corrected to say what an observed piece does and does not show (section 10.3.1 and
section 13); (3) the build-stage items: the catch-up answer goes **only** to the fallback inbox, recorded as a clarification
of group encryption 3.11 (B1); the saved key is compared with the state at the saved heads (B2); the negative controls
exercise routing (B3); the zero-head test is narrowed to the first payload (B4); tests for founders, admitted members, members
who returned before, both in-person orders and an opted-out group (B5); and the stage 2 format changes come first with
executable vectors, with the residual zero-hash wording around `YGH2` removed (B6). No new cryptography and no new key kind
is added. One point needs the checker's eye: the evidence that a member has applied a return is the **list of governance
events answered** in the hand-over it sends when it rotates (a field that already exists), because `YGH2`'s own return-hash
field names the sender's own return (section 10.3.4). Nothing here has been built, tested on a phone, audited or shown to be
secure.

**Version 1.6 (8 December 2026).** This revision answers the outside check of 8 December 2026,
[2026-12-08-profile-backup-v1.5-check.md](../audit/2026-12-08-profile-backup-v1.5-check.md) (verdict "not ready"; blocker A1, build
items B1 to B6, and recommended answers to V1.5-Q1 to Q5), as set out in the "Sixth response (v1.6)" section of the
[response](../audit/2026-12-07-profile-backup-v1-response.md). Text marked "Changed in v1.6 (8 December 2026)" is Claude's own
proposal and **needs a seventh review** ([request](../audit/2026-12-08-profile-backup-v1.6-review-request.md)): (1) **A1:** while a
group is `returning`, the phone explicitly **accepts the authenticated full-log replies** that step 8 needs, on the sessions it
opened to the saved rendezvous members, with the existing log validation, saved-head binding and membership checks, because v1.5's
"answers only" rule blocked the very log the phone needs to stop being `returning` (section 10.3.4); (2) the build obligations B1
to B6, written into the text and into section 14: retirement is **recomputed from the current resolved log**, the per-key test is
worded the same everywhere and a showing is recorded atomically, the **answered list is stored with the generation** and the 16-reason
cap has a stated conservative outcome, fallback routing is kept for every pre-application path, R1's key is installed in the
stale-backup case, and the positive routing test carries data only by emitted envelopes (sections 10.2, 10.3.1, 10.3.4 and 14); (3)
section 16 records the answers to V1.5-Q1 to Q5, one of which (a prompt for a fresh backup after a return) is a product item for
stage 4. No new cryptography, no new key kind, no new wire field and no new owner question is added, and nothing is added to the
first payload. Nothing here has been built, tested on a phone, audited or shown to be secure.

**Audience:** the project owner, who decides section 16, and reviewers and coding agents,
who check the design.

**Reads with:** the plan, [profile-backup-v1.md](profile-backup-v1.md) (the owner's
decisions of 3 December 2026), [SECURITY.md](../SECURITY.md),
[ARCHITECTURE.md](../ARCHITECTURE.md), [GROUP_MECHANICS.md](../GROUP_MECHANICS.md), the
[endpoint contract](../android-endpoint-v1.md), the
[security audit](../audit/2026-11-25-security-audit.md) (finding 4, snapshot rollback),
[group encryption](group-encryption-v1.md), [encrypted pairing](encrypted-pairing.md) and
[rotating address labels](rotating-address-labels.md).

## How to read the labels

- **Decided:** the owner decided it (plan, 3 December 2026).
- **Planner's reading:** the planner's interpretation of an owner "yes". It needs the
  owner's confirmation.
- **Proposed:** this specification's choice. It follows from the decisions and the existing
  documents, but nobody has agreed it.
- **Open:** a judgement call. It is listed in section 16 and is **not** decided here.

## 1. The short version

- A backup is one small file made on the phone and sealed before it leaves. It holds the
  person's **long-term identity key**, profile, friends (with their names and verified
  marks), a short **rejoin record** for each group, and small chat settings. It never holds
  messages, ratchet state, session state or sender keys.
- **Easy** hands the file to Android's own client-side-encrypted backup, which is locked by
  the old phone's screen lock. **Strict** and **a place you choose** seal the file with a
  Yap-made **recovery code** (64 characters) using HKDF-SHA256 and XChaCha20-Poly1305, both
  already used in this project.
- On a new phone, Yap restores into an **empty** store, makes **all-new** keys, sessions and
  sender keys, and then tells each friend and each group that the person is now on a new
  phone. Each notice is signed by the restored identity key, carries a **device epoch**
  that only ever goes up, and carries a fresh pre-key bundle. Friends and members start new
  sessions from that bundle. Every chat starts fresh. Nothing is replayed.
- The old phone stops working **as far as honest software goes**. Friends and groups stop
  sending to it, and it locks itself when it hears of the new epoch. A hostile old phone
  that still holds the identity key cannot be stopped (section 11). The person who loses a
  phone to an attacker should leave their groups and start a new identity, as before.
- **Phone to phone** moves the same contents over a direct local connection, with a Noise
  handshake keyed by a one-time key in the new phone's QR code (or an NFC tap carrying the same text) and a
  confirmation step that checks it is the right phone: each phone shows a code holding a public value computed
  from its own end of the encrypted connection, the other phone reads it and checks it, and the old phone
  releases nothing until it has read the new phone's (Q18 option 1; v1's six-digit code is withdrawn; changed in v1.3). It
  does not touch the protected mesh code.

## 2. Rules that hold everywhere

These restate the plan's rules, with the changes this specification needs.

1. **Sealed on the phone before it leaves** (Decided). Easy relies on the platform for the
   sealing, and section 5.1 says exactly what Yap adds. A readable copy never rests on the
   phone between backups (section 6.2).
2. **No ratchet, session or sender-key state, ever** (Decided). The body in section 3 is
   built from a short list of fields. Anything not on the list is not written, and the
   reader refuses any field it does not know. One exception is a **proposed** one, the
   **pair secret** of each friend (section 3.2), which is addressing material and not a
   message key. It is **Open question Q1** and the plan's wording ("no ratchet or session
   state") can be read to forbid it, so it is flagged here and not assumed.
3. **No message key may ever repeat** (Decided, and section 9.5 states how this is met).
   **Changed in v1.1 (7 December 2026, answering review B5).** This holds for restores made by this feature: a restored phone draws
   fresh random keys. It does **not** cover a receiver whose own store is rolled back (audit
   finding 4), which this feature neither solves nor worsens. Random 24-byte nonces and keys give a
   negligible chance of a repeat, not an impossibility.
4. **The engine's own store stays out of the system backup** (Decided). `endpoint-v1.bin`,
   the SQLCipher database and the local carrying stores stay in `noBackupFilesDir`. The backup file
   is built separately, from a read-only copy of the state.
5. **Honest wording** (Decided). The app says what Yap did ("Handed to Android at 14:02"),
   never "your backup is safe", and never "deleted everywhere".
6. **One device per identity** (owner, 27 November 2026) **is kept.** A restore *moves* the
   identity, it does not add a device. The old phone is cut off (section 11). The lines in
   SECURITY.md and ARCHITECTURE.md that say a lost phone "starts a new identity" and that
   identities "are not recoverable" would be wrong once this is built. They are listed in
   section 15 and are **not edited** by this document.
7. **Cryptography that already exists is reused, and nothing is improvised.** Section 5.4
   lists exactly what is new.
8. **Friends are added only in person** (owner, 7 December 2026). A restore must never enable
   adding someone remotely. Section 7.1 states the rules.
9. **Easy stays in scope** (owner, 7 December 2026). Sections 5.1, 6.2 and 7 say what that
   costs in plaintext lifetime. The owner decides Q16.

## 3. What a backup contains, and its exact bytes

### 3.1 Contents (version 1)

| Part | What is written | What is not |
| --- | --- | --- |
| Identity | The libsignal identity key pair: 33-byte public key and 32-byte private key. | Registration ID, signed pre-keys, Kyber pre-keys, one-time pre-keys, every session record. They are made again on restore. |
| Profile | Display name (at most 64 bytes of UTF-8) and profile photo (at most 262,144 bytes). | Attachments. |
| Privacy | The "Hide my real name in groups" switch. | |
| Friends | For each friend that is a real contact (not a hidden group-join record): their identity key, the name this person gave them, whether this person verified them, when paired, and (Q1) the pair secret with its week. | The libsignal session, hints, outgoing ciphertext, receipts, accepted-message records, history, attachments. |
| Groups | For each group the person is an active member of **and that has not opted out**: a **rejoin record** (section 3.3): group ID, the current name and description, this person's own name in the group, this person's own **fallback inbox key** for the group (v1.4), up to 16 known log heads and up to 8 **rendezvous members**. | The governance log, this person's own sender keys, **current** inbox keys and label keys (the rendezvous members' fallback inbox keys, and this person's own fallback inbox key, in section 3.3 **are** kept), group photos, "waiting to be let in" entries, temporary groups. |
| Small settings | Pins (at most 3), archived chats, mutes (with end time), chat tabs. They name chats by contact ID or group ID. | Drafts, unread marks (they hold message text or state), anything about messages. |
| Epoch | The identity's **device epoch** at the time of the backup (section 8). | |

Not included, and the screens say so: messages, attachments, voice notes, drafts, the old
internet-relay credentials and routes (obsolete: that service was removed on 7 December 2026,
and any route is made fresh on restore), app-lock settings, Arti or other device-local service
state, and anything from the mesh or the local carrying stores.

**Why a rejoin record and not the group log** (Proposed). The full log would list every
member of every group in the backup. The plan's own reason for sealing a backup is that a
readable group list could expose everyone in a protest group. A rejoin record names at
most 8 members. It also stays small: about 16 KB for a group, against up to several
megabytes for a large group's log. The cost is that a restored phone cannot check the group's
state until members answer (section 10). The alternative (the whole log) is **Open question
Q9**.

### 3.2 The body: `YBK1`

All integers are big-endian. Strings are UTF-8 and are checked. There are no optional
fields: every field is always present, and counts say how many records follow. The reader
refuses (writes nothing, changes nothing) on any rule in section 3.4.

| Field | Bytes | Rule |
| --- | --- | --- |
| tag `YBK1` | 4 | exact |
| format version | 1 | `1`. Any other value is refused ("update Yap"). |
| flags | 1 | `0` (friend records carry pair secrets) or `1` (they do not, section 3.2.1). Any other value is refused. |
| created (ms since Unix epoch) | 8 | at most the reader's time plus 2 days (otherwise "Check your clock") |
| backup counter | 8 | rises by one at every backup written; used only to choose the newest file |
| device epoch | 8 | section 8 |
| backup ID | 16 | random per backup |
| identity public key | 33 | a valid libsignal identity key |
| identity private key | 32 | must produce the public key above |
| name length | 1 | 0 to 64 |
| name | n | valid UTF-8, no control characters |
| photo length | 4 | 0 to 262,144 |
| photo | n | stored as the phone holds it; checked as an image only when shown |
| hide names | 1 | `0` or `1` |
| friend count | 2 | 0 to 64 |
| friend records | | section 3.2.1 |
| group count | 2 | 0 to 64 (the engine already caps groups at 64, in `endpoint/src/engine/groups.rs`) |
| group records | | section 3.3 |
| pin count | 1 | 0 to 3, then that many chat references |
| archive count | 2 | 0 to 1,024, then that many chat references |
| mute count | 2 | 0 to 1,024; each is a chat reference then the end time (8, `0xFFFFFFFFFFFFFFFF` is "always") |
| tab count | 1 | 0 to 16; each is name length (1, 1 to 32), name, chat count (2, 0 to 1,024), then chat references |
| padding length | 2 | 0 to 4,095 |
| padding | n | all zero bytes; the total body length must be a multiple of 4,096 |

A **chat reference** is one byte (`1` friend, `2` group) then the 32-byte contact ID or the
16-byte group ID. A reference to a friend or group that is not in the body is **dropped and
counted, not an error**: it carries no authority.

#### 3.2.1 A friend record

| Field | Bytes | Rule |
| --- | --- | --- |
| identity key | 33 | valid; not equal to this person's own; unique in the body |
| name length, name | 1, n | 1 to 64 bytes |
| verified | 1 | `0` or `1` |
| paired at (ms) | 8 | |
| pair secret | 32 | only when the body's `flags` is `0` (Q1 yes) |
| pair secret week | 8 | week number the secret belongs to; only when `flags` is `0` |

If Q1 is **no**, a friend record is shortened to identity, name, verified and paired-at, and
the body's `flags` byte is `1` ("no pair secrets"). Version 1 therefore has two exact
layouts, chosen by the one flag, and never a mix.

### 3.3 A group rejoin record

| Field | Bytes | Rule |
| --- | --- | --- |
| group ID | 16 | unique in the body |
| name length, name | 1, n | 1 to 64 bytes (the current name, shown until members answer) |
| description length, description | 2, n | 0 to 500 bytes |
| own name length, own name | 1, n | 0 to 64 bytes; the name this person uses in this group (section 2c of GROUP_MECHANICS) |
| **own fallback inbox key** (v1.4) | 32 | the fallback inbox key the group's log gives for this person's address (section 10.3.1); not all zero bytes |
| head count | 1 | 1 to 16 |
| heads | 32 each | hashes of governance events the person held; they become the parents of the return event (section 10) |
| rendezvous count | 1 | 1 to 8 |
| rendezvous records | | each: member key (33), **catch-up bundle** (`YGK1` signed bundle, purpose 1, exactly 1,784 bytes), **fallback inbox key** (32) |

The rendezvous records come from the group log held at backup time. The writer takes up to 8 active
members, preferring those it heard from most recently. **Changed in v1.6 (8 December 2026, V1.5-Q3):** it prefers, first, active
members **known to have shown the writer's latest return** (section 10.3.4), then those it heard from most recently. This is a
preference in choosing, not an exclusion: other active members are still chosen when fewer than 8 are known to have shown it. It
changes no byte of the record. The reader accepts any 1 to 8, checks
each bundle's signatures and that the bundle's identity key equals the member key, and
refuses duplicates.

**Changed in v1.4 (8 December 2026): the own fallback inbox key.** The new field sits **immediately after the own
name and before the head count**, so every variable-length list stays at the end of the record. It is the
**fallback inbox key** that the group's log gives for this person, that is, the key every other member uses to
address catch-up pieces to them: the one signed into the log by their join request, or by their effective
`MemberReturn` if they have returned before (group encryption section 3.11; the engine's `member_join_data` reads the
key from the admission, and the stage 3 build makes it prefer an effective return, which is the rule here). It is **not** a key for any message, and what it is for is in
section 10.3.1. The writer takes it from the phone's own record of the key it holds for the group and **refuses to write the
record** if that key is not the one the log gives for the phone's own member key (so a record can never carry a key that
members do not use); a group that fails this check is left out with the same "no rejoin record" notice as a group with no
usable rendezvous member. A record is now **15,986 bytes at most** (it was 15,954: group ID 16, name 65, description 502, own
name 65, own fallback inbox key 32, head count 1, 16 heads 512, rendezvous count 1, 8 rendezvous records of 1,849). The
smallest record, for the counts check in section 3.4, grows by the same 32 bytes.

**Changed in v1.5 (8 December 2026, answering check B2 and A1).** The writer's equality check compares the held key with the
log **as the writer holds it at backup time**, which is the same log whose heads the record saves. It is the state at those
saved heads that a later reader compares against (section 10.3.1 item 4), never the log after the phone's own new return.
The record carries **only the current fallback key**. Any older fallback keys of the same stay that the phone keeps for
members who have not yet heard of an earlier return (section 10.3.4) are **not** saved: they are in the signed log, and a
restored phone reads them out of the full log when it arrives. The writer is tested for a founder (the genesis author and the
second founder), a member admitted by `Admit` and one added by `AdminAdd`, and a member with a previous effective return, whose
record carries the return's key and not the admission's (section 14).

**Changed in v1.1 (7 December 2026, answering review B1).** A rendezvous member key is 33 bytes in this body, while `MemberKey` in the
group log is 32. One conversion rule is written at build time and tested both ways. The
restoring identity itself is never chosen as a rendezvous member; a group with no other usable
member is not written with a rejoin record and says so on the backup screen.

### 3.4 Strict parsing (every reader, every route)

A reader works on a complete byte string in memory and never partly applies it. It refuses
the whole body on any of:

- a length that is too short or too long for what the fields say, including a count that
  would need more bytes than remain;
- a tag, version or flag that is not exactly the one defined, or an unknown record kind;
- a string that is not valid UTF-8, has a control character, or is longer than its limit;
- an identity, bundle or signature that does not verify, or a private key that does not
  produce its public key;
- duplicate friend identities or group IDs, a friend equal to the person's own identity,
  or a friend or group count above its limit;
- padding that is not all zero bytes, a padding length above 4,095, or a total length that
  is not a multiple of 4,096;
- **any bytes after the padding**;
- (v1.4) a group record whose own fallback inbox key is 32 zero bytes. This is the only check the reader can make
  on that key: it is random, and the reader has no log to compare it with. Whether it is the key members really
  use is checked by the writer (section 3.3) and again when the full log arrives, against the state at the saved heads (section 10.3.1; changed in v1.5).

It also refuses a body larger than **2 MiB** (2,097,152 bytes), and a container larger than
2,097,152 + 68 = 2,097,220 bytes, before parsing (changed in v1.1, B1: v1 gave 2 MiB for both,
which contradicted the container's own 68-byte overhead). The largest body the per-field
maxima can produce is 1,912,832 bytes after padding, so the cap is a boundary for future
versions and tests, not a size ordinary use reaches. (v1.4: the 32-byte field adds 2,048 bytes across 64
groups, taking the unpadded body from 1,909,908 to 1,911,956 bytes. Both round up to 467 blocks of 4,096, so the
largest body after padding is **still 1,912,832 bytes**, with 876 bytes of padding.) The writer
refuses to write one ("Backup too large"), and never silently drops a group to fit. Parsing
makes no network call and writes nothing. A parse that succeeds is returned as a validated
structure, which section 7 then applies in one transaction.

### 3.5 The sealed container: `YBS1`

Used by **Strict** and **a place you choose**. Easy hands the plain body to Android.

| Field | Bytes | Rule |
| --- | --- | --- |
| tag `YBS1` | 4 | exact |
| format version | 1 | `1` |
| KDF identifier | 1 | `1` = HKDF-SHA256 from a recovery code (section 5.2). Any other value is refused. |
| cipher identifier | 1 | `1` = XChaCha20-Poly1305. Any other value is refused. |
| reserved | 1 | `0` |
| salt | 16 | random per container |
| nonce | 24 | random per container |
| body length | 4 | 4,096 to 2,097,152 and a multiple of 4,096 |
| ciphertext | body length | |
| tag | 16 | Poly1305 tag |

The header is the first 52 bytes. It is the **associated data** and it is also bound into
the key (section 5.3). The container is exactly `52 + body length + 16` bytes; any other
length is refused, as is any byte after the tag. The reader opens the container before it
parses the body, so a body is never looked at unless the tag has verified.

## 4. Long-term identity

**Proposed: restore the identity key pair itself.** Do not create a new device key signed by
the restored identity.

Why:

1. **The identity key is the member key.** In every group, a member is identified and every
   governance event is signed by the libsignal identity key (GROUP_MECHANICS section 14).
   A contact's ID is the hash of it. A new key would be a new member and a new contact
   everywhere, which is "start again with a new identity", the thing a backup exists to
   avoid.
2. **There is no device layer to hang a new key on.** One device per identity (owner,
   27 November 2026) removed device records and `AddDevice`. A signed device key would
   bring that layer back, and with it its rules, revocation and group events.
3. **Libsignal ties the identity key to key agreement as well as signing** (PQXDH uses it
   as the identity input). A separate "device key" would not replace it in sessions.

The cost, stated: **the backup contains the one key that cannot be replaced without
leaving every group and every friendship.** Anyone who holds a readable backup holds the
person's identity. The rest of this document is built around that:

- the backup is always sealed on the phone (section 5), and the only copy that rests unsealed
  is never stored (section 6.2);
- a restore **moves** the identity: a signed, ever-increasing **device epoch** (section 8)
  lets friends and groups prefer the newest phone and refuse older ones;
- the threat model (section 13) says plainly that a stolen backup plus its unlock factor is
  a full takeover, and that the person's recourse is to leave and start a new identity.

Nothing else about the identity moves. The registration ID is new. The signed pre-keys,
Kyber pre-keys and one-time pre-keys are new, with new IDs that are never reused
(encrypted pairing, "Regeneration never reuses a one-time prekey").

## 5. Encryption

### 5.1 Easy: what Yap adds to Android's encrypted backup

**Changed in v1.1 (7 December 2026, answering review A2).** v1 said a file could be tied to client-side encryption by a per-file
`requireFlags` attribute in `data_extraction_rules.xml`. That is wrong.
`requireFlags="clientSideEncryption"` belongs to the older `full-backup-content` file (Android 9
to 11). On Android 12 and later, `data_extraction_rules.xml` has an encryption-capability
condition on the whole `cloud-backup` section, not on one file. The exact attribute is checked
against Android's documentation at build task B3, not assumed.

Android 9 and later can encrypt an app's backup with a key that depends on the phone's
screen lock, which Google cannot read (client-side encryption).

Yap adds **no key and no cipher** on top of this. Adding a cipher whose key lives on the
phone (an Android Keystore key, say) would make the backup unopenable on a new phone, and a
key derived from the screen lock is not readable by an app. What Yap adds is these rules:

1. **Easy is offered only on Android 12 and later.** Android 9 to 11 do support the older
   per-file flag. Easy is **left out there as a product choice** (fewer paths to test), not
   because the flag cannot be required. Those phones are offered Strict or a place of their
   choosing. On them, and on API 26 and 27, the Easy file is excluded in `backup_rules.xml`.
2. **The decision to include the Easy body is made in code, not in the XML.** The XML condition
   covers the whole cloud section, and the sealed Strict file must still be backed up for a
   person who has no client-side encryption. So Yap uses a custom backup agent. On each full
   backup it reads the transport flags it is given (`FullBackupDataOutput.getTransportFlags()`).
   It creates and hands over the plain Easy body **only** when the flags say client-side
   encryption is available **and** the run is not a device-to-device transfer. Otherwise it
   writes nothing for Easy. This is the transport admission rule the review asked for. It is new
   and needs review, and real-phone proof (B3).
3. The flags tell Yap whether the current run **advertises** encryption. They cannot show that
   the upload finished. The Easy screen says "Android decides when and whether to back up" and
   shows the last time **Yap handed the file to Android**, never "backed up".
4. The file name is fixed (`yap-profile-backup-v1.ybk`) and says nothing about the person. The
   body is padded to a multiple of 4 KiB (section 3.2), so its size leaks little.
5. How long the plain body exists on storage is section 6.2 (open, Q16). A restored copy is
   never written to a plain file (section 7).
6. The `device-transfer` section of `data_extraction_rules.xml` is written out and excludes
   everything. Leaving it out can mean default inclusion.

What Easy does **not** give, and the Easy screen says: protection stronger than the screen
lock. A short PIN is weak (section 13). Yap cannot check how Google protects the key.

### 5.2 The recovery code (Strict and a place you choose)

**Decided:** 64 characters in groups of four; Yap never stores it; the person may save it as
a file or write it down.

**Proposed format:**

- Alphabet: Crockford base32, `0123456789ABCDEFGHJKMNPQRSTVWXYZ` (32 symbols, no I, L, O or U).
- 60 random symbols from the phone's secure random source (300 bits), then a **4-symbol check
  group**, shown as 16 groups of four separated by hyphens.
- Check group: the first 20 bits of
  `SHA-256("Yap recovery code check v1" || 0x00 || the 60 symbols)`, written as 4 symbols.
  It exists only so the screen can say "check group 7" for a typing mistake before doing
  any work. It is not a secret, and it adds nothing to security. A reviewer who thinks it
  is not worth the extra rule can have it removed (Q10).
- Typed codes are normalised: upper case, hyphens and spaces removed, `O` read as `0`, `I`
  and `L` as `1`. A code must be exactly 64 symbols after that.
- The code is shown **once**, when Strict or a place is turned on. The screen asks the person
  to re-enter two groups chosen at random before it finishes, to show it has been saved. It
  is not kept: not in the engine snapshot, not in `ChatPrefs`, not in logs. (Changed in v1.1,
  answering review A1: whether a **key made from** the code is kept so later backups can be
  written is Q15 and section 5.3.1.)
- A person who loses the code loses the backup. Turning the setting on again makes a new
  code and a new container; the old container cannot be opened with it.

### 5.3 Deriving the key, and sealing

```
key = HKDF-SHA256(ikm  = the 60 random symbols as ASCII bytes,
                  salt = the container's 16-byte salt,
                  info = "Yap backup key v1" || 0x00 || the 52-byte container header)  -> 32 bytes
ciphertext || tag = XChaCha20-Poly1305(key, nonce, plaintext = padded body,
                                        aad = the 52-byte container header)
```

- **Why HKDF and not Argon2id** (the plan's hint, justified): a password-hashing function
  exists to slow down guesses at a **low-entropy** secret. This code is 300 bits of uniform
  randomness chosen by the phone, so guessing it is out of reach whatever the cost of one
  guess. A memory-hard function would add cost on a small phone and a second thing to
  review, for no gain. HKDF-SHA256 is already used across the project (pair secrets, outer
  layer, pairing PSK), through the maintained RustCrypto `hkdf` crate. **If Yap ever lets a
  person choose a typed passphrase, Argon2id (or similar) becomes mandatory first.** Version 1
  does not allow that. A reviewer who wants a stretching step regardless is invited to say so (Q10).
- **Why XChaCha20-Poly1305:** the project already uses it, from the RustCrypto
  `chacha20poly1305` crate, for the outer layer (group encryption section 3.4), with 24-byte
  random nonces. A fresh random salt **and** nonce per container means no (key, nonce) pair
  repeats even if the same code seals many containers over years.
- **The header is authenticated twice**: as AAD, and inside the key derivation. Changing the
  KDF or cipher identifier, the salt, the nonce or the length makes the tag fail.
- **Failure is one answer.** A wrong code, a damaged file and a tampered file all give "That
  code does not open this backup." The reader never says which, writes nothing, and keeps no
  count: the file is offline, so a counter protects nothing, and 300 bits does.

### 5.3.1 Later backups: where the sealing key comes from (Q15: owner chose option 1, 7 December 2026)

**Changed in v1.1 (7 December 2026, answering review A1).** v1 showed the code once, discarded it, and still promised automatic
rewrites. Every rewrite needs a fresh salt and header, so it needs a key derived from the code. Nothing
kept the code or a secret to derive from, so no later backup could be written, and the read-back in
section 6.3 could not verify one either. An existing container cannot supply the code, and keeping the
previous container's key does not help, because each container's key is bound to its own salt and header.
This affects Strict and "a place you choose" equally.

There are two ways out. The owner chooses (Q15). The text below is written for **option 1**
(recommended); option 2 is described after it.

**Option 1: keep a derived key.** The same HKDF-SHA256 is used twice:

```
root = HKDF-SHA256(ikm  = the 60 random symbols as ASCII bytes,
                   salt = "Yap backup root salt v1",
                   info = "Yap backup root key v1")                      -> 32 bytes
key  = HKDF-SHA256(ikm  = root,
                   salt = the container's 16-byte salt,
                   info = "Yap backup key v1" || 0x00 || the 52-byte container header) -> 32 bytes
```

The sealing and header rules of section 5.3 are unchanged. The KDF identifier in the header is `2`
for this two-step derivation (`1` stays defined for v1 containers). The `root` key, not the code, is
kept inside the engine's Keystore-protected store beside the identity. Writing a backup uses `root`
and a fresh salt and nonce. Restoring is unchanged for the person: they type the code, Yap derives
`root`, then the key from the container header. What this means, said plainly:

- Yap still never stores **the code**. It does store a key made from it, protected like the
  identity. The screens say so.
- `root` opens every container ever sealed under that code. Someone who extracts it from an
  unlocked or imaged phone can open the cloud copies, including older ones that may name friends
  or groups since removed. That person already holds the identity key from the same phone, so the
  extra reach is limited to older containers.
- Turning the mode off deletes `root`. Turning it on again makes a new code and a new `root`.
- A restore **never** carries `root` to the new phone. After a restore the backup setting is Off
  (section 7), and turning it on makes a new code.
- This is a new key arrangement built from existing parts. It needs the reviewer's check before it is built.

**Option 2: keep nothing; ask for the code at each backup.** No `root` is kept. "Back up now"
asks for the code (held in memory for that call). The scheduled daily write in section 6.3 is
removed, and the app reminds the person when the last backup is old. The system-backup copy for
Strict is only as fresh as the last time the person typed the code. Sealing and header rules are unchanged
and the KDF identifier stays `1`.

In both options the read-back compares the written content against what was intended (backup ID,
counter and digest), not just that some valid container verifies (section 6.3, B6).

### 5.4 What is new, and what is not

Reused, unchanged: libsignal identity signing, `YGK1` signed bundles (section 3.2 of group
encryption), HKDF-SHA256, XChaCha20-Poly1305 with random 24-byte nonces, HMAC-SHA256 labels
(pair secret chain), the outer layer, Noise `NNpsk0` over `25519/ChaChaPoly/SHA256`, and
libsignal's PQXDH and session set-up.

New, and each needs the review in the review request:

1. The formats `YBK1` and `YBS1`, and the use of the recovery code as the HKDF input with the
   header bound in (section 5.3). No new primitive.
2. The recovery code's format and check group (section 5.2).
3. The **device epoch** and its ordering rule (section 8).
4. The **new phone notice** `YNP1` (kinds 1, 2, 3), a new outer-layer **content type
   `0x04`**, and a new **bundle purpose `3`** (section 9).
5. The governance events **`MemberReturn`** and **`BackupPolicy`**, and the rule that a
   member's key generations are ordered by epoch first (section 10). These change `groups/`.
6. The transfer QR `YTR1`, the transfer's use of `Noise_NNpsk0`, and a **confirmation step**
   derived from the handshake hash (section 12; the form is Q18).
7. (v1.1) The Easy **transport admission rule** in a custom backup agent (section 5.1), the
   staged restore (section 7), and, if Q15 is option 1, the two-step key derivation (section 5.3.1).
8. (v1.1) The `YGH2` hand-over (epoch field) and the effective-return rule (section 10.2), and
   the transfer states of section 12.3.
9. (v1.4) The own fallback inbox key in the group rejoin record and the rule that the first catch-up answer is
   addressed to it (sections 3.3 and 10.3.1); zero heads in a restored phone's first payload (section 10.3.2);
   the `MemberReturn` reaching every member, and the in-person return (sections 10.3.3 and 10.5); the exact `YGH2`
   layout (section 10.2). No new primitive and no new key kind. (v1.5) The old fallback key is kept until every active
   member has shown the return (section 10.3.4), and the first catch-up answer goes only to the fallback inbox
   (section 10.3.1).

## 6. Where the file goes (Android)

### 6.1 The files

| Setting | File | Path | In the system backup? |
| --- | --- | --- | --- |
| Off | none | | no |
| Easy | plain body `YBK1` | `filesDir/backup/yap-profile-backup-v1.ybk`, **only while a backup runs** (section 6.2) | included in the cloud backup only when the agent's transport check passes (section 5.1); Android 12 and later, excluded earlier |
| Strict | sealed `YBS1` | `filesDir/backup/yap-profile-backup-v1.ybs` | included without a flag (it is sealed) on every version |
| A place you choose | sealed `YBS1` | the file the person picked (section 6.3) | not in the system backup |

`allowBackup` becomes `true` and both XML rules files gain a single include for the files
above and keep the existing excludes for everything else. `device-transfer` stays
**excluded**, with an explicit rule that excludes everything (leaving the rule out can mean default
inclusion; phone to phone has its own protocol). The manifest and the rules files are
protected, so this needs the owner's approval in the building session.

Only one of the two backup files exists at a time. **Off** deletes both. Turning Strict
on deletes the Easy file, and the reverse. The Off, Strict and "place" screens say what
Yap did: the file is gone from the phone. They cannot promise Google or the other cloud has
erased every copy (Decided, plan).

### 6.2 How long the readable copy exists (Q16: owner chose option 1, 7 December 2026)

**Changed in v1.1 (7 December 2026, answering review A2).** v1 required that the plain body exist on storage only while Android runs the
backup, via a cache-directory copy and a `finally` delete. That cannot be met as written:

- The platform call that hands a file to a backup (`FullBackupDataOutput.fullBackupFile`)
  takes a real file, and files in excluded directories such as the cache are **not** exported. The
  cache route was never established by naming a custom agent.
- A `finally` block does not run if the process is killed.
- Easy has no Yap-held secret to seal the body with. A Keystore key does not move to a new phone
  (the reason in section 5.1) and Easy has no code. So no Easy design exists that has **zero**
  plaintext on storage during a backup.

A plain body contains the identity private key. A readable file in the app's private storage sits
outside the Keystore protection the engine's store has: anything that reads the app's files (an image of
an unlocked phone, a rooted phone, a debugging bridge) can use it. Whether this is acceptable is the
owner's choice, Q16. A standing readable file is **not** approved by anything here.

**Rules if Q16 is option 1 (allow a short-lived file, recommended):**

1. The plain body exists only as `filesDir/backup/yap-profile-backup-v1.ybk`, the same path the XML
   includes, created inside the agent's `onFullBackup` after the transport check of section 5.1,
   and removed before the call returns.
2. It is removed in a `finally` block **and** by a **start-up sweep**: the first thing the process
   does at every start, and in the agent's `onCreate`, is delete this file if it exists. A process
   killed mid-backup therefore leaves a readable file until Yap next starts, which may be a long
   time. The Easy screen says so.
3. Overwrite-then-delete is best effort. Flash storage may keep earlier copies. The screen says
   "Yap cannot make sure no trace stays on this phone's storage".
4. The file is not created when the transport flags do not advertise encryption, in a
   device-transfer run, or when Easy is off. Where Android's measurement calls cannot be told apart
   from a real run (B3), Yap builds and removes the file on each call.
5. Restoring never writes a plain file (section 7).
6. Real-phone tests (B3) cover process death during a run, the sweep, and the measurement calls.

**If Q16 is option 2**, Easy does not ship in version 1 and returns when a route without a
readable file has been shown on real phones. Strict and "a place you choose" are not affected, and
this section does not apply to them: their files are sealed.

### 6.3 A place you choose

The person picks a place **once** with the system file picker (the Storage Access Framework).
Yap keeps the persistable permission for it (`takePersistableUriPermission`) and no storage
permission. It writes at most **once a day**, only when something changed and the phone is
idle, and also when the person taps "Back up now".

- **A write is followed by a read-back.** Yap reads the file again, checks the length and
  that the tag verifies with the recovery code held in memory for that call, and only then
  records "last success". If the read-back fails or the place has gone, the setting shows
  "Backup hasn't worked since <last success>" and **never says it is fine**.
- **A single file can be lost by a crash mid-write.** Opening an existing document for
  writing truncates it. The safer layout is **two slots** in a folder the person picks
  (`yap-backup-a.ybs`, `yap-backup-b.ybs`), written alternately, each with its own backup counter, and restore
  takes the one with the higher counter that verifies. The plan says "one file", so this is
  **Open question Q7**. If the owner prefers one file, the read-back above is the only
  protection and a crash while writing can leave the person with no backup.
- Restoring: on the new phone the person picks the file (or either of the two), types the
  code, and section 7 follows. Phone numbers, accounts and cloud apps are never known to
  Yap.
- Always sealed, always with a recovery code. There is no unsealed form of "a place".

**Changed in v1.1 (7 December 2026, answering review B6).** The folder has two slots written alternately. The durable counter, the choice of
slot after a restart, ties on the same counter, and a folder holding containers from different
identities are build-stage rules for stage 5. The read-back compares the intended content (backup ID,
counter, digest), because validity proves authenticity, not freshness: a stale or hostile provider
can return an older valid container. The last verified slot is kept untouched while the other is
written. How the person finds both slots from a picked folder follows the Storage Access Framework
permission model. Short writes, a revoked permission, a vanished provider and a crash at each
point are tested. This stage depends on the answer to Q15.

### 6.4 Who may change the setting

Opening the backup settings, turning a mode on, showing the code and "Back up now" ask for
the app lock when it is on. (Proposed. Without it, a person with a briefly unlocked phone can
turn on a place they control and take the whole identity. See section 13.)

## 7. Restoring

1. **Only into an empty store** (Proposed, from the endpoint contract: "never silently
   replace a restored or corrupt identity"). If the phone already has an identity, the
   restore screen says so and offers only "Erase this phone's Yap data first", which uses the
   existing reset path and asks for confirmation.
2. **Find the file.** (Changed in v1.1, answering review A2.)
   - **Easy:** Yap's backup agent overrides the file-restore callback, so the platform's default (which
     writes the plain file into `filesDir`) does not run. The agent passes the bytes to the engine.
     The engine parses and validates them in memory and, **only if the store is empty**, keeps them as a
     **pending restore** inside the Keystore-protected engine storage, under a new Keystore key.
     Nothing readable is written to a file. At first launch the person is asked "Restore Ravi's
     Yap?". Refusing deletes the pending restore. An abandoned one is deleted after 14 days
     (Proposed). Whether a restore callback can do this before the first ordinary launch, and what else
     has run by then, is proved on real phones (B3); where it cannot be, Easy is not offered.
   - **Strict:** the sealed file Android put under `filesDir/backup/`, which is safe to leave there.
   - **A place:** the file the person picks. **Phone to phone:** section 12.
3. **Open it.** Easy: parse the plain body. Strict and a place: the person types the code,
   the check group is checked, then the container is opened (section 5.3) and the body parsed
   (section 3.4). A failure ends here with nothing written.
4. **Check the clock.** If `created` is more than 2 days ahead of the phone's clock, refuse
   with "Check your clock". The new phone's clock is often wrong at set-up, and a restore must
   not use it to set an epoch (section 8).
5. **Build the new store in memory.** One engine operation, `backup_restore`, makes:
   - the identity from the body, a new registration ID, and **new** signed pre-key, Kyber
     pre-key and one-time pre-keys with new IDs;
   - a **new** destination token (any internet route is made fresh and is not part of this version), a new profile record, the friends as
     contacts in a new phase **`restored`** (no session, no hint, no outgoing ciphertext),
     the groups in a new phase **`returning`** (each holding its saved own fallback inbox key as the group's
     **old fallback inbox**, sections 10.3.1 and 10.3.4; changed in v1.4 and v1.5), the settings, and `device_epoch` from
     section 8;
   - pair secrets (if Q1 is yes) stepped forward from the body's week to the phone's current
     week, at most 520 steps; more is refused as a clock error, which is the existing rule in
     rotating address labels section 1.
6. **Commit once.** The new snapshot is encrypted with a **new** Android Keystore key and
   committed atomically, as every engine transaction is. **Nothing is sent, and no
   notice is scheduled, before the commit.** A crash before it leaves an empty store and the
   same restore can be tried again.
7. **Delete what was restored** from the phone: the pending restore (Easy) or the restored sealed file
   (Strict), overwritten then deleted, best effort. Say what Yap cannot check.
8. **Then** the notices of sections 9 and 10 are scheduled, in the same transaction as step 6 so
   a crash cannot leave a restored phone that never tells anyone.

A restore never imports history, so the chat list shows each friend with the note "Waiting to
reconnect" until their reply arrives (section 9).

Friends added **after** the backup are not in it. Those friends still talk to the old phone.
After a restore the new phone has no record of them, so nothing it sends reaches them and
nothing they send is readable on it. The restore screen says so, and the person pairs again
in person. This is a stated limit (section 13).

### 7.1 A restore never enables remote adding

**Added in v1.1 (7 December 2026, owner decision).**

1. Friends are added only in person. A restore recreates only the contacts in the backup, each
   with the identity key stored there. It adds nobody.
2. Nothing received creates a contact: not a notice, a kind 2 reply, a kind 3, a bundle, a group
   message or a catch-up piece. A notice is checked against a contact that already exists. With no
   such contact there is no pair secret to open it, and it is dropped without work.
3. A restore creates no invitation, link, QR or findable address that a stranger could use to pair.
   The new phone's destination token travels only to existing contacts, inside signed notices.
4. A friend who is not in the backup comes back only by pairing in person again. The same holds
   for a friend whose notice is refused (section 8).
5. After a restore, the backup setting is **Off**. No code or sealing key from the old phone is
   carried over. The person turns a mode on again, which makes a new code (section 5.3.1).

Tests: a stranger's notice and a copied group ID reach nobody and create no contact.

## 8. The device epoch

**Changed in v1.1 (7 December 2026, answering review A3).** The rule that sets the epoch is unchanged. What is withdrawn is v1's claim that it
orders stale backups and wrong clocks. It does not, and what it does give is stated below.

Every identity has a **device epoch**, a 64-bit unsigned number kept in the engine state.
The first phone has epoch `0`.

**Proposed rule:** on restore, the new phone sets

```
device_epoch = max(backup.device_epoch + 1, floor(effective_time_ms / 1000))
```

where `effective_time_ms` is the engine's effective time (the maximum of wall time and
the monotonic clock rule in the endpoint contract), and **never less than the backup's
epoch plus one**. The addition must be checked: if `device_epoch + 1` would overflow, the restore is
refused.

**What this gives, and what it does not.**

- It is a **time-ordered label**, not a global counter and not a rollback authority. The backup holds
  the epoch of the day it was written. It does not know about a later restore.
- Example: restore the backup on P1 at second 1,800,000,000. Friends record that epoch. Restore the same
  backup on P2 whose clock reads 1,799,999,900. P2's epoch is **lower** than the one friends hold,
  and they refuse it. P1's clock being two days fast does the same for almost two days.
  v1 called an early clock harmless. It is not.
- Two restores in the same second can give the same epoch. Different receivers may keep a
  different first notice. A conflict message on one phone does not choose a winner on another.

**What receivers do** (friends and groups, with the same rule). Each receiver keeps, per contact
and per group member, `seen_epoch` and the digest of the notice that set it, inside the same
snapshot transaction as the session change (section 9.4).

- **Accept** a notice whose epoch is **greater than** `seen_epoch`, **and not more than 2 days ahead**
  of the receiver's working time in seconds. This bounds what one receiver will accept against its
  own clock. It proves nothing globally.
- **Refuse** an epoch lower than or equal to `seen_epoch`, **except** an exact repeat (same digest),
  answered by re-sending the stored reply at most once an hour (section 9.4).
- **Equal epoch, different digest:** shown only **after** the signature has verified, as "Someone is using
  Ravi's identity on two phones". Nothing is accepted. The first is kept until the person acts.
  This is a **per-receiver** decision.
- **A future epoch** (more than 2 days ahead) is **held**, not applied. Only a notice that has passed
  every check of section 9.3 **except** the time check is held. At most 2 are held per contact, replaced
  when one with a higher epoch arrives. Each is checked again at every start and whenever the clock
  moves, and applied through the full section 9.3 when its epoch is within 2 days. A held notice
  is dropped 30 days after it was received.
- A notice whose `created` is earlier than the contact's `paired at` is refused: a new in-person
  pairing starts the contact afresh.

**When an honest restore is refused.** If a friend refuses a notice for being below an epoch it has already
seen, the restored phone gets no reply, retries for 30 days (section 9.6), then shows "Scan to
reconnect" for that friend. The person pairs in person. Re-pairing replaces the contact, clears
`seen_epoch`, and starts the epoch record empty, and the `paired at` rule above stops a notice
from before the new pairing being replayed. A later restore from a phone with a sound clock gets a
higher epoch and is accepted. This is the recovery path. It costs one in-person meeting per affected friend.

**What "one device" means.** For each receiver, the notice with the highest accepted epoch is
the current phone. Receivers can disagree for a while. A person with two phones both claiming to
be them settles it by acting on the one they hold: a further move or restore carries a higher epoch
and every receiver it reaches follows it. A time bound limits one receiver, so it cannot give a
global ordering, and Yap does not claim one.

The epoch is **not** a counter against message-key reuse. Section 9.5 does that.

## 9. Telling friends: the new phone notice

### 9.1 Why a notice, and how it is carried

After a restore the new phone has the friend's identity key, and, if Q1 is yes, the **pair
secret** the two phones share. The notice is a message in the existing one-to-one outer
layer, so it uses the existing labels and wrappers:

- The label and the outer key come from the pair secret for the week in which **this envelope is
  sent**, exactly as for any message (rotating address labels sections 1, 3 and 5). Changed in v1.1
  (answering review A4): v1 said "the week of the notice's creation", which a receiver that has deleted
  that week's secret cannot open.
- A new outer-layer **content type `0x04`** ("new phone notice") is added next to `0x01` and
  `0x02`. A receiver accepts `0x04` only under a contact's own outer key.
- The notice is authenticated by **an identity signature**, not by the outer layer. Anyone who
  holds the pair secret (the friend, the old phone, and the new phone) can wrap; only the
  identity key can sign.

**Two times, kept apart** (answering review A4). The signed notice has one `created` time (inside the
signature, never changed by a resend). Each transmission is an **envelope** with its own sending
time, which picks the week for the label and outer key. Acceptance (section 9.3) opens the envelope under
the receiver's current or previous week, and separately checks `created` against its 30-day rule.
Kind 3 forwarding is wrapped the same way: by the friend, at the moment it is sent, under the current
week of the friend's pair secret with the old phone. The restored phone steps its pair secret
forward to the current week before sending (section 7 step 5, at most 520 steps). Pair secret
retention is **unchanged**: nobody keeps old weeks longer to make this work. A friend who returns
29 days later is reached by a notice created in week W and sent in week W+4 under W+4's label.

**If Q1 is no**, there is no pair secret, no label and no outer key, so a notice cannot be
sent. Each friend's row then shows "Scan to reconnect" and the person pairs again in person
(the existing flow, which keeps the name and the verified mark). Nothing else in this
section applies. This is the cost of the stricter reading of the plan's rule, and it is why
Q1 is the first open question.

### 9.2 The three messages (`YNP1`)

All integers big-endian. Each is the **plaintext inside the outer layer**, content type `0x04`.
Signatures use libsignal's identity signing, as pairing confirmations do. A domain separator
ends in a real `0x00` byte, never the characters backslash and zero.

**Kind 1, notice (new phone to friend).** Exactly **1,934** bytes.

| Field | Bytes |
| --- | --- |
| tag `YNP1` | 4 |
| kind `01` | 1 |
| epoch | 8 |
| created (ms) | 8 |
| recipient identity key | 33 |
| receiver hint | 16 |
| signed bundle `YGK1`, **purpose 3** (returning phone) | 1,784 |
| destination token | 16 |
| signature | 64 |

The signature covers `"Yap new phone notice v1" || 0x00` followed by every byte above it.
It names the **recipient**, so a notice cannot be forwarded to a different friend and
accepted there. `receiver hint` is the fresh hint the friend must put in messages to this
phone (as in pairing, receiver-assigned and random). `destination token` is the
phone's new public destination token (the same value a QR carries); matching it to the
local mesh v3.1 header at build time is a build task.

**Kind 2, reply (friend to new phone).** Exactly **133** bytes.

| Field | Bytes |
| --- | --- |
| tag `YNP1` | 4 |
| kind `02` | 1 |
| epoch (copied from the notice) | 8 |
| notice digest, `SHA-256("Yap new phone notice digest v1" || 0x00 || the 1,934 notice bytes)` | 32 |
| receiver hint (the friend's fresh hint for the new phone to use) | 16 |
| created (ms) | 8 |
| signature (friend's identity key) over `"Yap new phone reply v1" || 0x00 ||` all above | 64 |

**Checking a kind 2 reply** (added in v1.1, answering review A5). In this order: the outer layer opens
(content type `0x04`); length exactly 133; tag and kind; the signature verifies under the **contact's
stored identity key**; the epoch and the notice digest equal those of **this phone's outstanding notice**
for that contact (any other digest is a stale or crossed reply and is dropped without effect);
`created` is within the notice's 30-day window. On success the phone installs the receiver hint, stops
retrying the notice, and moves the contact to `awaiting_bootstrap` (section 9.4). **A reply never makes
a contact ready and never ends the wait for the bootstrap.** At most 4 reply attempts per contact per
day are charged before the signature check.

**Changed in v1.2 (7 December 2026, answering check A5).** The sentence above that moves the contact to
`awaiting_bootstrap` is corrected: a valid kind 2 **only ever raises** a contact's state, and only from
`notice_sent` to `awaiting_bootstrap`. In every other state a valid kind 2 changes **no** state, installs no
hint over one already in use, and cancels nothing. The order of states for this rule is
`notice_sent` < `awaiting_bootstrap` < `bootstrapping` < `ready`. `needs_scan` and `normal` are outside it: a
kind 2 never leaves either. A kind 2 may arrive late, twice, or after the bootstrap it was meant to precede;
none of these can move a contact backwards or expire a working exchange. The transition rows are in section 9.4
(rows 4 to 4d, 16, 18 and 19). On every valid kind 2 the phone also records `reply_seen` (see section 9.4), which
only stops notice retries.

**Kind 3, superseded (friend to the old phone).** Exactly **1,939** bytes: `YNP1`, kind `03`,
then the exact 1,934 notice bytes. Section 11 says when it is sent.

**Bundle purpose 3.** The purpose table in group encryption section 3.2 gives each route exactly
one purpose. This adds one row: **`YNP1` kind 1 accepts only purpose 3**, and every other
route refuses purpose 3. The purpose byte is outside the bundle's signatures (a known property
of that table), so the route's check is the only protection, as for the other rows.
The bundle has no one-time pre-key, like the group bundles, and a replayed first message is
refused by libsignal's used-base-key record for the last-resort keys, which Yap keeps
(group encryption section 3.2).

### 9.3 How a friend's phone checks that a notice is genuine

In this order, cheapest first, and **nothing is changed until all pass**:

1. The outer layer opens under the contact's pair secret for the **envelope's** week (current or
   previous, section 9.1), with content type `0x04`. A stranger cannot produce this. A notice
   from a sender who is not an existing contact is dropped here (section 7.1).
2. The length is exactly 1,934; the tag, kind and purpose are right.
3. The recipient identity is this phone's own.
4. `created` is within 30 days before and 2 days after the working time, is not before the
   contact's `paired at`, and the epoch rule of section 8 passes.
5. The signature verifies under the **contact's stored identity key**, the key this person
   verified or accepted when pairing, and the bundle's identity key is the same key.
6. The bundle verifies (the two signatures, the Kyber key length, the purpose).
7. The attempt count: at most 4 notice attempts per contact per day, the same shape as the group
   set-up limit (group encryption section 3.2). It is listed last but **runs before steps 5 and 6**
   (changed in v1.1, B2), as a separate durable, non-refundable charge. A later failure does not give the
   attempt back. "Nothing is changed" below means security state; this counter is the exception.

A notice that passes means: **whoever holds the identity key signed it.** It does not mean
the same human holds it, and the person's friends are told so (section 9.6).

### 9.4 Sessions and acknowledgements: the transitions

**Changed in v1.1 (7 December 2026, answering review A5).** v1 described one friend's side in five steps. That cannot cover both phones
restoring, crossed messages or restarts. This section replaces it. It is a proposal that needs the
second review, and the engine's code does not do it yet.

**What each phone keeps, per contact**, in the same snapshot as everything else:

- `peer_epoch` and `peer_digest` (the notice last accepted) and the peer's receiver hint;
- `own_notice`: this phone's outstanding notice (bytes, digest, created), with the **private keys
  and replay record** of its purpose-3 bundle;
- `reply_cache`: the exact kind 2 bytes sent for the accepted notice;
- `session_tag`: the digest of the notice whose bundle the contact's current session was built from.
  A session made by ordinary pairing has no tag;
- a state: `normal`, `notice_sent`, `awaiting_bootstrap`, `bootstrapping`, `ready`, `needs_scan`;
- (v1.2) `reply_seen`: whether a valid kind 2 for `own_notice` has arrived. It has no other effect than
  stopping notice retries, and it never decides the state.

**Changed in v1.2 (7 December 2026, answering check A5).** Rule for the whole table: a kind 2 can only raise a
contact from `notice_sent` to `awaiting_bootstrap`. It never lowers a state and never starts the deadline of row 16.
The deadline counts from the notice's signed `created` time and is cancelled by `ready`, not by anything a
reply does.

**Who opens the session.** Exactly one session is built per accepted notice, by the phone that holds
the other's bundle. When only one phone restored, the friend opens it to the restored phone's bundle.
When **both** restored, the **smaller identity key opens** to the larger's bundle. The larger never
opens first. If it has accepted the smaller's notice and **24 hours** pass with no bootstrap, it opens
its own session as a fallback (the smaller's phone may be lost). If both sessions then exist, the one
the smaller identity opened is authoritative and the other is retired when its tag is seen. This race
is the only case where two sessions can briefly exist.

**Retirement is by tag.** Accepting a notice retires the contact's sessions that have **no tag or an
older tag** (the removal operation that the endpoint contract defines for re-pairing: old hint and
session removed, outgoing ciphertext for that contact cancelled, affected history marked
"unconfirmed", old pairing control records removed). It **never** retires a session tagged by the
exchange in progress, and never one this phone accepted from its own outstanding notice. The current
`retire` operation also removes the contact and identity pin, so the build extracts only the effects
listed here and keeps the restored friend (B2).

| # | Event | What the phone does (one transaction, committed before anything is sent) | State after |
| --- | --- | --- | --- |
| 1 | Valid notice (section 9.3) from a friend, and this phone **did not restore** | Retire older or untagged sessions. Record `peer_epoch`, digest, hint. Build and cache the kind 2 reply and send it. Open a session to the notice's bundle and send the bootstrap (existing bootstrap rules: empty first message, reply `04`), tagged with the notice digest. | `bootstrapping` |
| 2 | Valid notice, this phone **restored** (has `own_notice`), and its identity key is the **smaller** | As row 1. Keep `own_notice` and its keys. | `bootstrapping` |
| 3 | Valid notice, this phone restored, identity key the **larger** | Record, cache and send kind 2. Do **not** open a session. Start the 24-hour fallback timer. | `awaiting_bootstrap` |
| 4 | Valid kind 2 (section 9.2 checks pass), state `notice_sent`. **Changed in v1.2 (answering check A5).** | Stop notice retries. Record `reply_seen`. Keep the bundle private keys. Install the hint. | `awaiting_bootstrap` |
| 4a | Valid kind 2 again (a duplicate), state `awaiting_bootstrap`. **Changed in v1.2.** | Nothing changes (the hint is already installed). It is charged to the daily reply limit like any other. | `awaiting_bootstrap` |
| 4b | Valid kind 2 **after** the exchange has moved on: state `bootstrapping` or `ready`, or a session tagged with `own_notice`'s digest exists. **Changed in v1.2.** | Record `reply_seen` and stop any remaining notice retries. **Do not** change the state, **do not** replace the hint in use, **do not** retire, create or tag any session, and **do not** touch the bundle's private keys or the deadline of row 16. | unchanged |
| 4c | Kind 2 in `needs_scan` or `normal`, or whose digest is not that of the current `own_notice` (stale, crossed, or for a notice replaced by row 9). **Changed in v1.2.** | Drop it. No effect beyond the daily reply charge. (After row 16 the bundle keys are gone, so there is nothing to wait for.) | unchanged |
| 4d | The same valid kind 2 arrives in any order relative to a bootstrap (row 5), a notice from the peer (rows 1 to 3 and 7), a restart, or the deadline of row 16. **Changed in v1.2.** | Each arrival is its own transaction, decided only by the stored state at that moment under rows 4 to 4c. The result of any order of kind 2, bootstrap and restart is the same as row 5 followed or preceded by row 4, 4a or 4b. | as the row |
| 5 | A bootstrap arrives from the contact, built on `own_notice`'s bundle, in `notice_sent`, `awaiting_bootstrap` or (rows 3 and 7) before the peer's own notice | Accept by the existing bootstrap rules, using the pinned identity key. Tag the session with `own_notice`'s digest. Send reply `04`. A bootstrap on this bundle proves the sender accepted this phone's notice, even if the kind 2 was lost. | `ready` after the existing readiness rule (first confirmed reply) |
| 6 | A bootstrap arrives that is **not** built on `own_notice`'s bundle, or arrives with no outstanding notice | Refuse. No session is made. | unchanged |
| 7 | Bootstrap (row 5) arrives **before** the peer's notice (both restored) | Accept as row 5. When the peer's notice arrives later: record it, send kind 2, retire **nothing tagged**, and do not open a second session. | `ready` |
| 8 | A **newer** notice (higher epoch, different digest) arrives while an earlier exchange is unfinished | Discard the session and cached reply of the earlier notice. Treat as row 1, 2 or 3. | as the row |
| 9 | This phone's **own** newer notice replaces `own_notice` | Keep the old bundle keys until the kind 2 for the newer notice arrives or the old notice is 30 days old, whichever is first. | `notice_sent` |
| 10 | Same notice again (same digest) | Re-send `reply_cache`, **at most once per hour per contact**. Nothing else changes. | unchanged |
| 11 | Equal epoch, different digest | Section 8 (conflict, after the signature verifies). Nothing is applied. | unchanged |
| 12 | Lower epoch | Refuse without effect. | unchanged |
| 13 | A notice is lost | The restored phone retries (1 hour, then daily) until a kind 2 arrives or 30 days after `created`. | `notice_sent` |
| 14 | A kind 2 is lost | The retried notice (row 10) gets the cached reply again. | unchanged |
| 15 | A bootstrap is lost | The opener retries by the existing bootstrap retry rules, no longer than 30 days after the notice's `created`. | unchanged |
| 16 | The 30-day deadline passes, and the stored state is `notice_sent` or `awaiting_bootstrap` (with no session tagged by `own_notice`'s digest), or `bootstrapping` without `ready`. **Changed in v1.2 (answering check A5).** | Delete the bundle's private keys and replay record. Show "Scan to reconnect". The deadline never applies to a contact that is `ready`, and a contact whose state a late kind 2 left alone (row 4b) is judged on that state. | `needs_scan` |
| 17 | The phone restarts at any row | Every row's change is in one snapshot transaction, so it resumes in the stored state. Nothing is sent before the commit. | as stored |
| 18 | **(v1.2)** The deadline of row 16 is evaluated at the same moment as an arriving bootstrap or kind 2 | The state is read **inside** the transaction that would apply row 16. If it reads `ready` (or a tagged session now exists), row 16 does nothing. Two transactions never act on a state read before the other committed. | as the rows decide |
| 19 | **(v1.2)** A kind 2 arrives after `needs_scan` and the person has since scanned in person | The contact has been re-paired (section 8), which clears the exchange. The kind 2 matches no `own_notice` and is dropped (row 4c). | unchanged |

**Pre-key retention.** `own_notice`'s bundle private keys and replay record are kept until a session
has been made from the bundle, or 30 days after `created`, or the supersession of row 9. They are not
deleted when a kind 2 arrives (rows 4 and 5).

**What can be promised.** After `ready`, there is one authoritative session per contact, except in the
24-hour fallback race of the opener rule. The chat shows the note "Ravi set up Yap on a new phone" before
the first new message. Everything is committed before anything is sent or acknowledged, as in the endpoint
contract.

### 9.5 Why no message key can repeat

1. **The backup holds no key from which a message key is derived.** It holds the identity key
   (used for signing and as the identity input of PQXDH) and, if Q1 is yes, the pair secret
   (which derives labels and the outer wrapper's key). Message keys come from ratchets seeded
   by fresh ephemeral and pre-key material on **both** ends.
2. **All of that material is new after a restore:** the signed and Kyber pre-keys, the
   registration ID, the ratchet and base keys, the sender-key chain, signing keys and
   distribution IDs, label keys and inbox keys, drawn from the secure random source.
3. **The two restored copies of one backup never share a stream.** A second restore from the
   same file makes its own random keys. Two phones with the same identity have different
   sessions, so they cannot produce the same key stream.
4. **The wrapping layer uses random 24-byte nonces,** so no counter is restored and none can
   roll back.
5. **A friend's phone never resumes the old session** after a notice (step 1 above), and never
   re-encrypts an old plaintext under the new session unless the person chooses "Send
   again".
6. **A replayed or rolled-back notice** is refused by the epoch rule. If a *friend's own
   store* was rolled back to before the notice, it could accept the notice again and open
   another session to a bundle whose private half the restored phone may already have replaced.
   That wastes a session and sends into the void. It does not repeat a message key on its
   own, and the real rollback hazard (audit finding 4, which rewinds a ratchet) is **not
   solved or made worse by this specification**. It remains open there.

### 9.6 What the friend sees, and delay

The chat shows a short note, "Ravi set up Yap on a new phone", with the date. **Open
question Q2:** whether the friend's phone applies the notice by itself (proposed) or waits
for a tap ("Ravi may have a new phone. Was this Ravi?"). A tap would let a friend catch a
stolen backup used by someone else, with a call or a visit, before any new session exists.
It costs one step per friend.

The new phone sends a notice to each contact and **resends it** with backoff (1 hour, then
daily) for up to 30 days, or until the friend's reply arrives. The envelope lifetime is
unchanged (24 hours); each resend is a new envelope with the same notice bytes and a fresh
outer wrapper under the pair secret's week and hour **at the moment it is sent** (section 9.1). A friend who was offline for a week still gets it,
inside the 30 days.

## 10. Rejoining groups

### 10.1 Where this is anchored

[GROUP_MECHANICS.md](../GROUP_MECHANICS.md) section 5 (a member who returns after leaving
or removal goes through a new proposal) and section 2 of [group
encryption](group-encryption-v1.md) (choice 1 of its section 2: a newcomer gets current keys
only; section 3.8 rejoining; section 3.11 catch-up sessions and inbox keys) are the rules this
builds on. A restored
member is **not** a newcomer: the group never removed them and their identity key is
still an active member's key. They need three things the group already knows how to give a
late member: **an address** for them, **current keys** from each other member, and
**the group's current state**.

### 10.2 A new signed event: `MemberReturn`

**Changed in v1.1 (7 December 2026, answering review A7, A8, A9 and A10).** **Proposed. Needs the owner's approval and a `groups/` change.** The next free
event number is assigned at build time (numbers 18 to 23 are taken or planned; do not hard
code this document's choice).

| Field | Bytes |
| --- | --- |
| epoch | 8 |
| new **catch-up bundle** (`YGK1`, purpose 1) | 1,784 |
| new **fallback inbox key** | 32 |

Signed by the member's identity key, like every governance event, with the heads from the rejoin
record as parents. With 16 parents under the current event framing it is **2,451 bytes**, not the
"about 1.9 KB" v1 said.

**What it changes, and what it does not.** A `MemberReturn` replaces the member's **address material**
(catch-up bundle, fallback inbox key) and records their device epoch. It never changes membership, roles,
votes, proposals or any other governance state. A member who has left or been removed in the resolved
state stays out, whatever parents the return cites. This is the answer to review A8 for v1.1.

**Validity (`check`) is parent-relative and does not depend on time.** It looks only at the event and
the state at its parents: the author is an active member **at those parents**, and the bundle
verifies, belongs to the author and has purpose 1. There is **no** wall-clock test and **no**
"last return in the log" test in validity. An event that fails is stored and ignored, as for any invalid
event. A stranger with a copied group ID cannot author one.

**The membership term** (Changed in v1.2, 7 December 2026, answering check A7). A member can be in a group,
leave or be removed, and be admitted again. Each stay is a **term**. A return only has meaning inside the
term it was made in. The term is identified using **only events and state the group log already has**:

- A member's **term identifier** is the hash of the event that admitted them for that stay: genesis for a
  founder, otherwise the admitting event (`Admit`, or `AdminAdd` in a normal group). The group's resolved state
  already records this per member as `joined_at`, and records ended stays as `earlier_terms`, each ended by a
  revocation or `Leave` (`groups/src/state.rs`, `Member` and `EarlierTerm`). Whether a re-admission replaces
  `joined_at` in exactly this way is checked against the code at build time (a build item, not assumed).
- The **term of a return** is the author's term identifier in the state resolved at the return's **parents**
  (the same parent-relative state the validity check already uses). It is not a field in the return, so nobody
  can claim a term.
- The member's **current term** is the `joined_at` in the state resolved from the whole log, and only while
  that member is `Active`.
- A return is **term-eligible** only if the member is `Active` in the current resolved state and the return's
  term equals the member's current term. A return from any earlier term, and a return whose parents show the
  author in a term that has since ended, is **stored and ignored**: it is not a candidate for the effective
  return, it releases no keys, and it counts toward no high-water mark. A return concurrent with a re-admission
  (parents before the new `joined_at`) belongs to the old term and is ignored the same way.

This closes the trace in check A7. A returns at epoch 9 in term 1, leaves, is admitted again (term 2) and later
returns at epoch 3 in term 2: only the epoch 3 return is eligible, so the epoch 9 return cannot win again and its
address material is not used. A member with no eligible return in the current term has **no effective return**, and
their address material is what the admission itself gave (the existing admission and rejoin rules, group
encryption section 3.8), never anything from a previous term. When the term changes, a receiver discards address
material, retained keys and any high-water mark it held from the earlier term's return.

**The effective return** (deterministic, from the set of events alone). For each member, the effective
`MemberReturn` is the **term-eligible** valid one with the **highest epoch**. Equal epochs: the one with the **lowest
event hash**. It does not depend on arrival order. Tests insert the same events in every order and
compare both `insert_with_state` and a full replay: the results must be identical.

**Receive admission is temporary and separate.** A receiver that first sees a return live applies
the two-day clock rule to decide whether to act **now** (rotate its key, release a hand-over) or
hold the event. A held event is neither invalid nor lost, and the log's validity never changes as
time passes.

**Before releasing keys** a receiver requires that the member is **currently active** in its resolved
state, that this is their effective return, and (v1.2, check A7) that the return is **term-eligible**. An author who was active at the cited parents but has
since left or been removed gets nothing. A return that is concurrent with a removal is stored, has no
effect on membership, and releases no keys while the removal stands.

**Key generations and the epoch** (A9). v1's line "ordered by (epoch, generation)" was not tied to the wire
format. Proposed, for review:

- The sender-key hand-over gets version 2, `YGH2`: `YGH1`'s fields plus, **inside the already-authenticated
  body**, an **8-byte epoch** and (Changed in v1.2, 7 December 2026, answering check A9) a **32-byte return hash**: the
  event hash of the sender's effective return. **Changed in v1.5 (8 December 2026, answering check B6):** v1.2 to v1.4 still
  said here that the hash could be 32 zero bytes meaning "no return". That is withdrawn: a `YGH2` **always** names a return
  (see the exact bytes below), and a member with no effective return sends a `YGH1`.
  This adds 40 bytes to `YGH1`'s body. A `YGH1` is read as epoch 0 with a zero return hash.
- **The exact bytes of `YGH2`** (Changed in v1.4, 8 December 2026; v1.2 and v1.3 gave the two fields' sizes but not
  their place). All integers big-endian. The layout is `YGH1`'s (group encryption section 5a: tag, creation, kind, then
  the body) with the two new fields **immediately after the generation number and before the hour**:

  | Field | Bytes |
  | --- | --- |
  | tag `YGH2` | 4 |
  | creation (the inner-payload rule of group encryption section 5a) | 8 |
  | kind (1 justified, 2 weekly, 3 recovery, as `YGH1`) | 1 |
  | group ID | 16 |
  | recipient's member key | 32 |
  | generation number | 4 |
  | **epoch** (the epoch of the return named below) | 8 |
  | **return hash** (the event hash of the sender's effective `MemberReturn`) | 32 |
  | the hour the generation was created | 8 |
  | count of governance events answered (at most 16; none unless kind 1) | 1 |
  | each event hash answered | 32 each |
  | distribution ID | 16 |
  | label key | 32 |
  | new inbox key (group encryption 3.11) | 32 |
  | distribution message length | 2 |
  | distribution message (1 to 256) | length |

  The fixed part is 196 bytes (`YGH1`'s is 156), so a `YGH2` is 196 + 32 × (events answered) + (distribution message
  length), at most 964 bytes (`YGH1`: 924). A `YGH2` is a `YGH1` with a fixed 40-byte insertion at a fixed offset
  (65, counting from zero), so a reader that knows `YGH1` needs no new parsing rule beyond that. **Why after the generation:** the generation, the epoch and the return hash name one thing (which key, under
  which return), they sit before every variable-length field, and nothing else turns on the position, because the whole
  body is inside one libsignal message and is authenticated as a whole. This is the position the stage 3 build chose; no
  reason was found to differ from it. **One way to write each meaning** (Changed in v1.4; v1.3 allowed a `YGH2`
  with a zero hash, the build does not, and this settles it the build's way): a `YGH2` **always names a return**. Its
  return hash is never 32 zero bytes, and a reader refuses a `YGH2` whose hash is zero. A member with no effective return
  sends a `YGH1`. Read together with the validation below, a `YGH1` is epoch 0 with a zero hash, a `YGH1` from a member who
  has an effective return is refused, and a `YGH2` whose epoch is not that of the return it names is refused. Nothing the
  rules below decide changes; only the spelling of "no return" is now unique.
- **A hand-over is bound to the return it names, not only to an epoch.** (Changed in v1.5, answering check B6: the zero
  hash is no longer a case of a `YGH2`.) A receiver reads a `YGH1` as epoch 0 with a zero hash, and accepts it **only from a
  member who has no effective return at this receiver**. It validates a `YGH2` in this order, after the existing checks:
  (0) the hash is not 32 zero bytes; (1) the epoch equals the epoch of the return the hash names; (2) if the hash names a
  return the receiver does not have, the hand-over is **held** (below) and the log is asked for it, and step (1) is made
  as soon as that return arrives; (3) the named return must be valid, term-eligible (above) and the sender's **effective
  return at this receiver now**. Anything else is **refused with no effect**: a hand-over naming a return that
  is not the effective one (an earlier epoch, or the **loser of an equal-epoch tie**), a return of an earlier term,
  a `YGH2` with a zero hash, a `YGH2` whose epoch differs from that of the return it names, or a `YGH1` from a member
  who has an effective return. A refused hand-over is not stored, is not
  acknowledged, and changes **no** high-water mark.
- Order is `(epoch, generation)`, epoch first, **within the named return**. The high-water mark is kept per
  member **and per return hash**: the triple `(epoch, return hash, generation)`. A hand-over is compared only
  against the mark of the return it names, so a hand-over for a losing return can never advance the winner's
  mark: it never reaches the comparison. A mark is never reset to admit a lower generation under the same return,
  which keeps old queued hand-overs powerless. Marks of returns that are no longer effective are dropped when
  they stop being effective (below), and their hand-overs are refused by step (3), so no record of them is needed.
- A hand-over whose epoch is below the member's effective-return epoch is refused. One naming a return the
  receiver has not yet seen is held for at most 24 hours (the old-key retention) and at most 4 per member, keyed
  by the return hash, until that return arrives. When it arrives it is judged by steps (1) to (3); a held
  hand-over for a return that turns out not to be effective is dropped.
- **Every record indexed by generation is indexed by `(epoch, return hash, generation)`** (Changed in v1.3,
  7 December 2026, answering check A9; v1.2 said `(epoch, generation)`, which let two equal-epoch returns share
  entries). This covers, with no exception: the **duplicate records** for hand-overs; the **acknowledgements** a
  receiver sends and the sent-hand-over records a sender matches them against; **retained keys**; the
  **identities behind labels and inboxes** (a label or inbox identifier resolves to one triple when it is
  registered, and a lookup that finds a triple is then validated, not trusted); and the high-water mark above. Existing
  records mean epoch 0 and the zero return hash.
- **Validation of any record starts with the return hash.** Before a duplicate check, an acknowledgement match, a
  key lookup or a label or inbox resolution acts on a triple, the receiver requires that the triple's return hash is
  the member's effective return **now** (or the zero hash with epoch 0 for a member who has none). Otherwise the
  record is **ignored with no effect**. An acknowledgement names the triple of the hand-over it answers, and the
  sender accepts it only if that triple is one it sent under its own current effective return. A label or inbox
  identifier already registered to a different triple is not re-registered while that entry exists; it can be
  registered afresh after the entry is dropped. (How the existing label and inbox derivations carry the return
  hash is a `groups/` build item to settle with group encryption's authors; this document does not invent a new derivation.)
- Once a member's effective return with epoch E is applied, messages from that member under an epoch below E are
  refused at once, with no 24-hour grace. Other members' pre-return generations keep their usual 24
  hours.
- **Rotation (Q3).** Every continuing member rotates their own sending key when they **apply another
  member's effective return**. The signed return in the log is the evidence. Rotation follows the removal
  schedule of group encryption section 3.9. A member's own device epoch does not change.
  **Changed in v1.5 (8 December 2026, answering check A1):** the hand-over a member sends **because** it applied another
  member's effective return is a **justified** one (kind 1), and its list of governance events answered (the field
  `YGH1` and `YGH2` already carry: "each event hash answered") **names that return's event hash**. Group encryption 3.6
  already says a justified hand-over names the events it answers so that receivers can check the reason; the signed return in
  the log is the evidence here, as above. This is what lets a returning phone see which members have applied its return
  (section 10.3.4). It adds no field and no byte. (`YGH2`'s own return-hash field names the **sender's own** return, so it
  cannot carry this.) The stage 3 build sends these hand-overs with an empty list, so this is a change to its behaviour.
  **Changed in v1.6 (8 December 2026, answering check B3).** The list is **stored with the key generation** it belongs to, in
  the engine's encrypted store, and every later send of that generation (a resend to a session made later, a retry, a restart)
  **resends the saved list**; it is never rebuilt empty. This applies to a generation made when **no session exists yet**, which
  stage 3's `rotate_own_key` currently makes with an empty list. The wire list is capped at 16 (group encryption 5a), and **the cap
  is not enlarged and no rotation is added outside the agreed limits.** When return reasons are folded into one rotation (the
  once-an-hour rule above) and **more than 16** returns are outstanding, the list names 16 and the members whose return is not
  named are simply **not shown** by that hand-over: the old keys for those returns stay held, never released early (section
  10.3.4). That is the stated conservative outcome, and it is tested. A generation that has been refused or superseded **gains no
  effect** from carrying an answered list.
- **When the effective return changes** (Changed in v1.2, answering check A9). Receivers can see returns in
  different orders, so the effective return at one receiver can change when a later event arrives: a higher epoch,
  an equal epoch with a lower hash, or a term change. This is the **rotation evidence**: the two signed returns in the log
  and the deterministic rule above, which every receiver evaluates the same way. On such a change the receiver:
  drops the old return's address material, retained keys and mark; applies the new return exactly as a first
  return (replace bundle and inbox key, session order below, resynchronise); refuses messages under the old
  return's distribution IDs **at once, with no 24-hour grace** (as for a lower epoch); and rotates its own
  sending key. To bound the cost of one hostile identity key signing many returns, a receiver rotates **at most once per
  hour per member**, folding changes inside that hour into one rotation that uses the effective return at the time. This
  does not stop an identity-key holder (section 11.4); it only bounds the work. The hour is Claude's proposal for review.
- **Equal-epoch returns, in plain steps.** Two valid, eligible returns R1 and R2 with the same epoch; R1 has
  the lower hash and so wins everywhere. A receiver that has only seen R2 accepts hand-overs naming R2. When R1
  arrives it becomes effective, the receiver rotates as above and drops R2's mark. A hand-over naming R2 now
  fails step (3) and changes nothing. A receiver that has seen both from the start never accepts a hand-over
  naming R2. In every arrival order the end state is the same: only hand-overs naming R1 are accepted and R1's mark
  is untouched by R2.
- **The trace of check A9, walked through** (Changed in v1.3). R1 and R2 are valid, term-eligible returns of one member
  with the same epoch E; R1 has the lower hash. A receiver sees R2 first and accepts a hand-over naming R2 at
  generation 1. It now holds entries under `(E, R2, 1)`: a duplicate record, an acknowledgement sent, a retained key, a
  label and an inbox identity. Then R1 arrives and becomes effective. In v1.2 these entries were keyed `(E, 1)`, so
  R1's own generation 1 hand-over would have found "already seen" and been treated as a duplicate of R2's, its
  acknowledgement could have been answered by R2's entry, and a label could have resolved to R2's key. In v1.3: (1) the receiver
  drops every `(E, R2, ·)` entry on the change; (2) even if one were left behind, R1's hand-over is looked up under
  `(E, R1, 1)`, which holds nothing, so it is not a duplicate, is accepted and acknowledged under `(E, R1, 1)`; (3) a
  replay of the R2 hand-over fails the return-hash check first and creates no entry; (4) an acknowledgement
  naming `(E, R2, 1)` arriving at the sender is ignored because R2 is not the sender's effective return; (5) a label that resolved to R2's key is
  gone, and a label for R1's generation 1 resolves only to `(E, R1, 1)`. The R2-first order and the R1-first order end in the same state.
- **Session order.** The new catch-up session with the returned member is made and its answer decrypted
  **before** the older session with that member is retired, and processing the return never retires the very session needed to answer it.

These are protocol rules, not comparison tweaks. They need the review the group request describes.

**Open question Q17:** whether v1.1 drops the v1 group rule (Q4) that ignored a member's later events
that are not causally after their return. See section 11.4.

### 10.3 The steps

1. The new phone puts each group in `returning`. It sends **nothing** to the group yet, and does
   not mark itself able to read or write.
2. For each rendezvous member (up to 8), it opens a fresh session to that member's catch-up
   bundle and sends a **catch-up piece** to that member's fallback inbox, as catch-up works
   today (group encryption section 3.11). Changed in v1.1 (A10): the first payload is **exactly the
   permitted first payload and nothing more** (the sender's current bundle and log heads). v1 appended
   the `MemberReturn` to it and said it "carries no key". That was wrong: the return carries a 32-byte
   fallback inbox key, which would be new traffic-recognition material for anyone who later obtains the
   rendezvous member's retained catch-up keys. It also cannot fit: the existing first-payload decoder
   refuses extra bytes, and a 16-parent return (2,451 bytes) plus a 16-head payload (2,304 bytes) total
   4,755 bytes before encryption and framing, over the 4,096-byte piece. The accepted exposure of the
   restricted payload is therefore **unchanged**. **Changed in v1.4 (8 December 2026):** a restored phone has no log, so
   its payload carries **zero heads** (section 10.3.2), and the answer to it is addressed to the key the record saved
   (section 10.3.1).
3. Members apply the set-up limits that already exist: the sender must be an **active member**
   (cheap check before the expensive post-quantum work). The limit of 4 new sessions a day is **per sender
   identity on each receiving phone**, shared across groups. It is not a global limit on destinations: a
   returning member can reach 127 different peers in one group without waiting, and a peer who shares
   several groups with them can reach its own allowance. Receivers also face the phone-wide limit of
   64 attempts an hour. The delay is therefore load- and topology-dependent, not "a day".
4. A member that accepts the session answers with its own bundle and log heads over it, as catch-up
   does today. **Changed in v1.4:** the answer is addressed, as every catch-up piece is (group encryption 3.11), to
   the returner's **fallback inbox** as the member's log gives it, which is the key the rejoin record saved (section
   10.3.1). **Changed in v1.5 (check B1): only there**, with no copy to a current inbox, and the same for the saved-answer replay and every
   retry. It is the inner session, made by the new phone, that only the new phone can read. **Then** the returning phone sends the `MemberReturn` as an ordinary log piece over the
   established session (one piece, 2,451 bytes at most, within the 4,096-byte piece). The inbox key
   therefore travels only inside the established session.
5. A member that receives and applies the effective return (section 10.2): replaces the bundle and inbox
   key, **retires** its older session and keys for that member (after the new session is in place), rotates
   its own sending key, resynchronises the log, and sends its **current sending key** as for a late joiner
   (sections 3.7 and 3.3 step 6 of group encryption). The returned member never receives older keys, so
   **messages sent while they were away stay unreadable** and the chat starts fresh, as the plan says.
6. The returned member's phone sends its **own new** sending key (a `YGH2` at its new epoch, naming its own return by hash, section 10.2) to each
   member that answered, as every member does after admission.
7. Until a member answers, the group shows "Waiting for members". After 7 days with no answer it
   shows "This group may have changed. Ask a member." The person can leave it.
8. **The returning store has no log.** It must authenticate a full log from genesis, bind it to its
   saved heads, and enable normal operations only once current membership is established. If every saved
   rendezvous member has restored or replaced their bundle and inbox, the saved catch-up address no longer
   works. The group then shows an honest in-person recovery path and does not promise automatic return
   (B4). **Changed in v1.4:** the log is bound to the saved heads exactly as before. The saved heads are used **only**
   for this check and as the parents of the phone's own return; they are never sent (section 10.3.2). **Changed in v1.6 (8 December
   2026, answering check A1):** the full log arrives **while the group is still `returning`**, as `YGR1` kind 3 pieces on the sessions
   the phone opened to the saved rendezvous members, so those pieces are **explicitly accepted** in that state, and held as a
   pending log until the checks above pass (section 10.3.4, "Which inner messages are accepted from it").
9. **Every other member** (Changed in v1.4, 8 December 2026). Steps 2 to 6 reach only the rendezvous members. When
   step 8 completes, the phone holds the full log and its own return is in it, and the phone then reaches every other
   active member with the catch-up that 3.11 already gives a member whose sessions are gone, as section 10.3.3
   says.

### 10.3.1 How the answer reaches a restored phone (Changed in v1.4, 8 December 2026, gap 1; changed in v1.5, 8 December 2026, A1, A2, B1, B2; changed in v1.6, 8 December 2026, B4, B5)

**The gap.** Step 2 sends the permitted first payload (bundle and heads only, review A10). In step 4 the member's answer
is a catch-up piece, so it goes to the returner's **fallback inbox** (group encryption 3.11), which the member reads from
the log: the key signed in by the returner's join request, or by their effective return. A restored phone does not have
that key. Its own return, which carries a new one, travels only after the answer (step 4), and the answer cannot reach it
before. So a real restore stalled at step 4.

**What the fallback inbox key is** (read in group encryption 3.11 and in the engine, not assumed). It is a random
32-byte value the member made for this one group. It is the **inbox key** input of the piece label, `HMAC-SHA256(inbox
key of R, "Yap piece label v1" || S's member key (32) || hour (8))[0..16]`, and of the kind `0x02` outer wrapper in which
a piece is wrapped. With it, a phone finds the pieces addressed to it and removes the outer layer. It does not open any
message: what is inside is a one-to-one libsignal message, which only the two session ends can read. It travels in the
member's signed join request (or return), so it is in the governance log, and **every member knows every other member's
fallback inbox key** (3.11). A member keeps it as long as they are a member, and a member who returns makes a new one. It is
not a signing key and not a message key. Version 1.3 saved the **rendezvous members'** fallback keys (so the restored phone
can address them) and not the person's **own**, because it listed the person's inbox keys among what is not saved. That
was the omission.

**The fix, which the owner preferred.** The rejoin record carries the person's own fallback inbox key (section 3.3: 32
bytes, immediately after the own name; section 3.4: the record is at most 15,986 bytes). Nothing else is added: not a new
key, and not the **current** inbox key, which changes at every key change of the person's own and so would be out of date
within a week. The restored phone then works as follows.

1. **Restore (section 7 step 5).** The phone installs the saved key as the group's **old fallback inbox**: an inbox key the
   phone's piece-label table recognises while the group is `returning`. The table is built, as 3.11 describes, for each
   member the phone expects pieces from, and while the group is `returning` those are **only the saved rendezvous members**
   (at most 8), so the extra work is at most 8 × 27 labels. **Changed in v1.5 (answering check B5):** when the full log passes
   step 8's checks and the group stops being `returning`, the table is **expanded from the saved rendezvous members to the
   authenticated active-member list** the log gives, and for an old key to the members still outstanding (section 10.3.4). This
   expansion is a build item with its own test, not something the rendezvous records provide. The phone does **not** start using it as its own address: the
   `MemberReturn` it signs carries a **new** bundle and a **new** fallback inbox key (as `MemberReturn` already does, section
   10.2).
2. **Receiving the answer.** The member's answer in step 4 is wrapped under the old fallback inbox, so the phone finds it by
   label and removes the outer layer. The answer itself is a message inside the session **the new phone opened in step
   2**, so only the new phone can decrypt it. The old phone does not hold that session. (3.11 step 1 says a phone that
   finds a piece it cannot authenticate treats it only as a hint that the sender may need catching up. A still-running old
   phone that finds this piece would do that. That is the two-phones-for-a-while case, already accepted in sections 8 and 11.)
3. **Keeping it (Changed in v1.5, 8 December 2026, answering check A1 and the owner's decision of the same day; this replaces the
   "7 days" of v1.4).** Members that have not yet applied the return still address the old fallback. The phone therefore keeps the
   old key **until every active member has shown that it has applied the return, or has left or been removed**. There is **no
   time limit**, so an unlimited absence still works, which is what group encryption 3.11 intends ("there is no time limit on being
   away while both stay members"). Section 10.3.4 gives the exact rule, what happens with several returns in a row, what a piece
   found under an old key may and may not do, and the case that failed under the seven days. It is built from what exists: a
   member shows it has applied the return by the hand-over it sends because of it (section 10.2, rotation).
4. **The full log checks it (Changed in v1.5, answering check B2).** When the full log arrives (step 8), the phone computes the
   fallback key that the log gives for its own member key **in the state resolved at the saved heads** (the heads of the rejoin
   record), **not** in the whole log: once the phone's own new return is in the log, the whole log gives the **new** key, which
   should differ from the saved one. It compares the two. If they are equal there is nothing to do. If they differ, the phone
   records "saved key does not match the log at the saved heads" in the debug log and in the tests, **with no key bytes, and no
   hash or other value computed from a key**, and shows the person nothing as an error. A difference does not prove that an answer
   could not arrive: a member with an older or newer view addresses a different key of this person's current stay in the group.
   The phone therefore also installs, from the full log, **every earlier fallback key of its current term** that some active
   member may still use (section 10.3.4), whether or not the saved key matched. **Changed in v1.6 (8 December 2026, answering
   check B5):** "earlier" here means every key before the **current effective return's** key, not only those older than the
   backup. In the **stale-backup case** (a backup made before return R1, restored after R1, then a new return R2) the saved key is
   K0, and R1's key K1 is **newer than the saved key but older than the new effective return**; K1 is installed from the
   authenticated log like any key older than the backup, so members that applied R1 and address answers to K1 are recognised once
   the log has arrived.

**What the member sends the answer to** (Changed in v1.5, 8 December 2026, answering check B1; v1.4 said this "is what 3.11's
text says" and read "also" as "instead"). 3.11 says catch-up pieces ("resynchronisation, recovery requests and answers, and any
retry of a piece that has had no acknowledgement for 24 hours") "**also**" go to the fallback inbox. It does not say "instead",
and its natural literal reading is **in addition to** the newest current inbox. The stage 3 build queues the step 4 answer to
the **newest current inbox the member knows** for the returner and uses the fallback only when it knows none (in `catchup.rs`,
`handle_ygc1` calls `queue_piece` with `fallback_only = false`). A member that has ever received a hand-over from the old phone
knows a current inbox, so in a real group it would address the answer to the **old phone's current inbox**, which is not in the
backup (and cannot be: it changes at every key change). The fix above works only if the answer reaches the fallback inbox.

**Recorded as a clarification of group encryption 3.11, for its authors to accept: the answer to a catch-up first payload goes
only to the fallback inbox of the member who sent that payload, as the member's log gives it. There is no copy to a current
inbox.** Why fallback-only and not both: the invariant that is needed is that a valid answer to a first payload **reaches the
fallback inbox even when the responder knows a current inbox**; fallback-only gives it with no second piece of traffic and no
duplicate handling; an ordinary member always holds its own fallback inbox (3.11), so ordinary (not restored) catch-up is
unaffected; the inner session is unchanged; and the traffic-recognition exposure of catch-up answers is already stated in 3.11.
Delivery to both would also keep the invariant, but it would need the duplicate handling and the extra traffic cost stated in
section 14, and is not chosen. **The paths it covers, all of them:**

1. the **initial answer** (`YGC1` kind 2) to a first payload that is accepted;
2. the **saved-answer replay**: an exact repeat of the first payload is answered from the saved catch-up record (3.11), at most
   once an hour, and that replayed piece goes to the fallback inbox too;
3. every **retry** of (1) or (2), including the 24-hour no-acknowledgement retry of 3.11.

If only (1) were changed, losing the first answer would recreate the stall, because the replay and the retry would again go to the
current inbox. In stage 3 the initial answer and the replay both pass `fallback_only = false` today. This is a change in `endpoint/`,
a protected file, for the owner's approval in the stage 3 session. A piece the member sends to the returner **after** it has
applied the returner's return uses the address material that return gave (10.2), which the returner holds; pieces the member
sends before that, outside (1) to (3), are for the build session to trace against this rule, and the checker was asked whether
(1) to (3) are enough, and v1.6 settles that they are not (section 16, V1.5-Q4).

**Changed in v1.6 (8 December 2026, answering check B4; recorded as settled in section 16, V1.5-Q4).** Items (1) to (3) cover the
**answers**, not all catch-up traffic. The fallback-only rule for answers **sits alongside** these, and changes none of them:
- **Initial `YGC1` kind 1 set-ups and their resends stay fallback-addressed**, including the counter-initiation of the day-8 trace
  (section 10.3.4) and the handling of a chosen session. 3.11's fallback rule for **resynchronisation, recovery requests and
  unacknowledged retries** is kept as it is.
- **The build traces every pre-application path**, that is, every way the member can queue a piece to the returner **before** it has
  received and applied the returner's return, including the generic `queue_session_message` (which stage 3 calls with
  `fallback_only = false`). Each such path either goes only to the fallback inbox or is shown to need no old address. The normal path
  sends the full log after receiving and applying the return (the stage 3 receive path, `endpoint/src/engine/catchup.rs`), which
  supplies a usable new address; **that does not prove every other path is covered**, so the build adds a **routing assertion** for
  each path the trace finds that can precede application. Changing only the first answer and assuming the rest works is not
  acceptable. No new cryptographic or group policy is involved: this is build work for the separately authorised stage 3 session.

**What this exposes, said plainly** (Changed in v1.5, 8 December 2026, answering check A2: v1.4 said that a holder could see
that "an answer arrived", which the outer layer does not show).

- **Who holds the key.** (1) **Every member of the group, and anyone who has held a copy of the log**, including a removed
  member or a modified app that kept it: the key is in the signed governance log, and 3.11 already says every member knows every
  other member's inbox keys and that a removed member keeps the fallback keys they knew. The backup adds no holder in that
  class. (2) **The old phone**, which already has it. (3) **A stolen backup together with its unlock factor** (Strict or a
  place: the file and the code; Easy: the account and the old screen lock): that person is the member as far as anyone can tell,
  section 13's first row, and already holds the identity key. A stolen backup **without** its unlock factor shows nothing: it
  is sealed. (4) **The Easy plain body** while it exists on storage (sections 5.1 and 6.2), which already holds the identity key.
  (5) The new phone. Keeping the key longer (section 10.3.4) adds **no** holder to this list: the old phone and every member
  already hold it, and the new phone already holds it from the restore.
- **What a holder of the key observes.** With the key a holder computes, for a member identity S and an hour, the label of a
  piece addressed under that key (the label holds S's member key, which the log makes known to every member, and the hour), so
  they can recognise a **piece addressed under that key**, remove the outer layer, and observe that piece's **timing, its
  size, and its apparent sender: the member identity that was used to compute the label.** That is what 3.11 already says
  every member and every removed member can learn about every other member's fallback traffic.
- **What that does not show.** It does **not** prove that the piece is an answer, that anyone received it, or that S sent
  it: **anyone who holds the key can compute a label naming S and wrap any bytes under it.** Unwrapping the outer layer proves
  only that the maker knew the inbox key; the sender is decided by the inner libsignal session, as 3.11 itself says (it "proves
  only that the sender knew the inbox key, not which member it is"). A holder can therefore draw only a **traffic
  correlation** from it (a piece, of this size, at this hour, labelled for S), and any inference that it is an answer or that
  it arrived is a guess. This replaces v1.4's "an answer arrived".
- **What a holder of the key cannot read, authenticate or do.** The key alone **cannot read or authenticate the inner
  contents**: the inside is a libsignal message under keys that exist only on the two session ends, and the new phone made its
  end fresh. They cannot read earlier or later messages of the group. They can wrap a junk piece, but the receiving checks of
  3.11 (the sender must be an active member, the allowances) apply to it as to any piece, and a piece that does not pass
  libsignal creates nothing (a piece that cannot be authenticated is only a hint, 3.11 step 1). **Qualification:** a holder of
  an **unlocked backup** (the stolen backup with its unlock factor, or the Easy plain body) also holds the **identity private
  key**. That holder can sign as the member and start sessions as them, which is not a property of this key; section 13's first
  row already accepts it.
- **Where the person is.** The address alone does not reveal where the person is, because every nearby phone receives a last copy
  (3.11). That is **narrower** than saying a holder cannot locate the person: other observations (which envelopes a phone has seen,
  re-offering; local mesh v3.1 section 1.4) still apply, and 3.11 says so.
- **How long it matters** (changed in v1.5). The key stops being used to address the person once a member applies the return, which
  brings a new one. The phone keeps listening on the old key only for as long as some active member has not shown that it applied the
  return (section 10.3.4); after that the key is deleted. A holder can still recognise **past or lingering** traffic addressed
  under it, as for any member's replaced key.
- It is added to section 13 as a stated limit. It is **not** a new class of secret: it is an existing member-known key that a restore
  now keeps for its owner. A backup nevertheless adds **another retained copy** of it, which is exposed to whoever gains that copy
  (a sealed backup alone discloses nothing).

**If this fix did not work** (the alternatives, so the reviewer can judge). (a) A **new key in the first payload** (the returner
sends its new inbox key and bundle with step 2): rejected by review A10, because the first payload may carry only the bundle and
heads, to keep what a later thief of catch-up keys can open as small as it is. (b) **Return before the answer** (the return goes
first, so members learn the new fallback): rejected by A10 too, because the return carries a 32-byte inbox key and cannot fit with
the first payload in one piece. (c) **Nothing simpler exists in the group design.** The group design assumes a member who fell behind
still holds its fallback key (3.11: "a member who fell behind still holds its fallback inbox"). A restore is the one case where it does
not, and the case 3.11 lists for failure ("a phone lost its catch-up keys (a reset)") ends in "ask to be re-invited". The one thing the
group design offers a restored phone is the in-person route (10.5), which does not need the key from a backup, because it can read the
key out of the log the sponsor sends (section 10.3.3).

### 10.3.2 A restored phone sends zero heads (Changed in v1.4, 8 December 2026, gap 2)

A restored phone has no log, so it has no heads to offer. **Rule:** its first payload (`YGC1` kind 1, group encryption
5a) carries a **head count of 0** and no heads, and **nothing else changes**: tag 4, kind 1, bundle length 2, bundle 1,784, count 1,
so the body is **exactly 1,792 bytes**. The saved heads in the record are **not** sent. They stay on the phone and are used only to
check the full log (step 8) and as the parents of its own return (10.2). **Checked against the engine, not assumed:**

- **The decoder accepts zero heads.** `YGC1`'s structure check refuses a count above `MAX_PARENTS` (16) and a body that is not exactly
  `32 × count` bytes longer than the count byte; it does not require a minimum, so a count of 0 with nothing after it passes.
  The encoder accepts an empty list the same way.
- **The member answers with the full log from genesis.** The member keeps the first payload's heads (here none) and, when the
  returner's return arrives (step 4), sends the events the returner lacks, judged from those heads: every event that is not one of them
  or an ancestor of one. With no heads that is **every event, parents first**, in replies of at most 16 events (3.11, `YGR1` kind 3).
  This is the same operation a sponsor already uses to welcome a newcomer (group encryption 3.3 step 5, "the full governance log from
  the group's first event"), which the engine calls with an empty head list. Nothing new is needed on the member's side.
- **The cost, stated.** Each answering member sends the whole log, and the returner may open up to 8 sessions, so a large group's
  log (section 3.1: up to several megabytes) can arrive up to 8 times. The returner stops treating a group as `returning` when
  the first complete log passes step 8's checks, and drops the rest as duplicates under the log's own rules. Whether to ask the
  other rendezvous members to stop sending sooner is a build optimisation, not a rule here.
- **A zero-head payload gives a member nothing it did not have.** The sender must already be an active member (the cheap check of
  3.11 runs before any of this), and an active member may read the whole log.
- **The heads in the answer are unchanged.** The member's own answer (`YGC1` kind 2) carries its heads as today. The returner does
  not use them to ask for less: it has nothing, so it takes the log.

### 10.3.3 How the return reaches every member, in person or by backup (Changed in v1.4, 8 December 2026, gap 3)

**The gap.** Steps 2 to 6 reach the rendezvous members only (at most 8). In a group of 128, the other 119 or more learn nothing. For
the in-person route (10.5) the sponsor receives the return over the pairing session, and the same question arises for every member
who is not the sponsor.

**How log events normally reach every member** (read in GROUP_MECHANICS and group encryption). There is no broadcast service. Four
existing mechanisms carry an event:

1. The author sends their own events to the group as a **group message under their sending key** (`YGM1` kind 3; group encryption
   3.5; GROUP_MECHANICS 3: "broadcast through the room, including across the mesh as peers reconnect"). This reaches a member
   only if the member holds the author's current sending key.
2. **Resynchronisation and catch-up** (3.7, 3.11): when two members first hear from each other after a gap, each sends the other the
   events it lacks, judged from log heads, over their one-to-one session. This carries **any** event, whoever authored it
   (GROUP_MECHANICS 8: "Governance changes and statuses must be propagated as connectivity returns").
3. **A sponsor's welcome** (3.3 step 5) and the newcomer's sessions to every member (3.3 step 6): the newcomer opens a session to every
   member and hands over its key.
4. **A hand-over naming a return the receiver has not seen** is held, and the log is asked for it (section 10.2).

**Rule.** The return reaches every member by the **same route as steps 2 to 6, for every active member, not only the rendezvous
members**, using mechanisms 2 to 4 and no new one:

- When step 8 completes, the phone has the full log and its own return is in it. It then treats every other active member with whom it
  has no session as a member whose sessions are gone, and opens the catch-up of 3.11 to each, from the catch-up bundle and fallback
  inbox the **log** gives for that member (the log is now in hand). The first payload carries the phone's **real heads** now (it has a
  log), no longer zero. The member's answer comes back to the old fallback inbox, which the phone still holds until that member has shown
  the return (section 10.3.4; changed in v1.5, it was "for 7 days"). The phone then sends its return as an ordinary log piece over the session, as step 4 does, and every
  later step (5 and 6) follows. The receivers' set-up limits (4 new sessions a day per sender identity, 64 attempts an hour, step 3)
  apply as before and make the spread **load-dependent, not immediate**.
- A member does not have to hear from the returner directly. A member that has applied the return gives it, like any other event, to
  any member that asks for the events it lacks (mechanism 2). So the rendezvous members, and for the in-person route the sponsor,
  pass it on at their next catch-up with others, with no new rule.
- Once a member holds the returner's new key (step 6), the returner's later events reach it by mechanism 1 as for any member.
- A member that is **offline** hears when it next resynchronises with anyone who has applied the return, **or when it next meets the
  returner**. **Changed in v1.5 (8 December 2026, answering check A1).** The returner's own catch-up retries last 7 days (hourly, as
  step 2's do, and step 7's "ask a member" point). That is a bandwidth bound, **not** the availability limit: the returner keeps the
  old fallback inbox until the member has shown the return (section 10.3.4), so a member that was away for longer reaches the
  returner by its own set-up, and the trace that stalled under v1.4's seven days (day 8, the member and the returner meeting alone)
  works.

**What stays as a stated limit, not invented** (Changed in v1.5: the question about the 7 days is closed by section 10.3.4). No
existing mechanism **pushes** an event from a member who has no session with the others (the sponsor does not forward a return it
received; nothing makes a member relay another member's event unasked). A member that never meets the returner or anyone who has
applied the return is not told until it does. Nothing now expires in the meantime, so **meeting is enough**. This document adds no
sponsor forwarding. While members are outstanding the group's status is "Waiting for members" in the sense of section 10.3.4.

**Key change on a return (Q3, accepted).** Every member changing their sending key on a return
(with no removed party) is what stops the **old phone** reading group messages from then on. It
costs a full set of hand-overs, as a removal does (group encryption section 3.9: about 16,000 in
a full group of 128).

### 10.3.4 How long the old fallback inbox is kept (Changed in v1.5, 8 December 2026, answering check A1; changed in v1.6, 8 December 2026, A1, B1 to B3, V1.5-Q3)

**The decision.** Owner, 8 December 2026: **the restored phone keeps listening on its old fallback inbox until every current
member has heard of its return.** This replaces the fixed seven days of v1.4, which the check showed could strand a member who
stays away longer. It is built from data that already exists, and **no new field, key or mechanism is added**.

**The trace that failed under the seven days, and now works.** E returns through A on day 0. D is offline and still knows E's
previous fallback key and catch-up bundle. Under v1.4 E deleted the old key on day 7. On day 8, D and E meet without A or any
member that has applied the return. D's set-up went to an address E no longer recognised, so even the unreadable-piece hint
never fired, and ordinary group traffic could not repair it because D lacks E's new sending key. Now, on day 8 (or day 800):
1. D's catch-up set-up goes, as D's log says, to E's **old** fallback inbox. E still listens there, because D has not shown the
   return. E finds the piece by label (D is an outstanding member, below) and removes the outer layer.
2. The set-up is built to the bundle E replaced, so E cannot read it. As 3.11 step 1 says, E treats it **only as a hint** that D
   may need catching up (it is subject to the same cheap active-member check and allowances as at any inbox).
3. E, which holds the full log, opens a fresh session to D's catch-up bundle and sends D a catch-up piece with its real heads to D's
   own fallback inbox, which D still holds. D can always read it (its catch-up pre-keys are kept) and replies. D's answer goes, as
   D's log says, to E's old fallback inbox, which E still listens on, and E reads it in the session E opened.
4. D and E resynchronise as any two members who meet after a gap do (3.7, 3.11; mechanism 2 of section 10.3.3): E sends D the
   events D lacks, the return among them. D applies the return, replaces E's bundle and key, rotates its own sending key, and
   sends E a hand-over that names the return (below). E records that D has shown the return. If D was the last one outstanding,
   E deletes the old key. Nothing here depends on A or on a retry of E's still running.

**What counts as "shown".** Every member that applies an effective return rotates its own sending key and sends the new
generation (10.2, rotation, Q3). Group encryption 3.6 says that a justified hand-over names the governance events it answers,
and 10.2 now requires the hand-over sent because of a return to be **justified (kind 1) and to name that return's event hash** in
the list `YGH1` and `YGH2` already have ("each event hash answered"). **This is the data the decision builds on.** (The owner's
decision speaks of a `YGH2` that names the return's hash. `YGH2`'s own return-hash field names the **sender's own** return, so it
cannot say "I have applied E's"; the answered list is the field that exists for naming the event a key change answers. The v1.5 checker
agreed this reading, recorded as settled in section 16 (V1.5-Q1; changed in v1.6).) A returner records a showing only when the hand-over arrives over an authenticated
session from an **active member**, passes the checks of 10.2 for that hand-over, and names the hash of a return **of the
returner's own member key in its current term**. A hand-over naming anything else shows nothing. A hand-over that is re-sent to a
session made later carries the answered list of the generation it re-sends. If a later generation (a weekly one, which names no
event) replaces it before a session exists, the member is not shown, and the phone **keeps the key longer, never shorter**.
**Changed in v1.6 (8 December 2026, answering check B2 and B3).** A showing belongs to the **authenticated member and the
membership term** that supplied it, and is **not carried into a later counted stay** of the same identity. The answered list is
**stored with its generation and resent with it** (section 10.2, v1.6), so that a hand-over re-sent to a session made later still
names the returns; with more than 16 returns folded into one rotation only 16 are named, and a member whose return is not named
**stays unshown and its key stays held**. That is conservative and is not proof the member was offline: a weekly replacement can
already lose this evidence and keep a key indefinitely even when a member did hear of the return, as stated above. A showing is
**an authenticated claim from a member**, not remote proof that a modified app applied the return. An exact ciphertext replay still
passes through libsignal's own replay handling, and a hand-over for a generation already refused or superseded **gains no effect**
because it contains an answered list.

**The rule for one return.** Let R be the return the phone authored and K the fallback key it replaced: the saved key (backup
route) or the key the log gives (in-person route). The phone keeps K until **every counted member is settled**.
- **Counted members** are the active members of the current resolved state, other than the phone's own member, **except** a
  member whose current term began after R, that is, for whom R is an **ancestor of the event that admitted them** (their sponsor's
  log gave them R's keys; decided from the log's parent links, as 10.2 already does for ancestry). A member admitted concurrently
  with R, or earlier, is counted.
- A counted member is **settled** when it has **shown R or a later return of the phone's member** ("later" in the order of 10.2:
  higher epoch, equal epochs the lower hash), **or** it has left or been removed in the resolved state. A member that left and was
  admitted again after R is not counted (its new term began after R).
- **Changed in v1.6 (8 December 2026, answering check B1): retirement is a calculation from the current resolved log, not a one-way
  counter.** "Counted", "settled" and "outstanding" are **recomputed whenever the log changes**, not only when a showing arrives.
  The phone may therefore learn, after it has settled every member it then knew and stopped listening on K, of an admission that
  is **concurrent** with R (not a descendant of it). That member is **counted**, may still address K, and so **K and that member's
  labels are reinstated from the signed log**: deleting the receiving index must never mean K can never be installed again. A
  **re-admission** is judged by the **new admission event and the current membership term**, never by the identity's first
  admission, and the showings of an earlier stay are not carried into it. The same applies to a return that **wins an equal-epoch
  comparison** later: it can add keys. No new retention policy is needed: the predicate above already decides the result from the
  state at hand.
- When the last counted member is settled the phone deletes K, in the same store transaction that records that showing or that
  departure. **Changed in v1.6 (answering check B2):** recording a showing and removing the last outstanding entry are **one atomic
  step**, and a crash between any two parts recovers to a state from which the same result follows (the key is deleted once, or kept
  longer, never lost while a counted member is outstanding). **There is no time limit.** An active member who never returns to the group, but never leaves, keeps K alive until
  the group's ordinary rules remove them; this specification adds no rule that forces it.
- The set of outstanding members and K are kept in the engine's encrypted store and survive a restart. They are **not** in any
  backup. They are deleted when the phone leaves the group, is removed from it, or the group's data is erased.
- **Recognition is only for outstanding members.** For K the phone computes labels only for members still outstanding (at most
  27 hours of labels each, as in 10.3.1 item 1), not for every member. A piece under K from a settled member is not recognised
  and is dropped, which costs that member a repeat under the new key.

**Several returns in a row.** A member's keys in one term are K0 (given by the admission), K1 (the return R1), and so on to the
current one. A stale member may still know any of them, so the phone keeps **every older key that some counted member may still
use**, and applies **the same test to each**. For K_i, the key that R_{i+1} replaced: the counted members are those for whom R_{i+1}
is not an ancestor of their admission, and a member is settled for K_i when it has shown **any return later than R_i** (R_{i+1} or
later), or has left or been removed. So a showing of the newest return settles the member for **every** older key, and a member who
showed only R1 is settled for K0 and still outstanding for K1. Older keys go first: K0 can never outlive K1, because "later than
R_0" is a weaker test than "later than R_1". Where the older keys come from: the saved key is the one the previous phone held, which
is the one the backup made at that point carries (10.3.1). The still older keys are **not** in the backup. They are in the signed
log (the admission and each earlier return of this member in its term, read the way the engine already reads the admission key), so
the phone installs them **when the full log arrives** (10.3.1 item 4) and not before. The showings recorded by the previous phone
are not carried over: the new phone starts with none. **Changed in v1.6 (8 December 2026, answering check B2):** v1.5 said "every key
waits for a fresh showing of the new return or a later one", which disagreed with the per-key test above. The **per-key predicate
applies unchanged**: a showing received **after** the restore settles a key if it satisfies that key's own test (a valid showing of
R1 settles K0 even when the phone's newest return is R2; a showing of R2 settles K0 and K1), and a restored store **does not
pretend** that every later showing refers to R2. What the restore loses is only the showings the previous phone had recorded, so
every member starts outstanding for every key and waits for a showing that satisfies that key. The keys come from the admission
or genesis and from every eligible return of the phone's member in its **current term**, **including an equal-epoch losing return
that was previously effective at a peer** (a peer still using its fallback is covered; the deterministic order of 10.2 is **not**
causal ancestry and is not used to drop it). Losing evidence can only delay a deletion, never bring it forward. **Decided from existing data:** yes. **Not
decided from existing data, and now a stated limit (section 16, V1.5-Q3):** before the full log arrives, the phone holds only the saved key,
so a rendezvous member that has **not** applied the previous return addresses its answer to an even older key, which the phone does
not hold yet, and that answer cannot be read. Other rendezvous members (those that know the saved key) are not affected.
**Changed in v1.6 (8 December 2026, V1.5-Q3, settled in section 16).** The writer **prefers** rendezvous members **known to have
shown its latest return** (section 3.3), which improves the chance but does not guarantee it. The limit has **two sides**, and both
are stated: (1) a restore holding only the **newer** key K1 cannot read the answer of a rendezvous member that still addresses K0;
(2) an **older backup** holding K0 cannot read the answer of a member that already uses K1 (below). Installing the other keys from
the full log helps only **after** some usable route has delivered that log. If **every** available rendezvous member addresses a key
the restore lacks, **automatic bootstrap can fail**, and **in-person recovery (section 10.5) remains necessary**. This is a
failure of automatic recovery, not merely a slower one.

**What a piece found under an old key can do, and cannot.** Recognising a piece under an old key lets the phone **find it and
unwrap the outer layer, nothing more**.
- It never restores **old sender keys**, the old phone's current inbox, its label key, its sessions or any of its state. Those stay
  retired by the key change at the return (10.2). The old key is a **receiving address**, not a credential of the old phone.
- It never bypasses the checks that decide what the piece's content may do. The inner message must still authenticate in a libsignal
  session with an **active member**; a hand-over inside it is judged by 10.2 (the return hash, the named return's validity,
  term-eligibility and its being the sender's effective return, and the epoch floor); the **epoch, membership-term and effective-return
  checks** apply as to a piece addressed to the new inbox, and the 3.11 allowances and the cheap active-member check run before any
  expensive work. A message that does not authenticate is **only a hint** (3.11 step 1).
- **Which inner messages are accepted from it (Changed in v1.6, 8 December 2026, answering check A1; this replaces v1.5's "only the
  answers while `returning`", which blocked the full log the phone needs in order to stop being `returning`).** The same set at the
  old key and at the new fallback key, and no wider.
  - **While the group is `returning`**, on the **established sessions the phone itself opened to the saved rendezvous members**
    (10.3 steps 2 to 4), the phone accepts exactly **two** inner kinds: (a) the member's **answer** (`YGC1` kind 2), and (b) the
    **authenticated full-log replies** (`YGR1` kind 3 pieces) the member sends after it has applied the return, which step 8 needs
    for bootstrap. These are different kinds and are handled as different kinds (the stage 3 receive path already tells `Body3::Log`
    from `Body3::Ygc1`). Nothing else is accepted while `returning`: no first payload, no resynchronisation request, no piece on a
    session the phone did not open, and nothing from a member who is not a saved rendezvous member.
  - **What is checked on a log piece.** The reply must match the group and the sender of the piece (as the stage 3 path checks);
    each event in it is validated by the log's own rules (signature, parents, membership) and **the transporting member need not be
    its author**: a log piece may carry **other authors' validated events**, since a full log necessarily does. The events build a
    **pending** log. Normal operations stay off until step 8's checks pass: the full log from genesis, the **saved-head binding**
    (every saved head is present) and the **membership checks** that establish the current active members. Only then does the group
    stop being `returning`, the phone's own return is in the log, and key exchange follows (10.3 steps 5 and 6).
  - **Hand-overs that arrive before the log is complete** keep the **existing holding and validation behaviour** of 10.2 (a hand-over
    naming a return not yet in the log is held, 24 hours and 4 per member, and the log is asked for it) and are **not lost** and
    **not applied** until the group has been promoted. This section adds no new holding rule.
  - **The 'sender's own state' limit applies to hand-overs only.** A hand-over read from a sender concerns that sender's own sending
    key and nothing else. It is **not** a limit on log pieces, which may carry events by any author.
  - **After promotion**, the phone accepts the catch-up inner kinds of group encryption 5a (a first payload, an answer,
    resynchronisation and log pieces) and the sender's **own** hand-overs, as before. Nothing that concerns the phone's own sending
    keys is read from an old key.
  - **This is a correction to the allow-list and not a widening of entitlement:** the first payload is unchanged (zero heads, 1,792
    bytes, section 10.3.2), nothing more is sent in it, and a member receives nothing it was not already entitled to.
  - The test is parametrised so that the same piece addressed under an old key and under the new fallback key gives the same result,
    and it includes a **multi-piece full log received while `returning`**, then promotion and key exchange (section 14).

**What it costs, said plainly.** The old key is held already by the old phone and by every member and every holder of the log
(10.3.1). **Keeping it adds no new holder.** What it costs is **time and work**: the key stays recognisable on the air to those same
holders for as long as it is kept (so for as long as a member stays outstanding, which may be indefinitely), and the phone does the
extra label work for outstanding members for that long. The seven days of v1.4 bounded both; this rule does not, by the owner's
choice. (The longer retention does not enlarge the exposure statement of 10.3.1, which is about what a holder of the key can see.)

**The status stays honest.** The set of outstanding members is what the group's "Waiting for members" status stands for once the
group is no longer `returning`. That status must be **representable after the group leaves `returning`** and is never shown as a
success while the set is not empty (what the screen says is UI work). A new group state is not needed for it.

**What the phone's own retries are, and are not.** The phone's own catch-up to the other members (10.3.3) is retried hourly for 7
days, like step 2. That is a **bandwidth bound, not the availability limit**: after it ends, a member that is still outstanding
reaches the phone by **its own** set-up to the old key, as in the trace above.

**A backup older than the latest return** (check B2, as a stated limit). The saved key is the one the log gave **at the heads the
backup saved**. If the person returned **after** that backup (say R1) and then restores from it, members that have applied R1
address answers to R1's key, which the stale backup does not hold. Those answers cannot be read until the full log arrives and the
phone installs R1's key from it (10.3.1 item 4). Members that have **not** applied R1 still address the saved key and work. This is
a limit of an old backup, stated and tested, not a failure of the rule. **Changed in v1.6 (8 December 2026, V1.5-Q3, settled in
section 16):** after a **successful return** (the group has been promoted and its keys exchanged), the app **prompts the person to
make a fresh backup**. It is a **prompt only**: nothing is written automatically by this rule, and a backup the person has already
scheduled is not changed by it. It does not promise that an old backup is refreshed. It is a **product item for stage 4**
(section 17), with wording left to UI work. The other side of the limit is stated too: a restore from an **older** backup holding K0
cannot read an answer from a member that already uses K1, and a restore from a **newer** backup holding only K1 cannot read the
answer of a member still addressing K0; **in-person recovery stays available** for both.

### 10.4 A returning member, a stranger, and a stolen copy

| Who | Outcome |
| --- | --- |
| The same person's restored phone | Signs `MemberReturn` as an active member. Accepted. |
| A stranger who copied the group ID | Cannot sign as any active member. Their set-up is refused by the cheap membership check, before any expensive work. The group ID is not secret and gives nothing. |
| A removed or departed member | Their identity is not active. The event is ignored and no key is handed over. They return only by a new proposal (GROUP_MECHANICS section 5). |
| Someone holding a stolen backup **and its code** | Is the member, as far as anyone can tell (section 13). |
| Someone holding only the stolen group rejoin record | Learns up to 8 members' identity keys and bundles. Cannot sign. |

### 10.5 The group opt-out: `BackupPolicy`

**Decided (plan):** a group can say "members can't back up this group", set by admins, and in a
collective by anyone. **Planner's reading, needs the owner's confirmation:** that this follows
the same authority as editing the group's info (GROUP_MECHANICS section 2a: in a normal group any admin
including the SuperAdmin; in a collective any member), and the same clash rule (latest in the
log order wins; the SuperAdmin beats other admins).

**Proposed:** a new signed event **`BackupPolicy { members_may_back_up: bool }`** with the same
authority, ordering and clash rule as `GroupInfo`. It is a separate event, not a field in
`GroupInfo`, so that a name edit made by another admin during a split cannot silently turn the
flag back (a `GroupInfo` record is whole: the winner decides everything).

- The default is **on** (members may back up). The creation screen does not ask.
- The flag appears in the group details: "Members can't back up this group", and a
  chat line is added when it changes, like the other group changes.
- **What an honest phone does:** leaves the group out of its own backups, and removes it from the
  next one it writes (Strict, a place and Easy), with the notice "Yap handed Android a new
  backup without this group".
- **What it cannot do:** erase a backup that already holds the group, or stop a modified
  app. The screen says so. The flag is a rule that honest software follows. It is not a lock.
- **A returning member of an opted-out group** has no rejoin record. They are still an
  active member, so the ordinary new-proposal route does not fit (the identity is already
  in). The proposed route is the **in-person invitation of group encryption section 3.3**, with
  one change: when the sponsor's phone sees that the joiner's identity is **already an active
  member**, it does not propose an admission. It sends the joiner the log over the session
  and lets the joiner author a `MemberReturn`. This is **Open question Q5**; the other route
  is to have the member removed and proposed again, which is heavier and shows the group a
  removal.
  **Changed in v1.4 (8 December 2026, gap 3): the steps, and how the other members learn.** The sponsor is one
  member. The route is:
  1. The returner scans the sponsor's invitation in person (3.3 steps 1 and 2), and makes a **fresh bundle and fresh
     fallback inbox key** for the join request it would have signed, as any joiner does. The sponsor sees the identity is
     already an active member, proposes nothing, and sends the full log over the pairing session, **exactly as it does for a
     newcomer** (3.3 step 5; no heads are known, which is the zero-head case of section 10.3.2).
  2. The returner reads its **old fallback inbox key out of that log**: the key the log gives for its own member key (the
     effective return's, else the admission's, section 3.3). This is the same key a backup would have carried (section 10.3.1), and
     here the log supplies it, so **no backup field is needed**. The phone installs it as the group's old fallback inbox, kept
     until every active member has shown the return (section 10.3.4; changed in v1.5, it was "for 7 days"). **Changed in v1.5
     (check B5):** the log gives the key for **its own resolved state**. That equals what a backup made at that same state would
     carry, and not necessarily what an **older** backup, made before another return, would have carried. The phone also installs from
     the log every earlier fallback key of its term that some member may still use (10.3.4). The route is the same in **both pairing
     orders** (the returner scans first, or the sponsor scans first). The pairing session is kept alive while the phone installs
     the group session from the log, and **no admission is sent** in either order.
  3. The returner authors the `MemberReturn`, citing the log's heads as parents, carrying the **fresh** bundle and fresh fallback
     inbox key of step 1 and its own device epoch (the epoch of a restored identity is above 0; an identity at epoch 0 has nothing to
     return from). It gives the return to the sponsor over the pairing session. The sponsor applies it as any member does
     (10.3 step 5).
  4. **The other members** learn it as section 10.3.3 says, by the same mechanisms and no other: the returner opens the catch-up of
     3.11 to every other active member from the log, receives each answer at the old fallback inbox, and sends the return over each
     session; and any member that has applied the return passes it to members that ask for the events they lack, the sponsor
     included. Nothing is added for the in-person route except that the log, not a backup record, supplies the old fallback key
     and the member list.
  5. The opted-out group stays out of every backup. The route does not need the group to be in one.

## 11. The old phone

**Changed in v1.1 (7 December 2026, answering review A6 and A8).**

### 11.1 What friends and groups do

- **Friends:** after a valid notice (section 9.4) they have retired the old session and address
  all new messages to the new phone only. How they then notice traffic from the old phone is
  section 11.2. It is **not** by hint: ordinary messages carry fresh random hints, so a retired hint is
  never seen again, and the tombstone lookup in v1 could not work.
- **Groups:** members refuse the returned member's older epoch (section 10.2). The old phone's
  messages under an older epoch are refused.

### 11.2 How the old phone itself learns

It may be off, lost or in a drawer. If it comes back and is in use:

1. **A friend recognises obsolete traffic from a contact.** The friend's phone keeps a **tombstone** per
   contact for 30 days after accepting a notice (the epoch and the date). Both phones still hold the pair
   secret, so the old phone's messages pass the labels and the outer layer. When a message passes the outer
   layer for a contact with a live tombstone, the phone tries the inner message against the **one**
   current session of that contact. It never makes a session from it, and never reads a bootstrap from
   it other than one that matches row 5 of section 9.4. If the inner decryption fails, that counts as
   obsolete traffic. At most **8 failed inner decryptions per contact per hour** are attempted, charged
   before the work. Beyond that the message is dropped without inner work. Each such failure may
   send **one kind 3** to that contact, at most once per 24 hours, wrapped under the current week
   (section 9.1). The new phone may receive that too (for example after a desynchronised ratchet). It
   ignores it, since the epoch is not greater than its own.
2. **Checking a kind 3** (the old phone, in this order): the outer layer opens; length exactly 1,939;
   tag and kind; the embedded 1,934-byte notice names a **recipient equal to the stored identity of
   the contact that wrapped it**; its signature verifies under **this phone's own identity key**;
   the bundle verifies and is purpose 3; `created` is within 30 days before and 2 days after the working
   time; and its epoch is **greater than this phone's own**. At most 4 kind 3 attempts per contact per
   day are charged durably before the signature work. The outer secret alone is not proof of a restore;
   the signature is. The friend cannot invent a notice, only replay a real one, and replay is harmless
   since the old phone acts only on a greater epoch.
3. **A group** delivers the return to the old phone as part of the log, if it can still receive it (it
   cannot, after the key change in section 10.2, which is why Q3 matters).
4. **Limits, stated:** a phone that stays offline longer than the tombstone period is not told;
   a friend who is not in the backup never learns; and a group whose new keys the old phone cannot receive
   delivers nothing to it.

### 11.3 What the old phone does (Proposed)

On a valid notice with a greater epoch, the engine enters **`moved`**, persisted so it
survives a restart:

- it stops sending and receiving as this identity (every send, receive, pairing and group op
  is refused);
- the app shows "Yap is now on another phone. This phone is no longer this person's Yap."
  and offers **Erase this phone's Yap data** (the existing reset);
- it does **not** wipe itself without being asked (Q6, accepted). Automatic wiping
  would let anyone holding a stolen backup and code wipe the real person's working phone by
  sending a notice. Locking gives them the same power to **lock** it, which is already part of the
  threat in section 13.

### 11.4 If the old phone keeps sending (Q17: owner chose option 1, 7 December 2026)

- To a friend that has retired it: the failed inner decryption of section 11.2, which may send one
  kind 3.
- To a group, after the key change: its sending key is refused (a lower epoch), and it cannot
  read the new keys.
- **Authoring governance events** as the member is the part the above does not stop. The old
  phone holds the identity key, so its signed events are valid by signature and by the rules.
  v1's Q4 proposed ignoring any event by a member that is not the latest `MemberReturn`, its ancestor
  or its descendant. The review found two faults:
  1. **It can undo governance.** Take backup heads H, then a valid `Leave` L by member M. M restores from that
     backup and signs a return R with parents H. L is neither an ancestor nor a descendant of R, so L is
     ignored, and R passes the parent check. M, who left, is back. A sponsor's admission or a decisive
     vote can disappear in the same way, leaving other authors' events relying on state that is gone.
  2. **It does not stop a hostile old phone.** That phone holds the same identity key. It can cite R as an
     ancestor, or author its own higher-epoch return, and pass the ancestry test. Ancestry is not device
     authentication.
  Proposed for v1.1: **Q4 is withdrawn** (Q17, option 1). No event is ignored merely for being made on an old
  phone, and `MemberReturn` changes no governance state (section 10.2). An honest old phone locks on
  hearing of the move. An old phone that has not heard acts as the member, like any member, under the
  group's ordinary rules. A hostile one is a stolen identity (section 13). Option 2 holds the feature until a
  reviewed governance specification says which effects may be undone.

**The honest summary for the screen and for the owner:** "the old phone stops working" is a
property of honest software and of the friends and members who follow the epoch. It is **not**
a promise against someone who holds the old phone **and** its unlocked Yap data. A person who
has lost a phone to someone hostile should treat the identity as compromised: leave groups and
start a new identity.

## 12. Phone to phone

**Decided:** the new phone shows a QR, the old phone scans it and confirms on screen, the same
contents a backup holds are sent encrypted to a one-time key, and the old phone then stops
working as this person. It works whatever the backup setting. It is built last.

### 12.1 No change to the protected mesh code (Proposed)

The existing local transport (`LocalMesh.kt`, `MeshHub.kt`, `MeshService.kt`, `MeshBluetooth.kt`,
`MeshWifi*.kt`) carries pairing and messages. A transfer does **not** use it. It opens its own
short-lived TCP connection with a new class (`PhoneTransfer.kt`, a screen-side file) and
asks the engine for the handshake and the transfer operations. The engine, `native/` and the
bridge are protected, so those operations need approval, but **no mesh file is edited**.
If a reviewer or the owner would rather reuse the mesh link, that edit would need its own approval.

Two ways to reach the other phone, both standard Android APIs, neither in the mesh code:

1. **Same Wi-Fi network** (`transport 1`): the new phone listens on a port on its Wi-Fi address and
   the QR holds the address and port. This fails on a network with **client isolation** (many
   guest and public networks).
2. **A local-only hotspot** (`transport 2`): the new phone starts a local-only hotspot and the QR holds
   its name and the one-time passphrase Android made; the old phone joins it with a
   specific-network request that the system asks the person to approve (Android 10 and later). The hotspot
   passphrase is only the road: the secrecy comes from the Noise key below.

Permissions the hotspot path may need (nearby Wi-Fi devices or location, and a change to the Wi-Fi
state) would go in the manifest, which is protected and needs approval. This is **Open question
Q12**; the first version could be transport 1 only.

### 12.2 The QR: `YTR1`

All integers big-endian. Text form `yap:t1:` then base64url without padding.

| Field | Bytes | Rule |
| --- | --- | --- |
| tag `YTR1` | 4 | |
| version | 1 | `1` |
| transport | 1 | `1` same network, `2` hotspot |
| attempt nonce | 16 | random |
| expires (ms) | 8 | at most 10 minutes after creation |
| one-time key | 32 | random, never shown elsewhere, never reused |
| port | 2 | |
| address length | 1 | `4` or `16` |
| address | n | |
| (transport 2 only) SSID length, SSID | 1, 1 to 32 | |
| (transport 2 only) passphrase length, passphrase | 1, 8 to 63 | |

The old phone refuses a code that has expired (by its own working time), has any other
version or transport, has trailing bytes, or whose address is not on a private range
(a transfer never connects to the public internet).

**The confirmation codes: `YTC1`** (Changed in v1.3, 7 December 2026, answering check A9 / NFC; v1.2's `YTC1` held a
random secret `r`. Nothing was built, so the tag is kept and its contents are replaced). Each phone shows one, **after
the handshake**, and the other phone reads it. Text form `yap:t2:` then base64url without padding. **Nothing in it is
secret.**

| Field | Bytes | Rule |
| --- | --- | --- |
| tag `YTC1` | 4 | |
| version | 1 | `1` |
| role | 1 | `1` shown by the **old** phone, `2` shown by the **new** phone |
| attempt nonce | 16 | must equal the new phone's own attempt nonce |
| binding | 32 | `bind(role, h, attempt nonce)` of the showing phone's own handshake hash `h` (section 12.3 step 3) |

Exactly 54 bytes (79 characters of text with the prefix). The reader refuses any other tag, version, length, trailing bytes, a role that is
not the one it expects at that point, or a nonce that is not the attempt's own. Strict base64url, as for `YTR1`. A scan
of `yap:t2:` text is accepted only while a handshake with an attempt in progress exists; at any other time it is
refused. Pairing screens refuse `yap:t1:` and `yap:t2:` text and the transfer screens refuse pairing text, by prefix.

### 12.3 The connection and its checks

1. **Handshake.** `Noise_NNpsk0_25519_ChaChaPoly_SHA256`, as in encrypted pairing section 2,
   with the old phone as initiator and the new phone as responder.
   `psk = HKDF-SHA256(ikm = one-time key, salt = "Yap transfer psk v1", info = attempt nonce)`.
   The prologue is `"Yap transfer v1"` followed by the QR's raw bytes. The same Rust Noise
   library the pairing design already names is used, with libsignal's identity keys never used as
   Noise keys.
2. **One attempt.** The new phone accepts one connection that passes the handshake, then
   closes the listener. At most 3 failed handshakes end the attempt. The key is wiped on
   success, failure or expiry. A QR is never reused, and a restart makes a new one.
3. **Confirming it is the right phone (open, Q18).** **Changed in v1.1 (7 December 2026, answering review A11).** v1's six-digit code is **withdrawn**.
   The trace: someone who photographed the QR knows the PSK input and can intercept the local connection.
   They finish one Noise session as initiator to the new phone, and act as responder to the real old phone.
   Having learnt the new phone's six digits, they vary their responder ephemeral key on the old-phone leg, offline,
   until the truncated code matches (about a million tries). `NNpsk0` does not commit that key before it sees
   the initiator's message, and the "3 failed handshakes" limit counts online attempts, not this search.
   Matching codes would make both people confirm while the attacker reads the backup. Even without a search, two
   different handshake hashes can give the same six digits. Shortening a full channel-binding hash to six digits
   is not made safe by being a hash. The target is: **an active attacker on the local network, who has
   photographed the first QR, cannot make either phone accept a handshake the other did not make.**
   - **Option 1 (recommended; the owner chose it, 7 December 2026): a second scan.** The v1.1 form was
     replaced in v1.2 and the v1.2 form is replaced in v1.3 (below). The choice (a second scan of full-strength values) is unchanged. Reason, from check A11: v1.1 had the old phone show
     `HKDF-SHA256(handshake hash, ...)`, which the **new** phone compared with its own value. That protects only the
     new phone. An attacker who photographed the first QR can terminate the old phone's Noise connection as the
     responder, and send `02 confirmed` itself. The old phone had no way to learn that the real new phone had
     rejected the scan, so after the person tapped "Move" it released the backup to the attacker. Worse, the old
     phone's value was computable by that attacker, since the attacker held the very handshake hash it derived from.

   **Changed in v1.3 (7 December 2026, answering check A9 / NFC): no secret is used. Each phone's code carries a
   public binding to that phone's own handshake hash, and each phone checks the other's.** Only Noise `NNpsk0` and
   HKDF-SHA256 are used (HMAC-SHA256 only inside HKDF). There is no new primitive and no commitment is needed. The first
   QR needs no change. **Why v1.2's form is replaced.** v1.2's second code carried a secret `r`. Its check (A11) held for
   an attacker who saw only the first code, but the check of 7 December (NFC addition) showed the limit: an attacker who
   observes **both** exchanges, which section 12.4 treats as possible for a tap, learns the PSK input and `r`, and can compute valid proofs on
   both legs. A scheme that needs a secret travelling by an observable route cannot be made safe by saying "it is
   not observed". v1.3 removes the secret, so there is nothing to observe.

   1. **Handshake.** As in step 1. Each phone has the final handshake hash `h` (32 bytes) of **its own**
      connection. If someone sits between the phones, the two `h` values differ. If nobody does, they are equal.
   2. **The binding.** For a role (`old` or `new`), a handshake hash `h` and the attempt nonce:
      `bind(role, h, nonce) = HKDF-SHA256(ikm = h, salt = "Yap transfer binding salt v3", info = "Yap transfer " || role || " phone binding v3" || 0x00 || nonce)`,
      32 bytes (`role` is the ASCII `old` or `new`). The two roles give different values for the same `h`, so a phone's
      own value can never be played back to it as the other phone's. `h` is different in every handshake (it includes
      both fresh ephemeral keys), so a value from an earlier attempt can never match: **no separate replay nonce is needed**.
      The attempt nonce in the code only routes it to the right attempt.
   3. **First check: the old phone's code, read by the new phone.** After the handshake the old phone shows (or
      serves by NFC) a `YTC1` with role 1 and `bind(old, h_old, nonce)`, valid for at most 2 minutes. The new phone
      reads it and compares it, in constant time, with `bind(old, h_new, nonce)` computed from its **own** `h`. On a mismatch
      it ends the attempt, sends `06 refused` if it can, shows "Couldn't confirm that phone. Nothing moved. Start
      again.", and **shows no code**. On a match it records "old phone checked" and sends `02 checked`
      (progress only, below).
   4. **Second check: the new phone's code, read by the old phone.** Only after the first check passes the new phone
      shows (or serves by NFC) a `YTC1` with role 2 and `bind(new, h_new, nonce)`. The old phone reads it and compares
      it with `bind(new, h_old, nonce)` from its own `h`. **The old phone releases nothing, and prepares no data message,
      until this matches and the person has also confirmed on its screen.** A mismatch, a code that never arrives within 2 minutes,
      an early `03`, or a second failure ends the attempt: nothing moves, and the old phone says "Couldn't confirm that
      phone. Nothing moved. Start again."
   5. **Data.** Only now may the old phone send `03` data (after the person's on-screen "Move <name>'s Yap to this
      new phone?"). The new phone **accepts no data message until its own first check has passed**.
   6. **What the channel messages mean.** `02 checked` (new to old, one byte) only tells the old phone's screen to
      open its reader for the second code. It **carries no authority**: the old phone's decision rests on its own local
      check of step 4, never on anything received over the connection, because anything received over the connection may have been
      sent by an interposer.

   **Why an interposer cannot complete this, whatever it observes.** An attacker who photographed the first QR knows the PSK
   input, the attempt nonce and the address, so it can run Noise as responder to the old phone and as initiator to the new phone:
   two handshakes with hashes `h_old_leg` and `h_new_leg`. The two hashes **cannot be equal while the attacker can read
   or change anything**: `h` mixes in the prologue, both ephemeral public keys and every handshake message, so equal hashes
   on both legs mean the attacker forwarded the very same handshake messages. Then the shared secret from the
   two ephemeral keys was made only by the two real phones (the attacker knows the PSK, which is not enough, as `NNpsk0` mixes the
   ephemeral secret in as well) and it can neither read nor change the traffic. If it uses its own ephemeral key on either leg, the hashes
   differ. Different hashes give different bindings (equal bindings would need two different `h` with the same HKDF-SHA256 output,
   which is a SHA-256 collision). So: the real new phone, reading the real old phone's code, computes `bind(old, h_new_leg, nonce)`
   and the code holds `bind(old, h_old_leg, nonce)`: **mismatch, the new phone aborts and shows nothing**. Even if it were
   made to show its own code, the old phone computes `bind(new, h_old_leg, nonce)` and the code holds
   `bind(new, h_new_leg, nonce)`: mismatch. This does not depend on secrecy. The attacker may record both exchanges, in full,
   from the first QR through every tap or scan: the values are public functions of each leg's `h`, the attacker already knows
   both `h`, and **knowing them gives it no way to make the real phones compute them from the same hash**. A replayed code from an earlier attempt
   has an older `h`. A relay that only passes bytes is not an interposer: the hashes are equal and everything is
   encrypted to the two real phones.
   **What this does not protect against (replaces v1.2's "both codes captured" limit):** a code that **reaches the
   wrong reader or comes from the wrong screen**. If the person holds the new phone against the attacker's device instead of their old phone, or
   scans the attacker's screen, or an attacker relays or rewrites an NFC exchange while it happens, the attacker can supply
   `bind(·, h_that_leg, nonce)` for the leg it wants matched. This is the same trust the first QR and
   pairing already rely on: **the person's two codes are exchanged between their own two phones.** It is not a
   passive capture and a recording of either exchange is useless; it needs an active attacker at the phone, rewriting the exchange.
   The person is told to hold or scan only their own phone (section 12.4).

   **Why the old phone reads a code too, rather than the person confirming "matched".** Check A11 is that the old
   phone must know the physical new phone saw a matching value. Anything the new phone reports over the connection can be sent by an
   interposer. Two ways remain: (a) the new phone shows its own binding for the old phone to read (**chosen**), or (b) the new phone's
   screen says "Matched" and the person confirms on the old phone. (b) rests on a person reading one phone and acting on the other, and an
   inattentive person taps "Move" anyway; (a) is checked by the phone and needs no attention. The cost of (a) is one more tap or scan (three in
   all, instead of two). **A11 stays resolved.** The new phone also gets its assurance (step 3), so a phone that is not the one
   whose screen it read cannot push an identity at it.
   - **Option 2:** a long comparison by eye (24 digits, about 80 bits, in groups of four).
   - **Option 3:** keep six digits. Not recommended: the review's trace applies.
   The old phone's on-screen "Move <name>'s Yap to this new phone?" confirmation is still required
   before anything moves. Whatever is chosen is reviewed before it is built.
4. **Messages** inside Noise (one type byte, then fixed fields, trailing bytes refused, wrong
   phase aborts): `01` ready (new to old), `02` checked (new to old only; **1 byte in v1.3**, the type alone: progress, no authority, step 6 above; any other length is refused), `03` data
   (`seq` 4, `len` 2, bytes; at most 60,000 bytes per message), `04` end (total length 4,
   SHA-256 of the body), `05` committed (new to old), `06` refused (new to old, one reason
   byte). The phase and record table, exact handshake lengths, sequence order and duplicates, cumulative
   size checked before allocation, timeouts and cancellation are build-stage work (B7).
5. **What moves, and what is durable.** (Changed in v1.1, answering review A12; the choice in the last
   row is Q19.) The same `YBK1` body a backup would hold (section 3.2), built in the old phone's
   engine. Nothing moves until both people confirm. v1 said that if the connection fails before `05` the
   new phone "has committed nothing". That is false: the new phone can commit and then lose the link
   before `05` reaches the old phone. An acknowledgement cannot make two separate commits
   simultaneous, so the text no longer promises it.

   | Boundary | Old phone | New phone | What the person sees |
   | --- | --- | --- | --- |
   | Before any data | active | empty | "Didn't start." A new QR is made. |
   | During data, link drops | active | empty (memory discarded) | "Move interrupted. Nothing changed." True: nothing is committed. |
   | After the body is received and verified, before commit | writes `transfer_pending` (durably) when it sends `04`, **still active** | verified in memory | progress |
   | After durable commit, before `05` is sent | `transfer_pending` | `committed`. Notices (sections 9 and 10) are scheduled in the same transaction and start **now**, not after `05`. | new phone: "Yap is now on this phone." |
   | `05` sent, never received | `transfer_pending` | `committed` | old phone: "Didn't hear back. Check the new phone." with "It worked: lock this phone" and "It didn't: keep using this phone" |
   | `05` received | `moved` (persisted **before** the screen changes) | `committed` | normal |
   | Restart | `moved` stays `moved`. `transfer_pending` shows the "Didn't hear back" screen. | `committed` continues its notices | |

   A second transfer into a phone that already holds Yap is refused ("This phone already has Yap").
   Recovery after a lost `05` does not need the link: the person's tap, or a valid higher-epoch
   notice or kind 3 reaching the old phone, locks it. Until then **two phones can briefly hold the identity**.
   That is accepted and stated. Receivers resolve it per section 8, and the old phone's screen tells
   the person. Whether the old phone stays active while it is in doubt (recommended) or locks as soon as
   it has sent everything is Q19.
6. **After.** The new phone sends its notices (sections 9 and 10) with a new device epoch
   (section 8).
7. **What it does not move:** messages, queued outgoing messages and anything section 3.1 does not
   hold. The old phone says so before the confirmation: "Messages still waiting to send will
   not move."

### 12.4 Starting a move with an NFC tap (Proposed; added in v1.2 at the owner's request, 7 December 2026)

Pairing already works this way. Read-only from `NfcPairing.kt`, `NfcRead` and `MainActivity.kt`: the phone showing
a pairing code also answers as an NFC card (host card emulation, `YapNfcService`) that hands over **exactly the
text the QR shows**, only while the screen is on, the phone is unlocked and the code panel is open. The other phone
reads it in reader mode, and the text goes through **the same import as a scanned QR** (`scannedQr`). No new
payload and no new cryptography. A move uses the same idea.

- **Three exchanges, three taps, alternating directions** (Changed in v1.3: two became three). A card only gives; a
  reader only takes. The first exchange (the new phone's `YTR1` text to the old phone) has the **new phone as the card**
  and the old phone as the reader. The network handshake then runs. The second (the old phone's `YTC1` text, role 1, to the
  new phone, section 12.3 step 3) has the **old phone as the card** and the new phone as the reader. The third (the new
  phone's `YTC1` text, role 2, to the old phone, step 4) has the **new phone as the card** again, and is shown only after the new phone
  has checked the second. Each exchange can alternatively be a QR scan. They are independent: any can be a tap and any a scan.
- **Same payloads, same checks.** What is read is the exact text of `YTR1` or `YTC1`, parsed and refused by the
  same strict rules (sections 12.2 and 12.3), including expiry, the private-address rule and the attempt nonce. The
  Noise `NNpsk0` handshake, the HKDF key, the binding checks and every refusal are unchanged. Nothing in section 12.3 is
  weakened or skipped because a tap was used.
- **Security does not depend on NFC being secret, and now holds when every exchange is observed** (Changed in v1.3).
  An NFC exchange is treated as **observable by a nearby attacker with equipment**, exactly like a photographed QR, and
  this document claims safety against an attacker who records **all three** exchanges. That claim now holds, because
  nothing in the second and third exchanges is secret: each carries a public binding to the showing phone's own
  handshake hash, and a phone accepts only a value that equals the one it computes from its own handshake hash
  (section 12.3). An interposer has two handshakes with different hashes, so no recording lets it make the real
  phones agree. v1.2's weaker statement (that both codes captured defeats it) is withdrawn. What remains is
  **substitution at the tap**: a code that reaches the wrong reader or comes from the wrong device, which is the trust the first QR and pairing already
  rely on (the person holds their own two phones together). The tap's few-centimetre range makes that harder than a QR
  shown across a room. It is not relied on for secrecy.
- **Only the codes ride NFC.** The backup itself (`YBK1`) never travels by NFC. It goes over the local encrypted
  connection of section 12.3 after both proofs match. NFC carries at most about 115 to 250 characters of
  `YTR1` text and 79 characters of `YTC1` text, in the existing 240-byte slices.
- **Same card service.** The proposal is to reuse the existing card service, so the manifest needs no change. A transfer
  code is served only while a transfer screen shows it, and cannot be served at the same time as a pairing code
  (one payload at a time, `NfcPairing.serving`). Pairing screens ignore `yap:t1:` and `yap:t2:` text, and
  transfer screens ignore pairing text, by prefix. If review prefers a separate application identifier, that is a
  manifest and service change in a protected file and would need its own approval. `NfcPairing.kt` is a screen
  file and is not changed by this document either.
- **QR is the fallback**, for a phone without NFC (`NfcState.None`) or with NFC off (`NfcState.Off`, with the existing
  link to the NFC settings). Either side may be the one that lacks NFC: each exchange falls back separately.

**What the screens say** (wording for the build, to keep the style of the pairing screens):

| Screen | NFC on both | Fallback |
| --- | --- | --- |
| New phone, first exchange | "Hold the phones back to back." Under it, small: "Scan a code instead." | Shows its code (`YTR1`) for the old phone to scan |
| Old phone, first exchange | "Hold the phones back to back." Under it: "Scan a code instead." | Camera opens to scan the new phone's code |
| Old phone, second exchange | "Hold the phones back to back again to check it is the right phone." Under it: "Show a code instead." | Shows the code (`YTC1`, role 1) on screen |
| New phone, second exchange | "Hold the phones back to back again." Under it: "Scan a code instead." | Camera opens to scan the old phone's code |
| New phone, third exchange (only after it matched) | "That's the right phone. Hold the phones back to back once more." Under it: "Show a code instead." | Shows the code (`YTC1`, role 2) on screen |
| Old phone, third exchange | "Hold the phones back to back once more." Under it: "Scan a code instead." | Camera opens to scan the new phone's code |
| Either, NFC off | "Turn on NFC to tap, or scan a code." with the link to NFC settings | The QR route |
| Either, tap interrupted | "The phones moved apart. Hold them together until it finishes, or scan a code." | The QR route |
| Either, a wrong phone | "That's not the other phone's move code." | Try again, or the QR route |

Never shown: any claim that NFC makes the move private, or that a tap proves distance. The old phone's
"Move <name>'s Yap to this new phone?" confirmation is unchanged and is still required. A tap on its own never moves anything.

## 13. Threat model and stated limits

**What this protects against:** a cloud provider or someone who copies a backup file (they
need the screen lock, the recovery code, or both, depending on the setting); a friend, a
stranger or a replayed notice moving a person to a phone they do not hold; a restore, or a second restore of the same backup, repeating a message key (a rolled-back
receiver store is a separate, unsolved problem); a phone that is lost and found again acting as if
nothing happened; a stranger who has only a group ID.

**What it does not protect against:**

| Case | What happens |
| --- | --- |
| **A stolen backup and its unlock factor** (Easy: the account and the old screen lock; Strict or a place: the file and the code) | The holder restores as the person: the identity key is in it. They can sign as the person, start sessions, and, by sending a higher epoch, **lock the real person's phone**. The real person's only recourse is to leave and start again. |
| **A seized and unlocked phone** | Everything on it is open, including the backup settings. An attacker could turn a place on and take the identity. The app lock (section 6.4) is the only protection, and only if on. Turning backup on or showing the code needs it. |
| **A compromised Google account** | Easy: the account alone is not enough, because the key also depends on the old phone's screen lock. With the lock too, the attacker has the identity. Strict is not affected by the account, and its container is sealed with a code Google never held. |
| **A weak screen lock** (Easy) | Easy is exactly as strong as the lock. Android limits guessing on Google's side with secure hardware, and Yap cannot check that. A four-digit PIN is a weak factor. The Easy screen says so. |
| **A lost recovery code** | The backup cannot be opened by anyone, Yap included. Strict then gives nothing. The plan accepts this. |
| **A cloud provider for "a place"** | Sees a sealed file, its size (padded to 4 KiB steps), and when it changes. It cannot read it. It can delete or hold it back. |
| **A friend added after the last backup** | Is not in it. After a restore the person pairs with that friend again. |
| **An old phone that is hostile** | Holds the identity key and can author events as the member. No ancestry rule can tell it apart (section 11.4: ancestry is not device authentication), so v1.1 does not claim one. Honest software on the old phone locks itself. |
| **A wrong clock, or a stale backup restored twice** | A friend refuses a notice whose epoch is below one it has seen, so an early clock can make an honest restore refused (section 8). The person pairs in person again. A clock more than two days ahead is held, not applied, until time catches up. |
| **Who can recognise backup holders' traffic** | Someone who holds a backup can recognise that person's pair labels from the saved week onwards, indefinitely, and group catch-up traffic from the saved rendezvous inbox keys **and from the person's own saved fallback inbox key** (v1.4, next row). Re-pairing replaces a compromised pair secret. |
| **The own fallback inbox key in the backup** (v1.4) | Held by: every member and anyone who has kept the log (it is in the signed log, group encryption 3.11, so the backup adds no holder in that class); the old phone; the Easy plain body while it exists; the new phone; and whoever holds a stolen backup **and** its unlock factor, who is the member already (first row). A stolen backup without its unlock factor shows nothing. **Changed in v1.5 (check A2):** a holder of the key observes a **piece addressed under that key, its timing, its size and its apparent sender**, which is the member identity used to compute the label (the label holds that member's key and the hour). That does **not** prove the piece is an answer, that it was received, or who sent it, because **anyone who holds the key can compute a label naming any member and wrap any bytes under it**; it is traffic correlation, and any inference beyond that is a guess (group encryption 3.11 reserves the sender's authentication to the inner session). The key alone **cannot read or authenticate the inner contents** (inside is a libsignal session whose keys exist only on the two session ends, and the new phone made its end fresh), cannot read other messages, and cannot make a piece the new phone accepts. A holder of an **unlocked backup** also holds the identity private key and can impersonate the member, as the first row already accepts. The address alone does not reveal where the person is, because every nearby phone receives a last copy; that is narrower than saying a holder cannot locate the person by other observations. **Keeping the key** until every active member has shown the return (section 10.3.4, changed in v1.5) adds no holder (the old phone and every member already hold it) but keeps it recognisable for as long as a member stays outstanding. The key stops addressing the person once members apply the return, which brings a new key (section 10.3.1). |
| **Restored verified marks** | They are assertions recovered with the identity backup, not a new in-person verification. |
| **A large photo** | A small compressed image can decode to a large one. The reader limits decoded size before showing it. |
| **Rolled-back receiver store** (audit finding 4) | Not solved here (section 9.5, item 6). |
| **A code shown to, or read from, the wrong device during a move** (v1.3) | An active attacker who makes the person hold a phone against the attacker's device, scan the attacker's screen, or who rewrites an NFC exchange as it happens, can supply the binding for the leg it wants matched and receive the backup. Recording any or all exchanges does not do this, because no code is secret (section 12.3). The first QR and pairing rely on the same trust. |
| **A modified app** | Can ignore `BackupPolicy`, keep an old backup, and ignore the epoch on its own phone. |
| **A readable body during a backup** | A body is built briefly to be handed to Android (section 6.2). A process dump at that moment could see it. Yap's secrets are in memory anyway (audit finding 6, JNI). |
| **Metadata** | A friend learns a person moved. A group learns it. The notice and set-ups follow the usual mesh visibility rules. Nothing here hides that from a member. |

None of this is anonymity, and none of it is an audit. See [SECURITY.md](../SECURITY.md).

## 14. Tests that must exist

**Format and parsing** (a test-vector set in `experiments/backup-vectors/`, in the style of
`experiments/outer-layer-vectors/`, so a second implementation can check it):
- every field's bound, one over and one under, for `YBK1`, `YBS1`, `YNP1` (kinds 1 to 3) and `YTR1`;
- refused: an unknown version, flag, KDF or cipher identifier; a bad length; a count past its
  limit; non-zero padding; a length that is not a multiple of 4,096; **trailing bytes** after
  the padding, after the tag, after a notice, after a QR; invalid UTF-8; a private key that does
  not make the public key; a duplicate friend or group; a friend equal to oneself;
- a body above 2,097,152 bytes, or a container above 2,097,220, is refused before parsing; parsing a refused input changes no
  state;
- a backup **never contains ratchet or session state**: decode a real engine's backup and
  assert that it holds exactly the fields in section 3 (checked by decoding it, as the plan asks);
- Off leaves no file, and the backup rules output includes no path for the engine store.

**Encryption:**
- Strict and a place: a correct code opens it; a wrong code, a one-bit change in any header
  field, the ciphertext or the tag, and a swapped salt are all refused with the same message and
  no side effect;
- a code with a typing mistake in the check group is caught before any work; `O`, `I`, `L`
  normalisation works; a code of the wrong length is refused;
- two containers from the same code have different keys (different salts) and nonces;
- the recovery code is never found in the snapshot, `ChatPrefs`, logs, saved state or the
  restored file;
- the plain Easy body is not on storage before or after a backup run (check the directory); a process killed
  mid-run leaves the file only until the next start, when the sweep removes it (section 6.2).

**Restore:**
- restore into a non-empty store is refused; into an empty one it succeeds and commits **once**;
  a crash at each step leaves either an empty store or a complete one;
- the restored phone has a new registration ID and new pre-keys with new IDs, no session, no hint
  and no outbox;
- **restoring twice, or restoring an older backup, never makes a message key repeat:** restore
  the same backup on two engines, exchange messages with the same friend from each, and assert
  that no (key, nonce) pair and no ratchet public key is shared; restore an older backup after
  a newer one and assert the epoch still rises;
- a pair secret older than 520 weeks is refused; a normal one steps forward to the same value the friend holds;
- a backup whose `created` is more than 2 days ahead of the restoring phone's clock is refused with "Check your
  clock" (v1 wrote this the other way round).

**The notice (friends):**
- a genuine notice is accepted and the old session is retired in one step; messages queued for the
  old phone are cancelled and marked unconfirmed;
- refused, with no state change: a notice for another recipient; a forged signature; a wrong
  identity; a bundle with a bad signature; purpose other than 3; an old or equal epoch; an
  epoch more than 2 days ahead (held, then applied when time passes); a replay; the same epoch
  with a different digest (shown as a conflict);
- an exact repeat re-sends the stored reply and changes nothing;
- the 4-attempts-a-day limit counts attempts, not successes;
- both friends restored at once: the smaller identity key opens, and one session results, in every order of
  notice, kind 2 and bootstrap (section 9.4 table), including a bootstrap before the peer's notice;
- a notice created in week W, resent in week W+4 and accepted by a friend who deleted week W's secret; a notice
  across a week boundary; one older than 30 days is not accepted;
- a rolled-back friend store accepting the same notice twice does not repeat a message key;
- (v1.2, check A5) **late and reordered replies**, all with a vector of the exact bytes: a valid kind 2 after the
  bootstrap and after `ready` leaves the state, the hint in use, the session and its tag unchanged (row 4b); a
  duplicate kind 2 changes nothing (row 4a); a kind 2 after `needs_scan`, after re-pairing, or with another
  notice's digest is dropped (row 4c); every ordering of kind 2, bootstrap, the peer's notice and a restart (row
  4d) ends in the same state; the 30-day deadline never moves a `ready` contact to `needs_scan`, including with
  the deadline and an arriving bootstrap or kind 2 in the same moment (rows 16 and 18); `reply_seen` stops retries
  and nothing else; a persisted state is the same after a crash at each commit.

**Groups:**
- a returning member gets the **current** keys, and **cannot** read messages sent while away;
- **a stranger with a copied group ID** gets nothing and costs no post-quantum work;
- a removed member and a member who left cannot return with `MemberReturn`;
- `MemberReturn` with a lower or equal epoch, a bundle of the wrong purpose, a bundle that is not
  the author's, or an author who is not active is stored and ignored;
- generations order by epoch first, so the old phone's older hand-over never replaces the
  new phone's;
- the 4-new-sessions-a-day limit slows a returning member and does not break it;
- a group with `BackupPolicy` set is absent from the next backup of every honest member; the
  `BackupPolicy` clash rule (SuperAdmin beats other admins, latest wins) and its authority match `GroupInfo`;
- a returning member in an opted-out group rejoins by the in-person route (if Q5 is yes);
- three-member test: two stay, one restores, all three then exchange messages;
- (v1.1) two `MemberReturn` events citing the same parents with different epochs, equal epochs with different
  bundles, a return concurrent with a removal, and a leave made after the backup: the effective return is the same
  in every insertion order and for `insert_with_state` against full replay, and a leave is never undone;
- (v1.1) a delayed old `YGH1` hand-over after a return is refused, and a new generation 1 at the restored epoch is accepted.
- (v1.2, check A7) **membership terms**, replayed in every insertion order and compared with `insert_with_state`
  against full replay: a member's return at epoch 9 in term 1, then `Leave`, then re-admission, then a return at
  epoch 3 in term 2: only the term 2 return is effective, and the term 1 return releases no keys and its address
  material is not used; the same with a removal in place of `Leave`; a founder's term (genesis) and a term from each admitting event
  kind the group type uses; a return concurrent with the re-admission is ignored as an earlier-term return; a
  member readmitted and never returning has no effective return and keeps the admission's address material; the term
  change discards the earlier term's retained keys and marks; the code's `joined_at` really changes on re-admission
  (a build check); a term-1 `YGH2` is refused after term 2 begins.
- (v1.2, check A9) **hand-overs bound to the selected return**: a `YGH2` carrying an epoch but naming a different
  return hash is refused; **equal-epoch returns R1 (lower hash) and R2**: a hand-over naming R2 is refused whether R2 or
  R1 was seen first, never advances R1's mark, and R1's mark is byte-identical before and after; a receiver that
  accepted an R2 hand-over and then sees R1 rotates, drops R2's mark and refuses later R2 hand-overs; hand-overs
  naming an unknown return are held (24 hours, 4 per member) and dropped if that return is not effective; the zero
  hash is refused from a member with an effective return; a `YGH1` is epoch 0 with a zero hash; at most one
  rotation per member per hour, and the final state is the same in every arrival order; messages under the old
  return's distribution ID are refused at once after the change.
- (v1.3, check A9) **records keyed by the return hash**, with the check's trace as a vector and a test: **accept a
  hand-over naming R2 at generation 1, then select R1 (equal epoch E, lower hash)**. Assert: before R1 arrives the
  receiver holds duplicate, acknowledgement, retained-key, label and inbox entries only under `(E, R2, 1)`; after R1
  becomes effective all `(E, R2, ·)` entries are dropped; a hand-over naming R1 at generation 1 is **not** treated as a
  duplicate, is accepted, and its acknowledgement names `(E, R1, 1)`; a replayed R2 hand-over is refused at the
  return-hash check and creates no entry; an acknowledgement naming `(E, R2, 1)` reaching the sender is ignored; a
  label for R1's generation 1 resolves to `(E, R1, 1)` and never to R2's key; and the same end state follows from R1
  first and from R2 first. A second run **suppresses the drop on the change** and asserts the lookups for `(E, R1, 1)`
  still find nothing from R2, so the aliasing is excluded by the key itself and not only by cleaning up. Records are
  inspected by decoding the store, and the same insertion orders are compared with `insert_with_state` against full
  replay.

- (v1.4, gap 1, format; changed in v1.5, B2 and B5) **the own fallback inbox key in the rejoin record**: vectors with the exact bytes
  of a record (the field sits after the own name and before the head count); a record one byte short or long of the layout is
  refused; an all-zero key is refused; a body whose group count would need more bytes than remain, counting 32 more per group, is
  refused; the largest record is 15,986 bytes and the largest body is 1,912,832 bytes after padding (the figure in section 3.4,
  unchanged); the writer refuses a record whose key is not the one the log gives for the phone's own member key, and the
  group is then left out with the "no rejoin record" notice. The writer is run for **a founder (the genesis author, and the second
  founder), a member admitted by `Admit`, a member added by `AdminAdd`, and a member with a previous effective return** (the record
  carries the return's key, never the admission's). The reader's and writer's **minimum-length accounting** is checked with the 32
  extra bytes. The stage 2 vectors are regenerated **as executable vectors** and checked by a second implementation, and this is done
  **before** stage 3 resumes (section 17).
- (v1.5, B2) **the saved key is compared with the state at the saved heads, not the current log.** Cases: (a) a successful
  restore with no previous return: equal; (b) a restore from a backup made **after** a previous return R1 and then a new return R2
  inserted: the whole log gives R2's key, the log at the saved heads gives R1's, the saved key equals the second, and **no
  mismatch is reported**; (c) a **stale backup** made before R1, restored after R1: the comparison at the saved heads is equal, and the
  test asserts the stated limit of section 10.3.4 (answers from members that applied R1 go to R1's key and are not read until the full
  log arrives and the phone installs it from the log) **(changed in v1.6, B5)**: **R1's key, which is newer than the saved key but older
than the new effective return, is installed from the authenticated log as well**, and an answer addressed to it is then recognised;
(d) a deliberately wrong saved key: the mismatch is recorded. In every case the
  debug output and the test log are searched for the key's bytes in hex, base64 and raw form, and for any hash of them, and
  **contain none**.
- (v1.4, gap 1, routing; changed in v1.5, B3) **a real restore does not stall.** Three real engines A, B and C, as the stage 3 tests,
  with C restored on a fresh engine, in one run when B has never received a hand-over from C's old phone and in a second run **after**
  B has (so B knows a current inbox for C). The positive test must complete the **whole** path, with **nothing handed between the
  engines by the test** (the stage 3 tests handed the return over directly; this test does not): the answer is decrypted by C, C's
  return goes over the established session, C acquires and authenticates the full log, and the keys are exchanged. **Changed in v1.6
  (check, item B5):** **protocol data passes between the engines only as emitted envelopes**. The harness does not feed a log to C
  directly (stage 3's `rejoin_with_log` in `endpoint/tests/group_return.rs` does, and so does its hand-over of the resulting return to
  the peers), and the positive test **fails on that shortcut**. The full log is a **multi-piece** log received while C is `returning`
  (the A1 regression below). **The responder
  merely creating a session is not enough.** The controls exercise **routing, not parsing**, and each one observes the **first-answer
  failure before any later retry could mask it**:
  - **No saved key installed:** a test-only receiver that restores everything but does **not** install the saved key as the old
    fallback inbox. Assert the responder **emits** the answer (queued, with the label computed under the saved key) and C **cannot
    match or open it**.
  - **A wrong saved key:** a **non-zero wrong** saved key in an otherwise valid, correctly resealed body (the container, tag and
    padding are valid, so the reader accepts it). Assert the same: the answer is emitted and C cannot match or open it. (Literally
    removing the field is **not** a control: the body would be invalid and the test would stop at parsing, not at routing.)
  - **The current-inbox control:** the responder knows an old **current** inbox for C's identity (it has received a hand-over from
    the old phone) and a test-only switch makes it address the answer there with **no fallback copy**, while C lacks that key.
    Assert the answer is not found at C.
  - **Changed in v1.6:** each control uses structurally valid inputs and **fails for its intended reason** (the missing saved-key
    route, the wrong key, the current-inbox selection), and **not** because a harness still injects the log or the return, so the
    controls expose the missing saved-key route and the current-inbox selection **separately**.
  - An answer sent to **both** inboxes (if that reading were ever chosen) would be found once and its second copy would be a
    duplicate; this is kept as a unit test of the duplicate handling and is not the rule (section 10.3.1).
  The old phone, kept running, finds the piece by label, cannot decrypt it, and does not corrupt C's session. The piece-label table of
  a `returning` group holds labels only for the saved rendezvous members, and **after** the group stops being `returning` it is
  expanded to the authenticated active-member list (section 10.3.1 item 1). A restart at each step leaves the same state. **The
  physical-phone test is run separately from these engine tests**: the `Phone` fixtures of the branch are not real phones and are
  not evidence of real-phone behaviour (the real-phone check rule).
- (v1.5, B1) **the answer goes only to the fallback inbox, on every path.** A responder that knows a current inbox for the
  restored identity. Assert, by computing the labels, that (1) the **initial answer** (`YGC1` kind 2), (2) the **saved-answer replay**
  of an exact repeat of the first payload (at most hourly), and (3) a **retry** of either after 24 hours without an acknowledgement,
  are each queued to the **fallback** label and **never** to a current-inbox label, with no second copy; with the first answer
  **lost** the replay and the retry still reach C, so losing the first answer cannot recreate the stall; the same after a restart.
  An ordinary (not restored) catch-up between two members that hold their fallback inboxes still completes.
  **Changed in v1.6 (check B4): routing assertions for the other catch-up traffic.** Computing labels, assert that (4) an initial
  `YGC1` kind 1 **set-up and each of its resends**, including the counter-initiation of the day-8 trace and the handling of a chosen
  session, are queued to the **fallback** label; (5) 3.11's fallback rule still holds for resynchronisation, recovery requests and
  unacknowledged retries; and (6) **every other path found by the build's trace that can queue a piece to the returner before the
  member has applied the return, including `queue_session_message`**, is queued to the fallback label, each with its own assertion.
  A test that changes only the first answer and leaves (4) to (6) on a current inbox fails.
- (v1.4, gap 2; changed in v1.5, B4) **zero heads.** Decode the first payload (`YGC1` kind 1) a restored phone sends to **each**
  rendezvous member and assert its head count is **0** and its length is **1,792** bytes; the decoder accepts it, and refuses a count
  above 16, a count that does not match the bytes, and a body that is longer or shorter. **The test decodes the payload and does not
  search arbitrary encrypted bytes for the saved hashes.** The saved heads are **not** in any first payload. They **are** the parents
  of the phone's own return, which is sent over the established session **before** the full log arrives (section 10.3 step 4), and the
  return's parents equal the saved heads; and they are used to check the log (the "only to check the log" of v1.4 had to allow
  that exception). The member answers with the full log, **every event, parents first**, and the events match those a sponsor's
  welcome gives a newcomer; with a log that spans several replies, every reply arrives and the order is kept; a log missing a saved
  head does not promote the group, and a log holding every head does.
- (v1.4, gap 3; changed in v1.5, B5) **the return reaches every member.** A group of at least five members, A to E; E restores with
  rendezvous member A only (and a second run with A and B). After step 8, assert that C and D each hold E's return, apply it (new
  bundle and inbox key, keys rotated, old return's keys dropped) and hand E their current key, through E's own catch-up to them and
  **not** by any test shortcut; assert the same end state when D was **offline** until after E's retries ended (this is now the
  trace of section 10.3.4, with no time limit); every insertion order of the events gives the same effective return, and
  `insert_with_state` agrees with a full replay. The **expanded member set** is exercised: the label table grows from the rendezvous
  members to the authenticated active-member list, and E, a founder, an admitted member and a member with a previous effective return
  are each tested as the returner. **In-person route**, in **both pairing orders** (E scans first, and A scans first), **and for a
  group opted out of backups**: the sponsor A, assert no admission is proposed or sent, the pairing session stays alive while E
  installs the group session from the log, E reads its old fallback key out of the log (the key equals the one the log gave before),
  E's return reaches A over the pairing session and C and D by the catch-up of section 10.3.3, and an answer from C to E's old
  fallback key is found. A member that never meets E or anyone who has applied the return is **not** told: the test asserts this
  stated limit and that the group shows "Waiting for members", not a success, **and that the status is still representable after
  the group has left `returning`** (a waiting status after partial recovery).
- (v1.5, A1) **the old fallback inbox is kept until every active member has shown the return.** A group A to E with E returning
  through A. **(a) Retention with no time limit:** B and C show the return, D stays offline; advance a test clock by 8 days, 30 days
  and a year, with a restart at each step; the old key is still held and the outstanding set is still {D}. **(b) The day-8 trace:**
  D and E meet alone, with A and every other applied member out of reach. D's set-up goes to the old key and E finds it by label, E
  treats the unreadable set-up as a hint only, opens a session to D's bundle, D answers to the old key, E reads it, E sends D the
  events D lacks including the return, D applies it, rotates, and sends a hand-over naming the return; E records the showing and,
  D being last, deletes the old key **in the same store transaction**, with nothing handed between the engines by the test. The same
  with a **restart** of either phone between each pair of steps, and **partially completed** (the session made, the answer not yet
  read). **(c) Control:** a test-only switch restoring the fixed seven-day deletion makes (b) fail at "E finds it by label", which
  shows the test catches the stall. **(d) Who is counted:** a member who leaves, or is removed, is settled at once; a member
  admitted after the return (the return an ancestor of its admission) is **not** counted; one admitted concurrently, or earlier, is;
  a member removed and re-admitted after the return is not counted. **(e) What shows the return:** a hand-over that names no
  return, one that names a hash that is not a return of E's, one naming a return of an earlier term, one from a member who is not
  active, and one that fails the checks of 10.2 each show **nothing**; a justified hand-over naming the return shows it; a replay
  is harmless; a hand-over re-sent to a later session carries the answered list of its generation; a weekly generation that replaces
  it before a session exists leaves the member outstanding (the key is kept longer, never shorter). **(f) Recognition only for
  outstanding members:** a piece under the old key from a settled member is not recognised; labels are computed only for the
  outstanding.
- (v1.5, A1) **several returns in a row.** E returns R1, then R2 (two restores). Members hold different views: some know K0 only,
  some K1, some neither. Assert each older key is deleted **exactly** when every counted member has shown a return later than the
  one that gave it (or left or been removed), **oldest first**, and that a showing of R2 settles a member for every older key; that
  members admitted after R1 are not counted for K0 and those admitted after R2 are not counted for K1; that the older keys other
  than the saved one are installed **from the full log** and not before; that a restore **drops** the previous phone's showings and
  every key then waits for a showing that satisfies **its own** test (a deletion is delayed, never brought forward; changed in v1.6); and that **the backup written by the phone
  never carries a retained old key** (only the current fallback). The **stated limit** is asserted: before the full log arrives, an
  answer from a rendezvous member that has not applied the previous return is addressed to an older key and is not read.
- (v1.5, A1; changed in v1.6, A1) **a piece under an old key cannot do more than a piece under the new one.** The same piece addressed
  under an old key and under the new fallback key gives the same result in every case: an answer on a session the phone opened
  (accepted while `returning`); **an authenticated full-log reply (`YGR1` kind 3) on a session the phone opened to a saved
  rendezvous member (accepted while `returning`, held as a pending log until step 8's checks pass)**; **a first payload, a
  resynchronisation request or a piece on a session the phone did not open (refused while `returning`)**; a first payload or log
  piece from an active member (accepted afterwards); a hand-over naming a loser return, an
  earlier term or a lower epoch (refused with no effect); a piece from a member who is not active (dropped at the cheap check); a piece
  that does not authenticate (a hint only); a junk piece wrapped by a key holder (creates nothing). Assert that **no old sender key, no
  old current inbox, no label key and no session of the old phone** is installed, and that a message under the old phone's earlier
  epoch is refused.
- (v1.6, A1) **the full log arrives while `returning`: the bootstrap regression.** Three real engines, with data carried **only by
  emitted envelopes**. C restores with the correct saved fallback key, opens a session to rendezvous member B, decrypts B's answer
  (`YGC1` kind 2), and sends its return over that session. B applies it and sends the full log as `YGR1` kind 3 pieces. Assert, with
  a log that spans **several pieces**, that C **accepts every piece while still `returning`**, at the old and at the new fallback
  address with the same result; that a piece carrying events **authored by members other than B** is accepted when each event
  validates and rejected event by event when one does not; that the reply is checked against the group and the sender; that the
  group is **not** promoted on a log missing a saved head or lacking membership, and **is** promoted on a complete one; and that
  after promotion C's keys are exchanged. The same **after a restart** at each step and with a **partly completed session**. Add
  the **circular-dependency control**: with v1.5's "answers only" rule restored by a test-only switch the test **fails** at the
  first log piece, which shows it catches the blocker. **Hand-overs arriving before the log is complete** are held and validated as
  10.2 says, not lost, and not applied before promotion. Assert that nothing new is in the first payload and that the first payload
  is still 1,792 bytes with count 0.
- (v1.6, B1) **retirement is recomputed from the current resolved log.** E settles every member it knows and deletes (stops listening
  on) K; **then** a previously unseen admission concurrent with R arrives: K and that member's labels are **reinstated from the
  signed log** and the member can still reach E at K. Run the **admission-first order** (the admission is known before the last
  showing) and this **later-discovery order**, each **with a restart**; a **concurrent re-admission** (the new admission and the
  current term decide, not the first admission); and an admission causally after R, which is **not** counted. A showing from an earlier
  term is **not** carried into a later counted stay of the same identity.
- (v1.6, B2) **one per-key predicate, recorded atomically.** For keys K0 and K1 (returns R1 and R2): a showing of R1 settles K0 and
  not K1; a showing of R2 settles both; this holds **after a restore** that dropped the previous showings (a showing received after
  the restore settles exactly the keys its own test allows, and the store does not treat it as a showing of R2 unless it names R2).
  An **equal-epoch losing return that was previously effective at a peer** supplies a key that is kept until the peer shows a later
  return, and the deterministic order is not mistaken for ancestry. Recording the showing and removing the last outstanding entry
  are tested **atomically with crash injection** at each point, and recover to the same end state. An exact ciphertext replay is
  harmless, and a generation already refused or superseded **gains no effect** from carrying an answered list.
- (v1.6, B3) **answered lists are stored with the generation.** The hand-over a member sends because it applied a return names that
  return; the generation made when **no session exists** carries the list (stage 3's `rotate_own_key` passes an empty list and the
  test fails on it); a resend to a session made later, a retry and a send after a restart **resend the saved list**, not an empty
  one. With **more than 16** return reasons folded into one rotation, the list names 16 (the cap is not enlarged and no rotation is
  added), and the members whose return is not named stay **unshown with their keys held**: the test asserts that conservative
  outcome. A weekly replacement that loses the list leaves the member outstanding (the key is kept longer, never shorter).
- (v1.4, `YGH2` layout; changed in v1.5, B6) **fixed vectors**: the exact bytes of a `YGH2` for generation 1 with epoch and return
  hash set to known values, showing the epoch at offset 65 and the return hash at offset 73; its total length 196 + 32 × events
  answered + message length; a **known return whose epoch differs from the packet's epoch** is refused with no effect; a `YGH2` whose
  hash is 32 zero bytes is refused (there is **no** `YGH2` with a zero hash, and no test treats one as valid); a `YGH1` is read as epoch
  0 with a zero hash and is accepted only from a member with no effective return; a `YGH1` from a member who has an effective return is
  refused; a truncated `YGH2` and trailing bytes after it are refused. **A field permutation** (epoch and hash swapped, or after the
  hour field) is not structurally self-identifying, so it is tested against a **known return** and the test asserts **semantic
  rejection where parsing alone succeeds**. A second implementation reads the vectors. The v1.4 test "a `YGH2` with a zero hash" as a
  valid no-return case does not exist.

**The old phone:**
- it locks (`moved`) on a valid higher-epoch notice and refuses every operation afterwards,
  including after a restart;
- it does not lock on a lower or equal epoch, a forged notice, or a notice for another identity;
- a message from the old phone to a friend that retired it fails the single-session trial, creates no session, is
  limited to 8 failed trials per contact per hour, and sends at most one kind 3 per 24 hours;

**Android:**
- the backup rules include only the files in section 6.1, and exclude the engine store, the
  local carrying stores, Arti and other device-local service state, and `noBackupFilesDir` on every API level
  used, with an explicit `device-transfer` exclusion;
- Easy is not offered below Android 12;
- a place: a removed or unreachable place gives "Backup hasn't worked since", never success; the
  read-back catches a short write; a two-slot (if Q7 yes) restore takes the higher valid counter;
- the setting changes ask for the app lock when it is on.

**Phone to phone:**
- a code that has been used, has expired, has trailing bytes or is on a public address is refused;
- after the QR is photographed, an interposed device that completes one handshake on each leg cannot make the
  confirmation of section 12.3 match, and nothing moves;
- (v1.3, replaces v1.2's `kc`, `r` and proof tests) **fixed vectors** for `bind` (inputs: a fixed `h` and attempt nonce
  for each role; output bytes fixed when the vectors are written and checked by a second implementation); the two
  roles give different values for the same `h` and nonce; a one-bit change in `h`, the nonce or the role changes
  the value; the exact 54 bytes and the 79-character text of `YTC1` for each role;
- (v1.3, answering check A11 and the NFC addition) **interposition with full observation**, for **QR and for NFC**:
  an attacker holds the first code's text, runs the handshake as responder to the real old phone and as initiator to
  the real new phone (two different `h`), and **records every exchange in full**, the first code and both `YTC1`
  codes, and tries each of: relaying the old phone's code to the new phone; relaying the new phone's code to the old
  phone; computing and presenting `bind` for either leg from its own knowledge of both `h` values on a *recorded* or
  replayed exchange (not substituted at the tap); sending `02` itself; replaying the codes of an earlier attempt, and
  replaying a code with the roles swapped. In every case the real new phone refuses the first check and shows no
  code, or the old phone refuses the second check, and the old phone releases **no** data message and reports
  "Couldn't confirm that phone"; and a `03` from the attacker to the real new phone is refused before its first check
  has passed. A control case with no interposer (equal `h`) passes both checks. A separate case documents the stated
  limit: a `bind` for the old phone's leg **substituted at the old phone's reader** by an attacker present at the tap
  is accepted, and the test asserts it is described as a limit, not a pass;
- (v1.3) the old phone sends no `03` before both a matching new-phone code and the person's confirmation, in either
  order of the two; `02` of any length other than 1 is refused; a `03` before the second check is refused; one failed check ends
  the attempt; `YTC1` refused for a wrong tag, version, length, trailing bytes, a role that is not the one expected,
  another attempt's nonce, an expired code (2 minutes), a reused code, or when no handshake is in progress; the new
  phone shows no code and accepts no data before its own check passes;
- (v1.3) a code from a different old phone (a different `h`) fails the new phone's check;
- (v1.2, section 12.4, updated in v1.3 for three exchanges) **NFC**: a tap carries the byte-identical text of `YTR1` and `YTC1` that a QR does, and
  a tap-read code and a scan-read code give the same result in the same parser; a tap **interrupted** before the whole
  text is read gives "The phones moved apart" and changes nothing on either phone (as `NfcRead.PulledApart`), and a
  fresh tap works; a tap from a **third phone** (one that is not the other half of the move) can read only what the
  card serves, and a third phone offering a card text to the reader gives a refusal by prefix, nonce or
  expiry, never a move; a tap that reads a pairing code on a transfer screen, or a transfer code on a pairing screen, is
  refused; **NFC off** on either phone, or no NFC, leads to the QR route and the NFC settings link with the same
  checks; each exchange falls back separately; the card answers only with the screen on, the phone unlocked and a
  transfer code on screen, and serves nothing after the attempt ends; the backup is never sent over NFC (a
  capture of the taps shows only the three code texts, and holds no secret); no check of section 12.3 is skipped when a tap was used;
- **nothing moves until the old phone confirms**; refusing on either side moves nothing and
  changes nothing on the old phone;
- a connection dropped at each boundary of the section 12.3 table leaves the stated state on both phones,
  including after durable commit and before `05`, and after a restart in each;
- the same body is delivered whatever its size, up to the cap, with a wrong total length or hash refused;
- no file under the mesh code is changed by the build (a check in review).

**Two-phone and real-phone tests** (the real-phone check rule applies; emulator results are not
evidence of Android's backup behaviour): old phone then a reset or different phone for
Easy and for Strict; a place through at least two different providers; a three-phone group test
where one comes back.

## 15. What this touches, and what it makes out of date

Protected code, so each part needs the owner's approval in the session that builds it:
`endpoint/` (backup export and restore, device epoch, notice handling, session retirement,
group rejoin steps, the address a catch-up answer is sent to (v1.4, section 10.3.1), transfer operations); `groups/` (`MemberReturn`, `BackupPolicy`, epoch
ordering of key generations, and Q4 if yes); `native/`; `SecureModel.kt`,
`EndpointRepository.kt` and `NativeBridge.kt`; `AndroidManifest.xml`, `backup_rules.xml` and
`data_extraction_rules.xml`. Screens (the setup question, settings, restore, transfer) are open
to UI work.

**Documents this makes out of date once built** (not edited here):
- SECURITY.md, "Security goals": the sentence that a lost device is cut off "and the person
  starts again with a new identity", and "Decisions still requiring": "Identities are not
  recoverable".
- ARCHITECTURE.md, "Identity and membership": "A lost or replaced phone starts a new identity".
- GROUP_MECHANICS.md section 5 (a lost phone's owner is removed and rejoins with a new identity),
  section 6 ("Interaction with backups" is listed as open), and section 13.
- The endpoint contract's "never silently replace a restored/corrupt identity" and the
  backup-exclusion rule: they stay true; the contract needs a short addition.
- Group encryption section 3.2 (the purpose table), section 3.4 (outer-layer content types), section
  3.6 (generation ordering, and (v1.5) that the justified hand-over sent on applying a return names the return), and (v1.4) section 3.11
  (which inbox a catch-up answer goes to: **only** the fallback inbox, a clarification of its "also" (v1.5); and a returning member's
  old fallback inbox kept until every active member has shown the return, replacing "7 days" (v1.5); and (v1.6) the full-log replies a
  `returning` phone accepts on the sessions it opened) and section 5a (`YGH2`'s layout).
- The debug release notes' recovery statements.

## 16. Open questions for the owner

Each is a judgement call. This document does not decide any of them. Recommended answers are
marked and are the ones the text above assumes unless it says otherwise.

| # | Question | Recommended |
| --- | --- | --- |
| **Q1** | **Pair secrets in the backup.** Without a pair secret a restored phone cannot reach a friend, so a friend can only come back by scanning again. With it, the backup holds an addressing secret for every friend (section 9.1). It is not a message key and not a ratchet, but the plan says "no ratchet or session state". A copy of a phone leaks the same thing (rotating labels section 1). | Yes, include, and confirm this is allowed by the plan's rule |
| **Q2** | A friend's phone applies a valid notice by itself, or waits for a tap ("Was this Ravi?"). | Apply by itself, with the note and a "This wasn't them" action |
| **Q3** | On a return, every member changes their sending key at once (a full set of hand-overs), or wait for the weekly change (the old phone may read for up to a week). | Change at once |
| **Q4** | A new group rule: events a member authors that are not part of or after their latest `MemberReturn` are ignored, so a stale phone cannot act as them. | Yes, and decide the cost: events made just before the move may be lost |
| **Q5** | The opt-out: confirm the authority (any admin, or any member of a collective, like `GroupInfo`), and how a member of an opted-out group returns (in-person invitation that sees an existing member, or removal and a new proposal). | Confirm the authority; use the in-person route (v1.4: its steps, and how the other members learn, are in sections 10.5 and 10.3.3) |
| **Q6** | The old phone, on a valid notice: lock and offer erase, or erase itself. | Lock and offer erase |
| **Q7** | "A place you choose": one file as the plan says (a crash mid-write can leave no backup), or a folder with two files written alternately. | Two files |
| **Q8** | Easy: allowed only if the plain body never rests on storage between backups (a `BackupAgent` that builds and deletes it). If that cannot be proved on real phones, is Easy still wanted, and if so with a standing file? | Do not offer Easy with a standing file |
| **Q9** | A rejoin record (up to 8 members, no log) or the full governance log in the backup; the cap on groups (64 here, there is none today); what to do when a backup is too large; group photos are left out. | Rejoin record, 64 groups, refuse and say |
| **Q10** | The recovery code's check group and HKDF instead of a stretching function. A reviewer may prefer Argon2id regardless, or no check group. | As written |
| **Q11** | The epoch as a time in seconds with the "equal epoch is a conflict" rule, against a counter. | As written |
| **Q12** | Phone to phone: same network only first, or also the local-only hotspot (new manifest permissions); the six-digit comparison code. | Same network first; keep the code |
| **Q13** | Every item in section 5.4's "new" list needs an outside review before it is built. Which review route, and the order. | Review the container and notice first |
| **Q14** | When the docs in section 15 are corrected: now, or when the feature ships. | When the first part ships |
| **Q15** (v1.1, A1) | How Strict and a place write **later** backups when the code is shown once and discarded: option 1, keep a key made from the code in the phone's Keystore-protected store; option 2, ask for the code at each backup and drop the daily automatic write. Section 5.3.1. | Option 1 (owner chose, 7 December 2026) |
| **Q16** (v1.1, A2) | Easy needs a readable file for the moments Android takes it: option 1, allow a short-lived file with the safeguards of section 6.2 and say what can linger; option 2, hold Easy back until a route without one is shown on real phones. Section 6.2. | Option 1 (owner chose, 7 December 2026) |
| **Q17** (v1.1, A8) | Q4: option 1, drop it from v1 (it can undo a leave and does not stop a hostile old phone); option 2, keep it narrowed and hold the feature until a governance specification is reviewed. Section 11.4. | Option 1 (owner chose, 7 December 2026) |
| **Q18** (v1.1, A11) | How phone to phone checks it is the right phone: option 1, a second scan of a full-strength value; option 2, a 24-digit comparison by eye; option 3, keep six digits. Section 12.3. | Option 1 (owner chose, 7 December 2026) |
| **Q19** (v1.1, A12) | If a move is cut off at the last moment: option 1, the old phone stays active until it hears or the person taps; option 2, it locks as soon as it has sent everything. Section 12.3. | Option 1 (owner chose, 7 December 2026) |

Q15 to Q19 answer the review's blockers A1, A2, A8, A11 and A12 and are the only new owner decisions;
see the [response](../audit/2026-12-07-profile-backup-v1-response.md). Q4 and Q8 above are **reopened** by
Q17 and Q16. The recommended answers are Claude's, not the reviewer's, except where the response says "reviewer's
preference".

**v1.4 added no owner question, v1.5 added none that blocks the text, and v1.6 adds none.** Of v1.4's three points, two are closed by the
8 December 2026 decisions and the check: the catch-up **answer** goes **only** to the fallback inbox, recorded as a clarification of 3.11
(section 10.3.1), and the old fallback inbox is kept until every active member has shown the return, with no time limit (section
10.3.4), so "are 7 days enough" no longer arises. The third, whether any existing mechanism should push a return on without a catch-up
(section 10.3.3), stays a stated limit: meeting is enough, and nothing expires.

**Settled in v1.6 (8 December 2026, from the recommended answers of the [v1.5 check](../audit/2026-12-08-profile-backup-v1.5-check.md)).**
V1.5-Q1 to Q5 were put to the checker in v1.5 and are recorded here as settled. None needs a new owner policy; Q5 was decided by the
owner on 8 December 2026.
- **V1.5-Q1: yes.** The evidence of "has applied the return" is the **answered list of the justified hand-over** (section 10.3.4). Its
  sender-return field keeps naming the sender's own return. This reading needs no new field and no new owner policy, subject to the
  validation and persistence rules of sections 10.2 and 10.3.4.
- **V1.5-Q2: no extra showing rule in v1.** A valid outer address is not proof of applying a return, and "authenticated under new
  keys" would need a precise definition before it could be evidence. The chosen hand-over rule and its stated conservative retention
  stay. Any alternative needs a reviewed definition first.
- **V1.5-Q3: prefer, and prompt.** (a) The writer **prefers rendezvous members known to have shown its latest return** (section 3.3),
  without excluding the others. (b) After a **successful return** the app **prompts the person to make a fresh backup**: a **prompt
  only**, with no automatic writing and no promise that an old backup is refreshed. **This prompt is a product item for stage 4**
  (section 17), and turning it into automatic writing would need its own decision. (c) Both failures are stated: a restore holding
  only the **newer** key cannot read the answer of a member still addressing the older one, and an **older backup** cannot read the
  answer of a member that already uses the newer one (section 10.3.4). **Automatic bootstrap can fail** if every available rendezvous
  member addresses a key the restore lacks, and **in-person recovery stays** (section 10.5).
- **V1.5-Q4: the three answer paths are not all the traffic.** Initial set-ups and their resends, and 3.11's existing fallback classes,
  stay fallback-addressed, and **the path trace is build work** (section 10.3.1, with routing assertions in section 14), required before
  stage 3 is declared complete. No new cryptographic policy.
- **V1.5-Q5: yes, keep the key indefinitely** while a counted member is **active and unshown**, as the owner decided on 8 December 2026
  (no time limit). It ends by the group's existing leave and removal rules; no automatic retirement is added, and a timeout or forced
  departure would need a new owner decision and review.

### Owner answers (3 December 2026)

All recommended answers are accepted, Q1 to Q14. Specifically:

- **Q1** include pair secrets;
- **Q2** apply by itself, with a "This wasn't them" action;
- **Q3** change keys at once;
- **Q4** yes, accepting that events made just before the move may be lost;
- **Q5** the authority is confirmed (any admin, or any member of a collective), with the
  in-person route;
- **Q6** lock and offer erase;
- **Q7** two files;
- **Q8** Easy is offered only if the plain body never rests on storage, otherwise not at all
  (no standing file);
- **Q9** rejoin record, 64 groups, refuse and say;
- **Q10 and Q11** as written, subject to the outside review;
- **Q12** same network first, keeping the six-digit code;
- **Q13** review the container and notice first;
- **Q14** correct the docs when the first part ships.

The planner took Q7, Q9, Q10, Q11, Q13 and Q14 as recommended. The owner chose Q8 explicitly
and accepted the rest.

## 17. Order of work

Changed in v1.1: the build-stage items of review B1 to B7 are placed in the stage they belong to. Q15 to Q19
must be answered, and the changed sections reviewed a second time, before the stages they affect start.

1. **Q15 to Q19 are answered** (option 1 each, 7 December 2026). The v1.3 text was checked on 7 December 2026 ("ready to build").
   **Get the review of the v1.6 changes** (sections 3.3, 10.2, 10.3, 10.3.1, 10.3.4, 14, 16 and 17), which answer the v1.5 check ("not
   ready": the bootstrap blocker A1, and build items B1 to B6). The v1.5 changes (sections 3.3, 10.2, 10.3.1 to 10.3.4, 10.5, 13 and 14)
   answered the v1.4 check ("not ready", A1, A2, B1 to B6). The v1.4 text was the first answer to the three gaps the stage 3 build stopped on. **Stage 3
   waits for the review of v1.6. So does the one change below to stage 2's group record**; the rest of stage 2 and stages 4 to 7 do not.
2. **Engine, with tests, no Android:** `YBK1`, `YBS1`, the recovery code and the vectors; the
   export and restore operations; the device epoch; session retirement; notices (`YNP1`).
   - **B1 Exact parsing and canonical rules.** Checked integer arithmetic and overflow refusal (counters,
     epoch plus one); duplicate head handling and parent ordering; duplicate pins, mutes and tab
     references (winner or refusal); the Unicode control-character definition; pair-secret week bounds,
     including a future week; one 32/33-byte member-key rule; the restoring identity is never a rendezvous
     choice; exact bit-to-symbol order and vectors for the check group (it detects a bad code and cannot say
     which group is wrong); canonicalise a typed code before checking or deriving, and refuse non-alphabet
     symbols afterwards; canonical base64url, accepted private IPv4/IPv6 ranges and scope handling,
     non-zero port, and a QR lifetime check on the old phone (the QR has an expiry and no creation field,
     so its maximum lifetime must be decided in stage 6).
   - **B2 Charges, caches and failure.** The attempt budget is charged before signature or bundle work, as a
     separate durable, non-refundable counter (group encryption section 3.11); "nothing is changed" means
     security state, not rate counters. Bound the future-notice queue, conflict records, kind 2 and kind 3
     retries, and repeated-notice reply amplification. Authenticate before raising conflict UI or
     recording a takeover allegation. Bound accepted-notice replay records and fix how their expiry
     interacts with stored replies and pre-keys. Crash and failure injection through engine staging,
     the encrypted snapshot and SQLCipher commit, notice jobs and file deletion. Reconcile the "no
     outbox" restore test with scheduling notices at commit. Extract only the retirement effects of
     section 9.4 and keep the restored friend.
   - **(v1.4) The group record gains the own fallback inbox key.** The stage 2 body reader and writer
     (`endpoint/src/backup/body.rs`), the export and restore in `endpoint/src/engine/backup.rs` and the stage 2 vectors change
     for the 32-byte field of section 3.3 and its two checks (section 3.4). The format version stays `1`: nothing has been released,
     so there are no old files to read, and the owner has said not to plan migrations for an unreleased app. Only the stage 2
     tests that build a group record change; the rest are untouched. **Changed in v1.5 (check B6): these stage 2 format changes come
     first, before stage 3 resumes.** The reader, the writer, the minimum-length accounting and the vectors change **together**, the
     vectors are **executable** (they run in the engine's tests, not only written in this document), and the **second implementation
     check** is kept. Group work resumes only on top of them. The larger-group, allowance, restart, missing-parent and deletion
     experiments of the stage 3 tests (and the capture-and-deletion experiment of group encryption 3.11) are **preserved**, not
     dropped when the return shortcut is replaced.
   - **B5 Randomness and rollback.** Tests for different generated key material and session identifiers on
     repeated or older restores, saved set-up replay records, and rollback before and after notice acceptance.
     Define what "new IDs never reused" means when allocation counters are not backed up (registration IDs
     come from a small domain, so equality is possible and is not key reuse). State the rollback boundary
     of section 2 rule 3. Do not assert universally rising epochs from stale backups.
3. **Groups, with tests:** `MemberReturn`, `BackupPolicy`, `YGH2` and epoch-first generation order, the
   effective-return rule. (v1.4) The first build of this stage stopped at section 10.3 on three gaps; it is resumed
   from the v1.4 text: the answer's address and the old fallback inbox (10.3.1), zero heads (10.3.2), the return reaching every
   member and the in-person route (10.3.3, 10.5), and the `YGH2` layout of section 10.2, which the build already follows. The
   stage 3 tests that handed the return from one engine to another directly are replaced by the real-restore test of section 14.
   The change to which inbox a catch-up answer is sent to touches `endpoint/`, a protected file, and needs the owner's approval
   in the session that makes it. **Changed in v1.5**, three further protected changes each need that approval: the answer, its
   replay and its retries go **only** to the fallback inbox (B1, section 10.3.1); the hand-over sent on applying a return is justified
   and names the return (section 10.2); and the engine keeps the old fallback keys, the outstanding set and the label expansion in its
   store (section 10.3.4, with the label expansion of 10.3.1 item 1). The first catch-up answer's address, and every test of
   sections 10.3.1 and 10.3.4, are checked against **a build in which the stage 3 shortcut is gone**. **Changed in v1.6 (8 December
   2026):** the build also carries the **build obligations of the v1.5 check**, each a described behaviour and not a new policy:
   while `returning`, accept the authenticated full-log replies on the sessions the phone opened to the saved rendezvous members,
   keeping `Body3::Log` distinct from `Body3::Ygc1` (A1, section 10.3.4); recompute retirement from the current resolved log,
   reinstating a key when a concurrent admission is found later (B1); one per-key predicate, with the showing and the removal of the
   last outstanding entry recorded atomically and recovered after a crash (B2); store the answered list with the generation, resend it,
   and keep the 16-reason cap with its conservative outcome (B3; stage 3's `rotate_own_key` passes an empty list today); trace the
   pre-application paths, including `queue_session_message`, and assert fallback routing for set-ups and resends (B4, V1.5-Q4);
   install R1's key in the stale-backup case, and make the positive routing test carry data only by emitted envelopes (B5); and add
   the A1 bootstrap regression to the suite (B6). Each needs the owner's approval of the protected-file change in its own session.
   - **B4 Recovery availability and scale.** Correct the delay claim (done in section 10.3). Test a
     128-member group, many shared groups, full replay stores, changed membership, missing parents, removed
     rendezvous members, every saved rendezvous having restored or replaced its bundle and inbox
     (an honest in-person recovery, no promise of automatic return), how a returning store with no log
     authenticates a full log from genesis and binds it to its saved heads, that processing a return never
     deletes the catch-up session needed for its answer, and the in-person existing-member route in both
     pairing orders. A copied group ID alone gives neither a valid signature nor an inbox secret. No new
     unauthenticated post-quantum-work route is added. Repeat the capture-and-deletion experiment of group
     encryption section 3.11 with section 10.3's flow.
4. **Android: Off, Easy and Strict.** The setup question, settings, the restore screen, the rules
   XML, the backup agent and the real-phone checks. **Changed in v1.6 (8 December 2026, V1.5-Q3): a product item.** After a successful
   return the app **prompts the person to make a fresh backup**. It is a prompt only (no automatic writing, no promise that an old
   backup is refreshed), reads the group's promoted state from the engine, and its wording and placement are UI work. It follows the
   design direction and the rule that no screen invents delivery or routes.
   - **B3 Android platform verification.** Check Android's documentation for the exact cloud encryption
     condition on the versions used. Test cloud encryption on and off, screen-lock removal and change,
     OEM and transport variants, API 26 to 27 and 28 to 30 exclusions, API 31 and later rules,
     custom-agent behaviour, measurement and preflight calls, process death, and restore callbacks
     (including whether app code has run before first launch). Write the `device-transfer` exclusion.
     Verify that engine secrets and Arti or other device-local state enter no permitted path. No Android
     result exists yet.
5. **A place you choose:** the file picker, the scheduled rewrite (or the on-request write if Q15 is
   option 2), read-back and the warning.
   - **B6 Durability and code lifecycle.** The rules written into section 6.3, tested as listed there.
6. **Phone to phone:** the transfer operations, `YTR1`, the screens, the connection.
7. **Two-phone and three-member group tests on real phones.**
   - **B7 Threat model, test assertions, superseded wording.** Add each A finding's adverse trace as a
     required test or a stated limit: a stale backup after leave or removal, concurrent returns in every
     arrival order, a return changing dependency validity, retained old-epoch traffic, a 29-day rewrap
     across weeks, an early bootstrap, active interception after QR capture, loss after commit. Test
     bounded transfer framing, exact handshake lengths, sequence order and duplicates, cumulative size before
     allocation, timeout and cancellation. Fix decoded-photo memory limits. Fold the accepted answers Q1 to
     Q14 into the main text when the first part ships. Treat the old internet-relay credentials and
     route creation as obsolete requirements to reconcile with the current endpoint, not a relay feature.
     Keep the local carrying-store backup exclusions. A separate short TCP connection is feasible without
     editing mesh files, but a review must check that a future implementation does not.

Each protected change goes through the owner's direct approval, one session at a time, and
an emulator result alone is never read as evidence of Android's backup behaviour, physical
validation or production readiness.

# Proposal: local storage for your own messages, keys and groups

**Current status (4 December 2026): built and in the debug app, not independently audited. The 2-day confirmation before a forward clock jump (§8) is not built. The status line below is kept as the review history.**

Units: 1 KB = 1,000 bytes, 1 MB = 1,000,000 bytes (owner decision, 29 November 2026).

**Status: draft for review; do not implement.** Revised after Codex's fifth to seventeenth reviews of the
v3.1 update (28 November 2026; the fifteenth to seventeenth were by Gemini, not Codex; the eleventh to sixteenth changed §5, and the seventeenth dropped the nearby clock query from §8 rule 3; the twenty-second, by Codex (group only), scoped the join request record to the pairing attempt and stored the group binding with the pairing attempt; the twenty-first, by Codex (group only), added the join request row and the third split operation in §4 and §5; the twentieth, by Codex, moved the hand-over cap after decryption in §4 and §5; the nineteenth, by Codex, added the erasure-pending marker, the reissue comparison data and the hand-over processing count in §3 and §5, and corrected the `TEMP_STORE` and arm64 wording; the eighteenth, by Codex, added §2a (stored formats), the session namespaces in §3, the key-erasure checkpoint in §5, the low-storage table in §5 and the re-sent group key row) and needs another review. Per `AGENTS.md` this changes how keys and
messages are encrypted and saved on the phone, so it must be reviewed before any code is
written. It ships in the same update as [local mesh v3.1](local-mesh-v3.1-group-envelopes.md)
(owner, 27 November 2026). Every phone is re-paired in that update, so nothing is
migrated: the old storage is deleted.

**Audience: reviewers, maintainers and coding agents.** Read with the
[endpoint contract](../android-endpoint-v1.md) ("Native boundary and durable state") and
audit findings 5 and 7 in the [security audit](../audit/2026-11-25-security-audit.md).

## Problem

Today everything the encrypted messenger keeps lives in **one encrypted file** of at
most 8 MB (`messaging/endpoint-v1.bin`): identity keys, every contact's libsignal
session, pairing attempts, unsent messages, the record of received messages, cached
receipts and the whole chat history. Every operation passes the whole file into the Rust
endpoint as JSON, gets a whole new file back, and Android re-encrypts and rewrites it
before anything is sent or shown. That made "all or nothing" easy to get right for the
test build, but it cannot carry real use:

- **The cost grows with your history.** Every message, receipt and key change rewrites
  and re-encrypts the whole file, and every operation parses all of it (audit finding 7).
- **Hard stops** ([`engine.rs`](../../endpoint/src/engine.rs)):
  - once **512 messages** are saved in total, **every new incoming message is refused**
    until history is cleared, and a contact can cause this on purpose (audit finding 5);
  - at most **448 unsent messages** may wait for a receipt;
  - at most **4,096 received messages** are remembered per 24 hours, and past that new
    ones are refused;
  - at most 64 control messages and 64 contacts.
- **It cannot grow to 128 contacts:** each libsignal session may be up to 512 KB, and
  128 of those do not fit in 8 MB.
- **Group state has nowhere to live.** `groups/` keeps its event log only in memory, and
  works out the group's state from the whole log for every new event.
- **The profile name and colour** sit in plain Android preferences (`yap_profile`), not
  encrypted.

## Goals

1. Each change writes only what changed. Cost does not grow with history.
2. Keep the rule that makes the current design safe: a change to keys, messages, the
   received record, receipts and the outbox is saved **completely or not at all**, and
   nothing is sent, acknowledged or shown until it is saved.
3. Everything encrypted at rest under a key held by the phone's secure hardware, as
   today.
4. No fixed message counts. Limits come from storage space, with fair shares so one
   contact cannot block the others.
5. Opening the app does not depend on how much history there is.
6. Deleting really deletes the records.
7. Established, maintained components only.

## Proposed design

### 1. One database, owned by the Rust endpoint

A single **SQLCipher** database, `messaging/yap-store-v1.db` in `noBackupFilesDir`,
opened by the Rust endpoint through `rusqlite` with its bundled SQLCipher build (both
pinned, as libsignal is). **Crypto provider (planner decision, 28 November 2026):**
LibTomCrypt 1.18.2, built as in `experiments/sqlcipher-store/`. SQLCipher supports it,
and it builds on the Windows development machine and in Linux CI without Perl (the
stock OpenSSL provider did not build on the Windows machine). Its speed is
unmeasured and goes into gate 6's measurements; gate 1's results apply to that
provider only, and a change of provider means rerunning gate 1. Decided (owner, 28 November 2026): SQLCipher encrypts every
database page, so a seized file shows only one encrypted file of a certain size, not
how many messages each chat has. An earlier draft used redb with per-record encryption,
which left per-chat counts and sizes visible.

SQLite gives all-or-nothing transactions that survive power loss (write-ahead log,
`synchronous = FULL`), and lets screens read a consistent state while a write is in
progress.

The Rust endpoint opens the database itself. Snapshots no longer cross the native
bridge: Android sends a small request ("send this text to this contact", "here is an
envelope") and gets a small result back. One serial worker still does all writes, as
today; screens read history through read-only transactions, page by page.

### 2. Encryption at rest

- **Store key.** The endpoint makes a random 32-byte store key, used as SQLCipher's raw
  key (no passphrase stretching is needed for a random key). Android wraps it with
  AES-256-GCM under a non-exportable Android Keystore key (alias
  `org.yapmessenger.store-v1`) and saves the wrapped key in
  `messaging/store-key-v1.bin`. Each start unwraps it and hands it to the endpoint once.
- **First start, in this order:** create the Keystore key; make and wrap the store key;
  write the wrapped key to a temporary file, sync it and rename it into place; only then
  create the database. Recovery at start:
  - wrapped key and database both present: open normally;
  - wrapped key present, no database: an interrupted first start; delete the wrapped
    key and alias and start again;
  - database present, wrapped key or Keystore key missing or unreadable: **fail
    closed**, never create a new identity over it, and tell the user the store cannot
    be opened;
  - neither: first start.
- **SQLCipher settings** (page size, KDF iterations set for a raw key, HMAC algorithm)
  are fixed in the code and recorded in `meta`; changing them is a schema change.
- **What someone with the files but not the key learns:** the size of the database,
  its write-ahead log and the attachments folder, and when they changed. Not who, not
  what, not per-chat counts.
- **Whole-store erase.** Deleting the Keystore key and the wrapped store key makes the
  database unreadable, apart from flash remnants written before.
- **Not protected:** a phone that is unlocked and running, with the store open; and
  **rollback**, where someone replaces the whole database with an older copy. Encrypted
  pages stop changes, not a complete older file. That stays open (see "Open questions").

### 2a. Stored formats: what is exact now and what Gate 1 writes first

*Eighteenth review A1 (owner, 28 November 2026).* Anything that leaves the phone, or is
protected or bound by a key, has its exact bytes written here or where the section
named says. For ordinary local-only database tables, a complete typed schema is **gate
1's first output** and must be reviewed before any integration relies on it.

**1. Wrapped key files** (built only on the AES-256-GCM and Android Keystore choices
in §2). One layout for `messaging/store-key-v1.bin` and `messaging/carrier-key-v1.bin`:

| Field | Bytes |
| --- | --- |
| magic: ASCII `YSK1` (endpoint store key) or `YCK1` (carrier store key) | 4 |
| format version, value 1 | 1 |
| nonce length, value 12 | 1 |
| nonce (the 12-byte GCM nonce the Keystore generated for this wrap) | 12 |
| ciphertext length, value 48 (big-endian) | 2 |
| ciphertext: the 32-byte key, then the 16-byte GCM tag | 48 |

The file is exactly 68 bytes. **Associated data** is the first 5 bytes (magic and
version), then one byte holding the length of the Keystore alias, then the alias as
ASCII (`org.yapmessenger.store-v1` or `org.yapmessenger.carrier-v1`), so a wrapped key
cannot be moved to the other store or another alias and still open. A file with the wrong
length, magic, version, nonce length or ciphertext length, trailing bytes, or a tag
that fails is treated as unreadable (the recovery rules above and in §3 apply). No key
is ever derived from a passphrase.

**2. Records whose exact bytes matter.** Some records are hashed, signed, compared
or sent again. Each is stored as **one opaque value equal to the exact bytes defined in
the section that owns it**, never rebuilt from fields, so a repeat is byte-identical.
These are: the cached kind 03 and kind 04 pairing bootstrap bytes (encrypted pairing
§3); the cached receipt (the exact `YEP1` receipt bytes); a cached friend accept and
the cached kind 04 reply (pairing §5, the layouts there); and the **cached catch-up
reply, kept as the exact libsignal message bytes that were sent** (group §3.11), with
its creation time (8, big-endian milliseconds) and the 7-day deadline stored beside it
as separate columns. The outer layer is not stored: it is redone when a retry is
re-wrapped (group §3.4). Every such value has a 1-byte record version (value 1)
stored with it, and a reader refuses a version it does not know.

**3. Libsignal records** (sessions, pre-keys, signed and Kyber pre-keys, sender-key
states) are stored as **opaque blobs in libsignal's own serialisation**; this proposal
does not define their inner bytes.

**4. Everything else is a typed schema, written first by gate 1:** for each table in §3
and for the carrier rows, copy reservations, acceptance and expiry indexes, own
counter and marks, work records, cached rate records, retirement, file-delete, reset
and publication intents, epoch, share and cursor records and the outer-budget record:
the table, its columns and their types, its key, optional fields, and the schema
version in `meta`. It is reviewed before any integration relies on it. The same
first output includes the **small-request native API** (the requests and results that
replace the whole-snapshot bridge, §1 and "What changes elsewhere"), and B15 covers its
end-to-end check. Measured sizes and page costs stay with gate 1 (B1).

### 3. What is stored

| Table | Holds | Replaces |
| --- | --- | --- |
| `identity` | Identity key pair, registration ID, prekey counters | snapshot |
| `prekeys` | One-time, signed and post-quantum prekeys | snapshot |
| `contacts` | Per contact: identity, name, sender hint, pair-secret week state, recognition switch | snapshot |
| `sessions` | One libsignal session per **contact**, keyed by the contact's identity, at most 512 KB each (never shared with a group session, even when the same person is both) | snapshot |
| `pairing` | Pairing attempts from Confirmed until their resume window ends: reserved pre-keys, `psk`, handshake hash, roles, commitment and cached bootstrap bytes; for a group join also the **group binding** (group, attempt, peer, role, deadline and invitation progress, saved in the same transaction as the session changes; twenty-second review A1; for a joiner before the first `06`, the state "group join, not yet bound", recorded at the QR scan and resumable like a bound one, twenty-fourth review A1; the peer's 101-byte `03` record is saved too); earlier states are memory only and a restart cancels them (encrypted pairing §3) | snapshot |
| `friend_requests` | Friend requests sent and received through groups, with their cached accepts (encrypted pairing §5) | new |
| `history` | Per contact or group, in order: messages, status, route, attachment references | snapshot, 512 limit |
| `outbox` | Unsent envelopes with copy counts and reservations (mesh v3.1 §1.4) | snapshot, 448/64 limits, host memory |
| `received` | Received-message records until each message's expiry, with the cached receipt | snapshot, 4,096 limit |
| `seen_last_copies` | Relay keys of last copies dropped, for 24 hours (mesh v3.1 §1.3) | new |
| `group_log` | Each group's signed events, with the results already worked out at insertion | memory only |
| `group_state` | The group's state at its current heads | recomputed each time |
| `group_sessions` | One-to-one libsignal session with **every** member of a group, contact or not, keyed by **(group ID, member identity)**. It is separate from the contact session in `sessions`, and each is retired on its own: removing a contact never deletes a group session, and leaving a group never deletes a contact session (eighteenth review A7) | new |
| `group_prekeys` | This phone's group bundles, replaced monthly, and the record of base keys used with each last-resort pre-key (group encryption §3.2) | new |
| `group_keys` | Own and received sending keys and label keys by generation, at most 8 per member (§3.6) | new |
| `group_inboxes` | Own fallback and current inbox keys per group, and every member's known inbox keys with their generation (§3.11) | new |
| `group_pending` | Pieces waiting for acknowledgement, and each sender's restart-durable count of hand-over pieces processed this hour (§3.6; nineteenth review A6) | new |
| `group_accepted` | Accepted-piece records keyed on (sender, group, generation): the set of accepted hand-over digests (at most 4), the acknowledgement sent, and the **non-secret comparison data** (distribution ID 16, generation 4, sender-key signing public key 33: 53 bytes, nineteenth review A1) that lets a later reissue be compared after the keys are erased; plus each sender's highest generation installed (8 bytes per sender) for the whole membership (§3.6, "Repeated pieces") | new |
| `attachments` | Manifests, file keys, reservations and received byte ranges (attachments §1, §4) | new |
| `profile` | Your name, colour, onboarding flag, Enhanced security switches | plain preferences |
| `meta` | Schema version, SQLCipher settings, working time (§8), the space accounting in §5 | snapshot |

Memory only, never written: link states, the address-label and piece-label lookup
tables, and the recognition key table (mesh v3.1 §3.3).

**The carrier store** for other people's envelopes moves from today's plain
`relay-v1.redb` into a **second SQLCipher database**, `messaging/carrier-v1.db`, under
its own random key, so a seized phone does not show which envelopes it carried. Its key
lifecycle is its own: Keystore alias `org.yapmessenger.carrier-v1`, wrapped key in
`messaging/carrier-key-v1.bin`, created in the same order as §2. Unlike the endpoint
store, it holds envelopes carried for others plus this phone's own-only rows
(messages for it still waiting to be opened, §5), all of which can be received
again, so if its key is missing or unreadable,
the carrier database is deleted and a new empty one created, without stopping the app
(carried envelopes are lost, which v2 already allows on eviction). It keeps its own limits (10,000 envelopes, 64 MB; own-only rows have a separate quota, §5) and uses the
same working time (§8). Its acceptance-time and expiry indexes live inside the
encrypted pages, so scans do not need to decrypt each envelope. *For review:* the CPU
and write cost on a busy carrier, to be measured.

### 4. Saving: all or nothing

Each endpoint operation is **one write transaction**:
1. Read the records it needs (the contact, its session, the received record).
2. Run libsignal against in-memory store adapters that read through the transaction and
   collect changes.
3. Write every changed record: session, history row, received record, receipt, outbox
   changes, the highest time seen.
4. Commit. Only after the commit returns does the operation hand back ciphertext to
   send, an acknowledgement, or a screen update.

Any error aborts the transaction and nothing changes, which keeps today's rule that a
failed operation never half-advances a session. **One exception, by design:**
admission charges (the set-up allowance and phone-wide set-up limit in group
encryption §3.11, the work gate and shares in §5, and reply-rate counters) are
committed in their own small transaction **before** the operation starts, so a
failed operation still uses up its charge. (The hand-over cap in group §3.6 is the
exception that proves the rule: it counts hand-overs acted on **after** decryption, in the
same transaction as the session change, because a hand-over cannot be told apart from
other pairwise messages before then; twentieth review A2.) They hold only counters, never keys,
sessions or messages. A crash before the commit leaves the
store as it was; after the commit, the work is done and any resend is an exact repeat
that the received records already handle.

Attachment files live outside the database (§7a), so they follow a separate,
stated order instead of sharing the transaction.

### 5. Limits without hard stops

The review pointed out that "it expires in 24 hours" bounds age, not bytes or work, and
that disk exhaustion is not a fix for audit finding 5. So the limits are **bytes,
counted before writing**, with room kept back for what must never be refused.

- **Space accounting.** `meta` keeps a running byte count per chat (history and its
  attachments), per group (log, keys, sessions, pending pieces), and for the shared
  tables (outbox, received, seen last copies). Each write adds its size to the right
  count in the same transaction. The real file sizes (database, write-ahead log,
  attachments, staging files) are checked against these counts at every start.
- **Overall limits** the user can see and change in Settings: **2 GB** for messages
  and group data (32 MB of it set aside for the own quota, §5), **5 GB** for attachments (attachments §4). Raising either checks the
  phone's real free space first.
- **The physical floor,** checked before every write transaction and every attachment
  chunk, not only at start, against the phone's real free space (counted record sizes
  are not file sizes). Both stores draw on the same free space, so there are fixed
  tiers (fifth review finding 7):

  | Real free space | What may write |
  | --- | --- |
  | 1 GB + 512 MB or more | everything, including the carrier store |
  | 1 GB + 256 MB or more | everything except new carried envelopes |
  | 1 GB + 32 MB or more | only essentials (below), shrinking operations, checkpoints and space reclamation |
  | less | only checkpoints, space reclamation, cleanup batches and deleting files (see the page allowances below) |

  **Physical size of a write** (sixth review finding 4). What a transaction costs on
  disk is the pages it changes, not the bytes it adds: an update or a deletion (with
  `secure_delete` on) can change many pages while adding nothing. So every write
  transaction has a **page allowance** by class.

  **How the allowance is enforced** (seventh review finding 5). Watching the
  write-ahead log during a transaction does not work: SQLite can keep changed pages in
  its cache and write them only at commit, too late to roll back. So the bound is
  worked out **before** the transaction starts, from what it will touch: the estimate
  is the sum of the maximum encoded sizes of the rows it will write or delete, each
  rounded up to whole pages of the pinned page size (usable bytes per page, not 4,096: SQLCipher reserves 80 bytes of each page, so 4,016 of 4,096 are usable), doubled, plus 16 pages for
  indexes and accounting. With 4,016 usable bytes (Codex's ninth-review arithmetic): one
  512 KB row is `2 × ceil(512,000 / 4,016) + 16` = **272** pages, two such rows are
  **526** (over the essential allowance of 320), and a 64 KiB row is **50**.
  **Owner decision, 28 November 2026 (oversized records):** libsignal can build session records far over 512 KB (measured up to 19.1 MB). The app's `SessionStore` adapter refuses any commit that would store a session or sender-key record over 512 KB: the transaction rolls back and delivery from that contact stalls until the session is replaced. libsignal is not patched and its bytes are not edited. The cost is that a contact whose session grows past the bound stops delivering until re-pairing. *Open note, not a decision:* no per-contact set-up limit exists yet, so nothing yet stops a contact reaching the bound.
  **Owner decision, 28 November 2026 (hand-over accept):** the sender-key hand-over accept has its own allowance of **352** pages, just above the measured worst case of 340. Every other allowance is unchanged. A real
  operation adds its other rows too. These figures replace the earlier 272, 528 and 48.

  **Record and operation contract** (eighth review finding 3).
  - *Every record type has an encoded maximum.* Known ones: a session 512 KB, an
    envelope 64 KiB, a group event 8 KiB. The rest (history row, sender-key state,
    pending and cached pieces, friend requests, admission counters, each index) get
    their maxima written into §3's table as the **first output of gate 1** ([gates before integration](local-mesh-v3.1-group-envelopes.md#gates-before-integration))
    below, before any code depends on them. Group state is stored as **one row per
    member and one row per open proposal, election or warning**, each at most 8 KiB,
    so a governance step changes a bounded number of rows; if any derived group state
    cannot be split that way within the bound, gate 1 fails and the layout is
    redesigned first.
  - *Atomic operations only refuse, never split.* Any operation that runs libsignal
    (decrypt, encrypt, a set-up) commits its session change, history, receipt and
    output together or not at all. If its estimate is over its class allowance, it is
    refused, and gate 1 must show that no valid operation is intrinsically oversized.
  - *Two-stage operations, with a saved input.* Only three kinds may be split, each
    with a durable intent: **cleanup** (as in §7), **a join request** (`YGJ1` kind 1,
    below, twenty-first review A3, scoped to the attempt by the twenty-second review A2), and **a group piece carrying inner
    contact material** (friend bootstrap): stage 1 decrypts the group piece, commits
    the group session change and saves the inner bytes as a pending input in the same
    transaction; stage 2 processes those saved bytes against the contact session and
    deletes the pending input in its own commit. A restart repeats stage 2 from the
    saved input. The pending input counts against the endpoint quota until stage 2
    commits.
  - *Retirement is bounded by construction:* the first transaction (§7) only sets the
    mark, raises the generation and deletes a bounded number of small secrets; outbox
    entries are cancelled **logically** by the mark (unsent reservations released,
    possibly-sent ones treated as spent, as in mesh v3.1 §1.4), not rewritten one by
    one.

  **Gate 1's measurement** (eighth review finding 4). Whether the estimates really
  bound the pages written is checked on the pinned SQLCipher build before dependent
  work, in a test harness, never in the app's own commit path:
  - each test operation runs on its own connection right after a truncating
    checkpoint, so the write-ahead log starts empty and the frame count SQLite's
    write-ahead-log hook reports after the commit is exactly what that transaction
    appended; the harness also checks that the hook was called for every
    **committed** transaction (a committed test where it was not called fails). The hook
    never fires for a rolled-back transaction, so for those the check is the file
    lengths below, not the hook. Installing the hook replaces SQLite's automatic
    checkpoint, so the app runs its own checkpoints (as this section already says) and
    the harness checks that none ran in between;
  - peak space is measured too: the sizes of the database, log and any temporary files
    are sampled after every statement and at commit, with cache spill both on and
    off, and for rolled-back transactions. Peak space is taken from **file lengths**,
    not from the hook's frame count: with a small cache and spill on, a rolled-back
    transaction left 251 frames (about 1 MB) in the log. The Android build uses no
    temporary files (`TEMP_STORE` 3), so that figure should always read 0 there; the
    desktop experiment build has `TEMP_STORE` 2 and may use some, so every result records
    its platform and setting (nineteenth review);
  - **pass condition:** for every operation type at its maximum record sizes, frames
    appended and peak extra space are at most its estimate; any excess fails the gate
    and the layout or estimate is revised first;
  - the hook always returns success: it is an observer, and a commit it reports has
    already happened.
  - **First run** (28 November 2026, `experiments/sqlcipher-store/`, desktop and
    Android x86_64 emulator, the yap_test AVD, Android 15, API 35; not a real phone): 56 of 56 measured runs
    passed with about 2x headroom, on **seven cases only**. Not yet tested, and still
    gate 1 work: history rows, sender-key state, group state, retirement, and a full
    session plus history, WAL reuse across several commits, and real flash. This is a
    feasibility result, not an audit.

  | Class | Changed pages at most | Allowed down to |
  | --- | --- | --- |
  | Ordinary (messages, carried envelopes, state) | 1,024 (about 4 MB) | its tier line above |
  | Essential (receipts, key changes, governance, pairing, accounting) | 320 (about 1.3 MB, enough to rewrite one maximum-size session) | 1 GB + 32 MB |
  | Sender-key hand-over accept (own class, owner decision 28 November 2026) | 352 (measured worst case 340) | 1 GB + 32 MB |
  | Cleanup batch (deleting retired data, marking files to delete) | 1,024 | 64 MB free in all |
  | Checkpoint and reclamation | `incremental_vacuum(256)` steps | 64 MB free in all |

  Before a transaction starts, twice its page allowance must fit between the real free
  space and its line, so one write cannot jump a tier. An attachment chunk adds at most
  64 KiB. Both stores check the same real free space at the start of every
  transaction, and the carrier stops first because its line is highest. Cleanup and
  reclamation free space, so they may run below the 1 GB floor, down to 64 MB free;
  below that Yap writes nothing and shows that the phone is full. Below the
  second line the app shows "Phone storage almost full". Another app filling the phone
  has the same effect. **No floor can guarantee progress** if another app takes all the
  space: Yap then stops writing, keeps what it has committed, and says so.
  - **Reclaiming space.** Both databases are created with `auto_vacuum = INCREMENTAL`
    and `secure_delete = ON`. Setting the mode does nothing by itself: after any commit
    that frees pages, a background step runs `PRAGMA incremental_vacuum(256)` (256
    pages) at most once every 10 seconds until no free pages are left. A full `VACUUM`
    is never run, because it rebuilds the database through a temporary copy that can
    need up to twice its size.
  - **After a key-erasure step** (deleting group keys or retained secrets: a generation's
    keys, a deleted weekly pair secret, a retired contact's or group's secrets, expired
    pins), a **truncating checkpoint runs within 60 seconds while the app is running**
    (eighteenth review A8). **Recovery** (nineteenth review A3):
    - the transaction that deletes the keys **also sets a durable "erasure pending"
      marker in `meta`**, holding the working time it was first set;
    - **on every start**, if the marker is set, the truncating checkpoint runs **before
      normal work**;
    - the marker is **cleared only after a truncating checkpoint has succeeded**;
    - a reader block or an **I/O failure** is retried every minute;
    - the checkpoint counts as **cleanup work**, so it may use the existing cleanup page
      allowance below the storage floor (§5, tiers);
    - **while the marker is set, the deleted keys may still be readable with the store
      key** in the database's working file (and the flash and old-copy limits in §7 apply
      after it clears);
    - there is **no prompt**. If the marker has been set for **more than 10 minutes**, the
      existing storage status line on the storage settings page shows "Finishing
      deleting old keys";
    - the 60-second deadline holds only **while the app is running**; if the app is
      stopped, or the storage floor stops writes, it is met at the next start and
      progress instead. This is not secure flash erasure (§7). Gate 3 measures how long
      the exposure lasts.
  - **The write-ahead log.** After any commit that leaves it over 16 MB, a passive
    checkpoint runs. If it is still over **64 MB**, a truncating checkpoint waits up to
    1 second for readers; if that fails too, ordinary writes to that store pause, as in
    the third tier, until a checkpoint succeeds. Read transactions for screens are
    short (one page of history each); the worker holds no read transaction across a
    radio wait.
  - **A failed commit** (disk full or an I/O error) is rolled back. Nothing it would
    have acknowledged is acknowledged, the store moves to the tier the real free space
    now gives, and the work is retried only after a later free-space check passes.
  - Tests: another app filling the disk while both stores write; a blocked reader
    holding the log; a commit failing with disk full; deleting a chat at each tier;
    incremental reclamation after a large deletion.
- **Kept back for essentials: 64 MB**, used only for receipts, acknowledgements,
  group key changes, governance events, pairing and the space accounting itself.
  Operations that only shrink the store (receipts that clear the outbox, deletions)
  are always allowed, within the physical floor's tiers.
- **Bound on admission work** (owner decision, 29 November 2026). Decryptions run **one at a time**, and each holds at most one envelope plus one session record in memory, so peak memory and CPU while decrypting do not grow with the number of senders. With the hourly counts below (shares at most 12,000 an hour in total, shared gate 6,000 in total) this bounds the work. It adds no new numbers.

- **One admission order for incoming messages** (fifth review finding 8). Whether
  something is an essential is known only after decryption, so:
  1. **Work gate, before decryption** (sixth review finding 3; owner, 28 November
     2026: everyone gets a guaranteed share). Each contact and each group sender
     has a **guaranteed share of 60 decryptions an hour** that no other contact can use
     up (see the stated limits below for strangers and group members): these do not
     count against the phone-wide gate. Beyond its share, a sender may
     use the **shared gate**: at most 2,000 an hour per sender and 6,000 an hour in
     total. Over both, the envelope is not processed. A sender's own share is used by
     whatever it sends first, so a contact who floods can delay only its own receipts
     and key changes.

     **How shares are set** (seventh review finding 3). Shares belong to identities, so
     one person who is a contact and in several groups has one share. Each **working-time
     hour** is an epoch. At its start, the phone counts the eligible identities (its
     contacts and the current members of its groups) and gives each the same whole
     number of decryptions: 60, or `floor(12,000 / eligible)` if that is smaller. So
     the shares are fixed in advance and together never exceed 12,000. With no eligible
     identities nothing is allocated. **Over 12,000 identities** (owner, 28 November
     2026, eighth review finding 1: absurd in practice, so they take turns): the
     identities are put in a fixed order (by identity key) and each hour the next
     12,000 in that order get a share of 1; the rest may use only the shared gate that
     hour. **The cursor** (ninth review finding 3) is the identity key of the last
     identity served, not a position number. The next epoch starts at the first
     eligible key **after** that key, wrapping round to the smallest. An identity that
     leaves is simply skipped, and one that joins takes its place by key, so the cursor
     sweeps the whole key range in order whatever the churn. Only epochs actually
     allocated move the cursor; hours skipped by a forward clock jump do not. When the
     population falls to 12,000 or fewer, everyone gets an ordinary share and the
     cursor is kept for the next time it goes over. *Promise* (narrowed after the tenth
     review, finding 1): only for a **fixed** eligible set of N identities is each one
     served within `ceil(N / 12,000)` allocated epochs. If identities keep joining and
     leaving, newcomers can be served before an identity already waiting, so there is
     **no waiting-time bound under churn**: an accepted limit, in a case the owner
     judged absurd in practice (more than 12,000 people known to one phone). The epoch's eligible set, cursor and spent counts are
     committed before the epoch's first allocation is used, so a restart or a clock
     moved back into an epoch already visited reuses that accounting and never mints
     it again. Tests: the 12,001-key case with the smallest key leaving and a larger
     one joining each hour; joins and leaves either side of the cursor; an empty
     epoch; crossing 12,000 both ways; a forward skip; a revisited hour.
     Someone who becomes eligible during the hour gets a share from the next hour; until
     then they may use only the shared gate. Nothing is taken back from a share already
     used.

     **What a share is charged for** (seventh review finding 4). A label is visible to
     anyone and proves nothing, so the share is charged only once the **outer layer has
     opened**, which a stranger who copied the label cannot do, and an unknown label
     gets no share at all. For a contact the outer key comes from the pair secret, so
     only that contact can spend its share.

     **The outer-attempt order** (eighth review finding 2). The unit is **one outer
     AEAD trial**: one candidate key tried on one outer layer (a batch can need up to
     32, local mesh and group encryption §3.11). In order: (a) label lookup, which is
     free and says which identity the label belongs to; (b) before each trial, one
     unit is taken, whether the trial then succeeds or fails and with no refund, first
     from that identity's **reserved outer tries** and then from the phone-wide
     **shared outer budget of 6,000 trials an hour**; (c) if both are used up, no trial
     is made (what happens to the envelope is in the receive table below); (d) a trial
     that opens attributes the envelope to the identity it claims, and only then step
     1's share or shared gate is charged for the inner decryption; (e) outer layers
     opened before the mesh `ACK` are not tried or charged again in the same run; after
     a crash, opening may start again (see "A trial is not journalled" below).

     **Reserved outer tries per person** (owner, 28 November 2026, ninth review
     finding 1). So that the guaranteed share really is reachable, every identity with
     a share in this epoch also gets **2 reserved outer tries per unit of share** (120
     for a share of 60, 2 for a share of 1), which only trials on that identity's own
     labels can use. Other contacts' traffic, however heavy, uses its own reserves and
     the shared budget, never this identity's. Reserved tries are set, saved and
     rotated with the shares, so together they never exceed 24,000 an hour, plus the
     6,000 shared.

     **Counting.** Reserved and shared outer counts are kept in memory and saved at
     least once a minute while trials occur, and at shutdown, to avoid a write per trial. *Stated:* this is
     an approximate budget, not a hard cap: each crash can forget up to a minute of
     trials (the longest gap between saves), and repeated crashes can repeat that. It is not one of the durable
     admission charges in §4. The inner shares, by contrast, are saved per epoch.

     **The receive table** (ninth review finding 2), which group encryption §3.11's
     receive order follows. "A unit" means one reserved or shared outer try for the
     identity the label belongs to. The mesh `ACK` is irrevocable once sent (step 6 of
     that order).

     **The `ACK` never depends on the budget** (tenth review finding 3). If running out
     of outer tries made a phone withhold its `ACK` only for labels it recognises,
     anyone could test which phone recognises a copied label by comparing `ACK`s. So
     every phone decides keep, drop or own message and sends its `ACK` exactly as it
     would with budget to spare.

     **Custody never depends on recognition** (eleventh review finding 2). What a phone
     stores, wants, declines and offers onwards for an envelope is decided by the
     ordinary carrier rules alone (mesh v3.1 §1.3–§1.4), exactly as for an envelope it
     does not recognise. A split allocation is carried and offered like any other. The
     only extra for a recognised envelope is a local **own mark** on its carrier row,
     never visible on the wire. A local decryption failure on a row in the carrier quota clears only the own mark and
     work record, never the carried copy (group encryption §3.11). **On a terminal
     outcome for an own-only row** (including a libsignal duplicate with no record)
     the worker deletes the own-only row and its own-quota charge instead. Last copies differ
     by class, as group encryption §3.11 states: a **one-to-one recipient's** last
     copy, which strangers drop, is kept as an own row that is not offered onwards; a
     **group member's** last copy is offered onwards, the already accepted group
     disclosure. Local opening is separate work that waits for tries and room; when it
     cannot happen, only local processing is delayed or lost, never custody.

     **The low-storage switch's frame scope** (fifteenth review, copied from mesh v3.1
     §3.9): the switch "Refuse all messages when storage is nearly full" refuses
     **ordinary envelope intake only** (mesh frames 4 and 9). QR pairing, `HELLO`,
     keepalive and `PROBE` keep their own admission rules, and none of them can carry a
     routed message around the switch.

     **Own-only rows have their own quota** (thirteenth review finding 2). A
     one-to-one last copy kept only because this phone recognises it would otherwise
     take space in the shared carrier quota and could push out an envelope carried
     for others, which a stranger could detect by offering that envelope again. So
     **own-only rows** (rows a stranger would not keep) are counted in a separate
     **own quota**: at most 1,000 rows and 32 MB in `carrier-v1.db`, never charged to
     the carrier's 10,000 envelopes and 64 MB, and they never cause or change carrier
     eviction. When the own quota is
     full, a new own-only last copy is dropped and `ACK`ed, exactly as a stranger
     drops one; that copy is lost on this phone and the sender retries end to end.
     Rows that a stranger would also keep (split allocations, group last copies) stay
     in the carrier quota under the ordinary rules, whether or not they are
     recognised.

     **Who holds the charge** (fourteenth review finding 3). The own quota's count and
     bytes live in `carrier-v1.db`, in a counter table updated in the **same carrier
     transaction** as the rows they count, so the row and its charge can never
     disagree. Nothing is mirrored into the endpoint store: instead, the endpoint's 2
     GB messages limit permanently **sets aside the whole 32 MB** for the own quota (its
     usable limit is 2 GB less 32 MB), so the combined total can never pass 2 GB and
     no cross-database counter is needed. The transitions, each one carrier
     transaction:
     - **Promotion:** when a split allocation arrives for an envelope held as an
       own-only row, it goes through ordinary carrier admission exactly as for a
       stranger receiving that split, with the arrival time as its acceptance time and
       the usual eviction order; if admitted, the row leaves the own quota and joins
       the carrier quota in the same commit. Already holding the bytes never lets it
       skip eviction or admission.
     - **Local delivery:** once the message's completion record commits in the endpoint
       store, the worker deletes the own-only row and its charge. A crash between the
       two is safe: at start the row has no work record, so one is made, the opening
       finds the completion record, and the row is then deleted.
     - **Expiry or eviction of the envelope:** the row and its charge go together; a
       work record pointing at a missing row is deleted at start.
     - **Contact removal or leaving a group:** own rows are marked with the contact or
       group they belong to, and the cleanup batches (§7) delete them with their
       charges.
     - **Carrier store recreated:** own rows and their charges are lost together; the
       work records pointing at them are deleted at start, and the senders retry.

     **The low-storage recognition exception, row by row** (eighteenth review A9). The
     exception is the only place where custody depends on recognition; outside it,
     ordinary transferable custody never does. Below the carrier line (1 GB + 512 MB
     free) carrying for others is off. An envelope this phone **recognises** is kept
     only as an **own-only row**, whatever its class, so it never enters the carrier
     quota and is never offered onward:

     | Recognised envelope, below the carrier line | Kept as | Quota | Offered onward | Own quota full | When free space returns |
     | --- | --- | --- | --- | --- | --- |
     | Class 1 last copy | Own-only row | Own quota | No | Dropped and `ACK`ed, as a stranger would | Stays own-only; delivery, expiry or retirement ends it |
     | Split allocation | Own-only row | Own quota | No | Dropped and `ACK`ed | Stays own-only until the ordinary **promotion** rule applies (a later split allocation arrives, and it goes through carrier admission, then leaves the own quota in the same commit) |
     | Group last copy | Own-only row | Own quota | No | Dropped and `ACK`ed | As for a split |
     | Not recognised | Not kept: handled as not for this phone, and `ACK`ed | none | n/a | n/a | n/a |

     **Retirement cleanup tells the two kinds of row apart.** An **own-only row** (own
     quota) and an **own-marked transferable row** (a carrier-quota row marked with the
     contact or group it is also for) are different: cleanup batches (§7) delete an
     own-only row with its charge in the **own** counter, and delete a marked
     transferable row with its charge in the **carrier** counters. A row's kind is
     stored with it, so cleanup never decides from the label alone.

     Test: with plenty of real free space and the carrier quota full of known
     envelopes, deliver a large one-to-one last copy under a recognised label and an
     unknown one, then offer the oldest carried envelope on another link: the `WANT`
     must be the same.

     | Envelope | Outer trials happen | If no unit can be had now |
     | --- | --- | --- |
     | Kept by its destination label (one-to-one, a single piece, a group message, or a batch under a current group label) | On the worker, after the `ACK`, one unit per trial | Carried exactly as without recognition; opened when units are available, until the envelope expires or is evicted |
     | A batch matched only through its directory | Before the `ACK` (step 3), one unit per trial, within the 32-trial ceiling, while units last | If at least one piece opened: kept and `ACK`ed. If none opened, whether the budget ran out or every trial failed: handled as not for this phone, as a stranger would, and `ACK`ed |

     Tests: remaining budget 0, 1 and 32; a batch with 33 candidates; and, with the
     outer budget used up and the local work queue full but intake still open, a
     recognised label and an unknown one compared with valid controls across the
     `ACK`, a second link's `WANT`, busy replies, onward `OFFER`s and retries: none may
     differ.

     **Local opening work** (tenth and eleventh reviews). **The carrier row owns the
     ciphertext** for every kept envelope, including an own last copy, so nothing needs
     to be copied into the endpoint store. In this order: (1) the carrier commit
     (ciphertext, seen record and own mark) in `carrier-v1.db`; (2) the mesh `ACK`;
     (3) a small **work record** in the endpoint store (relay key and state), at most
     128 bytes. At start, own-marked carrier rows are scanned **oldest acceptance time first**, and any with no work record gets a new
     one, in **resumable batches of at most 128 work records per transaction**, each
     committed on its own, rescanning after a crash and never exceeding the 2,000 live
     work records (fourteenth review finding 4). Mesh intake may continue between
     batches, and new rows get work records as usual. A work record whose carrier row is
     gone is deleted at the same pass. If the carrier row expires or is evicted first, the work record is deleted
     unopened (the sender retries end to end). Work records are capped at 2,000; when
     full, new own rows simply wait for a slot, still carried as usual. Each trial is
     charged to the epoch in which it actually runs.

     **What "handled" means** (twelfth and thirteenth reviews). There is no
     envelope-level handled record. Completion is recorded **per inner message**, by
     the record that belongs to its type, committed in the same transaction as that
     message's session, history and reply, and keyed on the authenticated inner
     message (never the relay key), so the same inner message in another envelope or
     batch is recognised.

     **An authenticated deadline for every inner message** (thirteenth review finding
     1). An outer wrapper can be replaced, so its dates prove nothing about the inner
     message. So every inner message carries its own deadline inside its libsignal
     plaintext: one-to-one messages already bind their creation and expiry (endpoint
     contract); every group inner format carries a **creation time**. Catch-up does
     not rely on old pieces: after a long absence it resynchronises with fresh
     messages (group encryption §3.7). This only adds a field to Yap's own plaintext;
     no new cryptography.

     **The field and the rule, exactly** (fourteenth review finding 1). Every group
     inner format (`YGH1`, `YGA1`, `YGM1`, and the catch-up, resynchronisation,
     governance and hint payloads of group encryption) has, straight after its 4-byte
     tag, an **8-byte unsigned big-endian creation time in milliseconds** of the
     sender's working time, inside the encrypted plaintext. With `now` the receiver's
     working time and saturating arithmetic: a piece is **refused as too old** when
     `now >= creation + 32 days`, and **refused as from the future** when
     `creation > now + 2 days` (the clock rule's threshold; a creation exactly 2 days ahead is accepted). A completion record is
     deleted only when `now >= creation + 32 days`, so it is never deleted while its
     message could still be accepted, and the future check stops a wrong sender clock
     keeping records beyond 34 days from receipt. **One explicit exception** (twenty-second
     review A2; repeated request bytes are compared only while the request is pending, and
     the terminal outcome governs late copies, twenty-third review B1): the **join request** record and its completion evidence (`YGJ1` kind 1,
     below) are scoped to a pairing attempt and live for the attempt's 10-minute deadline
     plus 24 hours, not 32 days. **The sender's side:** a pending
     piece (for example the newest hand-over waiting for an acknowledgement, group
     §3.7) that reaches 28 days old is **reissued**: the same content is encrypted
     again as a new libsignal message with a new creation time and sent instead. A
     reissued hand-over is the same generation, so it uses no generation budget, and
     the receiver's per-generation record treats it as the same hand-over. The size
     figures measured before this field existed are labelled as measurements of the
     old layout until the new encoder is measured (gate 1).

     | Inner type | Completion record and reply | Kept until | Retry later (work stays Queued) | Terminal (work can finish) |
     | --- | --- | --- | --- | --- |
     | One-to-one message | Received-message record with cached receipt (endpoint contract) | the message's own authenticated expiry | allowance or storage tier not available now | inner authentication fails; expired; libsignal duplicate with no record (refused, no reply) |
     | Group hand-over (sender key) | Accepted-piece record keyed on **(sender, group, generation)** (group §3.6): the set of accepted hand-over digests (at most 4) and the acknowledgement sent, independent of the generation cache. **Only an exact saved digest skips libsignal.** Any other piece is decrypted first and committed with the session and reply state; a reissue whose distribution ID, generation and signing public key match the record (even if the keys are erased) is re-acknowledged from the record and its digest added (**replacing the oldest when the set is full**), installing nothing; anything that differs is refused with no acknowledgement (group §3.6, eighteenth review A6, nineteenth review A1). Plus each sender's **highest generation installed** for the whole membership (8 bytes per sender, starting again on rejoin): a hand-over at or below it with no record is dropped and deliberately lost | until `now >= latest accepted creation + 32 days` | outer or inner rate allowance or tier not available (the hand-over cap is not a retry case); sender or generation not yet known from the log | inner authentication fails; `now >= creation + 32 days` or `creation > now + 2 days`; duplicate with no record; generation at or below the highest installed; **a decrypted hand-over over the 4-per-sender-per-hour cap** (dropped, no acknowledgement, the session change committed, and not retried: twentieth review A2) |
     | Piece acknowledgement | None needed: applying it twice changes nothing, and it gets no reply | n/a | tier not available | authentication fails; `now >= creation + 32 days` or `creation > now + 2 days` |
     | One-to-one receipt | None: it settles the matching outgoing message, which is idempotent, and gets no reply | n/a | tier not available | authentication fails; expired; no matching outgoing message (dropped) |
     | Ordinary group message (`YGM1`, sender key) | Group received record keyed on sender, generation and sender-key iteration, committed with history; no reply | 32 days after its creation time | tier not available; sender or generation not yet known | authentication fails; `now >= creation + 32 days` or `creation > now + 2 days`; repeat of a recorded iteration (dropped) |
     | Resynchronisation request | None: a **newly authenticated** request is answered within the answer limits (group §3.11); an exact libsignal duplicate is refused by the general rule | n/a | answer limit or tier not available | authentication fails; `now >= creation + 32 days` or `creation > now + 2 days` |
     | Governance event, join request, monthly bundle change (signed log events), carried in `YGM1` or `YGR1` | The group log itself: an event is keyed on its hash, and inserting it twice changes nothing; no reply. **The carrying `YGM1` is committed as received** (its sender-key step cannot be undone); an event whose parents are missing **waits in the log's bounded waiting-for-parents set** (at most 256 events and 2 MB per group, kept up to 30 days) and is applied when its parents arrive. **When that set is full, a new event with missing parents is dropped, never evicting a waiting one, and is fetched again later by a `YGR1` request once there is room**; a resynchronisation request asks for them. The work record is Done | as long as the log keeps it | none: committed; event waits in the log | signature or validity check fails; the carrying wrapper is refused under the age rule (the signed events inside keep their own validity rules, so old events delivered by resynchronisation are not refused for their age) |
     | Generation exchange (`YGR1` kind 1, the "generation hint") | None: applying it twice changes nothing; a phone that is behind sends a `YGR1` request | n/a | tier not available | authentication fails; `now >= creation + 32 days` or `creation > now + 2 days` |
     | Catch-up set-up (`YGC1` kind 1) | Its saved catch-up record and exact reply (group §3.11), plus the **membership-long base-key replay list**, which is what refuses a repeat after the 7-day reply record is gone | reply 7 days; replay list for the membership | allowance not available; tier not available; answer limit reached | as group §3.11 |
     | Catch-up reply (`YGC1` kind 2, step 3) | It arrives at **R** and completes R's provisional catch-up session (group §3.11, "The order of selection"), committed with that session; it is not S's saved catch-up record | until R's first reply on the session is handled | allowance or tier not available | as group §3.11 |
     | Small attachment piece (content type `0x02`) | Its **staging-range commit** (attachments §2, storage §7a); no libsignal layer | until the attachment is Published or deleted | the pre-manifest buffer or tier is full | the range is outside the manifest, or conflicts with a range already received with different bytes |
     | Temporary-group offer, accept, decline, invite (`YGX1`) | The offer record, which is idempotent; the only replies are the defined accept or decline | until the offer's own deadline | tier not available | authentication fails; the age rule; the offer is no longer open |
     | Friend request, accept | The request record and cached accept (pairing §5) | 30 days after the request's signed expiry | allowance or tier not available | expired; signature or route binding fails |
     | Join request (`YGJ1` kind 1, pairwise over `PAIR_DATA` type `07`, carrying a separately signed `JoinRequest`) | Atomically with the libsignal session advance, the **verified request's exact bytes** in a durable record keyed by **(group ID, candidate member key, attempt ID)**. The follow-on (publishing the `Propose`, or embedding it in `Genesis` as `second`) is an ordinary work record that resumes from the saved bytes and **must publish before the attempt deadline**, and only as a governance-valid event (a sponsor removed first cancels it; twenty-third review B2); if the attempt is cancelled or expires first, the job is cancelled, never published later. The bytes are deleted when it publishes or is cancelled; **completion evidence** (group, candidate, attempt ID, outcome) is kept for 24 hours after the deadline. No reply | the attempt's 10-minute deadline for the job; evidence 24 hours after it (an exception to the 32-day rule) | storage below the floor: dropped before libsignal runs, and the joiner resends within the deadline | bad signature, group mismatch or a candidate key that is not the paired peer (nothing saved, no reply); a different request within the same attempt; a late copy after the evidence exists; the attempt ended. A **new paired attempt** is a new key and is accepted, so rejoining works |
     | Friend bootstrap, stage 1 (group piece carrying kind 03/04) | The accepted-piece record of the group piece, plus the saved inner input, in one commit ("Two-stage operations") | as a group piece | tier not available | group piece fails |
     | Friend bootstrap, stage 2 (kind 03/04 on the contact session) | The route-bound bootstrap record and cached kind 04 (pairing §5), committed with the contact session; the saved input is deleted in the same commit | 30 days after the request's signed expiry | tier not available | expired; route binding fails |

     *Owner-approved, 29 November 2026:* the age rules above use `>=` (at exactly start + period an item has expired or been deleted); a creation exactly 2 days ahead is accepted; when an answer limit is reached, a valid new catch-up set-up installs nothing until the answer can be sent; the answer charge is taken only after libsignal succeeds; and expired records are swept on start-up and then hourly.

     Wherever a type has a reply, the reply's bytes and any reply-rate state are
     committed in the same transaction as the acceptance and session change, so a
     crash can never leave a session advanced with its reply lost. "Sender or
     generation not yet known" and "parents not yet present" mean missing state, which
     is retried; they are never confused with a failed authentication, which is
     terminal.

     A work record has two states, **Queued** and **Done**. It becomes Done, and is
     then deleted, in the commit that records the last of its pieces as completed or
     terminal; a retryable outcome leaves it Queued until the carrier row expires or
     is evicted. After a restart, any work record not Done is opened again from the
     first candidate; for each opened piece, a matching completion record means the
     stored reply, if its type has one, is resent at most once an hour and nothing is
     processed again; otherwise the piece is processed as new. So a batch whose first
     piece committed before a crash resumes with the second. A libsignal duplicate
     with no matching record is refused and gets no reply, so a sender whose earlier
     reply was lost after the record's retention ends will not get it again; by then
     the message is past its deadline anyway. Restoring an older carrier store only
     recreates work that these records or deadlines then settle. Tests: one batch
     holding each inner type; a rewrapped hand-over replayed after its generation has
     left the cache, inside and outside the 32-day rule (`now >= creation + 32 days`, `creation > now + 2 days`); a duplicate with its record gone.

     **A trial is not journalled** (eleventh review finding 1). An outer trial changes
     nothing and is cheap, so the work record is saved only when the envelope's
     trials finish (an opening or none). If the phone stops in the middle, the worker
     starts that envelope's trials again from the first candidate after the restart,
     re-reading the ciphertext from the carrier row. *Stated:* the 32-trial ceiling is
     per attempt, so an envelope can see up to 32 more real trials for each crash
     during its opening, and an outer layer may be opened twice. Inner libsignal
     processing still commits once per inner message, guarded by the inner records
     above, so a message is never accepted twice. Tests: a crash just after a trial
     succeeds; a crash after the outer trials but before any inner commit; a batch
     with one piece committed and the next not; the same inner message in two relay
     keys; a crash between the carrier commit and the work record; a full work queue;
     an epoch change mid-opening; a restored older carrier store.

     **The write class.** The carrier commit uses the carrier's tier and page
     allowance. A work record is part of the essential class (it is tiny and needs no
     reserve bytes beyond its 128). **When storage is nearly full** (below the carrier
     line, 1 GB + 512 MB), the phone stops carrying for others. By default it still
     keeps envelopes for its own recognised labels, as own rows charged to the
     essential class, so your messages keep arriving. *Stated limit:* while storage is
     nearly full, someone who can see that difference could tell that your phone
     recognised a label. Storage can be brought near full on purpose by a contact or
     group member sending many accepted messages and attachments, or by other apps,
     so this is not only an accident.

     **The switch** (owner, 28 November 2026). Settings → Enhanced security has its own
     switch, **"Refuse all messages when storage is nearly full"**, off by default; it
     is separate from "Hide me now" and the recognition switches, and turning one on
     does not turn on the others. With it on, below the carrier line the phone refuses
     all intake **before any label or directory lookup**, so the refusal, its timing,
     busy status and retries are the same whatever the label, sends no `ACK`, and shows
     "Phone storage almost full". Friends' phones keep their messages and retry until
     they expire, which is not a delivery guarantee; a carrier's unacknowledged split
     copies are spent as usual. A failed carrier commit is not `ACK`ed, as for any
     failed commit. The privacy summaries (mesh v3.1 §3.9) point here for this one
     exception.

     *Stated cost:* a carrier that offers an envelope still treats a missing `ACK`
     (lost link, full intake) as Uncertain and its reserved copies as spent (mesh v3.1
     §1.4). The sender's own outbox still retries end to end.

     *Stated limits, in full:* (1) a stranger who copies **one friend's** label can use
     up that friend's reserved outer tries and then the shared budget, delaying that
     friend's messages, and everyone's that rely on the shared budget, until the next
     hour; other people's reserved tries are untouched. The mesh's intake limits and
     effort stamps bound how fast, but this is a denial of service the design accepts,
     like sustained flooding. (2) For group traffic the outer layer proves only knowledge of an inbox
     key, which every member (and a removed member, for fallback inboxes) has, so a
     current or former group member can spend another member's share by naming them as
     sender, until libsignal's inner check fails, for as long as the attack goes on.
     Because shares belong to identities, that also uses up the share of a person who
     is both that member and one of your contacts. Neither is a way in: inner
     authentication still decides what is accepted.
  2. **Decrypt and authenticate** in memory, without committing anything.
  3. **Classify.** An ordinary message counts against the ordinary rates (below): 1,000
     an hour per sender, 3,000 in total. An essential counts against its own: 1,000 an
     hour per sender, 3,000 in total, and may use the 64 MB reserve. So once a receipt
     or key change has been decrypted, a full ordinary allowance never blocks it; and
     step 1's guaranteed share, with its reserved outer tries, means other
     **contacts'** floods cannot stop it being opened and decrypted, within the stated
     limits above.
  4. **Commit** only if the message is within its rate and its storage tier allows it.
     Otherwise nothing is committed (the session change included), so the sender's
     retry is decrypted afresh later.

  When storage is low, the same order runs: ordinary messages are decrypted under
  step 1's limits but not committed; essentials are. **What a refusal withholds** is
  the end-to-end acknowledgement (the receipt or piece acknowledgement that lets the
  sender clear its outbox). The mesh `ACK` only ever means "this phone has handled the
  envelope" (local mesh v3.1 §1.3) and may already have been sent, by this phone or an
  earlier hop; a refusal never claims otherwise. Tests: a receipt and a justified key
  change from one contact after three other contacts have each sent enough correctly
  wrapped ordinary messages in the hour to use all their own reserved outer tries,
  all 6,000 shared outer tries and the whole 6,000 shared inner gate (ninth review
  finding 1: the receipt must still open from its sender's own reserve and share);
  the same contact's receipt after it
  has itself sent 1,000 and then 2,000; and each again with the 2 GB limit reached and
  with real free space in the third tier.
- **Each chat's share** at all times, not only near the limit: a chat (contact or
  group) may use at most the larger of **10%** of the limit and an equal share among
  chats active in the last 30 days. A chat at its share has new incoming messages
  refused (not acknowledged, so the sender keeps them), with a notice naming it and
  offering to clear history or raise the limit. Other chats are unaffected until the
  whole limit is reached; then every chat over its equal share is refused first.
- **Rates:** at most 1,000 incoming ordinary messages an hour from one contact or one
  group sender, at most 3,000 an hour in total, and at most 1,000 an hour created by
  this phone. Essentials have their own budget and the guaranteed share in the
  admission order above; these ordinary rates never apply to them. Over these,
  envelopes are not acknowledged, so honest senders retry.
- **Bounded tables:** outbox and received rows are bytes in the shared count and
  expire with their envelopes; seen last copies are 48 bytes each and expire after 24
  hours (at most 200,000, about 10 MB); pending group pieces keep only the newest per
  sender and recipient.
- 2 GB, 5 GB, 1 GB, 64 MB, 10%, 30 days and the rates are starting values.

### 6. Group state

`group_log` keeps every event with the results `groups/` already works out when an
event is inserted (whether it is valid, its depth, the active count before it, whether
a SuperAdmin made it). `group_state` keeps the state at the current heads.

- **Full working-out stays the reference.** The existing `derive()` from the log is
  always correct and always available.
- **One shortcut, only when it is provably the same:** if a new event's parents are
  exactly **all** the current heads, it extends the whole history in a straight line
  and cannot create a new concurrent branch, so the stored state is updated from that
  event alone.
- **Everything else is worked out in full:** an event whose parents are not all the
  current heads, including a late event that starts a branch from an older point (a
  SuperAdmin decision made alongside an admin's, say, which can overrule it), a merge,
  or any invalid event.
- `groups/` has no public "apply one event" step yet; adding one is part of this work.
  Before the shortcut is used, a test compares it with full working-out on every case
  (forks, late arrivals, merges, invalid events, removals, settings, elections). Only
  then is it timed: the target is under 100 ms for a straight-line event in a
  10,000-event group on a mid-range phone.

### 7. Deleting

- **Clear history** deletes that chat's history rows and its attachments.
- **Removing a contact** happens in two parts (sixth review finding 4), because a
  single transaction for hundreds of megabytes of history cannot fit a page allowance
  (§5):
  1. **Retire, in one small essential transaction** (seventh review finding 6: sized
     so it always fits): delete its pair secrets and link keys (a few hundred bytes),
     cancel its outbox entries, raise the recognition sending generation (mesh v3.1
     §3.3) and mark the contact "removing". From this commit the contact cannot send,
     receive or be recognised: every read, send, receive, queued worker job, attachment
     step and label table checks the mark, after a restart too. It vanishes from every
     screen.
  2. **Clean up, in batches:** a background job deletes, in this order, its session
     (up to 512 KB, one batch of its own), then its history rows, and marks its
     attachment files for deletion (§7a), each batch one cleanup transaction (§5),
     resuming after a restart, until nothing is left; then the contact record itself is
     deleted. Until then the session and history are unusable through the app but
     still in the encrypted database. The first batch normally runs straight after
     retirement. If space is too low even for cleanup, the job pauses and the app says
     so; the stated cost is that the session stays stored, unused, until it can run.
- **Leaving a group** works the same way: one small transaction deletes this phone's
  own inbox private keys (a few, each 32 bytes), raises the generation and marks the
  group "leaving", which stops every use of the group's keys at once; then its
  sender-key states and skipped keys, sessions (each a batch of its own), pre-keys,
  log, state, pending pieces, history and attachments are deleted in cleanup batches,
  with the same stated cost: until cleanup reaches them they stay in the encrypted
  database, unusable by the app but readable to anyone who unlocks the store.
  Tests: a contact with a maximum-size session, leaving a full 128-member group,
  pending outbox reservations, and a restart while cleanup is paused.
- Clearing a chat's history uses the same cleanup batches.
- Tests: removing a contact with a large history at each tier line, a restart in the
  middle of cleanup, and cleanup pausing at 64 MB free.
- After deletions, freed pages are overwritten (`secure_delete`) and returned to the
  phone a few at a time by incremental reclamation (§5). A full `VACUUM` is never run.
- Deleted records may survive on flash, and SQLCipher pages written before a deletion
  stay readable to anyone who has both an old copy and the store key; neither
  overwriting nor reclamation is secure erasure. The docs say so and do not promise otherwise. Signed group logs keep
  fallback inbox keys for as long as the log is kept (group encryption §3.11).

### 7a. Attachment files and the database

Files cannot be in a database transaction, so the order is fixed:
- **Adding:** write the file under a temporary name, sync it, rename it to its final
  random name, sync the folder, and only then commit the database reference. A crash
  before the commit leaves an orphan file, deleted at the next start.
- **Deleting:** commit the database change first, marking the file "to delete"; then
  delete the file; then remove the mark. At every start, marked files are deleted and
  marks cleared.
- **Incoming attachments have their own states** (fifth review finding 11), stored
  with the reference: **Receiving** (a staging file, with saved received ranges),
  **Checking** (all bytes present, full validation running), **Published** (a
  finished file, renamed to its final name as under "Adding") and **Deleting** (as
  under "Deleting"), plus two short intent states, **Resetting** and **Publishing**
  (below; sixth review finding 5).
- **One charge per attachment.** From the moment its manifest is accepted until its
  row is gone, an attachment is charged its full encrypted size exactly once, whatever
  its state: as a reservation while Receiving, Resetting, Checking or Publishing, and
  as a file once Published. At start, the total is recounted from every row that is not
  gone, so nothing is charged twice or dropped in between.
- **Resetting after failed validation,** in this order: (1) commit the row as
  Resetting, with all ranges cleared and the failure count raised; (2) empty the
  staging file and sync it; (3) commit it as Receiving. Ranges are cleared before the
  file is touched, so stale bytes can never make a reset transfer look complete. At
  start, a Resetting row has its file emptied again and moves to Receiving.
- **Publishing after successful validation,** in this order: (1) commit the row as
  Publishing, with the final random name chosen; (2) rename the staging file to that
  name and sync the folder; (3) commit it as Published. At start, a Publishing row is
  finished: if the final file exists, commit Published; if only the staging file
  exists, do the rename and continue; if neither does, go back to Receiving with a new
  empty staging file and no ranges. The start-up sweep never deletes a file named by a
  Receiving, Resetting, Checking, Publishing or Deleting row.
- **Writing into a staging file:** write the bytes, sync the file, and only then commit
  the range as received. A crash in between loses at most a range that is not yet
  recorded, which is simply received again. A range is acknowledged to the sender only
  after its commit.
- **At every start:** files with no reference are deleted; for **Receiving**, a missing
  staging file is recreated empty and its ranges reset (attachments §4), and an existing
  one keeps its recorded ranges; **Checking** goes back to Receiving and is checked
  again; **Resetting** and **Publishing** are finished as above; a **Published**
  reference whose file is missing is shown as "Attachment missing"; **Deleting** is
  finished. Nothing is sent or shown until this check has run.
- Tests: power loss before and after each step of resetting and publishing, two failed
  validations in a row, and the charged total checked after every restart.

### 8. The clock check

Decided (owner, 28 November 2026), replacing today's refusal to open, and replacing an
earlier draft that let two friends' messages move the clock forward (the review found
that a phone with a wrong clock cannot reliably receive those messages, and that two
contacts could lie together).

One **working time** is used by everything: the endpoint, the carrier store, pairing,
groups, labels, weekly secrets and attachments.

1. **It never goes backwards (one accepted exception, rule 5), and it keeps ticking.** Each time the working time is
   read, it is worked out in this order, from the **last working time returned** (not
   the value at start) and the phone's elapsed-time stopwatch
   (`SystemClock.elapsedRealtime`):
   1. `base` = last working time + stopwatch time since then;
   2. if the phone's clock is at or behind `base`, the working time is `base`;
   3. if the clock is ahead of `base` by up to 2 days, the working time is the clock;
   4. if it is ahead by more, the working time is `base` and the question in rule 2 is
      shown;
   5. the result is remembered as the last working time, and saved in `meta` with the
      next commit.

   So once time has moved forward, setting the clock back, with or without a restart,
   never brings it back (except for the 1-hour carrier-recreation exception in rule 5).
   The app shows "Your phone's clock has gone back; Yap is using
   the time it last knew". After a reboot the stopwatch restarts, so the saved value is
   the floor and the clock is compared with it as above.
2. **Big forward jumps wait for you.** "Your phone's clock jumped forward by N days. Is
   that right?" Until you answer, Yap keeps ticking from `base`. **Yes** makes the clock
   the working time from then on, and only then do expiring messages, stepping weekly
   secrets and deleting old ones, and expiring group keys catch up. **No** keeps Yap's
   own time and asks you to fix the clock; the question comes back if the clock is
   still far ahead after an hour. Jumps up to 2 days, such as a phone that was off over
   a weekend, are taken without asking; even those can expire a day's undelivered mail,
   which is the same as if the time had really passed.
   **A "Yes" given by mistake cannot be undone,** because working time never goes back (apart from the one accepted exception below,
   at most 1 hour):
   messages that expired stay expired and deleted secrets stay deleted. The prompt says
   so. The only way back is to re-pair the affected contacts. Re-pairing does not change
   the phone's working time, so the prompt must not suggest that it does: it says only
   that expired messages and deleted secrets stay gone.
3. **Nearby phones play no part in the clock** (seventeenth review). Links never send
   or ask for clock time in this update, and no frame carries one. An earlier draft let
   a phone ask up to 5 links for their time and show "Nearby phones' clocks disagree
   with yours". That is dropped: it was a message with no frame or byte layout, and
   answering strangers about your clock could help someone tell phones apart, which
   breaks the rule in [local mesh v2](local-mesh-v2.md) that nothing sent to nearby
   strangers may be trackable. The working time comes from the phone's clock, its
   stopwatch and the last saved value (rule 1), and from nothing a nearby phone says.
   (The rule number is kept so that references stay stable.)
4. **Both stores share one time.** The carrier store does not keep its own clock. At
   start, the working time is the later of the two stores' saved values, and both
   save the same working time from then on. If the phone stops between the two
   commits, the later value wins at the next start.

5. **Implementation rules** (fifth review, clock assessment):
   - **One serialised authority.** The endpoint worker owns the working time; the carrier
     store asks it and never works time out itself.
   - **The durable floor is the last committed value.** A value returned just before
     power loss, but not yet committed, may not survive.
   - **The endpoint store always leads** (sixth review finding 8). The authority never
     hands anyone, the carrier included, a working time more than **1 hour** past the
     floor last committed in the endpoint store; before it would, it commits a new
     endpoint floor first (a small essential write, about once an hour while Yap runs).
     So the endpoint holds a committed floor within 1 hour of any time the carrier
     ever used.
   - **Recreating an empty carrier store** takes its floor from the endpoint store and
     never resets it. If the carrier had committed a later time, working time can
     therefore go back by at most 1 hour after such a recreation. That is the one
     accepted exception to "never goes back": it can delay an expiry by up to an hour,
     and cannot undo a weekly secret step, because those are committed in the endpoint
     store. Test: a carrier-only advance, then the carrier key lost and the store
     recreated.
   - **Arithmetic saturates** rather than overflowing.
   - **If a store cannot be read,** nothing is expired, no labels are generated and the
     carrier is not pruned until both stores are open or the carrier has been recreated.

**Tests:** an advance of under 2 days followed by setting the clock back in the same
run; a confirmed and a refused larger jump; a reboot; a crash between the two stores'
commits; a carrier-only advance followed by the carrier key lost and the store
recreated, where working time may go back by at most 1 hour and no further.

*Still open for review:* a restored older copy of the whole store can bring back an
older working time and older secrets (rollback); this rule does not solve that.

### 9. Upgrade

Nothing is migrated. On first start of the update the app deletes
`messaging/endpoint-v1.bin`, its AtomicFile backup and new files, the Keystore alias
`org.yapmessenger.endpoint-v1`, the `yap_profile` preferences and the old carrier store
`messaging/relay-v1.redb`, then creates the new stores. Onboarding runs again and every
contact is re-paired.

## What changes elsewhere

- **Endpoint contract:** "Native boundary and durable state" is rewritten for
  transactions instead of snapshots; the limits paragraph is replaced by §5.
- **`EndpointRepository.kt`:** wraps and unwraps the store key; no longer reads or
  writes snapshots.
- **`SecureModel.kt`, `NativeBridge.kt`, `native/android`:** small requests and results;
  history read page by page.
- **`Profile.kt`:** `ProfileStore` reads and writes through the endpoint.
- **`groups/`:** persistence through the group tables, and a one-event step for §6.
- **`core/src/relay.rs`, `native/android`:** the carrier store moves to SQLCipher;
  `peek_stored()` and the fixed offsets change with it.
- **Audit finding 7** (whole-snapshot cost) is addressed by this design once built.
  **Audit finding 5** (one contact blocking the rest) is addressed by the byte shares
  and reserve in §5, once built and tested under flooding.

## Open questions for the reviewer

1. SQLCipher through `rusqlite`: versions, Android build, and the settings for a raw
   key.
2. Moving the carrier store to SQLCipher: CPU and write cost (§3).
3. The byte accounting, reserve and shares in §5, and their starting values.
4. The group-state shortcut and its equivalence test (§6).
5. The file order in §7a.
6. The clock rule (§8).
7. **Rollback:** a restored older copy of the whole database brings back older state.
   Not solved here; options include a counter in the Keystore, which needs its own
   review.

## Test plan

- Power loss at every step of a receive, a send, a receipt, pairing and a group event:
  after restart the store holds either the whole change or none of it, and no session
  has moved forward without its message being saved.
- A failed decrypt leaves every record unchanged except its admission charge, which was
  committed before it started; a restart straight after the charge, and straight after
  the refusal, keeps the charge.
- 100,000 history messages across 128 contacts: opening the app, receiving one message
  and scrolling history each take the same time as with 100 messages (measured on a
  mid-range phone).
- One contact sending without stopping: other chats keep working; that contact is
  refused at its share and named in the notice; receipts and group key changes still
  go through with the store full.
- Every chat at its share at once: the reserve still accepts receipts, key changes and
  governance events.
- Removing a contact: at retirement, and again after a restart, the contact is denied
  every use (read, send, receive, queued jobs, attachment steps, labels) and a durable
  cleanup mark exists; after cleanup completes, no record for it, no orphan file and no
  dangling reference remains. Clearing history removes its rows and attachments the
  same way. A crash at each step of §7a leaves no orphan file and no dangling
  reference after the next start, except what a pending cleanup mark still names.
- A changed page fails when that page is read (opening alone does not check every page).
  A deliberate whole-file check runs SQLCipher's `PRAGMA cipher_integrity_check` at
  start after an unclean shutdown and on demand. The pragma is confirmed in SQLCipher's
  API documentation (added in version 4.2.0, sixth review); the experiments ran SQLCipher 4.20.0 (SQLite 3.54.1) on the desktop (and have run on an x86_64 emulator), and the supplied
  pinned recipe has already built the Android library for arm64, which has not been run on
  arm64 hardware, so the pragma must still be checked against
  the version gate 1 selects.
- Each first-start recovery case in §2 behaves as stated; a missing or wrong wrapped
  store key never creates a new identity over existing data.
- Upgrade from 0.2 deletes every old file, alias, preference and the old carrier store.
- The group-state shortcut gives exactly the same state as full working-out on every
  case in §6; then a straight-line event in a 10,000-event group takes under 100 ms.

## Implementation steps (after approval)

*Subordinate to the gates:* these steps do not start until the gates they depend on pass (local mesh v3.1, "Gates before integration").

1. Endpoint (Rust): the SQLCipher store, key handling, tables, transactions,
   libsignal adapters; the carrier store moved to SQLCipher.
2. Endpoint: byte accounting, reserve and shares; group tables and state.
3. Android: store key wrapping, the new bridge calls, paged history, profile moved.
4. Upgrade clean-up, then the tests above.
5. Docs: endpoint contract, `SECURITY.md`, audit findings 5 and 7.


## Owner-approved answers to the gate 3 and gate 6 questions (29 November 2026)

The build agents' open questions were answered by the owner on 29 November 2026. Each item below is owner-approved, 29 November 2026 unless it says otherwise.

- **Group state, merge (§6, gate 6 C Q2).** "A merge" means receiving a second branch (old-parent events), not an event that cites every head. The literal shortcut rule stays.
- **Below the cleanup floor (§5, gate 3 B 1).** Below 64 MB free the key stays exposed: the erasure marker stays set and the status line shows it. The 64 MB line leaves room for the few pages recovery needs.
- **Blocked readers (§5, gate 3 B 2).** There is no time bound while a reader blocks the checkpoint; the text says so, and screen readers close their transaction before the retry. A hard bound would be new policy and is not set.
- **Truncating checkpoints (§5 and §7, gate 3 B 3).** The erasure rule says "truncating" wherever it says "checkpoint" for keys, because only a truncating checkpoint removes the stale copy. The 16 MB rule's passive checkpoint does not count.
- **Keys created and deleted fast (gate 3 B 4).** An old key can sit in the log from when it was written; the same 60-second rule covers it.

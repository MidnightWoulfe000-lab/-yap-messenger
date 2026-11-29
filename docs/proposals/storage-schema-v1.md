# Proposal: typed storage schema and small-request native API (gate 1, first output)

*Status: draft for review, 28 November 2026. Written by Build agent 2 for the planner.
Not implemented, not audited, not integrated. Nothing in this file is approved.*

This is the "complete typed schema" that [local storage §2a](local-storage-v1.md) says is
**gate 1's first output**, with the **small-request native API** that §2a pairs with it.
It changes no other proposal. Where a proposal leaves a column's meaning, size or rule
unclear, the column is **not guessed**: it is marked *(OQ n)* and listed under
[Open questions](#open-questions) at the end.

Sources read: local storage §1 to §9 (mainly §2a, §3, §5, §7, §7a, §8), group encryption
§3.2, §3.6, §3.7, §3.11 and the group-log limits in `groups/src/event.rs`, encrypted pairing
§3 and §5, attachments §1 and §4, rotating address labels §1, and local mesh v3.1 §1.1 to
§1.4. The exact-bytes wrapped key files (`YSK1`, `YCK1`) are **not tables**: §2a defines
their 68-byte layout and this file does not repeat it.

## 0. Conventions

- **One schema version.** `SCHEMA_VERSION = 1`, stored as `PRAGMA user_version = 1` **and**
  as `meta` key `schema_version`. The carrier database has its own `user_version = 1` and
  `carrier_meta` key `schema_version`. A start that finds a different number in either
  place refuses to open (fails closed), as for an unreadable store.
- **Types.** Only SQLite's `INTEGER`, `TEXT` and `BLOB` are used (no `REAL`, no `NUMERIC`
  affinity). Every table is `STRICT`. Tables keyed on a composite or a fixed-width key are
  `WITHOUT ROWID`. `NULL` is allowed only where a column says so.
- **Integers.** SQLite integers are signed 64-bit. Values that the proposals call unsigned
  64-bit (weeks, millisecond times, counters) never reach 2^63 in practice; the Rust layer
  refuses to write one that does (saturating arithmetic, as §8 requires). Unsigned 32-bit
  values (key IDs, generations, registration ID) are stored as `INTEGER` in `0..=4,294,967,295`
  and checked on write. Booleans are `INTEGER` `0` or `1`.
- **Times** are `INTEGER` milliseconds of **working time** (§8), never the raw phone clock.
- **Identifiers.** Identity key: 33 bytes (libsignal serialised form). Group ID: 16. Message
  ID, attachment ID, request ID, offer ID piece: as each proposal states. Relay key: 48 bytes.
  **Key width rule** (planner, item 2): `groups/src/keys.rs` defines a `MemberKey` as the member's libsignal identity key **without its `0x05` type byte**. Every group table (`group_*`, `catchup_*`, `scramble_handled`, `history.sender` for group messages, `rate_counters` subjects) stores **32 bytes**. 33 bytes are stored only where a libsignal API needs the identity (`identity`, `contacts`, `sessions`, one-to-one `history.chat_id`, `received.sender`, `pairing.peer_identity`). Convert by adding or removing the single byte `0x05`; a stored 32-byte key never carries it.
- **Record versions.** Every exact-bytes column (§2a part 2) has a sibling `*_ver INTEGER`
  with value 1; a reader refuses a value it does not know.
- **Libsignal records** are opaque `BLOB`s in libsignal's own serialisation (§2a part 3).
  Only the session ceiling (512 KB) is stated in the proposals; other ceilings are
  *(OQ 5)* and are **measured** in step 2, not assumed.
- **Maximum column.** "Max" is the largest value the column can hold, in bytes for
  `BLOB`/`TEXT` and as a range for `INTEGER` (all integers occupy up to 8 bytes in a row;
  SQLite stores small ones in fewer). "Stated" means a proposal gives the figure; "derived"
  means it is the sum of stated parts; "proposed ceiling" means the proposals give none and
  this file suggests one for review. A proposed ceiling is **not policy** until reviewed.
- **Page cost.** SQLCipher pages are 4,096 bytes with 80 reserved, so 4,016 are usable
  (§5). Step 2 measures real page costs; this file only gives encoded maxima.

### Table inventory

| Group | Tables | Count |
| --- | --- | --- |
| 21 named endpoint tables (§3 of the storage proposal) | `identity`, `prekeys`, `contacts`, `sessions`, `pairing`, `friend_requests`, `history`, `outbox`, `received`, `seen_last_copies`, `group_log`, `group_state`, `group_sessions`, `group_prekeys`, `group_keys`, `group_inboxes`, `group_pending`, `group_accepted`, `attachments`, `profile`, `meta` | 21 |
| Companion tables (a named table needs a second table to be queryable or bounded) | `outbox_state`, `outbox_reservations`, `pairing_queue`, `group_log_waiting_parents`, `group_used_base_keys`, `group_accepted_highest`, `group_pending_counts`, `group_state_entries`, `group_state_text`, `group_members`, `group_member_terms`, `group_heads` | 12 |
| Other durable records from §2a/§5/§7 | `work_records`, `group_received`, `rate_counters`, `epoch_state`, `epoch_shares`, `pins`, `pending_inputs`, `catchup_served`, `catchup_requested`, `retirements`, `file_delete_intents`, `scramble_handled`, `temp_group_offers` | 13 |
| Endpoint database total | | **46** |
| Carrier database (`carrier-v1.db`) | `carrier_rows`, `carrier_state`, `carrier_reservations`, `carrier_counters`, `carrier_meta` | **5** |

---

## 1. Endpoint database (`messaging/yap-store-v1.db`)

### 1.1 `meta` (scalars and byte accounting)

`meta(key TEXT PRIMARY KEY, ival INTEGER, bval BLOB) STRICT, WITHOUT ROWID`. Exactly one of
`ival`, `bval` is non-null. Key is ASCII, at most 64 bytes.

| Key | Holds | Max |
| --- | --- | --- |
| `schema_version` | `ival` = 1 | 8 |
| `sqlcipher.page_size`, `.kdf_iter`, `.hmac_alg`, `.kdf_alg`, `.cipher_version` | the settings §2 says are recorded (read back and compared at every open) | `ival` 8, or `bval` 32 |
| `clock.last_working_ms` | last working time returned (§8 rule 1), saved with the next commit | 8 |
| `clock.floor_ms` | the committed floor the endpoint leads with (§8 rule 5) | 8 |
| `clock.pending_jump_prompt` | 0/1: the forward-jump question is open (§8 rule 2) | 8 |
| `erasure.pending_since_ms` | the "erasure pending" marker (§5, nineteenth review A3); row absent when clear | 8 |
| `limit.messages_bytes`, `limit.attachments_bytes` | the user-visible limits (starting values 2 GB, 5 GB) | 8 |
| `space.shared.outbox`, `.received`, `.seen_last_copies`, `.pending_inputs`, `.work_records` | running byte counts for the shared tables (§5) | 8 each |
| `space.chat.<hex>` | running byte count for one chat (history and attachments); `<hex>` is the chat ID (contact identity 33 bytes → 66 hex digits, or group ID 16 → 32) | key 76 chars; value 8 |
| `space.group.<hex>` | running byte count for one group (log, keys, sessions, pending pieces) | key 44; value 8 |
| `recognition.send_generation` | the phone-wide sending generation (mesh v3.1 §3.3: "the phone keeps a sending generation number"; *answered, item 10*) | 8 |
| `epoch.cursor_identity` | **see `epoch_state`** (not here) | n/a |

Largest row: key 76 + 8, about 100 bytes. Row count: 5 + 6 + 3 + 3 + 2 + one per chat + one
per group. With 128 contacts and 128 groups, about 270 rows.

The recount rule (§7a, §5) means every `space.*` value can be recomputed from the tables at
start; the stored value is a cache checked against the real sum.

### 1.2 `identity` (one row)

`identity(id INTEGER PRIMARY KEY CHECK (id = 1), identity_public BLOB, identity_private BLOB,
registration_id INTEGER, next_prekey_id INTEGER, next_signed_prekey_id INTEGER,
next_kyber_prekey_id INTEGER, created_ms INTEGER) STRICT`.

| Column | Type | Max | Notes |
| --- | --- | --- | --- |
| `id` | INTEGER | 1 | always 1 |
| `identity_public` | BLOB | 33 | stated (libsignal serialised) |
| `identity_private` | BLOB | 32 | derived: libsignal private key serialisation *(to check in step 2)* |
| `registration_id` | INTEGER | u32 | stated |
| `next_*_id` | INTEGER | u32 | the counters §3 calls "prekey counters". IDs are never reused (group §3.2) |
| `created_ms` | INTEGER | 8 | |

Max row: about 150 bytes. Keys: primary key `id`.

### 1.3 `prekeys`

`prekeys(kind INTEGER, key_id INTEGER, record BLOB, created_ms INTEGER, replaced_ms INTEGER NULL, PRIMARY KEY (kind, key_id)) STRICT, WITHOUT ROWID`.

| Column | Type | Max | Notes |
| --- | --- | --- | --- |
| `kind` | INTEGER | 1..3 | 1 one-time, 2 signed, 3 post-quantum (Kyber) |
| `key_id` | INTEGER | u32 | |
| `record` | BLOB | *(OQ 5)* | libsignal's pre-key record, opaque. A Kyber record holds a 1,569-byte public key and a larger secret key, so it will exceed one page |
| `created_ms`, `replaced_ms` | INTEGER | 8 | `replaced_ms` is set on replacement; the 24-hour grace is `replaced_ms + 86,400,000` |

Index: `prekeys_replaced(replaced_ms) WHERE replaced_ms IS NOT NULL` for the grace sweep.
Group bundle pre-keys do **not** live here; they live in `group_prekeys` (§1.14).

### 1.4 `contacts`

`contacts(identity BLOB PRIMARY KEY, name TEXT, state INTEGER, verified INTEGER, recognition INTEGER, pair_week INTEGER, pair_secret BLOB, prev_secret BLOB NULL, added_ms INTEGER, last_auth_ms INTEGER NULL, finishing_since_ms INTEGER NULL, route_group_id BLOB NULL) STRICT, WITHOUT ROWID`.

| Column | Type | Max | Notes |
| --- | --- | --- | --- |
| `identity` | BLOB | 33 | primary key; "a different key is a different contact" |
| `name` | TEXT | 64 | UTF-8, at most 64 bytes (pairing §3 type `01`) |
| `state` | INTEGER | 0..3 | 0 finishing, 1 ready, 2 removing (retirement mark set), 3 pairing-may-not-have-finished |
| `verified` | INTEGER | 0/1 | 0 "added through a group, not checked in person", 1 "checked in person" (pairing §5 point 5) |
| `recognition` | INTEGER | 0/1 | the per-friend "let this friend recognise me" switch and hide-from-friend state (mesh v3.1 §3.9); 1 = real tag sent, 0 = hidden from this friend. *Answered, item 9* |
| `pair_week` | INTEGER | u64 | the week of `pair_secret` (labels §1); the phone steps forward and never back |
| `pair_secret` | BLOB | 32 | secret for `pair_week`, the phone's newest saved week |
| `prev_secret` | BLOB NULL | 32 | secret for `pair_week - 1`, kept until 26 hours after that week ends (labels §1); NULL when deleted |
| `added_ms` | INTEGER | 8 | |
| `last_auth_ms` | INTEGER NULL | 8 | last authenticated message after Ready (the 24-hour "Finishing pairing" rule, pairing §3) |
| `finishing_since_ms` | INTEGER NULL | 8 | |
| `route_group_id` | BLOB NULL | 16 | group a friend request first arrived through (display text, pairing §5) |

Max row: 33+64+16+8×6+32+32+16+small = about 260 bytes. Limit: **128 contacts** (pairing §5)
against today's 64 (*answered, item 1: 128; the 64 describes today's code*). Indexes: `contacts_state(state)` for the retirement and finishing
sweeps; no hint index exists: the envelope's `sender_hint` is 16 random bytes per envelope (labels §3), so nothing about it is stored per contact (*answered, item 18*); recognition tables are memory only.

### 1.5 `sessions` (contact sessions)

`sessions(contact BLOB PRIMARY KEY, record BLOB, updated_ms INTEGER) STRICT, WITHOUT ROWID`.

| Column | Type | Max | Notes |
| --- | --- | --- | --- |
| `contact` | BLOB | 33 | the contact's identity; one session per contact (§3) |
| `record` | BLOB | **512,000** | libsignal session record, 512 KB, **enforced by the adapter**: a larger record is refused and the transaction rolls back (owner decision, 28 November 2026, below) |
| `updated_ms` | INTEGER | 8 | |

Max row 512,045. The estimate rule gives 272 pages for one such row (§5). Archived sessions
are inside libsignal's record, not extra rows.

### 1.6 `pairing`

Rows exist from Confirmed until the resume window ends (pairing §3). Earlier states are
memory only.

`pairing(attempt_id BLOB PRIMARY KEY, peer_identity BLOB, role INTEGER, state INTEGER, psk BLOB, handshake_hash BLOB, local_commitment BLOB, remote_commitment BLOB, signed_prekey_id INTEGER, kyber_prekey_id INTEGER, cached_kind03 BLOB NULL, cached_kind04 BLOB NULL, cached_ver INTEGER, deadline_ms INTEGER, ready_ms INTEGER NULL) STRICT, WITHOUT ROWID`.

| Column | Type | Max | Notes |
| --- | --- | --- | --- |
| `attempt_id` | BLOB | 16 | local random ID, not on the wire (accepted, item 7) |
| `peer_identity` | BLOB | 33 | |
| `role` | INTEGER | 1/2 | 1 initiator, 2 responder (smaller identity key is the initiator) |
| `state` | INTEGER | 3..4 | 3 Confirmed, 4 Ready |
| `psk` | BLOB | 32 | |
| `handshake_hash` | BLOB | 32 | the original handshake hash (Noise channel binding) |
| `local_commitment`, `remote_commitment` | BLOB | 33 | the two discovery values (`PAIR_FIND`). *Answered, item 7* |
| `signed_prekey_id`, `kyber_prekey_id` | INTEGER | u32 | "reserved pre-keys": references into `prekeys`, so cancel can delete them |
| `cached_kind03`, `cached_kind04` | BLOB NULL | proposed ceiling 65,535 | exact bytes (§2a part 2); the carrying `PAIR_DATA` field has a 2-byte length. Real sizes measured in step 2 *(OQ 6)* |
| `cached_ver` | INTEGER | 1 | |
| `deadline_ms` | INTEGER | 8 | ten minutes after the attempt began |
| `ready_ms` | INTEGER NULL | 8 | |

Max row: about 131,000 with both cached values at the ceiling; expected about 4,000. At
most **2** retained attempts (pairing §1 to §3; *answered, item 7*). Index: `pairing_deadline(deadline_ms)`.

`pairing_queue(attempt_id BLOB, seq INTEGER, link_id BLOB NULL, packet BLOB, packet_ver INTEGER, handed INTEGER, PRIMARY KEY (attempt_id, seq)) STRICT, WITHOUT ROWID`: the durable pairing queue (*answered, item 16*): packets bound to the attempt's current authenticated link. `link_id` 8, `packet` the exact cached packet at most 65,535 (a Noise message), `handed` 0 or 1 (a handed-over packet is sent again on a new link). **Deleted with the attempt** on cancel or at the deadline. Proposed bound: 8 rows per attempt; the proposals state no queue length (question 22).

### 1.7 `friend_requests`

`friend_requests(request_id BLOB PRIMARY KEY, direction INTEGER, peer_identity BLOB, state INTEGER, display_name TEXT, starting_week INTEGER, created_ms INTEGER, expires_ms INTEGER, retain_until_ms INTEGER, pair_secret BLOB, request_bytes BLOB, request_ver INTEGER, accept_bytes BLOB NULL, accept_ver INTEGER NULL, cached_kind03 BLOB NULL, cached_kind04 BLOB NULL, cached_ver INTEGER NULL, first_group_id BLOB, last_sent_ms INTEGER NULL, pin_bundle_id INTEGER NULL, pin_retain_until_ms INTEGER NULL) STRICT, WITHOUT ROWID`.

| Column | Type | Max | Notes |
| --- | --- | --- | --- |
| `request_id` | BLOB | 16 | |
| `direction` | INTEGER | 1/2 | 1 outgoing, 2 incoming |
| `peer_identity` | BLOB | 33 | |
| `state` | INTEGER | 1..6 | Requested, Accepted, Bootstrap, Ready, Cancelled, Lost-crossed-comparison |
| `display_name` | TEXT | 64 | |
| `starting_week`, `created_ms`, `expires_ms` | INTEGER | 8 | `expires_ms = created_ms + 7 days` |
| `retain_until_ms` | INTEGER | 8 | `expires_ms + 30 days` (pairing §5 point 4) |
| `pair_secret` | BLOB | 32 | |
| `request_bytes` | BLOB | **2,055** | derived: signed request layout (pairing §5), 205 fixed + 2 + 1,784 bundle + 64 signature; 269 without a bundle |
| `accept_bytes` | BLOB NULL | **2,007** | derived: 157 fixed + 2 + 1,784 + 64; 241 without a bundle |
| `cached_kind03`, `cached_kind04` | BLOB NULL | proposed ceiling 65,535 | exact bytes on this route *(OQ 6)* |
| `first_group_id` | BLOB | 16 | |
| `last_sent_ms` | INTEGER NULL | 8 | the 6-hour resend pace |
| `pin_bundle_id`, `pin_retain_until_ms` | INTEGER NULL | u32 / 8 | the bundle this phone pinned as responder; also in `pins` |

Max row: about 2,055 + 2,007 + two cached values + 250. Limits: 5 outgoing and 20
incoming live requests (pairing §5). Indexes: `friend_requests_peer(peer_identity)` for the
one-request-per-pair rule; `friend_requests_retain(retain_until_ms)` for cleanup.

### 1.8 `history`

`history(chat_id BLOB, seq INTEGER, message_id BLOB, direction INTEGER, sender BLOB NULL, body BLOB, status INTEGER, hops_left INTEGER NULL, route_receipt BLOB NULL, created_ms INTEGER, received_ms INTEGER NULL, attachment_id BLOB NULL, PRIMARY KEY (chat_id, seq)) STRICT, WITHOUT ROWID`.

| Column | Type | Max | Notes |
| --- | --- | --- | --- |
| `chat_id` | BLOB | 33 | contact identity (33) or group ID (16); the two spaces cannot collide because length differs |
| `seq` | INTEGER | u63 | per-chat order, assigned `max + 1` inside the write transaction |
| `message_id` | BLOB | 16 | the authenticated message ID |
| `direction` | INTEGER | 1/2 | 1 sent, 2 received |
| `sender` | BLOB NULL | 32 | group chats only: the member key without the `0x05` byte |
| `body` | BLOB | **4,096** | UTF-8 text; the app's current encrypted-conversation limit (*answered, item 20: the `YEP1` text body is 1 to 4,096 UTF-8 bytes, and group kind 1 inherits it*) |
| `status` | INTEGER | 1..5 | 1 queued, 2 sent, 3 acknowledged (route receipt), 4 failed, 5 received. *Answered, item 8* |
| `hops_left` | INTEGER NULL | 0..8 | mesh v3.1 §2.1: the first copy's hop byte (`MAX_HOPS` = 8); NULL when unknown |
| `route_receipt` | BLOB NULL | **17** | stated: the receipt payload `header.id (16) then hops (1)`, exact bytes of the first receipt, saved with the route; later receipts never change it. Sent group messages have none |
| `created_ms`, `received_ms` | INTEGER | 8 | |
| `attachment_id` | BLOB NULL | 16 | |

Max row: about 4,300 bytes. Indexes: unique `history_msg(chat_id, message_id)` (dedupe and
receipt matching); `history_attachment(attachment_id) WHERE attachment_id IS NOT NULL`.
History is read page by page in descending `seq`.

### 1.9 `outbox`, `outbox_state` and `outbox_reservations`

*Changed after the first measurement (planner, 28 November 2026, part B1):* the fields that change after an
envelope is written live in a small side table, so reserving an offer never rewrites the 64 KiB row.
Before the change, a 64-entry reservation cost 1,143 pages (over the 1,024 allowance) because updating
one small column rewrote the whole row.

`outbox(relay_key BLOB PRIMARY KEY, chat_id BLOB NULL, message_id BLOB NULL, class INTEGER, starting_copies INTEGER, created_ms INTEGER, expires_ms INTEGER, envelope BLOB) STRICT, WITHOUT ROWID`: **written once, deleted when done, never updated.**

| Column | Type | Max | Notes |
| --- | --- | --- | --- |
| `relay_key` | BLOB | 48 | |
| `chat_id`, `message_id` | BLOB NULL | 33 / 16 | so an encrypted receipt can settle the entry; NULL for group pieces not tied to a chat message |
| `class` | INTEGER | 1/2 | |
| `starting_copies` | INTEGER | 1..96 (class 1), 1..255 (class 2) | |
| `created_ms`, `expires_ms` | INTEGER | 8 | 24 hours apart |
| `envelope` | BLOB | **65,536** | stated: a full envelope; 75-byte header included |

Max row about 65,700. Indexes: `outbox_expiry(expires_ms)`; `outbox_page(created_ms, relay_key)`
(paging order); `outbox_msg(chat_id, message_id)`.

`outbox_state(relay_key BLOB PRIMARY KEY, copies_available INTEGER, copies_spent INTEGER, retired INTEGER, updated_ms INTEGER) STRICT, WITHOUT ROWID`: one row per `outbox` row, **written in the same transaction as the envelope and deleted with it**. 48 + four integers, about 70 bytes.
`copies_available` and `copies_spent` 0..255 (reserved copies live in `outbox_reservations`; available + reserved + spent never exceeds starting copies); `retired` 0/1, cancelled logically by a retirement mark (§5).

`outbox_reservations(offer_id BLOB, entry INTEGER, relay_key BLOB, given INTEGER, PRIMARY KEY (offer_id, entry)) STRICT, WITHOUT ROWID`: offer ID 8, entry 0..63, relay key 48, given 0..255.
At most 768 rows in total, whatever the number of links (mesh v3.1 §1.4; owner decision, 29 November 2026). A reservation found at start counts as spent.
Index: `outbox_res_key(relay_key)`.

### 1.10 `received`

`received(sender BLOB, message_id BLOB, expires_ms INTEGER, receipt BLOB NULL, receipt_ver INTEGER NULL, receipt_sent_ms INTEGER NULL, PRIMARY KEY (sender, message_id)) STRICT, WITHOUT ROWID`.

Keyed on the **authenticated inner message** (§5, "What handled means"), never the relay key.

| Column | Type | Max | Notes |
| --- | --- | --- | --- |
| `sender` | BLOB | 33 | |
| `message_id` | BLOB | 16 | |
| `expires_ms` | INTEGER | 8 | the message's own authenticated expiry |
| `receipt` | BLOB NULL | proposed ceiling 65,536 | the exact `YEP1` receipt bytes; size not stated *(OQ 6)* |
| `receipt_ver`, `receipt_sent_ms` | INTEGER NULL | 1 / 8 | resent at most once an hour |

Index: `received_expiry(expires_ms)`. Max row (receipt at ceiling) about 65,600; expected a
few hundred bytes.

### 1.11 `seen_last_copies`

`seen_last_copies(relay_key BLOB PRIMARY KEY, seen_ms INTEGER) STRICT, WITHOUT ROWID`. 48 + 8
bytes per row, at most 200,000 rows (about 10 MB, §5), expiring 24 hours after `seen_ms`.
Index: `seen_by_time(seen_ms)` (expiry sweep and "oldest dropped when full").

### 1.12 `group_log` and `group_log_waiting_parents`

`group_log(group_id BLOB, event_hash BLOB, event BLOB, valid INTEGER, depth INTEGER, active_count_before INTEGER, by_super_admin INTEGER, applied INTEGER, received_ms INTEGER, waiting_since_ms INTEGER NULL, PRIMARY KEY (group_id, event_hash)) STRICT, WITHOUT ROWID`.

| Column | Type | Max | Notes |
| --- | --- | --- | --- |
| `group_id` | BLOB | 16 | |
| `event_hash` | BLOB | 32 | the event's hash; inserting twice changes nothing |
| `event` | BLOB | **8,192** | stated: `MAX_EVENT_BYTES` |
| `valid`, `by_super_admin`, `applied` | INTEGER | 0/1 | the results `groups/` works out at insertion (§6); `applied` 0 means waiting for parents |
| `depth` | INTEGER | u63 | |
| `active_count_before` | INTEGER | 0..128 | `MAX_MEMBERS` |
| `received_ms` | INTEGER | 8 | |
| `waiting_since_ms` | INTEGER NULL | 8 | set while `applied = 0`; the 30-day limit |

Max row about 8,300. **Waiting-for-parents set** (group §3.11 table): at most 256 events
and 2 MB per group, kept up to 30 days. When full, a new event with missing parents is
dropped, never evicting a waiting one.

`group_log_waiting_parents(group_id BLOB, missing_parent BLOB, event_hash BLOB, PRIMARY KEY (group_id, missing_parent, event_hash)) STRICT, WITHOUT ROWID`: 16 + 32 + 32 bytes; at most
`MAX_PARENTS` (16) rows per waiting event, so at most 4,096 per group. Used to find the
events a newly arrived parent releases.

Indexes on `group_log`: `group_log_waiting(group_id, applied, waiting_since_ms)`;
`group_log_depth(group_id, depth)`. Heads are kept in `group_state` (kind 0).

### 1.13 `group_state` and its companions

*Answered (planner, 28 November 2026, items 3 and 4):* group state is **not** one serialised
blob. Every structure that can grow with the group is split into **one row per entry**, keyed
by (group, structure ID, member). The Rust `groups/` structs are the reference; each field below
is a column or a row, and no row holds a list. Arithmetic at `MAX_MEMBERS` = 128 and 32-byte
member keys: the largest single row is a `group_state_text` row of 1,000 bytes of reason text
plus about 100 bytes of keys (about 1,100 bytes); every other row is under 200 bytes. So the 8 KiB
row rule holds by construction, and what step 2 measures is the **pages one governance step touches**.

Six tables make up the group's derived state:

`group_state(group_id BLOB, kind INTEGER, key BLOB, a BLOB NULL, b BLOB NULL, c BLOB NULL, d BLOB NULL, n1 INTEGER NULL, n2 INTEGER NULL, flags INTEGER, PRIMARY KEY (group_id, kind, key)) STRICT, WITHOUT ROWID`

| `kind` | Structure | `key` (32) | `a`, `b`, `c`, `d` (each 32) | `n1`, `n2` | `flags` |
| --- | --- | --- | --- | --- | --- |
| 0 | header (settings and super admin) | 32 zero bytes | `a` super admin (NULL if none) | `n1` objection window ms; `n2` unused | bit 0 independent approval, bit 1 group revoking, bit 2 group scramble, bit 3 rejection review |
| 2 | join proposal | proposal hash | `a` sponsor, `b` candidate, `c` candidate revoked by (NULL), `d` admitted by event hash (NULL) | `n1` members at proposal | unused |
| 3 | revocation | event hash | `a` proposer, `b` target | `n1` group size at start, `n2` threshold | bit 0 carried |
| 4 | settings vote | event hash | none (the proposed settings are `n1` window ms and `flags` bits 0 to 3 as in kind 0) | `n1` window ms, `n2` threshold | bits 0 to 3 settings, bit 4 carried |
| 5 | election | vacancy event hash | `a` winner (NULL) | `n1` members at election | bit 0 closed, bit 1 candidates restricted (0 = every member may be voted for) |
| 6 | warning | 4-byte ordinal padded to 32 | `a` event or proposal hash, `b` objection hash or by-hash, `c` member (author, admitted or objector), `d` second member | `n1` warning type (1 late objection, 2 acted while revoked, 3 overruled by super admin) | unused |

`kind` 1 and 7 are not used here (members have their own table; no overflow kind). Max row: key 32 + four
blobs 128 + two integers 16 + flags 8, about 190 bytes.

`group_state_entries(group_id BLOB, struct_key BLOB, scope BLOB, role INTEGER, member BLOB, other BLOB NULL, n1 INTEGER NULL, PRIMARY KEY (group_id, struct_key, scope, role, member)) STRICT, WITHOUT ROWID`

One row per electorate member, supporter, approval, candidate, vote, overrider or objection.
`struct_key` is the `group_state.key` it belongs to (16 + 32 + 32 + 1 + 32 + 32 + 8 about 160 bytes).
`scope` is 32 zero bytes for the structure itself, or the **objection event hash** for the electorate and
overriders of one objection. `role`: 1 electorate, 2 supporter (revocation, settings vote) or approval
(join proposal), 3 candidate, 4 vote (`member` voter, `other` candidate), 5 overrider, 6 objection (`member`
objector, `n1` members at objection time). At most 128 rows per role and scope; at most 16 objections
per proposal (`MAX_REJECTIONS`).

`group_state_text(group_id BLOB, struct_key BLOB, scope BLOB, reason TEXT, PRIMARY KEY (group_id, struct_key, scope)) STRICT, WITHOUT ROWID`: the objection reason, UTF-8, **at most 1,000 bytes** (`MAX_REASON_BYTES`), in its own row as planner item 3 requires.

`group_members(group_id BLOB, member BLOB, sponsor BLOB NULL, joined_at BLOB, status INTEGER, revoked_by BLOB NULL, is_admin INTEGER, depth INTEGER, PRIMARY KEY (group_id, member)) STRICT, WITHOUT ROWID`: one row per member ever in the group (at most 128 active; revoked members stay for the log's rules). `member` 32, `sponsor` 32, `joined_at` 32, `revoked_by` 32, `status` 0 active or 1 revoked, `depth` the `JoinRecord` depth. About 190 bytes. Index: `group_members_status(group_id, status)`.

`group_member_terms(group_id BLOB, member BLOB, term_no INTEGER, sponsor BLOB NULL, joined_at BLOB, revocation BLOB, PRIMARY KEY (group_id, member, term_no)) STRICT, WITHOUT ROWID`: one row per earlier term (item 4: "give earlier terms one row each"). About 190 bytes. The number of earlier terms per member is not bounded by the proposals; it is bounded by the log (each term needs a revocation event).

`group_heads(group_id BLOB, head BLOB, PRIMARY KEY (group_id, head)) STRICT, WITHOUT ROWID`: the event hashes at the current heads, 32 bytes each, **provisional ceiling 64 rows per group, for measurement only; to be settled in the group review** (planner item 4).

The shortcut in §6 of the storage proposal ("only when it is provably the same") writes the rows an event changes: typically one or two `group_state` rows, a few `group_state_entries` rows and the `group_heads` change. Step 2 measures that.

### 1.14 `group_sessions`

`group_sessions(group_id BLOB, member BLOB, record BLOB, updated_ms INTEGER, provisional INTEGER, chosen_base_key BLOB NULL, retiring INTEGER, PRIMARY KEY (group_id, member)) STRICT, WITHOUT ROWID`.

| Column | Type | Max | Notes |
| --- | --- | --- | --- |
| `group_id` | BLOB | 16 | |
| `member` | BLOB | 32 | the other member's key (contact or not); separate from `sessions` (A7) |
| `record` | BLOB | **512,000** | stated: 512 KB |
| `provisional` | INTEGER | 0/1 | catch-up session not yet confirmed (group §3.11, "order of selection") |
| `chosen_base_key` | BLOB NULL | 33 | base key of the chosen catch-up session, kept until the first reply is handled *(OQ 5)* |
| `retiring` | INTEGER | 0/1 | |

Max row about 512,100. With 128 members, a group's sessions could total about 65 MB at
the ceiling (127 × 512 KB = 65,024,000 bytes); **a phone in several full groups multiplies this**. The proposals
bound the total only through the 2 GB endpoint limit *(noted for step 2, not a column rule)*.
Index: `group_sessions_member(member)` (retiring a contact's separate sessions).

### 1.15 `group_prekeys` and `group_used_base_keys`

This phone's group bundles: catch-up (kept as long as the member is in the group) and
monthly (replaced monthly, kept 24 hours after replacement, or longer if pinned).

`group_prekeys(group_id BLOB, bundle_id INTEGER, purpose INTEGER, signed_prekey_id INTEGER, kyber_prekey_id INTEGER, signed_record BLOB, kyber_record BLOB, bundle_bytes BLOB, bundle_ver INTEGER, created_ms INTEGER, replaced_ms INTEGER NULL, pinned_until_ms INTEGER NULL, PRIMARY KEY (group_id, bundle_id)) STRICT, WITHOUT ROWID`.

| Column | Type | Max | Notes |
| --- | --- | --- | --- |
| `bundle_id` | INTEGER | u32 | never reused |
| `purpose` | INTEGER | 1/2 | 1 catch-up, 2 monthly |
| `signed_prekey_id`, `kyber_prekey_id` | INTEGER | u32 | |
| `signed_record`, `kyber_record` | BLOB | *(OQ 5)* | opaque libsignal records |
| `bundle_bytes` | BLOB | **1,784** | stated: the exact `YGK1` record (group §3.2) |
| `created_ms`, `replaced_ms`, `pinned_until_ms` | INTEGER | 8 | `pinned_until_ms` is the friend-request retention end; a pin is released only then |

At most 25 pins at once (pairing §5); the cap counts bundles with an active pin, and a second pin on a bundle only extends it (owner-approved, 29 November 2026). Index: `group_prekeys_sweep(replaced_ms, pinned_until_ms)`.

`group_used_base_keys(group_id BLOB, bundle_id INTEGER, member BLOB, base_key BLOB, used_ms INTEGER, PRIMARY KEY (group_id, bundle_id, member, base_key)) STRICT, WITHOUT ROWID`: the durable record of
base keys used with each last-resort pre-key (`mark_kyber_pre_key_used`). `member` is 32,
`base_key` 33 (EC public key, *to confirm in step 2*). **Catch-up pre-keys: at most 256 rows per
other member** (group §3.11), never evicted; monthly pre-keys' rows are deleted with the
pre-key. Maximum catch-up rows for a full group: 127 × 256 = 32,512, about 2.6 MB. Index: the
primary key covers the "256 per member" count by prefix.

### 1.16 `group_keys`

Own and received sending keys and label keys by generation, at most 8 per member.

`group_keys(group_id BLOB, member BLOB, generation INTEGER, own INTEGER, distribution_id BLOB, signing_public BLOB, sender_key_state BLOB, label_key BLOB, installed_ms INTEGER, superseded_ms INTEGER NULL, PRIMARY KEY (group_id, member, generation)) STRICT, WITHOUT ROWID`.

| Column | Type | Max | Notes |
| --- | --- | --- | --- |
| `generation` | INTEGER | u32 | |
| `own` | INTEGER | 0/1 | |
| `distribution_id` | BLOB | 16 | |
| `signing_public` | BLOB | 33 | |
| `sender_key_state` | BLOB | *(OQ 5)* | libsignal sender-key record: chain key, skipped message keys (up to the 2,000-step drop rule) |
| `label_key` | BLOB | 32 | |
| `installed_ms`, `superseded_ms` | INTEGER | 8 | a superseded generation is erased 24 hours later |

At most 8 rows per (group, member). Erasing a row sets the "erasure pending" marker in the
same transaction. Index: `group_keys_sweep(superseded_ms) WHERE superseded_ms IS NOT NULL`.

### 1.17 `group_inboxes`

`group_inboxes(group_id BLOB, member BLOB, kind INTEGER, generation INTEGER, key BLOB, added_ms INTEGER, replaced_ms INTEGER NULL, PRIMARY KEY (group_id, member, kind, generation)) STRICT, WITHOUT ROWID`.

| Column | Type | Max | Notes |
| --- | --- | --- | --- |
| `member` | BLOB | 32 | the owner of the inbox; this phone's own key for its own inbox keys |
| `kind` | INTEGER | 1/2 | 1 fallback, 2 current |
| `generation` | INTEGER | u32 | 0 for the fallback inbox; the hand-over generation for a current inbox |
| `key` | BLOB | 32 | stated: random 32-byte inbox key |
| `added_ms`, `replaced_ms` | INTEGER | 8 | an old current inbox is kept 7 days after replacement, at most 8 |

A fallback inbox is kept for as long as the member is in the group; a rejoining member
makes a new one. Index: `group_inboxes_sweep(replaced_ms) WHERE replaced_ms IS NOT NULL`.

### 1.18 `group_pending` and `group_pending_counts`

Pieces waiting for acknowledgement, keeping only the newest per sender and recipient.

`group_pending(group_id BLOB, recipient BLOB, tag INTEGER, kind INTEGER, message BLOB, message_ver INTEGER, created_ms INTEGER, last_sent_ms INTEGER NULL, resend_count INTEGER, PRIMARY KEY (group_id, recipient, tag, kind)) STRICT, WITHOUT ROWID`.

| Column | Type | Max | Notes |
| --- | --- | --- | --- |
| `recipient` | BLOB | 32 | |
| `tag` | INTEGER | 1..7 | the inner tag of group §5a: 1 `YGH1`, 2 `YGA1`, 3 `YGM1`, 4 `YGC1`, 5 `YGR1`, 6 `YGF1`, 7 `YGX1` (`YGB1` is a batch, not a pending piece; `YGT1` is unused). *Answered, item 12* |
| `kind` | INTEGER | 0..8 | the tag's kind byte (for example `YGH1` 1 justified, 2 weekly, 3 recovery) |
| `message` | BLOB | proposed ceiling 65,536 | the exact libsignal message bytes (so a repeat is byte-identical); a hand-over's real size is measured in step 2 *(OQ 6)* |
| `created_ms` | INTEGER | 8 | a pending piece reaching 28 days is reissued with a new creation time |
| `last_sent_ms`, `resend_count` | INTEGER | 8 | |

Index: `group_pending_age(created_ms)`.

`group_pending_counts(sender BLOB, hour INTEGER, processed INTEGER, PRIMARY KEY (sender, hour)) STRICT, WITHOUT ROWID`: sender 32, hour (working-time hour number) 8, count
0..4 (the cap of 4 hand-over pieces per sender per hour, counting authentication). Rows older
than the current hour are deleted. Maximum rows: one per distinct sender seen this hour.

### 1.19 `group_accepted` and `group_accepted_highest`

`group_accepted(sender BLOB, group_id BLOB, generation INTEGER, digest_count INTEGER, digests BLOB, ack BLOB, ack_ver INTEGER, distribution_id BLOB, signing_public BLOB, latest_creation_ms INTEGER, ack_sent_ms INTEGER NULL, PRIMARY KEY (sender, group_id, generation)) STRICT, WITHOUT ROWID`.

| Column | Type | Max | Notes |
| --- | --- | --- | --- |
| `sender` | BLOB | 32 | |
| `generation` | INTEGER | u32 | |
| `digest_count`, `digests` | INTEGER / BLOB | 1..4 / **128** | stated: at most 4 SHA-256 digests (4 × 32); the oldest is replaced when full |
| `ack` | BLOB | proposed ceiling 65,536 | the acknowledgement sent, exact bytes *(OQ 6)* |
| `distribution_id`, `signing_public` | BLOB | 16 / 33 | with `generation` (4, the key column) these are the **53-byte comparison data** (nineteenth review A1); all public, no hash of any secret |
| `latest_creation_ms` | INTEGER | 8 | the record is kept until `now > latest_creation_ms + 32 days` |
| `ack_sent_ms` | INTEGER NULL | 8 | resent at most once an hour |

Max row (ack at ceiling) about 65,800; expected a few hundred bytes. Index:
`group_accepted_expiry(latest_creation_ms)`.

`group_accepted_highest(group_id BLOB, sender BLOB, highest_generation INTEGER, PRIMARY KEY (group_id, sender)) STRICT, WITHOUT ROWID`: 16 + 32 + 4. Stated as "8 bytes per sender" in
§3; the value fits in `u32` and the row is 53 bytes plus overhead. It belongs to one
membership: **leaving or rejoining deletes it**. At most 127 rows per group.

### 1.20 `attachments`

`attachments(attachment_id BLOB PRIMARY KEY, chat_id BLOB, state INTEGER, kind INTEGER, plaintext_size INTEGER, encrypted_size INTEGER, segment_count INTEGER, manifest BLOB, manifest_ver INTEGER, charged_bytes INTEGER, file_name BLOB, final_name BLOB NULL, ranges BLOB, failure_count INTEGER, created_ms INTEGER, accepted_ms INTEGER) STRICT, WITHOUT ROWID`.

| Column | Type | Max | Notes |
| --- | --- | --- | --- |
| `attachment_id` | BLOB | 16 | |
| `chat_id` | BLOB | 33 | |
| `state` | INTEGER | 1..6 | **1 Receiving, 2 Checking, 3 Published, 4 Deleting, 5 Resetting, 6 Publishing** (§7a). The reset and publication **intents are these two states**, committed before the file step, as §7a orders |
| `kind` | INTEGER | 1..3 | photo, voice note, file |
| `plaintext_size`, `encrypted_size` | INTEGER | u63 | small attachments: encrypted size at most 262,144 |
| `segment_count` | INTEGER | u32 | `max(1, ceil(n / 65,536))` |
| `manifest` | BLOB | **4,611** | derived: 131 fixed bytes + 4,096 thumbnail + 1 + 255 name + 1 + 127 MIME; includes the 32-byte file key and 19-byte stream nonce |
| `charged_bytes` | INTEGER | u63 | the one charge per attachment (encrypted size), exactly once while the row exists |
| `file_name` | BLOB | 16 | random staging-file name |
| `final_name` | BLOB NULL | 16 | chosen when Publishing begins |
| `ranges` | BLOB | **4,096** | proposed ceiling: at most 256 received ranges × (8-byte start + 8-byte end) |
| `failure_count` | INTEGER | 0..2 | the second failed validation ends the attachment |
| `created_ms`, `accepted_ms` | INTEGER | 8 | |

Max row about 8,900. Limits: at most 8 incomplete attachments per chat and 64 per phone.
Indexes: `attachments_chat(chat_id)`; `attachments_state(state)` (start-up recovery).
The file key is inside `manifest`, not a separate column.

### 1.21 `profile` (one row)

`profile(id INTEGER PRIMARY KEY CHECK (id = 1), display_name TEXT, colour INTEGER, onboarded INTEGER, recognition_enabled INTEGER, refuse_when_full INTEGER, updated_ms INTEGER) STRICT`.

`display_name` TEXT at most 64 bytes; `colour` INTEGER 0..2^32-1; the rest 0/1. *Answered, item 9*: exactly the switches mesh v3.1 §3.9 names: `recognition_enabled` ("Let friends recognise me nearby", on by default; **"Hide me now" is an action that sets it to 0**, not a separate state) and `refuse_when_full` ("Refuse all messages when storage is nearly full", off by default, independent of the others). The per-friend switch is `contacts.recognition`. Max row about 100 bytes.

---

## 2. Other durable local records (endpoint database)

These are the records §2a lists that are not among the 21 named tables.

### 2.1 `work_records`

`work_records(relay_key BLOB PRIMARY KEY, state INTEGER, created_ms INTEGER) STRICT, WITHOUT ROWID`. Relay key 48, state 1 Queued or 2 Done, created 8: **at most 128 bytes** (stated).
At most **2,000 live rows**; created in batches of at most 128 per transaction at start.
Index: `work_created(created_ms)`.

### 2.2 `group_received`

The ordinary-group-message completion record (§5 table): keyed on sender, generation and
sender-key iteration, committed with history.

`group_received(group_id BLOB, sender BLOB, generation INTEGER, iteration INTEGER, creation_ms INTEGER, PRIMARY KEY (group_id, sender, generation, iteration)) STRICT, WITHOUT ROWID`: 16 + 32 + 4 + 4 + 8. Kept until `now > creation_ms + 32 days`.
Index: `group_received_expiry(creation_ms)`. **Charged to the per-group accounting** (`space.group.<hex>`; *answered, item 13*). A sender at the 1,000-an-hour limit could add about 24,000 rows a day, so the count over 32 days is bounded by that quota, not by a row cap.

### 2.3 `rate_counters` (admission charges and reply-rate records)

These are committed in their own small transaction **before** the operation (§4).

`rate_counters(scope INTEGER, subject BLOB, window INTEGER, count INTEGER, PRIMARY KEY (scope, subject, window)) STRICT, WITHOUT ROWID`.

| Scope | Subject | Window | Cap (stated) |
| --- | --- | --- | --- |
| 1 set-up attempts per member | member key, 32 | `floor(working ms / 86,400,000)` | 4 a day |
| 2 set-up attempts, phone-wide | empty | working-time hour | 64 an hour |
| 3 catch-up answers per claimed sender | member key, 32 | hour | 1 an hour |
| 4 catch-up answers, phone-wide | empty | hour | 10 an hour |
| 5 piece resends | piece key, up to 48 | hour | 1 an hour (answered, item 12) |
| 6 ordinary messages in, per sender | sender key, 32 or 33 | hour | 1,000 an hour |
| 7 ordinary messages in, total | empty | hour | 3,000 an hour |
| 8 essentials in, per sender / total | sender or empty | hour | 1,000 / 3,000 an hour |
| 9 messages created by this phone | empty | hour | 1,000 an hour |
| 10 shared inner gate, per sender / total | sender or empty | hour | 2,000 / 6,000 an hour |

*Answered, item 12:* every window is fixed: hour = `floor(working ms / 3,600,000)` (the epoch), day = `floor(working ms / 86,400,000)`.

Row: scope 1 + subject 48 + window 8 + count 8 = about 65 bytes. Rows older than their
window are deleted. Maximum live rows: one per (scope, subject) in the current window. **Bound (answered, item 12):** subjects are contacts (at most 128) plus group members the phone has seen (at most 128 per group), so a phone in G groups has at most `128 + 128 x G` per-sender rows per scope and window, plus the single phone-wide rows.

### 2.4 `epoch_state` and `epoch_shares` (the work gate)

Committed **before the epoch's first allocation is used** (§5), so a restart or a clock
moved back never mints an epoch again.

`epoch_state(id INTEGER PRIMARY KEY CHECK (id = 1), epoch INTEGER, eligible_count INTEGER, share INTEGER, cursor_identity BLOB NULL, shared_inner_used INTEGER, shared_outer_used INTEGER, outer_saved_ms INTEGER, rollover_cursor BLOB NULL, rollover_done INTEGER) STRICT`: one row, about 130 bytes. `epoch` is the working-time hour number;
`share` is 60 or `floor(12,000 / eligible_count)`; `cursor_identity` is the identity key of the
last identity served (33); `shared_outer_used` counts trials against the 6,000 an hour
shared budget; `outer_saved_ms` is when the in-memory counts were last saved (at least
once a minute).

`epoch_shares(identity BLOB PRIMARY KEY, share INTEGER, inner_used INTEGER, reserved_outer INTEGER, reserved_outer_used INTEGER) STRICT, WITHOUT ROWID`: identity 33 + four counters. Row about 70 bytes. At most **12,000 rows**
(about 840 KB), because beyond 12,000 eligible identities they take turns. Rewritten each
hour. Reserved outer tries are 2 per unit of share, so at most 24,000 an hour in total.

**The rollover is done in batches** (planner, 28 November 2026, part B2). Rewriting all 12,000 shares in one
transaction cost 345 pages, over the essential allowance of 320. Instead, each batch is its own transaction of
**at most 2,000 shares**, in identity order: it rewrites the next 2,000 `epoch_shares` rows after
`epoch_state.rollover_cursor` (an identity key, 33 bytes) and sets the cursor to the last one in the **same commit**. When
no rows are left, `rollover_done` becomes 1 and the cursor clears. After a restart the next batch carries on from the saved
cursor, like the 128-record start-up batches. Until `rollover_done` is 1, an identity whose row has not yet been
rewritten uses only the shared gate for this epoch (the rule §5 already states for an identity that becomes eligible during
the hour). Whether the proposals accept that wait is *(question 24)*.

### 2.5 `pins`

`pins(bundle_id INTEGER, group_id BLOB, request_id BLOB, retain_until_ms INTEGER, PRIMARY KEY (group_id, bundle_id)) STRICT, WITHOUT ROWID`: 4 + 16 + 16 + 8. **At most 25 rows** (pairing §5, counted separately from pending requests).
A pin is released only at `retain_until_ms`; a lower count is never made room for by early release.

### 2.6 `pending_inputs` (stage-2 inputs)

`pending_inputs(input_id BLOB PRIMARY KEY, group_id BLOB, sender BLOB, kind INTEGER, bytes BLOB, bytes_ver INTEGER, created_ms INTEGER) STRICT, WITHOUT ROWID`.
`input_id` 16 (local random), `sender` 32, `kind` 3 or 4 (the kind 03/04 bootstrap carried in a group piece),
`bytes` the saved inner bytes, **proposed ceiling 65,535** *(OQ 6)*. Counted against the
endpoint quota until stage 2 commits and deletes the row in the same commit as the contact-session change.
Index: `pending_inputs_age(created_ms)`.

### 2.7 `catchup_served` and `catchup_requested`

**S side** (group §3.11, "A saved catch-up record"): at most one row per member; a newly accepted
catch-up replaces it.

`catchup_served(group_id BLOB, member BLOB, setup_digest BLOB, reply BLOB, reply_ver INTEGER, created_ms INTEGER, deadline_ms INTEGER, reply_sent_ms INTEGER NULL, PRIMARY KEY (group_id, member)) STRICT, WITHOUT ROWID`: `setup_digest` 32 (SHA-256 of the exact inner set-up bytes); `reply` the **exact libsignal message bytes that were sent** (proposed ceiling 65,536, *OQ 6*); `created_ms` 8 (big-endian milliseconds on the wire, `INTEGER` here); `deadline_ms = created_ms + 7 days`; `reply_sent_ms` for the once-an-hour resend.
Index: `catchup_served_deadline(deadline_ms)`.

**R side** ("Lost replies"): R keeps its exact set-up bytes, retry count and deadline.

`catchup_requested(group_id BLOB, member BLOB, setup BLOB, setup_ver INTEGER, base_key BLOB, retry_count INTEGER, last_sent_ms INTEGER, deadline_ms INTEGER, PRIMARY KEY (group_id, member)) STRICT, WITHOUT ROWID`: `setup` the exact set-up message (proposed ceiling 65,536), `base_key` 33, `deadline_ms = first send + 7 days`.

The membership-long **replay list** is `group_used_base_keys` (§1.15).

### 2.8 `retirements` (retirement and cleanup state)

`retirements(subject_kind INTEGER, subject_id BLOB, phase INTEGER, generation INTEGER, started_ms INTEGER, cursor_table INTEGER NULL, cursor_key BLOB NULL, PRIMARY KEY (subject_kind, subject_id)) STRICT, WITHOUT ROWID`.
`subject_kind` 1 contact, 2 group, 3 clear-history; `subject_id` up to 33; `phase`
1 retired (mark set), 2 cleaning, 3 done pending record delete; `generation` is the raised
generation; `cursor_table` and `cursor_key` (at most 64 bytes) say where cleanup resumes (answered, item 11: keep).
One row per subject being removed; written in the small essential retirement transaction.
Every read, send, receive, queued job, attachment step and label table checks it, after a
restart too (§7).

### 2.9 `file_delete_intents`

`file_delete_intents(file_name BLOB PRIMARY KEY, marked_ms INTEGER) STRICT, WITHOUT ROWID`: 16 + 8. Committed first, then the file is deleted, then the row (§7a). At start every marked file is
deleted and the mark cleared. Reset and publication intents are the `attachments.state`
values 5 and 6 (§1.20).

### 2.10 `scramble_handled`

`scramble_handled(group_id BLOB, command_id BLOB, handled_ms INTEGER, expires_ms INTEGER, PRIMARY KEY (group_id, command_id)) STRICT, WITHOUT ROWID`: 16 + 16 + 8 + 8. A scramble command has a 24-hour lifetime
(group §5a, `SCRAMBLE_LIFETIME_MS`) and `ScrambleGuard` refuses a repeated ID; the row is kept until `expires_ms`.
Index: `scramble_expiry(expires_ms)`. *Answered, item 14:* durable, kept for 24 hours, so that a restart cannot allow a replay.

### 2.11 `temp_group_offers` (`YGX1`, group §3.10)

*Answered, item 16:* durable, bounded by the existing offer caps. `temp_group_offers(offer_id BLOB PRIMARY KEY, original_group BLOB, new_group BLOB, kind INTEGER, state INTEGER, from_member BLOB, created_ms INTEGER, deadline_ms INTEGER) STRICT, WITHOUT ROWID`: offer ID 16, group IDs 16 each, `kind` 1 offer, 2 accept, 3 decline, 4 invite nearby, `state` open, accepted, declined, closed, `from_member` 32, deadline 8 (the offer's own deadline). About 130 bytes. **I found no stated offer cap** in the proposals; the bound used for measurement is a proposed 64 rows (question 21). Charged per group.
Index: `temp_offers_deadline(deadline_ms)`.


### 2.11a `join_requests` (`YGJ1` kind 1)

*Owner-approved, 29 November 2026:* the verified join request's exact bytes, keyed by (group ID, candidate member key, attempt ID), so the follow-on resumes from the saved bytes after a restart.
`join_requests(group_id BLOB, candidate BLOB, attempt_id BLOB, request BLOB, request_ver INTEGER, state INTEGER, created_ms INTEGER, deadline_ms INTEGER, evidence_until_ms INTEGER, PRIMARY KEY (group_id, candidate, attempt_id)) STRICT, WITHOUT ROWID`.
`state`: 0 pending (bytes kept), 1 published, 2 cancelled or expired (bytes deleted, evidence kept). `deadline_ms` is the attempt's 10-minute deadline; `evidence_until_ms` is the deadline plus 24 hours, after which the row is deleted. Index `join_requests_evidence(evidence_until_ms)`. Not yet in the gate 1 schema SQL.
*Owner-approved, 29 November 2026:* the row has no job-kind column; the kind is derived from the log (no `Genesis` yet means a `Genesis` job, otherwise a `Propose`). A new group's settings are not kept in this row: they come from the `group_create` request that started the group, and a `Genesis` job reads them from there.

### 2.11b `group_create` (draft for owner review)

*Draft for owner review, 29 November 2026; not an owner decision.* The settings a new group's `Genesis` uses are kept from the `group_create` request that started the group, so a `Genesis` job can resume after a restart.
`group_create(group_id BLOB PRIMARY KEY, settings BLOB, settings_ver INTEGER, created_ms INTEGER) STRICT, WITHOUT ROWID`: group ID 16, `settings` the `Settings` encoding (9 bytes today), `settings_ver` 1, `created_ms` 8. One row per group being created.
*Not decided here:* when the row is deleted (for example once `Genesis` is published), whether it needs a state or deadline column, and how it relates to a temporary group's settings (which `Genesis` takes from the `AcceptOffer`). The harness SQL carries this table with the same comment.

*Sweeps (owner-approved, 29 November 2026):* every expiry sweep in the completion table runs on start-up and then hourly.

### 2.12 Records that are not tables

- **Clock** and **the erasure-pending marker**: `meta` keys (§1.1).
- **Outer counts**: `epoch_state.shared_outer_used` and `epoch_shares.reserved_outer_used`.
- **Reset, publication and file-delete intents**: `attachments.state` and `file_delete_intents`.

---

## 3. Carrier database (`messaging/carrier-v1.db`, its own key)

Same settings as §2 of the storage proposal (4,096-byte pages, raw key, WAL, FULL,
`auto_vacuum = INCREMENTAL`, `secure_delete = ON`). If its key is missing the database is deleted
and recreated empty, without stopping the app.

### 3.1 `carrier_rows` and `carrier_state`

*Changed after the first measurement (planner, 28 November 2026, part B1):* the same split as the outbox.
Reserving a 64-entry offer used to cost 1,129 pages (over 1,024) because each reservation rewrote a 64 KiB row.

`carrier_rows(relay_key BLOB PRIMARY KEY, class INTEGER, starting_copies INTEGER, expires_ms INTEGER, ciphertext BLOB) STRICT, WITHOUT ROWID`: **written once, deleted at expiry or eviction, never updated.**

| Column | Type | Max | Notes |
| --- | --- | --- | --- |
| `relay_key` | BLOB | 48 | |
| `class` | INTEGER | 1/2 | stored with the envelope in the same write; later rules read this, never the frame |
| `starting_copies` | INTEGER | 1..255 | |
| `expires_ms` | INTEGER | 8 | 24 hours after creation |
| `ciphertext` | BLOB | **65,536** | stated: a full envelope |

Max row about 65,650. Index: `carrier_expiry(expires_ms)`.

`carrier_state(relay_key BLOB PRIMARY KEY, kind INTEGER, copies_available INTEGER, copies_spent INTEGER, last_copy INTEGER, accepted_ms INTEGER, own_mark INTEGER, own_owner_kind INTEGER NULL, own_owner_id BLOB NULL, bytes INTEGER) STRICT, WITHOUT ROWID`: one row per carrier row, inserted and deleted with it in the same transaction. About 130 bytes.

| Column | Type | Max | Notes |
| --- | --- | --- | --- |
| `kind` | INTEGER | 1/2 | **1 transferable** (carrier quota), **2 own-only** (own quota). The kind is stored so cleanup never decides from a label alone (§5). **Promotion** changes it here only |
| `copies_available`, `copies_spent` | INTEGER | 0..255 | reserved copies are in `carrier_reservations`. When available and reserved are both 0 the row is deleted |
| `last_copy` | INTEGER | 0/1 | held as a last copy (offered once to each new phone until expiry) |
| `accepted_ms` | INTEGER | 8 | the acceptance time; the eviction and paging order is (`accepted_ms`, `relay_key`). Promotion sets it to the arrival time, which is why it lives here |
| `own_mark` | INTEGER | 0/1 | a local mark, never on the wire; cleared (with the work record) on a local decryption failure, never deleting the carried copy |
| `own_owner_kind`, `own_owner_id` | INTEGER / BLOB NULL | 1/2 ; 33 | the contact or group an own mark belongs to, so retirement cleanup can delete it (§5) |
| `bytes` | INTEGER | 8 | the quota charge for this row, so a counter can be corrected without reading the ciphertext |

Quotas (stated): **10,000 envelopes and 64 MB** for kind 1; **1,000 rows and 32 MB** for kind 2. Indexes (inside the
encrypted pages, on the small table, so scans never touch a ciphertext): `carrier_accept(accepted_ms, relay_key)` (paging
and eviction), `carrier_own(kind, accepted_ms) WHERE kind = 2`, `carrier_owner(own_owner_kind, own_owner_id) WHERE own_owner_id IS NOT NULL`.

### 3.2 `carrier_reservations`

`carrier_reservations(offer_id BLOB, entry INTEGER, relay_key BLOB, given INTEGER, PRIMARY KEY (offer_id, entry)) STRICT, WITHOUT ROWID`: the same shape as `outbox_reservations`. At most 768 rows in total, whatever the number of links (owner decision, 29 November 2026). A reservation left by a crash counts as spent at start.

### 3.3 `carrier_counters` (the own counter and quotas)

`carrier_counters(id INTEGER PRIMARY KEY CHECK (id = 1), carrier_rows INTEGER, carrier_bytes INTEGER, own_rows INTEGER, own_bytes INTEGER) STRICT`. One row. Updated in the **same carrier transaction** as the rows they count, so a row and its charge cannot disagree (§5, "Who holds the charge"). Each transition (promotion, local delivery, expiry, retirement, store recreated) is one carrier transaction. The counters are recounted from the rows at start.

### 3.4 `carrier_meta`

`carrier_meta(key TEXT PRIMARY KEY, ival INTEGER, bval BLOB) STRICT, WITHOUT ROWID`: keys `schema_version`, `clock.last_working_ms` (the same working time as the endpoint, taken from it; the endpoint always leads by at most 1 hour, §8 rule 5), and the `sqlcipher.*` settings. About 10 rows.

---

## 4. Small-request native API

This replaces the whole-snapshot bridge (§1, "What changes elsewhere"). It describes the
**logical** requests and results. The wire form across JNI (byte buffers, a type byte,
lengths) is not specified here *(OQ 15)*, nor is whether calls are synchronous.

**Rules for every call.**
- The Rust endpoint owns the databases. Android never receives a snapshot, a key or a session.
- One serial worker does all writes (as today). Reads for screens are short read-only
  transactions, one page of history at a time.
- A result is returned **only after the commit**: ciphertext to send, an acknowledgement or a screen update (§4 of the storage proposal).
- Every result has a status: `Ok`, `Refused(reason)`, `Busy(retry_after_ms)`, `Fatal(code)`. Refusals
  include `StorageLow`, `OverQuota`, `ChatAtShare`, `OverRate`, `Retired`, `NotFound`, `TooLarge`.
  A `Refused` or `Busy` result means nothing changed except an admission charge, which is kept.
- Every variable-length field has a stated maximum below; a larger one is `Refused(TooLarge)`.

| Call | Request | Result (maximum size) |
| --- | --- | --- |
| `open` | store key (32), carrier key (32 or none), phone clock ms, elapsed-real-time ms | `Ready` or `FirstStart` or `StoreUnreadable`; working time (8); `carrier_recreated` (1); clock notice kind (1) |
| `close` | none | `Ok` |
| `set_clock_answer` | yes/no (1) | working time (8) |
| `identity_summary` | none | identity public (33), registration ID (4) |
| `profile_get` / `profile_set` | none / name (≤64), colour (4), switches (§1.21) | profile (about 100) |
| `contacts_list` | page token (≤16), limit (≤64) | rows: identity (33), name (≤64), state (1), verified (1), recognition (1); at most 64 rows |
| `contact_remove` | identity (33) | `Ok` after the retirement commit; cleanup then runs in the background |
| `pair_start` | role hint | QR payload text (the `yap:v2:` form; at most 400 bytes *(OQ 15)*) |
| `pair_scan` | scanned payload (≤400) | attempt state (1) |
| `pair_event` | link ID (8), frame bytes (≤65,555) | frames to send (list; each ≤65,555), attempt state (1) |
| `pair_cancel` | attempt ID (16) | `Ok` |
| `friend_request_send` | group ID (16), member key (32) | request ID (16) |
| `friend_request_answer` | request ID (16), accept (1) | `Ok` |
| `friend_requests_list` | none | at most 25 rows: request ID (16), peer (33), direction (1), state (1), expires_ms (8) |
| `send_text` | chat ID (≤33), text (≤4,096 bytes UTF-8) | message ID (16), history `seq` (8), envelope relay keys queued (at most 1) |
| `send_group_text` | group ID (16), text (≤4,096) | message ID (16), `seq` (8), relay keys queued (up to 1 per outer piece) |
| `history_page` | chat ID (≤33), before-`seq` (8) or none, limit (≤50) | up to 50 rows, each at most about 4,300 bytes; next token (8) |
| `history_clear` | chat ID (≤33) | `Ok` (cleanup batches then run) |
| `envelope_in` | envelope bytes (≤65,536), link ID (8), effort stamp (8) | outcome (1): `Kept`, `Dropped`, `Own`, `Refused`; the mesh `ACK` is decided here and never depends on the outer budget |
| `offer_candidates` | link ID (8), after (`accepted_ms`, relay key) or none, limit (≤64) | up to 64 entries: relay key (48), class (1), given (1) |
| `reserve_offer` | link ID (8), entries (≤64) | offer ID (8), per entry given (1) |
| `want_answered` / `ack_in` / `offer_release` | offer ID (8), bitmap (8) or index (1) | `Ok` |
| `envelope_out` | offer ID (8), entry (1) | envelope bytes (≤65,536) or `Unavailable` |
| `receipt_in`, `piece_in` | handled inside `envelope_in` | n/a |
| `groups_list` | none | rows: group ID (16), name (≤64), type (1), active count (1), state (1) |
| `group_create`, `group_invite`, `group_event_submit` | per `groups/` | event hash (32), group state summary |
| `group_leave` | group ID (16) | `Ok` after the retirement commit |
| `group_state_get` | group ID (16) | state rows by prefix, each ≤8,192 (typed rows, section 1.13) |
| `attachment_manifest_in` | handled inside message processing | state (1) |
| `attachment_piece_in` | handled inside `envelope_in` (content type `0x02`) | range commit result (1) |
| `attachment_send` | chat ID (≤33), kind (1), file bytes or content handle, name (≤255), MIME (≤127) | attachment ID (16); at most 262,080 plaintext bytes in this update |
| `attachment_status` | attachment ID (16) | state (1), received bytes (8), charged bytes (8) |
| `attachment_open` | attachment ID (16) | file handle for the decrypted stream *(OQ 15)* |
| `storage_status` | none | tier (1), message bytes (8), attachment bytes (8), real free bytes (8), `erasure_pending` (1) |
| `settings_set_limit` | which (1), bytes (8) | `Ok` or `Refused(StorageLow)` |
| `maintenance_tick` | none | next wake (8); runs checkpoints, incremental vacuum, sweeps and cleanup batches within their page allowances |
| `integrity_check` | none | `cipher_integrity_check` outcome (1); at most 64 messages of at most 256 bytes each *(OQ 15)* |

Calls that would carry whole database state (`snapshot`, `restore`, `export_all`) do **not**
exist. B15's end-to-end check is that the screens work with only the calls above.

---

## 5. How step 2 will use this file

Step 2 creates these tables on the pinned SQLCipher 4.20.0 + LibTomCrypt 1.18.2 build and
measures, for each table and its main operations, the encoded maxima and the whole-operation page and
peak-space costs, on the desktop and the x86_64 emulator, through the estimate rule in §5 and the hook
harness in `experiments/sqlcipher-store/`. Anything marked *(OQ 5)* or *(OQ 6)* will be measured from the
pinned libsignal and reported as a **measurement**, never adopted as a limit. Results go in
`experiments/sqlcipher-store/results/`.

---

## 6. Measured results (step 2, 28 November 2026)

**Owner decisions, 28 November 2026.** (1) The app's `SessionStore` adapter refuses any commit that would store a libsignal session or sender-key record over 512 KB; the transaction rolls back and delivery from that contact stalls until the session is replaced. libsignal is not patched and its serialised bytes are not edited. Cost: a contact whose session passes the bound stops delivering until the session is replaced. *Open note, not a decision:* no per-contact set-up limit exists yet (`FINDINGS.md` point 4). (2) The sender-key hand-over accept has its own allowance of **352 pages**, just above the measured worst case of 344. Every other allowance stays as it is. The harness checks both (`oversized_session_and_sender_key_records_are_refused_and_roll_back`; the hand-over cases compare against 352).

Full tables: `experiments/sqlcipher-store/results/schema-measurements.md` (desktop `x86_64-pc-windows-msvc`) and `emulator-schema-measurements.md` (emulator, x86_64, Android 15 API 35, not a real phone; the `yap_test` AVD; `TEMP_STORE=3`, LibTomCrypt 1.18.2; run on 28 November 2026, 130 s, PASS, exit 0, **on the 46-table schema, before `join_requests` and `group_create` were added; not re-run since**); libsignal sizes in `experiments/libsignal-record-sizes/results/record-sizes.md` (desktop only). Not a real phone, not arm64 (built, not run), not real flash, not an audit.

- Current desktop run (`x86_64-windows`, SQLite 3.54.1, SQLCipher 4.20.0, LibTomCrypt 1.18.2, 100 s): schema created with **48 endpoint tables (with `join_requests` and the draft `group_create`), 5 carrier tables**. `cipher_integrity_check` returned no rows and `integrity_check` was `ok` on the filled databases.
- Every measured operation stayed within its section 5 estimate (result: PASS). On the emulator (emulator, x86_64, Android 15 API 35, not a real phone) the same run on the changed schema also passed, and every measured page count equals the desktop figure; only the platform line, `TEMP_STORE` (3 against 2) and run time differ. The earlier "548 single-table runs" count described the old schema and is not claimed for the current one.
- libsignal record maxima (answer to question 5): identity public 33, private 32, one-time pre-key 71, signed pre-key 137, Kyber pre-key 4,812. A **session record exceeds the stated 512 KB**: 156,589 bytes with one 2,000-key gap, 909,514 after five archived set-ups, **6,179,989** at libsignal's 40 archived states. Writing that costs 1,692 pages. A sender-key record reached **389,790** bytes (5 chains, 2,000-key gaps). Yap must enforce its own size limit, or the 512 KB figure does not hold.
- Over a class allowance in the current desktop run: only the hand-over accept, 340 pages (rolled back 330) against essential 320. It is now measured against its own 352-page allowance and fits (340 and 330; the report was re-run after the change). The epoch rollover is now batched: one 2,000-share batch costs 61 pages. A 64-entry offer reserved from the outbox costs 27 pages and on the carrier 22 (limit 1,024).
- Fixed-size cleanup: 200 history rows in one batch cost 262 pages; one 512 KB session delete 135.
- Not measurable under the bound: writing a 6,179,989-byte session cost 1,692 pages and a 19,131,707-byte one 4,954; under owner decision 1 such records are refused, not written.
- The write-ahead log was reused after a passive checkpoint; installing the hook set `wal_autocheckpoint` to 0 and no automatic checkpoint ran.

---

## Answers and remaining open questions

The planner answered the first 20 questions on 28 November 2026. Each answer is applied above
and marked *answered*. They are kept here in the order asked, so a reviewer can see what changed.

1. **Contacts: 128.** *Answered (planner, 28 November 2026):* the v3.1 limit is 128; the 64 in the endpoint contract describes today's code. Applied in `contacts`.
2. **Key width.** *Answered (planner, 28 November 2026):* a `MemberKey` is the libsignal identity key without its `0x05` type byte. All group tables store 32 bytes; 33 only where a libsignal API needs the identity. Rule written in section 0.
3. **Group state over 8 KiB.** *Answered (planner, 28 November 2026):* split to one row per entry, keyed by (group, structure ID, member); reason text in its own row. Applied in section 1.13.
4. **Group-state encoding and heads.** *Answered (planner, 28 November 2026):* typed rows, not a blob; a provisional ceiling of 64 current heads for measurement only, **to be settled in the group review**; no `kind 7`; one row per earlier term. Applied in section 1.13.
5. **Opaque libsignal record maxima.** *Answered (planner, 28 November 2026):* measure in step 2 and then state them. See the results.
6. **Exact-byte records.** *Answered (planner, 28 November 2026):* a 65,536-byte ceiling is fine; typical sizes are measured too. See the results.
7. **Pairing.** *Answered (planner, 28 November 2026):* at most 2 retained attempts; discovery commitment 33 bytes; a local `attempt_id` is fine.
8. **History status and route.** *Answered (planner, 28 November 2026):* status `queued`, `sent`, `acknowledged`, `failed`, `received`. Route fields from mesh v3.1 Part 2: `hops_left` (0 to 8) and the 17-byte receipt payload. Part 2 defines both, so the 64-byte placeholder is dropped.
9. **Profile switches.** *Answered (planner, 28 November 2026):* only the switches the proposals name: `recognition_enabled` and `refuse_when_full`; the per-friend switch is `contacts.recognition`. "Hide me now" is an action, not a column.
10. **Recognition sending generation.** *Answered (planner, 28 November 2026):* mesh v3.1 §3.3 says "the phone keeps a sending generation number": phone-wide, so a `meta` key.
11. **Cleanup cursor.** *Answered (planner, 28 November 2026):* keep (table and key).
12. **Counter windows.** *Answered (planner, 28 November 2026):* fixed windows matching the epoch; rows bounded by contacts plus group members; `group_pending` kinds from group §5a's tags.
13. **`group_received` quota.** *Answered (planner, 28 November 2026):* per-group accounting.
14. **`scramble_handled`.** *Answered (planner, 28 November 2026):* durable, 24 hours.
15. **Native bridge details.** *Answered (planner, 28 November 2026):* wait for B15. **Still open.**
16. **`YGX1` offers and the pairing queue.** *Answered (planner, 28 November 2026):* both durable. Offers in `temp_group_offers`; the queue in `pairing_queue`, deleted on cancel or expiry.
17. **Quotas.** *Answered (planner, 28 November 2026):* `received` and `work_records` count in the shared message counts; `group_received` and `catchup_*` per group; `rate_counters`, `epoch_shares` and `pins` count in the essential reserve. Others follow their owner (`history` and `attachments` per chat; `group_*` per group).
18. **`sender_hint`.** *Answered (planner, 28 November 2026):* checked against the proposals. Rotating address labels §3 makes the header's `sender_hint` **16 random bytes per envelope**, so nothing is stored per contact. Column dropped.
19. **Cross-store atomicity.** *Answered (planner, 28 November 2026):* fine as it is.
20. **Text limit.** *Answered (planner, 28 November 2026):* 4,096 bytes, the `YEP1` text body (1 to 4,096 UTF-8 bytes), inherited by group kind 1.

**New open questions raised by applying the answers**

21. **Temporary-group offer caps.** I found no stated cap on `YGX1` offers (group §3.10). `temp_group_offers` uses 64 rows for measurement only. What are the existing caps?
22. **Pairing queue bound.** `pairing_queue` uses a proposed 8 rows per attempt (16 for two retained attempts); the pairing proposal states no queue length.
23. **Group-state field coverage.** The `group_state` columns were written from the Rust structs in `groups/src/state.rs` at this commit. If those structs change, the typed rows change with them; the group review should confirm the list, in particular the settings-vote and warning column use.


## Owner-approved answers to the gate 3 and gate 6 questions (29 November 2026)

The build agents' open questions were answered by the owner on 29 November 2026. Each item below is owner-approved, 29 November 2026 unless it says otherwise.

- **Epoch plan across restarts (§2.4, gate 6 A Q2).** Store a small plan hash, or freeze the served list in `epoch_shares` before any share is used, so a contact added or removed mid-rollover cannot change the window after a restart.
- **Per-sender shared gate scope (§2.3, A Q8).** Scope 10 in §2.3 already covers the shared inner gate per sender and total; the build used scope 1 as its own stand-in, which is set-up attempts. Use scope 10 at integration.
- **Local delivery of a marked row (§3.1, A Q4).** On local delivery a carrier row with an own mark only has the mark cleared; it is not deleted.
- **Scramble handled IDs (§2.10, gate 6 C Q3).** Keep handled command IDs for 24 hours with the wipe.

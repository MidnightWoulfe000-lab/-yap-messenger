# Gate 1 step 2: typed schema, encoded maxima and operation costs

Run by `schema_report` from `experiments/sqlcipher-store/`. Schema: `src/schema_endpoint.sql` and `src/schema_carrier.sql`, from `docs/proposals/storage-schema-v1.md`. **Test harness only, not an audit, not integrated.**

## Platform and settings

| Setting | Value |
| --- | --- |
| platform | `x86_64-windows` |
| sqlite_version() | 3.54.1 |
| cipher_version | 4.20.0 community |
| cipher_provider | libtomcrypt |
| cipher_provider_version | 1.18.2 |
| cipher_page_size | 4096 |
| page_size | 4096 |
| cipher_memory_security | 1 |
| journal_mode | wal |
| synchronous (2 = FULL) | 2 |
| auto_vacuum (2 = INCREMENTAL) | 2 |
| secure_delete | 1 |
| cipher_hmac_algorithm | HMAC_SHA512 |
| cipher_kdf_algorithm | PBKDF2_HMAC_SHA512 |
| cipher_kdf_iter | error: Query returned no rows |
| cipher_use_hmac | 1 |
| cipher_plaintext_header_size | 0 |
| cache_spill | 483 |
| cache_size | -2000 |
| wal_autocheckpoint | 1000 |
| temp_store (0 default, 1 file, 2 memory) | 0 |
| compile_option | DEFAULT_WAL_AUTOCHECKPOINT=1000 |
| compile_option | DEFAULT_WAL_SYNCHRONOUS=2 |
| compile_option | HAS_CODEC |
| compile_option | TEMP_STORE=2 |
| compile_option | THREADSAFE=1 |

## Schema created

- endpoint database: **46 tables**, 30 explicit indexes, `user_version` 1
- carrier database: **5 tables**, 4 explicit indexes

## Encoded maximum row, by table

Every column at its maximum (blobs and text at the figure in the schema document, integers as large timestamps). Bytes are the SQLite record (header and body). Pages use 4,016 usable bytes.

| Table | Columns | Max row (bytes) | Pages per row | Rows preloaded (Used) |
| --- | ---: | ---: | ---: | ---: |
| `attachments` | 16 | 8867 | 3 | 135 |
| `catchup_requested` | 8 | 65652 | 17 | 18 |
| `catchup_served` | 8 | 65651 | 17 | 18 |
| `contacts` | 12 | 233 | 1 | 300 |
| `epoch_shares` | 5 | 63 | 1 | 18000 |
| `epoch_state` | 10 | 119 | 1 | 1 |
| `file_delete_intents` | 2 | 25 | 1 | 300 |
| `friend_requests` | 21 | 135394 | 34 | 8 |
| `group_accepted` | 11 | 65800 | 17 | 18 |
| `group_accepted_highest` | 3 | 58 | 1 | 300 |
| `group_heads` | 2 | 51 | 1 | 64 |
| `group_inboxes` | 7 | 100 | 1 | 300 |
| `group_keys` | 10 | 389950 | 98 | 4 |
| `group_log` | 10 | 8295 | 3 | 144 |
| `group_log_waiting_parents` | 3 | 84 | 1 | 300 |
| `group_member_terms` | 6 | 151 | 1 | 300 |
| `group_members` | 8 | 171 | 1 | 300 |
| `group_pending` | 9 | 65620 | 17 | 18 |
| `group_pending_counts` | 3 | 42 | 1 | 300 |
| `group_prekeys` | 12 | 6807 | 2 | 176 |
| `group_received` | 5 | 60 | 1 | 300 |
| `group_sessions` | 7 | 524397 | 131 | 4 |
| `group_state` | 10 | 205 | 1 | 300 |
| `group_state_entries` | 7 | 158 | 1 | 300 |
| `group_state_text` | 4 | 1086 | 1 | 300 |
| `group_used_base_keys` | 5 | 93 | 1 | 600 |
| `history` | 12 | 4254 | 2 | 300 |
| `identity` | 8 | 104 | 1 | 1 |
| `meta` | 3 | 123 | 1 | 300 |
| `outbox` | 8 | 65668 | 17 | 120 |
| `outbox_reservations` | 4 | 67 | 1 | 768 |
| `outbox_state` | 5 | 78 | 1 | 120 |
| `pairing` | 15 | 131311 | 33 | 9 |
| `pairing_queue` | 6 | 65580 | 17 | 18 |
| `pending_inputs` | 7 | 65627 | 17 | 18 |
| `pins` | 4 | 43 | 1 | 300 |
| `prekeys` | 5 | 4831 | 2 | 248 |
| `profile` | 7 | 103 | 1 | 1 |
| `rate_counters` | 4 | 59 | 1 | 300 |
| `received` | 6 | 65612 | 17 | 18 |
| `retirements` | 7 | 130 | 1 | 300 |
| `scramble_handled` | 4 | 49 | 1 | 300 |
| `seen_last_copies` | 2 | 57 | 1 | 3000 |
| `sessions` | 3 | 524333 | 131 | 4 |
| `temp_group_offers` | 8 | 113 | 1 | 300 |
| `work_records` | 3 | 64 | 1 | 2000 |
| `carrier_counters` | 5 | 30 | 1 | 1 |
| `carrier_meta` | 3 | 82 | 1 | 300 |
| `carrier_reservations` | 4 | 67 | 1 | 768 |
| `carrier_rows` | 5 | 65610 | 17 | 120 |
| `carrier_state` | 10 | 140 | 1 | 120 |

## One row, one operation, per table

Each cell is the worst of four runs: Fresh and Used database, each with `cache_spill` on and a 64 KiB cache, and with it off and the default cache. Pages are WAL frames the hook reported, or the peak extra space if larger. Estimate is the section 5 rule with 4,016 usable bytes: `2 x ceil(row / 4,016) + 16`.

| Table | Estimate | Insert | Update | Delete | Verdict |
| --- | ---: | ---: | ---: | ---: | --- |
| `attachments` | 22 | 9 | 7 | 12 | within estimate |
| `catchup_requested` | 50 | 22 | 19 | 22 | within estimate |
| `catchup_served` | 50 | 23 | 20 | 23 | within estimate |
| `contacts` | 18 | 3 | 4 | 3 | within estimate |
| `epoch_shares` | 18 | 2 | 2 | 2 | within estimate |
| `epoch_state` | 18 | n/a | 2 | n/a | within estimate |
| `file_delete_intents` | 18 | 2 | 2 | 2 | within estimate |
| `friend_requests` | 84 | 41 | 38 | 41 | within estimate |
| `group_accepted` | 50 | 23 | 20 | 23 | within estimate |
| `group_accepted_highest` | 18 | 2 | 2 | 2 | within estimate |
| `group_heads` | 18 | 2 | n/a | 2 | within estimate |
| `group_inboxes` | 18 | 3 | 4 | 3 | within estimate |
| `group_keys` | 212 | 102 | 100 | 103 | within estimate |
| `group_log` | 22 | 9 | 6 | 9 | within estimate |
| `group_log_waiting_parents` | 18 | 2 | n/a | 2 | within estimate |
| `group_member_terms` | 18 | 2 | 2 | 2 | within estimate |
| `group_members` | 18 | 3 | 3 | 3 | within estimate |
| `group_pending` | 50 | 23 | 20 | 23 | within estimate |
| `group_pending_counts` | 18 | 2 | 2 | 2 | within estimate |
| `group_prekeys` | 20 | 8 | 6 | 8 | within estimate |
| `group_received` | 18 | 3 | 4 | 3 | within estimate |
| `group_sessions` | 278 | 136 | 133 | 137 | within estimate |
| `group_state` | 18 | 2 | 2 | 2 | within estimate |
| `group_state_entries` | 18 | 2 | 2 | 2 | within estimate |
| `group_state_text` | 18 | 6 | 3 | 6 | within estimate |
| `group_used_base_keys` | 18 | 2 | 2 | 2 | within estimate |
| `history` | 20 | 8 | 6 | 8 | within estimate |
| `identity` | 18 | n/a | 2 | n/a | within estimate |
| `meta` | 18 | 2 | 2 | 2 | within estimate |
| `outbox` | 50 | 25 | 25 | 26 | within estimate |
| `outbox_reservations` | 18 | 3 | 4 | 3 | within estimate |
| `outbox_state` | 18 | 2 | 2 | 2 | within estimate |
| `pairing` | 82 | 39 | 36 | 39 | within estimate |
| `pairing_queue` | 50 | 22 | 19 | 22 | within estimate |
| `pending_inputs` | 50 | 23 | 20 | 23 | within estimate |
| `pins` | 18 | 2 | 2 | 2 | within estimate |
| `prekeys` | 20 | 7 | 4 | 10 | within estimate |
| `profile` | 18 | n/a | 2 | n/a | within estimate |
| `rate_counters` | 18 | 2 | 2 | 2 | within estimate |
| `received` | 50 | 23 | 20 | 23 | within estimate |
| `retirements` | 18 | 2 | 2 | 2 | within estimate |
| `scramble_handled` | 18 | 3 | 4 | 3 | within estimate |
| `seen_last_copies` | 18 | 3 | 4 | 3 | within estimate |
| `sessions` | 278 | 135 | 133 | 136 | within estimate |
| `temp_group_offers` | 18 | 3 | 4 | 3 | within estimate |
| `work_records` | 18 | 3 | 4 | 3 | within estimate |
| `carrier_counters` | 18 | n/a | 2 | n/a | within estimate |
| `carrier_meta` | 18 | 2 | 2 | 2 | within estimate |
| `carrier_reservations` | 18 | 2 | 2 | 2 | within estimate |
| `carrier_rows` | 50 | 23 | 21 | 23 | within estimate |
| `carrier_state` | 18 | 4 | 6 | 4 | within estimate |

572 single-table runs, 0 over their estimate.

## Whole operations

Run on the Used database (every table preloaded, then every third row deleted), once with `cache_spill` on and a 64 KiB cache and once with it off and the default cache. 'Pages' is the larger of WAL frames appended and peak extra space, worst of the two runs. 'Rule' is the section 5 estimate (each row rounded up to pages, doubled, plus 16); 'Tight' rounds the total bytes once. The class allowance is the table in section 5: ordinary and cleanup 1,024 pages, essential 320.

| Operation | Class | Row bytes (max) | Pages | Rule | Tight | Within rule | Within class |
| --- | --- | ---: | ---: | ---: | ---: | --- | --- |
| receive one-to-one text (512 KiB session, history row, 64 KiB receipt record) | ordinary 1,024 | 594567 | 162 | 324 | 314 | yes | yes |
| receive one-to-one text, ROLLED BACK | ordinary 1,024 | 594567 | 151 | 324 | 314 | yes | yes |
| send one-to-one text (session, history, 64 KiB outbox envelope) | ordinary 1,024 | 594638 | 164 | 324 | 314 | yes | yes |
| receive receipt (session, history status, outbox row removed) | essential 320 | 594456 | 165 | 320 | 314 | yes | yes |
| complete contact pairing (new session, contact, delete attempt, 2 pre-keys, queue) | essential 320 | 796803 | 221 | 424 | 414 | yes | yes |
| accept a sender-key hand-over (group session, new key, erase old key, accepted record, inbox) | essential 320 | 1370479 | 344 | 714 | 700 | yes | **OVER** |
| accept a sender-key hand-over with a TYPICAL sender-key state (600 bytes), 512 KiB session | essential 320 | 1370479 | 244 | 714 | 700 | yes | yes |
| accept a sender-key hand-over, ROLLED BACK | essential 320 | 1370479 | 333 | 714 | 700 | yes | **OVER** |
| receive group message (sender-key state, history, received record) | ordinary 1,024 | 394569 | 111 | 224 | 214 | yes | yes |
| accept a catch-up set-up (session, replay record, 64 KiB saved reply, charges) | essential 320 | 655879 | 178 | 352 | 344 | yes | yes |
| friend bootstrap stage 1 (group session, accepted record, 64 KiB saved input) | essential 320 | 655947 | 176 | 348 | 344 | yes | yes |
| friend bootstrap stage 2 (new contact session, request record, delete saved input) | essential 320 | 725587 | 197 | 382 | 378 | yes | yes |
| apply one group event on the shortcut path (log row, state rows, heads, member) | essential 320 | 9417 | 16 | 38 | 22 | yes | yes |
| group event waiting for 16 parents (log row, 16 waiting-parent rows) | essential 320 | 9639 | 13 | 54 | 22 | yes | yes |
| erase a key generation and set the erasure marker | essential 320 | 390073 | 104 | 214 | 212 | yes | yes |
| admission charge (two rate counters, own small transaction) | essential 320 | 118 | 3 | 20 | 18 | yes | yes |
| epoch rollover: ONE batch of 2,000 shares and the resume cursor (six batches for 12,000) | essential 320 | 126119 | 61 | 4018 | 80 | yes | yes |
| epoch rollover: ONE batch of 1,000 shares and the resume cursor (for comparison) | essential 320 | 63119 | 31 | 2018 | 48 | yes | yes |
| start-up batch: 128 work records | essential 320 | 8192 | 14 | 272 | 22 | yes | yes |
| work record done and deleted (one inner completion) | essential 320 | 64 | 3 | 18 | 18 | yes | yes |
| one seen-last-copy record | ordinary 1,024 | 57 | 3 | 18 | 18 | yes | yes |
| expire 1,000 seen-last-copy records | cleanup 1,024 | 57000 | 62 | 2016 | 46 | yes | yes |
| attachment range commit (ranges and charge) | ordinary 1,024 | 8990 | 8 | 24 | 22 | yes | yes |
| reserve a 64-entry offer from the outbox (64 outbox rows, 64 reservations) | ordinary 1,024 | 9280 | 27 | 272 | 22 | yes | yes |
| retire a contact (mark, secrets, generation, erasure marker) | essential 320 | 609 | 6 | 24 | 18 | yes | yes |
| leave a group: delete own inbox keys, raise generation, mark leaving | essential 320 | 676 | 5 | 28 | 18 | yes | yes |
| cleanup batch: delete one 512 KiB session | cleanup 1,024 | 524463 | 137 | 280 | 278 | yes | yes |
| cleanup batch: delete 10 history rows | cleanup 1,024 | 42670 | 25 | 58 | 38 | yes | yes |
| cleanup batch: delete 50 history rows | cleanup 1,024 | 212830 | 82 | 218 | 122 | yes | yes |
| cleanup batch: delete 100 history rows | cleanup 1,024 | 425530 | 143 | 418 | 228 | yes | yes |
| cleanup batch: delete 200 history rows | cleanup 1,024 | 850930 | 262 | 818 | 440 | yes | yes |
| carrier: accept one 64 KiB envelope and update the counters | carrier 1,024 | 65780 | 27 | 54 | 50 | yes | yes |
| carrier: evict one 64 KiB envelope and update the counters | carrier 1,024 | 65780 | 27 | 54 | 50 | yes | yes |
| carrier: reserve a 64-entry offer (64 state-row updates, 64 reservations) | carrier 1,024 | 13248 | 22 | 272 | 24 | yes | yes |
| carrier: promote an own-only row to the carrier quota | carrier 1,024 | 170 | 7 | 20 | 18 | yes | yes |

**Operations over their class allowance** (a finding about the layout or the class, not a harness failure):

- accept a sender-key hand-over (group session, new key, erase old key, accepted record, inbox) (344 pages, essential 320)
- accept a sender-key hand-over, ROLLED BACK (333 pages, essential 320)

## A session record at the largest size observed (not the stated 512 KiB)

`experiments/libsignal-record-sizes` built a session of 6179989 bytes by giving libsignal 43 set-ups, each followed by a gap of 2,000 skipped message keys (libsignal keeps 40 archived states). The stated limit is 524,288. The row below shows what writing that record costs in pages, with no estimate failure raised, because it is a finding about the limit, not a bug in the harness.

| Operation | Pages (frames or peak) | Rule for 512 KiB | Rule for this size | Essential class (320) | Ordinary class (1,024) |
| --- | ---: | ---: | ---: | --- | --- |
| update the session row, 6,179,989 bytes (40 archived states, 1 gapped chain each) | 1692 | 278 | 3094 | **does not fit** | **does not fit** |
| update the session row, 19,131,707 bytes (40 archived states, 5 gapped chains each) | 4954 | 278 | 9544 | **does not fit** | **does not fit** |

## Write-ahead log reuse across commits

Receive-style commit (512 KiB session update plus a history row), 20 times with the hook installed and no checkpoint:

- `wal_autocheckpoint` read back before the hook was installed: 1000; after: 0. Log length after 20 commits: 11531912 bytes, 2799 frames. Each commit appended 139-144 frames. No automatic checkpoint ran (installing the hook replaces it): the log grew past the automatic threshold with no checkpoint, so confirmed.
- `PRAGMA wal_checkpoint(PASSIVE)` returned (busy 0, log frames 2799, checkpointed 2799). Five more commits afterwards: log length 11531912 bytes (not longer than the length before), hook frame count 702.

## `PRAGMA cipher_integrity_check` and `integrity_check` on the filled databases

- endpoint, Used: file 37224448 bytes (9088 pages); `cipher_integrity_check` returned 0 rows; `integrity_check`: ok.
- carrier, Used: file 8617984 bytes (2104 pages); `cipher_integrity_check` returned 0 rows; `integrity_check`: ok.

## Result

- elapsed 152 s
- **PASS**: every measured operation stayed within its section 5 estimate; set-up checks passed.

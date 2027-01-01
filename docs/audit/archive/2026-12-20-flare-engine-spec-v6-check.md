# Flare engine specification v6: outside review

20 December 2026. Read-only specification and source inspection at commit `f09885b`. Only this review was written. No application code was changed and no application tests were run. Resolved means resolved in the written functional contract, not implemented or tested.

Scope: [specification version 6](../../proposals/flare-engine-spec-v1.md), the [v5 review](2026-12-20-flare-engine-spec-v5-check.md), the [v4 review](2026-12-20-flare-engine-spec-v4-check.md), the [v3 review](2026-12-20-flare-engine-spec-v3-check.md), the [v2 review](2026-12-20-flare-engine-spec-v2-check.md), the [original review](2026-12-20-flare-engine-spec-v1-check.md), and the binding owner answers at the end of [the Flare plan](../../proposals/flare-v1.md). Source checks covered `SecureModel.kt`, `MeshHub.kt`, endpoint engine, mesh, vault and attachment storage, `core/src/attachment.rs`, and `native/android`. Project architecture, security, audit, endpoint, release and nearby-messaging guardrails were consulted.

Cryptography was not assessed beyond lengths and functional contracts. This review does not assess cryptographic constructions, signature security, key security, domain separation, cryptographic ID security or anonymity. The specification's separate cryptographic review remains required. This inspection supplies no physical-phone, radio, decoder-safety or production-readiness evidence.

## Earlier items

This table covers all 18 original findings, 15 v2 findings, 13 v3 findings, 8 v4 findings and 7 v5 findings. It includes every item previously marked not resolved. References to findings below mean this review's new findings.

| Earlier item | Status | Why |
| --- | --- | --- |
| Original 1. Forwarding to later links | Resolved | Sections 1.7–1.8 retain a fixed snapshot of open handles and exclude later or reopened links. Viewing is separate. |
| Original 2. Enhanced security covers both modes | Resolved | Sections 1.9, 4.5 and 5.2 apply it to both modes, preserve the stored choice and latch cancellation of friends jobs and encrypted rows even across a merged on/off pair. |
| Original 3. Friends route isolation | Resolved | Section 4.2 carries route through pending rows, new-outbox records, persisted tables and cached receipts; suppression survives deletion and reconciliation. Early-piece receipts remain the explicit exception. |
| Original 4. Attachment integration | Not resolved | Plain stored `Yam1` bytes and shared preparation fit the current decoders, but moving Flare admission out of `apply_event` leaves its early-piece drain unspecified; finding 3. |
| Original 5. Friends expiry, storage and restart | Not resolved | Intent tracking and pre-snapshot outcomes improve the design, but absence checks and deletion success do not have the assumed storage contracts; findings 1–2. |
| Original 6. Per-friend upload discrepancy | Resolved | Owner Q1 expressly accepts per-friend uploads and one friends flare a minute; overhead and measured cost remain separate from estimates. |
| Original 7. Writer executor and message priority | Resolved | Section 1.11 retains try-acquire message drains, bounded queues, separate per-peer Flare writers, message-first draining and watchdogs. Phone latency remains unmeasured. |
| Original 8. Admission before queued work, including while off | Resolved | Section 1.10 checks type and length before allocation, uses separate gates and bounded callbacks, and streams discarded payloads. |
| Original 9. Two media maxima | Resolved | Section 1.2 uses one 256,000-byte clip ceiling and distinguishes media, typed and wire lengths. Section 4.1 gives 256,064 encrypted bytes and five pieces, matching the core constants. |
| Original 10. WANT accounting and reservations | Resolved | Sections 1.5–1.6 retain atomic owned reservations, two per link, four per phone and activation-relative head deadlines. |
| Original 11. Refusal state machine | Resolved | Mixed deferral uses status 2; stopped entries allow the authorised head/chunk count for 120 seconds. Clock and unsolicited-frame cases remain explicit. |
| Original 12. Dedupe and recovery | Resolved | Section 1.8 retains phone-wide admission across link turnover, no unexpired eviction and explicit best-effort deferred retries. |
| Original 13. Hiding a poster at OFFER | Resolved | Filtering is at HEAD with honest whole-entry cost. Same-boot timing is monotonic; the owner has now accepted the reboot fallback and six-hour loading clamp. |
| Original 14. Media checks after forwarding | Resolved | Section 3 withholds viewing and forwarding until structural and host checks pass, including the whole-file JPEG gate. |
| Original 15. Host contract and lifecycle | Resolved | Credits, sessions, bounded controls and stale-result handling remain; section 5.2 now separately latches friends-send cancellation. |
| Original 16. Capability and default statements | Resolved | Probe offers, empty feeds, persisted default-on choice, first-tab notice, no auto-off and Enhanced-security restoration match the binding answers. |
| Original 17. Simulation evidence and tests | Resolved | Model replay, comparison and real-phone trials remain distinct; emulator tests imply no physical validation. |
| Original 18. Absolute privacy wording | Resolved | Sections 2 and 4.6 disclose visible media, timing, continuity, saved copies, cross-mode recognition and fan-out without claiming anonymity. |
| v2 1. Writer still blocks unrelated traffic | Resolved | Section 1.11 prevents Flare token waits occupying message workers and gives each peer its own Flare writer. |
| v2 2. Own reservation rejected as duplicate | Resolved | Reservation ownership includes link, offer and entry; the matching head consumes its own reservation. Repeated IDs within an offer are covered. |
| v2 3. Serial HEAD deadlines and monopolised slots | Resolved | Two reservations per link and activation-relative deadlines fit serial clips. Inspection holds a slot without holding the next entry's turn. |
| v2 4. Dedupe proof ignores link turnover | Resolved | The phone-wide new-ID quota survives closure and a full table refuses admission instead of evicting unexpired entries. |
| v2 5. Prefix decoder disconnected from vault | Resolved | The four-byte timestamp remains outside stored `Yam1` bytes. Preparation, completion and playback use the existing strict decoder. The new admission-path omission is finding 3. |
| v2 6. Route lost at persistence and receipt replay | Resolved | Section 4.2 names all persistence boundaries; section 4.4 preserves contact-scoped suppression through reconciliation. |
| v2 7. Late pieces recreate deleted data | Resolved | Known deleted/refused flares retain classification to wire expiry and drop pieces before the vault, including after restart. Unknown-before-manifest pieces remain a stated limitation. |
| v2 8. Off-policy drops ordinary pieces; policy disagrees | Not resolved | Off-policy unknown pieces retain the ordinary path and switch-on restoration is correct, but collision refusal can still convert an ordinary attachment's later pieces into dropped Flare pieces; finding 4. |
| v2 9. Fan-out starvation and accounting | Resolved | Round-robin jobs, bounded holds and data, acceptance, attachment and control shares are specified. The 32-control test now covers class 2 initially and on replay, independently of route. |
| v2 10. Shared gate closes an innocent link | Resolved | `sharedOver` drops Flare data while preserving the compliant messaging link, with an ordinary-envelope test afterwards, including while Flare is off. |
| v2 11. Inspection cancellation and stale results | Resolved | Dispatch stops at two wedges, queued work receives `Paused`, blocked-call copies stay charged and stale results are discarded. |
| v2 12. Host back-pressure and cancellation | Resolved | Credits, per-entry cancellation, whole-entry STOP allowance and the newly independent friends cancellation flag cover the earlier omissions. |
| v2 13. Unanswered questions treated as decisions | Resolved | Binding answers now cover restoration, persistence, eviction and the reboot fallback. The remaining caption question leaves the existing both-mode caption rule in force. |
| v2 14. WebP encoder newer than minimum SDK | Resolved | Section 3 retains the API-level branch, quality below 100, opaque bitmap and actual-output gate, with API 26/29/30+ tests. |
| v2 15. Name conversion and tests disagree | Resolved | Unsigned single-byte indices, modulo-100 suffix, fixed vectors and allowed display-name collisions remain explicit. |
| v3 1. Enhanced-security restoration versus Q4 | Resolved | The owner's clarification is applied without rewriting `flare_on`; enabling Enhanced security deletes held media and cancels sends. |
| v3 2. Six-hour hiding has early exits | Resolved | Persistence and oldest-entry eviction at 256 entries are owner-approved. The additional reboot exception is now approved too. |
| v3 3. Live tombstones can be evicted | Resolved | Section 4.4 retains suppression to wire expiry without capacity eviction, including missing-row reconciliation. |
| v3 4. Deletion loses classification for receipts | Resolved | Classification survives deletion and reconciliation and is consulted before receipts; cached receipts retain their stored route. |
| v3 5. Friends accounting omits acceptance and replay | Resolved | Classes 1 and 2 share 2,048 acceptances, own posts stay outside that list and both classes face the 32-control replay threshold. Reclassification to ordinary explicitly restores the ordinary threshold. |
| v3 6. Message queue lost its memory bound | Resolved | Section 1.11 retains per-peer/global frame and byte limits, queue-time in-flight marking, rejection cleanup and release-then-recheck. |
| v3 7. Mixed WANT turns deferral into refusal | Resolved | Status 2 keeps clear bits unsettled and retryable under the busy back-off. |
| v3 8. Four credits do not bound chunks before STOP | Resolved | Section 1.6 allows a whole authorised entry by count for 120 seconds after STOP and no longer promises five chunks or five seconds. |
| v3 9. Control-lane bound ignores turnover | Resolved | Section 5.2 retires unseen/finished handles and keeps a fixed flag set, now including friends cancellation. |
| v3 10. Crash reconciliation cannot find untracked files | Not resolved | Durable intent and `flare.own` identify normal interrupted work, but query errors and unsuccessful unlinking can still lose the information needed for cleanup; findings 1–2. |
| v3 11. JPEG gate does not enforce its rule | Resolved | Section 3 walks baseline single-scan JPEG through entropy data to final EOI, rejecting later forbidden markers, extra scans and trailing bytes. |
| v3 12. Pausing offers does not bound queued inspections | Resolved | At two wedges dispatch stops and queued work is settled immediately without a third dispatch; held copies remain counted. |
| v3 13. Friends deletion leaves host plaintext | Resolved | `flare_gone`, generation checks, viewer closure, cache cleanup, stale-retrieval disposal and expiry timers remain explicit before completion reaches the screen. |
| v4 1. Switching back on contradicts the owner | Resolved | Received and own `off_hidden` copies return if unexpired and not individually hidden; cancelled sends stay cancelled. |
| v4 2. Early pieces and own posts defeat capacity proof | Resolved | Class 2 has phone-wide/per-contact limits within the shared budget; own posts have separate vault accounting and no received engine record. |
| v4 3. Latest settings erase destructive transitions | Resolved | Section 5.2 latches cancellation for user-off, Enhanced-on and Hide me now regardless of active mode, applies it before the final value and never revives cancelled sends. |
| v4 4. Whole-entry STOP allowance has five-second deadline | Resolved | State S, the cost explanation and tests agree on count plus 120 seconds after STOP. |
| v4 5. Intent gains deletion rights over ordinary attachment | Not resolved | The intended serial precheck and chat/manifest match are sound, but `Store::state` cannot prove absence after a query error; finding 1. Collision suppression also needs finding 4 to preserve ordinary progress. |
| v4 6. Reconciliation drops a live record | Resolved | Missing live rows change records to deleted/refused while retaining contact, attachment ID and both expiries. |
| v4 7. Hidden-list clamp can extend a hide | Resolved | The owner explicitly accepted the reboot exception. Section 1.8 and test 6.1.21 retain exact same-boot timing and honestly allow early/late expiry after reboot. |
| v4 8. Friends flares fill ordinary attachment slots | Resolved | Sections 4.3 and 5.3 reserve half the incomplete slots and three quarters of bytes for ordinary attachments without evicting them. Cleanup must still meet findings 1–2. |
| v5 1. Latched Enhanced action omits cancelling friends sends | Resolved | The separate `cancel_friends_sends` flag covers all three destructive events, jobs, encrypted pending rows and both outbox representations. Merged-transition tests include nearby messaging off. |
| v5 2. Admission error can follow attachment commit | Not resolved | V6 keeps the marker and introduces a pre-snapshot outcome, but bases cleanup on an error-hiding lookup and overstates deletion success; findings 1–2. |
| v5 3. Unclassified pieces bypass receipt reserve | Resolved | Sections 4.2–4.4 and 5.3 apply `control_count() < 32` to initial and regenerated class 1/2 receipts irrespective of route, including reclassification and restart tests. |
| v5 4. Piece ownership leaves early path open | Resolved | Item A scopes early keys, drain and purge by chat, requires the chat in the write helper, checks stored ownership and discards legacy unowned rows. Its vault-only implementation is independent of Flare. |
| v5 5. Reboot hiding policy lacks approval | Resolved | The final owner answer explicitly accepts the fallback. Sections 1.8, 5.2, 6.1.21 and 7 apply it and no longer treat it as unanswered. |
| v5 6. Own switch-hidden flares lack restoration | Resolved | Section 4.4 stores visibility on own vault rows, hides/restores them independently of jobs and received engine records, sweeps expiry first and never restarts a send. |
| v5 7. Test promises contradict contracts | Resolved | Off-policy tests retain refused records; route and acceptance class have separate assertions; acknowledged early-store loss is admitted and tested; the caption reference is corrected. |

Item A can be implemented and reviewed on its own: the existing engine supplies the chat in both manifest and piece events, the vault already has the database connection needed to read `attachments.chat_id`, and only its helper signatures, keys, callers and open-time migration need changing. No kind 9, Flare policy, new engine fields, native operation or store API change is needed. For existing group attachments, `group_keys.rs:1254` and `:1361` put the **group chat ID** in the event's `contact` field; preserve that meaning rather than replacing it with a member's contact ID. Run the ownership tests as ordinary endpoint tests with no Flare implementation, and include a group attachment regression through the same helper. This checks an existing event contract, not group governance. The Flare integration gaps below need not delay that separate fix.

The owner answers are correctly applied for per-friend upload/rate, mode switches, Hide me now, persisted default-on choice, no timer, first-tab notice, Enhanced restoration, hidden-list persistence/eviction/reboot, formats, clock tolerance, captions/replies, memory-first nearby storage, heap cap and worst-case budgets. Functional signature/key lengths alone were checked; the owner's pending cryptographic review is not supplied here. The remaining findings concern implementation contracts rather than unanswered owner policy.

## New findings in v6

### 1. Blocker: `Store::state` cannot prove that an attachment is absent

**Sections:** 4.4 ownership and post-commit failure rules; 5.3 vault hooks; 6.3.4.

V6 explicitly uses `Store::state(id)` for the precheck and again after an `admit` error. In `endpoint/src/attachments.rs:602–603`, it is `self.row(id).ok().map(|r| r.0)`. A database/read error therefore returns exactly the same `None` as an absent row. This is not the fallible absence proof requested in v5.

After an admission commit followed by a staging-file error, a failing lookup can take the specified “no attachment” branch and remove the only Flare intent. Recovery can then recreate an unmarked receiving file. At the precheck, an error can also defeat the premise that no old attachment exists; the later assumption that any found row must be newly owned is consequently unsafe. The chat/manifest match must remain mandatory, not be replaced by that assumption.

**Concrete fix:** use a fallible vault query returning `Result<Option<ownership metadata>>`, through the existing connection, without changing `attachments.rs` if that remains the chosen boundary. Only a successful absent result permits dropping the intent. On lookup failure retain the marker, return `Failed`, and acknowledge nothing. On an existing result verify chat and manifest against the intent before cleanup. Test independent lookup failures before admission and after its commit, then reopen before and after expiry; no foreign attachment may change and no owned attachment may lose its marker.

### 2. Blocker: deletion success does not establish the promised file cleanup

**Sections:** 4.4 post-commit rollback, reconciliation and expiry deletion; 5.3 “attachments.rs: no change”; 6.3.4.

V6 says `Store::delete` removes the row, both files and quota, and removes `flare_items` when that call returns `Ok`. Today's function has a weaker contract. At `attachments.rs:415–430` it chooses **one** name (final if present, otherwise staging), ignores `remove_file` errors, then calls `finish_delete`, which removes the database row and file intent and releases quota (`:437–456`). Recovery also ignores removal errors before clearing its marks (`:463–482`).

An unlink failure can therefore leave a file with no attachment row, file intent or Flare row even though deletion returned success. There is a second concrete case: publication records the final name before renaming staging (`:390–405`). If rename fails and the flare is then deleted in the running process, deletion targets the nonexistent final name and leaves staging behind. This contradicts the no-unmarked-file and byte-accounting promises. Injecting only a synthetic error return from `Store::delete` misses both cases.

**Concrete fix:** specify cleanup that durably retains both actual filenames until removal succeeds, treating only file-not-found as already removed. Preserve a cleanup marker and the required accounting while removal is outstanding; the vault must not discard the last filenames merely because the attachment row vanished. Either provide this in the vault with access to the existing columns and storage directory, or list a separately reviewed change to the store's deletion/recovery contract instead of promising no change there. Test actual unlink failure and failed publication rename followed by deletion, through both periodic cleanup and reopen. Assert that neither staging nor final files become untracked and that failed cleanup remains retryable.

### 3. Should fix: the new Flare admission path omits the early-piece drain

**Sections:** 4.1 receive dispatch; 4.4 `admit_flare`; 5.3 main vault work and item A; 6.3.3.

The current ordinary manifest arm calls `drain_early` immediately after successful admission (`vault.rs:1279–1280`). V6 correctly moves kind 9 admission to `admit_flare` before snapshot/view construction and leaves the ordinary arm in place. However, the new function's specified sequence lists checks, intent, admission, cleanup and outcome, with no call to the chat-scoped drain. Item A describes draining when a chat's manifest is admitted but does not connect its helper to this new path.

Pieces already acknowledged before their manifest will otherwise remain early rows until pruning. Exact replay invokes `cached_response` without emitting the piece event (`engine.rs:966–970`), so it cannot complete the flare. Merely requiring an out-of-order test does not define the missing operation.

**Concrete fix:** explicitly require successful `admit_flare` to call item A's `drain_early(chat, id)` with the authenticated chat and plain manifest, before finalising its outcome and snapshot/view. Define the result if draining publishes, fails or triggers deletion, and retain intent coverage throughout. Refusal purges only that chat's early rows. Test all pieces before the manifest, mixed ordering, completion during drain and restart, with a second chat's same-ID early rows left untouched. Keep this call in the friends work item; item A itself needs no Flare path.

### 4. Should fix: collision refusal can suppress an existing ordinary attachment's pieces

**Sections:** 4.4 existing-ID refusal, `flare_outcome`, suppression and attachment-class index; 4.5 ordinary attachments; 6.3.4 and 6.3.12.

When a kind 9 manifest reuses an existing ordinary attachment ID, the vault rightly refuses admission without changing that file. But section 4.4 also requires the engine to retain a `refused` Flare record for that contact and ID. Its piece rule then classifies every later matching piece as Flare and drops it **before the vault**. This overrides the existing ordinary manifest's class-0 association. A partially received ordinary attachment can stop progressing after the collision, despite its rows and quota being unchanged. The same-contact case matters; contact-scoped records already separate another contact's collision.

Item A cannot prevent this because the engine never delivers those later pieces to its ownership check. Existing collision tests check rows/files/quota at refusal but do not require ordinary completion afterwards.

**Concrete fix:** distinguish an ID collision with an existing ordinary attachment from a refused new Flare. Preserve the ordinary contact/ID association and later ordinary piece delivery; do not install an attachment-wide Flare suppression entry that overrides it. Keep the rejected kind 9 envelope's acceptance/receipt classification separately, and define precedence consistently across the index, suppression lookup and restart. Add a test with an ordinary manifest, one piece, a same-contact colliding kind 9, then the remaining ordinary pieces: it must complete normally before and after restart, with no Flare intent or ownership transfer. Also repeat the other-contact case and keep known deleted-Flare suppression tests passing. This is friends integration work, separate from item A.

Verdict: not ready

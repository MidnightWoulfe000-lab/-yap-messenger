# Flare engine specification v8: outside review

20 December 2026. Document and source inspection at commit `11094d5`. Only this review was written. No application code was changed and no application tests were run. Resolved means resolved in the written functional contract, not implemented or tested.

The repository's Python link checker could not run because Python was unavailable. PowerShell checks passed for this review's three local links, all 70 earlier-item rows and the final verdict.

Scope: [specification version 8](../../proposals/flare-engine-spec-v1.md), the [v7 review](2026-12-20-flare-engine-spec-v7-check.md), its six preceding reviews and the binding owner answers at the end of [the Flare plan](../../proposals/flare-v1.md). Source checks covered `endpoint/src/attachments.rs`, `vault.rs`, `engine.rs`, `engine/group_keys.rs`, `core/src/attachment.rs`, `SecureModel.kt`, `MeshHub.kt` and `native/android/src/lib.rs`. The project architecture, security, group, audit, endpoint, release and nearby-messaging guardrails were consulted.

Cryptography was not assessed beyond lengths and functional contracts. This review does not assess cryptographic constructions, signature security, key security, domain separation, cryptographic ID security or anonymity. It does not supply the separate cryptographic review required before code. It provides no physical-phone, radio, decoder-safety or production-readiness evidence.

## Earlier items

The table includes all 65 items preceding v7 and all five v7 findings. References to numbered findings below mean this review's findings. A previously resolved item is marked not resolved where v8 introduces a regression in that contract.

| Earlier item | Status | Why |
| --- | --- | --- |
| Original 1. Forwarding to later links | Resolved | Sections 1.7 and 1.8 retain the fixed snapshot of open link handles, exclude later/reopened links and separate viewing from forwarding. |
| Original 2. Enhanced security covers both modes | Resolved | Sections 1.9, 4.5 and 5.2 cover both modes, preserve the stored choice and latch destructive actions and send cancellation across merged changes. |
| Original 3. Friends route isolation | Resolved | Section 4.2 carries route through pending rows, new outbox records, both persisted tables and cached receipts. Known-Flare classification survives deletion and reconciliation; early-piece receipts remain the stated exception. |
| Original 4. Attachment integration | Resolved | Section 4.1 keeps stored manifests as plain Yam1. Section 4.4 now supplies a fallible Flare piece path and a non-consuming early drain, with early-row deletion committed alongside the snapshot and live marker. |
| Original 5. Friends expiry, storage and restart | Not resolved | Saved-name cleanup is resumable, but the pre-recovery pass still misses interrupted publication before cleanup starts. The new send-failure rule can also delete a retained own copy prematurely; findings 1 and 2. |
| Original 6. Per-friend upload discrepancy | Resolved | Owner Q1 expressly accepts one upload per friend and one friends flare a minute. Estimates remain separate from measured cost. |
| Original 7. Writer executor and message priority | Resolved | Section 1.11 retains bounded message queues, try-acquire drains, separate per-peer Flare writers, message-first draining and watchdogs. Physical latency remains unmeasured. |
| Original 8. Admission before queued work, including while off | Resolved | Section 1.10 reads type and checks length before allocation, uses separate gates and bounded callbacks, and streams discarded payloads. |
| Original 9. Two media maxima | Resolved | Sections 1.2 and 4.1 use 256,000 media bytes, distinguish payload/typed/wire lengths and give 256,064 encrypted bytes in five attachment pieces. These fit the cited core limits. |
| Original 10. WANT accounting and reservations | Resolved | Sections 1.5 and 1.6 retain atomic owned reservations, two per link, four per phone and activation-relative head deadlines. |
| Original 11. Refusal state machine | Resolved | Mixed deferral uses status 2. Stopped entries allow the authorised whole-entry count for 120 seconds; unsolicited frames and clock cases are explicit. |
| Original 12. Dedupe and recovery | Resolved | Section 1.8 retains phone-wide admission across link turnover, refuses admission rather than evicting unexpired entries and states the best-effort retry limit. |
| Original 13. Hiding a poster at OFFER | Resolved | Filtering is at HEAD with whole-entry cost. Same-boot timing is monotonic; the binding owner answer accepts the reboot fallback and six-hour loading clamp. |
| Original 14. Media checks after forwarding | Resolved | Section 3 withholds viewing and forwarding until structural and host checks pass, including the whole-file JPEG gate. |
| Original 15. Host contract and lifecycle | Resolved | Section 5.2 retains credits, sessions, bounded controls, stale-result handling and independent friends-send cancellation. |
| Original 16. Capability and default statements | Resolved | Probe offers, empty feeds, persisted default-on choice, first-tab notice, no auto-off and Enhanced-security restoration follow the owner answers. |
| Original 17. Simulation evidence and tests | Resolved | Model replay, comparison and real-phone trials remain distinct. Emulator tests establish no physical validation. |
| Original 18. Absolute privacy wording | Resolved | Sections 2 and 4.6 disclose visible media, timing, continuity, saved copies, cross-mode recognition and fan-out without claiming anonymity. |
| v2 1. Writer still blocks unrelated traffic | Resolved | Section 1.11 prevents a Flare token wait occupying a message worker and gives each peer its own Flare writer. |
| v2 2. Own reservation rejected as duplicate | Resolved | Ownership includes link, offer and entry; the matching HEAD consumes its reservation. Repeated IDs within an offer are covered. |
| v2 3. Serial HEAD deadlines and monopolised slots | Resolved | Two reservations per link and activation-relative deadlines fit serial clips. Inspection holds a slot without holding the next entry's turn. |
| v2 4. Dedupe proof ignores link turnover | Resolved | The phone-wide new-ID quota survives link closure and a full table refuses admission without forgetting unexpired entries. |
| v2 5. Prefix decoder disconnected from vault | Resolved | Section 4.1 keeps the timestamp outside stored Yam1 bytes, so existing manifest decoders remain applicable. The new fallible helper handles Flare completion. |
| v2 6. Route lost at persistence and receipt replay | Resolved | Section 4.2 names the persistence and hydration boundaries; 4.4 preserves contact-scoped suppression through reconciliation. |
| v2 7. Late pieces recreate deleted data | Resolved | Deleted/refused records classify pieces before vault dispatch through wire expiry, also after restart. Unknown-before-manifest pieces remain an explicit limitation. |
| v2 8. Off-policy drops ordinary pieces; policy disagrees | Resolved | Unknown pieces retain the ordinary path, switch-on restores eligible copies and Collision preserves an ordinary attachment's index and later pieces. |
| v2 9. Fan-out starvation and accounting | Not resolved | The scheduler, holds and capacity reservations remain specified, but v8's unconditional cleanup after a send failure can remove the shared source needed by waiting friends; finding 2. |
| v2 10. Shared gate closes an innocent link | Resolved | Section 1.10 drops Flare data on sharedOver while preserving the compliant messaging link, including while Flare is off. |
| v2 11. Inspection cancellation and stale results | Resolved | At two wedges dispatch stops, queued requests receive Paused, running-call copies remain charged and stale results are discarded. |
| v2 12. Host back-pressure and cancellation | Resolved | Credits, per-entry cancellation, whole-entry STOP allowance and the independent friends-cancellation flag cover the earlier omissions. |
| v2 13. Unanswered questions treated as decisions | Resolved | Binding answers cover restoration, persistence, eviction and reboot behaviour. The remaining caption question leaves captions on both media types until the owner changes the rule. |
| v2 14. WebP encoder newer than minimum SDK | Resolved | Section 3 retains the API-level branch, quality below 100, opaque bitmap and actual-output gate, with API 26/29/30+ tests. |
| v2 15. Name conversion and tests disagree | Resolved | Unsigned byte indices, modulo-100 suffix, fixed vectors and permitted display-name collisions remain explicit. |
| v3 1. Enhanced-security restoration versus Q4 | Resolved | The owner's clarification is applied without rewriting flare_on; Enhanced-on deletes held media and cancels sends. |
| v3 2. Six-hour hiding has early exits | Resolved | Persistence, oldest-entry eviction at 256 and the reboot exception are all owner-approved. |
| v3 3. Live tombstones can be evicted | Resolved | Section 4.4 retains suppression to wire expiry without capacity eviction, including missing-row reconciliation. |
| v3 4. Deletion loses classification for receipts | Resolved | Classification survives deletion and reconciliation and is consulted before receipts; cached receipts retain their stored route. |
| v3 5. Friends accounting omits acceptance and replay | Resolved | Classes 1 and 2 share 2,048 acceptances; own posts are outside that list. Both classes face the 32-control replay threshold, and reclassification to ordinary restores the ordinary threshold. |
| v3 6. Message queue lost its memory bound | Resolved | Section 1.11 retains per-peer/global frame and byte bounds, queue-time in-flight marking, rejection cleanup and release-then-recheck. |
| v3 7. Mixed WANT turns deferral into refusal | Resolved | Status 2 leaves clear bits unsettled and retryable under the busy back-off. |
| v3 8. Four credits do not bound chunks before STOP | Resolved | Section 1.6 allows the whole authorised entry by count for 120 seconds after STOP, rather than promising five chunks or five seconds. |
| v3 9. Control-lane bound ignores turnover | Resolved | Section 5.2 retires unseen/finished handles and keeps a fixed set of flags, including friends cancellation. |
| v3 10. Crash reconciliation cannot find untracked files | Not resolved | Rows and saved names now survive helper failures, but recovery can still abort before the vault reconciles interrupted publication; finding 1. |
| v3 11. JPEG gate does not enforce its rule | Resolved | Section 3 walks baseline single-scan JPEG through entropy data to final EOI, rejecting later forbidden markers, extra scans and trailing bytes. |
| v3 12. Pausing offers does not bound queued inspections | Resolved | At two wedges dispatch stops and queued work is settled without a third dispatch; running-call copies remain counted. |
| v3 13. Friends deletion leaves host plaintext | Resolved | flare_gone, generation checks, viewer closure, cache cleanup, stale-retrieval disposal and expiry timers remain explicit before completion reaches the screen. |
| v4 1. Switching back on contradicts the owner | Resolved | Received and own off_hidden copies return if unexpired and not individually hidden; cancelled sends stay cancelled. Finding 2 concerns a new premature deletion, rather than this restoration rule. |
| v4 2. Early pieces and own posts defeat capacity proof | Resolved | Class 2 has phone-wide/per-contact limits within the shared budget. Own posts have separate vault accounting and no received engine record. |
| v4 3. Latest settings erase destructive transitions | Resolved | Section 5.2 latches cancellation for user-off, Enhanced-on and Hide me now before applying the final value, regardless of active mode. |
| v4 4. Whole-entry STOP allowance has five-second deadline | Resolved | State S, the cost explanation and tests agree on count plus 120 seconds after STOP. |
| v4 5. Intent gains deletion rights over ordinary attachment | Resolved | Section 4.4 requires fallible successful absence before intent, then matching chat and manifest for attachment cleanup. Collision preserves ordinary progress. |
| v4 6. Reconciliation drops a live record | Resolved | Missing live rows change records to deleted/refused while retaining contact, attachment ID and both expiries. |
| v4 7. Hidden-list clamp can extend a hide | Resolved | The final owner answer expressly accepts the reboot exception. Same-boot elapsed timing and the disclosed reboot limits remain. |
| v4 8. Friends flares fill ordinary attachment slots | Resolved | Sections 4.3 and 5.3 reserve half the incomplete slots and three quarters of bytes for ordinary attachments. The separate cleanup/recovery failure is finding 1. |
| v5 1. Latched Enhanced action omits cancelling friends sends | Resolved | cancel_friends_sends covers the three destructive events, jobs, encrypted pending rows and both outbox representations, including merged transitions while nearby messaging is off. |
| v5 2. Admission error can follow attachment commit | Not resolved | Fallible ownership, retained intent and non-consuming drain fix running-process rollback. A crash before cleanup captures names can still leave publication recovery ahead of the required rollback; finding 1. |
| v5 3. Unclassified pieces bypass receipt reserve | Resolved | Sections 4.2 to 4.4 apply control_count() < 32 to initial and regenerated class 1/2 receipts independently of route. |
| v5 4. Piece ownership leaves early path open | Resolved | Item A scopes early keys, drain and purge by authenticated chat, checks stored ownership, discards legacy unowned rows and preserves group chat IDs. |
| v5 5. Reboot hiding policy lacks approval | Resolved | The final owner answer approves the fallback, and sections 1.8, 5.2, 6.1.21 and 7 apply it as a decision. |
| v5 6. Own switch-hidden flares lack restoration | Resolved | Own-row visibility and restoration are defined independently of jobs and received engine records, after expiry and without restarting sends. |
| v5 7. Test promises contradict contracts | Resolved | The specific earlier errors about refused records, receipt route versus class, acknowledged early-store overflow and the caption reference remain corrected. The newly stale helper references are finding 4. |
| v6 1. Store::state cannot prove absence | Resolved | attachment_owner returns Result<Option<Owner>> through public Store::conn; only successful absence permits intent, errors retain state and cleanup checks chat plus manifest. |
| v6 2. Deletion success does not establish file cleanup | Not resolved | Both filenames and cleanup charge survive deletion, and absent-row retries are defined. Startup still cannot reach that cleanup in all interrupted publication states; finding 1. |
| v6 3. Admission omits the early-piece drain | Resolved | The drain is before outcome/snapshot/view, reads only that chat's early rows and retains them until the live/snapshot transaction commits. A fallible helper distinguishes storage failure from rejection. |
| v6 4. Collision refusal suppresses ordinary pieces | Resolved | Collision keeps its own class 1/route 1 acceptance without a Flare record or index change. First-manifest precedence preserves ordinary completion, including restart and index-expiry cases. |
| v7 1. Store recovery prevents vault cleanup | Not resolved | The new hold-folder pass handles saved deleting/cleanup names, but not pending publication or an interrupted own preparation before its live row exists; finding 1. |
| v7 2. Retrying deleting after the attachment row has gone | Resolved | Both deleting and cleanup resume from saved names. Successful absence skips Store::delete, lookup errors retain everything and another owner is protected. |
| v7 3. Drain rollback loses acknowledged pieces | Resolved | Flare reads rather than consumes early rows; deletion shares the snapshot/live commit. Prefix-write failure, publication then commit failure and process death retain the acknowledged early data for manifest retry, within the stated one-hour/40-row limits. |
| v7 4. Shared helpers delete before filename capture | Resolved | Flare gets a no-delete preparation variant, its own checked completion path and the vault deletion wrapper. Publication keeps its assigned final name in the attachment row. These close the specified filename-loss paths without B; the new over-broad cleanup rule is finding 2. |
| v7 5. Item B promises periodic retry without a caller | Resolved | B now promises only reopen/direct-method retry, and its tests say so. B2 separately owns the production maintenance caller and host tick. Finding 3 concerns how that bounded method progresses through its backlog. |

## Owner answers and independent work items

The written policy follows per-friend uploads and one friends flare a minute; the nearby switch affecting nearby mode alone; Enhanced security and Hide me now affecting both modes; persisted default-on choice; no four-hour timer; first-tab notice; Enhanced security overriding rather than rewriting that choice; and restoration of eligible received and own switch-hidden copies without reviving sends. It also follows the six-hour hidden-poster rule, persistence, 256-entry oldest-first eviction, accepted reboot fallback, quarter-heap holding cap, worst-case budgets and 30% pacing reserve. WebP with JPEG fallback, five-minute future tolerance, twenty-minute nearby age check, memory-first nearby holding, captions drawn onto both media types and friends-only replies are retained. Friends notify with message lock-screen privacy; nearby flares do not. The clip-caption question leaves the binding both-media rule in force. Findings 1 and 2 prevent all storage effects of these policies being delivered reliably; they do not require new owner policy.

**A is independently implementable.** `vault.rs:1257-1388` has the direct and early paths, and `Store::conn` permits the ownership query without a store API change. Existing engine events already supply the chat. `engine/group_keys.rs:1254` and `:1361` supply the group chat ID in contact; preserve that opaque value throughout. Helper signatures, scoped keys, legacy-row removal and ordinary/group endpoint tests need neither Flare, B, B2, C nor native changes. The richer Flare drain remains outside A.

**Narrowed B is independently implementable, subject to clarifying finding 3.** The attachment row already holds both names and the charge; deletion marks and recovery live in the store. Both-file cleanup, retained Deleting state, open retry and a public bounded retry method can be changed and tested in `attachments.rs` without vault/Android/native changes or Flare. Direct invocation in a test proves the method, not a production timer. It has no dependency on A or C.

**B2 is a separate implementable work item, with its declared dependency on B.** It is independent of Flare, A and C, but cannot compile against today's unchanged store without B's method. Put its caller in vault maintenance: the existing `prune` is `State::prune` in `engine.rs:310`, which has no store, rather than an existing vault method. The serial vault step is the appropriate boundary. `SecureModel.kt:278-284` already has a three-second pump timer, but `pump` returns before pending work when transports are off and calls pending conditionally (`:1302-1315`). Place the maintenance tick outside those gates and state its awake/process-lifetime limit. The native endpoint path already forwards other operations to `Vault::execute` (`native/android/src/lib.rs:104-109`), so a new JNI entry point is unnecessary. Test the actual host/vault path with no queued packets and transports off, without reopening.

**C is independently implementable.** Its scope is the orphan unlink at `attachments.rs:572-577`: count and skip that removal error while retaining errors from directory enumeration, database access and the other recovery phases. It needs no Flare, A, B or B2. Test an obstructed orphan beside a removable orphan and a valid ordinary attachment. C only changes the orphan walk; it does not fix the publication branch in finding 1.

## New findings in v8

### 1. Blocker: the pre-recovery pass misses interrupted publication

**Sections:** 4.4 Start-up order, Deletion paths and crash reconciliation; 5.2 startup; 5.3; tests 6.3.4, 6.3.14 and 6.3.16-17.

The new pre-recovery pass visits only flare_items rows already marked deleting or cleanup. A received admission can instead be pending when `Store::publish` commits Publishing and its final name, before the rename or before a failed rename reaches vault cleanup. Own preparation can leave the same attachment state under flare.own before it has a live flare_items row. A process death at either point skips the new pass.

`Store::recover` handles Publishing before the vault sweep (`attachments.rs:531-550`). When the final name is absent and staging exists, it retries `fs::rename(&staging, &final_path)?` at line 540. If that rename still fails, `Vault::open` propagates the error (`vault.rs:165-167`), and the tracked rollback never runs. There need not be any orphan for C to skip. V8's claim that only a file which could neither be removed nor renamed can still stop open is therefore too strong: it has not even tried the pending flare's removal before this rename. The newly retained preparation row makes this boundary particularly important.

**Concrete fix:** extend pre-recovery coordination to interrupted owned admissions and incomplete own preparations, using successful chat/manifest ownership checks and durably capturing both names and the charge before cleanup. Ensure that subsequent store recovery cannot attempt publication of an attachment selected for rollback; simply moving its staging name while leaving Publishing is insufficient because recovery can recreate files. Alternatively list a separately reviewed store recovery interface which defers these identified rows to the vault. Keep ordinary rows and real lookup errors protected. Test process death immediately after PublishRowCommitted and after a rename error but before cleanup starts, for received and own flares, with the rename fault still active on reopen. Require ordinary opening and tracked cleanup where removal is possible, preservation of early rows for manifest retry and retained names/charge where cleanup is still obstructed. Do not rely on B or C.

### 2. Should fix: one friend's send failure can delete everyone's shared source

**Sections:** 4.1 shared preparation; 4.3 incremental fan-out and own-copy lifetime; 4.4 Deletion paths; test 6.3.17(d).

The new deletion inventory says that any failure after prepare_flare runs tracked cleanup for the own copy, and test 6.3.17(d) requires cleanup after a failed send_flare step. But send_flare is the per-friend operation of section 4.3, reading one shared prepared file. That section says an unready friend or a friend whose encryption fails is skipped while other friends continue. Today's model confirms the distinction: preparation creates the local object (`vault.rs:641-738`), while the contact-specific send can fail later (`engine.rs:724-787`).

For example, friend A has been queued, friend B's send fails and friend C is waiting. Following the new unconditional cleanup removes C's source and the poster's retained own copy, although the job should continue and that own copy has not expired or been hidden/deleted by its owner. Saving the filenames fixes tracking, but does not authorise deleting this shared object.

**Concrete fix:** distinguish failed initial creation/job admission from a failed per-friend queue attempt. Roll back the failing friend's staged engine changes, mark that friend skipped as specified and retain the shared attachment and live own row for other friends and the poster. Run whole-copy cleanup only under the specified own-copy deletion policy or when an uncommitted creation is abandoned. Replace the blanket failure sentence and narrow test 6.3.17(d). Add the A-success/B-failure/C-waiting case, a restart between scheduling turns and an assertion that the own copy remains viewable and switch-restorable until its proper expiry/deletion.

### 3. Should fix: the bounded deletion retry has no progress rule beyond its first batch

**Sections:** 5.3 items B and B2; test 6.3.13.

B requires retrying every Deleting row once while allowing at most 16 rows per call. There can be more than 16: the store permits 64 incomplete rows (`attachments.rs:25-26`), independently of further published rows selected for deletion. The contract neither selects a batch nor says how later calls reach rows beyond it. An implementation which repeatedly selects the first 16 can spend every B2 tick on permanently obstructed files while never retrying a seventeenth file whose obstruction has gone. Returning a remaining count does not ensure progress.

**Concrete fix:** say that each call attempts a batch of at most 16 and define fair continuation, for example a cursor with wrap-around which advances past failed rows too. Keep reopen recovery distinct from that bounded batch. With more than 16 Deleting rows, keep the first batch obstructed, unblock a later row and exercise repeated calls and the B2 caller without reopening. Require that later row to be retried and its quota released only once both names are gone. This stays within B's existing file scope; it creates no Flare dependency.

### 4. Note: the end-to-end test still names helpers forbidden for Flare

**Sections:** 6.3.3 versus 4.4 and 5.3.

Test 6.3.3 still requires admission through apply_event and publication through write_piece. V8 expressly leaves the ordinary manifest arm unchanged, moves kind 9 admission to admit_flare before the snapshot and requires write_flare_piece so ordinary helpers cannot hide errors or delete/reset before tracking. The later tests describe the new route, but this original end-to-end test describes the superseded one.

**Concrete fix:** update 6.3.3 to exercise admit_flare/read_early and write_flare_piece through Vault::step, including later pieces, publication, restart and JNI playback. Keep an ordinary attachment control using apply_event/write_piece. Assert that Flare does not enter the ordinary completion helper.

Verdict: not ready

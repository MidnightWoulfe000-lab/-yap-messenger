# Flare engine specification v5: outside review

20 December 2026. Read-only document and source inspection at commit `f384bee`. Only this review was written. No application code was changed and no application tests were run. “Resolved” means resolved in the written functional design, not implemented or tested.

Scope: [specification version 5](../../proposals/flare-engine-spec-v1.md), the [v4 review](2026-12-20-flare-engine-spec-v4-check.md), the [v3 review](2026-12-20-flare-engine-spec-v3-check.md), the [v2 review](2026-12-20-flare-engine-spec-v2-check.md), the [original review](2026-12-20-flare-engine-spec-v1-check.md), and the binding owner answers in [the Flare plan](../../proposals/flare-v1.md). Source checks covered `MeshHub.kt`, `LocalMesh.kt`, `FloodGuard.kt`, `SecureModel.kt`, endpoint engine, vault, attachment store and mesh paths, `core/src/attachment.rs`, and `native/android`. Architecture, security, audit, local-mesh, endpoint and release guardrails were consulted.

Cryptography was not assessed beyond lengths and functional contracts. This review does not assess cryptographic constructions, signature security, key security, domain separation, cryptographic ID security or anonymity. It does not replace the separate cryptographic review required by the specification. No physical-phone, radio, decoder-safety or production-readiness conclusion follows from this inspection.

## Earlier items

The table accounts for all 18 original items, 15 new v2 items, 13 new v3 items and 8 new v4 items, including every item previously marked not resolved. Finding numbers in the explanations refer to the new findings below.

| Earlier item | Status | Why |
| --- | --- | --- |
| Original 1. Forwarding to later links | Resolved | Sections 1.7–1.8 retain a fixed snapshot of open handles, exclude later and reopened links, and separate viewing from forwarding. |
| Original 2. Enhanced security covers both modes | Not resolved | The policy covers both modes and restores the stored choice correctly, but the new coalescing flags do not expressly preserve cancellation of friends sends for an Enhanced-on/off pair; finding 1. |
| Original 3. Friends route isolation | Resolved | Sections 4.2 and 4.4 preserve routing in pending, accepted and new-outbox records, and retain classification through deletion and missing-row reconciliation. The early-piece receipt exception remains explicit. Finding 3 concerns capacity rather than route isolation. |
| Original 4. Attachment integration | Resolved | Section 4.1 stores an ordinary `Yam1`, with the four-byte timestamp outside it, and prepares one shared object. Existing strict vault decoders remain applicable. The separate admission-error defect is finding 2. |
| Original 5. Friends expiry, storage and restart | Not resolved | Retained suppression and ownership checks improve recovery, but removing the intent on every admission error can leave a committed attachment without any Flare marker; finding 2. |
| Original 6. Per-friend upload discrepancy | Resolved | Binding Q1 authorises per-friend uploads and one friends flare a minute. Estimates still distinguish piece bytes from overhead and measurements. |
| Original 7. Writer executor and message priority | Resolved | Section 1.11 retains non-blocking per-peer tokens, bounded queues, separate Flare writers, message-first draining and watchdogs. It addresses the specific shared-worker starvation case without claiming measured phone latency. |
| Original 8. Admission before queued work, including while off | Resolved | Section 1.10 retains type/length checks before allocation, separate gates, streaming discard and bounded callbacks; shared exhaustion preserves the ordinary link. |
| Original 9. Two media maxima | Resolved | The 256,000-byte media ceiling remains distinct from encrypted, typed-frame and wire lengths. A maximum clip has four attachment segments, 256,064 encrypted bytes and five pieces. |
| Original 10. WANT accounting and reservations | Resolved | Sections 1.5–1.6 retain atomic owned reservations, two per link, four per phone and activation-relative head deadlines. |
| Original 11. Refusal state machine | Resolved | Status 2 represents mixed selection/deferral. State `S` now gives authorised trailing frames a count allowance and 120 seconds after STOP, removing the five-second conflict. |
| Original 12. Dedupe and recovery | Resolved | Nearby selection is bounded phone-wide, unexpired suppression is not evicted, and deferred entries remain retryable under the stated best-effort limit. |
| Original 13. Hiding a poster at OFFER | Not resolved | HEAD filtering and the whole-entry STOP cost are now consistent. Same-boot restart timing is improved, but the reboot fallback remains an unapproved exception to the six-hour owner rule; finding 5. |
| Original 14. Media checks after forwarding | Resolved | Section 3 still withholds viewing and forwarding until structural and host checks pass, including the whole-file JPEG walk. This is a functional gate, not a decoder-safety assessment. |
| Original 15. Host contract and lifecycle | Not resolved | Credits, sessions, bounded controls and stale-result handling remain specified; the replacement settings merger still omits a necessary friends action; finding 1. |
| Original 16. Capability and default statements | Resolved | Probe offers, empty feeds, persisted default-on choice, first-tab notice, no auto-off timer and Enhanced-security restoration follow the binding answers. |
| Original 17. Simulation evidence and tests | Resolved | Model replay, comparison and physical-phone checks remain distinct; no emulator result is presented as physical validation. |
| Original 18. Absolute privacy wording | Resolved | Sections 2 and 4.6 retain visible-media/type, timing, continuity, saved-copy, cross-mode and fan-out disclosures without an anonymity claim. |
| v2 1. Writer still blocks unrelated traffic | Resolved | Try-acquire drains leave message workers available while a Flare write is blocked; per-peer Flare writers avoid fixed-pool starvation. |
| v2 2. Own reservation rejected as duplicate | Resolved | Reservation ownership includes link, offer and entry; the matching head consumes its own reservation. Repeated IDs within one offer are covered. |
| v2 3. Serial HEAD deadlines and monopolised slots | Resolved | Two reservations per link and activation-relative deadlines fit serial maximum clips. Inspection holds a slot without holding the next entry's turn. |
| v2 4. Dedupe proof ignores link turnover | Resolved | The phone-wide new-ID quota survives link closure, and a full table refuses admission rather than evicting unexpired suppression. |
| v2 5. Prefix decoder disconnected from vault | Resolved | Stored manifests remain plain `Yam1` throughout preparation, admission, completion and playback. |
| v2 6. Route lost at persistence and receipt replay | Resolved | Route fields cross all named persistence boundaries; reconciliation changes missing live records to deleted/refused instead of dropping them. |
| v2 7. Late pieces recreate deleted data | Resolved | Known deleted/refused flares retain their classification until wire expiry and drop new pieces before the vault; recovery now preserves that record too. This does not claim to classify pieces before any manifest was committed. |
| v2 8. Off-policy drops ordinary pieces; policy disagrees | Resolved | Unknown pieces keep the ordinary early path, and received switch-hidden flares are explicitly shown again on switch-on if unexpired. Ordinary early-store reliability is still limited as described in finding 7. |
| v2 9. Fan-out starvation and accounting | Not resolved | Round-robin jobs, ten-minute holds, no history rows and the new acceptance/attachment shares address the earlier examples. Unknown-piece receipts can still consume the ordinary control reserve; finding 3. |
| v2 10. Shared gate closes an innocent link | Resolved | `sharedOver` drops Flare data without closing a compliant messaging link; the following ordinary-envelope test remains explicit. |
| v2 11. Inspection cancellation and stale results | Resolved | Dispatch stops at two wedges, queued work receives `Paused`, blocked-call copies stay charged, and session/operation checks discard late results. |
| v2 12. Host back-pressure and cancellation | Not resolved | Credits, per-entry cancellation and the corrected STOP allowance are specified. Coalescing still lacks the friends cancellation action in finding 1. |
| v2 13. Unanswered questions treated as decisions | Not resolved | Switch-on restoration now follows the newest answer. The reboot hiding exception is still prescribed while its owner question is unanswered; finding 5. |
| v2 14. WebP encoder newer than minimum SDK | Resolved | The API-30 branch, older `WEBP` path, quality below 100, opaque bitmap and actual-output gate remain explicit. |
| v2 15. Name conversion and tests disagree | Resolved | Unsigned indices, modulo-100 suffix, deterministic vectors and permitted display-name collisions remain consistent. |
| v3 1. Enhanced-security restoration versus Q4 | Resolved | The further owner answer expressly authorises restoration of stored `flare_on`; the policy follows it without rewriting the choice. Finding 1 concerns preserved actions, not that decision. |
| v3 2. Six-hour hiding has early exits | Resolved | The owner approved persistence, 256 entries and oldest-entry eviction. Those original exceptions are settled; the separate reboot-clock exception is finding 5. |
| v3 3. Live tombstones can be evicted | Resolved | Section 4.4 retains records to wire expiry without capacity eviction, including missing-row reconciliation. |
| v3 4. Deletion loses classification for receipts | Resolved | Classification survives ordinary deletion and reconciliation, and is consulted before receipt creation. Cached receipts keep their stored route. |
| v3 5. Friends accounting omits acceptance and replay | Not resolved | Class 1 plus class 2 now share a bounded acceptance allowance and own posts are outside the received list. The route-based replay threshold still misses unknown-piece receipts; finding 3. |
| v3 6. Message queue lost its memory bound | Resolved | Section 1.11 retains per-peer/global frame and byte limits, queue-time in-flight marking, removal on rejection and release-then-recheck. |
| v3 7. Mixed WANT turns deferral into refusal | Resolved | Status 2 leaves clear bits unsettled and retryable under the busy back-off. |
| v3 8. Four credits do not bound chunks before STOP | Resolved | Section 1.6 now consistently permits the whole authorised entry within a count limit and a 120-second grace; it no longer claims five chunks or five seconds. |
| v3 9. Control-lane bound ignores turnover | Not resolved | Handle retirement and latched settings keep the lane bounded, but the proposed flags still fail to preserve every required lifecycle action; finding 1. |
| v3 10. Crash reconciliation cannot find untracked files | Not resolved | Pre-admission intent and `flare.own` identify normal interrupted operations. The new “any other error” cleanup removes the received marker after an admission that may already have committed; finding 2. |
| v3 11. JPEG gate does not enforce its rule | Resolved | Section 3 walks the accepted single-scan baseline form to a final EOI, excluding later forbidden markers, extra scans and trailing bytes. |
| v3 12. Pausing offers does not bound queued inspections | Resolved | Dispatch stops at the wedge limit and queued requests are settled immediately without a third dispatch. |
| v3 13. Friends deletion leaves host plaintext | Resolved | `flare_gone`, per-attachment generations, viewer closure, cache cleanup, retrieval-result disposal and viewer expiry timers remain explicit. Finding 6 concerns restoration of own posts after hiding. |
| v4 1. Switching back on contradicts the owner | Resolved | Sections 1.9, 4.4 and 4.5 now distinguish `off_hidden` from individual hiding/deletion and restore unexpired received flares. Cancelled sends stay cancelled. The removal of own engine records introduces finding 6. |
| v4 2. Early pieces and own posts defeat capacity proof | Resolved | Class 2 has phone-wide/per-contact limits inside the shared 2,048 allowance and reclassifies on manifest arrival. Own posts have no received engine record and are separately charged to the byte share. The 40 early rows are no longer offered as an acceptance bound. Finding 3 is the remaining control-row resource. |
| v4 3. Latest settings erase destructive transitions | Not resolved | Latching is the right replacement, but Enhanced security and Hide me now latch deletion without expressly latching cancellation of pending friends jobs/rows when the final value is active; finding 1. |
| v4 4. Whole-entry STOP allowance has five-second deadline | Resolved | State `S`, the cost explanation and tests now agree on a head/chunk count and 120 seconds after STOP. |
| v4 5. Intent gains deletion rights over ordinary attachment | Resolved | The serial precheck refuses an existing ID before creating an intent; recovery additionally matches chat and manifest hash. `Duplicate` no longer authorises deletion of the old attachment. A different error-after-commit problem is finding 2. |
| v4 6. Reconciliation drops a live record | Resolved | Reconciliation now changes state and retains contact, attachment ID, local expiry and wire expiry, preserving suppression and receipt routing. |
| v4 7. Hidden-list clamp can extend a hide | Not resolved | Same-boot elapsed-time recovery fixes process restarts and the false no-extension claim is withdrawn. Reboot extension/early expiry is disclosed but still awaits owner acceptance; finding 5. |
| v4 8. Friends flares fill ordinary attachment slots | Resolved | Sections 4.3 and 5.3 impose 32/64 phone-wide slots, 4/8 per-chat slots and a quarter-byte share, including own and received files, without evicting ordinary attachments. Admission-error leakage must also be fixed to keep this accounting reliable; finding 2. |

## New findings in v5

### 1. Blocker: the latched Enhanced-security action does not include cancelling friends sends

**Sections:** 1.9; 4.5; 5.2 settings merger; 6.1.20.

The flags give `friends_off` the action “cancel pending sends, give held flares off_hidden”, but set it when Flare is switched off. `delete_friends`, set by Enhanced security or Hide me now, is defined only as deleting held friends flares. Enhanced security expressly leaves the user's `flare_on` unchanged. If Enhanced security goes on and off while the consumer is held up, the final value is active and the flags require deletion of held media, clearing and a new session, but do not require cancelling pending fan-out jobs and their outgoing rows. Applying the final allowed value cannot recover that omitted action. Deleting a held file is not a contract to remove every already-encrypted pending envelope.

Section 4.5 requires cancellation whenever `allowed` is false, but this coalesced sequence never delivers that intermediate value. The assertion that merging is equivalent to sequential application therefore still has a counterexample. The same ambiguity affects Hide me now followed by switch-on.

**Concrete fix:** latch an independent `cancel_friends_sends` action for user-off, Enhanced-on and Hide me now, whether nearby mode was active or not. Apply it to fan-out jobs and every relevant pending row before applying the final value. Keep temporary hiding and deletion as separate actions. Test the merged transitions with friends jobs and encrypted rows already queued, including with nearby messaging off; compare the full endpoint state with sequential application and assert no cancelled send restarts.

### 2. Blocker: an admission error can occur after the attachment row has committed

**Sections:** 4.4 ownership rule and rollback; 5.3; 6.3.4.

The new rule says that `Duplicate` **or any other** `Store::admit` error removes only the intent row and deletes nothing. That assumes an error means no attachment was created. In `endpoint/src/attachments.rs:237–256`, `admit` commits the attachment row and quota counter, then creates and syncs the staging file. File creation or sync can fail after the database commit. Its error return is not an atomic rollback contract.

Following v5 literally in that case removes `flare_items.pending`, leaves the committed received attachment under the real contact's chat, and marks the engine record refused. There is then no Flare marker for the expiry sweep or quota accounting. `Store::recover()` can recreate the missing receiving file; the `flare.own` sweep does not apply to received attachments. This reopens the untracked-file problem through the replacement error handler, rather than through a crash between the normal success steps.

**Concrete fix:** distinguish refusal before admission from failure after a possible commit. Preserve the intent until a fallible lookup proves no owned row remains, or remove the matching newly created row/file through the existing deletion/recovery path before removing the intent. Keep the serial precheck and chat/manifest match so `Duplicate` can never delete somebody else's attachment. Specify how `apply_event` returns this outcome before the snapshot/view is finalised; it currently returns `()` and runs after the view and snapshot have been prepared. Add fault injection for staging-file creation and sync failure after the admission commit, reopen both before and after expiry, and assert no unmarked row, file or quota charge survives.

### 3. Blocker: unclassified pieces still bypass the reserved receipt capacity

**Sections:** 4.2 early-piece receipts; 4.3 accounting; 4.4 acceptance classes; 5.3 `cached_response`; 6.3.7.

Class 2 now fixes acceptance-record accounting, but its receipts remain route 0. The 32-control threshold is described for flare envelopes and the concrete `cached_response` change in 5.3 is expressly for route-1 records. No equivalent threshold is assigned to class 2 at initial acceptance or replay. In `engine.rs::receive_from`, a kind-6 acceptance creates and queues a receipt before the vault decides whether its early-store row fits. The existing path admits control rows up to 64. Thus 64 distinct unknown pieces can fill the control outbox even though their acceptance count is comfortably below 1,024. Ordinary text/attachment reception then hits the existing `control_count() < 64` check. The 40-file-row limit does not prevent this.

Reclassifying an early record as class 1 does not change the route of its already-created receipt under 4.2. Checking only route 1 at replay therefore also misses those records after classification. This is a functional resource-accounting gap, not a criticism of permitting early receipts on the mesh.

**Concrete fix:** charge initial and regenerated receipts for both flare and unclassified-piece acceptances to the 32-control admission threshold, independently of their wire route. Preserve that capacity classification when an early piece later becomes a known flare; state what happens when it becomes ordinary. Keep unacknowledged refusal as back-pressure. Test unknown pieces with manifests withheld, early-store overflow, outstanding receipts and replay before/after reclassification and restart, while an ordinary message still receives its receipt.

### 4. Should fix: the pre-existing piece ownership problem is real, and the proposed check leaves the early path open

**Sections:** opening code observation; 4.4 contact-scoped records; 5.3 piece ownership check; 6.3.3–4.

**The claim about today's vault is correct.** `engine.rs::receive_from` includes the authenticated contact in a piece event. In `vault.rs:1288–1293`, `apply_event` checks only whether `Store::state(id)` exists before calling `write_piece`; it does not compare that contact with the attachment's stored chat. `write_piece` checks the manifest's total and calls `Store::write_range` by ID. The store checks receiving state, bounds and overlapping bytes, but receives no sender argument. Authentication as one contact therefore does not authorise writing another contact's attachment. This is a real pre-existing ownership/availability problem. It does not establish arbitrary plaintext acceptance: published files reject range writes, and completion has separate whole-file checks. No cryptographic weakness is asserted.

The proposed direct-write chat comparison is necessary but incomplete. For an unknown ID, `apply_event` stores `early.<id>.<offset>` containing only total and bytes. `drain_early` later calls `write_piece` without a contact. A piece from one contact can therefore be buffered before another contact's matching manifest arrives, bypassing a check applied only when the attachment already exists. The early-row purge by ID alone also cannot distinguish those contacts. Shared prepared media sent to multiple friends makes deliberate reuse of a known attachment ID relevant; this need not be an accidental random collision.

**Concrete fix:** preserve and verify authenticated chat ownership in both paths. Key early rows by chat, attachment ID and offset, drain/purge only rows for the admitted chat, and make the write helper require and check that chat. Define safe handling of old early rows that have no provenance, without treating them as belonging to whichever manifest arrives first. Add same-contact success and cross-contact rejection tests for both piece-after-manifest and piece-before-manifest, including restart. Track the pre-existing ordinary-attachment fix explicitly within the separately reviewed protected-file work.

### 5. Should fix: disclosure does not approve the new reboot hiding policy

**Sections:** 1.8 hidden-poster time contract; 5.2; 6.1.21; 7 question 2.

Same-boot recovery using boot count and elapsed time resolves the concrete process-restart clock example. The reboot fallback is also described honestly now. However, the owner required hiding for six hours from the hide, surviving restarts; the further answer approved persistence and bounded eviction, not arbitrary shorter or longer hiding after a reboot. Section 7 asks for approval of that exception while section 1.8 says the fallback “stands either way”. The opening and 5.3 still claim no build rule depends on an unanswered question. The fallback itself is such a rule. Describing its limits does not make it binding.

**Concrete fix:** retain the same-boot solution, mark the reboot behaviour as a proposal awaiting the owner's answer, and remove the “stands either way” and unconditional no-open-question claims. Record approval before implementing an exception, or specify a reviewed alternative that meets the existing rule. Keep elapsed-time tests for rollback, forward jumps and reboot, with the accepted policy as their expected result. Do not infer that dropping the hidden list is authorised instead.

### 6. Should fix: removing own engine records leaves own switch-hidden flares without a restoration path

**Sections:** 1.9 switch-on; 4.1 own copy; 4.4 record ownership and `flare_shown`; 5.3; 6.3.6.

V5 deliberately removes own posts from the engine's `flares` list, which correctly closes the received-list capacity proof. Own copies instead live in `flare_items` under `flare.own`, plus an unfinished fan-out job where applicable. But 4.4 hides by persisting `off_hidden` in both the row and engine record, then restores by clearing it on live engine records and returning those IDs as `flare_shown`. An own post has no such engine record, and its job need not still exist. There is no corresponding vault restoration rule for its held copy. The same omission affects applying the hidden mark to own held copies in the first place.

The owner says flares hidden by switching Flare off are shown again if unexpired. Cancelling a send does not authorise permanently hiding an otherwise retained own copy. The new received-only state model must implement that distinction too.

**Concrete fix:** define own-copy visibility and expiry directly in the vault's own rows. Include all eligible own `off_hidden` rows in switch-on restoration, after the expiry sweep and subject to individual hiding/deletion, without reviving fan-out jobs. Keep their count/byte accounting separate from received engine records. Test a completed own post and a cancelled own send across off/on, off/restart/on, expiry and Enhanced security, including an own row whose job has already finished.

### 7. Note: several test promises still contradict the revised contracts

**Sections:** 4.4–4.5; 6.3.5–6; section 3 caption fallback reference.

Test 6.3.6 says a kind 9 received while policy is off creates no `flares` entry. Sections 4.4 and 4.5 require a retained `refused` record; removing it would reopen the late-piece/classification defect. Test 6.3.5 says replay keeps route 1 for class 1, but an early piece can become class 1 while its stored receipt keeps route 0 under the explicit early-receipt exception. Those are different dimensions and need different assertions.

There is also an overstatement in the new acceptance text that an ordinary attachment is never silently lost because an unknown piece can wait for space. Unacknowledged refusal at the new engine limit does preserve retry. An already acknowledged piece dropped at the vault's existing 40-row early limit does not: `apply_event` quietly drops it, and exact replay reaches `cached_response` without replaying the piece event. That is a pre-existing early-store limitation, not fixed by the larger acceptance allowance. Flare can still add pressure to that shared store. Finally, section 3 points to open question 3 for clip captions, but that is now question 1.

**Concrete fix:** expect the refused suppression record in the off-policy test; test immutable receipt route separately from mutable acceptance class; qualify the ordinary early-store reliability claim and test overflow explicitly. If preserving ordinary early-piece capacity is intended as a guarantee, specify its storage/admission reservation before promising it. Correct the caption reference. None of these test edits should discard a record or change an owner decision simply to match the current test wording.

The newest owner answer is correctly applied to received flares, and the revised length arithmetic, STOP allowance, route persistence and attachment shares are substantial fixes. The remaining lifecycle, failure-cleanup, capacity and ownership gaps prevent implementation from following one complete functional contract. The reboot policy still needs the owner's decision, and the separate cryptographic review remains outstanding.

Verdict: not ready

# Flare engine specification v4: outside review

20 December 2026. Read-only source inspection at commit `95ca4ce`. Only this review was written. No application code was changed and no application tests were run. Resolved means resolved in the written functional design, not implemented or tested.

Scope: [specification version 4](../../proposals/flare-engine-spec-v1.md), the [v3 review](2026-12-20-flare-engine-spec-v3-check.md), the [v2 review](2026-12-20-flare-engine-spec-v2-check.md), the [v1 review](2026-12-20-flare-engine-spec-v1-check.md), and the binding owner answers, including the last answer about switching back on, in [the Flare plan](../../proposals/flare-v1.md). Source checks covered `MeshHub.kt`, `LocalMesh.kt`, `FloodGuard.kt`, `SecureModel.kt`, endpoint engine, labelled receive, vault, attachment store and mesh paths, `core/src/attachment.rs`, and `native/android`. Architecture, security, endpoint and release guardrails were consulted.

Cryptography was not assessed beyond lengths and functional contracts. This review makes no assessment of cryptographic constructions, signature security, key security, domain separation, cryptographic ID security or anonymity. The separate cryptographic review required by the specification remains outstanding; this functional review does not replace it.

## Earlier items

All 18 original items, all 15 new v2 items and all 13 new v3 items are accounted for below. References to findings mean the numbered findings in this review.

| Original item | Status | Why |
| --- | --- | --- |
| 1. Forwarding to later links | Resolved | Sections 1.7 and 1.8 retain the fixed snapshot, exclude later and reopened handles, and separate forwarding from viewing. |
| 2. Enhanced security covers both modes | Not resolved | The policy and stored-choice restoration now follow the owner's clarification in both modes. However, section 5.2 can coalesce away an Enhanced-on transition and its clearing actions; finding 3. |
| 3. Friends route isolation | Not resolved | Sections 4.2 and 4.4 preserve classification after ordinary deletion and use it before receipt generation. The restart instruction to drop a live engine record with no row can remove that classification before wire expiry; finding 6. |
| 4. Attachment integration | Resolved | Section 4.1 uses a four-byte outer timestamp followed by an ordinary `Yam1`, stores the plain manifest, and shares one prepared file. The three strict vault decode sites can retain their format. The new ownership problem is finding 5. |
| 5. Friends expiry, storage and restart | Not resolved | Durable admission intent and the own-post chat marker close the original untracked-file gaps. The intent must not acquire ownership of an unrelated existing attachment, and recovery must preserve suppression; findings 5 and 6. |
| 6. Per-friend upload discrepancy | Resolved | Binding Q1 accepts per-friend uploads and one friends flare a minute. Section 4.3 keeps overhead and actual upload measurements separate from piece-byte estimates. |
| 7. Writer executor and message priority | Resolved | Section 1.11 retains non-blocking per-peer tokens, separate Flare writers, message-first draining and watchdogs. Its queues are now bounded too. This is a proposed scheduler contract, not measured latency. |
| 8. Admission before queued work, including while off | Resolved | Section 1.10 checks type and length before payload allocation, separates gates and streams discarded payloads. Shared exhaustion preserves the ordinary messaging link. |
| 9. Two media maxima | Resolved | Section 1.2 consistently distinguishes 256,000 media bytes from encrypted attachment, typed-frame and wire-record lengths. Segment and piece arithmetic matches the core constants. |
| 10. WANT accounting and reservations | Resolved | Atomic owned reservations, two slots per link, four per phone and activation-relative head deadlines remain explicit in sections 1.5 and 1.6. |
| 11. Refusal state machine | Not resolved | Status 2 resolves mixed selection and deferral. However, the replacement whole-entry trailing-frame promise conflicts with the five-second strike rule; finding 4. |
| 12. Dedupe and recovery | Resolved | Section 1.8 retains phone-wide admission, no eviction of unexpired entries and best-effort recovery. Status 2 now represents mixed deferral without permanently declining it. This row concerns nearby dedupe, not friends acceptance capacity. |
| 13. Hiding a poster at OFFER | Not resolved | Filtering is correctly at HEAD; persistence and the owner-approved 256-entry eviction are now specified. The no-strike cost promise and clock claim still need findings 4 and 7. |
| 14. Media checks after forwarding | Resolved | Section 3 continues to withhold viewing and forwarding until structural and host checks pass, and now walks the whole accepted JPEG form. |
| 15. Host contract and lifecycle | Not resolved | Credits, stale-result tags, inspection limits and bounded link records are substantially improved. Settings coalescing still loses required lifecycle actions; finding 3. |
| 16. Capability and default statements | Resolved | The probe, empty-feed behaviour, default-on persistence, first-tab notice and lack of an auto-off timer remain clear. Enhanced security now explicitly overrides rather than rewrites the stored choice. |
| 17. Simulation evidence and test promises | Resolved | Trace replay, model comparison and real-phone checks remain distinct. No emulator result is described as physical radio, battery or production evidence. |
| 18. Absolute privacy wording | Resolved | Sections 2 and 4.6 retain the disclosures about public media, visible types, timing, continuity, retained copies, cross-mode recognition and unmeasured fan-out patterns. No anonymity proof is claimed. |

| New v2 item | Status | Why |
| --- | --- | --- |
| 1. Writer still blocks unrelated traffic | Resolved | Try-acquire drains and per-peer Flare writers retain the specific remedy for stalled A/B writes blocking healthy C. |
| 2. Own reservation rejected as duplicate | Resolved | Sections 1.5 and 1.6 identify reservation ownership by link, offer and entry, including repeated IDs within an offer. |
| 3. Serial HEAD deadlines and monopolised slots | Resolved | Two reservations per link and activation-relative deadlines fit serial transfer of maximum clips. Inspection holds a slot without retaining the next entry's turn. |
| 4. Dedupe proof ignores link turnover | Resolved | Section 1.8 limits selections phone-wide independently of link turnover, refuses when full and never evicts unexpired suppression entries. |
| 5. Prefix decoder disconnected from vault | Resolved | The timestamp stays outside the stored plain `Yam1`; preparation, admission, completion and playback use the existing manifest format. |
| 6. Route lost at persistence and receipt replay | Not resolved | `Pending`, `Accepted` and `NewOutbox` now carry the route across persistence and receipt replay, including ordinary deletion. Recovery can still discard the Flare classification; finding 6. |
| 7. Late pieces recreate deleted data | Not resolved | Retaining engine records to wire expiry fixes normal hide, refusal and deletion. Recovery must retain those records too; finding 6. |
| 8. Off-policy drops ordinary pieces; policy disagrees | Not resolved | Ordinary unknown pieces retain their early-store path. The policy now incorrectly keeps received friends flares hidden after switch-on, contrary to the latest owner answer; finding 1. |
| 9. Fan-out starvation and accounting | Not resolved | Shared round-robin scheduling, ten-minute holds and a two-hour cut-off address scheduling. Early-piece acceptance and own-record accounting still defeat the stated capacity proof; finding 2. |
| 10. Shared gate closes an innocent link | Resolved | `sharedOver` drops Flare data without closing the compliant link, with an ordinary-envelope test afterwards, including while Flare is off. |
| 11. Inspection cancellation and stale results | Resolved | Section 3 now stops dispatch at two wedges, settles queued work as paused and counts media still owned by blocked calls. Session and operation checks prevent stale success from restoring media. |
| 12. Host back-pressure and cancellation | Not resolved | Frame credits and cancellation are explicit, and the link-record bound now handles churn. Settings transitions can still disappear, and authorised trailing chunks can still cause strikes; findings 3 and 4. |
| 13. Unanswered owner questions treated as decisions | Not resolved | Enhanced restoration, hidden-list persistence/overflow and the heap cap now have owner answers. The last switch-back-on answer is contradicted throughout v4; finding 1. |
| 14. WebP encoder newer than minimum SDK | Resolved | The API-30 branch, older `WEBP` path, quality below 100, opaque bitmap, actual-output gate and API 26/29/30+ tests remain explicit. |
| 15. Name conversion and tests disagree | Resolved | Unsigned byte indices, modulo-100 suffix, deterministic vectors and permitted display-label collisions remain consistent. This is only a display contract check. |

| New v3 item | Status | Why |
| --- | --- | --- |
| 1. Enhanced-security restoration vs Q4 | Resolved | The further owner answer expressly authorises restoration of stored `flare_on`. Sections 1.9, 4.5, 5.2 and the policy tests use that rule without rewriting it. Finding 3 concerns delivery of transitions, not the owner's restoration choice. |
| 2. Six-hour hiding has early exits | Resolved | The owner expressly approves persistence across restarts, 256 stored keys/times and oldest-entry eviction. Those replace the unapproved restart and overflow exceptions. The separate clock defect is finding 7. |
| 3. Live tombstones can be evicted | Not resolved | Section 4.4 removes capacity eviction and retains records to wire expiry, covering the five-minute local/wire gap. Its reconciliation wording still permits dropping a live record before then; finding 6. |
| 4. Deletion loses classification for receipts | Not resolved | Ordinary deletion now keeps the record and classifies pieces before making receipts, including replay. The same invariant must survive the missing-row recovery case; finding 6. |
| 5. Friends accounting omits acceptance and replay | Not resolved | Initial and regenerated known-Flare receipts now have the 32-control threshold and jobs share a scheduler. Route-0 early pieces bypass the acceptance reservation, and own flare records have no manifest acceptance to support the list bound; finding 2. |
| 6. Message queue lost its memory bound | Resolved | Section 1.11 supplies per-peer and global frame/byte bounds, marks keys at queueing, removes rejected work and specifies release-then-recheck for both token owners. |
| 7. Mixed WANT turns deferral into refusal | Resolved | Status 2 leaves clear bits unsettled and retryable under the busy limits. Sections 1.5, 1.6, 1.8 and test 6.1.7 now agree. |
| 8. Four credits do not bound chunks before STOP | Not resolved | Withdrawing the five-chunk promise is correct. The replacement says an entire wanted entry is discarded without strikes, but the state table still strikes after five seconds; finding 4. |
| 9. Control-lane bound ignores turnover | Not resolved | Dropping unseen closed handles and retiring finished records addresses the handle-count problem. Keeping only the latest `Settings` loses required destructive transitions; finding 3. |
| 10. Crash reconciliation cannot find untracked files | Not resolved | The pre-admission intent and `flare.own` marker identify otherwise untracked received and prepared files. The replacement intent needs an ownership condition before it may delete anything; finding 5. |
| 11. JPEG gate does not enforce its rule | Resolved | Section 3 narrows acceptance to baseline single-scan JPEG and scans through entropy data to a final EOI, rejecting subsequent forbidden markers, additional scans and trailing bytes. Tests cover these positions. This does not validate platform decoder safety. |
| 12. Pausing offers does not bound queued inspections | Resolved | At two wedges dispatch stops, queued inspections and own posts receive `Paused`, thumbnails use placeholders, reservations are released and blocked-call copies remain charged until return. |
| 13. Friends deletion leaves host plaintext | Resolved | `flare_gone`, per-attachment generations, view closure, cache cleanup, stale-retrieval disposal and a viewer expiry timer replace the unspecified refresh. Sections 4.4 and 5.3 expressly include host handling before completion is shown. |

## New findings in v4

### 1. Blocker: switching back on contradicts the final owner answer

**Sections:** opening owner-answer table; 1.9 policy table; 4.4 hidden flag; 4.5 held friends flares; 6.3.6.

The final binding answer in the plan says received friends flares hidden by switching Flare off are shown again when it is switched back on, provided they have not expired. V4 instead calls permanent hiding an interpretation of the owner's earlier wording and repeats it in the policy, restart rule and test. The subsequent explicit answer removes that ambiguity. Files retained to expiry already allow the requested restoration; there is no need to restore cancelled sends or anything deleted by Enhanced security or Hide me now.

**Concrete fix:** distinguish hiding caused by switch-off from an individual hide, deletion or refusal. On switch-on, show unexpired switch-hidden received flares again when the policy permits viewing; keep cancelled fan-out jobs cancelled. Persist that distinction and test off/on, off/restart/on, expiry while off, individual hiding and Enhanced security. Correct every summary and test that currently requires permanent hiding.

### 2. Blocker: the new acceptance reservation still excludes early pieces, and its list proof excludes own posts

**Sections:** 4.2 early-piece exception; 4.3 accounting; 4.4 reserved space; 5.3; 6.3.7.

The new limit counts route-1 `texts` records. A Flare piece arriving before its manifest is explicitly route 0 and follows ordinary acceptance. In `engine.rs::receive_from`, every new accepted kind-6 envelope creates an `Accepted` record in `texts`; `prune` retains it to envelope expiry. The vault's 40-row `early.*` limit bounds file-piece rows, not those engine acceptance records: `apply_event` can discard a piece after the engine has already accepted and acknowledged it. For example, delayed manifests from 820 maximum clips give 4,100 early piece envelopes within a day, while the route-1 counter can remain zero. Several friends can produce this within their posting limits. Ordinary reception can still run out of `texts`, despite the promised 2,048 reserved entries. No reclassification or separate unknown-piece allowance is specified.

There is a second hole in the same proof. Fan-out jobs are saved with their own flare record, and the poster's own copy lives for 24 hours. Own posts have no incoming manifest acceptance record. Thus the assertion that every `flares` record has a matching acceptance record and the list cannot exceed 2,048 does not cover own posts. One per minute allows up to 1,440 own posts in that period, alongside incoming records.

**Concrete fix:** separate capacity classification from receipt route. Specify bounded acceptance accounting for unknown kind-6 pieces before any manifest, retaining enough attachment/contact information to account for them when classification becomes known. Define the capacity policy when that unknown allowance fills, including ordinary attachment behaviour; do not drop acknowledged dedupe records or imply that a 40-file-row cap solves it. Give own records an explicit separately bounded allowance or charge them to the same record budget at preparation. Test a day's piece-before-manifest workload, early-store overflow, late and refused manifests, receipt replay, and simultaneous own/incoming record pressure while preserving the promised ordinary capacity.

### 3. Blocker: keeping only the latest settings value can erase an off/on or Enhanced-security transition

**Sections:** 1.9; 3 sessions; 5.2 control lane and ordering; 6.1.20.

The revised link coalescing addresses churn, but `Settings` retains only its latest value. Hold the Flare thread, switch Enhanced security on and then off, and release it. The lane can now contain only the final allowed settings. The engine never sees the on transition, so it need not clear media, discard the key, invalidate operations or advance the session. A Flare off/on sequence has the same problem. Sequence numbers on surviving frames cannot recover a settings transition that was overwritten. This also defeats the stated rule that an off transition clears earlier queued frames. The existing `SecureModel` singleton and serial native operation path do not supply an alternative Flare transition log.

**Concrete fix:** coalesce final switch values separately from latched required actions. Preserve that a stop, reset or clear occurred, its ordering boundary and the session invalidation it requires, and apply those actions before any subsequent activation or frame. Do not let the latest active value erase them. Test off/on, nearby off/on and Enhanced on/off while the consumer is held up, with media, queued frames and pending inspection results already present; assert clearing, key/session replacement and stale-result rejection as well as the bounded lane size.

### 4. Should fix: the whole-entry STOP allowance still has a five-second strike deadline

**Sections:** 1.6 state `S` and hidden-poster cost; 1.7 pacing; 6.1.6 and 6.1.13.

V4 correctly accepts that STOP may arrive after an entire wanted entry has been written, and says those frames are discarded in `S` without a strike. The state table still strikes for a trailing frame more than five seconds after the stop. At the specification's assumed paced 40 KB/s, a maximum entry takes about nine seconds. If the return STOP is delayed, an honest sender can therefore produce several authorised chunks beyond the five-second boundary and close an ordinary messaging link on three strikes. The new whole-entry promise and the retained table cannot both be implemented.

**Concrete fix:** give authorised trailing chunks a count and time allowance consistent with the original transfer deadline, rather than the unsupported five-second completion assumption. For example, retain the remaining authorised chunk allowance until the existing whole-transfer deadline, with no strike for those chunks and strikes for excess or unrelated traffic. Make the table, cost statement and tests agree. Test delayed STOP on a paced maximum clip with chunks arriving on both sides of five seconds.

### 5. Blocker: an intent row can acquire deletion rights over an existing ordinary attachment

**Sections:** 4.4 received intent, rollback and reconciliation; 5.3 vault changes; 6.3.4.

`attachments.rs::Store::admit` checks the global attachment ID first and returns `Duplicate` if that ID already exists, regardless of chat. V4 now commits a `flare_items.pending` row before calling it, without first checking ownership of an existing attachment. Its recovery rule then calls `Store::delete` for every pending row; rollback also removes pending rows and files created by the step without defining how ownership is established.

A valid kind-9 manifest can name the ID of an ordinary attachment already held by this phone. This does not require an accidental random collision: a contact can reuse an ID it already knows. Admission rejects the duplicate, but a crash after the pending commit leaves recovery instructed to delete the existing ordinary file and release its quota. The recovery marker has become authority to delete data that Flare never created.

**Concrete fix:** under the vault's serial admission boundary, check existing attachment ownership before inserting a new Flare intent. A collision with a non-Flare attachment, another contact's attachment or incompatible metadata must leave that attachment and all its rows untouched. Only a verified matching Flare intent may resume or clean up its own admission. Specify failure handling for `Duplicate` and other admission errors. Test an ordinary published and receiving attachment with a reused ID, including a crash after the proposed intent boundary and a snapshot failure; neither may be altered or deleted.

### 6. Should fix: reconciliation must change a missing live flare to refused, not drop its record

**Sections:** 4.2 receipt classification; 4.4 crash reconciliation and Flare records; 6.3.4 and 6.3.5.

The reconciliation paragraph says to drop any engine record claiming a live flare with no row, followed by the parenthesis that the flare is treated as refused. Those are different operations. Later rules require a refused record to remain until wire expiry. If the record is dropped, a previously unseen piece no longer has its Flare classification at `receive_from`; it can generate a route-0 receipt and reach the vault's ordinary early-piece store. Existing per-envelope `texts` dedupe does not classify a new piece or a fresh manifest envelope for the same attachment. Recovery therefore needs the same retained-record invariant as ordinary deletion.

**Concrete fix:** state explicitly that reconciliation changes the existing record to `refused` or `deleted`, retaining attachment ownership, local expiry and wire expiry. It must cancel live work and remove owned media without removing the classification before wire expiry. Test recovery before expiry with a missing row, then a previously unseen piece, a fresh manifest envelope, duplicate receipt regeneration and another restart. The current reopen-after-expiry tests cannot expose this gap.

### 7. Should fix: the hidden-list clock clamp does not prevent extending a hide

**Sections:** 1.8 hidden-poster clock rule; 5.2 time contract; 6.1.21.

Suppose a poster is hidden at 12:00 until 18:00. At real 14:00 the wall clock is moved back to 10:00 and the app restarts. Clamping the stored end to `now + 6 hours` changes it to 16:00 on that clock, which is real 20:00: eight hours after the original hide. Repeated rollback and restart can extend it again. The statement that the clamp prevents extension is false. Section 5.2 also says wall time is used only for posted/captured times and all retention uses monotonic time, while the new persisted hidden list uses wall time for retention. Forward clock changes ending a hide early are disclosed, but the full-six-hour owner rule and the clock limitation still need a consistent contract.

**Concrete fix:** use monotonic deadlines for live-process hiding and specify a restart policy using permitted stored times, with explicit handling of reboot and wall-clock changes. If exact elapsed-time retention cannot be maintained across those cases, record the required owner-approved fallback rather than claiming the clamp provides it. Update the time contract and test the concrete rollback/restart sequence, repeated rollback and forward jumps. Check actual elapsed hiding time, not merely whether the saved timestamp is at most six hours beyond the current wall clock.

### 8. Should fix: friends flares can still occupy every ordinary attachment admission slot

**Sections:** 4.3 capacity isolation; 4.4 incoming caps; 5.3 unchanged attachment store.

The proposed eight-per-friend and 64-phone Flare caps equal the existing store's incomplete-attachment limits: `Store::admit` refuses at eight non-published rows per chat or 64 phone-wide. It also charges Flare files against the same byte limit. Sixty-four incomplete friends flares can therefore stop an ordinary incoming or outgoing attachment from being admitted; eight from one friend can block that chat sooner. No reserved attachment slots or bytes appear in the new accounting table. The data/control/acceptance reservations do not protect this separate resource, and leaving `attachments.rs` unchanged does not create that protection.

**Concrete fix:** specify Flare admission reservations for incomplete attachment slots and storage bytes, implemented at the vault boundary if the store is to remain unchanged. Keep room for ordinary attachments or obtain an explicit change to the claimed capacity policy. Include received and prepared own flares. Test ordinary preparation and receipt while the Flare allowance is full, and the reverse pressure case, without deleting ordinary files to admit a flare.

The binding Enhanced-security restoration, 256-entry hidden-list eviction and quarter-heap holding cap are now recorded correctly as owner decisions. Friends switch-on restoration is not. The remaining clip-caption question does not supply permission to change Q9. None of these functional checks supplies the outstanding cryptographic review or physical-phone evidence.

Verdict: not ready

# Flare engine specification v3: outside review

20 December 2026. Read-only inspection at commit `3d1e1a8`. Only this review was written. No application code was changed and no application tests were run.

Scope: [engine specification version 3](../../proposals/flare-engine-spec-v1.md), the [v2 review](2026-12-20-flare-engine-spec-v2-check.md), the [v1 review](2026-12-20-flare-engine-spec-v1-check.md), and the binding final owner answers in [the Flare plan](../../proposals/flare-v1.md). The cited `MeshHub.kt`, `LocalMesh.kt`, `FloodGuard.kt`, `SecureModel.kt`, endpoint engine, vault, attachment and mesh paths, `core/src/attachment.rs`, Android native adapter and `android/app/build.gradle.kts` were inspected. Architecture, security, audit and endpoint guardrails were consulted. Resolved means resolved in the written functional design, not implemented or tested.

Cryptography was not assessed beyond lengths and functional contracts. This review makes no assessment of cryptographic constructions, signature security, key security, domain separation, cryptographic ID security or anonymity. The separate cryptographic review required by the specification remains outstanding; a functional verdict would not replace it.

## Earlier items

The first table retains all 18 original items, including those already resolved in v2, to check for regressions. The second accounts for every new v2 finding.

| Original item | Status | Why |
| --- | --- | --- |
| 1. Forwarding to later links | Resolved | Sections 1.7 and 1.8 retain the fixed snapshot, exclude later and reopened handles, and separate viewing from forwarding. |
| 2. Enhanced security covers both modes | Not resolved | Both modes and ordinary early attachment pieces are now handled explicitly. The restoration of `flare_on` after Enhanced security still needs reconciliation with binding Q4; see finding 1. |
| 3. Friends route isolation | Not resolved | Section 4.2 carries route metadata through persistence and cached receipts. A newly arriving piece after deletion loses its Flare classification and produces a mesh-eligible receipt outside the stated exception; see finding 4. |
| 4. Attachment integration | Resolved | Section 4.1 now uses existing manifest kinds 1 and 3 behind a four-byte outer prefix. The vault receives a plain `Yam1`; its three strict decode sites can keep working. A single prepared object supports fan-out. Crash ownership of that object remains a separate problem in finding 10. |
| 5. Friends expiry, storage and restart | Not resolved | Explicit envelope expiry, deletion results, `flare_items` and reconciliation are improvements. Unexpired tombstone eviction and files created before their tracking transaction still defeat the deletion contract; see findings 3 and 10. Host copies also need the rule in finding 13. |
| 6. Per-friend upload discrepancy | Resolved | Final owner Q1 expressly accepts uploading once per friend and one friends flare a minute. The estimates distinguish piece bytes from overhead and measurement. This does not resolve the separate scheduler defects. |
| 7. Writer executor and message priority | Resolved | Section 1.11 replaces lock waiting with a per-peer token and non-blocking message drains, and provides a separate writer for each live peer. It addresses the specific A/B stall blocking healthy C. The newly unbounded message queue is finding 6. |
| 8. Admission before queued work, including while off | Resolved | Section 1.10 reads type and checks length before allocation, separates budgets and streams discarded payloads while inactive. Shared exhaustion preserves the messaging link. |
| 9. Two media maxima | Resolved | The media ceiling remains 256,000 bytes, distinguished from encrypted attachment size, typed frames and wire records. Segment and piece arithmetic agrees with the core constants. |
| 10. WANT accounting and reservations | Resolved | Sections 1.5 and 1.6 create owned reservations atomically, accept their matching heads, cap each link at two slots and start deadlines on activation. Partial-answer semantics introduce finding 7. |
| 11. Incomplete refusal state machine | Not resolved | Clock rows, unknown status and unsolicited frames are now covered. However, section 1.5's deferred outcome cannot be represented alongside a selected entry without becoming a permanent decline; see finding 7. |
| 12. Dedupe and recovery | Not resolved | Phone-wide selection admission survives turnover, and unexpired suppression entries are no longer evicted. Recovery still fails in the mixed selected/deferred case, rather than merely having the stated best-effort retry limit; see finding 7. |
| 13. Hiding a poster at OFFER | Not resolved | Filtering correctly occurs at HEAD. Six-hour hiding still ends early on restart or list eviction, and the five-chunk replacement promise is unsupported; see findings 2 and 8. |
| 14. Media checks after forwarding | Resolved | Completed media is held back until structural and host checks pass, with deletion on later rejection. The new JPEG fallback has a separate incomplete metadata check; see finding 11. |
| 15. Host contract and lifecycle | Not resolved | Credits, frame IDs, cancellation, clocks and stale-result identifiers are present. The claimed reliable control-lane bound does not survive link turnover; see finding 9. Inspection dispatch also needs finding 12. |
| 16. Capability and default-state contradictions | Not resolved | Probe offers, empty feeds, default-on persistence, first-tab notice and removal of the four-hour timer are clear. The Enhanced-security restoration rule remains an interpretation of Q4; see finding 1. |
| 17. Simulation evidence and test promises | Resolved | Recorded-trace replay, model comparison and physical trials remain distinct. The specification does not treat emulator work as radio, battery or production evidence. |
| 18. Absolute privacy wording | Resolved | Section 2 retains the disclosures about public media, visible types, timing, continuity and cross-mode recognition. Section 4.6 admits the unmeasured fan-out pattern. No anonymity proof is claimed. |

| New v2 item | Status | Why |
| --- | --- | --- |
| 1. Writer still blocks unrelated traffic | Resolved | Try-acquire drains do not occupy the shared message workers while Flare owns a peer's token. A separate per-peer writer avoids fixed-pool starvation. Finding 6 concerns a different capacity regression. |
| 2. Own reservation rejected as duplicate | Resolved | Sections 1.5 and 1.6 identify the reservation by link, offer and entry, distinguish its owner, and cover repeated IDs within one offer. |
| 3. Serial HEAD deadlines and monopolised slots | Resolved | Two reservations per link and activation-relative deadlines address both examples. Inspection holds a slot while allowing the next entry its turn. |
| 4. Dedupe proof ignores link turnover | Resolved | Section 1.8 uses a phone-wide selection quota that is not returned on closure and refuses new IDs when full. The critical no-eviction rule no longer relies on concurrent-link count. |
| 5. Prefix decoder disconnected from vault | Resolved | The four-byte timestamp precedes an ordinary manifest; stored bytes exclude it. Preparation, admission, completion and playback no longer require new manifest kinds or a changed strict decoder. |
| 6. Route lost at persistence and receipt replay | Not resolved | The named fields and vault hydration boundaries are now specified, and the early-piece exception matches its test. Classification after a known flare is deleted is still missing; see finding 4. |
| 7. Late pieces recreate deleted data | Not resolved | Envelope expiry addresses arrivals after the wire expiry. Before then, evicting a live tombstone permits recreation; see finding 3. The crash gap is finding 10. |
| 8. Off-policy drops ordinary pieces; policy disagrees | Not resolved | Unknown pieces now follow the ordinary early store, which fixes that regression. The single table still introduces an unconfirmed Q4 interpretation; see finding 1. |
| 9. Fan-out starvation and accounting | Not resolved | Ten-minute waves, no history rows, data/control allowances and the 64-contact test boundary are useful fixes. Retained `texts` and regenerated receipts still lack isolation, and the waiting-time claim ignores four concurrent jobs; see finding 5. |
| 10. Shared gate closes an innocent link | Resolved | `sharedOver` discards Flare data without closing C, and section 6.2 tests an ordinary envelope afterwards, including with Flare off. Peer-specific excess still closes that peer. |
| 11. Inspection cancellation and stale results | Not resolved | Session/operation tags and timeout rejection prevent stale success from resurrecting media. Pausing selection does not itself stop already queued inspections from exceeding the wedge limit; see finding 12. |
| 12. Host back-pressure and cancellation | Not resolved | Credits, identified completion, per-entry cancellation and typed clocks address most of it. Control-event delivery and the promised in-flight bound remain unsound; see findings 8 and 9. |
| 13. Unanswered owner questions treated as decisions | Not resolved | The twelve answers are now recorded, including the changed upload rule. Q5's exceptions remain unapproved and Q4 needs reconciliation; see findings 1 and 2. The three new questions cannot all be described as having no effect on build rules. |
| 14. WebP encoder newer than minimum SDK | Resolved | Section 3 branches at API 30, uses `WEBP` below it, avoids quality 100, requires an opaque bitmap and checks the actual output. The API 26/29/30+ tests fit `minSdk = 26`. JPEG's new gate is finding 11. |
| 15. Name conversion and tests disagree | Resolved | Sections 1.1 and 6.1 specify unsigned single-byte indices, the modulo-100 suffix and deterministic functional vectors. They explicitly allow display-label collisions. This is a display contract assessment only. |

## New findings in v3

These include problems in replacement mechanisms and earlier issues that the revised rules do not fully close.

### 1. Blocker: the Enhanced-security table needs to follow or explicitly clarify Q4

**Sections:** changes table Q4; 1.9; 4.5; 6.1.15.

The binding answer says, "Turning on Enhanced security turns it off", followed by persistence of the user's on/off choice until changed. Section 1.9 instead explicitly leaves `flare_on` true when Enhanced security is enabled and automatically reactivates both modes when it is disabled. Its own opening Q4 summary does not disclose that interpretation. Thus an on -> Enhanced on -> Enhanced off sequence resumes posting eligibility and nearby reception without a new Flare choice. Q2 establishes which modes stop; it does not expressly authorise automatic restoration.

**Concrete fix:** apply Q4 as a stored off transition when Enhanced security is enabled, requiring an explicit Flare switch-on afterwards, or obtain and record owner clarification expressly approving restoration of the previous choice. Make the changes table, policy table, startup sequence and both-order tests use that one rule. This review does not supply the missing owner interpretation.

### 2. Blocker: six-hour hiding still has unapproved early exits

**Sections:** 1.1; 1.8; 1.9; 7 question 2; 6.1.13.

Final owner Q5 says hiding lasts six hours from the hiding. V3 ends it on process restart and replaces the oldest hidden key on a 65th hide, even if that key remains within its six hours. A receiver restart does not rotate the poster's key. Keeping the list across an ordinary off/on transition is a genuine improvement, but does not settle these two cases. Question 2 asks permission for the restart exception while the normative design already depends on it. Q3 expressly permits clearing everything on Hide me now; it does not grant arbitrary capacity eviction.

**Concrete fix:** obtain an owner decision reconciling the memory-only stranger-state rule with six-hour hiding across restart, and define a bounded overflow policy that preserves existing hides or has explicit owner approval. Until then mark the dependent behaviour and tests as unresolved. Test restart and the 65th hide against a still-live poster key, separately from the explicit clear-everything actions.

### 3. Blocker: live tombstones can be evicted, reopening deleted flares

**Sections:** 4.4; 4.5; 5.3; 6.3.5.

Section 4.4 removes the earliest-expiring tombstone at 1,024 rows, even before that expiry. Refused manifests create tombstones too, so the 64-held-flare cap does not bound their creation. Enough distinct, acknowledged refusals can evict a still-needed record. A previously unseen piece of that deleted flare then passes the still-live envelope check and reaches `Vault::apply_event`'s `early.<id>.<offset>` storage. A fresh manifest envelope for the same attachment can also escape ID suppression. `texts` only recognises the particular envelope already accepted, not every future piece or manifest for its attachment.

The local expiry clamp also needs care: a poster up to five minutes ahead can have a wire expiry later than local `E`. Suppression must cover that remaining wire window after local deletion. Tombstones and routing records must use the appropriate wire deadline, not disappear at the earlier local deadline.

**Concrete fix:** never evict unexpired suppression records to admit new Flare work. Specify admission that reserves their space, including refused manifests, or a bounded fail-closed Flare policy when full. Retain classification and rejection through the latest permitted envelope deadline. Test the 1,025th refusal, a new piece and a new manifest after eviction pressure, and the five-minute local/wire expiry gap. Keep ordinary attachments working at saturation.

### 4. Blocker: deletion removes the classification needed for internet-only receipts

**Sections:** 4.2; 4.4; 4.5; 6.3.1.

Receipt routing recognises kind-6 pieces only through the engine's `flares` list. Deletion removes that entry, while tombstones live in vault `meta`. Consider a manifest accepted, then hidden before expiry, followed by a previously unseen piece. At `engine.rs::receive_from`, the engine no longer recognises its attachment as a flare and makes a route-0 receipt. The vault's later tombstone check can discard the piece but cannot undo the receipt already generated in the staged engine result. `cached_response` then preserves route 0. This piece arrived after its manifest, so it is outside the sole permitted early-piece exception.

**Concrete fix:** preserve a bounded Flare classification through the wire expiry after rejection or deletion, and consult it before receipt creation and cached-response routing. Define how vault suppression is made available at that engine boundary. Test hide, Enhanced security, refusal and cap eviction, each followed by a previously unseen piece, duplicate receipt regeneration and restart; those receipts must remain internet-only.

### 5. Blocker: friends capacity accounting omits retained acceptance and replay costs

**Sections:** 4.1; 4.3; 4.4; 5.3; 6.3.7.

Removing `StoredMessage` rows does not isolate ordinary messaging. `State::check` caps `texts` at 4,096, and `receive_from` requires space there for kind-6 pieces as well as manifests. Their acceptance records survive until envelope expiry, independently of whether the media is hidden or cap-evicted. At six envelopes per maximum clip, 683 clips require 4,098 records; even one friend posting once a minute reaches that within 24 hours. Ordinary incoming messages then cannot be accepted. The instantaneous 32-control-row rule does not bound this cumulative use.

Nor is that rule carried through receipt replay: current `cached_response` uses the general 64-control-row ceiling. V3 adds its route but does not add Flare accounting, allowing regenerated Flare receipts to consume the room described as reserved for ordinary receipts.

The fan-out timing claim also assumes one job. Four unfinished jobs share 224 rows, yet there is no scheduling order between jobs or bounded wait for a job whose first wave never gets room. One additional ten-minute wave is not a bound for all four.

**Concrete fix:** specify separate or reserved capacity for acceptance records and receipt regeneration, without deleting unexpired duplicate suppression. Include early pieces whose class becomes known later. Apply Flare control limits on initial and regenerated receipts. Define fair scheduling across all four jobs and state a bound that includes competing jobs and ordinary traffic, or explicitly describe delivery as best effort. Test a full-day workload, hidden/cap-evicted media, duplicate receipt bursts and four jobs with their first recipients offline; ordinary messages must retain the promised capacity.

### 6. Should fix: the new message queue removes the existing memory bound

**Sections:** 1.11 rules 2 and 3; 5.2; 6.2.5.

Current `MeshHub.Peer.send` submits work directly to the two-worker executor with a 128-task bounded queue, dropping a rejected task for outbox retry. V3 first stores every message in an unbounded per-peer `ConcurrentLinkedQueue`, then submits a drain. While a Flare write owns the token, drain tasks return immediately and further calls can keep retaining frames. Executor rejection no longer removes the already queued message, so retaining the old rejection behaviour does not preserve the old memory bound. Repeated retries can retain additional copies before the drain performs the current in-flight-key check.

**Concrete fix:** bound message queues by frames and bytes across peers, define when the in-flight duplicate check applies, and return or drop refused work without retaining it for another drain. Keep outbox retry as the recovery path. Specify the release-then-recheck hand-off for both message and Flare token owners. Test repeated sends and rejected drain submissions during a blocked Flare write, as well as healthy C's latency and no lost wake-up.

### 7. Should fix: a mixed WANT answer turns deferral into permanent refusal

**Sections:** 1.5; 1.6; 1.8; 6.1.7 and 6.1.10.

The receiver distinguishes declined and deferred entries, but status 0 carries only selected bits. If entry X is selected and entry Y is reserved on another link, the reply must be status 0 with X set and Y clear. The sender then marks Y declined and never offers it again on that link. The same happens when only one slot remains. Section 1.8 instead says a competing offer is answered busy and can recover after the first transfer fails. That is true only when the whole offer selects nothing.

**Concrete fix:** define a representable retry rule for partial selections, such as treating clear bits of a partially selected offer as retryable within the existing retry limits, or review an explicit per-entry outcome encoding. Make the state table and recovery claim match. Test X selected while Y is reserved elsewhere, then failure of Y's owner and a retry on the original offering link.

### 8. Should fix: four send credits do not bound total chunks received before STOP

**Sections:** 1.6 hidden-poster cost; 1.11; 5.2; 6.1.13.

The queue bounds outstanding frames at one instant. Each completed write returns a credit, permitting another chunk while the receiver has not yet processed the head or while STOP is travelling back. A receiver's own 64-frame callback queue can already contain a maximum flare's head and all 16 chunks before the engine handles that head. Therefore an honest sender can write more than five chunks before seeing STOP. The separate frame limit and five-second trailing grace do not establish the advertised cumulative limit.

**Concrete fix:** replace the five-chunk promise and assertion with the actual bounded cost of up to the whole wanted entry under the current protocol, distinguishing bytes already received, queued locally and written after cancellation. If five chunks is required, specify and review an acknowledgement or flow-control exchange that bounds receiver progress. Test delayed head processing and delayed STOP with credits repeatedly returned.

### 9. Should fix: the reliable control-lane bound repeats the link-turnover mistake

**Sections:** 1.10; 5.2 control lane; 6.2.12.

The claimed `12 x 7 = 84` bound counts concurrently live links. `MeshHub` returns an attachment slot when its reader exits, so replacement links can open while the Flare thread has not consumed earlier `LinkUp`, `LinkDown`, completion and overload inputs. Handles are never reused, so those events cannot simply overwrite a replacement handle's state. There can be more than two pending lifecycle events per currently live slot. A settings update can also overtake queued frames, making ordering important. The specification says the lane cannot overflow but supplies no admission or coalescing rule that makes this true.

**Concrete fix:** define bounded lifecycle admission or a coalesced desired-link-state representation, including how a closed handle's pending reports and frame queue are retired. Preserve event ordering needed to reject stale frames and return credits exactly once. Test rapid open/close/replacement while the Flare thread is held up, plus switch-off with frames already queued. The fix must not block ordinary mesh readers on the Flare consumer.

### 10. Blocker: crash reconciliation cannot find an untracked prepared or received file

**Sections:** 4.1 preparation; 4.4 deletion transaction and startup; 5.3; 6.3.3 and 6.3.4.

Current `Vault::step` applies an attachment event before committing its engine snapshot. `prepare_attachment` likewise admits, writes and publishes the file before the engine send operation. V3 reuses these paths and puts `flare_items` in the later snapshot transaction. A crash after file publication or admission but before that transaction leaves an attachment with no `flare_items` row and no engine Flare entry. Startup reconciliation scans `flare_items`, so it cannot discover that orphan. Existing `Store::recover` repairs file states and deletion intents; it does not know a plain photo/file manifest under a contact was a flare with an uncommitted expiry. This can retain media and quota beyond the promised deadline.

**Concrete fix:** record durable Flare ownership and expiry or a preparation/admission intent before any Flare file can be created, with recovery that handles both committed and abandoned work. Define rollback when snapshot storage fails, including `flare.own` preparation and incoming manifests. Reconcile both directions rather than only tracked IDs absent from the engine. Inject a crash between each file/admission step and the tracking commit, then reopen after expiry and check files, rows and quota.

### 11. Should fix: the JPEG gate does not enforce its new whole-file metadata rule

**Sections:** 1.3 container 3; 3 photo rules and structural gate; 6.1.14; 6.4.1.

The JPEG rule allows only named segments and no EXIF, XMP or comments. Its gate walks only to the first start-of-scan marker, then relies on a final `FF D9`. It never checks the remainder for further segments or additional scans. Host inspection only asks for dimensions and MIME. Thus data and forbidden markers after that first scan boundary are outside both checks, although progressive JPEG is explicitly accepted. Testing APP1 before the first scan does not test this gap.

**Concrete fix:** define a bounded whole-file JPEG validation rule that handles scan boundaries and rejects forbidden metadata throughout, or narrow the accepted encoding and validation contract so its promise is achievable. Do not describe a prefix walk as enforcing metadata absence in the whole file. Add post-first-scan APP1/COM, multiple-scan, truncated-scan and trailing-data cases, with no forwarding before validation passes.

### 12. Should fix: pausing new offers does not bound queued inspector wedges

**Sections:** 3 inspection ownership; 5.2; 6.2.12.

Four requests can already be reserved and queued when two successive platform calls wedge. `InspectorPaused(true)` stops selecting new offer entries, but does not say to stop dispatching the remaining queued requests or own posts. If either is taken and also times out, the claimed maximum of two wedged threads is exceeded. If dispatch stops, the specification needs to release or retain those queued reservations deliberately, rather than leave their deadlines unspecified. Timeout also cannot literally free a media copy that a still-running call owns; that retained ownership must count towards the bound.

**Concrete fix:** stop inspection dispatch at the wedge limit, explicitly settle or hold queued work under a bounded deadline, and count media still owned by wedged calls until they return. Apply this to received media, own posts and the separate thumbnail/playback worker. Test four queued hostile inspections, two permanent wedges, pause/resume, cancellation and delayed returns, without exceeding the thread or reservation bounds.

### 13. Should fix: friends deletion leaves host plaintext until an unspecified refresh

**Sections:** 4.4 deletion item 5; 4.5; 5.3; 6.3.4.

Nearby deletion has an explicit `Delete`/`Release` contract. Friends deletion merely says the host drops its playback copy on its next refresh. Current `SecureModel` has asynchronous image and file retrieval, retained image state and cache-file callbacks; refusing a later `attachment_get` does not revoke a copy already returned. Section 5.3 lists policy and pump calls but no friends deletion notification, callback invalidation or completion rule. An open viewer can therefore retain plaintext after expiry or Hide me now without a defined deadline, and a late callback can restore it.

**Concrete fix:** give friends media an explicit deletion notification and ownership contract, including view closure, decoded images, temporary files and stale callbacks. Make Hide me now and Enhanced security complete only after host copies are invalidated, and specify expiry handling for an already open viewer. Test expiry, hide and policy changes during retrieval and playback, including delayed success after deletion.

Owner-answer check: Q1, Q2's transport scope, Q3's intended clear-everything action, Q6, Q7's encoder choice, Q8, Q9, Q10's memory-first preference and Q12's pending-review status are represented. Q3 still needs the deletion fixes above to be effective. Q4 and Q5 require findings 1 and 2. Q11's 40-a-minute caps and pacing reserve are present, but memory-first storage can evict media before 20 minutes at the stated quarter-heap cap; that limitation is disclosed and must remain explicit while question 1 is open. It is not evidence that the full worst-case store fits on a phone. None of the open questions grants permission to weaken a binding answer.

Review-file checks: all four local Markdown links resolve; both tables account for all 33 earlier items; new findings are numbered 1 to 13; whitespace and the final verdict format pass. Existing unrelated untracked files were left untouched.

Verdict: not ready

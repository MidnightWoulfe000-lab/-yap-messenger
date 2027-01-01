# Flare engine specification v2: outside review

20 December 2026. Read-only document and source inspection at commit `9c1dd5f`. Only this review was written. No application code was changed and no application tests were run.

Scope: [version 2 of the engine specification](../../proposals/flare-engine-spec-v1.md), the [18 earlier findings](2026-12-20-flare-engine-spec-v1-check.md), the binding [owner decisions](../../proposals/flare-v1.md), and the cited Android, endpoint, attachment and native integration code. Architecture, security, audit and endpoint guardrails were also consulted. “Resolved” below means resolved in the written functional design, not implemented or tested. Cryptography was not assessed beyond lengths and functional contracts: this is not a review of cryptographic constructions, signature security, key security, domain separation or cryptographic ID security. It does not satisfy the separate cryptographic review required before implementation.

## The 18 earlier findings

| # | Earlier finding | Status | Why |
| --- | --- | --- | --- |
| 1 | Forwarding to later links contradicts the owner | Resolved | Sections 1.7–1.8 take a fixed set of currently open link handles, remove closed handles and exclude later or reopened links. The viewing copy no longer authorises later forwarding. The 60-second queue wait is separate from viewing retention. |
| 2 | Enhanced security is already decided for Flare | Not resolved | Sections 1.9 and 4.5 now correctly apply the decision to both modes, including queued sends. However, the proposed unknown-piece rule also discards ordinary attachment pieces, and the friends re-enable rules disagree. See new finding 8. The policy scope is settled; its receive and lifecycle contract is not. |
| 3 | Friends-only delivery has no route isolation contract | Not resolved | Separate internet outbox storage is the right direction, but routing is not carried through `NewOutbox` or cached receipt regeneration. Section 4.2 also permits early-piece receipts on the mesh while its test excludes them. See new finding 6. |
| 4 | Existing attachment integration is described wrongly | Not resolved | Section 4.1 now describes the built code and gives distinct photo/clip kinds, size equations and an eight-byte trailer. But retaining `Yam1::decode` unchanged leaves vault admission, piece completion and playback unable to handle the new kinds. These changes are missing from 5.3. See new finding 5. |
| 5 | Friends expiry has no storage or restart design | Not resolved | Section 4.4 supplies checked expiry arithmetic, a deletion list and a restart sweep. It does not prevent late pieces recreating `early.*` rows after deletion, or specify how an engine prune invokes vault/file deletion. See new finding 7. |
| 6 | Per-friend upload discrepancy remains unresolved | Not resolved | Q1 openly requests a change to the owner's key-only distribution and two-a-minute limit; no owner acceptance is recorded. Incremental fan-out and estimates are improvements, but the assumed one-a-minute restriction cannot be treated as binding. The new queue design also starves later friends; see new finding 9. |
| 7 | A separate writer executor does not establish message priority | Not resolved | Section 1.11 still leaves messages on the shared two-thread pool, waiting for the same output locks as Flare. A message counter is not a serial write owner. Two such waits can block messages to a healthy third peer. See new finding 1. |
| 8 | Admission must precede queued work, including while off | Resolved | Section 1.10 gives a type-first, size-checked receive order, separate per-link and phone-wide frame/byte admission, bounded callbacks and streaming discard while off. `FloodGuard.kt` stays unchanged. The new gate-exhaustion consequence introduces a separate problem: see new finding 10. |
| 9 | Two different media maxima | Resolved | Section 1.2 consistently uses 256,000 media bytes and distinguishes payload, typed frame and wire record. The 262,080 value is confined to a raw helper test. Attachment arithmetic agrees with `SEGMENT = 65,536`, 16-byte tags and 61,440-byte pieces: a maximum clip is 256,064 encoded bytes in five pieces. |
| 10 | WANT accounting and reservations are incomplete | Not resolved | Section 1.5 adds partial selection, atomic slot/byte charging and release rules. But a link may reserve all four phone-wide slots despite the stated fairness rationale, and all heads share a deadline incompatible with serial transfers. Reservation ownership also conflicts with the HEAD duplicate check. See new findings 2–3. |
| 11 | Refusal handling is not one implementable state machine | Not resolved | `FLARE_STOP`, busy back-off and trailing-frame grace improve it. But the bad-clock row says strike while the age rows say no strike; unknown status is listed only in state `none`; and no row covers an unsolicited HEAD or CHUNK in `none` or `D`. Resolve these cases and the self-reservation conflict in new finding 2 before claiming complete transitions. |
| 12 | Dedupe prevents promised recovery | Not resolved | Reserved/received/hidden states now allow recovery through another link. The new capacity proof still multiplies concurrent links by a per-link rate and ignores replacement links, exactly the turnover issue raised before. Evicting an unexpired entry can allow repeat acceptance/forwarding. See new finding 4. |
| 13 | Hiding a poster cannot happen at OFFER | Not resolved | The check is correctly moved to HEAD. However, Q5 still awaits approval of a different hiding lifetime; clearing the receiver's lists on switch-off can end hiding while the poster's name remains live. Also, WANT already authorises chunks, so “never costs chunks” and test 6.1.13 are stronger than this protocol permits. See new finding 12. |
| 14 | Media checks occur after forwarding | Resolved | Section 3 now withholds forwarding and viewing until structural checks and host inspection pass, defines actual/declaration agreement and orientation limits, and provides rejection/deletion. It explicitly stops claiming frame rate and bitrate are verified. Execution and cancellation of the new inspection path still need the contract in new finding 11. |
| 15 | Host contract and lifecycle changes are incomplete | Not resolved | Section 5.2 now includes link events, completion, inspection and media ownership; lists the native dependency; and keeps deadlines in `SecureModel.get()` without changing `MeshService`. But send back-pressure, per-entry cancellation and reliable control-event delivery remain undefined, and wall-clock inputs are missing from the listed types. See new finding 12. |
| 16 | Capability and default-state statements contradict | Not resolved | The unsolicited offer resolves the first-frame deadlock, including empty feeds. Restart/default behaviour remains an interpretation awaiting Q4, although section 1.9 calls it the owner's own rule. Q2 also remains an unanswered lifecycle interpretation. These are not recorded owner decisions. See new finding 13. |
| 17 | Simulation evidence cannot support stronger test promises | Resolved | Sections 1.7, 3 and 6 distinguish model assumptions, recorded-workload replay, comparison tolerances and physical trials. Rogue effects are no longer called harmless; AAC and WebP phone measurements are expressly pending. Friends work no longer replaces stage 5. This accepts the narrower evidence claim, not the still-faulty writer criteria. |
| 18 | Privacy wording is too absolute | Resolved | Sections 2 and 4.6 disclose visible frame types/media, timing, session continuity, retained copies, cross-mode recognition and the unmeasured multi-friend pattern. The old byte-equality test is replaced with interface/data-source checks expressly described as no anonymity proof. No cryptographic privacy conclusion is drawn here. |

## New findings in version 2

These include defects in the replacement mechanisms offered to close earlier findings. Cross-references above identify that overlap.

### 1. Blocker — the revised writer still blocks unrelated message traffic

**Sections:** 1.11, 5.2, 6.2.5.

`MeshHub.Peer.send()` runs messages on two shared workers; `write()` takes `synchronized(output)`. Start a Flare write on peers A and B, then submit a message to each. Both message workers can wait on those locks, leaving a message to healthy peer C queued behind them. The counter and shared-queue check occur before a Flare write starts and cannot prevent messages arriving during it. A three-thread Flare pool also has no free writer for a fourth healthy peer when three writes stall. Per-peer serial draining does not make a fixed pool independent of blocked peers.

**Concrete fix:** specify one serial write owner per peer for both classes, with bounded message and Flare queues and message-first selection. Waiting for a peer must not occupy a shared message worker. Define scheduling for all 12 links and watchdog scheduling granularity. Test two blocked Flare writes followed by messages to A, B and healthy C, and three blocked Flare writers followed by work for a fourth peer. Preserve conditional latency claims only where this scheduler supports them.

### 2. Blocker — a wanted flare can be rejected as its own duplicate

**Sections:** 1.5, 1.6, 1.8, 6.1.7.

Section 1.8 says an outstanding WANT has a `reserved` dedupe entry. Section 1.6 then refuses a HEAD whose ID is “already known”. Every properly reserved HEAD meets that condition unless ownership is checked. Conversely, adding the reservation only at HEAD, as another row suggests, permits two links to WANT the same ID. Neither interpretation supplies the promised single reservation.

**Concrete fix:** create the reservation atomically at WANT and identify its owner by link, offer and entry. A matching HEAD consumes its own reservation; reservations owned elsewhere suppress another WANT. Define repeated IDs within one OFFER too. Test the ordinary WANT-to-HEAD path, duplicate IDs within an offer and simultaneous offers from two links. Complete the missing state/error cases listed in earlier finding 11's row above.

### 3. Should fix — honest serial transfers miss the new HEAD deadlines

**Sections:** 1.2, 1.5, 1.7, 6.1.7–8.

Up to four entries can be wanted on one link, but all four HEAD deadlines start at WANT and expire after 15 seconds. Heads and media are then sent one entry at a time. At the document's assumed 40 KB/s, a maximum clip takes about 6.4 seconds to write, or about 9.15 seconds with the pacing gap. The third HEAD can already be late on a healthy link. The “at most 4” per-link reservation rule also lets one link take every phone-wide slot, contrary to its stated purpose.

**Concrete fix:** either select one entry per link, or define queued-versus-active reservations and start each HEAD deadline when that entry becomes eligible. Choose an explicit fairness rule rather than claiming four out of four prevents monopolisation. Test several maximum clips on a paced slow stream without turning honest scheduling delay into refusal.

### 4. Blocker — the new dedupe proof does not survive link turnover

**Sections:** 1.8, 6.1.10.

`maximumLinks = 12` limits concurrent streams, not the number of link handles over 20 minutes. `MeshHub` permits replacement connections; rotation also closes links, and Flare forgets each link's quota. For example, 25 successive link handles a minute, each supplying 20 hidden-at-HEAD entries, can add 500 hidden IDs a minute. Batched offers and those heads fit within 1,200 incoming frames and 12 MiB a minute, yet exceed 8,192 entries within the retention window. No media chunks are needed for those entries. The fallback eviction policy then contradicts the owner's never-accept-or-pass-twice rule during that window.

**Concrete fix:** base retention capacity on admission that survives link closure. Specify bounded phone-wide admission of new IDs and reserve dedupe space before accepting or hiding an entry; keep unexpired suppression entries when capacity is exhausted. Do not silently evict them to admit more. Test rapid replacement links and hidden-at-HEAD entries under the raw gate limits, not just 12 static links.

### 5. Blocker — the new prefix decoder is not connected to the attachment lifecycle

**Sections:** 4.1, 5.3, 6.3.2.

`endpoint/src/vault.rs::apply_event()` decodes a manifest with `Yam1::decode`; `write_piece()` decodes it again before completion; `open_attachment()` decodes it before playback. All three will reject kinds 4 and 5 if the ordinary decoder deliberately stays unchanged. Adding an engine kind-9 match and a core prefix decoder alone produces a message whose file is never admitted or usable. Outgoing `prepare_attachment()` also accepts only ordinary kinds 1–3 and prepares media for one contact.

**Concrete fix:** list a flare preparation path and explicit dispatch in all three vault paths. Define whether stored manifest bytes include the timestamp trailer, and which strict decoder reads each stored representation. Keep ordinary decoding unchanged. Define one prepared media object shared by the fan-out job, with its ownership and expiry. Test preparation, receive admission, out-of-order pieces, publication, restart and playback through the vault and JNI, rather than testing only prefix parsing.

### 6. Blocker — route metadata is lost at persistence and receipt replay boundaries

**Sections:** 4.2, 5.3, 6.3.1.

`Pending.route` alone does not classify persisted bytes. `State::take_new_outbox()` emits `NewOutbox`, whose current fields have no route, and `Vault::step()` hands that list to `sync_outbox`. The proposed split must carry the classification through this boundary and partition both new rows and retained keys. There is another missing boundary: `Accepted` stores receipt bytes but no route; `cached_response()` requeues those bytes on a duplicate before the receive kind is inspected. Routing only the initially generated receipt does not keep regenerated receipts internet-only after retry or restart.

The early-piece receipt exception is expressly documented, but contradicts the rule covering every receipt and the whole-cycle route test. Not carrying media does not make it satisfy that stated contract.

**Concrete fix:** specify route fields in `NewOutbox` and cached acceptance records, route-aware retained-key sets, pending hydration and receipt regeneration. Choose and review a rule for receipts before the manifest arrives; then make the rule and test agree. Test piece-before-manifest, duplicate deliveries, receipt regeneration, restart and both tables. Do not claim inbound carrier enforcement merely because the honest sending path never uses it; state that boundary accurately.

### 7. Blocker — deletion does not prevent late pieces recreating retained data

**Sections:** 4.4, 5.3, 6.3.3.

After a flare's attachment row is deleted, a delayed, previously unseen kind-6 piece still has no known expiry. The current `Vault::apply_event()` treats a piece for an unknown attachment as early data and writes `meta` rows named `early.<id>.<offset>`. Those bytes can remain for an hour from their later arrival (`EARLY_KEEP_MS`), past the flare's expiry. `texts` suppresses an already accepted envelope, not a different piece arriving for the first time. A late manifest that is refused also has no specified purge of earlier pieces.

The deletion list is otherwise useful, but `engine.rs` cannot directly delete vault-managed files. Existing `Vault::step()` has explicit deletion paths for particular operations; 5.3 lists only outbox work for the vault and supplies no expiry deletion event or transaction/recovery contract.

**Concrete fix:** define a bounded retained rejection/expiry record for known expired attachment IDs and consult it before early-piece storage. Define how early pieces are purged when a manifest arrives expired, and how the unknown-before-manifest case bounds retention honestly. Add an explicit engine-to-vault deletion result, file cleanup and crash recovery before views or retrieval are returned. Test pieces arriving before the manifest, after expiry, after restart and during publication, including arrivals after the original sweep.

### 8. Blocker — the new off-policy rule breaks ordinary attachments and has inconsistent re-enabling

**Sections:** 1.9, 4.5, 5.3, 6.3.5.

Dropping “a piece for an unknown attachment” while `flare_allowed = false` also drops ordinary chat attachment pieces that arrive before their manifest. Both use kind 6; the existing early-piece path exists to handle that order. Enhanced security is meant to disable Flare, not make an ordinary attachment permanently incomplete after its piece has been acknowledged.

Section 1.9 says friends reception after “Hide me now” resumes only when Flare is switched on; section 4.5 says the Enhanced-security policy lasts until Enhanced security is off. Switch-on is elsewhere defined to leave friends mode unaffected. No single friends-policy transition table results, especially after app restart or Enhanced security being toggled while nearby messaging is off.

**Concrete fix:** define how an unknown piece is classified or deferred without discarding ordinary attachment traffic, and specify its storage and acknowledgement consequences. Write one friends-policy state table covering startup, hide, manual off/on, Enhanced security off/on and both transport settings; obtain the outstanding owner decisions rather than infer them. Test ordinary piece-before-manifest delivery while Flare is disabled as well as actual flare rejection.

### 9. Should fix — the new fan-out queue can exclude later online friends until expiry

**Sections:** 4.3, 6.3.4.

Thirty-seven maximum-clip recipients consume 222 of the 224 permitted data rows. If those recipients are offline, no receipt releases their rows, leaving later online friends unqueued until the same flare expires. This is not the stated property that one failing friend does not stop the others. Nor does half the data outbox guarantee ordinary-message capacity: every per-friend manifest also consumes persistent history, and `send_attachment()` requires `messages.len() < 512` independently of the outbox. Finally, the proposed 100-friend integration test cannot construct a normal endpoint with 100 contacts: `State::check()` caps contacts at 64.

**Concrete fix:** specify fair recipient scheduling and a bounded unsent/retry policy that lets later online recipients progress. Account separately for data, control, history and fan-out-job limits, with a phone-wide Flare allowance. Distinguish temporary back-pressure from permanent skip. Test the first batch offline and later contacts online at the supported 64-contact boundary. Keep 100 recipients as a scheduler-only synthetic test unless a separately approved contact-limit change is intended.

### 10. Blocker — the shared receive gate can close an innocent messaging link

**Sections:** 1.10, 6.2.4.

The new phone-wide gate is shared by all peers, but exhausting either gate closes the link presenting the next Flare frame. Peers A and B can consume the phone allowance, after which an otherwise compliant peer C's small offer closes C's messaging link. That is a consequence for ordinary messaging despite its own admission budget remaining available. Test 6.2.4's separate counters do not test continued message delivery or this collateral closure.

**Concrete fix:** distinguish per-link violations from exhausted shared capacity. Specify bounded discard, back-pressure or suspension of Flare on shared exhaustion while preserving valid message framing and admission. Keep link closure for defined peer-specific framing or abuse violations. Test shared saturation followed by C's offer and an ordinary envelope on the same healthy link, including while Flare is off.

### 11. Should fix — inspection timeouts and stale results have no cancellation contract

**Sections:** 3, 5.2, 6.1.14–15.

One off-thread inspection with a three-second deadline does not by itself stop a blocking platform call or release its worker. Starting replacements while the old call remains blocked breaks “one inspection at a time”; leaving it blocked can prevent all later inspections. `Inspected(flare, facts)` also has no operation/session identifier. The contract does not say what to do when a result arrives after timeout, deletion, switch-off or a new session. Accepting it could deliver or forward media that was already cleared.

**Concrete fix:** define inspection ownership, queue bounds, deadline start, cancellation/resource release and behaviour when platform work cannot be interrupted. Tag work with a session and operation identifier; ignore results for cancelled or absent work. Apply the same rule to thumbnail/playback callbacks and media copies. Test a deliberately blocked inspector and delayed success after timeout, hide, off/on and deletion, with no resurrection or accumulating workers.

### 12. Should fix — the new host API cannot express its own back-pressure and cancellation rules

**Sections:** 1.6, 1.10–1.11, 5.2, 6.1.13, 6.2.12.

`Send(link, frame)` has only a later `WriteDone` report. It has no acceptance/refusal result when the four-frame host queue is full, no frame identifier for matching completion, and no specified retry wake-up. `Cancel(link)` removes all Flare work, whereas `FLARE_STOP` must cancel one outgoing entry; hiding must also purge already queued frames for the hidden entry. An overload report shares no specified reserved control path with the queue that has just overflowed. These omissions can strand reservations or let already queued data defeat stop/hide rules.

The listed inputs also provide only monotonic `Tick(now_ms)` and no wall-clock field, despite header checks requiring wall time “passed with the call”. Endpoint time is milliseconds while friends timestamps are wire `u32` seconds and section 4.4 calculations are `u64` seconds; conversions and range refusal are not specified.

Finally, WANT requests the entire entry: the sender writes HEAD followed by chunks without waiting for a HEAD acceptance. A STOP can limit subsequent work but cannot promise that a hidden poster costs no chunks.

**Concrete fix:** specify identified send acceptance/completion, queue-space notification, per-entry cancellation and a bounded reliable control-event path. Distinguish queued, written and cancelled frames. Define both clock inputs and checked unit/range conversions. Replace the zero-chunk promise with bounded in-flight cost, or review an explicit HEAD-acceptance exchange. Test queue-full recovery, overload while full, stop/hide with queued chunks, late completions and clock boundaries.

### 13. Blocker — unanswered owner questions are still used as settled build rules

**Sections:** 1.8–1.9, 4.3, 5.3, 6.1.13–15, 7.

Q1 changes two binding choices: key-only distribution and the posting rate. Q2 changes the scope of off and the event timer; Q3–Q5 settle hide, restart and hiding lifetime interpretations. They remain unanswered, yet normative behaviour and tests assume them. Section 1.9 even calls the restart interpretation the owner's own rule. Section 7 correctly says dependent work must wait, but 5.3 and 6.3 name only Q1 as their friends prerequisite. A recommendation is not an owner answer.

**Concrete fix:** keep the existing owner rules as the baseline and mark every alternative and dependent test as blocked pending the relevant answer. List all outstanding dependencies at the affected build stage, not just Q1. Record explicit owner acceptance before substituting a changed rule. For poster hiding, address whether receiver off/on may restore content from a still-live poster name; merely choosing six hours from hide does not answer that case. This review does not supply those owner decisions.

### 14. Should fix — the specified WebP encoder API is newer than the minimum SDK

**Sections:** 3, 6.1.14, 7 Q7.

The specification names `Bitmap.compress(WEBP_LOSSY)` alongside minimum SDK 26, but `WEBP_LOSSY` was added in API 30. The older `WEBP` option exists on supported earlier versions; on API 29, quality 100 selects lossless output, which this wire contract refuses. These are platform API facts, not phone measurements. See the [Android CompressFormat reference](https://developer.android.com/reference/android/graphics/Bitmap.CompressFormat#WEBP_LOSSY).

**Concrete fix:** specify the API-level branch for built-in lossy WebP, including quality and opaque bitmap handling needed to satisfy the one-`VP8 `-chunk rule. Test actual encoder output against the structural gate on API 26, 29 and 30 or later. Resolve the proposed JPEG fallback before freezing the container discriminator; current receivers accept WebP only.

### 15. Note — the name conversion and its test do not define the same contract

**Sections:** 1.1, 6.1.16.

Two bytes select each entry from a 256-word list, but the spec gives neither the byte order nor the reduction from 65,536 values to 256 indices. It acknowledges possible label collisions, yet the test says a changed key gives a different name. That cannot be a universal requirement for a finite label list. This concerns display-label interoperability only, not the key or hash construction's security.

**Concrete fix:** specify the exact index conversion and fixed functional vectors, including values above 255. Require deterministic names and correct list/version handling; do not require every different input to produce a unique display label. Keep all protocol decisions keyed by the full public key as already specified.

Review-file checks: all three local Markdown links resolve; the table has 18 finding rows; the new findings are numbered 1–15; whitespace and the final verdict format pass. The repository's Python link checker could not run because Python was unavailable; equivalent local-link checks were run in PowerShell against this review. Existing unrelated untracked files were left untouched.

Verdict: not ready

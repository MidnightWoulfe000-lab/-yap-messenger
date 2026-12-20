# Flare engine specification v1: outside review

20 December 2026. Document and source inspection only; no code changed and no tests run. This is a limited functional and integration review, not an independent security audit or approval to implement.

Scope: the engine specification was compared with the binding owner decisions in `docs/proposals/flare-v1.md`, the codec notes, spread simulation results and assumptions, `docs/SECURITY.md`, local mesh v2 and v3.1, and the attachment proposal. Source checks covered `MeshHub.kt`, `LocalMesh.kt`, `FloodGuard.kt`, relevant endpoint attachment and message paths, the attachment wire definitions in `core/src/attachment.rs`, native integration, and the relevant Cargo manifests. Cryptographic construction, signature security, domain separation, key security and cryptographic ID security were not assessed: I cannot provide cryptanalysis or analyse weaknesses in cryptographic protections. Findings about layouts concern lengths and functional contracts only. This review does not complete the requested cryptographic review.

## Numbered findings

### 1. Blocker — forwarding to later links contradicts the owner

**Sections:** 1.8, 7 Q5.

The owner says to pass a flare on straight away to the phones currently linked, then keep it only for viewing. Offering the viewing copy to links opened during the next 20 minutes introduces store-and-forward behaviour the owner explicitly excluded. Calling this a proposal does not make it part of the binding design. Link rotation in `MeshHub.watch()` also closes and recreates links, so this would be routine behaviour, not just an unusual movement case.

**Concrete fix:** take the eligible link set when a flare enters the forwarding queue; do not add later links. Separate the viewing lifetime from forwarding eligibility. Remove Q5's recommended change from the build specification unless the owner explicitly revises the decision. Specify how the 60-second forwarding wait applies to that original link set.

### 2. Blocker — Enhanced security is already decided for Flare

**Sections:** 1.8–1.9, 4.3, 7 Q7.

The plan says Enhanced security switches Flare off completely: no posting, receiving or passing on. It does not limit that decision to nearby mode. Section 4.3 instead says friends mode is undecided, and Q7 asks the owner to decide it again. The session table also makes nearby messaging a prerequisite for all Flare without explaining how that applies to internet-only friends mode.

**Concrete fix:** apply Enhanced security to both modes, including pending sends and incoming friends flares. Specify the distinction between the nearby transport prerequisite and the friends-only internet route, within the existing one-switch owner decision. Do not create a friends-mode exception without an explicit owner change.

### 3. Blocker — friends-only delivery has no route isolation contract

**Sections:** 4.1, 5.1–5.2, 6.3.

Reusing the ordinary small-attachment path does not enforce “internet only, never the mesh”. `endpoint/src/engine.rs::send_attachment()` queues the manifest and pieces in the ordinary outbox. `SecureModel.pump()` obtains pending packets, supplies stamps for nearby use, offers the native mesh outbox on current links, and also offers packets to the internet route. Giving only the manifest a new kind does not isolate its kind-6 pieces from nearby forwarding.

**Concrete fix:** write an explicit route policy for the friends manifest, every associated piece and retries. Identify the endpoint, native and host changes that keep them out of mesh offers and carrier admission. Add a test with internet and nearby messaging both enabled that observes no friends-flare manifest or piece on any nearby link. Include replies and receipts in the route specification where relevant, rather than relying on the media kind alone.

### 4. Should fix — attachments exist, and their current integration differs from the cited proposal

**Sections:** 4.1–4.2, 5.1–5.2, 6.3.

The attachment proposal's current status says it is built in the debug app. `core/src/attachment.rs` implements `Yam1` and piece formats; `endpoint/src/attachments.rs` implements the file lifecycle; `engine.rs` sends one-to-one manifests as kind 5 and pieces as kind 6. The spec repeatedly says attachment code must exist first and is “proposed, not built”. Its account of pieces as merely per-friend outer-wrapped envelopes misses the current one-to-one kind-6 session path.

Manifest kind 4 would also change `core/src/attachment.rs`, a protected file omitted from the stage-5 change list. That parser currently has kind-specific thumbnail and voice-length rules. A generic flare kind needs a defined way to distinguish photo and clip and apply their limits; adding an accepted integer is insufficient.

**Concrete fix:** describe the current implementation and list the exact parser, dispatch, storage and UI changes. Define the complete kind-4 field contract and the self-delimiting manifest followed by exactly eight timestamp bytes. Include the kind in relevant data-message, pending-send and receipt handling, not just the receive match. Preserve existing manifest encodings and tests.

### 5. Blocker — the friends expiry promise has no storage or restart design

**Sections:** 4.3, 5.2, 6.3.

The existing attachment design deliberately persists files and manifest references, with crash recovery, quotas and chat history. Reusing it does not automatically delete a story after 24 hours. The proposed endpoint changes list only two new kind values. They do not cover expiry in history, attachment rows, staging and published files, outgoing retries, pending pieces, or recovery after the app has been stopped past expiry. The phrase “or on receipt if later and there is no clock agreement problem” is not an acceptance rule.

**Concrete fix:** specify checked timestamp arithmetic and the exact expiry relationship; define late-arrival, incomplete-transfer and restart handling. List all stored references and bytes to delete and how reservations are released. State the scope of local deletion versus relay copies and user saves. Test expiry during receiving, publication, restart and queued sending.

### 6. Should fix — the per-friend upload discrepancy is real but unresolved

**Sections:** 4.2–4.4, 7 Q1.

Section 4.2 correctly identifies that the existing attachment route supplies no shared download. It cannot provide the owner's literal “send each friend only the small key” behaviour. Per-friend upload is therefore an unresolved owner-facing choice, not a completed match to question 16. The proposed one-friends-flare-a-minute limit also changes the binding two-a-minute posting limit.

The upload estimate is only media-scale arithmetic. It excludes session and envelope overhead, event encoding, relay fan-out and retries. Five pieces apply to a maximum-size clip, not every photo or clip. The existing `send_attachment()` also checks a 448-data-item storage threshold; a burst to 100 friends cannot be assumed to enqueue as one operation.

**Concrete fix:** retain this as a decision required before friends-mode implementation. Specify incremental fan-out, back-pressure, partial failure and cancellation using the actual outbox limits. Label upload figures as estimates and calculate them from piece count. Keep the owner's posting limit until a change is approved.

### 7. Blocker — a separate writer executor does not establish message priority

**Sections:** 0 point 3, 1.7, 5.2, 6.2 items 5 and 11.

`Peer.send()` submits work to one shared two-thread executor. There is no per-peer message queue to inspect. `Peer.write()` serialises all writes with `synchronized(output)`. A flare writer holding that lock can therefore block a messaging worker; workers for multiple peers can wait behind flare writes. A separate one-thread executor alone cannot deliver the claim that shared message workers are never all held up by Flare. A single stalled flare writer can also stop flare writes to every other peer.

The 0.4-second figure uses an assumed rate, while the existing stalled-write watchdog operates on a 20-second threshold checked every five seconds. “Never delayed” and “within one chunk time” need defined limits and conditions.

**Concrete fix:** specify bounded per-peer queues and one serial write owner per peer, with an explicit message-first selection rule, back-pressure, cancellation and write-time accounting. Define how waiting messages avoid occupying the shared worker pool. Test slow and stalled links concurrently with healthy links, and phrase latency claims as conditional bounds pending real-phone measurements.

### 8. Blocker — admission must be specified before work is queued, including while Flare is off

**Sections:** 1.6–1.7, 5.2, 6.2 item 4.

The present `readLoop()` charges `frameBudget.allow(size)` before it reads the type. The proposed exemption requires changing that order while retaining bounded admission before allocating or dispatching payloads. The table does not say whether an off-mode `continue` occurs before or after the new gate. An unconditional off-mode drop must not also mean unbounded reading and processing outside both gates.

Existing envelope flood handling is separate: `SecureModel` checks an effort stamp and `FloodGuard.allow()` before envelope work, and `FloodGuard` has both per-link and phone-wide controls. Flare deliberately adds no effort stamp, which follows the owner decision, but only specifies a per-link raw gate and a forwarding budget. A forwarding budget does not bound aggregate reception or pending host/native work across up to 12 links.

**Concrete fix:** give the exact receive order, type-specific size checks, separate byte/frame limits, phone-wide admission and bounded callback queue. Apply raw admission while Flare is off without involving the message budget. Define what gate exhaustion drops or closes and test that message admission remains available under aggregate flare traffic. Keep the existing envelope guard unchanged.

### 9. Should fix — byte arithmetic mostly agrees, but limits use two different maxima

**Sections:** 0 point 2, 1.2–1.5, 3, 5.2, 6.1 item 5.

The listed header fields total 86 bytes. HEAD is correctly 159 payload bytes; OFFER is 29–649; WANT is 13; CHUNK is 11–16,394 payload bytes, or at most 16,395 including its type. These fit `MAX_FRAME = 65_555`. `MeshHub` additionally writes a four-byte length prefix outside that frame size. Types 32–35 do not conflict with the cited current constants or reserved direct-transfer types.

However, the operative clip limit is 256,000 bytes, while section 0 and the test list also use 262,080. Four maximum permitted clips, including their heads and chunks, fit the 1 MiB byte gate if other traffic is negligible; the blanket claim that four trip it uses the larger, inapplicable limit. Other traffic can of course consume the remaining allowance.

**Concrete fix:** use 256,000 consistently and state separately where a raw chunking helper may be tested above the media admission limit. Express every length as payload, typed frame or full wire record. Keep an explicit test that header admission refuses 256,001 bytes. For attachment sizing, a 256,000-byte file has four segments and 256,064 encoded bytes; it fits and requires five 61,440-byte pieces at the maximum.

### 10. Blocker — WANT-time accounting and transfer reservations are incomplete

**Sections:** 1.2, 1.5–1.7, 6.1 items 7 and 10.

A WANT can request 32 entries, but the incoming cap is 20 per minute counted at WANT, and the phone has only four reassembly slots. The spec does not define whether it may partially want an offer, how many slots or bytes are reserved, or how simultaneous links compete for the final space. Counting at WANT without a reservation lifecycle permits inconsistent accounting when a sender delays its HEAD. There is also no wait-for-HEAD deadline.

**Concrete fix:** define incoming offer state, per-entry quota charging, partial selection, slot and byte reservations, their release and HEAD deadlines. Bound the offered media size and require it to equal the subsequent header's media size. Specify atomic phone-wide allocation and bounded incoming offer state. Include tests for a 32-entry offer, concurrent WANTs, delayed heads, size disagreement and disconnects.

### 11. Should fix — refusal handling is not one implementable state machine

**Sections:** 1.2, 1.5–1.6, 5.2, 6.1 item 6.

Unknown WANT status values and busy-with-nonzero-map behaviour lack explicit rules. A malformed frame checked with Kotlin `check()` closes immediately, whereas section 1.6 promises three strikes. Chunks without a head are “refused” in section 1.5, but their strike treatment is only implied by test 6. After refusing a head or timing out, the sender receives no refusal signal; its remaining in-flight chunks can consequently generate additional strikes. Busy WANT releases or retries are unspecified, while “not already offered” appears to prohibit retrying altogether.

**Concrete fix:** give a transition table for offers, wants, heads, completion, refusal, busy, timeout and link closure. Distinguish fatal framing errors from engine strikes. Define treatment of trailing chunks from an already-refused transfer and whether an explicit refusal is needed. Specify busy retry and settlement without contradicting the once-per-link rule.

### 12. Should fix — dedupe rules prohibit the recovery they promise

**Sections:** 1.5, 1.8, 6.1 item 9.

Section 1.5 says a failed transfer can be received again from another link. Section 1.8 adds its ID at head acceptance and retains it after failure, so another offer is declined until that entry expires. It also says a flare is never accepted twice despite evicting dedupe entries when the table fills. The per-link limit alone is not a proof that the phone-wide table cannot fill under link turnover.

**Concrete fix:** distinguish in-progress reservations, successfully received IDs and hidden IDs. Specify retry eligibility after incomplete transfer, capacity eviction and expiry. If failure permanently suppresses retry during the window, remove the recovery promise and document the accepted loss instead. Test the selected rule across two links and table eviction.

### 13. Should fix — hiding a poster cannot happen at the advertised offer stage

**Sections:** 1.2, 1.6, 1.8, 6.1 item 12.

An offer contains only flare ID and media size. For an unseen flare, it supplies no poster key, so a receiver cannot decline that entry in WANT because its poster is hidden. That decision first becomes possible at HEAD. The hiding lifetime is also specified as the key's six-hour lifetime plus another six hours; the owner says it lasts as long as the name does. A receiver is not told when that key was created.

**Concrete fix:** state the hidden-poster check at HEAD and its resource/accounting consequences. Do not promise a WANT-stage filter without a reviewed wire change. Define a measurable local hiding expiry that respects the owner decision, and resolve the unexplained extra six hours explicitly.

### 14. Blocker — media refusal promises are deferred until after forwarding

**Sections:** 1.3, 3, 5.1–5.2, 6.1.

The engine checks a short magic prefix and declared header limits, then permits forwarding. Actual dimensions, duration, frame rate, track counts and codecs are checked only if Android later opens the media for viewing. Thus “lossless or animated file is refused” and the actual clip ceilings are not admission rules. The header also allows 854 by 854 although the media table allows at most 854 by 480 in either orientation. Metadata rules promise no ICC yet name only EXIF and XMP checks, and “cheap string checks” do not define container-aware checks. A later decoder failure cannot undo forwarding that has already happened.

**Concrete fix:** specify which checks occur before forwarding eligibility and which occur before decoding. Define bounded platform inspection, actual-versus-declared field agreement, orientation limits, allowed WebP form and metadata policy. Resolve the conflict between “no container parsing” and checking particular chunks/atoms. Provide a host result that can reject and purge media, including pending sends and cached playback bytes. Do not present undeclared or deferred checks as enforced refusal rules.

### 15. Should fix — stage 4 needs a complete host contract and a smaller lifecycle change

**Sections:** 5.1–5.2, 6.2.

The suggested native calls omit explicit link-up/down input, send completion and duration feedback, message-queue state, media-inspection failure and media retrieval/release. Those events are needed by the deterministic engine, partial-transfer cleanup, reserve and in-memory player. An action named “delete this” is not a cache ownership contract. The spec also omits adding the new crate dependency to `native/android/Cargo.toml`.

`MeshService` currently keeps the process-wide `SecureModel` alive in the background; it does not own the messaging engine's state. Starting a new session timer every time the service starts would conflict with the requirement that service restarts preserve the four-hour deadline. A process restart is separately specified to start Flare off.

**Concrete fix:** document typed host inputs/actions, threading, bounded buffers, ownership and cancellation before approving protected hooks. Keep the session and its monotonic deadline in the existing process-wide runtime; change `MeshService` only where necessary. State that an in-process service restart preserves the deadline and a process restart leaves Flare off. Include the native manifest and host tests in the approval list. Retaining the cap in `flare/` and leaving `FloodGuard.kt` and endpoint mesh parsing untouched is the smaller proposal.

### 16. Should fix — capability and default-state statements contradict each other

**Sections:** 0 point 1, 1.4, 1.9, 6.2 item 7.

Section 0 prohibits sending a Flare frame until the peer has first sent one. Section 1.4 instead permits an unsolicited first OFFER as the capability probe. Literal application of section 0 deadlocks two new peers. The offer requires at least one entry, so a phone with an empty feed has no initial offer to send. Also, the owner rejected a default-off setting, while the app-start row says Flare is off until manually enabled.

**Concrete fix:** choose and describe the unsolicited-offer behaviour consistently for the stated unreleased compatibility boundary; explicitly test empty feeds and mixed on/off peers. Remove the mutually impossible first-frame requirement. Reconcile first-use, app restart and event activation with the binding default decision instead of silently choosing a default-off product flow.

### 17. Should fix — simulation evidence cannot support the stronger test promises

**Sections:** 1.7, 6.1 items 15–16, 6.2 item 5.

The headline reach figures match `results.md`: 500 phones at 10% posting and budget 20 have 43% median reach, rising to 98% at budget 80. But the rogue experiment shows honest reach falling from 97% to 93–94% with caps of 10–40; it does not support the test promise that honest flares are “unaffected”. The cap-5 collapse throttles honest traffic too and cannot simply be attributed to the rogue crowding it out.

The simulator assumes free, instant offers, 190 KB clips, static links and a particular message demand; it does not model actual messaging or the proposed head/chunk transfer. Zero squeezed link-seconds under that demand is not proof of message latency. A replay with merely the same seed and settings need not reproduce results when scheduling and admission differ. Codec notes estimate sound using Opus desktop measurements, while this design chooses AAC; the 215–250 KB figure is not a measured AAC-on-phone result. Q2's wording can also be read as saying the three-phone WebP test has already confirmed the choice.

**Concrete fix:** label the numbers with their assumptions at the claim. Replace unaffected/never-delayed assertions with measurable acceptance criteria. Separate exact replay of a common recorded workload from comparison of two different models, with documented tolerances and reasons for differences. Mark AAC sizes and WebP phone checks as pending measurements. Keep stage 5 as the real-phone trial; describe friends implementation as a separate work item rather than renaming that stage.

### 18. Should fix — privacy claims need narrower wording

**Sections:** 2, 4.4, 6.1 item 14.

The spec usefully discloses first-hop timing, shared throwaway names and the owner's accepted linkage when posting both ways. Its absolute statements go further: an unchanged HELLO does not mean Flare adds nothing recognisable to an observer of the link's bytes; Flare introduces distinct frame types and public media on the existing plain link. A fresh session does not erase copies, recognisable media or the explicitly accepted friends/nearby association. These are observational and retention issues, not a conclusion about key generation or signature security.

The relay statement “nothing ... it does not already learn from an attachment” also needs qualification: a multi-friend burst is a different traffic pattern, and the spec itself says it has not checked the internet route's sender/circuit behaviour. The byte-comparison test in 6.1 item 14 cannot establish unlinkability; equal short byte values can occur without a shared source.

**Concrete fix:** limit guarantees to specified fields, local deletion and unchanged discovery. Keep timing, visible content, session continuity and cross-mode disclosure explicit. Describe the multi-friend relay burst as an unmeasured pattern and leave sender/circuit conclusions unclaimed. Replace the byte-equality test with functional tests of the intended interfaces and data sources, without presenting them as an anonymity proof. Cryptographic privacy assessment remains outside this review.

Verdict: not ready

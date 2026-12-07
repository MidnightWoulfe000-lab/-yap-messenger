Reviewer: Codex (GPT-6, Codex app)
Date: 7 December 2026
HEAD reviewed: `0d02d18f65eeae16a95e0294b55f3829ceb925de`

**Verdict: not ready. Blockers remain: A1–A12 below.** The container's basic cryptographic construction and several format rules are reasonable, but key availability for later backups, Easy's plaintext lifecycle, reconnection, group governance and transfer authentication need revised written rules and review before implementation. I am not prepared to say “specification ready to build, part by part”. This is an AI-assisted review of the text and selected current code, not a professional security audit, an independent expert review, or evidence that anything is built, secure or production-ready. Independent expert review before sensitive use remains outstanding.

**Counts: A: 12, B: 7, C: 7.** Confidence is high unless a finding states otherwise. “Must decide” requests a revised specification for review; it does not authorise a particular cryptographic or governance policy.

The files were reviewed as they stood on disk. Read-only `git status --short` showed two existing untracked paths: `docs/audit/2026-11-26-local-mesh-v4-audit.md` and `experiments/mesh-topology-sim/`. Neither was read. `git diff --stat -- docs` and `git diff --stat HEAD -- docs groups/src endpoint/src` were empty before this report was written: no tracked in-scope differences from HEAD were found. The report did not previously exist. No mutating git command was run.

The owner answers in specification §16, lines 1095–1116, already accept Q1–Q14. Findings below concern what those answers leave underspecified or inconsistent, rather than asking those questions again. The owner's current instruction keeps **Easy in scope**. Removing Easy is not my proposed resolution. The old operator-provisioned internet relay was removed on 7 December: `git ls-files` lists no tracked `relay-server/` files or `InternetRelay.kt`. References to that old service are obsolete, not grounds to restore it. Local opaque carrying and its stores are a separate matter.

## (A) Design blockers

### A1. Later encrypted backups have no stated source of encryption key material

**Location:** `docs/proposals/profile-backup-spec-v1.md`, §§5.2–5.3, lines 301–312; §6.3, lines 393–400; §14, lines 972–974. Plan: §§“The settings” and “Decided”, lines 30–31 and 134.

**Concrete failure:** Strict or a chosen place is enabled, the code is shown once and discarded, and the process restarts. A friend is then added. The next automatic rewrite requires the 60 random symbols to derive a key for its fresh salt/header, and the read-back requires that key too. Neither the code nor a reusable derivation secret is specified as retained. An existing ciphertext cannot supply the missing secret. Keeping only the previous per-container key would not implement the specified derivation with a fresh salt and header.

**Must decide:** how unattended rewrites work while honouring “Yap never stores it”: whether some other encryption capability may be retained, where and under which protection, how it survives restart, and what a compromise permits. Alternatively, explicitly decide when the person must re-enter the code and change the automatic-update promise. Any changed encryption/key scheme needs its own written specification and review. This affects Strict as well as stage 5's chosen place.

### A2. Easy's encryption gate and plaintext lifecycle do not implement its stated requirement

**Location:** specification §§5.1, 6.1–6.2 and 7, lines 256–278, 359–387 and 425–448; §16, lines 1107–1108.

**Concrete failure:** the proposed agent writes a readable identity backup, then the process is killed before deletion. A `finally` block cannot run after process death. On restore, §7 deliberately leaves a plain file in `filesDir` until first launch/use; the user may never launch, or may abandon restoration. Both leave readable identity material outside the engine's Keystore encryption. The suggested cache path also differs from §6.1's included file path; `fullBackupFile` does not export files in excluded directories, so the suggested cache route is not established merely by naming a custom agent.

The XML claim is also wrong as written: `requireFlags="clientSideEncryption"` belongs to legacy `full-backup-content`; Android 12+ `data-extraction-rules` uses a cloud-section encryption-capability condition. An agent that explicitly exports data also needs a reviewed transport admission rule. This cannot be left as spelling to check after relying on it for confidentiality.

**Must decide:** a complete Easy export and restore lifecycle, including process death, default restore-to-file behaviour, encryption gating, first launch, refusal and cleanup. State precisely whether transient persistent plaintext and residual flash copies are allowed. If the requirement means no persistent plaintext outside the running operation, specify a feasible route that meets it. Easy stays in scope; a standing readable file is not silently approved. The relevant platform behaviour is documented in [Auto Backup](https://developer.android.com/identity/data/autobackup), [BackupAgent](https://developer.android.com/reference/android/app/backup/BackupAgent) and [FullBackupDataOutput](https://developer.android.com/reference/android/app/backup/FullBackupDataOutput). Real-phone proof remains necessary (B3).

### A3. The epoch rule does not provide the claimed ordering across stale backups or clocks

**Location:** specification §7 step 4, lines 430–432; §8, lines 466–503; §13, line 943; §14, lines 982–987.

**Concrete failure:** backup epoch is 0. Restore P1 at second `1,800,000,000`; friends record that epoch. Later restore the same backup on P2 whose clock reads `1,799,999,900`. The backup's older `created` passes the one-sided clock test, but P2's epoch is lower than the friends' recorded value and is rejected. A 100-second error is already harmful. A correct-clock P1 accepted almost two days ahead can similarly block P2 for almost two days. The backup has no record of P1's later epoch. Two restores in one second can also cause different receivers to keep different first notices; a conflict warning does not select one device globally.

**Must decide:** the recovery procedure for an honest restore below an unseen epoch, equal-epoch conflicts and partitioned receivers, and the exact scope of “one device”. Either revise the mechanism or explicitly accept and explain these availability/convergence limits. A time bound only limits what one receiver accepts relative to its own clock; it is not a global uniqueness or rollback authority. Specify how held future notices are bounded, authenticated, rechecked and reconciled. Do not claim the next epoch always rises from a stale backup, or that an early clock is harmless.

### A4. Notice retransmission disagrees with weekly key deletion

**Location:** specification §§9.1, 9.3 and 9.6, lines 515–516, 583–584 and 647–651; §14, line 1000. Dependency: `docs/proposals/rotating-address-labels.md`, §§1, 3 and 5, lines 107–126, 178–189 and 228–236; current `endpoint/src/engine/labelled.rs`, lines 123–149.

**Concrete failure:** create a notice in week W; a friend returns 29 days later, in roughly W+4. §9.1 derives the wrapper from the notice's creation week, whose secret the receiver has deleted. §9.6 instead says resend the same notice under the current hour. Deriving the label from the new envelope's week works for the existing receiver, but contradicts the notice-week requirement and §9.3's check. Keeping old secrets for 30 days would change an existing deletion/privacy rule.

**Must decide:** distinguish the signed notice's creation time from each transport envelope's time, and define the exact week/hour used for wrapping, acceptance and kind 3 forwarding. Preserve the stated 30-day reconnection behaviour without silently extending pair-secret retention. Add week-boundary and 29-day vectors.

### A5. Friend restoration lacks a complete session and acknowledgement state machine

**Location:** specification §§9.2–9.4 and 9.6, lines 556–577, 581–613 and 647–650. Dependency: `docs/android-endpoint-v1.md`, lines 230–255; current `endpoint/src/engine.rs`, lines 924–948 and 1275–1299.

**Concrete failure:** A and B both restore; A is the smaller identity. A receives B's notice and sends the bootstrap. B receives that bootstrap before A's notice. If B accepts it using its outstanding local notice's bundle, subsequently applying §9.4 literally retires that newly established session; A's eventual exact notice retry only resends kind 2. If B refuses early bootstraps, the specification must say how they are retried and when acceptance becomes possible. “Both sent notices at once” is not an observable network ordering rule.

Kind 2 has an exact layout and signature but no corresponding validation/application procedure: the required signer, outstanding digest/epoch match, hint installation, stale replies, crossed replies and whether it can end retries before a bootstrap succeeds are not specified. Nor is the private-key/replay-record lifetime of the purpose-3 bundle through 30 days of retries. Reusing the existing bootstrap rules does not fill these gaps: those rules assume an existing mutually confirmed pairing attempt and its saved phase.

**Must decide:** a transition table covering normal/returning peers, both identity orders, all notice/reply/bootstrap orderings, lost packets, replacement by a newer notice and restarts. Define the authoritative session, exact cached replies, pre-key retention, readiness and retry deadlines. Keep the new incoming session distinct from the session being retired. This is needed before promising exactly one usable session.

### A6. The old-phone notification path depends on hints that ordinary messages no longer carry

**Location:** specification §§11.1–11.3, lines 778–802; §§9.2 and 9.4, lines 568–569 and 600–610. Dependency: rotating labels §3, lines 189–190; current `endpoint/src/engine.rs`, lines 442–458; `endpoint/src/engine/labelled.rs`, lines 211–237.

**Concrete failure:** after a friend accepts a restore notice, the old phone sends ordinary chat. Its header carries a fresh random hint, not the retired receiver hint. The tombstone lookup in §11.2 cannot recognise it as specified. The shared pair secret still makes its rotating labels and outer wrappers recognisable; merely retiring a hint is not an admission boundary for that path. Deleting the old libsignal session may reject its inner ciphertext, but that is different from the claimed cheap unknown-hint rejection and does not supply the missing kind 3 trigger.

**Must decide:** how to recognise obsolete traffic under current labels without recreating a retired session or trial-decrypting unbounded traffic, and when/how to notify an honest old phone. Define kind 3 validation separately: verify the embedded notice under the local identity, bind its recipient to the wrapping contact, and apply specified epoch/freshness rules before locking. A valid embedded signature is a useful basis; the outer secret alone is not proof of a restore. Explicitly retain the limits for phones offline beyond the tombstone period, friends missing from the backup and groups whose new keys the old phone cannot receive.

### A7. Group return validity and conflict resolution do not fit the log's check/apply split yet

**Location:** specification §8, lines 484–498; §10.2, lines 679–690; §10.4, lines 738–740. Current `groups/src/state.rs`, lines 531–559, 650–686, 720–783 and 845–850.

**Concrete failure:** two `MemberReturn` events cite the same pre-restore heads, with epochs E and E+1. Both are greater than the last return in their causal history. If “last ... in the log” means arrival-time global state, their cached validity depends on insertion order. If it means the parents' state, both pass; a plain replacement in depth/hash order can let E overwrite E+1. Equal-epoch, different-bundle returns have no group-specific deterministic conflict rule. Applying a receiver's wall-clock two-day test as permanent event validity would also make identical logs derive differently across phones or over time.

A member who has since been removed can still sign against heads from when they were active. The parent's-membership check alone does not prove current eligibility. This does not by itself prove reactivation, but it disproves the text's explanation that their event must be invalid merely because they are now removed. Current `apply` records a warning for an inactive author; it does not universally skip their event.

**Must decide:** parent-relative validity, deterministic effective return selection, maximum epoch handling during apply, equal-epoch conflicts, and the boundary between temporary receive admission and timeless log validity. Require effective current membership before releasing keys. Specify membership-term boundaries and the treatment of a return concurrent with removal. Demonstrate identical results for every insertion order and for `insert_with_state` versus full replay.

### A8. Q4 can undo governance and cannot distinguish a hostile old phone

**Location:** specification §11.4, lines 819–833; owner acceptance, lines 1101–1102. Current `groups/src/state.rs`, lines 537–559, 767–781 and 1199–1203.

**Concrete failure:** backup heads H precede a valid `Leave` L by member M. M restores from that backup and signs return R with parents H. Under Q4, L is neither an ancestor nor a descendant of R, so it is ignored. M was active at H, so R passes the proposed parent check. This conflicts with “a member who left cannot return” and is more than losing a recent name edit or vote. Similar removal of a sponsor's admission or a decisive vote can leave other authors' descendant events relying on state which has disappeared. Their cached `check` results were computed before the later return; the proposal does not state whether those results are recalculated.

Also, a hostile old phone has the same identity private key. It can cite R as an ancestor, or author its own higher-epoch return, and then pass the ancestry test. Q4 blocks an unaware stale branch, not a key holder who has learnt the new log. The threat table's “unless Q4 ... yes” qualification understates that limit.

**Must decide:** which governance effects may be undone, whether leave/removal and admission remain authoritative, how dependent validity is recomputed, and how multiple returns are selected without circular rules. Revise the security claim to acknowledge that ancestry is not device authentication. Owner acceptance of losing just-before-move events does not supply all these semantics. This needs a reviewed governance specification, not an implementation guess.

### A9. Epoch-first ordering is not yet bound to the group wire formats or all key state

**Location:** specification §10.2, lines 689–699; §10.3, lines 717–732; §11, lines 782–783 and 816–818. Dependencies: group encryption §3.6, lines 586–654; current `endpoint/src/engine/group_keys.rs`, lines 181–265 and 461–518; `endpoint/src/pieces.rs`, lines 93–145.

**Concrete failure:** old phone held generation 100; restored phone starts generation 1 at epoch E. Existing `YGH1` carries only a generation number, and inbox installation also compares only that number. An implementation cannot distinguish the restored generation from a delayed old hand-over by merely changing a comparison expression. If it resets the high-water mark, old queued hand-overs may regain authority; if it keeps it, the new generation can be rejected. Existing duplicate records, acknowledgements and retained keys also use generation identities, and old keys are normally readable for 24 hours.

Q3 additionally requires every continuing sender to rotate when a return arrives. Their own device epochs do not change. The specification does not say how that return justifies their generation change, what evidence a hand-over carries, when old sessions are retired relative to the incoming catch-up session, or whether ordinary messages under pre-return retained generations remain acceptable. Thus “old messages arrive under an older epoch” is not yet a defined authenticated wire check.

**Must decide:** authenticated epoch fields/versioning and binding to the effective `MemberReturn`; all generation-indexed records, labels, inboxes and acknowledgements; old-epoch receive/retention rules; rotation evidence and scheduling; and precise preservation of the newly authenticated recovery session while retiring the old one. Epoch-first ordering is a useful direction, but these are protocol rules requiring review.

### A10. The expanded first catch-up payload changes both exposure and framing

**Location:** specification §10.2, lines 675–680; §10.3, lines 705–711. Dependency: group encryption §3.11, lines 992–1012 and 1064–1070. Current `endpoint/src/pieces.rs`, lines 301–337; `groups/src/event.rs`, lines 926–971.

**Concrete failure:** an attacker records the initial return set-up and later obtains the rendezvous receiver's retained catch-up private keys. The existing accepted exposure is only the sender's public bundle and heads. The added `MemberReturn` includes the restored member's **32-byte symmetric fallback inbox key** and signed group/identity/epoch relationship. The assertion that it “carries no key” is false. This exposes new traffic-recognition material to that later compromise, even though it does not directly disclose a sender key or message plaintext.

Appending the event to an existing `YGC1` is refused by its exact-length decoder. Under current event framing, a return with 16 parents is 2,451 bytes; the permitted first payload with 16 heads is 2,304 bytes. Together they already total 4,755 bytes before libsignal, the outer wrapper and extension framing. They cannot be treated as an unchanged 4,096-byte batched piece. This is an arithmetic incompatibility, not a measured ciphertext size.

**Must decide:** whether the extra compromise exposure is accepted, and specify an exact new payload format and carriage rule, including batching/single-envelope choice, bounds and handling before the full log is available. Review the composition and repeat the capture/deletion experiment with the added material. Do not claim the old restricted-payload rationale is unchanged.

### A11. The six-digit transfer code has an unaddressed active attack after QR capture

**Location:** specification §12.3, lines 888–909; §14, lines 1035–1037.

**Concrete failure:** an attacker photographs the QR, learns the PSK input, and can intercept/redirect the local connection. They complete one Noise session as initiator to the new phone and act as responder to the real old phone. After learning the new phone's code, they can vary their responder ephemeral key on the old-phone leg offline until its truncated handshake-hash code matches. Noise `NNpsk0` does not commit that responder key before seeing the initiator message. The stated three failed handshakes count online attempts, not this local search. Matching codes would let both users confirm while the attacker terminates both encrypted channels and reads the identity backup.

**Confidence:** high that the construction permits this search; its practical success within the QR lifetime was not benchmarked. It is roughly a one-million-candidate target search, rather than a claim of a demonstrated exploit. Even without searching, different handshake hashes do not guarantee different six-digit codes; collisions exist. The simple first-connection race without interception is mostly denial of service because the real old phone cannot finish its handshake, rather than reliably showing two comparable codes.

**Must decide:** a reviewed authentication/comparison protocol and an explicit security target for photographed QR contents plus an active local attacker. Do not improvise a fix in code or treat a full Noise channel-binding hash as automatically safe when shortened to six digits. [Noise §11.2](https://noiseprotocol.org/noise.html#channel-binding) describes the full hash's role; [RFC 6189 §4.4.1.1 and §7](https://www.rfc-editor.org/rfc/rfc6189.html) explains why commitments matter for short comparisons. Those sources support the distinction; the attack trace here is my analysis of this proposal.

### A12. Transfer commit and old-phone lock are not atomic across a lost final reply

**Location:** specification §12.3 step 5, lines 910–918; §14, lines 1040–1041; §7, lines 443–450.

**Concrete failure:** the new phone durably commits the imported identity, then the connection drops before `05` reaches the old phone. The specification both recognises this case and says failure before `05` means the new phone committed nothing. The latter is false. The old phone remains active; the notices may never reach it, especially with no available friends, an opted-out group, or the A6 notification failure. A new one-time attempt cannot simply repeat the import into the now non-empty new store.

**Must decide:** the durable states, idempotent status/recovery path and visible outcome for every boundary: before data, during data, after verification, after durable commit, after sending `05`, after receiving it, and during locking/restart. Specify whether eventual two-device overlap is accepted, and how the person resolves uncertainty. An acknowledgement cannot make two separated commits simultaneous. Do not promise that a dropped acknowledgement leaves both sides unchanged or that later notices always lock the old phone.

## (B) Build-stage work

### B1. Finish exact parsing and canonicality rules — stage 2, Engine

Specification §§3.2–3.5, 5.2 and 12.2, lines 107–216, 291–300 and 866–884. Correct the container cap conflict: §3.5 permits a 2,097,152-byte body plus 68 bytes, whereas §14 line 960 rejects a container above 2 MiB. The maximum body permitted by all current per-field maxima is actually 1,912,832 bytes after padding (all longest strings/references, 64 groups, eight rendezvous each); the inconsistent cap is still a protocol boundary for future versions/tests.

Specify checked integer arithmetic, overflow refusal for counters/epoch plus one, duplicate head handling and parent ordering, duplicate pins/mutes/tab references and their winner/refusal rules, Unicode control-character definition, pair-secret week bounds (including a future week), and a single 32/33-byte member-key conversion rule. A group rendezvous key is deliberately 33 bytes here; `MemberKey` in the existing group log is 32 bytes. Explicitly exclude the restoring identity from rendezvous choices, or define a group with no other usable rendezvous.

The check group's “first 20 bits” should give exact bit-to-symbol order and test vectors. It detects a bad code but cannot identify “group 7” as the erroneous group. Normalisation deliberately permits several textual spellings; canonicalise before checking/deriving, and reject non-alphabet symbols after normalisation. Define canonical base64url, accepted private IPv4/IPv6 ranges and scope handling, non-zero port, and the old phone's maximum QR lifetime check (the QR has expiry but no creation field). Apply transfer-specific details in stage 6. These are precise bounded format tasks, except where an A finding requires a design decision first.

### B2. Durable charges, caches and failure handling — stages 2 and 3

Specification §§8–9, lines 486–498 and 581–613. Move the attempt-budget check into the stated order before signature/bundle work, and specify a separate durable non-refundable charge, as group encryption §3.11 already requires. “Nothing is changed until all pass” must distinguish security state from rate counters. Bound future-notice queues, conflict records, kind 2/3 retries and repeated-notice reply amplification. Authenticate before raising conflict UI or recording an identity takeover allegation. Bound accepted-notice replay records and define expiry interactions with stored replies and pre-keys.

Exercise crash/failure injection through engine staging, encrypted snapshot/SQLCipher commit, notice jobs and file deletion. Reconcile §7's “no outbox” test with scheduling notices atomically at commit. The current `retire` operation removes the contact and identity pin; copying it without extracting the required retirement effects would also discard the restored friend. These mechanics must follow the A5 transition specification.

### B3. Android platform verification — stage 4, then stage 7

Specification §§5.1, 6 and 7. My documentation-based expectation is that eligible full-backup files can be restored during installation/setup before the first ordinary launch. Restore callbacks run app code; this is not a guarantee that no application initialisation has run. The default full-restore callback writes the destination file, while a custom callback can change how restoration is handled. That default is central to A2.

For Android 12+ with the corresponding target SDK, the XML encryption condition is on `cloud-backup`, rather than a per-file `requireFlags`. A custom full-backup agent can inspect `FullBackupDataOutput.getTransportFlags()`; “Yap cannot tell” is too broad for whether the current operation advertises encryption capability, although it still cannot prove remote completion. Android 9–11 already support legacy `requireFlags="clientSideEncryption"`; excluding Easy there is a permissible product restriction, but “cannot require” is an inaccurate rationale. Keep the chosen older-version exclusion unless separately changed. These points follow the official references linked in A2.

After A2 is resolved, test cloud encryption on/off, screen-lock removal/change, actual OEM/transport variants, API 26–27 legacy exclusions, API 28–30 exclusions, 31+ rules, custom-agent behaviour, measurement/preflight calls, process death and restore callbacks. Explicitly exclude device transfer; omitting its rules can enable default inclusion. Verify that neither engine secrets nor Arti/other device-local service state enters any permitted backup path. No Android build, XML experiment or real backup/restore was performed in this review.

### B4. Group recovery availability, admission and scale — stage 3, then stage 7

Specification §§3.3 and 10.3, lines 165–173 and 703–726. The 4-session allowance is **per sender identity on each receiving phone**, shared across groups, not a global limit of four destinations per day. A returning member can therefore contact 127 different peers in one group without waiting 32 days. A peer in several shared groups can hit its four-per-day allowance, and returning receivers also face the 64-attempts-per-hour phone-wide limit. Correct “may take a day” into a topology/load-dependent delay; retained replay lists and forged-attempt exhaustion have the existing documented failure modes.

Test a 128-member group, many shared groups, full replay stores, changed membership, missing parents, removed rendezvous members and every saved rendezvous having restored/replaced its bundle/inbox. The last case defeats the backup's assumption that a saved catch-up address is permanent; it must lead to an honest in-person recovery/failure path, not a guarantee of automatic recovery. Define how the returning store, which has no log, authenticates a full log from genesis, binds it to its saved heads, and enables normal operations only after current membership is established. Test that processing the return does not delete the very catch-up session needed for its answer. Test the in-person existing-member route in both pairing identity orders. A copied group ID alone still provides neither a valid member signature nor an inbox secret; no new unauthenticated PQ-work route should be introduced.

### B5. Fresh randomness, rollback boundaries and key identifiers — stages 2 and 3

Specification §§4 and 9.5, lines 248–250 and 615–637. Independent fresh key material on each restore is the right basis for avoiding restored ratchet streams. Reaccepting the same notice on a rolled-back friend opens a session with new initiator randomness; that act alone need not repeat a message key. It may still break liveness or create another session. Rolling back the friend's established session and replay records remains audit finding 4: the friend can resume an earlier sending chain and repeat keys. The global “no message key may ever repeat” claim therefore needs an explicit threat-model boundary; this feature does not solve arbitrary receiver rollback. Random nonces/keys also give negligible collision probability, not a mathematical impossibility.

Define what “new IDs ... never reused” means across independent restores that do not back up allocation counters. New random registration IDs are from a finite small domain; equality is possible and does not itself equal key reuse. Test different generated private key material and session identifiers, repeated/older restores, saved setup replay records and rollback before/after notice acceptance. A test cannot assert universally increasing epochs from stale backups under arbitrary clocks (A3).

### B6. Chosen-place durability and code lifecycle — stage 5

Specification §6.3, lines 393–411. Q7 has already selected a folder with two slots. Define provider-independent write/truncate behaviour, durable counters, slot selection after restart, same-counter ties and selecting among different identities. A read-back must compare the intended content/digest/backup ID, not merely accept any valid older ciphertext returned by a stale or hostile provider. Validity proves authenticity, not freshness. Keep the last verified slot while writing the other and test revoked permissions, provider disappearance, short writes and crash boundaries. How a person finds/opens both slots from a picked document must match the chosen folder/SAF permission model. This stage remains dependent on A1's key lifecycle.

### B7. Complete the threat model, test assertions and superseded wording — stages 1–7 as applicable

Specification §§13–17. Add every A finding's adverse trace as a required test or explicit limitation. Particularly add stale backup after leave/removal, concurrent returns in every arrival order, returns changing dependency validity, retained old-epoch traffic, 29-day rewrapping across weeks, early bootstrap, active interception after QR capture and loss after commit. Test bounded transfer TCP framing, exact Noise handshake lengths, sequence order/duplicates, cumulative size before allocation, timeout and cancellation: §12.3 names messages without a full phase/record table. A separate short TCP connection is feasible without editing mesh files, but this text alone cannot prove a future implementation leaves them unchanged.

Correct §14 line 987: the specified refusal is **backup creation ahead of reader time**, not a reader clock more than two days ahead of an old backup. Add memory limits for decoded photos to prevent an authenticated small compressed image causing excessive allocation when shown. Explain that restored verified marks are assertions recovered with the identity backup, rather than a new in-person verification. Backup holders can recognise pair traffic from the saved week onwards indefinitely; they can also recognise group catch-up traffic from the saved rendezvous inbox keys. Re-pairing is needed to replace a compromised pair secret. This metadata cost belongs next to Q1 and the backup threat table.

Update the approved answers into the main text at the chosen documentation stage; do not keep treating Q1–Q14 as unanswered. §3.1 says inbox keys are not backed up, but §3.3 does back up rendezvous fallback inbox keys. Say exactly whose keys are excluded. Its “no group cap today” statement is also stale: current `endpoint/src/engine/groups.rs`, lines 23–24, caps groups at 64. Treat old internet-relay credentials/route creation as obsolete requirements to reconcile with the current endpoint, not as a new relay feature. Local carrying-store backup exclusions remain necessary. Nothing here authorises another file edit during this review.

## (C) Acceptable as stated

- **C1.** §5.3, lines 309–324: HKDF-SHA256 extract-and-expand to 32 bytes is appropriate for a securely generated 300-bit input; Argon2id is unnecessary for that input, and user-selected passphrases would need a separately specified password KDF. [RFC 5869](https://www.rfc-editor.org/rfc/rfc5869.txt) defines this KDF and its input/salt/context roles.
- **C2.** §§3.5 and 5.3, lines 203–217 and 310–330: fresh 16-byte salt, fresh 24-byte XChaCha20-Poly1305 nonce and the complete 52-byte header in both AAD and HKDF info have no identified construction-level blocker; redundancy here is not a weakness, subject to A1's missing lifecycle.
- **C3.** §5.2, lines 291–300: the 20-bit checksum adds no secret entropy and presents no material guessing weakness for a random 300-bit code; it is typo detection, not authentication or error localisation.
- **C4.** §§3.2–3.5 and 9.2, lines 135–136, 175–217 and 535–569: declared lengths give 1,934, 133 and 1,939 notice bytes, a 52-byte header and 68-byte container overhead; bounded zero padding plus rejection of every trailing byte gives a unique padding length for a fixed preceding body.
- **C5.** §4, lines 221–246: restoring the identity key itself fits the present contact/member-key model; a signed device-key layer would be a different architecture, and full takeover by a readable-backup holder is correctly acknowledged.
- **C6.** §§9.1–9.3 and §16 Q1, lines 515–521, 539–551, 587–596 and 1099: the signed notice's domain, full fields and recipient binding prevent ordinary cross-contact forwarding/reflection when checked against the stored contact identity; Q1 is an accepted owner exception for addressing/wrapping secrets, not permission to back up libsignal ratchets or sessions.
- **C7.** §10.5, lines 744–770: a separate `BackupPolicy` event with GroupInfo's active-admin/collective authority and causal clash rule avoids unrelated name edits restoring the flag; its stated inability to erase old backups or control modified apps is appropriate.

## Answers to the ten requested checks

“Answered” means this report gives a judgement and any required next decision. It does not mean the design passed or was experimentally verified. All specification line numbers refer to `docs/proposals/profile-backup-spec-v1.md` at the revision above.

| Check | Coverage | Specification location | Answer |
| --- | --- | --- | --- |
| 1. Key, cipher, checksum, Easy plaintext | Answered | §§5–6, lines 254–400 | C1–C3 accept the basic sealed construction. A1 blocks unattended encryption; A2 blocks the Easy lifecycle as written. |
| 2. Exact bytes and parsing | Answered | §§3, 5.3, 9.2, 12.2, lines 107–217, 309–315, 535–577, 866–884 | Notice sizes and padding pass (C4). B1 lists remaining exact rules; A10 covers incompatible catch-up extension framing/size. |
| 3. Identity key versus device key | Answered | §4, lines 219–250 | C5: identity restoration fits current code; document takeover and identifier limits (B5). |
| 4. Epoch, signatures, pair secret, sessions, rollback | Answered | §§8–9, lines 460–651 | A3–A6 prevent the claimed complete reconnection guarantee. C6 accepts signature binding. B5 separates fresh restore randomness from unresolved receiver rollback. |
| 5. Groups and BackupPolicy | Answered | §10, lines 653–772 | A7–A10 block governance/key integration; B4 explains the actual session-budget scope. C7 accepts separate policy authority/clash direction. |
| 6. Old phone, kind 3, Q4 | Answered | §11, lines 774–833 | A6 and A8: obsolete hint trigger and incomplete governance rule; a hostile identity-key holder remains able to act. |
| 7. Phone to phone | Answered | §12, lines 835–921 | A11–A12 block authentication/failure guarantees; B7 identifies framing tests. A separate connection can avoid mesh changes, but no implementation was checked. |
| 8. Android flags and restore | Partly answered | §§5.1, 6–7, lines 254–282, 355–450 | Official documentation checked, A2/B3. Actual Android/OEM behaviour, XML and plaintext lifetime remain untested. |
| 9. Threat model and tests | Answered | §§13–14, lines 923–1048 | B5/B7 and all A failure cases supply missing limits and tests; several absolute assertions need correction. |
| 10. Earlier owner decisions, one device, Q1 | Answered | §§2, 15–16, lines 52–77, 1050–1116 | Q1–Q14 already accepted. C5/C6 accept identity and pair-secret scope; A3/A8/A12 require an honest eventual-cutover definition. Easy remains in scope; old relay requirements are obsolete. |

## Verification limits

Read in full: the review request, profile-backup specification, profile-backup plan, root `AGENTS.md`, `docs/ARCHITECTURE.md`, `docs/SECURITY.md`, `docs/android-endpoint-v1.md` and the short 25 November review record. Read group encryption only in the requested §§3.2, 3.3, 3.4, 3.6, 3.8 and 3.11, plus §3.7 where the return text depends on it. Read encrypted pairing §§1–3; rotating labels §§1, 3 and 5; GROUP_MECHANICS §§2a, 2c, 5 and 6. Heading searches in those files were used to locate the sections. Other proposals were not read in full.

Read `groups/src/lib.rs`, `groups/src/keys.rs`, `endpoint/src/store.rs` and `endpoint/src/labels.rs` in full. Other Rust files fingerprinted below were read/search-traced only in the relevant areas: canonical event framing, insertion/parent validation, deterministic replay, check/apply, identity widths, retirement, labelled routing, catch-up admission/session records, inbox installation, hand-over fields and YGK1 validation. **Neither `groups/src/` nor `endpoint/src/` was read in full.** No claim about complete implementation correctness follows from those excerpts.

Ran only read-only inspection commands and in-memory PowerShell arithmetic, plus the report write and its checks. Arithmetic recomputed all three YNP1 sizes, YBS1 overhead, maximum body size, first-payload/event sizes, and simple clock/week counterexamples. Group ordering, Q4, session races, transfer commit and QR-capture attacks were traced analytically; they were not executed as protocol tests. `rg` was unavailable, so PowerShell searches were used. No dependency installation, test build, Cargo/Gradle test, Android build, real backup/restore, interoperability test, fuzzing, radio/physical multi-hop validation, real-phone experiment or attack benchmark was run. No scratch or generated test file was created.

Official web material was checked on 7 December 2026 only for the depended-on Android and cryptographic claims: the Android Auto Backup and API pages linked above; Noise's published protocol/PSK/channel-binding sections; RFC 5869; and RFC 6189's commitment/SAS discussion. These are external documentation checks, not Android results or an independent review of libsignal/Noise/XChaCha implementations. The SHA-256 manifest below fingerprints local file bytes, including partially read files and loaded review/writing instructions; live web pages were not saved as local files or byte-for-byte archives. The diff-review skill was read for applicability but not used: this is a specification review, not a branch diff review, and no sub-agents were used.

## SHA-256 fingerprints of local files read

Hashes cover complete on-disk file bytes, even where only selected sections were read. They identify the inputs, not the review report itself.

| File | SHA-256 |
| --- | --- |
| `AGENTS.md` | `cae7ff8069fa9c5f97dc043a29f2a955db5ca7683270073f2a00dab97007137d` |
| `C:/Users/ieman/.codex/skills/code-review/SKILL.md` | `36847f010579f3bccd54c49793e1fd043f10cc49b4607bac5a3067522e528b91` |
| `C:/Users/ieman/.codex/skills/information-hierarchy/SKILL.md` | `23c03a1cf0b21166a8e7d96c9bf6649a2423355a4f3f9001165bb7439a1d730a` |
| `C:/Users/ieman/.codex/skills/intent-modeling/SKILL.md` | `2d4c48448b98b99e8ac06cfa7080cdbd6c3a6a9717bbb1783e1e1b048fb26418` |
| `C:/Users/ieman/.codex/skills/llm-writing/SKILL.md` | `c946468888ac84c18a92d912098fdcfe24fd4596f2ee547b8e278756ea92a31c` |
| `C:/Users/ieman/.codex/skills/md-validation/SKILL.md` | `e7f941adda9c04845d388b29291b74d1332f06d77a51af18c08d3070ed3c1327` |
| `docs/android-endpoint-v1.md` | `021a27478f39b7b86a0537cebd48d6bd91688c96e49bc16abcebf293439055da` |
| `docs/ARCHITECTURE.md` | `3b9075c6b6e298f83d02134ed2c1f414a4868aa0bfe4feba08ba80c70fdb185a` |
| `docs/audit/2026-11-25-security-audit.md` | `b785439103e02d63c134ff7d3ae4da20a49ce3fbda75ab142cfb2b63399256bf` |
| `docs/audit/2026-12-03-profile-backup-v1-review-request.md` | `fd5a0730885393ace0610cf82d3122ee0d1cfcd3218723b1f07455bf72d5fcc8` |
| `docs/GROUP_MECHANICS.md` | `0ce6267b5303378970f10f51429639d3653963dadda409dc01179ed0188ff4b3` |
| `docs/proposals/encrypted-pairing.md` | `0de581bdc3fc5917d15b01e6ffacf2d5d7a7a8d813605bb1d4d5da765f0015c1` |
| `docs/proposals/group-encryption-v1.md` | `872669886301c4e8fbb96c2794c2d8d27e0dfa0d7572ae90a3242c3acf8ff539` |
| `docs/proposals/profile-backup-spec-v1.md` | `ad52fa418695d1926d8ad5aab394384b7e651ef1c7e3579e0fab1ca1f4aeb6b9` |
| `docs/proposals/profile-backup-v1.md` | `688f8aa353a1132c82e829afe33966f2711b9b001d563d77ff7594cd2f4f16af` |
| `docs/proposals/rotating-address-labels.md` | `51fa05d106c0f9977354e79c8ce475c6540b3ea558e7e4bfaaf2d8f1dfe68427` |
| `docs/SECURITY.md` | `dd3fa7a8af233c5cb3cec08ec67287562b8ba092ec5fc765c67b8a164db54fe9` |
| `endpoint/src/attachments.rs` | `06c6ccf7fe16dd17e4c3655d96a20e975044b5f806a4961400b316058af3510c` |
| `endpoint/src/bytes.rs` | `dbe4d4cd2578bd535506157b71b2388122bf7c785230ea86ec61d06366467bce` |
| `endpoint/src/carrying.rs` | `05d5890cd97047dd709a56bfb5c0b1875f2b779824b03b4174e9de893aaa55a8` |
| `endpoint/src/engine.rs` | `1877ad98ace799a0905da7710bb219df85be4dcbce39dcf3db073aab9846622e` |
| `endpoint/src/engine/authoring.rs` | `fc55bf662edc14cc39df36f032df5e6f8af26e6064c270bf9c85a99650608ea4` |
| `endpoint/src/engine/catchup.rs` | `0d08c8ce6c10d3fa374e22839e6b095fd43c7314119549c2945a65ea06949c44` |
| `endpoint/src/engine/friends.rs` | `a67b8734486860248f99443250c934f2cfbe98bc95820cad094d1aabf02cb13d` |
| `endpoint/src/engine/group_info.rs` | `69b722f300e89bf208c01695f71328c5e9733eb36e7587a4871fd62374ae0adf` |
| `endpoint/src/engine/group_keys.rs` | `fc8a9f43bca034bcae1da8aab8650d5e9c6e106062a93a7bfe2c95e9acc3386f` |
| `endpoint/src/engine/groups.rs` | `75cb80f5cb497f5abc63b801bc70665dc1024be578645d5a7fa4f8b559f427f4` |
| `endpoint/src/engine/labelled.rs` | `52dd48c9dec52e6d5c82cf85050d8fa8a7b269ff6bc03084e91ed97457743a3a` |
| `endpoint/src/engine/pair_ops.rs` | `52c556827c9e76465dbe07cae45c7c0e1bc62169af3f820430a74b4f72053602` |
| `endpoint/src/engine/removals.rs` | `f4912be2adc13b7e5d003985bee158a1bb8d3687d6005d832161e62f28a153a4` |
| `endpoint/src/extras.rs` | `0e4f40400b350e2d7e42e9b0c81421054f2fd87644e4c0655fda66e3fc287f0e` |
| `endpoint/src/labels.rs` | `dc6c9d95ab990f5effcbaf80f23fb8fe365eaefc2db2839c4bdb7d9bb3cbf25b` |
| `endpoint/src/lib.rs` | `fa43090faca1228115485fcc9c1e483339b840ab96e39a8bb5cae14653e61271` |
| `endpoint/src/mesh.rs` | `f7f504236094a17f6041d93578dd04158a5507a788ae0a3335bd65a022eca55b` |
| `endpoint/src/noise_link.rs` | `9bc5f14581054aaca76327c290acbac3b9751bbb58252a6ff2b3e13e43c39646` |
| `endpoint/src/offers.rs` | `2312a79df3158e05ef82b6d8f0e7779ed9940333293fca9336b656851c551879` |
| `endpoint/src/pair_link.rs` | `83c0b02b1dae7322392c27c42ba0be5e3c4c4edab2d7243e584c5f34271b8f5e` |
| `endpoint/src/pairing.rs` | `612f2dabb746b73098832c2bf12f3abfeba81cfeae73d604199bbf70f223561a` |
| `endpoint/src/pieces.rs` | `1643d348a358b01bb3e4d0a751495063b8d03ac90ad7bb787715d851a568cd8b` |
| `endpoint/src/seen.rs` | `869883e77fc1a9c9f245f57830d073479043c5252e33214c1e36a505ab25d693` |
| `endpoint/src/store.rs` | `c4dace13161ee25bbac5c4a5b65a11cccff95f11dcdf3640b43093c38b694cfb` |
| `endpoint/src/vault.rs` | `d7fe616a4d6e37eafc8b424b097792207d82fc0e18ffa05868f6a470f8bbcf48` |
| `endpoint/src/ygk1.rs` | `ef5247e1deefd1f1af28e3e04ebef22a7455542c600fb0c40112fe1d200df9a1` |
| `groups/src/activity.rs` | `70839b92c7c19054fdb0903e3bf3ca7a0608fe440437f933795303ca29142264` |
| `groups/src/age.rs` | `900a4c7a57454dac70e431291a7fd2780c7e91cf1aa4bb52b70ecf89e1b27761` |
| `groups/src/error.rs` | `40a3abbaa36120e2959bbeaf4ab901f4ac307f4957577c2ad94167078874ffa8` |
| `groups/src/event.rs` | `ed1f775b796528bff95d73f08da2823f480b66f02333a3bf2b10ec18055b2679` |
| `groups/src/founding.rs` | `2d3fddacd2da1f2660a15d8fb7c8bac0cc3f8694e21099e3d47e2fa3affd2b6f` |
| `groups/src/keys.rs` | `e5173e73f5bcaed6402d8a8a782485aa943c23ceb44a990b8a8f666d77d9124f` |
| `groups/src/lib.rs` | `1ee0c50f07467692665a563c9cd6a96b1e9ae031a88a95ca5e1d663f6d0883e2` |
| `groups/src/password.rs` | `eb81bbd7675a1e210e6332f67cdfe347388724da17f9e0ef301ab522d0e48995` |
| `groups/src/retained.rs` | `165aacca23d460ed1426de159ad300bbe7a5bdd735a9594451cdba9fa2377706` |
| `groups/src/scramble.rs` | `80ddf57d1cc71207e43aad29bce50e10ceeb16771c3ce150c470a93c1b4939d6` |
| `groups/src/state.rs` | `5d4dd8d543a1c7774dda0622a1985471473038aa8270a0ee8af541b2ded90828` |
| `groups/src/wire.rs` | `674d2aede24e9391a665db750a79638bb545782ba5e59b9eced789066dc490b7` |

# Response to the Codex review of the profile backup specification v1

**Author:** Claude, 7 December 2026 (an AI model, not an independent reviewer).
**Responds to:** [2026-12-03-profile-backup-v1-review.md](2026-12-03-profile-backup-v1-review.md), on the
request in [2026-12-03-profile-backup-v1-review-request.md](2026-12-03-profile-backup-v1-review-request.md).
**Changes:** [profile-backup-spec-v1.md](../proposals/profile-backup-spec-v1.md), revised as version 1.1.
**Status:** Every blocker (A1 to A12) is accepted. Seven are answered by rule changes in the specification.
Five need an owner decision (A1, A2, A8, A11 and A12), shown below and left open as Q15 to Q19 in the
specification. Nothing here has been built, run on a phone, audited or shown to be secure. The v1.1
changes are Claude's own and **need a second review**. The specification must not be implemented
until the owner has answered Q15 to Q19 and that review is done.

Finding numbers are Codex's. Owner decisions already made on 7 December 2026 are taken as given: Easy
stays in scope; one outside review was done; friends are added only in person (a restore must never
enable remote adding); messages, attachments and ratchet state are not backed up in version 1; there
is no iPhone version.

## For the owner

Five questions. Plain words; my pick is marked **Recommended**. On 7 December 2026 the owner accepted all five recommended answers (Q15–Q19, option 1 each).

**1. Automatic backups with a recovery code (Strict and "a place you choose").** The code is shown once and
thrown away, so Yap cannot make the next backup by itself. The "secure vault" below is the phone's own
locked storage, the same place that keeps your identity.
- A. Yap keeps a key made from the code in the secure vault, so backups carry on by themselves. Someone who
  pulls it out of an unlocked phone could open your old cloud copies, but they would already hold your identity.
- B. Yap keeps nothing and asks you to type the code each time. Safer, but no automatic backups.
- **Recommended: A.**

**2. Easy backup needs a readable file for a few seconds.** Android can only back up a file, and Easy has no
password of its own. So your identity sits unprotected in a file while Android takes it, then Yap deletes it.
If Yap is killed in that moment, the file can stay until Yap next opens, and traces may remain in the phone's
storage.
- A. Allow it, with safeguards: delete straight away, delete again at every start, never write a file
  when restoring, and say plainly on the screen what can linger.
- B. Hold Easy back until tests on your phone show a way without a readable file. Strict and "a place" ship first.
- **Recommended: A.**

**3. Group rule Q4 (ignore what an old phone does after you move).** The reviewer showed it can undo someone
leaving a group, and it cannot stop a thief who has your key anyway.
- A. Drop it from version 1. Moving phones never changes who is in a group.
- B. Keep a smaller version, but wait until a new group rule is written and reviewed.
- **Recommended: A.** The reviewer wants the effects written down before anything is built, which is what B
  would need.

**4. Phone-to-phone move: checking it is the right phone.** The six-digit check can be forced by someone who
photographed the code on screen.
- A. A second scan: the old phone shows a code and the new phone scans it. No one compares numbers.
- B. A 24-digit number to compare by eye.
- C. Keep six digits (not advised).
- **Recommended: A.** The reviewer gave no preference, but said six digits alone are not safe.

**5. A move cut off at the last second.** The new phone may have saved everything while the old phone never
heard. Both could work for a while.
- A. The old phone keeps working until it hears, or you tell it "It worked".
- B. The old phone locks as soon as it has sent everything. Risk: it locks even if the new phone failed.
- **Recommended: A.**

## Summary

| # | Blocker | Outcome |
| --- | --- | --- |
| A1 | No key for later encrypted backups | **Owner decision** (Q15) |
| A2 | Easy's plaintext lifecycle and XML claim | Rule changed (XML, restore, agent gate); **owner decision** on the short-lived file (Q16) |
| A3 | Epoch does not order stale backups or clocks | Rule changed |
| A4 | Notice resend against weekly key deletion | Rule changed |
| A5 | No friend session state machine | Rule changed |
| A6 | Old-phone notification relies on hints | Rule changed |
| A7 | Group return validity and conflicts | Rule changed |
| A8 | Q4 can undo governance | **Owner decision** (Q17), with a rule change that makes returns inert for membership |
| A9 | Epoch-first ordering not in the wire formats | Rule changed (needs the second review) |
| A10 | First catch-up payload | Rule changed |
| A11 | Six-digit code and QR capture | **Owner decision** (Q18) |
| A12 | Transfer commit and old-phone lock | Rule changed (states); **owner decision** on the in-doubt default (Q19) |

B1 to B7 are placed in the specification's order of work (section 17). C1 to C7 are accepted as stated.

## Checked against the repository

- The review's file and line references were read against the specification as it stood. The stale claims
  it names are corrected in v1.1: the `requireFlags` XML claim, the 2 MiB container cap, the group cap
  ("no group cap today", while `endpoint/src/engine/groups.rs` caps groups at 64), the statement that inbox
  keys are not backed up (rendezvous fallback inbox keys are), the reversed clock test in the section 14 test
  list, the "about 1.9 KB" size of a return, and the old internet-relay wording.
- I did not rerun the review's arithmetic with code. I used its figures (2,451-byte return, 2,304-byte
  first payload, 4,755 total). No Rust, Android or Gradle test was run for this response.
- No code was written or changed. Only two documents are touched: the specification and this response.

## Each blocker

### A1. Later encrypted backups have no stated source of key material

**The problem.** The recovery code is shown once and discarded. Every later backup needs a fresh salt, so
a key derived from the code. Nothing keeps the code or a secret to derive from. So the daily rewrite of a
place, Strict's rewrites after a new friend, and the read-back that proves each write cannot work.
Keeping the previous container's key would not help, because each key is tied to its own salt and header.

**Answer: OWNER DECISION (Q15).** This is a real choice about what Yap stores and what automatic means.

- **Option 1: keep a derived key.** Use HKDF-SHA256 twice: once from the code to make a `root` key, and
  again from `root`, the container's salt and the header to make each container key. Keep `root`, not the
  code, in the engine's Keystore-protected store. Only existing parts are used. Cost: whoever pulls `root`
  from an unlocked or imaged phone can open old cloud copies, but they already hold the identity from
  that phone. "Yap never stores the code" stays true; Yap does store a key made from it, and the screens
  say so. A restore never carries `root` across, so the backup setting is Off on the new phone.
- **Option 2: ask for the code at each backup.** Nothing kept. The daily automatic write is dropped.
  Backups are as fresh as the last time the person typed the code.
- **Recommendation: option 1.** It keeps the plan's promise of automatic backups. The review stated no
  preference. Either way the arrangement is new and goes to the reviewer. Spec: sections 5.2, 5.3.1, 6.3.

### A2. Easy's encryption gate and plaintext lifecycle

**The problem.** A readable identity file written for the backup stays behind if the process dies before it
is deleted, because a `finally` block does not run. The restore default writes a readable file and leaves
it until first launch. The cache path differs from the path the XML includes, and files in excluded
directories are not exported. The XML claim is also wrong: `requireFlags` is the older per-file mechanism,
and Android 12 and later put an encryption condition on the whole cloud section.

**Answer: rule changes, plus one owner decision (Q16).**

Rule changes (spec sections 5.1, 6.1, 7):
- The XML is described correctly. Easy is limited to Android 12 and later as a product choice, not because
  the older flag cannot be required.
- The gate moves into a custom backup agent. It reads the transport flags and creates the Easy body only
  when client-side encryption is advertised and the run is not a device-to-device transfer. The XML for
  device transfer is written out and excludes everything.
- Restore: the agent does not use the default callback. It hands the bytes to the engine, which validates
  and keeps them as a pending restore in Keystore-protected storage, only into an empty store. First
  launch asks; refusing deletes it; an unanswered one is deleted after 14 days. No readable file is written.
  If a real phone shows this cannot run early enough, Easy is not offered.

**Owner decision (Q16): the short-lived file.** The idea of encrypting inside the engine before handing the
file over does not work for Easy. The new phone has nothing to open it with: a Keystore key does not move,
and Easy has no code. So the file has to exist readable for the length of a backup run.
- **Option 1: allow it with safeguards.** The file lives only inside the backup call, is deleted in `finally`
  and again by a sweep at every start. A process killed mid-run leaves it until Yap next starts. Flash
  storage may keep traces. The screen says so. Easy stays in scope.
- **Option 2: hold Easy back** until real phones show a route without a readable file. Strict and a place
  ship first.
- **Recommendation: option 1.** The reviewer set no preference: they asked for the lifecycle to be stated
  and "a standing readable file" not to be silently approved. Nothing here approves a standing file.
  Spec: sections 5.1, 6.2, 7; build task B3.

### A3. The epoch rule does not give the claimed ordering

**The problem.** The epoch is a time stamp in seconds, bounded against the receiver's own clock. If P1
restores at a time the friend records, and P2 restores the same backup with a slower clock, P2's epoch is
lower and is refused. A fast clock can block a later restore for almost two days. Two restores in one
second can leave different receivers holding different first notices.

**Answer: rule changed.** The epoch rule stays, but the claims are cut back (spec section 8):
- It is a time-ordered label, not a global counter or rollback authority. "An early clock is harmless" and
  "the next epoch always rises" are withdrawn.
- A refused honest restore recovers in person. The friend's row shows "Scan to reconnect" after the 30 days of
  retries. Re-pairing replaces the contact, clears `seen_epoch`, and a notice created before the new
  pairing is refused, so an old notice cannot be replayed.
- Equal epochs with different notices are shown only after the signature has verified, and are a decision
  for that receiver alone. The next restore or move, with a higher epoch, settles it wherever it reaches.
- Held future notices are limited: passed every check except time, at most 2 per contact, rechecked at start
  and when the clock moves, dropped after 30 days.
- "One device" means the notice with the highest accepted epoch at each receiver. Receivers can disagree
  for a time. Epoch overflow refuses the restore.

### A4. Notice resend disagrees with weekly key deletion

**The problem.** The notice's label was derived from the week it was created. A friend who returns 29 days
later has deleted that week's secret and cannot open the resend. Keeping old secrets would change the
privacy rule.

**Answer: rule changed.** Two times are kept apart (spec sections 9.1, 9.3, 9.6). The signed `created` time
never changes and drives the 30-day check. Each envelope is wrapped under the pair secret's week and hour at
the moment it is sent, and is opened under the receiver's current or previous week. Kind 3 is wrapped the
same way by the friend when it is sent. The restored phone steps its pair secret forward first, at most 520
steps. Pair-secret retention is unchanged. Week-boundary and 29-day vectors are added to the tests.

### A5. No complete session and acknowledgement state machine

**The problem.** If both phones restore, A's bootstrap can reach B before A's notice does. Whether B
accepts it, and whether applying A's notice then retires the session just made, is undefined. Kind 2 has a
layout but no checks. Nobody said how long the private half of the notice's bundle lasts.

**Answer: rule changed.** A new section 9.4 gives a seventeen-row transition table: both identity orders,
every order of notice, reply and bootstrap, loss, replacement, deadline and restart. Key points:
- Sessions are **tagged** with the notice they came from. Retirement removes only older or untagged
  sessions, never the one just built.
- One side opens each session: the friend when one restored, the smaller identity key when both did. The
  larger waits 24 hours for the bootstrap, then opens itself. That race is the only case where two sessions
  can briefly exist, and the smaller's wins.
- A bootstrap built on this phone's own outstanding bundle is accepted, even if it arrives before the peer's
  notice or the kind 2.
- Kind 2 checks are written out (signer, digest, epoch, window). A reply never makes a contact ready.
- Pre-key private keys are kept for 30 days from `created`, or until superseded. Replies are re-sent at most
  once an hour.
- Build task B2 covers failure injection and the extraction of the retirement effects without removing the
  restored friend.

### A6. The old-phone path depends on hints ordinary messages do not carry

**The problem.** After a friend moves on, the old phone's ordinary chat carries a fresh random hint, so a
tombstone lookup by retired hint never matches. The old phone still shares the pair secret, so its messages
still pass the outer layer. Nothing triggers kind 3, and kind 3's own checks were not defined.

**Answer: rule changed** (spec section 11.2).
- A friend keeps a 30-day tombstone per contact. A message that passes the outer layer for such a contact is
  tried against the **one** current session. It never creates a session. Failure counts as obsolete traffic,
  limited to 8 failed trials per contact per hour, charged before the work.
- A failure may send one kind 3 per contact per 24 hours.
- Kind 3 is checked in full: the embedded notice's recipient equals the contact that wrapped it, its
  signature verifies under the phone's own identity key, the epoch is greater, `created` is in the window,
  and 4 attempts per contact per day are charged first. The outer secret alone is not proof.
- Stated limits: a phone offline past the tombstone, friends missing from the backup, groups whose new keys
  it cannot receive.

### A7. Group return validity and conflict resolution do not fit check and apply

**The problem.** Two returns by one member with different epochs, citing the same parents, are both valid
in one reading and order-dependent in another. A plain replacement can let the lower epoch overwrite the
higher. A wall-clock test inside validity would make identical logs derive differently over time. An author
who was active at the cited parents but has since been removed can still sign.

**Answer: rule changed** (spec section 10.2).
- Validity is parent-relative and has no clock. It looks at the author at the event's parents and at the bundle.
- The effective return is the valid one with the highest epoch, ties to the lowest event hash. It depends
  only on the set of events, not arrival order. Tests compare every insertion order and `insert_with_state`
  against full replay.
- The two-day clock rule is a temporary admission rule for acting now. A held event is neither invalid nor lost.
- A return changes only address material and the recorded epoch. It never changes membership or any other
  governance state, so there is no dependent validity to recompute.
- Before releasing keys the receiver requires the member to be **currently** active. A return concurrent with a
  removal is stored and does nothing.

### A8. Q4 can undo governance and cannot tell a hostile old phone apart

**The problem.** Backup heads H, then a valid leave L. The member restores from the backup and signs a return
with parents H. L is neither ancestor nor descendant, so Q4 ignores it, and the member is back. A hostile old
phone holds the same key and can cite the return as an ancestor, so Q4 stops only an unaware branch.

**Answer: OWNER DECISION (Q17), and a rule change either way.** The rule change (spec section 10.2) makes
returns inert for membership, which already stops the leave being undone. For Q4 itself:
- **Option 1: drop Q4 from version 1.** Nothing is ignored for being made on an old phone. An honest old
  phone locks when it hears of the move. A hostile one is a stolen identity (spec section 13).
- **Option 2: keep a narrowed Q4**, and hold the feature until a governance specification says which effects
  may be undone. That specification does not exist and I will not invent one.
- **Recommendation: option 1.** The reviewer's preference was not stated as a choice, but their finding is
  that Q4 as written needs "a reviewed governance specification, not an implementation guess". The threat
  table now says plainly that ancestry is not device authentication.

### A9. Epoch-first ordering is not bound to the group wire formats

**The problem.** The hand-over (`YGH1`) carries only a generation number. A restored phone starting again at
generation 1 cannot be told apart from a delayed old hand-over. Resetting the high-water mark lets old
queued hand-overs regain authority. Keeping it rejects the new phone. Records, labels and acknowledgements
are also keyed by generation, and nothing says how a return justifies other members rotating.

**Answer: rule changed, for the second review** (spec section 10.2). A hand-over version 2 (`YGH2`) adds an
8-byte epoch inside the already-authenticated body; `YGH1` reads as epoch 0. Ordering is `(epoch, generation)`
as a pair, never reset. Records indexed by generation become indexed by the pair. Hand-overs below the
effective return's epoch are refused, and ones above are held for at most 24 hours. After a return is applied,
messages from that member under a lower epoch are refused at once. Continuing members rotate when they apply
another member's effective return, on the removal schedule, with the signed return as evidence. The new
catch-up session is made and its answer decrypted before the older session is retired. These are protocol
rules, flagged as needing review. Tests cover a delayed old hand-over after a return.

### A10. The expanded first catch-up payload

**The problem.** The return event holds a 32-byte inbox key, so "it carries no key" was false. It would add
traffic-recognition material to what a later compromise of a rendezvous member's retained keys reveals. It
also does not fit: the first-payload decoder refuses extra bytes, and the 2,451-byte return plus the 2,304-byte
payload make 4,755 bytes, over a 4,096-byte piece.

**Answer: rule changed** (spec section 10.3). The first payload stays exactly as today. The return is sent
afterwards as an ordinary log piece over the established session, so the inbox key travels only inside it.
The accepted exposure is unchanged, and no new framing is needed. The capture-and-deletion experiment is
repeated against this flow in build task B4. The "about 1.9 KB" figure is corrected to 2,451 bytes.

### A11. The six-digit transfer code has an unaddressed active attack

**The problem.** Someone who photographed the QR can connect to the new phone, act as the real old phone's
counterpart, and try different ephemeral keys offline until their six digits match (about a million tries).
The three-failure limit counts only online attempts. Matching codes would let both people confirm while the
attacker reads the backup. Different hashes can also collide at six digits.

**Answer: OWNER DECISION (Q18).** The six-digit code is withdrawn. The reviewer says not to improvise a fix
or assume a shortened hash is safe. These use only parts already in the plan:
- **Option 1: a second scan.** Both phones derive a full 32-byte confirmation value from the handshake hash
  with HKDF-SHA256. The old phone shows it as a QR, the new phone scans it, and a mismatch aborts. To pass, the
  attacker would need the same 256-bit hash on both legs, meaning no interposing at all.
- **Option 2: a 24-digit number** (about 80 bits) compared by eye. No extra scan, but people compare long
  numbers poorly.
- **Option 3: keep six digits.** Not recommended; the trace applies.
- **Recommendation: option 1.** The reviewer stated no preference. Their sources distinguish a full hash from
  a short comparison and ask for commitments for short ones. Whichever is chosen goes to review before it is built.
  Spec section 12.3.

### A12. Transfer commit and old-phone lock are not atomic across a lost final reply

**The problem.** The new phone can commit and then lose the link before the "committed" message reaches the
old phone. The text said the new phone "has committed nothing" in that case, which is false. The old phone
stays active, notices may not reach it, and a retry cannot import into a store that is no longer empty.

**Answer: rule changed, with one owner decision (Q19).** Spec section 12.3 now has a durable-state table for
every boundary: before data, during data, after verification, after commit, after `05` sent, after received,
and on restart. Points:
- The old phone writes `transfer_pending` durably when it sends the end message, and `moved` before the screen
  changes.
- The new phone's notices are scheduled in the same transaction as the commit and start at once, so a friend
  or group can lock the old phone even if the direct link is gone.
- After a lost `05`, the old phone shows "Didn't hear back", with "It worked: lock this phone" and "It didn't:
  keep using this phone". A second transfer into a non-empty phone is refused.
- Brief two-phone overlap is stated as accepted. An acknowledgement cannot make two commits simultaneous.

**Owner decision (Q19): the default while in doubt.**
- **Option 1: the old phone stays active** until it hears or the person taps. Risk: two phones briefly hold
  the identity.
- **Option 2: it locks as soon as it has sent everything.** Risk: if the new phone failed, the person has
  no working phone.
- **Recommendation: option 1.** The reviewer asked for the overlap to be decided and explained, not for a
  particular answer.

## Build-stage items and acceptable findings

| Item | Where it went |
| --- | --- |
| B1 Exact parsing and canonical rules | Spec section 3 corrected (container cap, 33/32-byte key, rendezvous exclusion); the rest listed under stage 2 and stage 6 |
| B2 Durable charges, caches, failure injection | Spec section 9.3 step 7 reordered; list under stage 2 |
| B3 Android platform verification | Stage 4; no Android result exists |
| B4 Group availability, admission and scale | Spec section 10.3 corrected; tests under stage 3 and stage 7 |
| B5 Randomness, rollback, key identifiers | Spec section 2 rule 3 bounded; tests under stage 2 |
| B6 Chosen-place durability | Spec section 6.3 rules; stage 5, dependent on Q15 |
| B7 Threat model, tests, superseded wording | Spec sections 13 and 14 updated; remaining work under stage 7 |
| C1 to C7 | Accepted as stated; nothing changed |

## What this response does not do

- It does not make anything secure, reviewed or built. It is documents only.
- It does not decide Q15 to Q19. The recommendations are Claude's, and "reviewer's preference" is said only where
  the review states one (it did not for any of the five).
- It does not touch protected code, the manifest or the XML.
- The changed sections are new constructions from existing parts (HKDF-SHA256, XChaCha20-Poly1305, identity signatures,
  Android Keystore, Noise `NNpsk0`) and need the second review before anything is built.

## Second response (v1.2, 7 December 2026)

This answers [Codex's check of v1.1](2026-12-07-profile-backup-v1.1-check.md), which kept four blockers (A5, A7, A9
and A11) and resolved the rest. The owner chose option 1 for Q15 to Q19. The specification is now version 1.2
([profile-backup-spec-v1.md](../proposals/profile-backup-spec-v1.md)); each changed passage is marked "Changed in
v1.2 (7 December 2026, answering check A#)". Everything below is a proposal from Claude. It needs a third review. Nothing
has been built, tested on a phone, audited or shown to be secure.

- **A5, late replies.** A valid kind 2 can now only lift a contact from `notice_sent` to `awaiting_bootstrap`. In any
  other state (`bootstrapping`, `ready`, a duplicate, after the deadline) it changes nothing, keeps the hint already in
  use, and only stops retries. The 30-day deadline never applies to a contact that is `ready`, and it re-reads the
  state inside its own transaction, so a late reply cannot expire a working exchange. New transition rows 4a to 4d, 18 and
  19 (sections 9.2 and 9.4).
- **A7, membership terms.** A return only counts inside the member's current stay in the group. The stay is
  identified by the hash of the event that admitted them (the `joined_at` the group state already records), taken at the return's
  parents. A return from an earlier stay is stored and ignored, so a higher-numbered return from before a leave or
  removal cannot win again after re-admission. No new log event is needed (section 10.2).
- **A9, hand-overs tied to the return.** A `YGH2` hand-over now names the exact return (its event hash) inside the
  authenticated body, besides the epoch. A receiver accepts it only if that return is valid, from the current stay,
  and the effective one for that receiver. Marks are kept per return, so a hand-over for the losing return of an
  equal-epoch tie is refused and cannot move the winner's mark. If the effective return changes, the signed returns in
  the log are the evidence: the receiver swaps address material, refuses the old return's keys at once, and rotates
  its own key (at most once an hour per member, a figure for review).
- **A11, the old phone's assurance.** The old phone now shows a second code holding a fresh random value that is
  never sent over the network. The new phone scans it and, inside the encrypted connection, sends a keyed proof
  over the connection's handshake hash. The old phone releases nothing until that proof matches, and the new phone
  accepts nothing until the old phone's matching proof arrives. Someone with only a photo of the first code can sit in
  the middle, but cannot produce the proof without the second value, which is on the old phone's screen only. Only
  Noise `NNpsk0`, HKDF-SHA256 and HMAC-SHA256 are used (section 12.3).
- **NFC taps (owner request, not a check finding).** Both exchanges of a move can be an NFC tap instead of a scan, in the
  way pairing already works: the same code text, the same checks, QR as the fallback for phones without NFC or with it
  turned off. Security does not depend on NFC being secret, and the backup never travels by NFC (section 12.4).

**Owner questions.** None new. Nothing here changes what a person must decide. The NFC screens' wording follows the pairing
screens and the same card service is proposed, so no manifest change is asked for.

Tests and vectors for each item are in section 14 of the specification.

## Third response (v1.3, 7 December 2026)

This answers [Codex's check of v1.2](2026-12-07-profile-backup-v1.2-check.md). It resolved A5, A7 and A11 and kept
two blockers: A9, and the NFC addition. The specification is now version 1.3
([profile-backup-spec-v1.md](../proposals/profile-backup-spec-v1.md)); each changed passage is marked "Changed in v1.3
(7 December 2026, answering check A9 / NFC)". Everything below is a proposal from Claude. It needs a fourth review.
Nothing has been built, tested on a phone, audited or shown to be secure.

### A9. Duplicate records, acknowledgements and labels still ignored the return

**The problem.** v1.2 tied hand-overs and the high-water mark to the return they name, but still kept duplicate
records, acknowledgements and the identities behind labels and inboxes under `(epoch, generation)`. Take two returns with
the same epoch, R1 with the lower hash and R2. A phone accepts R2's generation 1, then R1 arrives and is chosen. R2's entry
for generation 1 can then be mistaken for R1's generation 1: R1's hand-over looks like a duplicate, or an acknowledgement
or label lands on R2's key.

**Answer: rule changed.** Every such record is now keyed by `(epoch, return hash, generation)`: duplicate records,
acknowledgements (on both the sending and receiving side), retained keys, and the identities behind labels and inboxes. Any
lookup first checks that the return hash is the member's effective return now, and ignores the record if not. When the
effective return changes, the old return's entries are dropped. The key alone also stops the mix-up, even if a stale entry were
left behind. The trace is walked through step by step in section 10.2 and is now a named test (accept R2 generation 1,
then select R1, in both arrival orders, with and without the clean-up). One loose end is stated, not invented: how the existing
label and inbox derivations carry the return hash is left to the build, to be settled with group encryption's authors.

### The NFC addition and the "both codes" limit

**The problem.** v1.2's second code carried a secret value `r`, and the old phone trusted the new phone's proof made
with it. That held against someone who had only photographed the first code. But the spec says a tap can be watched by someone
with equipment. Anyone who watches both exchanges learns the first key and `r`, can sit between the phones, and
can make a valid proof on each side. v1.2 answered this with a stated limit, and the check said that cannot also be the
NFC security claim.

**Answer: the second exchange no longer uses a secret.** Each phone's code now holds a public value worked out from
its own end of the encrypted connection (HKDF-SHA256 over the handshake hash, with a fixed label for each phone and the attempt
number). The other phone works out the same value from its own end and accepts only if they are equal. Someone sitting between the
phones has two separate connections with different handshake hashes, so the two phones can never both see a matching value, whatever the
attacker has recorded. Recording gives it nothing, because the values are not secret. A value from an earlier attempt does not match,
because every handshake hash is fresh. Only Noise `NNpsk0` and HKDF-SHA256 are used.

The old phone also has to know that the real new phone saw a match, and a report over the connection can be faked by someone in the
middle. Two ways were possible: the new phone shows its own value for the old phone to read (chosen), or the new phone's screen says
"matched" and the person confirms on the old phone. The second depends on a person reading one phone and acting on the other, so the
first was chosen, and A11 stays resolved. The new phone only shows its code after it has checked the old phone's.

The stated limit is replaced. "Both codes captured" no longer defeats it. What remains is **substitution**: an attacker who
makes the person hold the phone against the attacker's device, scan the attacker's screen, or rewrite a tap as it happens. That is the same
trust the first QR and pairing already need (the person's own two phones). Section 12.4's NFC claim and the threat table
(section 13) say so.

**What the person sees changes by one step.** A move was two taps or scans (new phone's code to the old phone, then the old phone's code
to the new phone). It is now three (the new phone's code, the old phone's code, then the new phone's code again). Each can still be a tap or a
scan, and QR remains the fallback. Nothing else changes on screen except the wording for the extra step. The owner can ask for the
cheaper person-confirms variant instead; Claude recommends against it for the reason above. This is not raised as a new question.

**Owner questions.** None new.

Tests and vectors for both items are in section 14 of the specification.

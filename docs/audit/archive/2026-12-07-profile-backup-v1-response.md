# Response to the Codex review of the profile backup specification v1

**Author:** Claude, 7 December 2026 (an AI model, not an independent reviewer).
**Responds to:** [2026-12-03-profile-backup-v1-review.md](2026-12-03-profile-backup-v1-review.md), on the
request in [2026-12-03-profile-backup-v1-review-request.md](2026-12-03-profile-backup-v1-review-request.md).
**Changes:** [profile-backup-spec-v1.md](../../proposals/profile-backup-spec-v1.md), revised as version 1.1.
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
([profile-backup-spec-v1.md](../../proposals/profile-backup-spec-v1.md)); each changed passage is marked "Changed in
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
([profile-backup-spec-v1.md](../../proposals/profile-backup-spec-v1.md)); each changed passage is marked "Changed in v1.3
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

## Fourth response (v1.4, 8 December 2026)

The v1.3 text was checked on 7 December 2026 and passed ("ready to build"). Stage 3 (groups, section 10) was then built, and
the builder stopped at section 10.3 on three gaps the text had left open. The owner approved fixing the specification on 8
December 2026 and preferred the fix below for the first gap. The specification is now version 1.4
([profile-backup-spec-v1.md](../../proposals/profile-backup-spec-v1.md)); each changed passage is marked "Changed in v1.4 (8
December 2026)". Everything below is a proposal from Claude. It needs a fifth review
([request](2026-12-08-profile-backup-v1.4-review-request.md)). Nothing has been built to this text, tested on a phone, audited or
shown to be secure. No new cryptography and no new owner question is added.

### Gap 1. The answer to a restored phone had nowhere to go

**The problem.** In step 2 the returning phone sends the permitted first payload. In step 4 the member's answer is a catch-up
piece, so it is addressed to the returner's **fallback inbox** as the member's log gives it. That key was signed into the log when
the person joined. A restored phone does not have it, because version 1.3 listed the person's inbox keys among what a backup does
not hold. The `MemberReturn` that carries a new key travels only after the answer, so the answer could not arrive. A real restore
stalled. (The stage 3 tests hid this by handing the return from one engine to another.)

**What the key is.** I read it in group encryption section 3.11 and in the engine. It is a random 32-byte value a member makes for
one group. It is the "inbox key" input of the piece label and of the outer wrapper, so holding it lets a phone find and unwrap the
pieces addressed to it. It opens no message. It is in the signed governance log, so every member knows every other member's.

**The fix (the owner's preference).** The group rejoin record carries the person's own fallback inbox key: 32 bytes, directly
after the own name and before the head count (section 3.3). A record is now at most 15,986 bytes (it was 15,954). The largest
possible body is still 1,912,832 bytes after padding, because the 2,048 extra bytes across 64 groups fit inside the padding, so
no bound in section 3.4 moves. The restored phone installs the key as the group's old fallback inbox, finds the answer by label
and unwraps it. The answer is a message inside the session the new phone opened, so only the new phone reads it. The phone's own
return still carries a new key, as before. After its return is in its log, the phone keeps the old key for 7 days (the rule group
encryption gives a replaced inbox, read by analogy; flagged for review) and then deletes it.

**What it exposes.** Section 10.3.1 sets it out and section 13 gets a new row. In short: the key is already held by every member
and anyone who has kept the log, by the old phone, and by whoever holds a stolen backup with its unlock factor (who is the member
already). A stolen backup alone shows nothing, because it is sealed. A holder can recognise pieces addressed to the person and see
that an answer arrived, when, how big, and from which member. A holder cannot read contents, cannot read other messages, and cannot
make a piece the new phone accepts. So it is not a new class of secret. It is an existing member-known key that a restore now keeps
for its owner.

**A dependency I found, and could not settle alone.** Reading the stage 3 code, the member sends the step 3 answer to the newest
current inbox it knows for the returner, and uses the fallback only if it knows none. In a real group every member has seen a
hand-over from the old phone, so the answer would go to the old phone's current inbox, which is not in the backup and cannot be
(it changes at every key change). The fix therefore works only if the answer to a catch-up first payload goes to the fallback
inbox. Section 3.11's text says catch-up pieces, "answers" included, go to the fallback inbox, and the returner's own step 2 piece
already does, so I specified that. But 3.11 says they "also" go there, which could mean "instead" or "in addition". I used
"instead" and noted "in addition" (one copy to each) as an equally workable reading. This is for the reviewer and group
encryption's authors to say. It is a change in protected code (`endpoint/`), so it needs the owner's approval when it is made.

**Alternatives, as asked.** A new key in the first payload and the return before the answer were both rejected by review A10 and
stay rejected (they widen what a later thief of catch-up keys can open, and the return cannot fit with the first payload in one
piece). I found nothing simpler in the group design: it assumes a member who fell behind still holds its fallback inbox, and a
restore is the case where it does not. One useful finding: in the **in-person route** the full log the sponsor sends contains the
returner's own old fallback key, so that route needs no backup field at all.

### Gap 2. A restored phone has no heads to send

**The problem.** The restored phone has no log, so its first payload carries no heads. The saved heads are only for checking the
full log it receives.

**What I checked.** The `YGC1` decoder refuses a count above 16 and a body of the wrong length, and has no minimum, so a count of 0
with nothing after it passes (the body is exactly 1,792 bytes). The encoder accepts an empty list. The member's catch-up code takes
the first payload's heads and sends every event they do not cover, parents first. With no heads that is the whole log, which is
what the sponsor's welcome already does for a newcomer (it calls the same operation with an empty list).

**The fix.** Specified as a rule (section 10.3.2): a restored phone sends zero heads and never sends the saved ones. Nothing in the
member's behaviour changes. I state the cost: each answering member may send the whole log, so up to 8 copies can arrive for a large
group. That is a build optimisation, not a rule.

### Gap 3. Members who are not the sponsor, and the rendezvous limit

**The problem.** In the in-person route (Q5) the sponsor gets the return over the pairing session and the text gave no way for the
other members to learn it. The same is true of every member beyond the 8 rendezvous members in the backup route.

**How events normally reach members.** There is no broadcast. Four existing mechanisms carry an event: the author sends it as a
group message under their sending key (3.5); two members who meet after a gap send each other the events they lack, whoever wrote
them (3.7, 3.11); a sponsor sends a newcomer the full log and the newcomer opens a session to every member (3.3 steps 5 and 6); and a
hand-over naming a return not yet seen is held while the log is asked for it (10.2).

**The fix.** Specified in sections 10.3.3 and 10.5, using those four and nothing else. When the returner holds the full log, it opens
the 3.11 catch-up to every other active member from the log, receives each answer at its old fallback inbox, and sends the return over
each session, exactly as for a rendezvous member. A member that has applied the return also hands it on to any member that asks
for the events it lacks. In the in-person route the sponsor sends the log, the returner reads its own old fallback key out of it,
authors the return with a fresh bundle and key and gives it to the sponsor, and the rest follows as above.

**What stays open, as a question and not invented.** No existing mechanism pushes a return to a member who has no session with the
others, and the sponsor does not forward it. A member who never meets an applied member, and whose catch-up goes to the old key, is
told only when it does. For a large, sparse group that may take longer than the 7 days the old inbox lives. Whether to lengthen
that or add sponsor forwarding is for the reviewer and the owner.

### The `YGH2` byte layout

Version 1.3 gave the sizes of the epoch and the return hash but not their place. The build put them immediately after the
generation number, before the hour. Section 10.2 now has the full table: tag, creation, kind, group, recipient, generation,
**epoch (8)**, **return hash (32)**, hour, and the rest as `YGH1`. The fixed part is 196 bytes against `YGH1`'s 156, and the
insertion sits at offset 65. I found no reason to differ from the build, because the whole body is authenticated inside one libsignal
message, so the position has no security effect.

One real difference from v1.3 is settled the build's way. v1.3 allowed a `YGH2` with a zero return hash meaning "no return". The build
never writes one: a member with no return sends a `YGH1`, and a `YGH2` always names a return. Specifying it that way gives one spelling
of "no return", and none of the validation rules change.

### Things I noticed and did not decide

- Whether the 7-day retention of the old fallback inbox is the right bound. Group encryption states it for current inboxes, not
  fallback keys.
- Whether "also" in 3.11 means "instead" or "in addition" (above).
- The stage 2 `YBK1` group record changes by one field, so the stage 2 reader, writer and vectors change. I kept format version 1,
  since nothing is released and the owner said not to plan migrations. Say if you would rather bump it.
- A still-running old phone also receives the answer. Group encryption 3.11 step 1 says it treats an unreadable piece as a hint
  and may start its own catch-up. That is the two-phones-for-a-while case the spec already accepts, but I did not trace it further.
- The stage 3 tests used a shortcut for the return. Section 14 now requires a real-restore test with no shortcut, and a control that
  proves the stall without the new field.

Tests and vectors for each item are in section 14 of the specification.

## Fifth response (v1.5, 8 December 2026)

The v1.4 text was checked on 8 December 2026 ([check](2026-12-08-profile-backup-v1.4-check.md): "not ready", two blockers A1 and A2,
six build-stage items B1 to B6, and six items accepted as stated, C1 to C6). The specification is now version 1.5
([profile-backup-spec-v1.md](../../proposals/profile-backup-spec-v1.md)); each changed passage is marked "Changed in v1.5 (8 December
2026)". Everything below is a proposal from Claude. It needs a sixth review
([request](2026-12-08-profile-backup-v1.5-review-request.md)). Nothing has been built to this text, tested on a phone, audited or
shown to be secure. No new cryptography and no new key kind is added.

### A1. The seven-day retirement of the old fallback inbox

**Accepted, as the check says, and decided by the owner on 8 December 2026:** the restored phone keeps listening on its old fallback
inbox **until every current member has heard of its return**. There is no time limit, so an unlimited absence still works, as group
encryption 3.11 intends. The fixed seven days, and the section 16 question they created, are removed. The rule is new section 10.3.4,
with 10.3.1 item 3, 10.3.3 and 10.5 brought into line.

- **The rule.** The phone keeps the key K it replaced until every **counted** member is **settled**. Counted: the active members of
  the current term, other than itself, except those admitted after the return (the return is an ancestor of their admission, which
  the log's parent links decide). Settled: the member has **shown** the return or a later one, or has left or been removed. The key is
  deleted in the same store transaction as the last showing. The outstanding set survives a restart and is never in a backup.
- **What shows a return, from existing data.** A member that applies a return rotates and sends a hand-over (10.2, Q3). Group
  encryption 3.6 says a justified hand-over names the events it answers, and `YGH1` and `YGH2` already have that list. v1.5
  requires the hand-over sent because of a return to be justified and to **name the return's hash** in it. No field is added. **One
  correction to the decision's wording:** it speaks of a `YGH2` that names the return's hash, but `YGH2`'s return-hash field
  names the **sender's own** return, so it cannot say "I have applied yours". The answered list is the field that can. This is
  V1.5-Q1 for the checker. It is also a change to stage 3, which sends these hand-overs with an empty list.
- **Several returns in a row.** The keys of one term are K0 (admission), K1 (after R1) and so on. Each older key gets **the same
  test**: it can go when every counted member (for it, those whose admission is not after the return that replaced it) has shown a
  return later than the one that gave it, or has left or been removed. A showing of the newest return settles a member for every
  older key, so older keys go first. Where the keys come from: the saved key is the one the backup carries; the still older keys are
  **in the signed log** and are installed when the full log arrives, with no new backup field. A restore starts with no showings, so
  deletions can only be delayed, never brought forward. **Not decided from existing data, and left as a question (V1.5-Q3):**
  before the full log arrives only the saved key is held, so an answer from a rendezvous member that has not applied the previous
  return goes to an older key and is not read. Other rendezvous members are not affected. I did not invent a preference or a
  mechanism for it.
- **What a piece under an old key can do.** It lets the phone find and unwrap the piece, nothing more. It never restores old sender
  keys, the old phone's current inbox, label key or sessions, and never bypasses the effective-return, membership-term, epoch,
  active-member and allowance checks. The inner messages accepted are exactly those accepted at the new fallback inbox (while
  `returning`, only answers on sessions the phone opened; afterwards the catch-up kinds and the sender's own hand-overs). A piece
  that does not authenticate is only a hint, as in 3.11 step 1. The test is parametrised so the same piece gives the same result
  under either key.
- **The day-8 case works, and how.** D's catch-up set-up goes to E's old fallback key, which E still holds. E finds it by label
  (D is outstanding) and cannot read the set-up, because D built it to a bundle E replaced, so it is a hint only. E opens a session
  to D's catch-up bundle and sends D a catch-up piece; D answers to E's old fallback, which E reads; the two resynchronise and E
  sends D the return. D applies it, rotates, and sends the hand-over naming it, and E records the showing and deletes the key if D
  was last. E's own retries (hourly for 7 days) are now only a bandwidth bound: they are not what makes the route work.
  Section 14 tests it, including a restart and a partly finished session, and has a control that restores the seven-day deletion and
  shows the stall.
- **The cost, honestly.** The old phone and every member already hold the key, so keeping it adds **no new holder**. It keeps the key
  recognisable to those same holders for as long as a member stays outstanding, and it costs label work for outstanding members for
  that long. An active member who never returns but never leaves keeps the key alive until the group's ordinary rules remove them
  (V1.5-Q5; no rule added). The status "Waiting for members" stays representable after the group leaves `returning`.

### A2. The exposure statement

**Accepted.** Section 10.3.1 and the row in section 13 now say what the outer layer shows and no more. A holder of the old key
observes a **piece addressed under that key, its timing, its size and its apparent sender** (the identity used to compute the label).
That does **not** prove the piece is an answer, that it was received, or who sent it, because anyone holding the key can compute a
label naming any member and wrap any bytes under it. The sender is decided by the inner session, as 3.11 says. The key alone cannot
read or authenticate the inner contents. A holder of an **unlocked backup** also holds the identity private key and can impersonate
the member, which section 13's first row already accepts. The claim about location is narrowed: the address alone does not reveal
where the person is, because every nearby phone receives a last copy, and that is not the same as saying nobody can locate them by
other observations. "An answer arrived" is gone. A backup adds another retained copy of the key, and the text says so. No new
cryptography.

### B1. The catch-up answer goes only to the fallback inbox

**Accepted.** 3.11 says catch-up pieces "also" go to the fallback inbox, not "instead", and v1.4 was wrong to say its text was
unambiguous. Section 10.3.1 now **records the fallback-only rule as a clarification of 3.11**, for its authors to accept, with the
reasons (an ordinary member always holds its fallback inbox, nothing is duplicated, the inner session is unchanged, and the exposure is
already covered). It covers the **initial answer, the saved-answer replay and every retry**, so losing the first answer cannot recreate
the stall. In stage 3, `handle_ygc1` and the replay path pass `fallback_only = false`; that is the protected-code change. Delivery to
both inboxes is noted as workable but not chosen, because of the duplicate handling and cost. **Question (V1.5-Q4):** whether those
three are all the paths; pieces a member sends before it has applied the return, outside them, are left to the build session to trace.

### B2. Compare the saved key against the state at the saved heads

**Accepted.** Section 10.3.1 item 4 and section 3.3 now compare the saved key with the log **in the state at the saved heads**, not the
current log (which, once the new return is inserted, gives the new key). A mismatch is not an error to the person, appears only in the
debug log and tests, and carries **no key bytes and nothing computed from a key**. A mismatch does not prove an answer cannot arrive,
so the phone also installs the earlier keys of its term from the full log. Section 14 has the successful case, a case with a previous
return, the stale-backup case and a tampered key, and searches the diagnostics for key bytes.

### B3. Negative controls that exercise routing

**Accepted.** The controls that removed the field are withdrawn (the body would be invalid and the test would stop at parsing). Section
14 now requires a positive run through answer decryption, return transport, authenticated log acquisition and key exchange, then
three controls, each observing the first-answer failure before any retry: a test-only receiver that does not install the saved key; a
non-zero wrong key in an otherwise valid, resealed body; and the current-inbox control (the responder knows an old current inbox and
sends there with no fallback copy, the restored receiver lacks it). The physical-phone test is run separately; the `Phone` fixtures
are not evidence of real phones.

### B4. The zero-head test

**Accepted.** The test now decodes `YGC1` kind 1 and asserts count 0 and length 1,792, and no longer searches encrypted bytes. The
saved heads are the **parents of the return**, which is sent before the full log arrives, so they do appear in that later piece; the
test asserts that and asserts they are used to check the log.

### B5. Expanded member set and both orders

**Accepted.** Section 10.3.1 item 1 says the label table is **expanded from the rendezvous members to the authenticated active-member
list** when the group stops being `returning` (and, for an old key, to the outstanding members). Section 14 tests a founder (both
founders), an admitted member (`Admit` and `AdminAdd`), a member with a previous return, both in-person pairing orders and an opted-out
group, with the pairing session kept alive while the group session is installed and no admission sent. Section 10.5 adds that the log
gives the key for its own resolved state, which is what a backup made at that state would carry, not necessarily an older backup's.

### B6. Stage 2 first, and the `YGH2` wording

**Accepted.** Section 17 puts the stage 2 format changes (reader, writer, minimum-length accounting, executable vectors, second
implementation check) **before** stage 3 resumes, and preserves the larger-group, allowance, restart, missing-parent and deletion
experiments. The residual wording that allowed a zero hash in a `YGH2` (the "32 zero bytes meaning no return" in the `YGH2`
description and the "or is 0 with a zero hash" in the validation order) is removed: a `YGH2` always names a return, a zero hash is
refused, and a `YGH1` is accepted only from a member with no effective return. Section 14 adds a known return whose epoch differs
from the packet's, a field permutation tested against a known return with semantic rejection where parsing alone succeeds, and a
waiting status that stays representable after the group leaves `returning`.

### C1 to C6

Acknowledged. Nothing was changed in the passages the check accepted, except where the new text touches them: the holder list and
Easy lifetime (C3) are used by the corrected exposure statement; the field placement and sizes (C2) are unchanged; the `YGH2` table
(C6) is unchanged apart from the wording above.

### Questions I did not decide

- **V1.5-Q1.** Is the answered list of the justified hand-over the right evidence, given that `YGH2`'s own hash field names the sender's own
  return?
- **V1.5-Q2.** Should an authenticated piece from a member that arrives under the returner's new keys also count as showing the return
  (it implies the member applied it)? It would stop a lost hand-over list from keeping a key alive. Not specified, because the owner
  chose the hand-over rule.
- **V1.5-Q3.** Should the writer prefer rendezvous members known to have shown its latest return, and should a return prompt a new
  backup (the stale-backup limit)?
- **V1.5-Q4.** Are the initial answer, replay and retries all the paths the fallback-only rule must cover?
- **V1.5-Q5.** Should an active member who is away for ever keep an old key alive for ever? The owner's "no time limit" says yes; the
  group's removal rules are how it ends.

Tests and vectors for each item are in section 14 of the specification.

## Sixth response (v1.6, 8 December 2026)

This answers the [v1.5 check](2026-12-08-profile-backup-v1.5-check.md) (verdict "not ready": blocker A1, build items B1 to B6, five items
accepted as stated, and recommended answers to V1.5-Q1 to Q5). Every changed passage in the specification is marked "Changed in v1.6
(8 December 2026)". **No new cryptography, no new key kind, no new wire field and no new owner question is added, nothing more goes in
the first payload, and no entitlement is widened.** Nothing is built.

### A1. The full log was blocked while the phone was `returning`

**Accepted.** v1.5's rule in section 10.3.4 ("while `returning`, only the answers on sessions the phone opened") refused the full-log
pieces that step 8 needs before the phone can stop being `returning`. In the check's example, C restores with the right saved key, reads
B's answer, sends its return, and B applies it and sends the full log as `YGR1` kind 3 pieces, all of which C would refuse, so C could
never promote the group. A restart did not help, and sending to the new fallback did not either, because the same rule applied there.
- **The fix, as the check requires.** While `returning`, on the **established sessions the phone opened to the saved rendezvous
  members**, the phone accepts exactly two inner kinds: the member's answer (`YGC1` kind 2) and the **authenticated full-log replies**
  (`YGR1` kind 3). They are kept distinct, as the stage 3 receive path already does (`Body3::Log` and `Body3::Ygc1`). Nothing else is
  accepted while `returning`. Step 8 of section 10.3 now says so.
- **Existing checks, before normal operations.** The reply must match the group and the sender; each event is validated by the log's
  rules; the events build a **pending** log; normal operations stay off until the full log from genesis, the **saved-head binding** and the
  **membership checks** pass. Only then does the group stop being `returning`.
- **Hand-overs arriving early.** They keep the **existing holding and validation behaviour** of section 10.2 (held, the log asked for,
  not lost, not applied before promotion). No new holding rule is added.
- **"The sender's own state".** This limit now applies **to hand-overs only**. A log piece may carry **other authors' validated events**,
  because a full log necessarily does. The transporting member need not be the author.
- **No widening.** The first payload is unchanged (zero heads, 1,792 bytes) and the rule is the same at the old and the new fallback
  address. After promotion the accepted set is what v1.5 said.
- **Test.** The section 14 old/new-inbox test now includes a **multi-piece full log received while `returning`**, then promotion and key
  exchange, and a separate bootstrap regression runs it over emitted envelopes only, with a restart at each step, a partly completed
  session, and a control in which v1.5's "answers only" rule is restored and the test fails at the first log piece.

### B1. Retirement is a calculation from the current resolved log

**Accepted.** Section 10.3.4 now says "counted", "settled" and "outstanding" are **recomputed whenever the log changes**, not only when a
showing arrives. If E has settled every member it knew and stopped listening on K, and then learns of an admission **concurrent** with
R, that member is counted and **K and its labels are reinstated from the signed log**. A re-admission is judged by the **new admission
and the current term**, and a showing belongs to the member and term that supplied it. Section 14 tests the later-discovery order and
the admission-first order, each with a restart, a concurrent re-admission, and an admission after R (not counted). No new retention
policy.

### B2. One per-key predicate, and atomic recording

**Accepted.** The v1.5 sentence that "every key waits for a fresh showing of the new return" is replaced: the **per-key test applies
unchanged**, so a valid showing of R1 settles K0 after R2 and a showing of R2 settles both. A restored store starts with no showings
and does not pretend a later showing names R2. The keys are the admission or genesis key and each eligible return in the current term,
**including an equal-epoch losing return previously effective at a peer**, with the deterministic order not mistaken for ancestry.
Recording a showing and removing the last outstanding entry are **one atomic step** with crash recovery. A replay passes through
libsignal's handling, and a refused or superseded generation gains nothing from an answered list. All in section 14.

### B3. Answered lists persist with the generation

**Accepted.** Section 10.2 now requires the list to be **stored with the generation** and resent with it, including a generation made
when no session exists (stage 3's `rotate_own_key` passes an empty list today, which is a build change). The wire cap of 16 is **not
enlarged** and no rotation is added; with more than 16 folded reasons, members whose return is not named stay **unshown and their keys
held**. This is stated and tested as the conservative outcome, with the note that a weekly replacement can already lose the evidence
without proving the member was offline.

### B4. Fallback routing beyond the answers

**Accepted.** Section 10.3.1 now says the three answer paths are not all the traffic. Initial `YGC1` kind 1 set-ups and their resends,
including the counter-initiation of the day-8 trace and a chosen session, stay fallback-addressed, and 3.11's fallback rule for
resynchronisation, recovery and unacknowledged retries is kept. The build traces **every pre-application path**, including the generic
`queue_session_message` (which passes `false` today), with a routing assertion for each. The normal path (the full log after the return is
applied) supplies a usable address but does not prove the others. Build work only.

### B5. Stale backup, and the positive test

**Accepted.** In the stale-backup case R1's key, **newer than the saved key but older than the new effective return**, is installed from
the authenticated log as well as the keys older than the backup (section 10.3.1 item 4, and section 14 case (c)). The positive routing
test must carry protocol data **only as emitted envelopes**, so it fails on stage 3's `rejoin_with_log` shortcut and its direct hand-over of
the return to the peers. The three negative controls must fail for their intended reasons and expose the missing saved-key route and the
current-inbox selection separately.

### B6. The bootstrap regression

**Accepted.** Added to section 14 and described under A1 above. The stage 2 first sequencing, the zero-head decoding and the `YGH2`
vectors the check accepted are unchanged.

### C1 to C5

Acknowledged. Nothing was changed in the passages the check accepted, except where the new text touches them. Item C3 (the pre-log
limit) is now stated on **both sides** (older-key and newer-key failure) and as a failure of automatic recovery with in-person recovery
kept, not "slower" recovery. Item C4 (old-key recognition) is kept: the corrected list is the same set at the old and the new address.

### V1.5-Q1 to Q5: recorded as settled

Section 16 records the check's recommended answers.
- **Q1: yes.** The justified hand-over's answered list is the evidence; no new field or owner policy.
- **Q2: no extra showing rule in v1.** A valid outer address is not proof of applying a return, and "authenticated under new keys" has
  no precise definition yet.
- **Q3: prefer and prompt.** The writer prefers rendezvous members known to have shown its latest return (section 3.3, no byte changed,
  no exclusion). After a successful return the app **prompts** the person to make a fresh backup: a prompt only, not automatic writing.
  **That prompt is a product item for stage 4** (section 17). Both bootstrap failures are stated and in-person recovery is kept.
- **Q4: the path trace is build work**, as B4.
- **Q5: keep the key indefinitely** while a counted member is active and unshown, as the owner decided on 8 December 2026. It ends by
  the group's existing leave and removal rules.

Section 17 now lists these as stage 3 build obligations and the prompt as a stage 4 item. Section 15 notes the 3.11 text that changes.

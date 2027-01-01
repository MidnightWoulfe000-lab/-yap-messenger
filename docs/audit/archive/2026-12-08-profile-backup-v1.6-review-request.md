# Review request: profile backup specification v1.6 (answering the v1.5 check)

**From:** the project owner, 8 December 2026.
**For:** the reviewer (Codex or Gemini, whichever is available; Codex checked v1.1 to v1.5).

Please write your report to a new file, `docs/audit/2026-12-08-profile-backup-v1.6-check.md`, and **write no other file**. The report
must **start with a "Reviewer:" line** naming who wrote it (the model and the tool), followed on the next line by your verdict: **"ready to
build"** or **"not ready"**. Then list your findings.

## Context

The v1.5 text of [the specification](../../proposals/profile-backup-spec-v1.md) was checked on 8 December 2026 and was not ready
([check](2026-12-08-profile-backup-v1.5-check.md): blocker A1, build items B1 to B6, five items accepted as stated, and recommended
answers to V1.5-Q1 to Q5). The changes are version 1.6. They are set out in the "Sixth response (v1.6)" section of the
[response](2026-12-07-profile-backup-v1-response.md), item by item. Every changed passage is marked "Changed in v1.6 (8 December 2026)".
Nothing is built, tested on a phone, audited or shown to be secure. This is not an audit. No new cryptography, key kind, wire field or
owner question is added, and nothing more goes in the first payload.

## What changed

1. **A1: the full log while `returning`.** Section 10.3.4, "Which inner messages are accepted from it", now explicitly accepts, while the
   group is `returning`, the authenticated full-log replies (`YGR1` kind 3) as well as the answer (`YGC1` kind 2), on the sessions the phone
   opened to the saved rendezvous members. Existing log validation, saved-head binding and membership checks apply before normal
   operations; early hand-overs keep the existing holding and validation behaviour; the "sender's own state" limit applies to hand-overs
   only. Step 8 of section 10.3 refers to it.
2. **B1 to B6**, written into sections 10.2, 10.3.1, 10.3.4 and 14: retirement recomputed from the current resolved log (reinstating a key
   on a later concurrent admission); one per-key predicate with atomic recording and crash recovery; answered lists stored with the
   generation, resent, and the 16-reason cap with its conservative outcome; fallback routing for set-ups, resends and every pre-application
   path including `queue_session_message`; R1's key installed in the stale-backup case; a positive routing test that carries data only by
   emitted envelopes; and the A1 bootstrap regression.
3. **Section 16** records V1.5-Q1 to Q5 as settled, with your recommended answers. Q3 adds a **prompt** (not automatic writing) for a
   fresh backup after a successful return, a product item for stage 4 (section 17), and the writer's preference for rendezvous members
   known to have shown the latest return (section 3.3). Section 17 lists the build obligations.

## What to check

Please judge from the text. You may read `groups/src/` and `endpoint/src/` as they are (the stage 3 work is on the branch
`worktree-agent-a563d481ca765aa67`). Do not edit anything. Use three groups: **(A) blockers**, **(B) build-stage work**, **(C)
acceptable as stated**. Number afresh.

1. **A1.** Does the new allow-list let the full log arrive and the group be promoted in the check's example, including after a restart or a
   partly completed session? Are the validation, saved-head binding and membership checks, the handling of early hand-overs, and the
   narrowing of "the sender's own state" what the check required? Does it widen entitlement or the first payload in any way? Does the
   section 14 bootstrap regression fail on v1.5's rule?
2. **B1 to B6.** Does each build item say what the check described, with no new policy? Can the section 14 tests fail on the stage 3
   shortcuts?
3. **Section 16.** Do the recorded answers to V1.5-Q1 to Q5 match your recommendations, and is anything left that needs a decision before
   building?
4. **Anything v1.6 breaks** among the passages earlier checks accepted.

## Out of scope

Everything the v1.5 check accepted (its C items) and v1.6 did not touch, and everything earlier checks passed.

## The verdict

Say **"ready to build"** if no blockers remain in the changed text, or **"not ready"** with each blocker in (A): its location (section and
line), the concrete failure (inputs, state, what goes wrong) and what must be decided. Say what the verdict does and does not mean (it is a
check of the text, not an audit, and it says nothing about Android behaviour or real phones).

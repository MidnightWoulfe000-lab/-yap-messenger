# Review request: profile backup specification v1.5 (answering the v1.4 check)

**From:** the project owner, 8 December 2026.
**For:** the reviewer (Codex or Gemini, whichever is available; Codex checked v1.1 to v1.4).

Please write your report to a new file, `docs/audit/2026-12-08-profile-backup-v1.5-check.md`, and **write no other file**. The
report must **start with a "Reviewer:" line** naming who wrote it (the model and the tool), followed on the next line by your
verdict: **"ready to build"** or **"not ready"**. Then list your findings.

## Context

The v1.4 text of [the specification](../../proposals/profile-backup-spec-v1.md) was checked on 8 December 2026 and was not ready
([check](2026-12-08-profile-backup-v1.4-check.md): blockers A1 and A2, build-stage items B1 to B6, six items accepted as stated).
The changes are version 1.5. They are set out in the "Fifth response (v1.5)" section of the
[response](2026-12-07-profile-backup-v1-response.md), item by item against that check. Every changed passage is marked "Changed in
v1.5 (8 December 2026)". The owner decided blocker A1 on 8 December 2026: **the restored phone keeps listening on its old fallback
inbox until every current member has heard of its return.** Nothing is built, tested on a phone, audited or shown to be secure. This
is not an audit.

## What changed

1. **A1: no seven-day retirement.** New section 10.3.4. The phone keeps the old fallback key until every counted active member has
   **shown** the return (or a later one), or has left or been removed; there is no time limit. Members admitted after the return are
   not counted. The evidence of "shown" is the **list of governance events answered** in the justified hand-over a member sends when
   it applies the return (section 10.2, rotation), a field that already exists; `YGH2`'s own return-hash field names the sender's
   own return, so it is not used. Several returns in a row use the same test per key; older keys come from the full log. A piece
   found under an old key only lets the phone find and unwrap it. The day-8 case from the check is traced.
2. **A2: the exposure statement** (sections 10.3.1 and 13) now says a holder observes a piece addressed under the key, its timing,
   size and apparent sender, and nothing about arrival, answers or true sender; the unlocked-backup qualification and the narrowed
   location claim are included.
3. **B1 to B6:** the catch-up answer goes only to the fallback inbox, on every path (clarification of group encryption 3.11); the
   saved key is compared with the state at the saved heads; the negative controls exercise routing; the zero-head test is narrowed to
   the decoded first payload; the expanded member set, founders, admitted members, members with a previous return, both in-person
   orders and an opted-out group are tested; stage 2 format changes come first with executable vectors; the zero-hash wording around
   `YGH2` is removed.

Sections 14 (tests), 16 (questions) and 17 (order of work) are updated.

## What to check

Please judge from the text. You may read `groups/src/` and `endpoint/src/` as they are (the stage 3 work is on the branch
`worktree-agent-a563d481ca765aa67`). Do not edit anything. Use three groups: **(A) blockers**, **(B) build-stage work**, **(C)
acceptable as stated**. Number afresh.

1. **A1.** Does section 10.3.4 remove the stall of the check's day-8 trace, including after a restart and a partly completed session?
   Is the rule for **who is counted** and **when settled** complete, in particular the exemption of members admitted after the return,
   the treatment of a member who left and was re-admitted, and "shown the return or a later one"? Is the evidence (the answered list of
   the justified hand-over) real in group encryption 3.6 and 5a, and a sound reading of the owner's decision, given that `YGH2`'s
   own hash names the sender's own return? Can a member that is not entitled, or a replay, make the phone delete the key too early, or
   keep it too long in a way the text does not state?
2. **Several returns.** Is the per-key test, the source of older keys (the full log) and the loss of showings on a restore right? Is
   the stated limit before the full log arrives (V1.5-Q3) honest, and is it a blocker?
3. **What an old key allows.** Does the text keep the rule that recognising a piece never restores old sender keys and never bypasses
   the effective-return, membership-term and epoch checks? Is the set of inner messages accepted from it correct?
4. **A2.** Are sections 10.3.1 and 13 now correct about what a holder observes, what it does not prove, the unlocked-backup
   qualification and location?
5. **B1 to B6.** Does each item now say what the check recommended, and are the tests in section 14 (including the positive path and
   the three routing controls, the zero-head decoding and the `YGH2` vectors) able to fail on the stage 3 shortcut?
6. **Questions V1.5-Q1 to Q5** (section 16): say which, if any, need a decision before building.

## Out of scope

Everything the v1.4 check accepted (its C items) and v1.5 did not touch, and everything the earlier checks passed. Mention something
there only if v1.5 breaks it.

## The verdict

Say **"ready to build"** if no blockers remain in the changed text, or **"not ready"** with each blocker in (A): its location (section
and line), the concrete failure (inputs, state, what goes wrong) and what must be decided. Say what the verdict does and does not
mean (it is a check of the text, not an audit, and it says nothing about Android behaviour or real phones).

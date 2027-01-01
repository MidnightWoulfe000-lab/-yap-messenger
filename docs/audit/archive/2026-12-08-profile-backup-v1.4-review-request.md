# Review request: profile backup specification v1.4 (the group rejoin gaps)

**From:** the project owner, 8 December 2026.
**For:** the reviewer (Codex or Gemini, whichever is available; Codex checked v1.1 to v1.3).

Please write your report to a new file, `docs/audit/2026-12-08-profile-backup-v1.4-check.md`, and **write no other file**. The
report must **start with a "Reviewer:" line** naming who wrote it (the model and the tool), followed on the next line by your
verdict: **"ready to build"** or **"not ready"**. Then list your findings.

## Context

The v1.3 text of [the specification](../../proposals/profile-backup-spec-v1.md) was checked on 7 December 2026 and passed
([check](2026-12-07-profile-backup-v1.3-check.md): "ready to build"). Stage 3 (groups, section 10) was then built, and the builder
stopped at section 10.3 on three gaps. The owner approved fixing the specification on 8 December 2026 and preferred the fix for
the first. The changes are version 1.4. They are set out in the "Fourth response (v1.4)" section of the
[response](2026-12-07-profile-backup-v1-response.md). Every changed passage is marked "Changed in v1.4 (8 December 2026)". Nothing in
them is built, tested on a phone, audited or shown to be secure. This is not an audit.

## What changed

1. **Answer routing (gap 1).** The member's answer to the restored phone's first catch-up payload goes to the returner's old fallback
   inbox key, which a restored phone did not have. The rejoin record (section 3.3) now carries that key: 32 bytes after the own name
   and before the head count; a record is at most 15,986 bytes; the largest body is unchanged at 1,912,832 bytes (section 3.4).
   Section 10.3.1 says what the key is, how the restored phone uses and retires it, who else holds it and what that exposes. Section
   13 has a new row.
2. **Zero heads (gap 2).** A restored phone sends a first payload with a head count of 0 (exactly 1,792 bytes) and the member answers
   with the full log from genesis (section 10.3.2).
3. **The return reaches every member (gap 3).** After the full log arrives, the returner reaches every other active member by the
   existing catch-up, and members pass the return on by ordinary resynchronisation. The in-person route (section 10.5) reads the
   returner's old fallback key out of the sponsor's log (section 10.3.3).
4. **`YGH2` layout (section 10.2).** The exact bytes, matching what the stage 3 build did, plus one clarification: a `YGH2` always
   names a return (its hash is never zero), and "no return" is only ever spelled `YGH1`.

Sections 14 (tests) and 17 (order of work) are updated for all four.

## What to check

Please judge from the text. You may read `groups/src/` and `endpoint/src/` as they are (the stage 3 work is on the branch
`worktree-agent-a563d481ca765aa67`) for whether a rule fits. Do not edit anything. Use three groups: **(A) blockers**, **(B)
build-stage work**, **(C) acceptable as stated**. Number afresh.

1. **Gap 1, the fix.** Is the own fallback inbox key the right and only secret the restored phone needs to receive the answer? Does
   anything else (a current inbox, a label key) have to be saved? Is the byte position unambiguous and the 15,986 and 1,912,832
   arithmetic right? Does the writer's check (the saved key must equal the one the log gives for the phone's own member key) hold for
   a founder and for a member who returned before?
2. **The answer's address.** Section 10.3.1 says the fix works only if a catch-up **answer** goes to the fallback inbox, because the
   stage 3 build sends it to the newest known inbox when one exists. Does group encryption 3.11 say "instead" or "in addition"? Which
   should the specification require? Is the proposed change to member behaviour safe for ordinary (not restored) catch-up?
3. **The exposure statement** (section 10.3.1 and the new row in section 13). Is the list of holders complete? Is what a holder can
   learn and cannot learn stated correctly, given the label holds the sender's member key and the hour? Is "not a new class of
   secret" true? Is the Easy plain body, which now also holds this key, covered by section 6.2 as written?
4. **Retiring the old key.** Is keeping it for 7 days after the group stops being `returning`, by analogy with group encryption 3.11's
   rule for a replaced current inbox, sound for a **fallback** key? Is there a window in which a member addresses a retired key, or a
   restored phone accepts something it should not?
5. **Zero heads.** Do the `YGC1` decoder and the catch-up code accept a count of 0 and send the full log from genesis, as section
   10.3.2 says? Does an empty head list give anything to a sender who is not entitled to the log? Is the up-to-8-copies cost acceptable?
6. **Reaching everyone (gap 3).** Are the four mechanisms listed in section 10.3.3 real, as stated, in GROUP_MECHANICS and group
   encryption? Does the proposed use of them reach members who are not the sponsor, in the in-person route and the backup route, without
   a new rule? Section 10.3.3 leaves one thing open (nothing pushes a return to a member who never resynchronises with an applied
   member, and the old key lives 7 days): is that left honestly, and is it a blocker?
7. **`YGH2` layout** (section 10.2). Is the table unambiguous and the sizes right (fixed part 196 against `YGH1`'s 156, offset 65 for
   the epoch, 73 for the hash, at most 964 bytes)? Is "a `YGH2` always names a return" consistent with the validation rules and
   with section 14's tests? Is there a reason to put the fields elsewhere?
8. **In-person route** (section 10.5). Does the sequence work in both pairing orders and when the group is opted out? Does reading the
   old key out of the log give exactly what a backup would have carried?
9. **Tests and order of work** (sections 14 and 17). Would the new tests fail on the stage 3 build's shortcut (handing over the
   return directly), and does the control without the new field really show the stall?

## Out of scope

Everything the v1.3 check already passed and v1.4 did not touch: the container and recovery code, the notice, epochs, the move between
phones and NFC. Mention something there only if v1.4 breaks it.

## The verdict

Say **"ready to build"** if no blockers remain in the changed text, or **"not ready"** with each blocker in (A): its location (section
and line), the concrete failure (inputs, state, what goes wrong) and what must be decided. Say what the verdict does and does not
mean (it is a check of the text, not an audit, and it says nothing about Android behaviour or real phones).

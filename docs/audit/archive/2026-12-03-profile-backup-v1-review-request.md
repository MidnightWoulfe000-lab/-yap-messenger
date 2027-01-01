# Review request: profile backup, restore and moving to a new phone (specification v1)

**From:** the project owner, 3 December 2026.
**For:** the reviewer (Codex or Gemini, whichever is available). The owner would prefer
**Codex**, who wrote the earlier group and v3.1 reviews. Gemini is fine if Codex is out of
usage.

Please write your report to a new file,
`docs/audit/2026-12-03-profile-backup-v1-review.md`, and **write no other file**. The report
must **start with a "Reviewer:" line** naming who wrote it (the model and the tool, for
example "Reviewer: Codex" or "Reviewer: Gemini (Antigravity)").

## Context

Yap is free, open-source and offline-first. It has one device per identity. On 3 December 2026
the owner decided to add profile backup (see [the plan](../../proposals/profile-backup-v1.md)):
settings Off, Easy (Android's encrypted backup), Strict (a 64-character recovery code), "a place
you choose" (a file through the Storage Access Framework, always locked by a recovery code) and
phone to phone (QR code). No ratchet or session state is ever backed up, groups can opt out, and
the old phone stops working once someone restores on a new one.

[The specification](../../proposals/profile-backup-spec-v1.md) answers the plan's open points.
**Nothing in it is built or approved.** It marks what the owner decided, what the planner read
into a decision, what is proposed, and what is left open (its section 16, Q1 to Q14). This is the
first review of it. It is not an audit and nothing here is integrated into the app.

## The ask

> **Do any blockers remain?** List each in **(A)** with its **location** (file, section,
> line), the **concrete failure case** (inputs, state, what goes wrong) and **what must be
> decided**. If there are none, say, in so many words: **"specification ready to build,
> part by part"**, and say what that does and does not mean (what you are and are not prepared
> to say about the text, and why it is not an audit or a statement that the design is secure).

Judge from the text alone. A short answer is fine; nothing should be held back. If you suspect
something but have not traced it to the end, list it, say how sure you are and which group
(A), (B) or (C) you think it belongs to. Use three groups: **(A) design blockers**,
**(B) build-stage work** (name the stage in the specification's section 17), **(C) acceptable
as stated** (one line each). Number afresh (A1, B1, C1).

## Scope

**In scope:**

- [`docs/proposals/profile-backup-spec-v1.md`](../../proposals/profile-backup-spec-v1.md), read
  in full;
- the plan, [`profile-backup-v1.md`](../../proposals/profile-backup-v1.md);
- the parts of other documents the specification depends on: [group
  encryption](../../proposals/group-encryption-v1.md) sections 3.2, 3.3, 3.4, 3.6, 3.8 and 3.11
  (bundles and their purposes, outer layer, catch-up sessions, inbox keys, set-up limits);
  [encrypted pairing](../../proposals/encrypted-pairing.md) sections 1 to 3 (Noise `NNpsk0`, the
  pairing phases); [rotating address labels](../../proposals/rotating-address-labels.md) sections 1,
  3 and 5 (the pair secret chain, labels, the outer wrapper); the [endpoint
  contract](../../android-endpoint-v1.md) (sessions, hints, re-pairing and session retirement);
  [GROUP_MECHANICS](../../GROUP_MECHANICS.md) sections 2a, 2c, 5 and 6; and [security audit
  finding 4](../2026-11-25-security-audit.md) (snapshot rollback) and finding 3 (clock);
- `groups/src/` and `endpoint/src/`, as they are today, for checking whether a proposed rule
  fits (for example event validity, the log's order, session retirement). Do not edit them.

**Out of scope:** reading the other proposals in full, the mesh transport, the UI design, and
anything about building the feature. Mention something outside the scope only where the
specification depends on it and the two disagree.

## What to check

1. **The key and the cipher** (section 5). Is HKDF-SHA256 over a 300-bit random recovery code,
   with a random 16-byte salt and the 52-byte header both as AAD and in the `info`, sound for
   XChaCha20-Poly1305 with a random 24-byte nonce? Is skipping a memory-hard function right
   because the code is machine-made and not typed by choice? Is the check group harmless?
   Does the plain Easy path add any weakness, or is its requirement that the plain body never
   rests on storage (section 6.2) realistic?
2. **The byte formats and strict parsing** (sections 3, 5.3, 9.2, 12.2). Are the layouts
   unambiguous? Is every length, count and bound exact? Is there anything a parser could
   accept twice, or anything a second implementation would read differently? Do the sizes add
   up (1,934, 133, 1,939)? Does the padding rule leave trailing-byte ambiguity?
3. **Identity restore** (section 4). Is restoring the identity key itself the right choice,
   against a signed device key, given that the member key is the identity key everywhere?
4. **The device epoch and the notice** (sections 8 and 9). Does the rule "greater than the
   last seen, not more than 2 days ahead" stop replays, rollbacks and a double restore? Does
   the time-based epoch cause a lockout the specification understates? Is the signature
   (domain, recipient binding, fields) enough to stop forwarding, cross-contact use and
   reflection? Is it safe to carry the notice under a **pair secret** that the old phone also
   holds? Does the **session retirement** plus "the friend initiates from the notice's bundle"
   produce exactly one session, including when both friends are restored at once? Does the
   statement that **no message key can repeat** (section 9.5) hold in every case, including a
   rolled-back receiver?
5. **Groups** (section 10). Is `MemberReturn` a sound way to return, and does it fit the log's
   rules, determinism and the `check`/`apply` split? Can a stranger with a copied group ID, a
   removed member, or a member who left use it? Does **epoch-first generation ordering** fit
   the key handling in group encryption section 3.6? Is the permitted first payload of a
   catch-up piece still safe with the event added? Is the 4-new-sessions-a-day limit workable for
   a returning member of a 128-member group? Does `BackupPolicy` have the right authority and clash
   rule, and is a separate event better than a field in `GroupInfo`?
6. **The old phone** (section 11). Are friends and groups cut off in every case the
   specification claims? Is the kind 3 relay safe? Is **Q4** (ignore events authored off the
   `MemberReturn` path) correct and deterministic, and what does it break? Is the honest limit
   (a hostile old phone holding the key cannot be stopped) stated fully?
7. **Phone to phone** (section 12). Is Noise `NNpsk0` keyed from a one-time QR key, with the
   six-digit code, enough against someone who photographed the QR? Is the order of
   confirmation, commit and lock safe against a drop at each step? Is the claim that no mesh
   code is touched true?
8. **Android** (section 6 and the `requireFlags="clientSideEncryption"` claim). The author could
   not run Android here. Say what you believe about how Android restores `filesDir` before first
   launch, what `requireFlags` does on Android 12 and later, and what happens on Android 9 to 11.
   Say what you could not check.
9. **The threat model** (section 13) and **the test list** (section 14). What is missing from
   either? Is any limit stated too softly?
10. **Consistency with the owner's earlier decisions** (section 2 and section 15). Does anything
    here contradict one device per identity, or the plan's "no ratchet or session state"? In
    particular, give your view on **Q1** (pair secrets in the backup).

**Then answer the one question that matters:** **do any blockers remain?**

## Which revision to read

- Record the **HEAD commit** you read (`git rev-parse HEAD`) at the top of your report, and say
  whether the working tree differed (`git status`, `git diff --stat -- docs`) for the in-scope
  files.
- Review the files **as they are on disk**. If disk and HEAD differ, say so.
- Do not change, stage or commit anything except your report.

## How to write the report

- **A first line "Reviewer: …"**, then the date, the revision and a one-paragraph verdict at
  the top in the words above ("specification ready to build, part by part" or "not ready", with
  the (A) list);
- the counts (for example "A: 1, B: 4, C: 3"), then the complete list, then a table of the
  numbered checks above (answered, partly answered, not answered, with section and line);
- **verification limits**: what you read in full, what only in part, what you checked by
  arithmetic, by tracing and by running something, and what you did not (for example reading
  `groups/src/` in full, running its tests, an Android build, a real Android backup and
  restore, interoperability tests, fuzzing, real phones);
- **SHA-256 fingerprints** of every file you read, so we can tell which text you saw.

## Ground rules

- **Write only the report file.** Change, stage and commit nothing else. Keep scratch files
  outside the repository.
- This is an **AI-assisted review, not a professional security audit.** Say so in the report.
  Do not describe it as an audit, and do not claim that an independent expert has looked at
  this, or that anything is built or production-ready. Independent expert review before any
  sensitive use is a separate matter and still outstanding.
- Never invent cryptography or group-governance policy; propose a written specification and say
  it needs review.
- Do not claim an Android result, physical validation or a real backup you did not obtain.
- Write the report to `docs/audit/2026-12-03-profile-backup-v1-review.md`.
- Use plain British English.

# Flare engine specification v12: outside review

20 December 2026. Reviewed [version 12](../../proposals/flare-engine-spec-v1.md) against [the v11 finding](2026-12-20-flare-engine-spec-v11-check.md), the binding owner answers at the end of [the Flare plan](../../proposals/flare-v1.md), and the merged code. Checkout: `47a3d28e83fe82cf2e8e7981e840ebd7986300ae`. The four requested source files are unchanged from the specification's baseline, `afa3ef8`: `endpoint/src/attachments.rs`, `endpoint/src/vault.rs`, `endpoint/src/engine.rs` and `endpoint/tests/attachment_store.rs`.

This is a review of the specification changes and their functional integration with the existing code. Source and test assertions were inspected; no tests were run. Flare's proposed cleanup and pre-recovery pass are not implemented by the merged attachment fixes. Only this review was written.

**Cryptography was not assessed beyond lengths and functional contracts.** This review does not assess constructions, signatures, keys, cryptographic ID security or anonymity, and does not replace the separate cryptographic review or protected-file approvals required before the relevant implementation work. It supplies no physical-phone or production-readiness evidence.

## Earlier finding

**V11 finding 1: reconcile Flare cleanup with merged attachment fix B — resolved in the written contract.**

Section 4.4 now leaves file removal with the store. In `attachments.rs:431–458`, `Store::delete` records `Deleting` and marks both names before attempting both removals. Failed removal returns `Err::Io` with the row, marks and full charge retained. `finish_delete` (`:483–508`) removes the row and marks and updates the counter in one transaction, after both names are gone. Repeated deletion is supported. V12 correctly retains the Flare row as `deleting`, counts `cleanup_bytes` once in the Flare share, and releases that amount only after store success or a successful absence lookup. It does not add the Flare share to the store's charge for the same bytes.

The revised crash cases distinguish success from unlink failure. Test 6.3.16(c) now requires an absent attachment row only after a genuinely successful deletion; an obstructed deletion retains both rows and charges. Tests 6.3.13 and 6.3.17(a–c) agree. The existing ordinary-store tests at `attachment_store.rs:508–598` assert retained marks and charge through failed removal, safe repeated deletion, direct retry and reopen, and deletion after interrupted publication. The 40-row test at `:601–675` checks bounded, fair retry. These are inspected assertions, not results from a new run.

The pre-recovery pass now saves the charge and changes the matching attachment row to `Deleting` without moving files. This fits `retry_all` and `recover` (`attachments.rs:577–755`): recovery recreates missing marks, attempts both names, retains failed deletions and excludes all row-named and marked files from the orphan walk. Pending admissions, incomplete own preparations and live received flares interrupted during publication remain covered. Removing saved filenames, `flare-hold/` and the separate `cleanup` state is sound under this contract. Fallible ownership checks, the different-owner exclusion and rechecking `NoSuchAttachment` remain necessary and specified.

**Item C's retirement is sound for Flare.** The revised paths keep the attachment row naming both files until the store removes them. An obstructed Flare file therefore remains tracked and never reaches the orphan-removal branch. C's proposed handling of an unmarked, unnamed obstructed orphan would address a separate ordinary-store condition; B has not implemented that behaviour, and v12 correctly does not claim it has. B2 also remains separate: `retry_deleting` has no production caller. Flare specifies its own sweep calling `Store::delete` for its own retained rows.

The integration checks do not reopen the earlier history or expiry findings. `engine.rs:749–752` and `:1069–1077` still apply history limits to ordinary attachment paths; v12 retains the explicit Flare exemptions as proposed work. Contact and labelled receive paths still reject expired envelopes (`engine.rs:920–923`, `engine/labelled.rs:125–132`), consistent with the three clock cases in test 6.3.16(e3). Item A's chat-scoped writes and early rows remain present in `vault.rs:1267–1427`; Flare still requires its separate non-consuming drain. The binding owner decisions have not been changed by v12.

## New findings

### 1. Note: narrow the start-up guarantees to file-removal failures

**Sections:** Changes in v12; 4.4 cleanup and start-up order; 5.3 item B.

Statements that recovery tolerates its failures, that a failure never stops start-up, and that the only remaining open failure is an unnamed obstructed file are broader than the merged code. `Store::recover` calls `retry_all()?`; database failures while reading rows, inserting marks or committing deletion still propagate. Directory enumeration and ordinary attachment recovery can also fail. `Vault::open` converts a recovery error into the existing "attachment recovery" error (`vault.rs:166–168`). B tolerates unsuccessful unlink attempts, not every recovery failure.

The detailed rules already distinguish database errors from unlink failures, so this is a wording correction rather than a new functional blocker.

**Concrete fix:** replace the broad claims with: "A failed removal of a named Flare file does not by itself prevent start-up; the store retains the row, marks and charge. Database errors and other recovery errors can still fail open." Describe the unmarked obstructed orphan as the remaining orphan-walk case, rather than the only possible open failure. Keep the existing error distinctions and tests.

Verdict: ready to build

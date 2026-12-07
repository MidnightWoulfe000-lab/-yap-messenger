Reviewer: Codex, 7 December 2026 (AI specification check; not an independent security audit).
not ready

Scope: the response, the original A1–A12 findings and the specification sections marked “Changed in v1.1”. Q15–Q19 are decided: option 1 throughout. No implementation or platform tests were run.

- **A1 — Resolved.** Section 5.3.1 specifies a retained, Keystore-protected root, domain-separated two-step HKDF, KDF identifier 2, deletion and compromise consequences. Later sealing and read-back now have key material.
- **A2 — Resolved at specification level.** Sections 5.1, 6.2 and 7 specify transport gating, the included path, crash cleanup and protected pending restore. Q16 explicitly accepts lingering plaintext after process death and flash remnants; real-phone proof remains a build gate.
- **A3 — Resolved.** Section 8 accepts stale-backup, clock and per-receiver conflict limits, bounds authenticated future notices, and gives in-person recovery. Global ordering is no longer promised.
- **A4 — Resolved.** Section 9.1 separates immutable signed creation time from each envelope’s current sending week, including kind 3; weekly secret retention stays unchanged.
- **A5 — Still a blocker.** In sections 9.2 and 9.4, a valid kind 2 delayed until after bootstrap readiness unconditionally changes `ready` to `awaiting_bootstrap`; row 16 can then expire a working exchange into `needs_scan`. Define state-preserving handling of late replies.
- **A6 — Resolved.** Section 11.2 recognises obsolete traffic through bounded current-session trials after outer authentication, and specifies kind 3 identity, recipient, freshness and epoch checks, with the notification limits stated.
- **A7 — Still a blocker.** Section 10.2 selects the highest return across all membership history without a membership-term boundary. After leave/removal and re-admission of the same identity, a previous term’s higher-epoch return can win again; “currently active” then permits keys to its obsolete address material.
- **A8 — Resolved.** Q17 withdraws Q4; returns cannot undo membership or governance. Sections 10.2 and 11.4 correctly treat a hostile old phone holding the identity key as identity compromise.
- **A9 — Still a blocker.** YGH2’s authenticated epoch, pair high-water marks and migrated indexes fix the distinct-epoch replay case, but bind hand-overs only to an epoch. Two valid returns at the same epoch select different bundles/inboxes: a hand-over from the losing return still passes that epoch check and can advance the winner’s high-water mark. Specify binding to the selected return and its validation, including rotation evidence.
- **A10 — Resolved.** Section 10.3 leaves the restricted first payload unchanged and sends the return afterwards inside the established session; the stated 2,451-byte return fits one 4,096-byte piece.
- **A11 — Still a blocker.** Q18’s second scan authenticates the channel only to the new phone. An attacker knowing the first QR can terminate the old phone’s Noise connection, send `02 confirmed` themselves and receive the backup after the owner confirms, even while the real new phone rejects the scan. The old phone needs reviewed assurance of the physical new phone’s successful check before releasing identity data.
- **A12 — Resolved.** Section 12.3 distinguishes durable commit from receipt of `05`, persists pending/moved states, schedules notices with commit and refuses repeat import into a non-empty store. Q19 explicitly accepts continued old-phone use while uncertain and manual resolution.

Build-stage notes:

- Retain B1–B7: parsing/vectors, durable counters and crash tests, randomness/rollback boundaries, and chosen-folder durability.
- Prove Easy’s flags, exclusions, cleanup and protected restore on real phones before offering it.
- Test group replay/insertion orders, membership terms, equal-epoch returns, delayed YGH1/YGH2 and catch-up-session preservation.
- Test reordered replies/bootstrap, active interception after QR capture, bounded transfer framing and every commit/acknowledgement crash boundary.
- This check establishes no Android behaviour, physical multi-hop validation or production readiness.

Reviewer: Codex, 7 December 2026 (AI specification check; not an independent security audit).
ready to build

Scope: the third response and marked v1.3 changes only; no implementation or platform tests run.

- **A9 — Resolved at specification level.** Section 10.2 keys duplicate records, both sides of acknowledgements, retained keys and label/inbox identities by `(epoch, return hash, generation)`, validates the effective return before use and drops superseded entries. R2 generation 1 cannot alias R1 generation 1, even without clean-up.
- **Transfer/NFC — Resolved at specification level.** Sections 12.2–12.4 require both phones to check role-bound values derived from their own handshake hashes before data release; recording all three exchanges cannot authenticate an interposer's separate connections. Active substitution at the reader is explicitly excluded in sections 12.3, 12.4 and 13.

Build-stage notes: retain B1–B7 and real-phone checks; settle label/inbox return binding with the group encryption authors; run section 14's R2→R1 tests with clean-up suppressed and its full-observation QR/NFC tests, including the stated substitution limit.

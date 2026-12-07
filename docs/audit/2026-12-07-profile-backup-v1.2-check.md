Reviewer: Codex, 7 December 2026 (AI specification check; not an independent security audit).
not ready

Scope: the second response and v1.2 changes only; no implementation or platform tests run.

- **A5 — Resolved.** Sections 9.2 and 9.4 preserve `ready`, its hint and session on late replies; the deadline re-reads committed state and cannot expire a ready exchange.
- **A7 — Resolved at specification level.** Section 10.2 restricts selection and key release to the current membership term and discards earlier-term return material; the previous higher-epoch return cannot win after re-admission.
- **A9 — Still a blocker.** Section 10.2 binds hand-overs and high-water marks to a return hash, but still indexes duplicate records, acknowledgements and label/inbox identities by `(epoch, generation)` alone. Accept R2 generation 1, then select equal-epoch R1: R2's duplicate/acknowledgement entry can alias R1 generation 1; require return binding throughout those records and their validation.
- **A11 — Resolved for capture of the first code alone.** Sections 12.2–12.3 require a proof keyed by the fresh second-code secret and bound to each connection's handshake hash before release; an interposed peer cannot forge or relay that proof without the secret.
- **NFC addition — Still a blocker under its stated threat model.** Section 12.4 treats taps as observable and says secrecy is unnecessary, but observing both exchanges gives an interposer the first key and `r`, allowing valid proofs on both connections and disclosure of the backup after confirmation. The stated both-code-capture limitation must govern NFC's security claims too, or the protocol must withstand that observation.

Build-stage notes:

- Retain B1–B7 and the v1.2 adverse-trace, crash and real-phone checks; verify `joined_at` changes on re-admission before relying on it.

# Gate 6 slice A: carrying and storage limits

Test harness for review items B10 and B11, run on gate 1's real SQLCipher schema (a read-only path dependency on `../sqlcipher-store`). Not linked into the Yap app, not reviewed, not an audit. No emulator or phone was used.

- `src/lib.rs`: the work gate (epoch, shares, cursor, reserved and shared tries) and the carrier rules (quotas, own-only rows, promotion, low storage, switch), written from `docs/proposals/local-storage-v1.md` section 5 and `storage-schema-v1.md` sections 2.4 and 3.
- `tests/rules.rs`: one named test per rule, using a fake clock (plain milliseconds) and real restarts (the database file is closed and reopened).

Run it with `cargo test --locked` from this folder (the static SQLCipher archive comes from gate 1, see `.cargo/config.toml`).

Open questions and what was not covered are in the hand-over notes kept by the planner session.

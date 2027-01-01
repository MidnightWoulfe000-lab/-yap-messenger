# Carrying and storage limits (gate 6, slice A)

A test harness for the limits on what a phone carries for others and how much work strangers can make it do. It is for anyone checking those rules. It runs on the real SQLCipher schema from `../sqlcipher-store` (a read-only path dependency). The folder is not linked into the app, not reviewed, not an audit; the rules were ported to `endpoint/src/carrying.rs`, which the app uses. No emulator or phone was used.

- `src/lib.rs`: the work gate (epoch, shares, cursor, reserved and shared tries) and the carrier rules (quotas, own-only rows, promotion, low storage, switch), written from `docs/proposals/local-storage-v1.md` section 5 and `storage-schema-v1.md` sections 2.4 and 3.
- `tests/rules.rs`: one named test per rule, using a fake clock (plain milliseconds) and real restarts (the database file is closed and reopened).

Run it with `cargo test --locked` from this folder (the static SQLCipher archive comes from gate 1, see `.cargo/config.toml`).

Where the proposals say nothing, the code takes the smallest step and marks it `OPEN` in a comment.

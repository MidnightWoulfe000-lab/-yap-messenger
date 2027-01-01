# Attachment storage tests (gate 5, storage-backed part)

Runs the incoming-attachment states of [local storage §7a](../../docs/proposals/local-storage-v1.md) and the
admission rules of [attachments §4](../../docs/proposals/attachments-v1.md) on gate 1's typed schema
(`attachments`, `file_delete_intents`, `meta`), using `experiments/sqlcipher-store` as a read-only path dependency
(its `open`, `reopen` and `ENDPOINT_SQL`; it links the static SQLCipher archive built there). Real files in
`target/work/`. It is for anyone checking the attachment design. **This code is not linked into the app, not reviewed, not
an audit.** The app's own store is `endpoint/src/attachments.rs`.

Covered (`cargo test`, desktop Windows, **11 passed, 0 failed**): admission refusals reserve nothing; 8 per chat and
64 per phone; range merge, overlap with equal and different bytes, out-of-file ranges, the 257th separate range
dropped; a range acknowledged only after its commit (crash after write, and after sync); publication; failed
validation, reset, a second failure ending the attachment; a crash at each step of resetting, publishing and
deleting followed by start-up recovery; start-up cleanup of orphans, a missing staging file and a missing published
file; one charge per attachment and counters recounted from the rows at every start.

Not covered: real flash and power loss (crashes are injected between steps, the OS cache is not simulated); folder
sync (a no-op here on Windows); Android and emulator runs; the 4 KiB chunk boundary rule for big attachments (not in
this update); the in-memory pre-manifest buffer.

```
cargo test
```

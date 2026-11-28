# Sender-key size measurement

Measures the libsignal message sizes used in the
[group encryption proposal](../../docs/proposals/group-encryption-v1.md), with
the same pinned libsignal revision as `endpoint/` and `groups/`. It is not
linked into the app.

```
cargo run --release
```

It prints the largest size seen in each case. A largest seen value is
evidence, not a proven maximum.

These sizes were measured on the layout before the 8-byte creation-time field that the group proposal now adds to every inner format (fourteenth review); they must be remeasured when the encoder is, in gate 1.

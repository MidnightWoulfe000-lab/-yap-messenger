# Yap message core

This experimental library implements canonical opaque envelopes, the group outer
encryption layer and its address labels, and attachment encryption with its
manifest. The endpoint and the Android native bridge use it. It does not
authenticate identities, store endpoint secrets or issue recipient receipts.
Carrying envelopes for other phones is done by the endpoint crate.

## Check it

Use Rust 1.100.0 for the current locked checks:

```sh
cargo test --locked --manifest-path core/Cargo.toml
cargo clippy --locked --manifest-path core/Cargo.toml --all-targets -- -D warnings
```

`envelope` validates length, version, lifetime and hop bounds before copying a
payload. Its public sender hint is a session lookup hint, not authentication.
`Header::binding()` gives the exact 68 immutable bytes a crypto adapter must copy
inside authenticated plaintext and verify before committing any staged state.
The wire layout is recorded in the [implementation notes](../docs/messaging-implementation.md).

Tests cover altered metadata, hostile lengths and versions, routing class and
copy limits, the outer layer's published vectors and attachment encryption.

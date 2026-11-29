# Outer layer test vectors

Reference test vectors for the v3.1 outer encryption layer ([group encryption proposal](../../docs/proposals/group-encryption-v1.md)
section 3.4 and rotating address labels section 5). The code here exists only to produce and check them. **It has not
been reviewed and is not linked into the app.**

[`vectors-v3.1.txt`](vectors-v3.1.txt) lists fixed inputs and exact outputs for the 70-byte header binding, the three
outer kinds (`0x01` group, `0x02` inbox, `0x03` contact) and the content-type byte (`0x01` message, `0x02` attachment
piece, refused under an inbox key and in a batch). `core` now implements the same header and outer layer, and
`tests/core_matches.rs` checks that it reproduces every vector byte for byte. The old v1 (68-byte) set is removed.

```
cargo test                          # checks the vectors, the rules, the library primitives and core
cargo run > vectors-v3.1.txt        # regenerates the vectors after a reviewed change
```

The tests also check the HKDF library against RFC 5869 test case 1 and XChaCha20-Poly1305 against draft-irtf-cfrg-xchacha-03
appendix A.3.1, that class and starting copies are bound, and that changed associated data is refused.
[`src/policy.rs`](src/policy.rs) adds the receive and re-wrapping rules for inbox pieces (hours 25 back and 1 ahead
accepted, re-wrapping from 20 hours, random nonces), checked by `tests/policy.rs`.

The vectors fix the nonce so the output is repeatable. In use the nonce is 24 random bytes from the operating system, new
for every message.

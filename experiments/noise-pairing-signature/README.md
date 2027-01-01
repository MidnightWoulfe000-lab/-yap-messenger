# Pairing confirmation signature (gate 4)

Signs and verifies the `Yap pairing confirm v2` bytes (built by `experiments/noise-pairing`) with a real libsignal
identity key from the pinned libsignal v0.104.0 (commit `257105c`), used from `../../../.tools/libsignal-v0.104.0` as a
path dependency and not modified. The record is the 101-byte `YPC1` form `endpoint/src/pairing.rs` builds. Desktop
`cargo test`: **3 passed, 0 failed**: both phones sign and verify; every part of the signed bytes is covered; every
single-bit damage of the signature, a wrong signer, a bad length or tag, a v1-context signature and a non-key identity
are refused. Not run on Android. This code is not linked into the app and not reviewed.

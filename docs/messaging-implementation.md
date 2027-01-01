# Messaging implementation and remaining work

How Yap's messages are built, for anyone working on the code. One-to-one and group chats,
pairing in person, encrypted storage, carrying messages for other phones, and the internet
path are built. This is experimental software with no independent security audit.

## Code and evidence

| Area | Implemented | Remaining |
| --- | --- | --- |
| Shared core (`core/`) | Validated envelopes, immutable metadata binding, SHA-256 relay keys, address labels, group outer layer, attachment encryption | Wider interoperability and fuzzing |
| Carrying and storage (`endpoint/`, `storage/`) | Encrypted SQLCipher database with write-ahead log, deduplication, quotas and expiry | Measuring disk and memory use on phones, load tests |
| Internet (`internet/`) | Public Nostr relays through Tor, wake-ups, direct phone-to-phone as a fallback ([stage 2](proposals/internet-v2-stage2.md)) | Battery and load measurements |
| Cryptography | libsignal, mutual pairing, groups, receipts, replay checks | Independent audit |
| Mobile mesh | Bluetooth and Wi-Fi links with changing link IDs ([local mesh v2](proposals/local-mesh-v2.md), [v3](proposals/local-mesh-v3-proximity-wifi.md)) | Measured range and multi-phone tests |

Queue commits are transactional, and custody (a phone having accepted a message to carry)
is reported only after the commit. The ID-plus-digest key tells apart junk copying an ID
and altered immutable metadata. Logical queue limits exclude database pages and allocator
overhead, so they are not a hard bound on disk or memory.

Clock handling is conservative: expiry must not be extended by a frozen or backwards wall
clock. This is not a defence against someone restoring an old copy of the files.

## Experimental envelope v1

This is the first envelope layout. The code now uses the v3.1 layout (`core/src/envelope.rs`,
magic `YAP` then `02`, a 70-byte binding and a 75-byte header), described in
[mesh v3.1](proposals/local-mesh-v3.1-group-envelopes.md). The table below is kept as the
record of v1.

All integers are unsigned big-endian. The envelope is at most 65,536 bytes; the
ciphertext must be nonempty. Invalid versions, declared lengths, more than eight
hops, and nonpositive or greater-than-24-hour lifetimes are rejected.

| Offset | Bytes | Field |
| --- | --- | --- |
| 0 | 4 | `YAP` followed by byte `01` |
| 4 | 16 | Message ID |
| 20 | 16 | Destination routing token |
| 36 | 16 | Sender session-lookup hint |
| 52 | 8 | Creation time in Unix milliseconds |
| 60 | 8 | Expiry time in Unix milliseconds |
| 68 | 1 | Remaining forwards |
| 69 | 4 | Ciphertext length |
| 73 | variable | Opaque ciphertext |

The immutable binding is bytes 0–67. A crypto adapter copies it inside the
authenticated plaintext and compares it before committing state. The endpoint
uses the reviewed `YEP1` message kinds in the Android contract and prefixes
ciphertext with the library message-type byte. It introduces no custom cipher,
ratchet, nonce or key schedule.

The relay key is the 16-byte ID followed by SHA-256 of the ASCII domain separator
`Yap relay envelope v1` plus a NUL byte and the complete canonical encoded
envelope with its hop byte set to zero. Every other byte, including length and
ciphertext, is covered. This digest enables relay deduplication, not sender
authentication. Endpoints still require authenticated contact-scoped deduplication.

Stream framing, which this version also described, has been removed from the code.

## Experimental internet protocol

The private TLS WebSocket relay described here has been removed. Messages over the internet
use public Nostr relays through Tor ([stage 1](proposals/internet-v2-stage1.md),
[stage 2](proposals/internet-v2-stage2.md)).

## Checks and limits

The [CI checks](../.github/workflows/rust.yml) run tests, formatting and Clippy (Rust's
linter) for the Rust packages with locked dependencies. The Android workflow builds both
native libraries, then runs the unit tests and lint and compiles the device tests. Device
tests, radio behaviour and background running need a phone or emulator and are run
separately. An independent security audit is still needed before this could be called ready
for production.

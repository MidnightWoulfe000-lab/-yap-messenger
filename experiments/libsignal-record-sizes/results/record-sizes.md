# libsignal record sizes (gate 1, question 5)

Pinned libsignal `257105c55a7389ca6b1e85185e2769465e6729f1` (v0.104.0). Desktop, `x86_64-pc-windows-msvc`.
Sizes are `serialize()` lengths in bytes. Largest seen, not proven maxima.

## Keys and pre-key records

| Record | Bytes |
| --- | ---: |
| identity public key (`serialize`) | 33 |
| identity private key (`serialize`) | 32 |
| identity key pair (`IdentityKeyPair::serialize`) | 69 |
| EC public key (base key, signed pre-key public) | 33 |
| one-time `PreKeyRecord` | 71 |
| `SignedPreKeyRecord` | 137 |
| Kyber 1024 public key | 1569 |
| `KyberPreKeyRecord` | 4812 |

## Session records (contact or group-member one-to-one)

| Scenario | Bytes | Of the 524,288 limit |
| --- | ---: | ---: |
| initiator, after set-up, before any message | 2070 | 0.4% |
| first message (`PreKeySignalMessage` incl. Kyber ciphertext), 2-byte body | wire 1756 | |
| responder, after the first message | 631 | 0.1% |
| reply (`SignalMessage`), 2-byte body | wire 72 | |
| after 200 alternating exchanges | 6642 | 1.3% |
| receiver after a gap of 2,000 skipped keys (one chain) | 156589 | 29.9% |
| responder after 5 further set-ups, each with a 2,000-key gap | 909514 | 173.5% |
| responder after 10 further set-ups, each with a 2,000-key gap | 1662439 | 317.1% |
| responder after 20 further set-ups, each with a 2,000-key gap | 3168289 | 604.3% |
| responder after 40 further set-ups, each with a 2,000-key gap | 6179989 | 1178.7% |
| responder after 43 further set-ups, each with a 2,000-key gap | 6173985 | 1177.6% |
| **largest session seen in this run** (after 43 set-ups) | **6179989** | **1178.7%** |

## Sender-key records (one per distribution ID)

| Scenario | Bytes |
| --- | ---: |
| distribution message (`SenderKeyDistributionMessage`) | 96 |
| sender's own record, fresh | 117 |
| receiver's record, fresh | 83 |
| receiver's record after a gap of 2,000 skipped keys | 77958 |
| group message wire size, 1-byte text | 109 |
| receiver's record with 3 chains, each with a 2,000-key gap | 233874 |
| receiver's record with 5 chains, each with a 2,000-key gap | 389790 |
| receiver's record with 6 chains, each with a 2,000-key gap | 389790 |
| receiver's record with 8 chains, each with a 2,000-key gap | 389790 |
| **largest sender-key record seen** | **389790** |

## What makes a session record grow (libsignal caps: 40 archived states, 5 receiver chains per state, 2,000 kept skipped keys per chain)

| Scenario (receiver side) | Bytes |
| --- | ---: |
| one live state, one exchange, no gaps | 635 |
| 5 archived states, each one exchange, **no skipped keys** | 3810 |
| 20 archived states, each one exchange, **no skipped keys** | 13335 |
| 40 archived states, each one exchange, **no skipped keys** | 26035 |
| 41 archived states, each one exchange, **no skipped keys** | 26035 |
| one state, 1 receiver chain(s) each with a 2,000-key gap | 150659 |
| one state, 2 receiver chain(s) each with a 2,000-key gap | 228546 |
| one state, 5 receiver chain(s) each with a 2,000-key gap | 466627 |
| one state, 6 receiver chain(s) each with a 2,000-key gap | 466691 |
| one state, 7 receiver chain(s) each with a 2,000-key gap | 466755 |
| **per skipped key (derived from one chain)** | about 75.0 |
| 1 state(s) (current plus 0 archived), each with 5 chains x 2,000 skipped keys | 466627 |
| 2 state(s) (current plus 1 archived), each with 5 chains x 2,000 skipped keys | 933254 |
| 11 state(s) (current plus 10 archived), each with 5 chains x 2,000 skipped keys | 5132897 |
| 21 state(s) (current plus 20 archived), each with 5 chains x 2,000 skipped keys | 9799167 |
| 41 state(s) (current plus 40 archived), each with 5 chains x 2,000 skipped keys | 19131707 |
| 42 state(s) (current plus 41 archived), each with 5 chains x 2,000 skipped keys | 19131707 |
| **largest the library caps allow, as built here** | **19131707** |

## libsignal message overhead on a session

The libsignal message bytes stored as exact-byte records (cached replies, pending pieces) are the plaintext plus this overhead.

| Plaintext bytes | `PreKeySignalMessage` (first message, with Kyber) | `SignalMessage` (open session) |
| ---: | ---: | ---: |
| 0 | 1756 | 105 |
| 100 | 1853 | 201 |
| 1824 | 3582 | 1930 |
| 4000 | 5758 | 4106 |
| 8192 | 9950 | 8298 |
| 16384 | 18144 | 16491 |
| 65000 | 66752 | 65099 |

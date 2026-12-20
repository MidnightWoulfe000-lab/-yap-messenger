# yap-flare: the Flare engine

Pure logic for Flare, Yap's nearby photo and clip sharing. This is stage 1 of the build approved by
the owner on 20 December 2026 (plan stage 2, "the engine"). It follows
[the engine specification](../docs/proposals/flare-engine-spec-v1.md) (version 12) and the owner's
answers in [the Flare plan](../docs/proposals/flare-v1.md).

**Status: debug-only, not cryptographically reviewed.** The throwaway key, the signature over the
header, the flare ID and the name conversion are proposals, implemented exactly as the specification
writes them so that the cryptographic review has something concrete to read. No review has taken
place and none is claimed. Nothing here is an anonymity guarantee, and no test in this crate says
anything about radios, batteries or real phones.

## What it is

A deterministic state machine with no clock, threads, files or network. The host (Kotlin, through
the native bridge, built in a later stage) makes every call from one thread. Each call passes the
time (`Clock { mono_ms, wall_ms }`) and one typed `Input`, and gets back typed `Action`s. The random
source is passed to `Engine::new`.

```rust
let mut engine = Engine::new(Config { store_cap_bytes, boot_count }, rng);
let actions = engine.step(now, Input::Frame { link, frame_type, bytes });
```

## Modules

| Module | What it holds | Specification |
| --- | --- | --- |
| `names` | the two 256-word lists and the throwaway-name conversion | 1.1 |
| `header` | the 86-byte header, signature, flare ID | 1.3 |
| `frames` | frame types 32 to 36, exact lengths, chunk arithmetic | 1.2 |
| `media` | the structural gate for WebP, JPEG (whole-file walk) and MP4 | 3 |
| `dedupe` | the 25-minute table, never evicts an unexpired entry | 1.8 |
| `store` | the in-memory held-media store, byte cap passed in | 1.8 |
| `hidden` | hidden posters: 6 hours, 256, save and load rules | 1.8 |
| `budget` | rate windows, the passing-on budget, the forwarding snapshot | 1.7 |
| `gate` | the flare gate and its three verdicts (a reference model of the host's `FlareGate`) | 1.10 |
| `policy` | the switch table: flags and friends effects | 1.9 |
| `lane` | the control lane (a reference model of the host's bounded lane) | 5.2 |
| `host` | the host contract: inputs, actions, clock, credits, flags | 5.2 |
| `engine`, `reassembly`, `sender` | offers, wants, reservations, the refusal state machine, sending | 1.4 to 1.7 |

## Not here

Friends mode (it lives in `core/` and `endpoint/`), the platform inspector, the write token and
thread pools of `MeshHub`, the cache folder, the JNI calls and the screens. Where the specification
gives those to the host or the vault, this crate defines only the interface: an `Action` or `Input`
variant, or a flag (for friends mode, `Action::Friends(FriendsEffects)`).

## Checks

```
cargo fmt --check
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
```

The tests include the name, header, ID and frame vectors, one test per row of the refusal table,
property loops (seeded, no extra dependency) over frame round-trips and random input, a small
network of engines wired together, and the policy and hidden-list rules. The crate uses only
dependencies Yap already pins: `libsignal-protocol`, `sha2` and `rand`.

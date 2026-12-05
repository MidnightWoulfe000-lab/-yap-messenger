# arti-nostr

Step 2 of "Needed before building" in [Internet v2](../../docs/proposals/internet-v2.md): a measurement, not the feature. It is a standalone crate and is not linked into the Yap app.

## What it does

`arti-nostr <state-dir> [relay-host ...]`:

1. Bootstraps Arti (the Tor Project's Rust Tor, `arti-client` 0.49 with rustls) using `<state-dir>/state` and `<state-dir>/cache`, and times it. An empty directory gives the **cold** bootstrap; running again on the same directory gives the **warm** one.
2. Takes the relay hosts from the command line, or picks three at random from a built-in list of six: `relay.damus.io`, `nos.lol`, `relay.nostr.band`, `nostr.mom`, `relay.primal.net`, `offchain.pub`. For each it opens TCP through Arti, then TLS (`tokio-rustls`, `ring`, Mozilla roots), then a WebSocket (`tokio-tungstenite`), timing each step.
3. Posts one event per relay. Kind **4242**: a regular kind (1000 to 9999), so relays are allowed to store it, and it has no meaning in any NIP. Content is base64 of 600 random bytes (a stand-in for a sealed envelope). Tags are `["t", <16 random bytes as hex>]` (`#t` filters are widely supported) and a NIP-40 `["expiration", now + 3600]`. Each event is signed by a fresh random key used once (`nostr` crate). The relay's OK or rejection and the time are recorded.
4. Collects over a **second connection in a separate Arti isolation group** (`StreamPrefs::new_isolation_group`, so a different circuit): sends `REQ {"#t":[label]}` and checks the same event id comes back.
5. On the first relay only, also posts a 60,000-character event (45,000 random bytes, base64) on the posting connection to see the size limit.
6. Prints a JSON summary.

All content is random bytes that expire within an hour. No cryptography is written here: Arti, `nostr` and rustls do all of it.

## Running

Desktop (Windows, needs no setup beyond Rust):

```
cargo build --release
target/release/arti-nostr.exe <empty-temp-dir>          # cold
target/release/arti-nostr.exe <same-dir>                # warm
```

Android executable (copy the environment from `scripts/build-native.ps1`: NDK 28.2.13676358, API 26 clang wrappers), then `cargo build --release --target aarch64-linux-android` or `x86_64-linux-android`. To run it on an emulator:

```
adb push target/x86_64-linux-android/release/arti-nostr /data/local/tmp/
adb shell chmod 755 /data/local/tmp/arti-nostr
adb shell "cd /data/local/tmp && ./arti-nostr /data/local/tmp/arti1"
```

The second run in `/data/local/tmp` needed `ARTI_FS_DISABLE_PERMISSION_CHECKS=1`, because Arti's file-permission check objected to the shared directory (an app's private directory is not expected to have this problem).

## Results (5 December 2026)

One run each, on one home internet connection. Times are milliseconds. Raw output was kept outside the repository.

### Bootstrap

| Run | Cold (empty dir) | Warm (dir reused) |
| --- | --- | --- |
| Windows desktop | 2,492 | 1,066 and 1,041 |
| x86_64 Android emulator | 3,790 | 13,558, then 349 on a further run |

The 13.5 s warm figure on the emulator is real and unexplained. It came after the emulator had been shut down and restarted, so the cached directory information may have been out of date. The next warm run took 349 ms. Do not read either as typical.

The Arti cache after one run was about 10.9 MB on the emulator (`du -sk`).

### Relays (through Arti)

Connect time is Tor connect + TLS + WebSocket, for the posting connection. "Post" is the time from sending the event to the relay's OK. "Collect" is the time to get the event back on a separate circuit.

| Relay | Result | Detail |
| --- | --- | --- |
| relay.primal.net | Worked every time (3 desktop and 3 emulator runs) | Connect 1,560 to 1,680 desktop, 701 to 2,102 emulator; post 192 to 427; collect 182 to 290 (same id returned every time) |
| relay.damus.io | Mixed | Posting connected and was accepted twice (desktop 1,699 ms, emulator 977 ms) but the collect connection then got HTTP 503; in the other two attempts the posting connection itself got HTTP 503. Event never collected back |
| nos.lol | Failed every time (5 of 5) | "operation timed out at exit" |
| relay.nostr.band | Failed every time (4 of 4) | "operation timed out at exit" |
| nostr.mom | Failed 3 of 3 | Timed out at exit twice, "Protocol error while launching a data stream" once |
| offchain.pub | Failed 3 of 3 | "Protocol error while launching a data stream" twice and "remote host refused connection" once |

Relays that accepted an event returned OK with true and an empty message. None rejected an event by policy: every failure was at the connection (Tor exit timeout or refusal, or HTTP 503 at the WebSocket handshake). I did not find out why. Some relays or their hosts may block or throttle Tor exits, or the exits tried may have been poor; this run cannot tell the two apart. Only **one of the six relays worked reliably**, which is a real finding for the "three relays from a built-in list" design: the list needs testing through Tor and probably needs more than six candidates.

### 60 KB event

A 60,000-character content event was **accepted** (OK true, empty message) by relay.primal.net (twice, 214 to 569 ms) and relay.damus.io (once). No other relay was tried at that size, so this says nothing about their limits, and I did not collect these events back.

### Binary size (stripped release, `opt-level="z"`, LTO, `panic="abort"`)

| Target | Bytes |
| --- | --- |
| aarch64-linux-android | 6,302,456 (6.0 MiB) |
| x86_64-linux-android | 6,969,144 (6.6 MiB) |
| x86_64-pc-windows-msvc | 6,148,608 (5.9 MiB) |

No `libyap_android.so` was present in `native/android/target/`, so there is no comparison figure; I did not rebuild native. This is a standalone binary containing Arti, TLS, SQLite, Nostr and a WebSocket client. Arti linked into `libyap_android.so` would share some dependencies (for example crypto and async runtime crates), so the standalone size is an upper bound on the in-app cost, and it is well under the 10 to 20 MB guessed in the proposal. Compression is by the APK, which could shrink it further; I did not measure that.

## Not measured

- **Battery.** It cannot be measured here and no estimate is offered.
- Real phones, and real 4G or 5G networks. The emulator shares this computer's connection.
- Keeping Arti running for hours, repeated circuit building, or behaviour when the network changes.
- Whether relays actually delete events at the expiration time, or keep the 60 KB events.
- More than one relay at the 60 KB size, and collecting several labels (open question 2 in the proposal).
- The in-app size, with Arti inside `libyap_android.so`.

## Caveats

- Single runs. Times varied a lot between runs (see primal.net's connect time) and the emulator numbers share the desktop's network.
- Relay policies change; all failures above were observed on 5 December 2026 only.
- The emulator used was `yap-ui28` (x86_64), started with default settings because `.tools/android/restart-ui28.ps1` was not present in this checkout.
- Tor exits are chosen at random each time, so a relay that failed here may work from another exit.

# arti-nostr

A measurement of Tor and public Nostr relays (servers that hold small messages for collection), taken before building [Internet v2](../../docs/proposals/internet-v2.md). It is for anyone working on the internet route. This is a standalone crate, not linked into the app. The app now has its own Tor transport in `internet/`, and its built-in relay list (`internet/src/relays.rs`) is the 16 relays that passed the survey below.

## What it does

`arti-nostr <state-dir> [relay-host ...]` (the survey modes are described under "Survey" below):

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

## Survey: which relays accept Tor (5 December 2026)

Goal: find public relays that reliably accept Yap's test traffic through Tor. 60 hosts were tried, from a hand-made list ([`results/survey-relays-2026-12-05.txt`](results/survey-relays-2026-12-05.txt)). The live list at `api.nostr.watch` returned 502 and its newer API wanted payment, so there is no machine-made list.

```
arti-nostr survey <state-dir> results/survey-relays-2026-12-05.txt results/survey-2026-12-05.json
arti-nostr nip11  <state-dir> results/survey-relays-2026-12-05.txt results/survey-nip11-2026-12-05.json
```

Both modes run five relays at a time. `survey` does, per relay: a NIP-11 fetch, then three round trips five seconds apart (same traffic as above: one 600-byte kind 4242 event with a fresh key, a random `#t` label and a one-hour expiry, posted on one Tor circuit and collected on another), then, for relays that passed at least twice, one 60,000-character event on its own connection. A round trip counts as passed only if the relay returned OK true **and** the same event id came back on the second circuit. The original single-run mode still works as before. Each connection attempt gives up after 90 s.

Raw results: [`results/survey-2026-12-05.json`](results/survey-2026-12-05.json) (round trips and 60 KB posts) and [`results/survey-nip11-2026-12-05.json`](results/survey-nip11-2026-12-05.json) (NIP-11).

One thing went wrong with the method. **NIP-11 was fetched in a second pass.** In the first pass my HTTP request was not flushed, so nearly every NIP-11 fetch returned nothing. The `survey` mode therefore did not skip payment-required relays as intended. It tried posting to five of them (nostr.land and eden.nostr.land refused the events, relay.orangepill.dev and nostr.sebastix.dev closed the connection, nostr.wine answered the WebSocket handshake with HTTP 403). Nothing was stored. The NIP-11 column below comes from the corrected second pass (`nip11` mode, which retries once after a failure); I did not re-run the round trips. Each relay received at most three small events, and 16 relays one 60 KB event.

### Table (best first; times are medians over the passed round trips, in milliseconds)

| Relay | NIP-11 (through Tor) | Round trips | Post / collect (median ms) | 60 KB | Failure |
| --- | --- | --- | --- | --- | --- |
| nostr-01.yakihonne.com | no limits listed | 3 of 3 | 652 / 343 | accepted |  |
| nostr-02.yakihonne.com | no limits listed | 3 of 3 | 444 / 360 | accepted |  |
| nostr.21crypto.ch | max message 131072 | 3 of 3 | 231 / 119 | accepted |  |
| nostr.azzamo.net | max message 131072 | 3 of 3 | 424 / 372 | accepted |  |
| nostr.bitcoiner.social | max message 131072 | 3 of 3 | 425 / 254 | rejected: web of trust |  |
| nostr.data.haus | max message 131072 | 3 of 3 | 2729 / 836 | accepted |  |
| nostr.sathoarder.com | no limits listed | 3 of 3 | 574 / 160 | accepted |  |
| nostr.stakey.net | max message 131072 | 3 of 3 | 408 / 146 | accepted |  |
| relay.angor.io | max message 131072 | 3 of 3 | 340 / 90 | accepted |  |
| relay.illuminodes.com | no limits listed | 3 of 3 | 304 / 306 | accepted |  |
| relay.nostr.net | max message 262144 | 3 of 3 | 295 / 213 | accepted |  |
| relay.nostr.wirednet.jp | max message 131072 | 3 of 3 | 632 / 462 | accepted |  |
| relay.nostrcheck.me | max message 262144; max content 65536; max tags 2000 | 3 of 3 | 165 / 2767 | accepted |  |
| relay.damus.io | max message 1000000 | 2 of 3 | 297 / 363 | accepted | HTTP 503 |
| relay.primal.net | max message 1000000 | 2 of 3 | 298 / 352 | accepted | no Tor exit circuit in time |
| relay.snort.social | max message 524288 | 2 of 3 | 244 / 298 | accepted | collect connect: Tor stream error (see NIP-11 column) |
| eden.nostr.land | payment_required; max message 65535; max tags 2000 | 0 of 3 |  |  | rejected by relay: restricted: Pay on https://nostr.land for access. |
| inbox.azzamo.net | max message 131072 | 0 of 3 |  |  | rejected by relay: This event kind is not accepted on this inbox rela |
| nos.lol | NIP-11: Tor exit timeout | 0 of 3 |  |  | collect connect: Tor exit timeout; Tor exit timeout |
| nostr-pub.wellorder.net | 503 Service Unavailable | 0 of 3 |  |  | HTTP 503 |
| nostr-relay.nokotaro.com | 403 Forbidden | 0 of 3 |  |  | HTTP 403 |
| nostr.coincrowd.fund | NIP-11: Tor exit timeout | 0 of 3 |  |  | Tor exit timeout |
| nostr.einundzwanzig.space | restricted_writes | 0 of 3 |  |  | rejected by relay: NIP-05 verification needed to publish eve |
| nostr.fmt.wiz.biz | NIP-11: Tor exit timeout | 0 of 3 |  |  | Tor exit timeout |
| nostr.land | payment_required; max message 65535; max tags 2000 | 0 of 3 |  |  | rejected by relay: restricted: Pay on https://nostr.land for access. |
| nostr.massmux.com | NIP-11: Tor exit timeout | 0 of 3 |  |  | Tor exit timeout |
| nostr.mom | NIP-11: Tor exit timeout | 0 of 3 |  |  | Tor exit timeout; Tor stream error (see NIP-11 column) |
| nostr.openordex.org | NIP-11: Tor exit timeout | 0 of 3 |  |  | Tor exit timeout |
| nostr.oxtr.dev | 502 Bad Gateway | 0 of 3 |  |  | Tor exit timeout; rejected by relay: Write error: mdb_txn_commit: No space left on devi |
| nostr.rocks | NIP-11: TLS error (expired certificate) | 0 of 3 |  |  | TLS error |
| nostr.sandwich.farm | NIP-11: hostname lookup failure at the exit | 0 of 3 |  |  | Tor stream error (see NIP-11 column) |
| nostr.sebastix.dev | payment_required; max message 524288; max content 102400; max tags 2500 | 0 of 3 |  |  | post WebSocket protocol error: Connection reset without closing handshake; post closed |
| nostr.thank.eu | restricted_writes | 0 of 3 |  |  | rejected by relay: NIP-05 verification needed to publish eve |
| nostr.wine | payment_required; restricted_writes; max message 524288; max tags 4000 | 0 of 3 |  |  | HTTP 403 |
| offchain.pub | NIP-11: connection refused | 0 of 3 |  |  | Tor stream error (see NIP-11 column) |
| purplepag.es | max content 131072; max tags 2000 | 0 of 3 |  |  | rejected by relay: kind 4242 is not allowed |
| relay.0xchat.com | NIP-11: hostname lookup failure at the exit | 0 of 3 |  |  | Tor stream error (see NIP-11 column) |
| relay.bitcoinpark.com | 502 Bad Gateway | 0 of 3 |  |  | HTTP error at handshake; Tor exit timeout |
| relay.bullishbtc.com | NIP-11: hostname lookup failure at the exit | 0 of 3 |  |  | Tor stream error (see NIP-11 column) |
| relay.current.fyi | NIP-11: hostname lookup failure at the exit | 0 of 3 |  |  | Tor stream error (see NIP-11 column) |
| relay.fountain.fm | no limits listed | 0 of 3 |  |  | posted but not found when collected |
| relay.goodmorningbitcoin.com | no limits listed | 0 of 3 |  |  | rejected by relay: we are rebuilding the trust network, plea |
| relay.hodl.ar | NIP-11: TLS error (unknown issuer) | 0 of 3 |  |  | TLS error |
| relay.lanavault.space | max message 131072 | 0 of 3 |  |  | rejected by relay: Lana relay: not a Lana kind and not a reg |
| relay.lexingtonbitcoin.org | no limits listed | 0 of 3 |  |  | rejected by relay: we are rebuilding the trust network, plea |
| relay.minibits.cash | max message 131072 | 0 of 3 |  |  | rejected by relay: the event doesn't match the allowed filte |
| relay.mostr.pub | 301 Moved Permanently | 0 of 3 |  |  | HTTP error at handshake; Tor stream error (see NIP-11 column) |
| relay.mutinywallet.com | NIP-11: hostname lookup failure at the exit | 0 of 3 |  |  | Tor stream error (see NIP-11 column) |
| relay.nos.social | max message 262144 | 0 of 3 |  |  | rejected by relay: kind not allowed |
| relay.nostr.band | NIP-11: Tor exit timeout | 0 of 3 |  |  | Tor exit timeout |
| relay.nostr.bg | NIP-11: hostname lookup failure at the exit | 0 of 3 |  |  | Tor stream error (see NIP-11 column) |
| relay.nostr.info | max message 131072 | 0 of 3 |  |  | rejected by relay: not accepted by this relay |
| relay.nostrdice.com | NIP-11: hostname lookup failure at the exit | 0 of 3 |  |  | Tor stream error (see NIP-11 column) |
| relay.nostrich.land | NIP-11: hostname lookup failure at the exit | 0 of 3 |  |  | Tor stream error (see NIP-11 column) |
| relay.nostromo.social | max message 131072 | 0 of 3 |  |  | rejected by relay: not on white-list |
| relay.nostrplebs.com | max message 131072 | 0 of 3 |  |  | rejected by relay: you do not have a Nostr Plebs NIP-05. |
| relay.noswhere.com | no limits listed | 0 of 3 |  |  | posted but not found when collected |
| relay.nsec.app | NIP-11: Tor exit timeout | 0 of 3 |  |  | Tor exit timeout |
| relay.orangepill.dev | payment_required; restricted_writes; max message 524288; max content 102400; max tags 2500 | 0 of 3 |  |  | post closed |
| relay.verified-nostr.com | NIP-11 failed: no HTTP response (0 bytes read, read timed out) | 0 of 3 |  |  | HTTP error at handshake |

"NIP-11" shows the relay's `limitation` values when it returned them; fields not shown were absent or false. A NIP-11 "hostname lookup failure" means the Tor exit could not resolve the name (these hosts look dead). "Tor stream error" in the Failure column is the same error, or a refused connection for offchain.pub.

### Reliable through Tor (3 of 3 round trips)

Post / collect medians in milliseconds: nostr.21crypto.ch (231 / 119), relay.angor.io (340 / 90), relay.illuminodes.com (304 / 306), relay.nostr.net (295 / 213), nostr.stakey.net (408 / 146), nostr.sathoarder.com (574 / 160), nostr.azzamo.net (424 / 372), nostr-02.yakihonne.com (444 / 360), nostr-01.yakihonne.com (652 / 343), relay.nostr.wirednet.jp (632 / 462), nostr.bitcoiner.social (425 / 254), nostr.data.haus (2,729 / 836, slow), relay.nostrcheck.me (165 / 2,767, slow to return events).

nostr.bitcoiner.social accepted the small events but refused the 60 KB one ("not in our web of trust"), so it is a poor fit for larger payloads. The other twelve accepted the 60 KB event.

### Mostly (2 of 3)

relay.primal.net (298 / 352; the failed attempt got no exit circuit in time), relay.damus.io (297 / 363; the failed attempt got HTTP 503 again, as in the first experiment) and relay.snort.social (244 / 298; one collect connection failed with a Tor stream error). All three accepted the 60 KB event.

### Why the other 44 relays failed

Counting the 135 failed attempts out of 180 (all 60 relays, including the 2 of 3 ones):

- **Refused by the relay's own rules, 43 attempts:** NIP-05, web-of-trust or white-list required (nostr.einundzwanzig.space, nostr.thank.eu, relay.nostrplebs.com, relay.nostromo.social, relay.lexingtonbitcoin.org, relay.goodmorningbitcoin.com); kind 4242 not allowed (purplepag.es, relay.nos.social, relay.minibits.cash, relay.lanavault.space, relay.nostr.info, inbox.azzamo.net); payment (nostr.land, eden.nostr.land); and one relay with a full disk (nostr.oxtr.dev). These are policy or relay faults, not Tor.
- **Tor stream error, 30 attempts:** hostname lookup failure at the exit (relay.current.fyi, relay.0xchat.com, relay.nostr.bg, relay.mutinywallet.com, relay.nostrich.land, nostr.sandwich.farm, relay.nostrdice.com, relay.bullishbtc.com) and a refused connection (offchain.pub).
- **Tor exit timeout, 26 attempts:** nos.lol, relay.nostr.band, nostr.mom, nostr.fmt.wiz.biz, nostr.openordex.org, nostr.coincrowd.fund, relay.nsec.app, nostr.massmux.com. Several exits were tried per relay and all timed out. That fits those hosts not answering Tor exits, but this survey cannot prove it.
- **HTTP errors at the handshake, 17 attempts:** 403 (nostr.wine, nostr-relay.nokotaro.com), 503 (nostr-pub.wellorder.net, relay.damus.io) and other 4xx or 5xx. I did not check who runs the blocking proxy, so "Cloudflare" is a guess I do not make.
- **Connection closed or reset while posting, 6 attempts** (relay.orangepill.dev, nostr.sebastix.dev).
- **TLS, 6 attempts:** nostr.rocks has an expired certificate; relay.hodl.ar's certificate has an unknown issuer.
- **Accepted but not found on the second circuit, 6 attempts:** relay.noswhere.com and relay.fountain.fm (3 of 3 each). They may not serve this kind back, or may delay it; not investigated.
- One attempt at relay.primal.net got no exit circuit in time.

### Onion relays

Not tested here. `arti-client` 0.49 has an `onion-service-client` feature, but this experiment was not built with it, and I had no `.onion` relay address I could vouch for. The app has since added the one onion address a listed relay publishes (`internet/src/relays.rs`).

### Caveats

One day, one home connection, one location. Tor exits are chosen at random, so a relay that timed out here may work from another exit, and the reverse. Relay policies change. relay.damus.io and relay.primal.net each passed only 2 of 3, so even well-known relays are not certain. Three attempts per relay is a small sample: 3 of 3 does not mean 100%. A pass says nothing about whether a relay keeps an event until its expiry, or whether it would apply web-of-trust or rate rules to repeated posting, which this one-off test would not reveal.

## Not measured

- **Battery.** It cannot be measured here and no estimate is offered.
- Onion-service relays, and relays other than the 60 listed in the survey.
- Real phones, and real 4G or 5G networks. The emulator shares this computer's connection.
- Keeping Arti running for hours, repeated circuit building, or behaviour when the network changes.
- Whether relays actually delete events at the expiration time, or keep the 60 KB events.
- More than one relay at the 60 KB size, and collecting several labels (open question 2 in the proposal).
- The in-app size, with Arti inside `libyap_android.so`.

## Caveats on the first run

- Single runs. Times varied a lot between runs (see primal.net's connect time) and the emulator numbers share the desktop's network.
- Relay policies change; all failures above were observed on 5 December 2026 only.
- The emulator used was `yap-ui28` (x86_64), started with default settings.
- Tor exits are chosen at random each time, so a relay that failed here may work from another exit.

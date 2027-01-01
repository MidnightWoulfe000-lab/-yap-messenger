# Local mesh v2: the nearby link layer

**Status: running in the app.** This page describes how nearby phones find each other and link
up over Bluetooth and Wi-Fi. It is for anyone working on the nearby messaging code
(`MeshHub.kt`, `MeshBluetooth.kt`, `MeshWifi.kt`, `LocalMesh.kt`, `MeshService.kt`).

- I tried nearby messaging on several of my own phones in November 2026, including a message
  passed on through a middle phone. Range, the number of phone models it works on and battery
  use haven't been measured.
- It has been reviewed with AI tools, not independently audited.
- Related: Wi-Fi with no router is in
  [local mesh v3](local-mesh-v3-proximity-wifi.md). What phones carry for each other, and how
  copies are limited, is in [mesh v3.1](local-mesh-v3.1-group-envelopes.md). Pairing is in
  [encrypted pairing](encrypted-pairing.md).

## Why

- Wi-Fi gives more range and speed than Bluetooth and works with no internet: phones on the
  same network, or joined to one phone's hotspot.
- **Nothing a phone sends to strangers may be permanent or easy to track.** The first design
  broke this rule (audit findings 1 and 2 in the
  [security audit](../audit/2026-11-25-security-audit.md)): Bluetooth handed the permanent
  routing token to anyone who connected, and every phone that opened the pairing screen sent its
  identity key to every nearby phone.
- The app stays simple. There is one switch, **Turn on nearby messaging**. Which radio carries a
  message is invisible. Wi-Fi on a shared network needs no runtime permission; if Bluetooth
  permission is refused, Wi-Fi still runs.

## Design

### One link layer, several transports
- `MeshHub` (no Android dependencies, unit-tested on the JVM) owns framing, link IDs, the peer
  table, slots (max 12), timeouts, keepalive and duplicate handling.
- The transports (`MeshBluetooth`, `MeshWifi`, and the two in v3) only discover phones and open
  sockets, then call `MeshHub.attach(...)`. `LocalMesh` starts and stops them together.
- A frame is a 4-byte length, a 1-byte type and the payload, at most 65,555 bytes. Frame types:
  HELLO 1, ENVELOPE 4, ACK 5, KEEPALIVE 6, PAIR_FIND 7, GROUP_ENVELOPE 9, OFFER 11, WANT 12,
  PAIR_HANDSHAKE 17, PAIR_DATA 18, and 32 to 36 for Flare. Type 8 (the old DELIVERED) is
  retired, never reused and ignored if it arrives.

### Rotating link IDs
- Each phone has a random 16-byte **link ID** (`LinkIdentity`). A new one is made on every start
  of nearby messaging and every 10 to 20 minutes, with random jitter so that phones don't rotate
  together.
- On rotation every open link is closed and the transports advertise again. Links then reconnect
  under the new ID and queued ciphertext is retried. This costs a brief reconnect, which is the
  price of not keeping an ID alive for hours.
- The previous ID is remembered so that our own lingering adverts are not mistaken for another
  phone.
- The HELLO payload is the link ID (16 bytes) and a random per-link nonce (8). Nothing else.
- The link ID is used for discovery, for deciding who dials and for the peer table. The
  messaging route token and identity keys are never sent to find or name a link.

### Bluetooth
- Needs Android 10 or later.
- Its own service and characteristic UUIDs (ending `4301` and `4302`), so that old builds which
  exposed the route token never talk to these.
- The GATT characteristic (the small value a phone reads before connecting) returns version 2,
  the L2CAP port (2 bytes) and the link ID (16).
- Adverts carry only the service UUID. The device name is left out.
- The phone with the lower link ID dials. The other one dials too if no link has formed after a
  wait, because some phones cannot scan.

### Wi-Fi on a shared network or hotspot
- TCP server on port 47651 (any free port if that is taken).
- Discovery uses Android's `NsdManager` (mDNS), service type `_yapmesh._tcp`, service name
  `yap-<link ID in hex>`. The name rotates with the link ID.
- Many hotspots and routers block the multicast that mDNS needs, so every 20 seconds a phone also
  dials its Wi-Fi gateway (the hotspot phone) on port 47651. It never dials public addresses.
- Plain TCP. This is acceptable only because every envelope is end-to-end encrypted. The link is
  not authenticated, the same as the Bluetooth link.

### Duplicate links
Two phones can open two links to each other. Both sides must keep the **same** one, so the choice
uses only values both know. The better kind of link wins (Wi-Fi Aware, then Wi-Fi Direct, then
Wi-Fi network, then Bluetooth). Between two of the same kind, the one whose initiator sent the
lower (link ID, nonce) pair wins.

### Pairing over the mesh
Pairing bundles are not broadcast. A phone that scans another's QR code sends `PAIR_FIND` with
the 32-byte commitment from that code. Only the phone showing that code answers, and the two then
set up an encrypted channel over that one link. See
[encrypted pairing](encrypted-pairing.md).

## Passing messages on (store and forward)

A sender offers each envelope to nearby links and keeps it in its outbox until the recipient's
encrypted receipt arrives. A phone that is not the recipient may carry it, for up to 24 hours,
and offer it on. Phones first send an OFFER listing what they hold, the other side answers WANT,
and only what is wanted is sent. The recipient's receipt comes back the same way. The rules are
in [mesh v3.1](local-mesh-v3.1-group-envelopes.md) and live in Rust
(`endpoint/src/mesh.rs`, `carrying.rs`, `offers.rs`). A message passed through a middle phone is
covered by automated tests and by my own phone test above.

## Copies and effort stamps

An envelope starts with a limited number of copies: 96 for a one-to-one envelope and 255 for a
group one. The exact hand-over rules are in
[mesh v3.1](local-mesh-v3.1-group-envelopes.md) §1.3 and §1.4. There is no phone-wide
"delivered" signal, so other copies wander until they expire. That is on purpose: a phone never
announces which messages are its own.

**Effort stamp** (`EffortStamp.kt`). The sender finds 8 bytes so that
`SHA-256("Yap stamp v1\0" || relay key || stamp)` starts with 18 zero bits. That is about a
quarter of a million hashes, roughly 0.3 to 1 s on a mid-range phone, once per envelope. The
relay key is the envelope's identifier for carrying. Every phone checks a stamp with one hash
before the flood guard or any native work, and drops envelopes without a valid one. Carriers
pass the stamp on unchanged.

**Shortcomings:**
- The stamp slows spam from a phone. A laptop can still make many per minute, so flood slow mode
  and limited copies remain the main defences.
- A modified app can lie about how many copies it holds. That spreads its own messages and any it
  carries further. Flood slow mode and each phone's storage limits still bound what reaches any
  one phone.
- The stamp difficulty of 18 bits is a starting value, not tuned on low-end phones.

Tests: `SprayAndStampTest.kt` and `endpoint/tests/mesh_v31.rs`.

## Background running (MeshService)

Messaging has to keep working with the phone locked in a pocket.

- `SecureModel` is a process-wide runtime, not tied to a screen.
- `MeshService` is a foreground service (type `connectedDevice`), started when nearby messaging
  is on and a Yap screen is visible (Android 12 and later forbid starting it from the
  background). If Android kills the process, it restarts the service. It also restarts after a
  phone reboot if you left nearby messaging on (`BootReceiver`). That reboot restart hasn't been
  run on a real phone.
- While it runs, receiving, carrying and retries continue with no screen open.
- It holds a partial wake lock so links keep moving with the screen off. **This costs battery.**
  Stop it with **Pause** in the notification or in Connections.
- Its notification says only "Nearby messaging is on" and is hidden on the lock screen, because
  other people can see your phone.
- Some manufacturers (Xiaomi, Huawei, Samsung and others) kill background apps anyway. Yap asks
  you to exempt it from battery optimisation.

## Carried messages are stored separately

Your own messages are kept in the encrypted endpoint database. Messages carried for other people
are in a separate encrypted database, up to 10,000 envelopes or 64 MB. When it is full, the
oldest carried envelopes are deleted to make room. Your own outgoing messages have their own
quota (1,000 envelopes, 32 MB). See [local storage](local-storage-v1.md).

A flood of junk pushes real carried messages out sooner. Limited copies and the effort stamp
reduce that but don't stop it.

## Flood slow mode (FloodGuard)

If one phone sends far more messages than a person would, the mesh slows it down
(`FloodGuard.kt`). It applies to every envelope from a nearby link before any native work.

- Per link: more than 40 envelopes in a minute puts that link in slow mode, one envelope per 3 s
  for 5 minutes.
- Phone-wide: more than 100 in a minute across all links puts the phone in slow mode, one per
  second for 2 minutes. This catches spammers who reconnect under new IDs.
- Refused envelopes get no ACK, so honest senders keep and retry them. Honest carriers with a big
  backlog are slowed too.
- I rejected three other ideas. Telling fresh messages from carried ones can be faked, and signed
  stamps would record who carried what. Recognising a phone across reconnects contradicts
  rotating IDs. Letting phones warn each other about spammers lets a modified app accuse real
  users.
- The thresholds are starting values to be tuned in real crowds. Tests: `FloodGuardTest.kt`.

## What strangers can still see

- The Yap Bluetooth service UUID, the `_yapmesh._tcp` service type and an open port 47651 show
  that a phone runs Yap, though not whose it is.
- Someone who reads a phone's current link ID can claim it first and block that phone's links for
  at most one rotation period. Fixing this needs link authentication, which needs a
  specification.
- Envelope headers carry an address. Messages between friends use
  [rotating address labels](rotating-address-labels.md); the limits of that are described there.

## Tests

`android/app/src/test/java/org/yapmessenger/app/MeshHubTest.kt` runs on the JVM over real
loopback TCP: link and frame delivery, HELLO carrying only the random ID and nonce, rotation,
duplicate links, and rejection of oversized or unknown frames. The radios themselves need real
phones: see [testing on Android](../testing-android.md), "Nearby messaging over Wi-Fi".

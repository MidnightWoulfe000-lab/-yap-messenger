# Local mesh v3: Wi-Fi with no router (Aware and Direct)

**Status: running in the app.** Phones in range link over Wi-Fi with no router, hotspot or setup,
and drop off when out of range, as Bluetooth does but faster and further. This page is for anyone
working on `MeshWifiAware.kt` or `MeshWifiDirect.kt`. Read it with
[local mesh v2](local-mesh-v2.md).

- Wi-Fi Aware has linked my Pixel 9 Pro XL and Nothing Phone A063.
- Wi-Fi Direct and the Aware passphrase path haven't been tested on real phones.
- Reviewed with AI tools, not independently audited.

## Why

The [v2](local-mesh-v2.md) Wi-Fi path only works when phones are already on the same network,
which someone has to set up first. Nearby messaging should just work when phones are close.

## Design

Two transports plug into `MeshHub` beside Bluetooth and shared-network Wi-Fi. Framing, rotating
link IDs, duplicate handling, store and forward and the single "nearby messaging" switch are the
same. There are no new controls.

### Wi-Fi Aware (`MeshWifiAware.kt`), the main one
- Needs Android 10 or later and a Wi-Fi chip with Aware (phones finding each other directly, with
  no access point). Most recent Pixels and Samsungs have it; many budget phones don't.
- Every phone publishes and subscribes to the service `yapmesh`. The publish info is the 16-byte
  rotating link ID and nothing else. Discovery restarts on every rotation.
- Only the phone with the lower link ID starts a connection. It sends HELLO. The publisher opens
  a server socket, requests its side of the data path, waits 1.5 s, then sends READY with the TCP
  port and the link mode. Only then does the first phone request its side, connect to the other's
  IPv6 address on that port and hand the stream to `MeshHub`. Android only carries a port inside
  the data path for passphrase links, so the port travels in READY.
- At most 2 outgoing and 2 incoming setups run at once, because chips allow few data paths. Each
  times out after 30 s. Discovered peers are retried every 15 s.
- A data path is tried open (no passphrase) first. Without the 1.5 s wait, open paths failed
  between my two test phones; with it they formed first time. In case other phones refuse open
  links, after a failed setup the publisher switches that peer to a passphrase link and
  alternates until one works. The passphrase is a public constant in the source. It is **not** a
  security measure; it only satisfies phones that won't make open links. Envelopes stay
  end-to-end encrypted, and the link is unauthenticated, like Bluetooth.
- Aware isn't started towards a phone already linked over Bluetooth, which keeps its few slots
  for phones Bluetooth can't reach. It is started over a shared-network link.

### Wi-Fi Direct (`MeshWifiDirect.kt`), the fallback
- Runs when the phone has no Aware, or has it but it won't start (I have seen this on a Pixel 9
  Pro XL).
- Service discovery with one TXT record, `n=yap-<link ID hex>`, published again on rotation. The
  phone with the lower link ID asks to connect.
- Once a group forms, the client dials the group owner on the shared-network port (47651), where
  the owner is already listening. Idle groups are removed after 60 s.

### Permissions
- Android 13 and later: `NEARBY_WIFI_DEVICES` (declared `neverForLocation`). Android 12 and older:
  `ACCESS_FINE_LOCATION`. Asked together with the Bluetooth prompt. Refusing it leaves Bluetooth
  and shared-network Wi-Fi working.
- Also `ACCESS_WIFI_STATE` and `CHANGE_WIFI_STATE`, granted at install.

## Privacy

- Aware advertises only the rotating link ID. Aware uses randomised addresses per session; that
  is Android's behaviour, which I haven't checked.
- **Direct leaks a stable identifier.** Nearby phones can see the Wi-Fi Direct device address
  during discovery, and apps cannot rotate it. This breaks the rule that nothing sent to
  strangers may be trackable. It is why Direct is only a fallback.
- Advertising the service name shows that a phone runs Yap.

## Open questions and shortcomings

1. Should phones without Aware use Direct at all, given the fixed address?
2. Direct may show a system prompt on connect, and some phones drop their normal Wi-Fi while in a
   group.
3. The battery cost of Aware, Bluetooth and the background service together is unmeasured.

## Tests

`MeshHubTest.awareAndDirectDiscoveryAcceptOnlyOneLinkId` covers reading the discovery data only.
Everything to do with the radios needs real phones: see
[testing on Android](../testing-android.md), "Nearby messaging with no router".

# Internet v2, stage 2: wake-ups, showing the route, and direct through Tor

**Status: approved to build by the owner (6 December 2026). Not independently reviewed.**
Follows [stage 1](internet-v2-stage1.md), which the owner confirmed between two phones on
6 December 2026. No new cryptography: everything below carries the same sealed envelopes,
or sends small values to friends inside the existing end-to-end encrypted session, the same
way name and photo updates already travel.

## 1. Message details show how a message travelled

- Each message records the route it is **known** to have used, set by whichever transport
  actually handled it:
  - received: the transport that delivered the first copy that opened (**Nearby** or
    **Internet**, later **Direct**);
  - sent: each transport that confirmed it (the mesh's ack, the relays storing it, or a
    direct hand-over). More than one can be true.
- Message details shows one plain line, for example "Came over the internet (through Tor)"
  or "Sent nearby and over the internet". Nothing is shown when the route is not known
  (older messages). No hop counts, devices or relay names are invented or shown.

## 2. Wake-ups through UnifiedPush

- Settings, Network & connections: **Wake-ups** with two choices for now, **Just Yap** (as
  stage 1: every 30 s while open, every 15 min in the background with the mesh service) and
  **UnifiedPush** (needs a distributor app such as ntfy; Yap explains this and links to it).
  Default: UnifiedPush when a distributor is installed, otherwise Just Yap.
- With UnifiedPush on, Yap registers with the distributor and gets an endpoint URL. It sends
  that URL to friends **paired in person only** (the same rule as name updates), as a small
  hidden message in the existing encrypted session, and again whenever it changes. Turning
  UnifiedPush off sends friends an empty value so they stop.
- After a message to a friend is stored on the relays, the sender's Yap sends an empty POST
  to that friend's endpoint, **through Tor**. The push carries nothing: no sender, no content,
  no label. At most one wake-up per friend every 30 seconds.
- On a wake-up the phone collects at once (a short background job), then goes back to sleep.
- What the push provider learns: that this phone was woken, and when. Not by whom (it comes
  through Tor) or why. Anyone holding the URL could wake the phone; only friends get it, and
  the phone limits how often a wake-up makes it collect.
- **Ready for Google push:** wake-ups go through one small interface with UnifiedPush and
  Just Yap behind it. Google push (Play Store build) plugs in later as a third choice; it is
  not built or shown now, and no Google code is added.

## 3. Direct, phone to phone through Tor

- While Yap is open (and for a short while after a wake-up), the phone runs a Tor onion
  service through Arti and can be reached at its onion address.
- **The address (open question 1 in Internet v2), decided for stage 2:** one onion address
  per phone, replaced with a new one every week and whenever the user turns the feature off
  and on. It is sent only to friends paired in person, in the same hidden-message way as the
  push URL. Relays never see it. It is never sent to group-only contacts.
- Sending: the message goes to the relays straight away, as in stage 1. At the same time, on
  its own thread, if a friend's address is known and was refreshed within the week, Yap tries
  a direct connection (up to 60 seconds to connect, 15 to hand over) and waits for a receipt
  of custody. A slow or failed direct attempt never delays the message. A friend who fails is
  skipped for two minutes. A message may go both ways; duplicates are already dropped.
- Announcing: the address is sent to friends only after Tor reports the onion service
  published (up to three minutes), so their first attempt can work. If it never publishes, the
  service is stopped, the reason is logged and shown, and Yap tries again a minute later.
- Warm-up: when Yap comes to the foreground, it opens one connection to each friend with a
  fresh address (a zero-length keep-alive frame, ignored by the server) and closes it after
  20 seconds, so the circuit is ready before the user sends.
- Visible: Settings, Network and connections shows "Direct: starting / ready / couldn't
  start / off" and how many friends were reached directly in the last hour. The Mesh activity
  screen lists friends reached directly (connected now, or minutes ago, for an hour), kept in
  memory only. Hand-overs received from friends cannot be attributed to a friend, so they are
  not listed.
- Receiving: the onion service accepts only sealed envelopes, size-limited and rate-limited,
  and passes them to the endpoint's existing `receive`, which ignores anything it cannot open.
- Setting: **Direct when both are online**, on by default, under Messages over the internet.
- Costs stated honestly: it keeps a Tor connection open while Yap is open (battery, not yet
  measured), and onion service hosting in Arti is still marked experimental by the Tor
  Project.

## Not in stage 2

Google push itself, photos over the internet, mesh phones passing on strangers' messages,
and restricting who can find the onion service (Tor's client authorisation), which is a
possible later hardening.

## Tests

Unit tests for each piece, a fake-relay test for wake-up sending, a local test of the direct
hand-over without Tor, and the owner's two-phone test before anything is called working.

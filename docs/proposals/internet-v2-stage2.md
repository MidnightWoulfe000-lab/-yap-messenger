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

## 2. Wake-ups: UnifiedPush or built-in

- Settings, Network & connections: **Wake-ups** with three choices: **Just Yap** (as stage 1:
  every 30 s while open, every 15 min in the background with the mesh service),
  **UnifiedPush** (needs a distributor app such as ntfy; Yap explains this and links to it) and
  **Built-in (no extra app)**, added on the owner's decision of 6 December 2026.
  Default: UnifiedPush when a distributor is installed, otherwise Built-in.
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
- **Built-in (no extra app):** Yap itself keeps one quiet connection to a public ntfy server
  (ntfy.envs.net by default, one constant in the code; through Tor on 6 December 2026 ntfy.sh took 2 of 10 posts and ntfy.envs.net 10 of 10) and listens on its own private topic.
  - The topic is 40 random URL-safe characters made on the phone when the user switches to
    Built-in, and again on **New address**. Its address (`https://ntfy.envs.net/<topic>`) goes to
    friends exactly like a UnifiedPush address (the same `push_endpoint_set`, the same hidden
    message to friends paired in person), so the sending side is unchanged. Switching away
    clears the topic and tells friends to stop (an empty value). Anyone holding the topic can
    wake the phone, so it is only given to friends and can be replaced at any time.
  - Listening uses ntfy's JSON stream (`GET <topic>/json?since=...`), which sends a keepalive
    about every 45 seconds. Any `message` event makes Yap collect at once, through the same path
    and 30-second limit as UnifiedPush. `since` starts at the time of connecting and then the
    last message id, so nothing is replayed. After an error Yap waits 5 seconds, doubling to
    5 minutes, and tries at once when the network comes back. The topic is never logged.
  - Two levels, chosen by the user: **Connect directly** (the default; less battery; ntfy sees
    this phone's internet address and when it is woken, never who sent it or what it says) and
    **Through Tor** (ntfy cannot see the address; more battery). Through Tor the listening goes
    through Arti in native code, one call that waits up to five minutes for a message.
    Battery use of both is not yet measured.
  - Staying alive: Android needs a foreground service to keep a connection open. If nearby
    messaging's service is already running, the listener just runs inside it. Otherwise a small
    `WakeService` shows a quiet notification, "Yap is ready for new messages". It uses the
    `specialUse` foreground service type (Android 14 and later; the manifest says what it is for),
    not `dataSync`, which Android 15 limits to about six hours a day. It stops when Built-in is
    off or Messages over the internet is off, and starts again after the phone restarts.
  - What ntfy learns: that a topic it cannot link to a person was posted to, and when; the
    listening phone's address when connected directly. Not the sender (the post comes through
    Tor) and not any content. A public server can rate-limit or go away; Just Yap keeps working
    either way, and a self-hosted server could replace the constant later.
- **Ready for Google push:** wake-ups go through one small interface with UnifiedPush, Built-in
  and Just Yap behind it. Google push (Play Store build) plugs in later as a further choice; it is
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
- Setting: **Direct through Tor (fallback)**, under Messages over the internet. **Off by default
  as an emergency fallback (owner's decision, 6 December 2026):** the relays are fast enough that
  keeping an onion service and warm connections open costs more battery than it saves. The
  setting reads "Only when both phones are open. Uses more battery." Nothing else about direct
  changes when it is turned on.
- Costs stated honestly: it keeps a Tor connection open while Yap is open (battery, not yet
  measured), and onion service hosting in Arti is still marked experimental by the Tor
  Project.

## Speed (7 December 2026 branch; not yet tried on real phones)

The owner saw about 4 to 5 seconds from Send to the message being relayed, and 12 to 42 seconds
from a wake-up to the messages being collected. Nothing changes in the formats, the relay
ranking, the relay counts, or the rule of one Tor isolation group per label.

Sending:
- A queued message (text, photo, reply, group message, reaction) is posted at once instead of
  waiting for the 3-second pump, and Yap keeps pumping for 30 seconds after it, with a partial
  wake lock held while posts are in flight, so closing Yap straight after Send still posts it.
- Tor starts as soon as Yap is running (opening the identity, coming to the foreground, nearby
  messaging), not at the first send.
- The label's first three relays are tried side by side; the message counts as stored at the
  second relay's answer (the third carries on). The wake-up goes at the first relay's answer.
- Each label keeps its own isolation group and the relay connections it opened for 60 seconds
  idle. Opening a chat (and coming to the foreground, for the last two friends written to)
  opens those connections ahead of the send. **Limit:** the current sending label cannot be
  computed outside the endpoint, so this only works once a message to that friend has gone out
  in the same hour. A read-only endpoint operation giving the sending label would make it work
  for the first message too (needs a separate review; not done).

Live subscriptions (owner-approved 7 December 2026; not yet tried on real phones): the owner's
logs showed a collect taking 12 to 28 seconds after a wake-up, and a wake-up that arrived during
a running round was lost. So Yap now keeps live relay requests open for a window. Each hot label
has a request open on the first three relays of its ranking, on that label's own isolation group
(so its own circuit, as before), and stays open after the stored envelopes, so a new one reaches
the phone as the relay receives it. Envelopes are checked exactly as a collect checks them, shown
once however many relays send them, and handed to the endpoint at once. A dropped relay is tried
again after 1, 2, 5, 15, then 30 seconds, asking from a minute before the newest envelope seen.
The window is open while Yap is in the foreground, and until two minutes after the last of: a
wake-up, Yap going to the background, a message being sent, an envelope arriving. It then closes
and the connections are dropped. A wake-up inside the window starts nothing new; one outside it
opens the window straight away and does not wait for a collect that is already running. The old
collect round still runs as a catch-up: once when the window opens, beside the live requests, and
then every 15 minutes with the window closed (every 5 minutes with it open). **Battery trade-off:**
inside the window the phone holds up to 42 relay connections and the wake lock (at most four
minutes at a time, renewed while the window is open), and the pump keeps running; in the
foreground that is the same as before plus the open connections, and a quiet phone costs nothing
beyond the two minutes after each wake-up, send or message.

Receiving after a wake-up (the catch-up round): the hot labels (this hour, and the neighbouring hour near a boundary)
are asked first, two to a request and four requests at once, each delivering its envelopes as
it returns; the cold labels follow, six to a request, also side by side. Receiving connections
are not kept warm (each label still uses its own circuit, made when asked).

Logged (durations and counts only): send pressed to offered, thread wait, Tor ready, first and
second relay, the wake-up's start and length, woken to first envelope, woken to round finished.

Measured on the emulator (API 35, stated as emulator): Tor ready from launch 7.7 s, now
started at launch rather than at the first send. The emulator has no friends, so a real
send, the per-relay times and the wake-up round could not be measured; the before numbers are
the owner's phone logs above, and no after numbers on real phones exist yet.

## Not in stage 2

Google push itself, photos over the internet, mesh phones passing on strangers' messages,
and restricting who can find the onion service (Tor's client authorisation), which is a
possible later hardening.

## Tests

Unit tests for each piece, a fake-relay test for wake-up sending, a local test of the direct
hand-over without Tor, and the owner's two-phone test before anything is called working.

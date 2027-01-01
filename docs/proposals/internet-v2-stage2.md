# Internet v2, stage 2: wake-ups, showing the route, and direct through Tor

This adds to [stage 1](internet-v2-stage1.md): how a phone is woken for new messages, what
Message details says about the route, a direct phone-to-phone route, and faster, more reliable
relay use. It is for anyone working on `internet/` and the internet parts of the app. There is
no new cryptography: everything carries the same sealed envelopes, or sends small values to
friends inside the existing end-to-end encrypted session, as name and photo updates do.

**Status: built and in the app (debug builds). Reviewed with AI tools, not independently
audited.**

- Tried on my phones: built-in wake-ups, and messages and a photo arriving almost at once with
  the receiving phone closed.
- Not yet tried between two phones: UnifiedPush, the direct route, Message details' route line,
  relay health and onion relays.
- Left: Google push, large photos over the internet, and mesh phones passing on strangers'
  messages.
- Shortcomings: battery use isn't measured; onion service hosting in Arti is experimental.

## 1. Message details show how a message travelled

- Each message records the route it is **known** to have used, set by whichever transport
  actually handled it:
  - received: the transport that delivered the first copy that opened (**Nearby** or
    **Internet**, later **Direct**);
  - sent: each transport that confirmed it (the mesh's ack, the relays storing it, or a
    direct hand-over). More than one can be true.
- Message details shows one plain line, for example "Came over the internet (through Tor)"
  or "Sent nearby and over the internet". Nothing is shown when the route is not known
  (older messages). It names no devices or relays.

## 2. Wake-ups: UnifiedPush or built-in

- Settings, Network & connections: **Wake-ups** with three choices: **Just Yap** (as stage 1:
  every 30 s while open, every 15 min in the background with the mesh service),
  **UnifiedPush** (needs a distributor app such as ntfy; Yap explains this and links to it) and **Built-in (no extra app)**.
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
  (ntfy.envs.net by default, one constant in the code; in my test through Tor ntfy.sh took 2 of 10 posts and ntfy.envs.net 10 of 10) and listens on its own private topic.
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
- **The address (open question 1 in Internet v2):** one onion address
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
- Setting: **Direct through Tor (fallback)**, under Messages over the internet. **Off by default, as an emergency fallback:** the relays are fast enough that
  keeping an onion service and warm connections open costs more battery than it saves. The
  setting reads "Only when both phones are open. Uses more battery." Nothing else about direct
  changes when it is turned on.
- Cost: it keeps a Tor connection open while Yap is open (battery, not yet
  measured), and onion service hosting in Arti is still marked experimental by the Tor
  Project.

## Speed

Before this work I saw about 4 to 5 seconds from Send to the message being relayed, and 12 to 42 seconds from a wake-up to the messages being collected. Nothing changes in the formats, the relay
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

Live subscriptions: my phones' logs showed a collect taking 12 to 28 seconds after a wake-up, and a wake-up that arrived during a running round was lost. So Yap keeps live relay requests open for a window. Each hot label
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
started at launch rather than at the first send. The emulator has no friends, so a real send, the per-relay times and the wake-up round could not be measured there. The before numbers are from my phone logs above. On real phones I saw messages, and a photo, arrive almost at once, but I haven't recorded timings.

## Relay health and onion relays (not yet tried on real phones)

Two changes to the relay client. Nothing changes in the envelope, event tags, labels,
encryption, the one Tor isolation group per label, the post count (3), the collect count (5) or
the wake-ups.

### What is measured

For every relay operation (a post's OK, a collect's or live request's end-of-stored-events, a
refusal, a timeout, a failed connection, a NOTICE or CLOSED message) the phone records, per relay
host: the outcome, and for a refusal the relay's own reason text, classified as `rate-limited`,
`too-large`, `blocked` (`blocked:`, `restricted:`, `auth-required:`, `pow:` and similar),
`invalid`, `timeout`, `connect-failed` or `other`. The first 60 characters of the raw reason are
kept for the log. A failed handshake with an HTTP answer is classified by its status (429 is
`rate-limited`, 401 to 403 `blocked`).

The record is in memory only and starts empty each time Yap starts. It holds relay hosts, counts,
a kind, the reason text and a time, and nothing about chats, labels or messages. Nothing is
written to disk.

### Thresholds

- A relay is unhealthy after 3 failures in a row, not counting `too-large` and `invalid`
  (those say the relay answered and disliked that event; they neither count nor reset).
- Unhealthy for 5 minutes, then 15 on the next failure after that, then 60 (and 60 after).
- One success (a stored post, or a request that reached its end) makes it healthy and starts
  the sequence again from 5 minutes.
- A live request to an unhealthy relay waits until its back-off ends before reconnecting.

### Rendezvous: why a message is still found

Health data is local to each phone, so it must not change where a label's messages are. It does
not reorder the ranking: for each label the ranking is SHA-256(label || relay URL), the same on
every phone. Health only decides two small things, and both stay inside the same five relays.

- **Posting** walks the label's ranking and takes the first 3 relays it does not skip. It skips
  an unhealthy relay only while (relays skipped + relays that have failed) is below 2, which is
  the collector's reach (5) minus the post count (3). The k-th relay a post uses is therefore
  at position k - 1 + 2 at most, so every relay holding the message is among the first 5.
- **Collecting** always asks the first 5 relays of the ranking, whatever its own health data
  says, and adds one more down the ranking for each of those it considers unhealthy (so it
  still asks five working ones). Health only ever adds to what a collector asks.

So for any health data on the sender and any on the receiver, every relay that holds the
message is one the receiver asks. This is the same guarantee as before this change, and it has
the same limit: if three or more relays fail during one post (real failures, not skips), the post
goes below the fifth and a collector finds it only when its own health data happens to have
added that relay. Live requests ask the first 3 relays, plus the 4th and 5th only while an
earlier one is unhealthy, so three working relays stay open; they are the fast route, and the
periodic collect round (which asks all five) is what guarantees the message is found.

The code comment is in `internet/src/relays.rs` (above `PostWalk`). The test is
`a_message_is_found_when_sender_and_receiver_hold_different_health_data` in
`internet/tests/fake_relay.rs`: nine fake relays, seven pairs of different unhealthy sets for
sender and receiver (including everything unhealthy on both sides), and in each the post lands
within the first five of the ranking and the receiver collects it. Other tests cover the
refusal log and back-off (`refusals_are_measured_and_a_relay_that_keeps_failing_is_left_alone`),
the live spares, and the unit rules in `internet/src/health.rs` and `relays.rs`.

### What the app shows

Native `internet_relay_health {path}` gives `{relays:[{host, ok, refused, timeouts,
connect_failed, last_reason, unhealthy_until_ms}]}`, and a post's result has `refused:[{host,
kind}]`. The app logs a refusal to the nearby log once per relay and kind in 10 minutes
("internet: relay.example refused: rate-limited"). The Relays page adds one factual line under a
relay when there is something to say ("Refused 3 · rate-limited", "Not answering · trying again
in 4 min"). Relays that have not answered in the last hour but have something to say are listed
after the others.

### Onion relays

A relay entry may carry an onion address (the onion host; the scheme is found by probing). It is
the same relay with the same storage, so it does not change the rendezvous: the ranking still
uses the clearnet URL only.

**The onion route never slows a send or receive.** Every real post, collect and live connection
uses the clearnet address until the onion route has been proved. Proving is a background probe,
run beside the Tor warm-up (once Tor is ready, and then from the periodic tick), never inside a
send. It tries `ws://` and then `wss://` on the onion host through the existing Arti connector
(the onion client support `direct.rs` uses), with a 5 second limit each. Only a probe that has
completed a WebSocket handshake with the relay makes the onion route preferred, with the scheme
that worked. A probe runs at most once per back-off period (5 minutes, then 15, then 60 after
each failed probe), and the app logs the result once per period: "internet: <host> onion route
works (ws)" or "onion route not reachable".

Once preferred, a real connection tries the onion route first with the same 5 second limit. If
it fails, the same call goes straight on to clearnet, the preference is dropped, and the route is
probed again only after the back-off. A failed onion connection is recorded as `connect-failed`
for the onion route only and does not count against the relay itself. Native op:
`internet_onion_probe {path}` gives `{probed:[{host, scheme}]}`. Tests in `fake_relay.rs` show
that a hanging onion service is never dialled by real traffic, that a probe tries `ws` then
`wss`, that a proved route is used, and that a failing preferred route falls back at once.

An address may only be added when it can be sourced (the relay's NIP-11 document, or its
operator's own documentation), with the source in a comment beside it. Checked by fetching `https://<host>` with `Accept: application/nostr+json` for all 16 relays:

| Relay | Onion address | Source |
| --- | --- | --- |
| relay.nostr.net | `gpatxsm6gqqehe4i7ibqihhtannmhzxrj3zcp7vxrresj4hpeypdrdyd.onion` | its own NIP-11 description: "Available over tor: ..." |

The other 15 relays' documents name no onion address, and none is listed for them. The operator
documents no scheme or port, which is why the probe tries both. **Not tried through Tor:**
whether this onion service answers at all needs a real-phone check (the log line above says).

## Not in stage 2

Google push itself, photos over the internet, mesh phones passing on strangers' messages,
and restricting who can find the onion service (Tor's client authorisation), which is a
possible later hardening.

## Tests

Unit tests for each piece, a fake-relay test for wake-up sending, a local test of the direct
hand-over without Tor, and a two-phone test before anything is called working.

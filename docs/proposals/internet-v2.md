# Yap over the internet, with nothing to set up

This is the plan for messages between friends who aren't near each other. It is for anyone
working on Yap's internet routes. The details of what was built are in
[stage 1](internet-v2-stage1.md) and [stage 2](internet-v2-stage2.md).

**Status: partly built and running in the app (debug builds). Reviewed with AI tools, not
independently audited.** It adds no cryptography: every part is an existing, published design
(libsignal, Yap's outer layer and hourly labels, Tor through Arti, Nostr).

**Decided**
- Yap chooses the route, not the user: directly when both phones are online, held for later on
  relays when one is offline, and over the mesh when there is no internet.
- Nothing to set up. No mailboxes, servers, accounts or Tor apps. Choices live in Settings.
- I pay for no servers, apart from possibly one tiny wake-up service (§5).
- Wake-ups through Google are planned, with ntfy (or another UnifiedPush provider) for people
  who don't want Google.

**Built**
- Held for later on free Nostr relays through Tor, confirmed between two of my phones.
- Wake-ups: built-in (a public ntfy server), UnifiedPush, or periodic checks ("Just Yap").
  Built-in wake-ups work between two phones.
- Direct phone to phone through Tor, off by default. Not yet tried between two phones.

**Left**
- Google push, in a Play Store build.
- Large photos over the internet.
- Phones with signal passing nearby messages on to the relays (§6).
- The mailbox and friend-holding extras (§7).

**Shortcomings**
- Relays can see that someone on Tor posted or asked for a label, when, and how big it was.
  Timing can hint that several requests belong together.
- Relays may keep sealed data past its expiry, may refuse or disappear.
- Battery and data use haven't been measured.

## Why

The old internet relay filed every message under one fixed mailbox, which would have linked the
[hourly addresses](rotating-address-labels.md) back together, could not deliver to groups, and
needed a fixed mailbox that must never reach nearby traffic. It has been removed. This design
replaces it. Flare's "Your friends" mode ([Flare](flare-v1.md)) also needs the internet.

**Compression:** no general compression of messages. Sealed data can't be compressed, text is
too short to gain and photos and voice notes are already compressed. Documents may be
compressed on the sender's phone before sealing, once that has been reviewed (§8).

## 1. The routes

Every message is the same end-to-end encrypted libsignal message, wrapped in the same outer
layer and addressed by the same hourly label as on the mesh. Only the way it travels differs. A
message may go by more than one route: each has its own ID, duplicates are dropped, and the
first copy to arrive wins.

| Route | When | How |
| --- | --- | --- |
| Mesh | No internet, or the friend is nearby | Bluetooth and Wi-Fi |
| Direct | Both phones online | Phone to phone through Tor (§2) |
| Held for later | The friend is offline | Left sealed on three free public Nostr relays, reached through Tor (§3) |

## 2. Direct, through built-in Tor

- Yap includes Tor through **Arti**, the Tor Project's Rust implementation. The user never sees
  it.
- While Yap is open, a phone can be reached at its own **onion address** (a Tor address), so
  neither phone learns the other's internet address and no router or mobile network needs
  setting up.
- The address is sent only to friends added in person, inside the existing encrypted session,
  and replaced weekly ([stage 2](internet-v2-stage2.md) §3).
- It costs battery, so it is off by default. The held-for-later route is used otherwise.

## 3. Held for later, on free Nostr relays

- **Nostr** is an open network of independently run relays that store small signed events for
  anyone, for free. Yap stores each sealed envelope as one Nostr event, tagged with its hourly
  label, on three relays from a built-in list, so one relay going down loses nothing.
- **No new identity:** Nostr requires each event to be signed. Yap signs each with a fresh
  random key used once, so events can't be linked by their signer.
- **Always through Tor**, so a relay doesn't see the internet address of whoever posts or
  collects.
- **Collecting:** the friend's Yap asks the relays for events tagged with the labels it expects
  for the last 25 hours ([rotating labels](rotating-address-labels.md) §3 and §4) and ignores
  anything it can't open.
- **Linking.** Asking one relay for several labels at once tells it those labels belong
  together. Yap uses one Tor circuit per label and one label per request
  ([stage 1](internet-v2-stage1.md), "Collecting").
- **Expiry:** events carry Nostr's expiration tag matching the envelope's lifetime.
- **Limits:** each relay sets its own size and rate limits. Text fits easily. Large photos
  may not (open question 3).
- The relay list is built into the app. Letting people add their own relay by QR code is an
  idea, not built.

## 4. Groups

Group messages already have their own labels on the mesh. The held-for-later route stores them
the same way under the group label.

## 5. Waking up for new messages

| Option | Speed | Battery | Who learns what | State |
| --- | --- | --- | --- | --- |
| Google push | Instant | Lowest | Google sees when your Yap gets a wake-up, never the message or who sent it | Planned |
| UnifiedPush | Instant | Low | The provider you choose (for example ntfy) sees when; Google sees nothing. Needs a small extra app | Built |
| Built-in | Instant while connected | A little more | A public ntfy server sees when, and your address unless you choose "Through Tor" | Built |
| Just Yap | Within minutes, or instant while a connection is kept open | A little more | No one beyond the relays | Built |

- A wake-up carries no message, only "check now". The phone then collects through Tor.
- The idea is that Standard security uses Google push by default once it exists, and Private
  and Enhanced never do.
- **Google push needs a sender**: something must hold Yap's Google key. I will run a tiny
  service on a free cloud tier. It learns that a wake-up was asked for, and when, never the
  message or who sent it. Which provider, and how it avoids logs or linking wake-ups to the
  phones asking, is open (question 4).
- **Two builds:** Google's push library is closed-source, and stores such as F-Droid won't
  carry an app that includes it. So there will be a **Play Store build** with Google push and a
  **fully open build** without it.

## 6. Keeping the internet and the mesh apart

- Nothing sent over the internet carries an identifier that is also used on the mesh, apart
  from the hourly labels both share by design.
- **Passing nearby messages on to the internet (not built).** A phone on the mesh that has
  signal may take strangers' sealed messages off the mesh and post them to the relays, which
  helps at a festival where only some phones have signal. It is to be a switch in Settings, on
  by default, which Enhanced security switches off. The phone can't open the message and learns
  only its hourly label, which carriers see anyway. It costs that phone some data and battery.

## 7. Optional extras (not built)

- **"Use this phone as a mailbox":** one switch on an old phone left plugged in at home,
  reachable through Tor, holding its owner's and their friends' messages. Briar's "Briar
  Mailbox" does the same.
- **Friends holding messages for each other:** an online friend's phone could hold a sealed
  text for another friend. It needs care not to reveal who is friends with whom.

## 8. Storage and size

- Relays hold only sealed envelopes, only until they expire.
- A sealed text message is roughly half a kilobyte (not measured), so space isn't the limit;
  media and relay rate limits are.
- Documents may be compressed (for example with zstd) before sealing. Compression before
  encryption can leak information through sizes, so this needs a review first.

## First experiment

[experiments/arti-nostr](../../experiments/arti-nostr/) measured Arti and public Nostr relays
on Windows and the x86_64 emulator. These are single runs on a home connection, not real phones
or mobile networks, and battery was not measured.

- **Starting Tor:** about 2.5 s from nothing on Windows and 3.8 s on the emulator; about 1 s when
  reused on Windows. One emulator restart took 13.6 s, which is not explained.
- **Size:** about 6 MB for a stripped standalone program with Arti, which is an upper bound.
- **Relays through Tor were the weak point.** Of six well-known free relays, only
  relay.primal.net worked every time (6 of 6). Posting took 0.2 to 0.4 s and collecting 0.2 to
  0.3 s over a separate Tor circuit. relay.damus.io accepted posts but often answered "busy"
  (503). The other four failed to connect through Tor; they may block or throttle it. No relay
  refused an event because of its content.
- **Size limits:** a 60 KB event was accepted by both relays that worked.

So the relay list can't simply be popular relays. It needs relays known to accept Tor.

## Relay survey

A second run tested 60 public relays through Tor, three round trips each, on one home
connection from Windows. The full table is in
[experiments/arti-nostr/README.md](../../experiments/arti-nostr/README.md).

- **Reliable (3 of 3): 13 relays**, most posting in 0.2 to 0.7 s and collecting in 0.1 to 0.5 s,
  for example relay.nostr.net, nostr.21crypto.ch, relay.angor.io, nostr.bitcoiner.social and the
  two yakihonne relays. Two more were slow.
- **Mostly (2 of 3): 3 relays**, including relay.primal.net and relay.damus.io.
- **60 KB:** 15 of the 16 relays tried accepted it. One refused it as "not in our web of trust".
- **Why the rest failed:** the relay's own rules (identity checks, allow-lists, payment, the
  test event kind not allowed), hosts that look dead, timeouts at the Tor exit (which fits Tor
  blocking but is not proven), and HTTP and certificate errors.
- **Not tested:** .onion relays, other days and places, real phones.

Enough free relays accept Yap's traffic through Tor to pick three with spares. Relays change
their rules and disappear, so the built-in list needs checking regularly.

## Open questions

1. Onion addresses: decided in [stage 2](internet-v2-stage2.md) §3.
2. How to collect several labels without telling a relay they belong together: one circuit per
   label for now. Timing is still a hint.
3. Media over the held-for-later route: size limits, splitting into pieces, or only small
   media, with larger files going direct or over the mesh.
4. The Google push sender: which free cloud provider, and keeping it log-free and unable to
   link wake-ups.
5. Two builds (§5). Decided.
6. Passing strangers' messages on to the internet (§6): decided, not built. Data and battery
   limits for the phone doing it are open.
7. What happens when a relay disappears or misbehaves (drops events, floods junk). Stage 2
   backs off unhealthy relays.
8. Abuse: someone filling relays or a friend's mailbox. Yap's effort stamp may be reusable;
   relays apply their own limits.
9. Measurement on real phones: battery with Arti, time to first connection, delivery delay with
   each wake-up option.

## Later ideas

- **A shared pool of volunteer relays:** anyone running a relay chooses how much to share with
  every Yap user. Needs a way to find relays without a central list, defences against spies and
  abuse limits.
- **Storage allotments through anonymous tokens** (Privacy Pass): a relay gives each person a
  fixed amount of space without learning who they are.
- **Funding:** grants such as NLnet or NGI Zero, and donations, if Yap ever runs its own relays.

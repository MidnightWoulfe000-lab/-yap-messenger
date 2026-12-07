# Proposal: Yap over the internet, with nothing to set up

**Status: draft for the owner's decisions and an outside review; do not implement.**
Written 5 December 2026 from a conversation with the owner. Nothing here is built,
tested or measured. Per `AGENTS.md` it changes routing, adds new transports and touches
what relays and other services can learn, so it needs its own written review before any
code is written. It invents no cryptography: every part below is an existing, published
design (libsignal, Yap's outer layer and hourly labels, Tor through Arti, Nostr), and how
they are combined is what the review must check.

**Audience: the owner and reviewers.**

## Why

Yap works nearby today. Over the internet it does nothing: the old relay
(`relay-server/`, removed on 7 December 2026) was switched off because it files every message
under one fixed mailbox, which would link the [hourly addresses](rotating-address-labels.md)
back together, it cannot deliver to groups, and a fixed mailbox must never reach nearby
traffic ([local mesh v3.1](local-mesh-v3.1-group-envelopes.md), "Not covered"). Flare's
"Your friends" mode ([Flare](flare-v1.md)) also needs the internet.

## What the owner has decided (5 December 2026)

1. **Three ways a message travels:** directly when both phones are online, held for
   later when one of them is offline, and over the mesh when there is no internet.
   **Yap chooses the route**, not the user, the same way there is one "nearby messaging"
   switch.
2. **Nothing to set up.** A normal person installs Yap, adds a friend and it works, like
   WhatsApp. No mailboxes, servers, accounts or Tor apps. Choices live in Settings for
   people who want them.
3. **Security is a level people choose** (Standard, Private, Enhanced). Each option below
   says which levels allow it.
4. **The owner pays for no servers**, apart from possibly one tiny wake-up service (§5).
5. **How the phone wakes up for new messages is the user's choice:** Google push,
   UnifiedPush, or Just Yap (§5). **Standard defaults to Google push** (owner, 5 December
   2026), so messages arrive instantly for most people. Private and Enhanced do not use it.
6. **Compression:** no general compression of messages. Sealed data cannot be compressed,
   text messages are too short to gain and photos and voice notes are already compressed.
   Documents may be compressed on the sender's phone before sealing, once reviewed (§8).
7. Set aside for now: a shared pool of volunteer relays with a contribution share, and
   storage allotments through anonymous tokens (Privacy Pass). Both are recorded at the
   end as later ideas.

## 1. The routes

Every message is the same end-to-end encrypted libsignal message, wrapped in the same
outer layer and addressed by the same hourly label as on the mesh. Only the way it
travels differs. A message may go by more than one route at once: each has its own ID,
duplicates are already dropped, and the first copy to arrive wins.

| Route | When | How |
| --- | --- | --- |
| Mesh | No internet, or the friend is nearby | As today |
| Direct | Both phones online | Phone to phone through Tor (§2) |
| Held for later | The friend is offline | Left sealed on three free public Nostr relays, reached through Tor (§3) |

## 2. Direct, through built-in Tor

- Yap includes Tor through **Arti**, the Tor Project's Rust implementation, alongside
  Yap's own Rust code. The user never sees it.
- While Yap is active, a phone can be reached at its own **onion address**, so neither
  phone learns the other's internet address and no home router or mobile network needs
  any setup.
- How a friend learns your current onion address, how often it changes, and how it is
  kept from linking to your hourly labels is open question 1. It would be sent only to
  friends, inside the existing end-to-end encrypted session.
- **Cost:** Arti makes the app larger (roughly 10 to 20 MB, to be measured), the first
  connection takes a few seconds, and keeping an onion address reachable all day costs
  battery. The default is to keep it reachable only while Yap is open or has just woken
  (§5), and to rely on the held-for-later route otherwise.

## 3. Held for later, on free Nostr relays

- **Nostr** is an open network of thousands of independently run relays that store small
  signed events for anyone, for free. Yap would store each sealed envelope as one Nostr
  event, tagged with its hourly label, on **three relays** picked from a built-in list, so
  one relay going down loses nothing.
- **No new identity:** Nostr requires each event to be signed. Yap signs each event with a
  fresh random key used once, so events cannot be linked by their signer.
- **Always through Tor**, so a relay does not see the internet address of whoever posts
  or collects.
- **Collecting:** the friend's Yap asks the relays for events tagged with the labels it
  expects for the last 25 hours ([rotating labels](rotating-address-labels.md) §3 and §4),
  opens what is for it, and ignores anything it cannot open.
- **The linking problem (open question 2).** Asking one relay for several labels at once
  tells that relay those labels belong together, which undoes the hourly addresses. Ways
  to avoid it: ask for each label over a separate Tor circuit, spread the questions over
  time and relays, or mix in labels that are not yours. The review must pick one.
- **Expiry:** events carry an expiry time (Nostr's published expiration tag) matching the
  envelope's own lifetime. Relays that ignore it may keep sealed data longer; it stays
  sealed.
- **Limits:** each relay sets its own size and rate limits. Text fits easily. Photos and
  voice notes may not; open question 3.
- The built-in relay list is updated with the app. Settings lets anyone add their own or a
  community's relay by QR code, and the existing `relay-server` could later speak the same
  interface for people who want to run one.

## 4. Groups

Group messages already have their own labels on the mesh. The held-for-later route would
store them the same way under the group label. How a group's members collect without
each request linking them together is part of open question 2.

## 5. Waking up for new messages

The choice is in Settings:

| Option | Speed | Battery | Who learns what | Levels |
| --- | --- | --- | --- | --- |
| Google push | Instant | Lowest | Google sees when your Yap gets a wake-up, never the message or who sent it | Standard |
| UnifiedPush | Instant | Low | The push provider you choose (for example ntfy) sees when; Google sees nothing. Needs a small extra app | Standard, Private |
| Just Yap | Within a few minutes, or instant while a connection is kept open | A little more | No one beyond the relays | All, and the only one under Enhanced |

- A wake-up carries no message, only "check now". The phone then collects through Tor.
- **Google push needs a sender.** Something must hold Yap's Google key to send the
  wake-up, so this option needs one tiny service. **The owner runs it on a free cloud tier**
  (owner, 5 December 2026). It learns that a wake-up was asked for, and when, never the
  message or who sent it. Which free tier, and how it avoids keeping logs or linking
  wake-ups to the phones asking for them, is still open (question 4).
- **Two builds (owner, 5 December 2026).** Google's push library is closed-source, and
  privacy app stores such as F-Droid will not carry an app that includes it. So Yap ships a
  **Play Store build** with Google push and a **fully open build** with only UnifiedPush and
  Just Yap. In the open build, Standard defaults to UnifiedPush if a provider is installed,
  otherwise Just Yap.

## 6. Keeping the internet and the mesh apart

- Nothing sent over the internet carries an identifier that is also used on the mesh,
  apart from the hourly labels both already share by design.
- **Passing nearby messages on to the internet (owner, 5 December 2026).** A phone on the
  mesh that has signal may take strangers' sealed messages off the mesh and post them to
  the held-for-later relays, which helps at a festival where only some phones have signal.
  It is a switch in Settings, **on by default**. Enhanced switches it off, as it does the
  other options that put a phone's traffic on show. The phone passing a message on cannot
  open it and learns only its hourly label, which carriers see anyway. It costs that phone
  some mobile data and battery; how much, and what limits apply, is for the review and the
  real-phone measurements.

## 7. Optional extras in Settings

- **"Use this phone as a mailbox":** one switch on an old phone left plugged in at home,
  reachable through Tor, holding its owner's and their friends' messages. Briar's
  "Briar Mailbox" does the same and is a useful reference.
- **Friends holding messages for each other:** an online friend's phone could hold a
  sealed text for another friend. It costs that friend a little data and battery and
  needs care not to reveal who is friends with whom; later, if at all.

## 8. Storage and size

- Relays hold only sealed envelopes, only until they expire, and the collecting phone
  never asks for anything to be kept.
- A sealed text message is roughly half a kilobyte (to be measured), so space is not the
  limit; media and relay rate limits are.
- Documents may be compressed (for example with zstd) on the sender's phone before
  sealing. Compression before encryption can leak information through sizes, so this
  needs the review's agreement first.

## First experiment (5 December 2026)

[experiments/arti-nostr](../../experiments/arti-nostr/) measured Arti and public Nostr
relays on Windows and the x86_64 emulator. These are single runs on a home connection, not
real phones or mobile networks, and battery was not measured.

- **Starting Tor:** about 2.5 s from nothing on Windows and 3.8 s on the emulator; about 1 s
  when reused on Windows. One emulator restart took 13.6 s, which is not explained.
- **Size:** about 6 MB for a stripped standalone program with Arti, which is an upper
  bound. Inside Yap's own library it would share code, so it is likely smaller.
- **Relays through Tor were the weak point.** Of six well-known free relays, only
  relay.primal.net worked every time (6 of 6). Posting took 0.2 to 0.4 s and collecting
  0.2 to 0.3 s over a separate Tor circuit. relay.damus.io accepted posts but often
  answered "busy" (503). The other four failed to connect through Tor at all; they may
  block or throttle Tor. No relay refused an event because of its content.
- **Size limits:** a 60 KB event was accepted by both relays that worked.

**What this means:** the "three relays" in §3 can't simply be picked from a list of
popular relays. The built-in list needs relays that are known to accept Tor (open
question 7), checked regularly. A relay run by Yap's community, or the existing
`relay-server` speaking the same interface, may be needed sooner than planned.

## Relay survey (5 December 2026)

A second run tested 60 public relays through Tor, three round trips each (post, then
collect over a separate circuit), on one home connection from Windows. Full table in
[experiments/arti-nostr/README.md](../../experiments/arti-nostr/README.md).

- **Reliable (3 of 3): 13 relays**, most posting in 0.2 to 0.7 s and collecting in 0.1 to
  0.5 s, for example relay.nostr.net, nostr.21crypto.ch, relay.angor.io,
  nostr.bitcoiner.social and the two yakihonne relays. Two more were slow.
- **Mostly (2 of 3): 3 relays**, including relay.primal.net and relay.damus.io.
- **60 KB:** 15 of the 16 relays tried accepted it. One refused it as "not in our web of
  trust".
- **Why the rest failed:** the relay's own rules (identity checks, allow-lists, payment,
  the test event kind not allowed), hosts that look dead, timeouts at the Tor exit
  (nos.lol, relay.nostr.band and others, which fits Tor blocking but is not proven), and
  HTTP and certificate errors.
- **Not tested:** .onion relays, other days and locations, real phones.

**What this means:** enough free relays accept Yap's traffic through Tor to pick three
with spares, so §3 can work without the owner running a server. The built-in list must be
checked regularly (relays change rules and disappear), and the event kind Yap uses must
be one relays accept. Choosing the kind is part of open question 7.

## Open questions

1. How friends learn each other's onion address, how often it changes, and how it is kept
   unlinkable to the hourly labels.
2. How to collect several labels (your own, and your groups') without telling a relay
   they belong together.
3. Media over the held-for-later route: size limits, splitting into pieces, or only small
   media, with larger files going direct or over the mesh.
4. ~~Who runs the Google push sender.~~ **Decided: the owner, on a free cloud tier** (§5).
   Still open: which provider, and keeping it log-free and unable to link wake-ups.
5. ~~One build or two.~~ **Decided: two builds** (§5).
6. ~~Whether mesh phones may pass strangers' sealed messages on to the internet.~~
   **Decided: yes, a switch that is on by default** (§6). Still open: data and battery
   limits for the phone doing it.
7. Which Nostr relays go in the built-in list, and what happens when one disappears or
   misbehaves (drops events, floods with junk).
8. Abuse: someone filling relays or a friend's mailbox. Yap's existing effort stamp may be
   reusable; relays also apply their own limits.
9. Measurement on real phones: battery with Arti, time to first connection, delivery
   delay with each wake-up option.

## Later ideas, set aside (5 December 2026)

- **A shared pool of volunteer relays:** anyone running a relay chooses how much of it to
  share with every Yap user, like Tor's volunteer network. Needs a way to find relays
  without a central list, defences against spies joining, and abuse limits.
- **Storage allotments through anonymous tokens** (Privacy Pass): a relay gives each person
  a fixed amount of space without learning who they are.
- **Funding:** grants such as NLnet / NGI Zero, and donations, if Yap ever runs its own
  relays.

## Needed before building

1. The owner's choices are made (5 December 2026). What remains open is for the
   experiment and the review.
2. ~~A short experiment~~ **Done on desktop and the emulator** (see "First experiment").
   Still to do: battery and start time on a real phone over mobile data, and finding
   relays that reliably accept Tor.
3. An outside review of this design with those answers and results.
4. A real-phone test of each route, per the project's rules.

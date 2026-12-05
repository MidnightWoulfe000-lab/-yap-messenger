# Flare: photos and short clips for everyone at an event

**Status: idea for a later update; not reviewed; do not implement.** This is **not part
of v3.1** and has not been sent to Codex or anyone else for review. Nothing here is
built, tested or measured. Per `AGENTS.md` it adds new content, a new frame type and new
spreading rules, so it needs its own written review before any code is written.

**Audience: the owner and future reviewers.**

## What Flare is

A party and festival feature (owner, 28 November 2026). Someone films something
interesting, a photo or a clip of 15 to 30 seconds, and **broadcasts it to everyone at
the event**, so that what is happening at one side of a festival can be seen on the other.
It has its own **Flare tab**, apart from chats.

Flare is for people who are near each other, passing things from phone to phone. It does
not need the internet, an account or a server.

## Owner decisions

- **Pass on once, straight away, and forget.** A phone that receives a flare passes it on
  immediately to the phones it is linked to. Nothing goes in the carrier store and
  nothing is carried for 24 hours. A phone keeps a flare only to show it to its own user,
  and deletes it after **20 minutes**. Whether a user may save a flare they like to their
  own phone is an open question (below).
- **Shot then and there only.** A flare can be taken only with Yap's own camera, and the
  app refuses anything not captured in the last 2 minutes. *Stated honestly:* a modified
  app could get round this. It is a good-faith rule for a party feature, so that people
  share what is happening now, not a security guarantee.
- **Posting limit: 2 flares a minute per phone.**
- **A throwaway name.** Each phone posts under a fresh random name and key for each event
  or day. It is never linked to the phone's identity key, its contacts, its address labels
  or its chats.
- **Enhanced security switches Flare off completely:** no posting, receiving or passing
  on. It sits alongside "Hide me now". There is no default-off setting and no
  blur-until-tapped (the owner decided against both).

## Two modes (owner, 5 December 2026)

A flare is posted in one of two modes:

- **Everyone nearby.** Everything above: a throwaway name, passed from phone to phone over
  the mesh, deleted after 20 minutes, no internet.
- **Your friends.** Like a story. It goes **only to your friends**, under your real name
  and avatar, and **only over the internet** (the relay), never over the mesh to
  strangers. It waits for the internet relay, which is switched off for now.

A flare can go to either mode or to both. Still to settle for "Your friends", in writing
and with its own review before any code:

1. **Posting in both modes at once is allowed** (owner, 5 December 2026). A friend at the
   same event then sees the same clip under your throwaway name and your real name, and
   learns which throwaway name is yours. That is the poster's choice and responsibility;
   Yap adds no extra warning or protection for it.
2. **How it reaches many friends.** A 30-second clip is about 380 KB, so encrypting it
   separately for each friend does not scale. The likely way is the one attachments use:
   encrypt the media once and send each friend only the small key to open it, over their
   existing end-to-end encrypted session. That reuses an existing design, but it still needs
   writing down and reviewing; nothing here is new cryptography until it is reviewed.
3. **Who sees it:** all friends, chosen friends, or a group.
4. **How long it lasts** for friends (the nearby mode's 20 minutes, or longer, such as 24
   hours).
5. **Whether friends can reply**, which would open the chat with you.
6. What the relay can see: when you post and roughly how big it is, though not what it is
   or who it is for beyond what relay delivery already reveals.

## Media

Existing open-source codecs only, and no new codec work.

| Kind | Format | Rough size |
| --- | --- | --- |
| Clip, 15 seconds | AV1 video, Opus audio; about 480p at 15 frames a second; about 100 kbit/s | about 190 KB |
| Clip, 30 seconds | the same | about 380 KB |
| Photo | AVIF (the same AV1 family) | roughly 50 to 100 KB |

- **Encoding:** SVT-AV1 or libaom in software, or the phone's own hardware AV1 encoder
  where it has one. **Playing:** dav1d.
- **Metadata** (location, camera, time and everything else) is stripped by re-encoding
  the media, as attachments do ([attachments](attachments-v1.md) §5).
- The sizes above are rough. Exact sizes and quality are for an experiment to settle
  (see "Needed before building").

## Spreading across an event

- Each flare has an **ID**. Each phone remembers the IDs it has seen for 20 minutes and
  **never accepts or passes on a flare twice**, so a reel cannot echo from phone to
  phone.
- A phone uses the mesh's existing **offer and want** idea
  ([local mesh v3.1](local-mesh-v3.1-group-envelopes.md) §1.4) so that it is not sent a
  flare it already has: it offers IDs, and the other phone asks only for the ones it
  lacks.
- Flares travel at **lower priority than messages** and never take message capacity.

## The crowd-size problem

Every phone posting 2 flares a minute sounds small until the crowd is big. Taking a 15
second clip of about 190 KB:

| Phones at the event | Flares a phone could receive | Data a phone could receive |
| --- | --- | --- |
| 50, each posting 2 a minute | up to 100 a minute | about 20 MB a minute |
| 5,000, each posting 2 a minute | up to 10,000 a minute | about 2 GB a minute |

The second row is more than Bluetooth or Wi-Fi between phones can carry. So Flare has a
**passing-on budget** instead of a hop limit. (The owner asked why a hop limit is needed
at all: with "never accept twice", the flare cannot loop, and the real problem is volume,
not distance. The budget deals with volume directly.)

- Each phone passes on **at most about 10 flares a minute**, choosing the **newest**, and
  drops the rest.
- The number is a starting value, to be set by the spread simulation.
- Because every phone drops some, **in a big crowd some flares die out before they reach
  everyone**. That is the price of keeping the radios usable.

## Its own frame type and its own small store

Flare is kept apart from messaging:
- **Its own mesh frame type**, not a v3.1 envelope. It does not use the v3.1 envelope
  format, its copy counts, its stamp or its address labels.
- **Its own small memory store** for flares waiting to be shown, held in memory (or in a
  small file that is cleared at start) and never in the carrier store, the message store
  or the SQLCipher store ([local storage](local-storage-v1.md)).
- A flare never changes how messages are handled, carried or acknowledged.

The frame's exact layout is not written.

## What a flare shows

The media, the throwaway name and when it was taken. It shows nothing that identifies
the poster's contact, identity key, labels or chats. The flare does not claim where
the poster is; "someone near this event" is all it shows, and the app must not suggest
closeness or distance.

## Stated limits

- **No moderation.** There is no server and no one to ask offline. Anyone at the event
  can broadcast anything they film, and others may see it before they can do anything
  about it. Hiding one poster's flares, and reporting, are open questions.
- **Some flares will not reach everyone** in a big crowd (the passing-on budget).
- **The "shot just now" rule can be got round** by a modified app.
- **Radio and battery cost at a busy festival are unmeasured.** Passing media on keeps
  radios busier than messages do.
- **A throwaway name is not anonymity.** Someone who films a flare can still be seen,
  heard or recognised in it, and the link-level behaviour of a phone may let others tell
  that two flares came from one phone (an open question).

## Open questions for later

1. The exact sizes and quality (an experiment).
2. Encode time and heat on real phones, including ones with no hardware AV1 encoder.
3. Whether a user may **save a flare** they like to their own phone, and what that means
   for the 20-minute rule.
4. How the throwaway name and key **rotate**, and whether link-level identifiers (link
   IDs, nonces, timing) could link flares to a phone, or to its messages.
5. A way to **hide one poster's flares** on this phone.
6. How Flare interacts with the v3.1 link rules, recognition, "Hide me now" and the
   single "nearby messaging" switch (`AGENTS.md`): what a stranger's phone sees on a link
   that carries flares.
7. Whether flares appear **only in the tab**, or also as a notification.
8. What "event" means: how a phone knows it is at one, or whether the user chooses.

## Needed before building

1. **v3.1 shipped.** Flare is for a later update. The "Your friends" mode also needs the
   internet relay switched on.
2. **A codec experiment:** encode and play the clips and photos on real phones, and settle
   sizes, quality, encode time and battery.
3. **A spread simulation** at different crowd sizes (50, 500, 5,000), to set the
   passing-on budget and show how many flares reach how many phones.
4. **Its own Codex review** of this design, after the written frame, store and
   throwaway-name rules exist.

## Name

Flare is the chosen name. Alternatives considered: **Beacon**, **Glowstick**, **Pulse**.

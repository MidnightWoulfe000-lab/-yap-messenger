# Flare: photos and short clips for everyone at an event

**Status: owner answers given (20 December 2026). Not reviewed; do not implement** beyond the stage 1
experiments, which touch no app code. This is **not part of v3.1**. Nothing here is built,
tested or measured. Per `AGENTS.md` it adds a new
frame type, new content and new spreading rules, so it needs the owner's answers below,
then its own written review, before any code is written.

**Audience: the owner.** Updated 1 December 2026 from the 28 November idea, and on 20 December 2026 to join the
1 December questions and build plan with the 5 December two modes. Anything marked
**Proposal** is mine and is not decided. Anything marked **Owner decision** is the owner's.

## What Flare is

A party and festival feature (owner, 28 November 2026). Someone films something
interesting, a photo or a clip of 15 to 30 seconds, and **broadcasts it to everyone at the
event**, so that what happens at one side of a festival can be seen on the other. It has
its own **Flare tab**, apart from chats. It needs no internet, account or server.

## Owner decisions

All of these stand as the owner gave them.

- **Pass on once, straight away, and forget.** A phone passes a received flare on at once
  to the phones it is linked to. Nothing goes in the carrier store and nothing is carried
  for 24 hours. A phone keeps a flare only to show to its own user, and deletes it after
  **20 minutes**.
- **Shot then and there only.** Flares can be taken only with Yap's own camera, and the
  app refuses anything not captured in the last 2 minutes. *Stated honestly:* a modified
  app could get round this. It is a good-faith rule, not a security guarantee.
- **Posting limit: 2 flares a minute per phone.**
- **A throwaway name.** Each phone posts under a fresh random name and key for each event
  or day, never linked to its identity key, contacts, address labels or chats.
- **Enhanced security switches Flare off completely:** no posting, receiving or passing
  on. It sits alongside "Hide me now". There is no default-off setting and no
  blur-until-tapped (the owner decided against both).
- **The phone's built-in encoders and decoders** (owner, 20 December 2026), replacing "existing
  open-source codecs only": no codec library is added and there is no codec work. Built-in
  tools are used wherever possible, unless a new one is vastly better.
- **Name: Flare.** (Considered and not chosen: Beacon, Glowstick, Pulse.)

## Two modes (owner, 5 December 2026)

A flare is posted in one of two modes, or both:

- **Everyone nearby.** Everything else in this plan: a throwaway name, passed from phone to
  phone over the mesh, deleted after 20 minutes, no internet.
- **Your friends.** Like a story. It goes **only to your friends**, under your real name and
  avatar, and **only over the internet route chats use**, never over the mesh to strangers.
- **Posting in both modes at once is allowed** (owner, 5 December 2026). A friend at the same
  event then sees the same clip under your throwaway name and your real name, and learns
  which throwaway name is yours. That is the poster's choice; Yap adds no extra warning.
- What the relay can see for "Your friends": when you post and roughly how big it is, not
  what it is or who it is for beyond what relay delivery already reveals.

## Owner answers (20 December 2026)

**Owner decision:** the recommended answer to every question below, except question 6, where
the owner chose: nearby flares show only a dot on the tab; **flares from friends ("Your friends"
mode) also give a notification**, shown like a message notification and following the same
lock-screen privacy setting. Question 3 (signing) and question 16 (sending to many) still need
their own written review before code, as the table says.

| # | Question | Choices | Decided |
| --- | --- | --- | --- |
| 1 | **Saving.** May a user save a flare they like? | A: no, never. B: yes, only by tapping "Save to my phone" in the viewer; Yap never saves on its own. | **B.** The 20-minute rule then only covers Yap's own copy, and the screen says so. Yap cannot stop screenshots anyway. |
| 2 | **Throwaway name.** When does it change? | A: each time Flare is switched on. B: also after 6 hours, and on "Hide me now". | **B.** |
| 3 | **Forged or altered flares.** Each flare is signed with the throwaway key so a passing phone can drop tampered copies. This is new cryptography, so it needs review before use. | A: sign it. B: no signature. | **A**, subject to review. Without it a rogue phone can alter a flare in transit. |
| 4 | **Hide a poster.** A "Hide this poster" button hides that throwaway name on this phone. | A: yes. B: no. | **A.** It lasts as long as the name does. |
| 5 | **Unwanted flares.** Hiding a flare also stops *this* phone passing it on. There is no reporting, because there is no one to report to. | A: yes. B: no. | **A.** It is the only tool a crowd has. |
| 6 | **Notifications.** | A: tab only, with a small dot. B: also a notification. | **A for nearby; B for friends (owner).** A notification for nearby flares would show stranger content on a lock screen; friends' flares notify like messages. |
| 7 | **What is an "event"?** | A: the user switches Flare on, and it switches itself off after 4 hours. B: the app guesses from crowd size. | **A.** No guessing, and it limits battery use. Flare stays inside the one "nearby messaging" switch; it needs that switch on, and adds no second one. |
| 8 | **A first-use notice.** Once, plainly: "Anyone nearby can post. You may see things you don't like. Yap can't stop that." | A: yes. B: no. | **A.** |
| 9 | **Clip length for the first release.** | A: photos and 15-second clips. B: photos only. C: photos and clips up to 30 seconds. | **A.** 30 seconds waits for the codec test. |
| 10 | **Phones that cannot encode a clip quickly** (no hardware AV1). | A: they send photos only, and still receive everything. B: they encode in software and may get hot. | **A.** Set the time limit by the test. |
| 11 | **Per-name posting limit** is easy to dodge: a rogue app can invent new names. So each phone also limits what it accepts **per link**, whatever the names. | A: yes. B: no. | **A.** See "Abuse". |
| 12 | **Proof of effort.** Posting costs a few seconds of phone work, like the existing effort stamp. | A: yes. B: no. | **B** to start, and add it only if the test shows floods getting through. |
| 13 | **"Your friends": who sees it.** | A: all friends. B: chosen friends. C: one group. | **A** to start; B can follow. **Owner, 31 December 2026: B, chosen friends** (all friends stays the choice where no list is given; an empty or out-of-date list is refused, never widened; [engine specification, section 4](flare-engine-spec-v1.md)). |
| 14 | **"Your friends": how long it lasts.** | A: 20 minutes, as nearby. B: 24 hours, like a story. | **B.** Friends are not all at the event at once. |
| 15 | **"Your friends": replies.** Replying opens your chat with that friend. | A: yes. B: no. | **A.** |
| 16 | **"Your friends": sending to many.** Encrypt the media once and send each friend only the small key, over their existing encrypted session, as attachments do. | A: yes, after its own review. B: encrypt separately for each friend. | **A.** It reuses the attachment design; B does not scale. |

## How Flare sits on what is built

What exists in v3.1 today, and how Flare would meet it:

- **Mesh links.** Flare rides the links that nearby messaging already opens (Bluetooth,
  Wi-Fi, Wi-Fi Aware, Wi-Fi Direct). It opens none of its own and sends no extra
  adverts, so it adds no new way to spot a phone.
- **Offer and want.** The existing OFFER and WANT frames list envelopes by a 48-byte key,
  at most 64 to an offer. Flare would use the same *idea* with its own frames and its own
  IDs, so that a phone is never sent a flare it already has. It would not share the
  messaging offers.
- **New frame types.** Flare needs its own, numbered apart from those in use (1, 4 to 9,
  11, 12, 17, 18) and apart from the reserved 13 and 14. It does not reuse the envelope
  format, copy counts, stamp or address labels.
- **Attachments and size limits.** Chat attachments allow at most 262,144 encrypted bytes
  and an envelope holds 64 KiB. A 15-second clip (about 190 KB) fits under the first but
  a 30-second one (about 380 KB) does not, and neither is sent to strangers that way.
  Flare therefore **does not use attachments**. It cuts a flare into small chunks, each
  well under 64 KiB, with its own rules.
- **20-minute deletion.** A flare lives only in memory, or in a small cache folder cleared
  at start. It never goes into the carrier store, the message store or the encrypted
  database. It is deleted at 20 minutes, and everything is cleared when Flare is
  switched off or the app starts. Deleted means *Yap's copy*: a screenshot, or a flare
  saved under question 1, is out of Yap's hands.
- **Camera-only rule.** Today photos in chats come from the gallery picker. Flare needs a
  new in-app capture screen (the app already holds the camera permission for pairing).
  It stamps the capture time itself, strips metadata by re-encoding, and refuses
  anything older than 2 minutes.
- **A Flare tab.** A new tab beside chats: a feed of what has arrived, a capture button,
  a viewer (full screen, as chat photos now are), hide poster, and the Flare switch.
  This is ordinary UI work.

### Protected files it would need changed

Each needs **your direct approval** under `AGENTS.md`. I have kept the list as short as I
can by putting Flare's own logic in new files.

| File | Why |
| --- | --- |
| `MeshHub.kt`, `LocalMesh.kt` | new frame types; send flares after messages |
| `FloodGuard.kt` | a per-link limit on incoming flares (question 11) |
| `MeshService.kt` | passing on while the screen is off; battery rules |
| `SecureModel.kt`, `NativeBridge.kt` | host glue to switch Flare on and off with Enhanced security and "Hide me now" |
| `endpoint/src/mesh.rs` | only if Flare's frames are handled in the Rust engine |
| `AndroidManifest.xml` | only if capture or media needs a new permission |

**Proposal:** build Flare's engine (frame layout, dedupe, budget, store) as a **new**
crate or module, so the Rust directories on the protected list change only at the hook
points above, and stage 4 below is where all of them are reviewed together.
`MeshBluetooth.kt`, `MeshWifi*.kt`, `SecureModel.kt`'s message paths and the storage
files should not need to change.

## Media

**Owner decision (20 December 2026): use the phone's built-in encoders and decoders**
(Android's MediaCodec and image encoders). Stage 1 found that almost no phones have a hardware
AV1 encoder ([codec notes](flare-codec-notes.md)), so AV1 would have meant photos only for
nearly everyone, or slow, hot software encoding.

| Kind | Format | Rough size (desktop figures, not phones) |
| --- | --- | --- |
| Clip, 15 seconds | HEVC video where the phone has a hardware HEVC encoder, otherwise H.264; AAC audio; about 480p, 15 frames a second, about 100 kbit/s video; MP4 container | about 215 to 250 KB with sound |
| Photo | the best built-in still format every supported phone can decode (JPEG or WebP; the engine spec picks one) | to be measured |

- **Encoding and playing:** MediaCodec / MediaMuxer and Android's own players. HEVC can be
  played back on all supported Android versions; a phone that cannot play a clip shows "can't
  play this clip here" rather than failing.
- **Question 10 now reads:** every phone with a hardware H.264 or HEVC encoder posts clips;
  others post photos only and still receive everything.
- **Shape:** photos and clips are 9:16 upright (16:9 if the phone is held sideways). The camera's picture is
  trimmed equally at both sides, and the preview shows the part that is saved. The size limits are unchanged.
- **Metadata** (location, camera, time) is stripped by re-encoding.
- The sizes are rough; the real-phone codec checklist is in the codec notes, section 5.

## Spreading across an event

- Each flare has an **ID**. A phone remembers IDs for 20 minutes and **never accepts or
  passes on a flare twice**, so it cannot echo or loop.
- A phone offers IDs and the other asks only for ones it lacks.
- Flares go at **lower priority than messages** and never take message capacity.

### The crowd-size problem

Taking a 15-second clip of about 190 KB:

| Phones at the event | Flares a phone could receive | Data a phone could receive |
| --- | --- | --- |
| 50, each posting 2 a minute | up to 100 a minute | about 20 MB a minute |
| 5,000, each posting 2 a minute | up to 10,000 a minute | about 2 GB a minute |

The second row is more than phone-to-phone radios can carry. So, instead of a hop limit,
each phone has a **passing-on budget**:

- **Proposal:** at most about **10 flares a minute** passed on, choosing the newest and
  dropping the rest. The number is a starting value for the spread simulation to set.
- So **in a big crowd some flares will die out before reaching everyone.** That is the
  price of keeping the radios usable. Flare promises "many nearby", not "everyone".

## Abuse and privacy, honestly

- **Spam floods.** The 2-a-minute limit holds only for honest phones, and a rogue app can
  invent unlimited names. Protection that does not depend on honesty: each receiving phone
  caps what it takes **per link** and what it passes on (the budget). Result: a flood
  cannot take over the radio, but a determined rogue can still crowd out other flares in
  its own neighbourhood. That cannot be fully fixed without a server.
- **Illegal or unwanted content.** There is no moderation and no one to ask offline.
  Strangers can see a flare before anyone can act, and a phone may briefly hold illegal
  material it never chose to receive. Tools: hide poster, stop passing on, a first-use
  notice, and the 20-minute deletion. **Yap cannot promise to keep a feed clean.** This
  may also matter for app-store rules on user content; I have not checked them, and
  they should be checked before any store release.
- **Linking a flare to a sender.** The name and key are throwaway, the metadata is
  stripped, and flares carry no location. Not hidden: someone filming can be seen or
  heard in the flare itself, and the radio link may show that two flares came from one
  phone for as long as it stays linked. Flare frames go only over links already open for
  messaging, never on a link made for Flare, which limits this. It is not anonymity.
- **Seeing who posted nearby.** The app never shows distance or closeness (existing rule).
- **Battery and data at a big event.** Passing media keeps the radios busier than
  messages do. Unmeasured. Limits: the 4-hour switch-off, the budget, and messages
  taking priority. Real figures need real phones.
- **The "shot just now" rule** can be got round by a modified app.
- **What Yap can promise:** a flare is passed on once; Yap deletes its own copy after 20
  minutes; Flare is fully off with Enhanced security; it never touches your chats or
  identity. **What it cannot:** that a flare is true, kind, legal, seen by everyone, or
  gone from other people's phones.

## Build plan: five stages

Stages 1 to 3 can run **at the same time**. Stage 4 needs stage 2 and your approval of
the protected files. Stage 5 needs everything.

1. **Experiments** (no protected files; desktop tools plus a few phones).
   - *Codec test:* encode and play photos and 15 and 30-second clips on at least three
     different phones, with and without a hardware encoder. Record size, time, heat.
   - *Spread simulation:* 50, 500 and 5,000 phones, to set the budget and show how many
     flares reach how many phones.
   - Tests: the results written up with numbers; the simulation reproducible from a seed.
2. **Flare engine** (a new crate or module, no protected files).
   - Frame layout and chunking, throwaway name and key, signature (if question 3 is
     yes), 20-minute dedupe and deletion, passing-on budget, per-link cap.
   - Tests: unit tests for each rule; tampered, repeated, oversized or out-of-order
     chunks are refused; a flare is deleted at 20 minutes; the budget drops the oldest;
     a simulated crowd matches stage 1.
3. **Capture, tab and viewer** (UI files; built-in encoders, no new codec dependency).
   - The in-app camera, the 2-minute rule, re-encoding, the Flare tab, viewer, hide
     poster, first-use notice, and the switch. No real network needed: it can be built
     against a fake feed.
   - Tests: UI tests on the emulator for the tab, the viewer, hide, the notice and the
     switch; unit tests that old or gallery images are refused and metadata is gone.
4. **Mesh wiring** (**protected files; your direct approval first**).
   - New frame types in the carrier, lower priority than messages, the per-link cap,
     Enhanced security and "Hide me now" switching Flare off, background passing on.
   - Tests: the existing mesh and message tests must pass unchanged; new tests that a
     message is never delayed by a flare flood, a flare is never sent twice to a link,
     and Flare off sends and takes nothing.
5. **Real-phone trial.** Only real phones can show:
   - encode time, heat and battery over an hour of use;
   - whether messages stay quick while flares flow;
   - radio throughput and drop-out with many phones (a few phones, then as many as can
     be borrowed; the rest must come from the simulation);
   - that the camera-only rule holds on each device;
   - that the 20-minute deletion survives the app being killed and restarted.

   An emulator or a simulation proves none of these. No claim of festival readiness,
   independent audit or production readiness comes from them (`AGENTS.md`).

## Before any building

1. v3.1 shipped (done); Flare is the next update.
2. The owner's answers to the table above.
3. Stage 1 results.
4. Its own written review of the frame, store, signature and throwaway-name rules.

## Owner answers to the engine spec questions (20 December 2026)

These answer section 7 of [the engine spec](flare-engine-spec-v1.md) (v2) and are binding.

- **Q1, friends upload:** accepted. Friends flares are uploaded once per friend for v1, with
  **one friends flare a minute**; a shared download only if real use shows the cost.
- **Q2, switches:** the nearby switch ends nearby flares only. Enhanced security and "Hide me
  now" end both modes. (The 4-hour timer no longer exists; see Q4.)
- **Q3, "Hide me now":** switches Flare off and clears everything in both modes.
- **Q4, default state (owner's own rule, replacing the earlier question 7 answer):** **Flare is on
  by default.** Turning on Enhanced security turns it off. The user's on/off choice **persists
  across restarts** until they change it. **There is no 4-hour auto-off.** The first-use notice
  shows the first time the Flare tab is opened.
- **Q5, hide poster:** lasts 6 hours from the hiding.
- **Q6, `FLARE_STOP`:** accepted.
- **Q7, photo format:** WebP lossy, JPEG fallback if a phone's WebP encoder is poor.
- **Q8, clock check:** keep (5 minutes ahead, 20 minutes behind).
- **Q9, captions (owner):** the poster can add a caption, Snapchat-style, in both modes. It is
  **drawn onto the photo or clip during the re-encode**, not sent as a text field, so the frame
  format does not change; about 80 characters, one or two lines. **Replies only on friends'
  flares**, never on nearby flares.
- **Q10, media holding:** memory first, the cache folder only if a player needs it.
- **Q11, limits (owner): prepare for the worst.** Set every limit to the highest expected need:
  passing-on budget **40 a minute**, per-link cap **40 a minute**, stores and gates sized to
  match. The 30% message reserve stays.
- **Q12, signature:** the libsignal signature, pending a cryptographic review.

### Further owner answers (20 December 2026, after the v3 review)

- **Enhanced security off:** Flare returns to the user's stored choice (on if it was on before).
  Enhanced security overrides the stored `flare_on` without changing it.
- **Hidden posters:** kept across restarts for their full 6 hours. Up to 256 are stored (only
  throwaway public keys and times, deleted at 6 hours); if full, the oldest drops off.
- **Switching Flare off yourself** cancels friends flares still sending; flares already received
  are hidden until they expire.
- **Held-media store:** capped at a quarter of the app's memory, oldest deleted first.
- **Switching Flare back on (owner, 20 December 2026):** flares hidden by switching Flare off
  are **shown again** when Flare is switched back on, if they have not yet expired.
- **Hidden posters after a reboot (owner, 20 December 2026):** accepted. After a phone reboot the
  saved end time is used, limited to 6 hours from loading; a changed clock can end a hide a little
  early or late.
- **Test-only rename fault (owner, 20 December 2026):** allowed. Endpoint tests may use a
  `#[cfg(test)]`-only rename fault in `endpoint/src/attachments.rs`; it changes no production code.
- **Build approval (owner, 20 December 2026):** after the engine spec passed review (v12, "ready
  to build"), the owner approved all three build stages, in order, each reviewed and merged before
  the next: (1) the new `flare/` engine crate; (2) friends flares in `endpoint/`, `core/` attachment
  format and `SecureModel.kt` glue; (3) mesh wiring in `MeshHub.kt`, `LocalMesh.kt`,
  `SecureModel.kt` and `NativeBridge.kt` as listed in the spec, section 5. Flare stays debug-only
  until the cryptographic review.

### 31 December 2026: a story row in place of the tab

**Owner decision:** flares appear as a row of circles at the top of Chats, in place of the Flare tab. Where this document says "Flare tab", read the story row, the full-screen viewer and the Flare page. How flares are sent, limited, encrypted and expired is unchanged. Replies are still only on friends' flares.

**Owner decisions, the same day:** one capture button (tap for a photo, hold for a clip). Posting is one send button and a sheet listing "Public flare", "Your friends" and each friend by name, with search; nothing is ticked to begin with and the last choice is not remembered. Sending to chosen friends needed a change to the endpoint, approved separately the same day and now joined: the flare goes to exactly the ticked friends, and a list that is out of date is refused, never widened.

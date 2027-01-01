# Flare: photos and short clips for everyone at an event

Flare is Yap's way of showing people a photo or a short clip of something happening now. Someone
at one side of a festival films it, and people at the other side can see it. It can also go to your
friends, a bit like a story. This is the plan, for anyone who wants to know what Flare does and why.
The exact rules are in [the engine specification](flare-engine-spec-v1.md).

**Flare is in debug builds only. Its cryptography has not been reviewed by a cryptographer.**

## Where it stands

- **Decided:** the behaviour set out below.
- **Built:** the Flare engine ([`flare/`](../../flare/README.md)), friends' flares over the internet,
  nearby flares over the mesh (phone-to-phone links with no internet), and the screens.
- **Left:** testing on real phones, and the cryptographic review. Flare stays out of release builds
  until that review is done.
- **Shortcomings:** nearby flares have been tried on emulators only. Heat, battery, encoding time
  and crowd behaviour are not measured. In a big crowd, a flare will not reach everyone. There is
  no moderation. The viewer can hide a nearby poster, but not a single flare.

## What you see

- **A row of circles at the top of Chats:** your own flares, one circle for everyone nearby and one
  for each friend. Tapping a circle opens a full-screen viewer.
- **A camera with one button.** Tap for a photo, hold for a clip of up to 15 seconds. While you
  record, a ring fills around the button; there is no seconds count. There is a front camera too.
- **Photos and clips are 9:16.** The sides are trimmed to fit, and the preview shows exactly what
  will be saved.
- **Captions** of up to 80 characters, typed straight onto the picture and dragged up or down. The words become part of the
  picture, so they are not sent as separate text.
- **Emoji and stickers**, up to ten, placed, sized and turned by hand. Stickers come from your own
  keyboard; Yap contacts no sticker service. Like captions they become part of the picture, and
  anything animated is added still.
- **One send button.** It opens a sheet with "Public flare", "Your friends" and each friend by name,
  with search. Nothing is ticked to start with, and the last choice is not remembered, so you never
  post to more people than you meant to.
- **In the viewer:** "Save to my phone", "Hide this poster" for someone nearby, and Reply on a
  friend's flare.
- **The Flare page** (press and hold "Your flare", or go to Settings) has the on/off switch and
  "Hide me now".

## Two ways to post

| | Public flare | Your friends |
| --- | --- | --- |
| Who sees it | anyone nearby | all friends, or the ones you tick |
| How it travels | phone to phone over the mesh, never the internet | the internet route chats use, never the mesh |
| Your name | a made-up one, such as "Quiet Heron 41" | your real name and avatar |
| How long it lasts | 20 minutes | 24 hours, because friends are not all around at once |
| Replies | none | a reply opens your chat with that friend |
| Notification | none | like a message, following the lock-screen setting |
| Posting limit | 2 a minute | 1 a minute |

You can post both ways at once. A friend at the same event then sees the same picture under both
names, and learns which made-up name is yours.

## Decisions

The numbers are fixed because the specification and code comments use them.

1. **Saving** happens only when you tap "Save to my phone". Yap never saves on its own. The expiry
   times cover Yap's own copy; it cannot stop screenshots.
2. **The made-up name** and its key change each time nearby Flare starts, after 6 hours and on
   "Hide me now". They have no link to your identity, contacts or chats.
3. **Nearby flares are signed** with that key, so a phone passing one on cannot alter it unnoticed.
4. **Hiding a poster** lasts 6 hours.
5. **A hidden flare is not passed on** by your phone. There is no reporting, because there is no one
   to report to.
6. **Only friends' flares notify.** A nearby alert would put a stranger's content on your lock
   screen.
7. **Flare is on by default**, and your choice is remembered. It does not switch itself off. Sharing
   with people nearby also needs Yap's one "nearby messaging" switch.
8. **A first-use notice**, shown once: "Anyone nearby can post. You may see things you don't like.
   Yap can't stop that."
9. **Clips are 15 seconds at most.** Longer ones would need to be much bigger.
10. **Only the phone's built-in encoders and decoders** are used, with no codec library.
11. **Each phone limits what it accepts from each link**, whatever names arrive on it, because a
    modified app can invent new names.
12. **No proof of effort** (making the phone do some work before posting) unless floods turn out to
    get through.
13. **Friends' flares go to all friends or chosen friends**, never to a group. An empty or
    out-of-date list is refused, never widened to everyone.
14. **Friends' flares last 24 hours.**
15. **Replying** is offered on friends' flares only.
16. **A friends' flare is encrypted once**, and each friend gets the key over your existing
    end-to-end encrypted chat. It is uploaded once per friend, which is simple but uses more data
    with many friends.

Also:

- **Shot there and then.** Flares come only from Yap's own camera, and anything captured more than
  2 minutes before posting is refused. A modified app could get round this, so it is a good-faith
  rule and not a security guarantee.
- **Pass on and forget.** A phone offers a nearby flare only to the phones it is linked to when the
  flare arrives. Flares never join the messages a phone carries to deliver later.
- **"Hide me now"** deletes the flares on your phone and turns Flare off until you turn it on again.
  Copies already on other phones stay until they expire.
- **Enhanced security** can turn Flare off completely: no posting, receiving or passing on. There is
  no blurred or tap-to-reveal mode.

## Media

| Kind | Format | Limit |
| --- | --- | --- |
| Photo | WebP, or JPEG where a phone's WebP encoder is not good enough | 1,280 pixels on the long side, 102,400 bytes |
| Clip | MP4: HEVC video where the phone has a hardware encoder, otherwise H.264; AAC audio | 854 by 480 either way up, 15 frames a second, 15 seconds, 256,000 bytes |

Re-encoding strips location and other camera information. A phone that cannot play a clip says
"Can't play this clip here".

I looked at AV1 first, but very few phones can encode it in hardware, and software encoding would
be slow and hot. The measurements are in the [codec notes](flare-codec-notes.md).

## Spreading across an event

Each flare has an ID. A phone remembers the IDs it has seen, so it never accepts or passes on the
same flare twice and flares cannot loop. Flares travel at lower priority than messages, and part of
every link is kept free for messages.

The hard part is numbers. At about 190 KB a clip:

| Phones, each posting 2 a minute | Flares a phone could receive | Data a phone could receive |
| --- | --- | --- |
| 50 | up to 100 a minute | about 20 MB a minute |
| 5,000 | up to 10,000 a minute | about 2 GB a minute |

The second row is far more than phone-to-phone radios can carry. So each phone passes on at most 40
flares a minute, newest first, and accepts at most 40 a minute from any one link. These are
generous starting values, to be tuned on real phones.

A [desktop simulation](../../experiments/flare-spread-sim/README.md) shows that small crowds work
well and that in a very large one most flares die out near where they started. Flare promises "many
people nearby", not "everyone".

## Privacy and abuse

- **Spam.** An honest app posts 2 nearby flares a minute, but a modified one can ignore that. The
  per-link limit and passing-on budget stop a flood taking over the radio. A determined attacker can
  still crowd out other flares nearby, and without a server I cannot fully prevent it.
- **Illegal or unwanted content.** There is no moderation. Strangers can see a flare before anyone
  acts, and a phone may briefly hold material its owner never chose to receive. The tools are hiding
  the poster, the first-use notice and the short expiry. This may matter for app store rules, which
  I have not checked.
- **This is not anonymity.** Nearby flares carry no location, identity or contact details. But the
  picture or sound may show who filmed, and a phone linked to yours may guess that a new flare came
  from you, or that two flares came from the same phone.
- **Readable on the link.** A nearby flare is public, so anyone who can read the link can read it
  and can tell Flare is in use.
- **No distances.** The app never shows how close a poster is.

## How it fits with the rest of Yap

Nearby Flare uses the links nearby messaging already has open (Bluetooth, Wi-Fi, Wi-Fi Aware and
Wi-Fi Direct). It adds no adverts and opens no links of its own. It has its own frame types, sends
each flare in small chunks and holds it in memory, with a short-lived cache file only where a player
needs one. Nothing goes into the message store.

Friends' flares reuse the encryption and file handling that chat attachments use, but add nothing to
your message history.

## What is left

1. **Real phones:** [codec checks](flare-codec-notes.md#5-real-phone-codec-test-what-to-measure)
   (size, time, heat), an hour of battery use, whether messages stay quick while flares flow, how
   many phones the radios cope with, and whether deletion survives the app being killed.
2. **Cryptographic review** of the made-up key, the signature, the flare ID and the name.

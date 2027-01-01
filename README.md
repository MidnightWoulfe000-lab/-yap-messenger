# Yap

Nobody gets to silence you.

Yap is a free, open-source messenger for Android. It still works when there is no internet, because nearby phones can pass messages to each other directly. Every message is end-to-end encrypted, which means only the two phones in a conversation can read it.

**Yap is an early development build (version 0.9, debug). It has not had an independent security audit, so please don't use it for anything sensitive or dangerous.** More on this in [Where it stands](#where-it-stands).

## Screenshots

These are taken from the app's built-in preview, which uses made-up sample chats and people. They show the look of the app, not real devices or deliveries.

<p>
  <img src="docs/screenshots/chats.png" width="240" alt="The chat list: search, tabs (All, Unread, Favourites, Groups), two friends and two groups">
  <img src="docs/screenshots/conversation.png" width="240" alt="A one-to-one chat marked end-to-end encrypted, with the message bar, attach, camera and voice buttons">
  <img src="docs/screenshots/group.png" width="240" alt="A group chat with five members, showing each sender's name">
</p>
<p>
  <img src="docs/screenshots/add-friend.png" width="240" alt="Add a friend: two phones swinging back to back with rings where they meet, and Hold phones back to back">
  <img src="docs/screenshots/settings.png" width="240" alt="Settings: a large profile photo and name, then privacy, notifications and other settings">
  <img src="docs/screenshots/welcome.png" width="240" alt="The welcome screen: choose a photo or make an avatar and type your name">
</p>

## How it works

### Only the two phones can read a message

Think of a locked box. You lock it on your phone, and only your friend's phone has the key that opens it. Anyone who handles the box on the way (another phone, a server, someone sniffing the radio waves) can carry it but can't look inside. This is called end-to-end encryption.

```mermaid
flowchart LR
    A["Your phone<br/>locks the message"] -->|sealed box| B["Phones that carry it<br/>cannot open it"]
    B -->|sealed box| C["Your friend's phone<br/>unlocks it"]
```

Yap uses [libsignal](https://github.com/signalapp/libsignal), the open-source library family behind the Signal messenger, rather than home-made cryptography. It also uses a post-quantum key, which is an extra layer meant to hold up if computers ever become powerful enough to break today's locks.

### Meeting someone: tap phones, or scan a QR code

To add a friend, you meet in person and hold your phones back to back. The phones swap a one-time code over NFC (the same short-range radio used for tap-to-pay) and use it to check each other automatically while they set up the conversation, so there's nothing for you to compare by hand. If a phone has no NFC, you scan each other's QR codes instead: the code holds exactly the same thing. It's like swapping house keys face to face: because you were both there, nobody can quietly slip in between and pretend to be your friend. How the tap works is in [tap to pair](docs/nfc-tap-to-pair.md).

If you're already in a group with someone, you can also add them without meeting: tap **Add as friend** next to their name in the group's member list. They're asked first, and the request travels over the group's own encrypted connection. A friend added this way is marked as not checked in person, because you're trusting the group's record of who they are.

```mermaid
flowchart LR
    A["Meet in person"] --> B["Tap phones together<br/>(or scan QR codes)"]
    B --> C["Phones check each other<br/>with the one-time code"]
    C --> D["Secure link set up<br/>automatically"]
```

<p>
  <img src="docs/screenshots/linking.png" width="240" alt="After the tap: Linking up, with a checklist showing Got their code done and Connecting to their phone in progress">
  <img src="docs/screenshots/friends.png" width="240" alt="You and Ravi are friends, with a Say hello button (sample name)">
  <img src="docs/screenshots/add-friend-light.png" width="240" alt="Add a friend in light mode: the phones on a white sheet, with back to back highlighted in lime">
</p>

Joining a group works the same way, in one hold: the two phones read each other, your phone asks to join, and the admin is asked whether to let you in. The popup shows the name your phone sent, and says plainly that anyone can type any name.

<p>
  <img src="docs/screenshots/let-in.png" width="300" alt="The admin's popup: Let Ravi into Anfield Crew? with Not now and Let in (sample names)">
  <img src="docs/screenshots/request-sent.png" width="240" alt="The newcomer's screen: Request sent, with Got the invitation and Asked to join ticked and Waiting for them to let you in">
</p>

### No internet? Messages hop between phones

When you turn on nearby messaging, your phone looks for other phones running Yap, using Bluetooth and Wi-Fi. If your friend is out of range, your message can be handed to a stranger's phone, which carries it and hands it on, like a note passed along a crowded room. The people carrying it can't read it. It is sealed, and they only know it needs passing on.

```mermaid
flowchart LR
    A["Phone A<br/>random label"] -->|sealed message| B["Middle phone<br/>another random label"]
    B -->|sealed message| C["Phone C<br/>another random label"]
```

Each phone's label changes every so often (see the next section), so the labels can't be used to follow a phone around.

### Nothing sent to nearby strangers is permanent or trackable

Anything your phone says to strangers nearby is built to be forgettable. Your phone uses a random label that changes every time nearby messaging starts and every 10 to 20 minutes after that. Your real identity key is only ever given to someone who has scanned your QR code. Carried messages expire. Messages between friends don't carry a fixed address either: the address on each one is worked out from a secret only the two of you share, and it changes every hour, so the phones carrying them can't tell that two messages are for the same person. This reduces tracking, but it does not make you invisible: someone scanning nearby can still see that a phone is running Yap.

### What about the internet?

When a friend isn't nearby, Yap also sends your message over the internet. It leaves the sealed message on three free public relays (Nostr relays, run by volunteers), always through Tor, which is built into Yap, so the relays never see your internet address. Your friend's Yap collects it when it's online, even if you're both online at different times. The relays can't open messages and can't tell which hourly addresses belong to the same person. There's nothing to set up: it's one switch, **Messages over the internet**, on by default. The owner confirmed it working between two phones on 6 December 2026. Tor is started as soon as Yap runs, a message is posted the moment you press Send (not at the next timer tick), the relays are tried side by side, and the friend's wake-up goes as soon as the first relay has the message; a message you send just before closing Yap is still posted. When a wake-up arrives, or while Yap is open or was used in the last two minutes, Yap keeps a live connection to the relays, so new messages are passed on the moment a relay has them instead of waiting for the next check. On 7 December 2026 the owner found messages, and a photo, arriving almost at once between two phones with the receiving phone closed. Messages show in the order the sender wrote them, even if one arrived by a slower route. The Network screen shows whether Tor is ready, how many relays stored your last message, and which relays answered recently.

### One switch

You don't choose between Bluetooth and Wi-Fi. There is one switch, **nearby messaging**, and Yap decides which radio to use.

```mermaid
flowchart LR
    S["Nearby messaging<br/>switch"] --> Y["Yap picks the radio"]
    Y --> BT["Bluetooth"]
    Y --> W["Wi-Fi"]
```

## Where it stands

### What works today

This is a debug build for development testing. The first release's limits are in the [0.2.0 debug release notes](docs/debug-release-0.2.md); much has been added since.

**Adding people**
- Add a friend in person by tapping phones together (NFC), or by scanning QR codes if a phone has no NFC.
- Your name and profile photo are sent to a friend when you pair. If you have not chosen a photo, the avatar you built in the avatar maker (or your initials) is drawn into a picture and sent instead. When you change your photo, avatar or name later, friends you paired with in person get the new one. Friends added through a group that hides real names never get your real name.
- Make your own avatar in the avatar maker: pick a face, skin, hair, clothes and more, or keep plain initials.
- Add someone from a group you share with **Add as friend** in the member list. They see who is asking and which group it came through, and can accept, ignore or leave it for later. A request lasts 7 days.
- If a tap goes wrong, **Start again** gives you a fresh code and lets you tap again.
- Screens move the same way throughout: Chats, Network and Settings fade between each other, every other page rises like a chat and drops back on Back, and sheets slide up from the bottom. Reduce motion in Yap, or animations off on the phone, turns the movement off everywhere.
- The tap screens are animated: the phones swing together, the screen shows "Linking up…" with a checklist of the real steps while the phones connect, and a new friend pops in with **Say hello**. They stay still when animations are off on the phone or Reduce motion is on in Yap.

**Chats**
- One-to-one and group chats, all end-to-end encrypted.
- Photos (shrunk to send quickly), the camera, files and voice notes with a waveform you can tap or drag.
- GIFs and stickers from your phone's keyboard.
- Replies (swipe right), reactions with any emoji, and forwarding (swipe left) to several chats at once.
- Delete for me, clear a chat, and search within a chat. Day separators (Today, Yesterday).
- A message shows **Delivered** only when the other phone sends back an authenticated receipt. Queued messages survive an app restart.

**The chat list**
- Pin, archive, mute and mark as unread; search; drafts; your own tabs alongside All, Unread, Favourites and Groups.
- Notifications per chat, with the message text hidden unless you turn it on.

**Groups**
- Create a group with a name, description and photo, and invite people in person (one tap, or QR codes). The admin is asked `Let <name> into <group>?` before anyone joins, showing the name the other phone sent (their group name if they hide their real one). Anyone can type any name, so the popup says so.
- Admins, a vote to remove someone, a vote to change settings, and leaving with no vote. After someone leaves or is removed, the group changes its keys so they can't read later messages.
- "Hide my real name in groups" gives you a different name in each group.

**Privacy and storage**
- App lock (fingerprint, face or phone PIN).
- An Enhanced security page: one switch that sets every protection there to its most private (app lock, hidden name in groups, hidden message text, direct through Tor and, in debug builds, Flare off), each of which can also be changed on its own.
- Messages between friends are addressed with a label that changes every hour, so phones carrying them can't link them to you.
- Keys and history are stored encrypted on the phone and stay out of Android's backup and phone-to-phone transfer. Only the small profile backup file below is ever handed to Android.
- **Profile backup and restore (Off, Easy or Strict).** Settings, Data & storage, Backup. Easy hands Android's own encrypted backup a file (Android 12 or later, locked by the screen lock); Strict seals the file with a recovery code shown once. On a new phone, Yap offers to restore before anything is made, and every chat then shows "Waiting to reconnect" until your friend's phone answers. A phone that has been moved on locks itself. Messages are never in a backup. Debug build only, not yet checked on a real phone.
- A limit on how much space attachments may use.
- Nearby messaging over Bluetooth and Wi-Fi, which needs Android 10 or newer. The old unencrypted Bluetooth chat has been removed.

### What is not proven yet

- Nearby messaging has been tried on several real phones by the project owner (November 2026), including a message passed on through a middle phone, and it works, in the background as well as with the app open. These were the owner's own hands-on checks. Radio range, how many phone models it works on, and battery use haven't been measured yet.
- Tap to pair for friends works on the owner's own phones (December 2026). Joining a group with one tap is new (4 December 2026) and hasn't been tried on real phones yet. Adding a friend from a group and the hourly message addresses are newer still (4 December 2026) and have only been tested in automated tests so far.
- Most features are checked by automated tests and on an emulator; real-phone checks so far are the owner's own.
- Android only. There is no iOS version.
- Backup is built but has no real-phone result yet. History is never backed up, and friends added after the last backup have to be added again in person.
- Some phones show a Google Play Protect warning when you install the debug build, most likely because tap to pair uses NFC card emulation. It is not on the Play Store yet.
- The [security audit notes](docs/audit/2026-11-25-security-audit.md) list open problems found in a manual review by the project's own team. That review is not independent.

### What is being built

- **More ways to back up your profile**: a place you choose (any cloud app or a USB stick), and moving straight from an old phone to a new one. Off, Easy and Strict are built. The [plan](docs/proposals/profile-backup-v1.md) and [specification](docs/proposals/profile-backup-spec-v1.md) cover the rest.
- **More internet**: built-in wake-ups (no extra app) work between two phones. Built but not yet tried between two phones: wake-ups through ntfy or another UnifiedPush distributor, direct phone-to-phone through Tor while both are open (an emergency fallback, off by default, since 6 December 2026), and message details showing how each message travelled ([stage 2](docs/proposals/internet-v2-stage2.md)). Still to come: large photos over the internet, Google push in a Play Store build, and phones with signal passing on nearby messages. See [Internet v2](docs/proposals/internet-v2.md).
- **Flare (photos and short clips)**: in debug builds only: a full-screen 9:16 in-app camera with one button (tap for a photo, hold for a clip) and a front camera, captions typed straight onto photos and clips, a row of circles at the top of Chats (your own flares, one circle for everyone nearby and one for each friend) with a full-screen viewer, posting to everyone nearby, your friends or both from a sheet where nothing is ticked until you tick it (or only the friends you pick; a list that is out of date is refused, never widened to everyone), hiding a poster, replying to a friend's flare, and notifications for friends' flares. Flare is on by default and your choice is remembered; "Hide me now" on the Flare page (press and hold "Your flare", or Settings, Flare) deletes the flares on your phone and turns Flare off until you turn it on again (copies already on other phones stay until they expire), and Enhanced security can turn Flare off. Flares to your friends now travel over the internet route only (never over Bluetooth or Wi-Fi), are held for 24 hours and can be hidden or deleted; this is still debug-only and unreviewed. Flares for people nearby now travel between phones over the mesh and are passed on for a short while; this has been tried on emulators only, not on real phones, and its cryptography has not been reviewed. See the [Flare plan](docs/proposals/flare-v1.md).
- **More for messages**: editing, delete for everyone, mentions and disappearing messages. See [message extras](docs/proposals/message-extras-v1.md).
- The larger "v3.1" update (new pairing, new storage) is designed in [docs/proposals/](docs/proposals/) and is being built one stage at a time, partly as separate, tested experiments in [experiments/](experiments/). Some group rules are still open and await a project decision; [group mechanics](docs/GROUP_MECHANICS.md) lists them.

### No independent audit

Nobody outside the project has reviewed Yap's security. Until that happens, treat it as a development build and not as a tool for sensitive or dangerous situations.

## For developers

### Folder map

| Folder | What is in it |
| --- | --- |
| `android/` | The Android app (Kotlin, Jetpack Compose), including nearby messaging |
| `core/` | Shared Rust core |
| `endpoint/` | The Rust encrypted messaging endpoint |
| `native/` | The bridge between the Android app and the Rust code |
| `internet/` | Held-for-later messages on public Nostr relays through Tor (stage 1) |
| `groups/` | Group rules and engine, used by the app's group chats |
| `experiments/` | Isolated, tested experiments for the v3.1 update. Not in the app |
| `docs/` | Architecture, security, proposals and audit notes |

### Build and test

The Android build steps are in [android/README.md](android/README.md). The main commands are:

```
./gradlew.bat :app:assembleDebug :app:testDebugUnitTest :app:lintDebug :app:assembleDebugAndroidTest
./gradlew.bat :app:connectedDebugAndroidTest
```

The second command needs an emulator or phone. For manual testing on phones, see [testing on Android](docs/testing-android.md). The old internet relay (`relay-server/` and its app code) was removed on 7 December 2026; messages over the internet use the Nostr relays described above.

### Read before changing things

- [AGENTS.md](AGENTS.md): ground rules, including which code is protected.
- [Architecture](docs/ARCHITECTURE.md) and [security](docs/SECURITY.md): agreed direction and open questions. Don't invent cryptography or group rules; write a proposal and get it reviewed.
- [Endpoint contract](docs/android-endpoint-v1.md) and [release boundaries](docs/debug-release-0.2.md).
- [Local mesh v2](docs/proposals/local-mesh-v2.md): how nearby messaging works.
- [Security audit](docs/audit/2026-11-25-security-audit.md): findings and status.
- [Design system](docs/design-system.md): read before changing the interface.

## Licence and contributing

Licence: GPL-3.0 (core) and AGPL-3.0 (endpoint and Android native code). See [LICENSE](LICENSE).

Contributions are welcome. Please read [AGENTS.md](AGENTS.md) first, and keep changes to security-sensitive code small and reviewable.

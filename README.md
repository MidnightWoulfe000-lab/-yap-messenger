# Yap

Nobody gets to silence you.

Yap is a free, open-source messenger for Android. I'm building it for crowds, outages and places where the network can't be trusted. It still works when there is no internet, because nearby phones can pass messages to each other directly. Every message is end-to-end encrypted, which means only the two phones in a conversation can read it.

**Yap is an early development build (version 0.9, debug). It has not had an independent security audit, so please don't use it for anything sensitive or dangerous.**

[Install it](docs/debug-release-0.2.md) · [What works](#what-works-today) · [What doesn't yet](#what-doesnt-yet) · [What's next](#whats-next) · [All docs](docs/README.md)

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

### You add friends in person

Hold your phones back to back. They swap a one-time code over NFC (the short-range radio used for tap-to-pay) and use it to check each other while they set up the conversation, so there is nothing to compare by hand. Without NFC, you scan each other's QR codes, which hold the same thing. Because you were both there, nobody can slip in between and pretend to be your friend. It also keeps strangers and spammers out. More in [tap to pair](docs/nfc-tap-to-pair.md).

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

You can also add someone from a group you are both in, with **Add as friend** in the member list. They are asked first. A friend added this way is marked as not checked in person, because you are trusting the group's record of who they are.

Joining a group takes one hold of the phones too. The admin is then asked whether to let you in. The popup shows the name your phone sent, and says that anyone can type any name.

<p>
  <img src="docs/screenshots/let-in.png" width="300" alt="The admin's popup: Let Ravi into Anfield Crew? with Not now and Let in (sample names)">
  <img src="docs/screenshots/request-sent.png" width="240" alt="The newcomer's screen: Request sent, with Got the invitation and Asked to join ticked and Waiting for them to let you in">
</p>

### Without internet, messages hop between phones

Turn on nearby messaging and your phone looks for other phones running Yap. If your friend is out of range, another phone can carry your message and hand it on, like a note passed along a crowded room. It can't read it. A message can be passed on up to 8 times and expires after 24 hours.

```mermaid
flowchart LR
    A["Phone A<br/>random label"] -->|sealed message| B["Middle phone<br/>another random label"]
    B -->|sealed message| C["Phone C<br/>another random label"]
```

There is one switch. Yap decides whether to use Bluetooth or Wi-Fi.

```mermaid
flowchart LR
    S["Nearby messaging<br/>switch"] --> Y["Yap picks the radio"]
    Y --> BT["Bluetooth"]
    Y --> W["Wi-Fi"]
```

Nothing your phone says to strangers nearby is permanent. It uses a random label that changes every time nearby messaging starts and every 10 to 20 minutes after that. The address on a message between friends is worked out from a secret only the two of you share, and changes every hour, so the phones carrying it can't tell that two messages are for the same person. This makes tracking harder, but you are not invisible: someone scanning nearby can tell that a phone is running Yap.

### With internet, Yap uses that too

When a friend isn't nearby, Yap also leaves the sealed message on public Nostr relays (free servers run by volunteers), and your friend's phone collects it when it is online. Everything goes through Tor, which is built in, so the relays don't see your internet address. There is nothing to set up: **Messages over the internet** is one switch, on by default. I use relays so that neither of us has to be online at the same time, and so that I don't have to run a server.

To deliver quickly while Yap is closed, it can be woken: by default Yap keeps one quiet connection to ntfy.envs.net (a free notification server), also through Tor. The wake-up carries no message.

## Where it stands

### What works today

Everything here is in the debug build.

**People**
- Add friends by tapping phones or scanning QR codes, or from a group you share.
- Your name and photo (or an avatar you make in the app) go to your friends, including later changes.

**Chats and groups**
- One-to-one and group chats, end-to-end encrypted.
- Photos, camera, voice notes, files, and GIFs and stickers from your keyboard. An attachment can be up to about 256 KB, so photos are shrunk to fit.
- Replies, reactions, forwarding, drafts and search.
- **Delivered** appears only when the other phone proves it got the message. Waiting messages survive a restart.
- Pin, archive, mute, mark as unread and make your own chat tabs. Notifications hide the message text unless you turn it on.
- Groups have admins, votes to remove someone or change settings, and leaving without a vote. The group changes its keys after someone goes, so they can't read later messages.

**Privacy**
- App lock (fingerprint, face or phone PIN).
- A different name in each group, if you want to hide your real one.
- **Enhanced security**: one master switch that sets every protection on its page to the most private, with a separate toggle for each.
- Keys and history are encrypted on the phone. **Clear message history** clears one-to-one and group chats.
- **Backup and restore** of your profile, friends and groups (never messages): Off, Easy (Android's encrypted backup, Android 12 or later) or Strict (sealed with a recovery code only you hold).

**Flare** (debug builds only): photos and clips of up to 15 seconds.
- A full-width, 9:16 camera with one button: tap for a photo, hold for a clip. You type the caption on the picture and can drag it up or down.
- Put emoji and your keyboard's stickers on a photo or clip: drag, pinch and turn them. Yap contacts no sticker service.
- Flares show as a row of circles at the top of Chats.
- Post to everyone nearby, to your friends, or to friends you choose.
- Flares to friends travel over the internet only and last 24 hours. Flares to everyone nearby pass from phone to phone.
- **Hide me now** deletes the flares on your phone and turns Flare off. Copies already on other phones stay until they expire.

### What doesn't yet

- **No independent audit.** Nobody outside the project has audited Yap. It has been reviewed with AI tools, not independently audited. Known problems are listed in the [security audit notes](docs/audit/2026-11-25-security-audit.md).
- **Limited testing on real phones.** I have tried nearby messaging on my own phones, including a message passed through a middle phone and with the app in the background. I have also tried tap to pair, and messages and wake-ups over the internet between two phones. Range, battery use, crowds and other phone models haven't been measured. Most other features are checked only by automated tests and on an emulator.
- **No real-phone test recorded yet:** joining a group with one tap, adding a friend from a group, backup and restore, Flare, ntfy as a separate app (UnifiedPush), and direct phone-to-phone through Tor (an option that is off by default).
- **No attachments over about 256 KB.**
- **Backup is unfinished.** Some warnings exist underneath but have no screen yet. For example, a friend can't say "this wasn't them" when someone comes back on a new phone.
- **Android only.** Android 8 or newer; nearby messaging over Bluetooth needs Android 10. I have no plans for an iPhone version, but contributors are welcome to make one.
- **Not on the Play Store.** Some phones show a Play Protect warning when you install it, most likely because tap to pair uses NFC card emulation.
- Without a backup, losing your phone means losing your friends, groups and history.

### What's next

- Wake-ups through Google push, with ntfy for people who don't want Google.
- Two more ways to back up: a place you choose (a cloud app or USB stick), and straight from old phone to new.
- Editing, delete for everyone, mentions and disappearing messages.
- Better quality flares to friends, and night mode and HDR for the camera.
- Measuring battery, range and multi-phone behaviour.
- An independent security audit, then version 1.0.

The details are in the [development plan](docs/development-plan.md).

## For developers

| Folder | What is in it |
| --- | --- |
| `android/` | The Android app (Kotlin, Jetpack Compose), including nearby messaging |
| `core/` | Message envelopes, address labels and attachment encryption (Rust) |
| `endpoint/` | The encrypted messaging engine (Rust) |
| `groups/` | Group rules |
| `internet/` | Nostr relays through Tor |
| `flare/` | The Flare engine |
| `storage/` | Encrypted storage on the phone |
| `native/` | The bridge between the app and the Rust code |
| `experiments/` | Tested experiments that are not part of the app |
| `docs/` | Architecture, security, proposals and audit notes |

Build instructions are in [android/README.md](android/README.md), and checks on real phones in [testing on Android](docs/testing-android.md).

Before changing anything, read [AGENTS.md](AGENTS.md) (ground rules and protected code), [architecture](docs/ARCHITECTURE.md) and [security](docs/SECURITY.md). Don't invent cryptography or group rules: write a proposal and get it reviewed. The [docs index](docs/README.md) lists everything else.

## Licence and contributing

GPL-3.0 for `core/` and `storage/`; AGPL-3.0 for `endpoint/`, `groups/`, `internet/`, `flare/` and `native/`. See [LICENSE](LICENSE) and [LICENSE-AGPL-3.0](LICENSE-AGPL-3.0).

Contributions are welcome. Please keep changes to security-sensitive code small and reviewable.

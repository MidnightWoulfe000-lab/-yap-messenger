# Yap

Nobody gets to silence you.

Yap is a free, open-source messenger for Android. It still works when there is no internet, because nearby phones can pass messages to each other directly. Every message is end-to-end encrypted, which means only the two phones in a conversation can read it.

**Yap is an early development build. It has not had an independent security audit, so please don't use it for anything sensitive or dangerous.** More on this in [Where it stands](#where-it-stands).

## How it works

### Only the two phones can read a message

Think of a locked box. You lock it on your phone, and only your friend's phone has the key that opens it. Anyone who handles the box on the way (another phone, a server, someone sniffing the radio waves) can carry it but can't look inside. This is called end-to-end encryption.

```mermaid
flowchart LR
    A["Your phone<br/>locks the message"] -->|sealed box| B["Phones that carry it<br/>cannot open it"]
    B -->|sealed box| C["Your friend's phone<br/>unlocks it"]
```

Yap uses [libsignal](https://github.com/signalapp/libsignal), the open-source library family behind the Signal messenger, rather than home-made cryptography. It also uses a post-quantum key, which is an extra layer meant to hold up if computers ever become powerful enough to break today's locks.

### Meeting someone by scanning a QR code

To add a contact, you meet in person and scan each other's QR codes. The code carries a one-time secret, and the two phones use it to check each other automatically while they set up the conversation, so there's nothing for you to compare by hand. It's like swapping house keys face to face: because you were both there, nobody can quietly slip in between and pretend to be your friend.

```mermaid
flowchart LR
    A["Meet in person"] --> B["Scan each other's<br/>QR codes"]
    B --> C["Phones check each other<br/>with the one-time secret"]
    C --> D["Secure link set up<br/>automatically"]
```

### No internet? Messages hop between phones

When you turn on nearby messaging, your phone looks for other phones running Yap, using Bluetooth and Wi-Fi. If your friend is out of range, your message can be handed to a stranger's phone, which carries it and hands it on, like a note passed along a crowded room. The people carrying it can't read it. It is sealed, and they only know it needs passing on.

```mermaid
flowchart LR
    A["Phone A<br/>random label"] -->|sealed message| B["Middle phone<br/>another random label"]
    B -->|sealed message| C["Phone C<br/>another random label"]
```

Each phone's label changes every so often (see the next section), so the labels can't be used to follow a phone around.

### Nothing sent to nearby strangers is permanent or trackable

Anything your phone says to strangers nearby is built to be forgettable. Your phone uses a random label that changes every time nearby messaging starts and every 10 to 20 minutes after that. Your real identity key is only ever given to someone who has scanned your QR code. Carried messages expire. This reduces tracking, but it does not make you invisible: someone scanning nearby can still see that a phone is running Yap.

### What about the internet?

For now, Yap's messages travel between nearby phones only. An internet relay (a server that would hold sealed messages it can't open until the other phone collects them) is in the code, but it's set aside for now and not part of how Yap is used today.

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

This comes from the [0.2.0 debug release notes](docs/debug-release-0.2.md). It is a debug build for development testing.

- One-to-one encrypted messages, up to 4,096 bytes.
- Pairing with a contact in person, by QR code.
- Queued messages survive an app restart. A message shows **Delivered** only when the other phone sends back an authenticated receipt.
- Keys and history are stored encrypted on the phone, with backup and transfer switched off.
- Nearby messaging over Bluetooth and Wi-Fi, which needs Android 10 or newer.
- Old unencrypted Bluetooth chat has been removed.
- Group chats (new, 30 November 2026). You can create a group and invite people in person with a QR code, and they join the same way. The group has one setting, group scramble, which you choose when you create it. Members send text to the group. A new member's request to join is shown to the group. Members can vote to remove someone, any member can propose a removal, and a member can leave on their own with no vote. After a removal or a leave the group changes its keys, so the person who went can't read later messages. Group hand-overs, messages and pieces expire 32 days after the group was created. Groups have been tested on an emulator, not yet on real phones.

### What is not proven yet

- Nearby messaging has been tried on several real phones by the project owner (November 2026), including a message passed on through a middle phone, and it works, in the background as well as with the app open. These were the owner's own hands-on checks. Radio range, how many phone models it works on, and battery use haven't been measured yet.
- Group chats have only been tested on an emulator and in automated tests, not on real phones.
- Android only. There is no iOS version, and no attachments or lost-phone recovery.
- If you lose the phone's keys, your saved identity and history are gone.
- The [security audit notes](docs/audit/2026-11-25-security-audit.md) list open problems found in a manual review by the project's own team. That review is not independent.

### What is being built

Group chats are now in the app (see above). The screens for them are being redesigned. The larger "v3.1" update (new pairing, new storage) is designed in [docs/proposals/](docs/proposals/) and is still being built one stage at a time, partly as separate, tested experiments in [experiments/](experiments/). Some group rules are still open and await a project decision; [group mechanics](docs/GROUP_MECHANICS.md) lists them, for example how a new SuperAdmin is voted in after a removal.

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
| `relay-server/` | The internet relay (set aside for now) |
| `groups/` | Group rules and engine, used by the app's group chats |
| `experiments/` | Isolated, tested experiments for the v3.1 update. Not in the app |
| `docs/` | Architecture, security, proposals and audit notes |

### Build and test

The Android build steps are in [android/README.md](android/README.md). The main commands are:

```
./gradlew.bat :app:assembleDebug :app:testDebugUnitTest :app:lintDebug :app:assembleDebugAndroidTest
./gradlew.bat :app:connectedDebugAndroidTest
```

The second command needs an emulator or phone. For manual testing on phones, see [testing on Android](docs/testing-android.md). The relay, set aside for now, has its own notes in [relay-server/README.md](relay-server/README.md).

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

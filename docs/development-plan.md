# Development plan

This is the working plan for Yap: what's done, what's next and what has to happen before version 1.0. Yap is at 0.9.x, debug builds only, Android only. For what the app does today, see the [main README](../README.md).

## Done

- One-to-one and group chats, end-to-end encrypted with libsignal. Photos, voice notes, files, replies, reactions and forwarding.
- Adding friends by tapping phones or scanning QR codes, and from a shared group.
- Nearby messaging over Bluetooth and Wi-Fi, in the background, with messages hopping through other phones ([local mesh v2](proposals/local-mesh-v2.md), [v3](proposals/local-mesh-v3-proximity-wifi.md)).
- Changing link labels and hourly message addresses ([rotating address labels](proposals/rotating-address-labels.md)).
- Encrypted storage on the phone ([local storage](proposals/local-storage-v1.md)).
- Messages over the internet through Nostr relays and Tor, wake-ups, and direct phone-to-phone through Tor as a fallback ([stage 1](proposals/internet-v2-stage1.md), [stage 2](proposals/internet-v2-stage2.md)).
- Profile backup: Off, Easy and Strict.
- Flare in debug builds: camera, story row, nearby and friends flares.
- Enhanced security page and app lock.
- Removal of the old Bluetooth prototype, the old relay server and the old carrier code.

Being built is not the same as being proven. The [main README](../README.md#what-doesnt-yet) lists what has not been tried on real phones.

## Next

- **Wake-ups through Google push**, with ntfy for people who don't want Google. This comes with a Play Store build beside the fully open one ([Internet v2](proposals/internet-v2.md)).
- **Backup, stages 5 to 7** ([specification](proposals/profile-backup-spec-v1.md), section 17): a place you choose, moving from phone to phone, and group tests on real phones.
- **Backup's rough edges:** nothing has been tried on a real phone. Some warnings exist in the engine but have no screen yet, such as rejecting a friend's new phone notice ("This wasn't them") or saying one identity is on two phones. Restoring a Strict backup could not be shown on the emulator, and several Android versions were not run ([notes](audit/2026-12-16-backup-android-b3.md)).
- **Flare:** higher quality flares to friends over the internet, and night mode and HDR for the camera.
- **Measurements:** battery, radio range, and behaviour with several phones and many phone models.

## Later

- Editing, delete for everyone, mentions and disappearing messages ([message extras](proposals/message-extras-v1.md)).
- Attachments over about 256 KB ([attachments](proposals/attachments-v1.md)).
- Phones with signal passing nearby messages on to the internet.
- Bigger files over the internet through public file servers, after upload tests ([Blossom](proposals/blossom-v1.md)).
- The open group rules ([group mechanics](GROUP_MECHANICS.md)). They need a decision and a written specification before any code.
- Tuning on the phone. The code stays fixed and each phone adjusts a few numbers from its own experience: which link works best for each friend and time of day, which relays are fastest, when to listen harder or save battery, and how often to scan in familiar places. It would stay on the phone and never be pooled, never touch encryption, checks or trust, only choose between options that are already safe, stay within bounds so that nearby strangers can't steer it, and stay explainable for an audit. It waits until real-world testing shows where fixed rules fall short, and needs a written specification first because it touches routing.

## Before 1.0

- An independent security audit. Version 1.0 waits for it; until then releases stay at 0.9.x.
- Fixing what the audit finds, and the open items in the [security audit notes](audit/2026-11-25-security-audit.md).

I have no plans for an iPhone version. Outside contributors are welcome to make one.

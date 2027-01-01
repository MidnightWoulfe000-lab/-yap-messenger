# Yap debug builds: installing and limits

For anyone installing Yap to try it. Every build so far is a debug build (0.9.x), for development testing. It has not had an independent security audit, so don't rely on it for anything sensitive or dangerous. The file is named after the first encrypted release, 0.2.

## Install and pair

1. Download `yap-debug-<number>.apk` from the [debug-latest release](https://github.com/MidnightWoulfe000-lab/-yap-messenger/releases/tag/debug-latest) on each phone and open it.
2. Android 8 or newer is needed. Nearby messaging over Bluetooth needs Android 10 or newer.
3. Set your name, then turn on nearby messaging and allow what Android asks for.
4. Add a friend in person: hold the phones back to back, or scan each other's QR codes.

Messages can be up to 4,096 UTF-8 bytes. Waiting messages survive a restart, and sending again does not encrypt them again. A message that another phone has only carried is not delivered: **Delivered** needs an authenticated receipt from your friend's phone. There are no read receipts.

Updates are covered in [updating debug builds](debug-updates.md).

## Boundaries

- Radio range, battery use and behaviour across many phone models haven't been measured. Emulator tests don't show any of these. The [main README](../README.md#what-doesnt-yet) lists what has not been tried on real phones.
- There is no iPhone version, and one identity lives on one phone.
- Keys and history are lost if the phone's key store loses them. Only the profile backup can be restored, never messages. Without a backup, a lost phone means starting again.
- If storage is damaged or a key is missing, Yap stays locked and resets nothing.
- Some group rules are still open. See [group mechanics](GROUP_MECHANICS.md).
- CI signs the published APK with a private key (see [signing](signing.md)). It contains arm64-v8a and x86_64 native libraries.

The first release's encryption contract is the [endpoint contract](android-endpoint-v1.md), and its test results are in [0.2 verification](debug-verification-0.2.md). The Android native code links libsignal, which is AGPL-3.0-only.

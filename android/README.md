# Yap for Android

The Android app, for anyone building it. It is at 0.9.x, debug builds only, with no
independent security audit.

It has one-to-one and group chats, pairing in person, encrypted storage, nearby messaging
over Bluetooth and Wi-Fi that keeps running in the background, and messages over the
internet through public relays and Tor. What works and what doesn't is in the
[main README](../README.md). How nearby messaging works is in
[local mesh v2](../docs/proposals/local-mesh-v2.md), and installing is covered in
[debug builds](../docs/debug-release-0.2.md).

## Build

Install Java 17, Android platform 35, Build Tools 34.0.0, NDK 28.2.13676358,
Rust 1.100.0, Protobuf `protoc` and the Rust targets `aarch64-linux-android` and
`x86_64-linux-android`. Set `JAVA_HOME`, `ANDROID_HOME` and `PROTOC` as needed.

Build both native libraries from the repository root:

```powershell
./scripts/build-native.ps1
```

On Linux/macOS use `bash scripts/build-native.sh`. Then from `android/`:

```powershell
./gradlew.bat :app:assembleDebug :app:testDebugUnitTest :app:lintDebug :app:assembleDebugAndroidTest
./gradlew.bat :app:connectedDebugAndroidTest
```

Use `./gradlew` on Linux/macOS. APK output is
`app/build/outputs/apk/debug/app-debug.apk`. Pre-build checks reject missing native
libraries. Native compilation uses locked dependencies and 16 KiB ELF alignment.

Unit tests cover the app's rules, including the nearby link layer (`MeshHubTest`) and
flood slow mode (`FloodGuardTest`). Device tests cover pairing, restarts, missing keys and
the screens. None of them shows that Bluetooth or Wi-Fi works between real phones; see
[testing on Android](../docs/testing-android.md).

## Interface

The app follows the [approved v2 design](../docs/design-system.md). The Network screen
shows only real connections. In debug builds, Settings → Preview the full design shows
labelled sample conversations and groups; the preview cannot send, turn on a radio or clear
your history.

See [the endpoint contract](../docs/android-endpoint-v1.md) and
[implementation notes](../docs/messaging-implementation.md).

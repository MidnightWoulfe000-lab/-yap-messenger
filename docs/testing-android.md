# Testing Yap on Android

Checks to run on real phones and on an emulator, for anyone changing Yap. Emulators have no Bluetooth or Wi-Fi radio links and no NFC, so nearby messaging and tapping need real phones. A successful build proves only that the code compiles.

## Getting the APK

Install the latest build from the repository's [debug-latest release](https://github.com/MidnightWoulfe000-lab/-yap-messenger/releases/tag/debug-latest), or take the **yap-android-debug** artifact from a run of **Android debug build** under the Actions tab. Android may ask you to allow installs from your browser or file manager. Only install builds from this repository.

## Two-phone messaging check

1. Install the same build on both phones and set up a name on each.
2. On both, turn on nearby messaging and allow what Android asks for.
3. Add each other as friends by tapping the phones together. Repeat once with **No NFC? Use a QR code**.
4. Send messages both ways. Each should show **Delivered** only after the other phone has it.
5. Send a photo, a voice note and a file.
6. Close Yap on one phone and send to it from the other. Check the notification shows no name or text.
7. Turn nearby messaging off and send over the internet. The message should still arrive, more slowly.

## Nearby messaging over Wi-Fi

This tests encrypted chat between two friends. Turn **Messages over the internet** off first. See [local mesh v2](proposals/local-mesh-v2.md).

1. **Same Wi-Fi:** connect both phones to the same Wi-Fi network. Turn mobile data off to prove no internet is used. Bluetooth can be off.
2. On both phones open **Connections** and tap **Turn on nearby messaging**. Refusing the Bluetooth prompt must still turn on Wi-Fi.
3. Pair: phone A shows its code, phone B scans it, then B shows its code and A scans it. Pairing must complete with only Wi-Fi on. Status should say it is looking for the phone nearby, then save the contact.
4. Send messages both ways. Check the nearby count shows 1 phone.
5. **Hotspot:** turn on phone A's hotspot, join it from phone B, and repeat steps 2–4. This uses the gateway fallback if the hotspot blocks discovery.
6. **Rotation:** leave both phones connected for 25 minutes and keep messaging. Expect a brief reconnect every 10–20 minutes; no message may be lost or duplicated.
7. **Mixed:** turn Bluetooth on as well. There must still be one link per phone (nearby count 1), not two.
8. **Privacy check (optional, technical):** with a network scanner such as an mDNS browser app, the service name should be `yap-` plus 32 hex characters and change after each restart or rotation.

9. **Background:** with nearby messaging on, press Home and lock both phones. A "Nearby messaging is on" notification should stay in the notification shade (not on the lock screen). Send from a third phone or unlock one to send; the locked receiver should show a generic "New message" alert with no name or text. Tap **Pause** in the notification and confirm nearby messaging turns off.
10. **Carrier hop in the background:** put phone B (carrier) locked in a pocket between A and C, where A and C cannot reach each other. A message from A should reach C.
11. **Killed app:** swipe Yap away from Recents with nearby messaging on. The notification should remain or return shortly and messaging should resume. Note the phone make if it does not: some manufacturers kill background apps.

Record phone models, Android versions and the network type (home router, public Wi-Fi, hotspot) for any failure.

## Nearby messaging with no router

Tests Wi-Fi Aware and Wi-Fi Direct. See [local mesh v3](proposals/local-mesh-v3-proximity-wifi.md). Use two or three phones, **Wi-Fi connected to nothing**, mobile data off, hotspot off, Bluetooth off.

1. Check each phone for Aware (`adb shell cmd wifiaware` or Settings feature lists). Note which phones have it, because Direct runs only on those without.
2. Turn on nearby messaging on both and allow **Nearby devices** (Android 13+) or location (Android 12 and older). Within about a minute the nearby count should show 1.
3. Pair and exchange messages both ways. Walk one phone out of range: the count should drop to 0. Walk back: it should return without touching either phone.
4. Aware phone with Direct-only phone: expect no link over Wi-Fi; Bluetooth must still link them if on.
5. Direct-only pair: expect a possible system prompt on connect. Record it, and whether the phone lost its normal Wi-Fi.
6. Rotation: leave connected 25 minutes. Expect a reconnect every 10–20 minutes, no loss or duplicates.
7. Refuse the Nearby devices permission: Bluetooth and shared-network Wi-Fi must still run.
8. Record phone models, Android versions, which radio linked (adb logcat) and any failure.

## On-screen (instrumented) tests

Run them with `./gradlew :app:connectedDebugAndroidTest` against one booted emulator. I use an Android 9 (API 28) Pixel 4 image.

- The test runner (`YapTestRunner`) sets text size to 1.0 and turns Android's animations off for the run, then puts the old values back. A text size left at 2.0 on a shared emulator once caused about thirty failures.
- If you start tests with `adb shell am instrument`, name `org.yapmessenger.app.test/org.yapmessenger.app.YapTestRunner`, or those settings are not set.
- To run with animations on, add `-e animations 1` to `am instrument`.
- On a headless emulator, drawing slows down and stalls as one app process runs test after test: screenshots time out, Compose never goes idle, an activity never closes, or the app is killed with `ThreadedRenderer.finalize() timed out`. Run the suite in four parts, each in a new process. This takes eight failures a run down to one or two:

  ```bash
  for i in 0 1 2 3; do
    adb shell am instrument -w -r -e numShards 4 -e shardIndex $i org.yapmessenger.app.test/org.yapmessenger.app.YapTestRunner
  done
  ```

  Run any test that still fails on its own before treating it as a fault. Our headless image only boots with `-gpu host`.
- These tests do not cover large text. Check 200% font size by hand, as below.

## Compose interface checks

Run the [local build and test commands](../android/README.md#build) before committing. CI builds the APK, runs unit tests and lint, and compiles the device tests. Run device tests separately with a connected emulator or phone.

- System Back returns from a page to the one before it, ending at Chats. With the keyboard open, Back closes the keyboard first.
- Try a small phone, landscape and 200% font size. Scroll through the connection controls and settings text; keep the composer above the keyboard.
- Try Android's Remove animations setting. No decorative loops should run.
- Confirm the Network screen shows no invented peers, distances or routes, and that a chat or avatar implies no verified identity or live connection.
- Check that the local phone stays at the centre of the network picture, before and after a peer connects.
- Open a sent message's details. A message that was only passed on must not show as delivered.
- Open **Settings → Preview the full design**. Check all six screens against the [approved v2 reference](../design/proposals/yap-refined-six-screen-v2.png). Confirm that the sample banner stays visible, mesh links are solid lime, and internet links are dashed cobalt with text labels. Exit preview and confirm your own history is intact. The preview is in debug builds only.
- In preview, sending and clearing must be disabled, and nothing may turn on a radio. Sample groups and join requests are read-only.
- Rotate while composing a message. The page and draft should survive.

If something fails, record the phone models, Android versions and the message Yap showed.

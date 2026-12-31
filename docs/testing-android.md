# Testing Yap on Android

We have added an automated Android build to GitHub Actions. It compiles the debug app and saves an APK as a workflow artifact.

## Getting the APK

1. Open the **Actions** tab in our GitHub repository.
2. Select **Android debug build** and open a successful run.
3. Download the **yap-android-debug** artifact.
4. Extract the ZIP and install the APK on two Android phones.

Android may ask you to allow installs from your browser or file manager. Only install test builds from our own repository. Debug APKs are not production releases.

## Two-phone messaging check

1. Turn on Bluetooth on both phones.
2. Open Yap on both phones and grant the requested permissions: Nearby Devices on Android 12+, or Location on Android 8–11 for BLE scanning.
3. In **Network**, open the top-right connection controls and tap **Make this phone discoverable** on both phones. Wait for confirmation.
4. On phone A, open **Chats → Nearby Yap phone**, type `Hi from A` and tap **Send**.
5. Keep both apps on screen. Phone B should show the incoming text. Phone A should show **Bluetooth acknowledged**, which confirms a GATT write, not end-user delivery or reading.
6. Repeat from B to A, then try a 20-byte message and five emoji (20 UTF-8 bytes). Six emoji must disable Send and show the byte-limit error. The keyboard Send action must also respect this limit.
7. Turn Bluetooth off on the sender and try sending. The draft should remain available for retry. Turn Bluetooth on, make both phones discoverable again and retry.

## Nearby messaging over Wi-Fi

This tests the paired, encrypted chat (not the legacy Bluetooth chat). See [local mesh v2](proposals/local-mesh-v2.md).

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

Run them with `./gradlew :app:connectedDebugAndroidTest` against one booted emulator. We use an Android 9 (API 28) Pixel 4 image.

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

Run the [local build and test commands](../android/README.md#build-and-automated-checks) before committing. CI builds the APK, runs unit tests and lint, and compiles the device tests. Run device tests separately with a connected emulator or phone.

- System Back: Bluetooth controls → conversation → Chats; Network/Settings → Chats. With the keyboard open, Back should dismiss it first.
- Try a small phone, landscape and 200% font size. Scroll to the discoverability button and settings text; keep the composer above the keyboard.
- Try Android's Remove animations setting. No decorative loops should run.
- Confirm the network view shows no invented peers, distances or routes, and that the chat/avatar implies no verified identity or live connection.
- Check that the local phone stays at the centre of the network, before and after observing or connecting to a peer. Technical explanations belong in connection/privacy details; the main screens should not repeat prototype banners.
- Tap a real outgoing message to inspect its timeline. Acknowledged writes must leave **Delivered → Recipient receipt not confirmed**. Failed/interrupted attempts must retain their draft and never become confirmed deliveries.
- Open **Settings → Preview the full design**. Check all six screens against the [approved v2 reference](../design/proposals/yap-refined-six-screen-v2.png). Confirm that the sample banner stays visible, mesh links are solid lime, and internet links are dashed cobalt with text labels. Exit preview and confirm live history is intact.
- In preview, Send and Clear this session must be disabled, and no discoverability action may invoke Bluetooth. Groups and membership requests remain read-only examples.
- Rotate while composing a real message. The route and draft should survive; an active send that stops must be shown as unconfirmed.

If it fails, record the phone models, Android versions and the message displayed in Yap. This helps us fix real compatibility issues rather than guessing.

## Important

The APK exchanges short, user-written BLE messages with no saved history, authentication or encryption. There are no user accounts, encrypted rooms or relay routes. Do not rely on it for private conversations.

A successful cloud build proves the code compiled. It does not prove that Bluetooth works correctly on real phones.

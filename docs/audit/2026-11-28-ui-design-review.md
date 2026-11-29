Reviewer: Gemini (Antigravity)

# UI Design Review — `ui/yap-launch-motion`

Reviewed the Android UI on branch `ui/yap-launch-motion` against [docs/design-system.md](../design-system.md), the approved refined six-screen v2 mockup, and the checklist in [AGENTS.md](../../AGENTS.md): hierarchy, contrast, text scaling, touch targets, reduced motion, navigation, loading and error states, privacy and feasibility.

---

## Findings

### Navigation & hierarchy

1. **Unused `YapNavigation` and Settings discoverability under YapUI v2.**
   - In YapUI v2, the bottom navigation bar was intentionally removed: `ChatsScreen` places `Mesh activity` inline (`ChatsScreen.kt` lines 79–97) and opens `Settings` from `ProfileScreen` (`ChatsScreen.kt` lines 59–61 → `Profile.kt` line 191).
   - `YapNavigation` in `android/app/src/main/java/org/yapmessenger/app/YapComponents.kt` (lines 136–154) and `ConnectionStatus` in `android/app/src/main/java/org/yapmessenger/app/Profile.kt` (lines 207–216) remain unused dead code. Because `Settings` sits behind an unlabelled avatar button, new users may still find Settings less discoverable.

2. **Filter tabs and composer/send button still use pill/circular shapes forbidden by the November 2026 facelift.**
   - `docs/design-system.md` (line 64) states: *"No pills. Filters are text tabs with a lime underline, status is plain text with a dot, buttons and the composer are rounded rectangles... Avoid chips and fully rounded buttons."*
   - `android/app/src/main/java/org/yapmessenger/app/ChatsScreen.kt` (lines 70–73) styles the `All` / `Groups` / `Unread` filters with `RoundedCornerShape(50)` and a solid `Lime` pill fill when selected.
   - `android/app/src/main/java/org/yapmessenger/app/ConversationScreen.kt` (lines 112, 120) uses `RoundedCornerShape(28.dp)` on the composer `TextField` and `CircleShape` on the `FilledIconButton` send button.

3. **Message details screen does not use the approved lime-framed vertical timeline.**
   - `docs/design-system.md` (lines 7, 34) specifies the *"approved rounded, lime-framed vertical timeline"*.
   - `android/app/src/main/java/org/yapmessenger/app/MessageDetailsScreen.kt` (lines 24–41) renders separate `DetailRow` cards (`Sent`, `Route`, `Delivery`) rather than a lime-framed vertical timeline.
   - In addition, when `message.fileName != null`, `MessageDetailsScreen.kt` (line 28) displays only `message.fileName`, omitting `fileSize` and the document icon shown in `ConversationScreen.kt` (lines 89–94).

4. **Exiting Design preview via Back returns to Chats rather than Settings.**
   - Entering Design preview from `SettingsScreen` (`YapApp.kt` line 104) switches `screen` to `"chats"`. Pressing Back from `"chats"` while `preview` is true (`YapApp.kt` line 67) turns off `preview` and leaves the user on live `ChatsScreen`, rather than returning to `SettingsScreen`.

### Contrast & theming

5. **Unread chat card secondary text on `Blue` (`#314CFF`) is borderline for normal/small text.**
   - `android/app/src/main/java/org/yapmessenger/app/ChatsScreen.kt` (lines 131, 138, 142) draws `White.copy(alpha = .88f)` snippet and timestamp text over `Blue` (`#314CFF`). That drops contrast to roughly 4.4:1, just below WCAG AA (4.5:1) for 14sp `bodyMedium` and 12sp `labelSmall`.

6. **Disabled composer `TextField` relies on Material 3 default disabled alpha.**
   - `android/app/src/main/java/org/yapmessenger/app/ConversationScreen.kt` (lines 111–118) sets `disabledContainerColor = Surface` (`#121620`) without overriding `disabledTextColor` or `disabledPlaceholderColor`. Material 3 defaults to 38% `onSurface` opacity, which falls below 4.5:1 on `#121620` (unlike `YapButtons.kt` lines 13–18, which explicitly fixed disabled contrast).

7. **System bar and Android window theme mismatch.**
   - `android/app/src/main/java/org/yapmessenger/app/MainActivity.kt` (lines 28–29) passes `Color.rgb(13, 16, 24)` (`#0D1018`, the older ink token) to `enableEdgeToEdge`, whereas `YapTheme.kt` (line 17) and `res/values/launch_theme.xml` (line 3) use `#06080E`.
   - `android/app/src/main/AndroidManifest.xml` (line 33) and `android/app/src/main/res/values/launch_theme.xml` (line 2) inherit from `Theme.Material.Light.NoActionBar` despite a dark `#06080E` window background, which can cause light-themed system dialogs or widgets to clash.

### Text scaling & layout overflow

8. **Network map hides all node labels when `fontScale > 1.35f`.**
   - `android/app/src/main/java/org/yapmessenger/app/NetworkScreen.kt` (lines 134, 198–201) sets `val showLabels = LocalDensity.current.fontScale <= 1.35f` and omits all node names and subtitles above `1.35f`. Users with large system font sizes (explicitly listed in `docs/design-system.md` line 53) lose all labels on the map, even though the peer list below still shows them.
   - At `fontScale` between `1.15f` and `1.35f`, labels sit inside a fixed `width(116.dp)` box (`NetworkScreen.kt` line 194) where long subtitles can wrap or overlap adjacent nodes.

9. **Fixed-size avatars and unread badges clip scaled `sp` text.**
   - `android/app/src/main/java/org/yapmessenger/app/YapComponents.kt` (lines 77, 82) uses a fixed `Modifier.size(size.dp)` container with `fontSize = (size * .4f).sp`. At `fontScale = 2.0f`, two-letter initials in 40dp–42dp avatars (`ChatsScreen.kt` line 60, `ConversationScreen.kt` line 36) can clip.
   - `android/app/src/main/java/org/yapmessenger/app/ChatsScreen.kt` (lines 145–146) puts `labelMedium` (`12.sp`) unread counts inside a fixed `Modifier.size(26.dp)` circle, which clips at large font scales or multi-digit counts.

10. **Single-line `Mesh activity` row truncates status at large font scales.**
    - `android/app/src/main/java/org/yapmessenger/app/ChatsScreen.kt` (lines 79–97) places `"Mesh activity"` (`maxLines = 1`) and `meshLine` (`maxLines = 1`, `overflow = TextOverflow.Ellipsis`) in a single horizontal `Row`. At large font scales on narrow screens, `"Mesh activity"` squeezes `meshLine` down to a few characters.

11. **Oversized onboarding headings and un-wrapped welcome row.**
    - `android/app/src/main/java/org/yapmessenger/app/Profile.kt` (lines 143, 155) overrides `headlineLarge` to `36.sp` and `40.sp` (outside `YapTheme.kt` line 63's `32 / 28 / 22 / 17 / 16 / 14 / 13 / 12` scale).
    - `Profile.kt` (lines 142–145) places `"Welcome to"` and `Wordmark(44.dp)` in a non-wrapping `Row`, so large font scales can push the wordmark off the right edge.

### Touch targets & spacing

12. **Scrollable secure screens lack bottom breathing room.**
    - `SecureIdentityScreen` (`SecureScreens.kt` lines 264–286), `SecureStorageScreen` (`SecureScreens.kt` lines 295–305) and `SecureContactScreen` (`SecureScreens.kt` lines 318–349) omit the `Spacer(Modifier.height(24.dp))` present at the bottom of `SecureConnectionsScreen` (line 255) and `AboutMessagingScreen` (line 377), leaving the final element flush against the bottom edge.
    - Existing interactive targets (`IconButton`, `ActionRow` at `72.dp`, `ToggleRow` at `56.dp`, `ArrowButton` at `56.dp`, `TextButton`s with `heightIn(min = 48.dp)`, and `ColourPicker` cells at `48.dp`) meet the `48dp` minimum.

### Reduced motion

13. **QR code rotation crossfade ignores reduced-motion settings.**
    - `YapLaunch.kt` (line 31) and `NetworkScreen.kt` (line 113) both respect `reduceMotion` and `systemMotionEnabled()`.
    - However, `PairingQr` in `android/app/src/main/java/org/yapmessenger/app/SecureScreens.kt` (line 157) runs `Crossfade(grid, animationSpec = tween(250), label = "code")` unconditionally without checking `reduceMotion` or `systemMotionEnabled()`.

### Loading & error states

14. **Licence asset load has no error handling.**
    - `MessagingLicencesScreen` in `android/app/src/main/java/org/yapmessenger/app/SecureScreens.kt` (line 386) calls `context.assets.open("messaging-licences.txt")` inside `LaunchedEffect(Unit)` without a `try/catch`; a missing or unreadable asset will crash the activity instead of showing an error message.

15. **QR generation runs synchronously during composition without error handling.**
    - `PairingQr` in `android/app/src/main/java/org/yapmessenger/app/SecureScreens.kt` (lines 151–155) calls `QRCodeWriter().encode(...)` synchronously inside `remember(value)` on the UI thread with no fallback if encoding throws.

16. **Manual pairing and relay inputs are cleared before knowing whether the action succeeded.**
    - `PairingScreen` (`SecureScreens.kt` line 135) clears `packageText = ""` immediately upon calling `model.importPairing(packageText, name)`.
    - `SecureConnectionsScreen` (`SecureScreens.kt` line 245) clears `credential = ""` and `ca = ""` immediately upon calling `model.saveRelay(...)`. If validation or saving fails, the user loses their input.

17. **Non-permission Bluetooth status errors can be hidden in `ConversationScreen`.**
    - `android/app/src/main/java/org/yapmessenger/app/ConversationScreen.kt` (line 67) only displays `status` when `pending`, `messages.lastOrNull()?.failureReason != null`, or `status.contains("permission", true)`. Other error messages in `session.status` (for example, Bluetooth disabled) are not shown in the conversation view.

18. **Groups empty-state copy still refers to the legacy 20-byte nearby chat.**
    - `android/app/src/main/java/org/yapmessenger/app/ChatsScreen.kt` (line 156) displays `"For now, you can exchange short messages with a nearby Yap phone."` even when paired encrypted contacts exist.

### Privacy & feasibility

19. **Honest network, route and receipt representation is respected.**
    - `NetworkScreen.kt` (lines 66–70, 112) does not guess radio types when `meshLinks.size != meshPeers`, caps the visual map at three local links with an explicit count note, and confines sample peers (`Ravi`, `Priya`, `Maya`) to the clearly labelled `Design preview · Sample data` mode (`YapApp.kt` lines 75–81).
    - `MessageRoute.kt` (lines 15–22) returns `MessageRoute.Unknown` (`"Not recorded on this phone yet"`) for live messages, never inventing relay hops.
    - `MessageDetailsScreen.kt` (lines 38–43) clearly distinguishes a Bluetooth/relay acknowledgement from recipient delivery confirmation.

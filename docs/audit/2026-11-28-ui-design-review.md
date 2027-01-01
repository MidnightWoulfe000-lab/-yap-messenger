# UI design review, 28 November 2026

A check of the Android screens against the [design direction](../design-system.md) and the checklist in [AGENTS.md](../../AGENTS.md): layout, contrast, text size, touch targets, reduced motion, navigation, loading and error states, privacy and feasibility. It is for anyone working on the interface. It was reviewed with AI tools, from the code, not independently audited.

The screens have been redesigned since. Each finding below says where it stands in the current code. Nothing here was checked on a phone or emulator.

## Still open

- **Design preview and Back.** Opening the preview from Settings goes to Chats, and Back leaves the preview there instead of returning to Settings.
- **Network map at large text sizes.** All node names are hidden when the system font scale is above 1.35 (`NetworkScreen.kt`). The list below the map still shows them.
- **Avatar initials** are sized in text units inside a fixed-size circle, so they can clip at large font scales (`YapComponents.kt`).
- **Unread count badges** now grow sideways, but have a fixed height of 22 dp and can clip at large font scales (`ChatsScreen.kt`).
- **Welcome heading.** "Welcome to" and the wordmark share one row that does not wrap (`Profile.kt`).
- **Light window theme.** The manifest and `launch_theme.xml` still build on Android's light theme under a dark app, so system widgets may look out of place.
- **Licence page.** Loading the licence text has no error handling; a missing file would crash the app (`SecureScreens.kt`).
- **QR code.** It is generated on the interface thread with no fallback if that fails (`SecureScreens.kt`).
- **Errors in a chat.** The connection status line appears only for a waiting or failed message, or a permission problem. Other problems, such as Bluetooth being off, are not shown there.
- **Filters** are now rounded rectangles rather than pills, but not the underlined text tabs the design direction describes. They are also 38 dp high, under the 48 dp touch target.

## Fixed since

- The unused navigation bar code is gone, and the avatar button is labelled "Settings" for screen readers. It still has no visible label.
- Message details has the timeline, and shows a file's name, size and icon.
- The blue unread card, whose small text was just under the contrast guideline, is gone.
- The status and navigation bars are transparent over the app's own colours.
- The one-line "Mesh activity" row that cut off its status is now an icon button.
- Headings follow the theme's type scale.
- Identity, storage and contact pages have space at the bottom.
- The QR code fade respects reduced motion.
- The pairing paste box and relay fields, which cleared your typing before saving had worked, have been removed.
- The Groups empty state no longer mentions the old unencrypted chat.

## Not rechecked

- The message box was rebuilt; its contrast when disabled has not been measured.

## What was right

Sample people appear only in the design preview, which carries a "Sample data" banner. The review found no invented routes, distances or delivery confirmations.

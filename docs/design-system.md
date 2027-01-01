# Yap design direction

## The idea

**A living network meets a new internet.** Yap should feel youthful and alive without becoming a sci-fi dashboard. Messaging comes first. The network is visible when it helps people understand whether their messages can travel.

Our implementation reference is the **approved refined six-screen concept, v2**, based on the original concept: [view the design](../design/proposals/yap-refined-six-screen-v2.png). It preserves the original visual identity. The user approved the v2 framed message timeline and a network visualisation that distinguishes local mesh from internet links.

The board uses sample data and includes planned features. It does not authorise new cryptography, routing, receipt or group-governance protocols.

## Starting colours

| Role | Colour |
| --- | --- |
| Ink background | `#0D1018` |
| Raised surface | `#191E2B` |
| Electric lime | `#C7FF3C` |
| Cobalt | `#314CFF` |
| Coral accent | `#FF7958` |

These are starting brand tokens, not a complete accessible palette. Test contrast on actual surfaces before using any pairing.

The native implementation keeps the original Android type family and weights, with outline icons, quieter surfaces and inset separators. The ink background is deeper than the initial token so the network fabric and lime controls have clearer contrast. Settings uses a plain heading and grouped rows; the detached corner flourish has been removed.

## Shape and type tokens

All in `YapTheme.kt`. Use these instead of writing a radius or a font size by hand.

- **Shapes (`YapShapes`):** `XSmall` 8 dp, `Small` 12 dp, `Medium` 16 dp (buttons, cards, fields), `Large` 24 dp (large cards, dialogs), `Sheet` (top corners 28 dp). `CircleShape` is for avatars, round icon buttons, dots, badges, sheet handles and thin bars only. No capsule buttons, chips, tabs or fields.
- **Type:** use `MaterialTheme.typography`. The scale is 32 and 28 (headlines), 22 and 17 (titles), 16, 14 and 13 (body), 14, 12 and 11 (labels). Do not set `fontSize` by hand; `YapType.Emoji` (24 sp) is only for emoji glyphs.
- **Surfaces:** `SurfaceDeep`, `SurfaceMid` and `SurfaceRaised` step up from the ink background; `Violet`, `BlueGlow`, `LimeBright` and `LimeEdge` complete the palette. Avatar and artwork colours are content and stay where they are drawn.

## Layout and interaction

- Primary navigation: Chats, Network and Settings. Groups live within Chats.
- Keep the chat list compact, with the wordmark, search, new chat and All/Groups/Unread filters. Conversations and detail screens use Back navigation without the primary tab bar.
- Conversations should be immediately usable, with a clear composer and readable bubbles.
- Network view: display only verified facts from the actual connection layer. Discovery does not equal trust.
- The living network visualisation is a signature of Yap. A continuous, gently moving particle fabric surrounds the centred local phone, with peers arranged around it. Solid lime links denote local connections; dashed cobalt links denote internet connections. A text legend accompanies the links being shown. Node positions are abstract, not geographical distances. Respect both Android's Remove animations setting and the in-app Reduce motion control.
- Live mode currently shows only local Bluetooth observations. Do not draw persistent connections after a write disconnects, or invent peers, relays or internet links. A received message does not establish an authenticated identity.
- Message journey: show as an optional detail view. Display local events that were observed; show route information only when routing data exists.
- Use the approved rounded, lime-framed vertical timeline. Live message details show observed local attempt and Bluetooth acknowledgement times, with recipient delivery explicitly unconfirmed. Do not call an attempt a queued message when no queue exists. The completed Queued/Sent to peer/Delivered journey belongs to the labelled future-state preview until its supporting protocol exists.
- Prefer restrained pulses and transitions; honour reduced-motion settings. The rules and numbers are in the Motion section below.
- Use scalable text, adequate contrast and Android touch targets of at least 48dp.
- Keep queued, relayed, acknowledged and delivered states distinct. A BLE write acknowledgement is not proof a person received or read a message.

Primary screens use short product labels. Connection limits, identity checks and security details remain available in Connections and Privacy & identity, rather than repeated prototype banners, geometry explanations or planned-transport legends. Live status still distinguishes a connected phone from one seen recently. Preview sample labels and unconfirmed recipient receipts remain explicit.

## Motion

All the numbers live in `YapMotion` (`YapMotion.kt`). Nothing in a screen types its own duration, easing or spring.

**One flag.** `yapMotionAllowed()` is true only when the in-app Reduce motion switch is off and Android's animation scale is above zero. It is provided once (`ProvideYapMotion`, in `MainActivity` and `YapApp`) and read live everywhere. With motion off there are no slides, springs or scales; changes are instant, and endless loops show a still frame.

| Token | Value | Use |
|---|---|---|
| Quick | 120 ms | press, toggles, icon turns, small things leaving |
| Standard | 200 ms | fades, scrims, expand and collapse, menus, list items, sibling fades in |
| Page | 280 ms | the fade part of a page being pushed or taken off |
| Sheet exit | 240 ms | a sheet or page dropping away |
| Enter easing | FastOutSlowIn | things arriving |
| Exit easing | FastOutLinearIn | things leaving |
| Ambient | Linear, 3.6 s and up | loops only (network picture, tap stages) |
| Spring | damping 0.85, MediumLow | sheets rising, the chat stage expanding, the Settings pull, the shared avatar, swipe return |

**Screen levels.** Every screen has one fixed level (`screenLevel`), and a screen change is a push, a pop or a sibling switch according to the two levels, never according to where the person came from. So Back is always the exact reverse of Open.

- Level 0: Chats, Network and Settings. Switching between them is a sibling fade (200 ms in, 120 ms out).
- Level 1 and deeper: every other page (chat, pairing, profile, preference pages, group pages, contact details, message details and so on). A push makes the new sheet rise on the spring while the page behind dims to 60%. Back drops the sheet (240 ms, drawn on top) while the page behind returns. A page sitting under a push never moves its own sheet.
- The same level swapping (pairing to the new chat) is a fade.

**Sheets.** Attach, Forward, the tab editor, media and files, the avatar picker and the QR code all use one `YapBottomSheet`: scrim fades in 200 ms, the panel rises on the spring, and it leaves over 240 ms. Closing waits for the animation itself. The avatar maker and the photo viewer fade out as they close. Dialogs stay on Android's own animation.

**Other rules.** Menus fade with a small slide and a 40 ms stagger in, and fade together out. Expand rows use expand plus fade (200 ms in, 120 ms out). Lists that change use `animateItem` (the chat list). Onboarding steps, the lock screen and the swap into the app use the sibling fade. Full-screen dialog windows measure their own bars (`rememberDialogBarCover`), because Android 15 reports no insets inside them.

## Live mode and design preview

The app starts in live Bluetooth mode. **Settings → Preview the full design** opens a read-only sample experience covering all six screens. Keep the **Design preview · Sample data** banner visible on every preview screen and provide Exit preview. Preview controls must never send Bluetooth messages, change live message history, or imply that group, attachment, internet or mesh transport features are implemented.

Settings rows should lead to useful controls or honest explanations of unavailable capabilities. No enabled controls that silently do nothing. Message history stays in memory for the app session and survives activity recreation; there is no saved history.

## Build sequence

1. Implement shared colour, spacing and typography tokens.
2. Build a static Chats screen and Conversation screen with clearly labelled sample data.
3. Wire real Bluetooth status and incoming messages into the interface.
4. Build a Network view based on real discovery events.
5. Test on different Android screen sizes and with large font settings.
6. Carry the same design language to iOS without copying Android-specific interaction patterns.

This is a design specification, not a claim that these screens or secure features are already implemented.

## Facelift, November 2026

The user approved a refined direction that keeps the original identity (black, electric lime, cobalt, coral) and makes it more polished:

- **Black base** (`#06080E`) with a faint lime glow, raised gradient cards with hairline borders, and per-friend avatar colours (lime, cobalt, coral, violet).
- **A much larger wordmark** on Chats. The user supplied a new logo image to replace the typed one; it goes through the single `Wordmark` composable.
- **No pills.** Filters are text tabs with a lime underline, status is plain text with a dot, buttons and the composer are rounded rectangles, and the navigation is a flat bar with a lime marker above the selected tab. Avoid chips and fully rounded buttons.
- **Network screen:** a centred layout with rings around "You", solid lime local links and dashed periwinkle internet links. As before, show only verified connections; the sample network exists only in the labelled preview.
- **Onboarding and profile:** first-run onboarding and a local profile (name and avatar colour, stored on the phone only and never sent to contacts).

This supersedes the earlier mockup for look and feel. The rules about honest network state, receipts and sample data still apply.

## GIFs and stickers from the keyboard

Owner decision, 3 December 2026: Yap has no GIF or sticker search and contacts no GIF or sticker service. Pictures come from the keyboard (its GIF and sticker buttons, through the message field's rich-content route) or from the gallery.

- **GIFs** are sent unchanged as a file attachment of type `image/gif`, so they stay animated. They have the same size limit as a photo (about 250 KB).
- **Stickers** are sent unchanged as a file attachment of type `image/webp` or `image/png`, named `sticker.webp` or `sticker.png`. The sending phone makes this choice only for pictures that came from the keyboard and are transparent or animated; anything from the gallery is a photo.
- **How the other phone knows.** The attachment format has no field for "sticker", and adding one would mean changing the protected `core/` code, so none was added. The receiving phone decides from the attachment itself: the file kind, a `sticker.` name and a WebP or PNG type (`AttachmentRef.isSticker`). It does not guess from the picture's contents. A person who sends an ordinary file with that name and type will therefore see it drawn as a sticker.
- **In the chat:** a GIF loops inside a normal bubble. A sticker has no bubble or background and is about 160 dp square, with the time and status small underneath. With system animations off both show their first frame and a tap plays them.
- **Chat list and notifications** say "GIF" or "Sticker". Forwarding re-sends the same name and type, so a forwarded GIF or sticker keeps its kind.

## Flare

Flare has no tab of its own (31 December 2026). It lives in a row of circles on the dark stage of Chats, above search:

- "Your flare" first. A tap opens the camera, or plays your own live flares with a plus badge for the camera. Press and hold opens the Flare page.
- One "Nearby" circle with a bolt, a count and a cobalt (`BlueGlow`) ring. Chats never shows a stranger's picture or name.
- One circle for each friend with a live flare: lime ring while one is unseen, quiet grey when all are seen.

The row is hidden in the archive, while searching and whenever Flare is off. Watching is full screen, with a bar for each flare: tap the right half for the next, the left half for the previous one, and press and hold to pause. With TalkBack on nothing moves on by itself. The Flare page holds only the switch, "Hide me now" and the Enhanced security notice, and is also reached from Settings.

The camera has one button: tap for a photo, hold for a clip, with a lime ring running round it over the 15 seconds. The ring alone shows the length; no seconds are written, and TalkBack is told once, as the button's state ("Recording, 15 seconds at most"). Photos and clips are 9:16 upright (16:9 held sideways). The camera's picture is trimmed equally at both sides, never stretched, and the preview shows exactly the part that is saved. The picture is as wide as the screen and starts under the status bar, with the close button floating on it and any spare room at the bottom by the hint; a shorter screen fits it by height. The shutter and switch button stay on the picture.

The picture to be posted stands where the camera showed it. Tap it or "Aa" and the caption is typed straight onto it, in the band, type and wrapping the finished caption will have. The picture never moves for the keyboard: only the caption is lifted above it while typing. The keyboard's Done key, Back or a tap elsewhere on the picture ends typing, and an empty caption disappears. Drag the caption up or down, or use its "Move up" and "Move down" accessibility actions. One lime send button, hidden while typing, opens a sheet like Forward's: Public flare, Your friends and each friend by name, all unticked to begin with; the flare goes to exactly the friends ticked. The sheet is one tone, and a chosen row shows a single tick at its right-hand end ("Your friends" only when every friend is ticked).

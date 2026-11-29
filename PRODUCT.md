# Product

<!-- impeccable:product-schema 1 -->

## Platform

android

## Users

Two audiences, treated as equally important (confirmed by the owner):

- Everyday people in patchy-network situations: friends and groups at events, festivals, travel or outages who want free chat that does not depend on the internet.
- People who cannot trust the network, such as places where connections are blocked or watched, for whom privacy and leaving no trail matter most.

Yap has to be simple enough for the first group while holding up for the second.

## Product Purpose

Yap is a free, open-source messenger that works with or without the internet. Phones talk directly over Bluetooth and Wi-Fi and pass messages along through other phones until they reach the right person. Success is a message getting through when the network is absent or untrustworthy, without leaving a trail and without the user needing to understand the mechanism.

## Positioning

Offline-first, mesh-carried messaging with in-person QR pairing and no trackable identifiers: nothing sent to nearby strangers is permanent, and identity keys are only shared with a phone that scanned your code. Tagline: "Nobody gets to silence you."

## Operating Context

- One-to-one chats are end-to-end encrypted (Signal protocol via libsignal, post-quantum key). Contacts are added by scanning each other's QR codes in person; both phones confirm.
- Nearby messaging runs over Bluetooth and Wi-Fi together behind a single "nearby messaging" switch, keeps running in the background, and relays through other Yap phones (up to 8 hops, 24 hours).
- Notifications are plain ("New message"), never showing sender or content.
- An optional self-hosted internet relay exists; it may be replaced by Tor.

## Capabilities and Constraints

- Android only for now (confirmed). iOS is an open question because of background limits.
- This is a dev build, not ready for real-world use. No independent security audit; little real-phone testing.
- Protected code: the nearby messaging, mesh, crypto, relay and Rust code must not be changed by UI work (see AGENTS.md).
- Never invent nearby devices, distances, delivery confirmations or relay routes; the Network screen shows only verified facts. Sample data appears only in the labelled design preview.
- Cryptographic and group-governance policy must not be invented; group chats are not built yet.
- Friend-labelled nodes in the Network view are possible only for paired contacts, because link IDs rotate every 10-20 minutes.
- Project rule: rounded rectangles for buttons, not pills (chips are the exception in the redesign).
- Some phone brands kill background apps; users may need to disable battery saving for Yap.

## Brand Commitments

- Name: Yap. Voice: plain British English, direct, no jargon.
- Identity colours: ink black, electric lime, cobalt, restrained coral (tokens in docs/design-system.md).
- The wordmark goes through the single `Wordmark` composable; a supplied logo image replaces the typed one.
- QR codes do not use a white background (earlier design decision); a multicoloured QR matching the style is welcome if it still scans.

## Evidence on Hand

- README.md, docs/ARCHITECTURE.md, docs/SECURITY.md, docs/design-system.md, docs/audit/2026-11-25-security-audit.md.
- A five-sheet redesign mockup set held by the owner; the design direction in docs/design-system.md is the approved reference unless the owner says otherwise.
- No real user testimonials, usage data or independent audit exist; do not fabricate them.

## Product Principles

1. Messaging comes first; the network is visible only when it helps people understand whether messages can travel.
2. Honest state over pretty state: show only what was observed, and keep queued, relayed, acknowledged and delivered distinct.
3. No trail: nothing shown or sent should make people trackable or identifiable to strangers.
4. Simple on the surface, strong underneath: one nearby-messaging switch, short product labels, detail one tap away.
5. Accessible by default: scalable text, adequate contrast, 48dp touch targets, reduced-motion respected.

## Accessibility & Inclusion

Text follows the system font size; touch targets are at least 48dp; Android's Remove animations setting and the in-app Reduce motion control are both honoured; do not rely on colour alone to show state.

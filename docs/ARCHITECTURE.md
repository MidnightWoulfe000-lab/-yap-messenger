# Yap architecture and product decisions

This is what Yap is meant to be and how it is put together, for anyone changing it. Yap is at 0.9.x, debug builds for Android only, and has had no independent security audit. Read with [security](SECURITY.md) and the [design system](design-system.md). What is next is in the [development plan](development-plan.md).

## Purpose and principles
- **Yap.** Motto: **Nobody gets to silence you.** Mission: **Communication is a right, not a privilege.**
- Free, open-source (GPL and AGPL), decentralised and offline-first. No central server or internet connection is needed for nearby messaging.
- Android only. I have no plans for an iPhone version; contributors are welcome to make one. No phone number is needed.
- Resist censorship and single points of failure. Never promise absolute anonymity, security or unstoppable connectivity.

## Architecture direction
- **Shared Rust code** holds the cryptography, message handling, routing rules, storage and group rules. The Android app is native Kotlin.
- **Transports:** Bluetooth Low Energy and Wi-Fi nearby; public Nostr relays through Tor over the internet. Transport is separate from what a message means and how it is secured.
- **Store-and-forward mesh:** phones carry sealed messages for each other when there is no direct path. Each message has an ID, a lifetime and a limit on how often it is passed on; copies are deduplicated and storage is bounded.
- A phone that carries a message never needs to read it.
- Messages must survive phones losing and regaining contact without being silently dropped.
- Android limits background radio use. Don't claim continuous background behaviour without testing it on phones.

## Identity and membership
- A pseudonymous cryptographic identity, not a phone number.
- **One device per identity.** There are no second devices. Without a backup, a lost or replaced phone starts a new identity and pairs again. Restoring a [profile backup](proposals/profile-backup-spec-v1.md) moves the identity to the new phone. Backup is built in debug builds, never includes messages, and has no real-phone result yet.
- Group membership is cryptographically authenticated. Seeing a Bluetooth device says nothing about who it is.

## Group governance direction
- No one person changes a group on their own say-so: approvals, objections and votes are part of the model. Each group picks how much protection it wants when it is created.
- Membership decisions, permissions and removals are signed records that every phone checks the same way.
- The rules are in [group mechanics](GROUP_MECHANICS.md). What is marked open there is undecided. Don't invent policy in code; raise it for review first.

## Message model and product behaviour
- Queued, passed on, acknowledged and delivered are different things. A Bluetooth write succeeding is not proof that anyone received a message.
- Keep metadata to a minimum and give people control over what is stored and for how long.

## Old internet relay
The old self-hosted relay server has been removed. Messages over the internet use public Nostr relays through Tor ([stage 1](proposals/internet-v2-stage1.md), [stage 2](proposals/internet-v2-stage2.md)).

## How it is built today
| Part | What it does |
| --- | --- |
| `android/` | The app (Kotlin, Jetpack Compose) and the Bluetooth and Wi-Fi links |
| `core/` | Envelope format, address labels, the group outer layer and attachment encryption |
| `endpoint/` | One-to-one encryption with libsignal, group messaging, carrying for others, backup |
| `groups/` | Group rules |
| `internet/` | Nostr relays, Tor, wake-ups and direct connections |
| `flare/` | Flare, the photo and clip feature (debug builds only) |
| `storage/` | Encrypted storage on the phone (SQLCipher) |
| `native/` | The bridge between Kotlin and Rust |

Changes to protocols, security or group rules need a written design, a review and tests. This document is not a protocol specification.

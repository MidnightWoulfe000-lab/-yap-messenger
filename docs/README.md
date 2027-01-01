# Yap's documents

For a first look, read the [main README](../README.md). "As built" below means the document describes the app today. "Plan" means it describes something not built, or only partly built.

## Start here

| Document | What it is | Status |
| --- | --- | --- |
| [Architecture](ARCHITECTURE.md) | How Yap fits together and what has been decided | As built |
| [Security](SECURITY.md) | Security goals, limits and open questions | As built |
| [Development plan](development-plan.md) | Done, next, later and before 1.0 | Plan |
| [Audit notes](audit/README.md) | Reviews of the code and designs | Record |

## Installing, building and testing

| Document | What it is | Status |
| --- | --- | --- |
| [Debug build: install and limits](debug-release-0.2.md) | Installing the app and what a debug build is | As built |
| [Updating](debug-updates.md) | The in-app update button | As built |
| [Signing](signing.md) | The key that signs builds | As built |
| [Testing on Android](testing-android.md) | Checks on real phones and emulators | As built |
| [0.2 verification](debug-verification-0.2.md) | Test results for the first encrypted build | Record, November 2026 |

## Messaging, encryption and storage

| Document | What it is | Status |
| --- | --- | --- |
| [Messaging implementation](messaging-implementation.md) | Envelope format, code and checks | As built |
| [Endpoint contract](android-endpoint-v1.md) | The boundary between the app and the encryption engine | As built, first release |
| [Protocol proposal](protocol-proposal.md) | The first design for encrypted mesh and internet messaging | Early plan, partly built |
| [Response to its audit](protocol-audit-response.md) | How 13 findings on that design were answered | Record |
| [Encrypted pairing](proposals/encrypted-pairing.md) | How two phones become friends | As built |
| [Tap to pair](nfc-tap-to-pair.md) | Pairing by NFC | As built |
| [Local storage](proposals/local-storage-v1.md) | Messages, keys and groups on the phone | As built, one part not built |
| [Storage schema](proposals/storage-schema-v1.md) | Tables and the app's requests to the engine | Draft |
| [Attachments](proposals/attachments-v1.md) | Photos, voice notes and files | Small ones built, big ones planned |
| [Message extras](proposals/message-extras-v1.md) | Replies, reactions, forwarding, edits and more | First phase built, rest planned |

## Nearby messaging

| Document | What it is | Status |
| --- | --- | --- |
| [Local mesh v2](proposals/local-mesh-v2.md) | Bluetooth, shared Wi-Fi and changing link IDs | As built |
| [Wi-Fi without a router](proposals/local-mesh-v3-proximity-wifi.md) | Wi-Fi Aware and Wi-Fi Direct | As built |
| [Mesh v3.1](proposals/local-mesh-v3.1-group-envelopes.md) | Group messages over the mesh, routes and friend names | Partly built |
| [Rotating address labels](proposals/rotating-address-labels.md) | Addresses that change every hour | As built |
| [Mesh v4](proposals/local-mesh-v4-topology.md) | Link layout for large crowds | Shelved plan |
| [Routes and friend names](proposals/mesh-v3.1-route-and-friend-labels.md) | Showing how a message travelled and naming friends | Partly built |
| [Showing the route](proposals/message-route-display.md) | An earlier note, replaced by the one above | Replaced |

## Internet

| Document | What it is | Status |
| --- | --- | --- |
| [Internet v2](proposals/internet-v2.md) | The overall design | Partly built |
| [Stage 1](proposals/internet-v2-stage1.md) | Relays through Tor | As built |
| [Stage 2](proposals/internet-v2-stage2.md) | Wake-ups, routes and direct through Tor | As built |
| [Blossom](proposals/blossom-v1.md) | Bigger encrypted files through public file servers | Plan, nothing built |

## Groups

| Document | What it is | Status |
| --- | --- | --- |
| [Group mechanics](GROUP_MECHANICS.md) | The rules of a group, with open questions | Partly built |
| [Group encryption](proposals/group-encryption-v1.md) | How group messages are encrypted | Built, with later parts planned |

## Backup

| Document | What it is | Status |
| --- | --- | --- |
| [Backup plan](proposals/profile-backup-v1.md) | What can be backed up and the choices offered | Partly built |
| [Backup specification](proposals/profile-backup-spec-v1.md) | Exact formats and rules | Off, Easy and Strict built |

## Flare

| Document | What it is | Status |
| --- | --- | --- |
| [Flare plan](proposals/flare-v1.md) | Photos and short clips for people nearby and friends | Built in debug builds |
| [Flare engine specification](proposals/flare-engine-spec-v1.md) | Exact rules for the Flare engine | Built in debug builds, not reviewed |
| [Codec notes](proposals/flare-codec-notes.md) | Research on picture and video formats | Research |

## Design

| Document | What it is | Status |
| --- | --- | --- |
| [Design system](design-system.md) | Colours, shapes, type and interface rules | As built |

[licences/](licences/) holds the licences of borrowed material.

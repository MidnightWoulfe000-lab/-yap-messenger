# What has been reviewed in Yap

This page says what has been checked in Yap's design and code, what was found, what changed and what is still open. It is for anyone curious about how far to trust Yap, and for a future auditor who wants to know where to look.

**Every review here was done with AI tools. Nothing has been independently audited, and no cryptographer has looked at Yap.** Yap is at 0.9.x, as debug builds for Android only. Version 1.0 waits for an independent security audit.

## How the reviews worked

For each large feature I wrote a specification first, then asked an AI tool to find fault with it against the existing code. I answered each finding, changed the text and asked again. Later rounds mostly checked the earlier fixes. Where a build followed, some gaps showed up only then and sent the specification round again.

This has real limits:

- A verdict such as "ready to build" means the reviewer found the text consistent enough to start. It says nothing about whether the code is correct.
- Most rounds read documents and source code. They did not run tests or use real phones.
- The same kind of tool wrote and reviewed much of the work, so they may share blind spots.

The raw notes from every round are kept as written in the [archive](archive/README.md). They are long and often out of date.

## Where to look

| Topic | Current specification | Code |
| --- | --- | --- |
| Security model | [Architecture](../ARCHITECTURE.md), [Security](../SECURITY.md), [endpoint contract](../android-endpoint-v1.md) | `endpoint/`, `core/`, `native/` |
| Group encryption | [group-encryption-v1](../proposals/group-encryption-v1.md) | `groups/`, `endpoint/src/engine/`, `endpoint/src/pieces.rs` |
| Nearby messaging | [local mesh v2](../proposals/local-mesh-v2.md), [v3](../proposals/local-mesh-v3-proximity-wifi.md), [v3.1](../proposals/local-mesh-v3.1-group-envelopes.md) | `Mesh*.kt` in the Android app, `endpoint/src/mesh.rs`, `endpoint/src/carrying.rs` |
| Pairing, labels, storage, attachments | [pairing](../proposals/encrypted-pairing.md), [rotating labels](../proposals/rotating-address-labels.md), [storage](../proposals/local-storage-v1.md), [attachments](../proposals/attachments-v1.md) | `endpoint/src/vault.rs`, `endpoint/src/labels.rs`, `endpoint/src/attachments.rs` |
| Profile backup | [specification](../proposals/profile-backup-spec-v1.md), [plan](../proposals/profile-backup-v1.md) | `endpoint/src/backup/`, `endpoint/src/engine/returns.rs`, `Backup*.kt`, `YapBackupAgent.kt` |
| Flare | [engine specification](../proposals/flare-engine-spec-v1.md), [plan](../proposals/flare-v1.md) | `flare/`, `endpoint/src/engine/flare/`, `Flare*.kt` |

Where a specification and the code differ, the specification says so at the top or in its "As built" section where I know about it. Check the code.

## November security audit

A [manual reading of the code](2026-11-25-security-audit.md) on 25 November 2026, looking for ways a nearby stranger, a paired contact or someone with the phone could read, track, forge or break things. It did not fuzz anything (throw random input at it) and did not review libsignal, the Signal protocol library Yap uses.

Since then the storage and addressing have been rebuilt. Here is where the findings stand in the code today.

| Finding | Now |
| --- | --- |
| A stable ID could be read over Bluetooth | Fixed. Links use random IDs that change every 10 to 20 minutes. |
| Envelope headers carried a permanent address and sender hint | Fixed for messages between friends and in groups, which use labels that change every hour. Setting up a new contact still uses the older form, on the pairing link or inside a group piece. |
| Nearby phones are not authenticated when they first say hello | **Open.** What they can learn is smaller now that IDs rotate. |
| A clock that jumps forward and is then corrected locks the identity | **Open.** A two-day confirmation step is specified but not built. |
| No protection against restoring an older copy of the stored state (rollback) | **Open.** Storage is now an encrypted SQLCipher database, but nothing counts versions. A rollback can reuse message keys. |
| A paired contact can fill the message store and block sending and receiving | **Open.** The limit of 512 messages remains. |
| The identity private key passed between Rust and Kotlin | Fixed. The engine state stays in Rust. The database key does still cross, as text. |
| Expensive work before a message could be rejected | Reduced. A message must now match a contact's current label before it is decrypted. |
| Every operation rewrites the whole state | **Open.** The state is still stored and rewritten as one block. |
| Pasting a pairing code skipped any outside check | Fixed by removing the paste box. Friends are added in person, or from a shared group. |
| Insecure Bluetooth channels, with connection slots open to strangers | **Open.** The channels are unpaired by design; encryption happens above them. |
| Weak handling of bad input at the Rust boundary | Fixed. |
| Message times are whatever the sender says | **Partly open.** Dates more than five minutes ahead are refused; past dates are accepted and affect sorting. |
| One storage key for the life of the install | **Open.** |

The same audit noted that the build workflows use action versions that can be moved, that no tool checks dependencies for known flaws, and that the message parsers are not fuzzed. I know of no change to any of these.

## Group encryption

**What the reviews looked for:** whether a newcomer, a removed member, a single rogue member or a phone merely carrying group messages could take over a group, read what they should not, or follow its members about.

**Important problems and what changed:**

- A newcomer was given a summary of the group's history that they had no way to check. They now get the full signed log of governance events.
- A member could shrink the list of people counted in a vote and remove the top admin alone. This was confirmed in the code already written. A vote now counts at least half of all active members, a removal needs at least two votes, and later rounds closed a variant with three members.
- The Signal group format shows fixed identifiers and a message counter, which would let a carrying phone follow a group. Group pieces are now wrapped in a second layer of encryption. The test vectors for that layer were recomputed with a separate implementation.
- Phones could not receive some day-old traffic because they only tried two hourly labels. They now accept labels from 25 hours back to 1 hour ahead.
- A phone that fell behind could never catch up. Later rounds added recovery, careful handling of re-sent messages, limits on how much work one member can cause, and exact byte layouts.

**Open or unproven:**

- Groups are built and in the debug app, but the built code has had far less review than the design.
- **Group scramble** (wiping the group from a removed member's phone) can be switched on by vote and is described in the app, but the command that would do the wiping is not built.
- Forwarding, the evidence needed for removals by an admin or of the top admin, and parts of catch-up (piece acknowledgements and some key recovery) are not built.
- By design, a removed member keeps whatever they had already read, and can still read the messages that justify their removal. A copied phone can read along until keys are replaced. Timing, sizes and other traffic details are visible.
- The wider rules for governing groups still have open questions in [group mechanics](../GROUP_MECHANICS.md).

## Nearby messaging and the v3.1 update

This was the longest review: a first design, then 24 rounds on the "v3.1" update that added new pairing, encrypted storage, group messages over the mesh (phones passing messages to each other without the internet) and small attachments.

**What the reviews looked for:** whether strangers' phones could track people, flood the mesh, use up another phone's battery, storage or allowances, learn who knows whom, or cause messages to be lost through crashes and full storage.

**Important problems and what changed:**

- The message type was not protected, so a relaying phone could change how a message was treated. The class is now inside the authenticated header.
- Phones holding a single copy still spread it without limit. Messages now have a copy budget (96 one-to-one, 255 for groups), and phones offer a message and wait to be asked before sending it.
- One-to-one messages exposed Signal fields that stay linkable from message to message. They now have the same outer wrapper as group pieces.
- A stranger relaying radio traffic could make a distant friend appear close. The design now only ever says a friend is "recognised", never that they are near.
- Delivery of the last copy, the receipts for it, and the record of who was offered what all leaked or lost information in early drafts and were redesigned.
- Pairing was rebuilt with Noise (a standard pattern for setting up encrypted channels), covering crossed friend requests, lost replies and restarts at each step.
- Storage moved to SQLCipher, an encrypted database, with fixed limits per sender so one stranger cannot use up everyone's allowance.
- Whether a phone acknowledged a message could reveal whether it knew the sender. Taking custody of a message no longer depends on being able to decrypt it.
- Large attachments were postponed. Only small ones, up to 262,144 bytes encrypted, travel over the mesh.

Several storage and pairing questions were tried out as code before building. See [experiments](../../experiments/), including a [simulation of copy limits](../../experiments/copy-count-sim/README.md).

The 24th round was the last. Its one remaining blocker, about resuming a half-finished group join, was answered in the text, and no later round confirmed the answer. Reviewers also disagreed on whether the group part was ready to build.

**Open or unproven:**

- Friend recognition (showing that a friend's phone is nearby), the direct channel for larger files and the clock-jump confirmation are specified but not built.
- Nothing in these reviews shows messages hopping across several real phones, or measures battery or range. Tests on an emulator cannot show either.
- Strangers' phones learn which envelopes a phone has already seen. Sizes and timing are visible.
- In some cases, re-offering the last copy of a group message can suggest who is in the group.
- A stranger can use up allowances with fake set-ups, and a full share of storage refuses new work.
- A forward clock jump confirmed by mistake cannot be undone, and rollback is not detected.

## Profile backup

A backup lets a lost phone's replacement get back its friends and groups, not its messages. There are three levels: Off, Easy (Android's own encrypted backup) and Strict (a file locked with a recovery code).

**What the reviews looked for:** whether a backup could be read or misused, whether two phones could end up acting as one person, and whether a restored phone could really get back into its groups.

**Important problems and what changed:**

- Later automatic backups had no key to use. A derived key is now kept under Android's Keystore, and the recovery code itself is not stored.
- The assumption about what Android's backup would encrypt was wrong for Easy mode. Easy now hands a file to Yap's own backup agent, which only accepts the encrypted route, and holds a restore aside until the user accepts it.
- A six-digit code for moving between phones could be guessed by trying them all. It was replaced by a second QR scan and checks tied to that connection.
- A lost reply could leave the old and new phones both active, or neither. The old one now stays active until it hears otherwise.
- A restored phone could be unreachable: members answered to an address it no longer knew, or it refused the group history it needed. Members now keep the old address until every current member has shown they have the new one, and the returning phone accepts the history while it is rejoining.

The sixth revision was judged ready to build, and Off, Easy, Strict and group returns are built.

**Open or unproven:**

- **No real-phone result.** The [build note](2026-12-16-backup-android-b3.md) records what Android's documentation says and what an emulator showed: the Strict round trip was inconclusive on Android 9, and phone-to-phone transfer could not be tested.
- Backing up to a place you choose, and moving directly from an old phone, are not built.
- If the people a restored phone tries all hold addresses the backup does not have, rejoining fails and needs an in-person add.
- The cryptography has not been reviewed by a cryptographer.

## Flare

Flare shares photos and short clips with people nearby, or with chosen friends.

**What the reviews looked for:** whether the specification could be built into the existing app without harming messaging, leaking friends-only posts or leaving files behind. **These reviews explicitly did not assess any cryptography.**

**Important problems and what changed:**

- The first version's forwarding rule contradicted the intended behaviour, and friends-only posts could have leaked onto the nearby mesh. They now have their own route.
- Flare work could have delayed messages, and incoming data was queued before being checked, even with Flare off.
- Media was checked only after a phone might already have passed it on.
- Expiry had no storage design, and crashes partway through saving or deleting could strand files. Most of the twelve versions were about this.
- The simulation did not support the promise that honest posts would be unaffected by someone flooding, and the claim was narrowed.
- A gap in who owns an attachment's pieces was found in the existing store and fixed in code, along with deletions that got stuck and are now retried.

The twelfth version was judged ready to build, with one wording note about what start-up guarantees.

**Open or unproven:**

- Debug builds only. Nearby flares have been tried on emulators, not real phones.
- The signing, throwaway keys and naming are proposals that have had **no cryptographic review**.
- Anonymity is not guaranteed. Someone close by with a radio can tell where a signal comes from.
- Copies already passed on stay on other phones until they expire.
- The numbers for spreading and budgets come from a [simulation](../../experiments/flare-spread-sim/README.md), not from an event.

## Other notes

- [UI design review](2026-11-28-ui-design-review.md) and [UI audit](2026-12-05-ui-audit.md): layout, accessibility and motion, with what has since been fixed.
- [Backup on Android](2026-12-16-backup-android-b3.md): platform facts and emulator results.

## If you are auditing Yap

I would start here:

1. The cryptography that Yap adds around libsignal: the outer wrappers, labels, pairing, recognition design, backup sealing and Flare signing.
2. Rollback and clock handling.
3. What a nearby stranger can observe and use up.
4. The difference between each specification and the code, especially for groups.
5. The boundary between Kotlin and Rust, and fuzzing of every parser that reads data from outside.

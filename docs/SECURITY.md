# Yap security: decisions, requirements and open questions

This is the security direction for Yap: its goals, the threats it has to face, the properties any change must keep, and what is still open. It is not a protocol specification and not an audit.

**Where it stands:** experimental debug builds. Encrypted one-to-one and group chats, pairing in person and encrypted storage are built and have automated tests. The designs and code have been reviewed with AI tools, not independently audited. See the [known issues](#known-issues).

## Security goals
- End-to-end encrypted conversations and groups, with relays unable to decrypt payloads.
- Authenticated pseudonymous identities, signed group membership and signed governance events.
- No mandatory central authority, server, SIM or phone-number account.
- One device per identity. A lost device is cut off by its contacts removing it and by group revocation of the member. The person restores a [profile backup](proposals/profile-backup-spec-v1.md), which moves the identity to the new phone, or starts again with a new identity.
- Store-and-forward resilience to outages and partitions, with bounded resource use.
- Minimise exposure of message content and metadata. Offline mesh cannot guarantee anonymity or conceal radio proximity.

Backup and restore (Off, Easy or Strict) is built in debug builds. Messages are never in a backup, and there is no real-phone result yet. Some warnings exist in the engine but have no screen, such as a friend rejecting a new phone notice ("This wasn't them").

## Threats to address
- Malicious nearby peers, impersonation, replay, forged messages, compromised relay nodes, malicious group members, stolen or compromised devices, spam and resource exhaustion.
- Network partition, delayed messages, conflicting group governance updates and hostile attempts to manipulate approvals or votes.
- Traffic analysis, Bluetooth device tracking and platform-level permissions/logging.
- Compromised operating systems and physical access cannot be solved solely by app-layer encryption.

## Required protocol properties
1. **Identity:** cryptographically generated keys; explicit verification UX; one device per identity; signed revocation of members.
2. **Encryption:** use established, reviewed primitives and protocols; authenticated encryption, fresh nonces, replay protection, key separation, forward secrecy where feasible, and a documented recovery/rotation story. No homemade crypto.
3. **Groups:** authenticated membership changes, encrypted group state, independently verifiable approvals, objection windows and votes. Define who can vote, quorum, thresholds, timeouts, ordering and partition resolution before writing code.
4. **Routing:** opaque encrypted envelopes; message IDs and bounded TTL; deduplication; rate limits; safe queue expiry; no trusted-relay assumption.
5. **Persistence:** protect keys at rest using platform facilities; define backup and deletion semantics (see [local storage](proposals/local-storage-v1.md)). Avoid logging secrets and plaintext.
6. **UX:** distinguish discovered, connected, identity-verified, queued, relayed, transport-acknowledged, delivered and read. Never infer delivery or identity from BLE success.
7. **Testing:** protocol test vectors, malformed packet handling, replay and tampering tests, lost-device/revocation tests, partition/rejoin tests, and independent review.

## What is specified
- Encryption uses [libsignal](https://github.com/signalapp/libsignal). See [encrypted pairing](proposals/encrypted-pairing.md), [group encryption](proposals/group-encryption-v1.md) and the [endpoint contract](android-endpoint-v1.md).
- Messages live at most 24 hours in transit and are passed on at most 8 times.
- The internet path is public Nostr relays through Tor ([stage 1](proposals/internet-v2-stage1.md), [stage 2](proposals/internet-v2-stage2.md)).
- Backup is specified in [profile backup](proposals/profile-backup-spec-v1.md).

## Open questions
- How a lost device is revoked while peers are offline.
- The group rules marked open in [group mechanics](GROUP_MECHANICS.md), including how competing histories are handled after a partition.
- Abuse protection and the trade-offs in what metadata is exposed.
- A threat model and the security guarantees for each release stage.

## Release guardrails
- Never advertise anonymity, an independent audit or safety for sensitive
  communication from these development tests.
- Do not implement cryptographic or governance features from assumptions. Write a design proposal, review its threat model, then implement and test.
- Do not break known-good Bluetooth messaging as a side effect of UI work.
- Do not claim an external security audit has happened unless it has.

## Known issues
The [security audit notes](audit/2026-11-25-security-audit.md) list the problems found in a manual code review that was not independent, and what has happened to each. Emulator tests do not show that the radios work between real phones, or that the app is ready for production.

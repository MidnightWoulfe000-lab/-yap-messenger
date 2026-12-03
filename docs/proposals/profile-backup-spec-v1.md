# Specification: profile backup, restore and moving to a new phone (version 1)

**Status: draft specification for owner decisions and outside review. Not implemented. No
security audit.** Written on 3 December 2026 by Claude, an AI model, for the planner session (not
an independent reviewer). Per `AGENTS.md` and [SECURITY.md](../SECURITY.md),
nothing here may be built until the open questions in section 16 are answered and the text
has been reviewed. No code, byte format or group rule in this document is fixed until then.

**Audience:** the project owner, who decides section 16, and reviewers and coding agents,
who check the design.

**Reads with:** the plan, [profile-backup-v1.md](profile-backup-v1.md) (the owner's
decisions of 3 December 2026), [SECURITY.md](../SECURITY.md),
[ARCHITECTURE.md](../ARCHITECTURE.md), [GROUP_MECHANICS.md](../GROUP_MECHANICS.md), the
[endpoint contract](../android-endpoint-v1.md), the
[security audit](../audit/2026-11-25-security-audit.md) (finding 4, snapshot rollback),
[group encryption](group-encryption-v1.md), [encrypted pairing](encrypted-pairing.md) and
[rotating address labels](rotating-address-labels.md).

## How to read the labels

- **Decided:** the owner decided it (plan, 3 December 2026).
- **Planner's reading:** the planner's interpretation of an owner "yes". It needs the
  owner's confirmation.
- **Proposed:** this specification's choice. It follows from the decisions and the existing
  documents, but nobody has agreed it.
- **Open:** a judgement call. It is listed in section 16 and is **not** decided here.

## 1. The short version

- A backup is one small file made on the phone and sealed before it leaves. It holds the
  person's **long-term identity key**, profile, friends (with their names and verified
  marks), a short **rejoin record** for each group, and small chat settings. It never holds
  messages, ratchet state, session state or sender keys.
- **Easy** hands the file to Android's own client-side-encrypted backup, which is locked by
  the old phone's screen lock. **Strict** and **a place you choose** seal the file with a
  Yap-made **recovery code** (64 characters) using HKDF-SHA256 and XChaCha20-Poly1305, both
  already used in this project.
- On a new phone, Yap restores into an **empty** store, makes **all-new** keys, sessions and
  sender keys, and then tells each friend and each group that the person is now on a new
  phone. Each notice is signed by the restored identity key, carries a **device epoch**
  that only ever goes up, and carries a fresh pre-key bundle. Friends and members start new
  sessions from that bundle. Every chat starts fresh. Nothing is replayed.
- The old phone stops working **as far as honest software goes**. Friends and groups stop
  sending to it, and it locks itself when it hears of the new epoch. A hostile old phone
  that still holds the identity key cannot be stopped (section 11). The person who loses a
  phone to an attacker should leave their groups and start a new identity, as before.
- **Phone to phone** moves the same contents over a direct local connection, with a Noise
  handshake keyed by a one-time key in the new phone's QR code and a six-digit code both
  people compare. It does not touch the protected mesh code.

## 2. Rules that hold everywhere

These restate the plan's rules, with the changes this specification needs.

1. **Sealed on the phone before it leaves** (Decided). Easy relies on the platform for the
   sealing, and section 5.1 says exactly what Yap adds. A readable copy never rests on the
   phone between backups (section 6.2).
2. **No ratchet, session or sender-key state, ever** (Decided). The body in section 3 is
   built from a short list of fields. Anything not on the list is not written, and the
   reader refuses any field it does not know. One exception is a **proposed** one, the
   **pair secret** of each friend (section 3.2), which is addressing material and not a
   message key. It is **Open question Q1** and the plan's wording ("no ratchet or session
   state") can be read to forbid it, so it is flagged here and not assumed.
3. **No message key may ever repeat** (Decided, and section 9.5 states how this is met).
4. **The engine's own store stays out of the system backup** (Decided). `endpoint-v1.bin`,
   the SQLCipher database and the relay database stay in `noBackupFilesDir`. The backup file
   is built separately, from a read-only copy of the state.
5. **Honest wording** (Decided). The app says what Yap did ("Handed to Android at 14:02"),
   never "your backup is safe", and never "deleted everywhere".
6. **One device per identity** (owner, 27 November 2026) **is kept.** A restore *moves* the
   identity, it does not add a device. The old phone is cut off (section 11). The lines in
   SECURITY.md and ARCHITECTURE.md that say a lost phone "starts a new identity" and that
   identities "are not recoverable" would be wrong once this is built. They are listed in
   section 15 and are **not edited** by this document.
7. **Cryptography that already exists is reused, and nothing is improvised.** Section 5.4
   lists exactly what is new.

## 3. What a backup contains, and its exact bytes

### 3.1 Contents (version 1)

| Part | What is written | What is not |
| --- | --- | --- |
| Identity | The libsignal identity key pair: 33-byte public key and 32-byte private key. | Registration ID, signed pre-keys, Kyber pre-keys, one-time pre-keys, every session record. They are made again on restore. |
| Profile | Display name (at most 64 bytes of UTF-8) and profile photo (at most 262,144 bytes). | Attachments. |
| Privacy | The "Hide my real name in groups" switch. | |
| Friends | For each friend that is a real contact (not a hidden group-join record): their identity key, the name this person gave them, whether this person verified them, when paired, and (Q1) the pair secret with its week. | The libsignal session, hints, outgoing ciphertext, receipts, accepted-message records, history, attachments. |
| Groups | For each group the person is an active member of **and that has not opted out**: a **rejoin record** (section 3.3): group ID, the current name and description, this person's own name in the group, up to 16 known log heads and up to 8 **rendezvous members**. | The governance log, sender keys, inbox keys, label keys, group photos, "waiting to be let in" entries, temporary groups. |
| Small settings | Pins (at most 3), archived chats, mutes (with end time), chat tabs. They name chats by contact ID or group ID. | Drafts, unread marks (they hold message text or state), anything about messages. |
| Epoch | The identity's **device epoch** at the time of the backup (section 8). | |

Not included, and the screens say so: messages, attachments, voice notes, drafts, relay
settings and credentials (a credential is a secret for a service the person chose, and
a new route is made on restore), app-lock settings, and anything from the mesh or relay stores.

**Why a rejoin record and not the group log** (Proposed). The full log would list every
member of every group in the backup. The plan's own reason for sealing a backup is that a
readable group list could expose everyone in a protest group. A rejoin record names at
most 8 members. It also stays small: about 16 KB for a group, against up to several
megabytes for a large group's log. The cost is that a restored phone cannot check the group's
state until members answer (section 10). The alternative (the whole log) is **Open question
Q9**.

### 3.2 The body: `YBK1`

All integers are big-endian. Strings are UTF-8 and are checked. There are no optional
fields: every field is always present, and counts say how many records follow. The reader
refuses (writes nothing, changes nothing) on any rule in section 3.4.

| Field | Bytes | Rule |
| --- | --- | --- |
| tag `YBK1` | 4 | exact |
| format version | 1 | `1`. Any other value is refused ("update Yap"). |
| flags | 1 | `0` (friend records carry pair secrets) or `1` (they do not, section 3.2.1). Any other value is refused. |
| created (ms since Unix epoch) | 8 | at most the reader's time plus 2 days (otherwise "Check your clock") |
| backup counter | 8 | rises by one at every backup written; used only to choose the newest file |
| device epoch | 8 | section 8 |
| backup ID | 16 | random per backup |
| identity public key | 33 | a valid libsignal identity key |
| identity private key | 32 | must produce the public key above |
| name length | 1 | 0 to 64 |
| name | n | valid UTF-8, no control characters |
| photo length | 4 | 0 to 262,144 |
| photo | n | stored as the phone holds it; checked as an image only when shown |
| hide names | 1 | `0` or `1` |
| friend count | 2 | 0 to 64 |
| friend records | | section 3.2.1 |
| group count | 2 | 0 to 64 (Proposed; the code has no group cap today, see Q9) |
| group records | | section 3.3 |
| pin count | 1 | 0 to 3, then that many chat references |
| archive count | 2 | 0 to 1,024, then that many chat references |
| mute count | 2 | 0 to 1,024; each is a chat reference then the end time (8, `0xFFFFFFFFFFFFFFFF` is "always") |
| tab count | 1 | 0 to 16; each is name length (1, 1 to 32), name, chat count (2, 0 to 1,024), then chat references |
| padding length | 2 | 0 to 4,095 |
| padding | n | all zero bytes; the total body length must be a multiple of 4,096 |

A **chat reference** is one byte (`1` friend, `2` group) then the 32-byte contact ID or the
16-byte group ID. A reference to a friend or group that is not in the body is **dropped and
counted, not an error**: it carries no authority.

#### 3.2.1 A friend record

| Field | Bytes | Rule |
| --- | --- | --- |
| identity key | 33 | valid; not equal to this person's own; unique in the body |
| name length, name | 1, n | 1 to 64 bytes |
| verified | 1 | `0` or `1` |
| paired at (ms) | 8 | |
| pair secret | 32 | only when the body's `flags` is `0` (Q1 yes) |
| pair secret week | 8 | week number the secret belongs to; only when `flags` is `0` |

If Q1 is **no**, a friend record is shortened to identity, name, verified and paired-at, and
the body's `flags` byte is `1` ("no pair secrets"). Version 1 therefore has two exact
layouts, chosen by the one flag, and never a mix.

### 3.3 A group rejoin record

| Field | Bytes | Rule |
| --- | --- | --- |
| group ID | 16 | unique in the body |
| name length, name | 1, n | 1 to 64 bytes (the current name, shown until members answer) |
| description length, description | 2, n | 0 to 500 bytes |
| own name length, own name | 1, n | 0 to 64 bytes; the name this person uses in this group (section 2c of GROUP_MECHANICS) |
| head count | 1 | 1 to 16 |
| heads | 32 each | hashes of governance events the person held; they become the parents of the return event (section 10) |
| rendezvous count | 1 | 1 to 8 |
| rendezvous records | | each: member key (33), **catch-up bundle** (`YGK1` signed bundle, purpose 1, exactly 1,784 bytes), **fallback inbox key** (32) |

All three come from the group log held at backup time. The writer takes up to 8 active
members, preferring those it heard from most recently. The reader accepts any 1 to 8, checks
each bundle's signatures and that the bundle's identity key equals the member key, and
refuses duplicates.

### 3.4 Strict parsing (every reader, every route)

A reader works on a complete byte string in memory and never partly applies it. It refuses
the whole body on any of:

- a length that is too short or too long for what the fields say, including a count that
  would need more bytes than remain;
- a tag, version or flag that is not exactly the one defined, or an unknown record kind;
- a string that is not valid UTF-8, has a control character, or is longer than its limit;
- an identity, bundle or signature that does not verify, or a private key that does not
  produce its public key;
- duplicate friend identities or group IDs, a friend equal to the person's own identity,
  or a friend or group count above its limit;
- padding that is not all zero bytes, a padding length above 4,095, or a total length that
  is not a multiple of 4,096;
- **any bytes after the padding**.

It also refuses a body larger than **2 MiB** (2,097,152 bytes) before parsing. The writer
refuses to write one ("Backup too large"), and never silently drops a group to fit. Parsing
makes no network call and writes nothing. A parse that succeeds is returned as a validated
structure, which section 7 then applies in one transaction.

### 3.5 The sealed container: `YBS1`

Used by **Strict** and **a place you choose**. Easy hands the plain body to Android.

| Field | Bytes | Rule |
| --- | --- | --- |
| tag `YBS1` | 4 | exact |
| format version | 1 | `1` |
| KDF identifier | 1 | `1` = HKDF-SHA256 from a recovery code (section 5.2). Any other value is refused. |
| cipher identifier | 1 | `1` = XChaCha20-Poly1305. Any other value is refused. |
| reserved | 1 | `0` |
| salt | 16 | random per container |
| nonce | 24 | random per container |
| body length | 4 | 4,096 to 2,097,152 and a multiple of 4,096 |
| ciphertext | body length | |
| tag | 16 | Poly1305 tag |

The header is the first 52 bytes. It is the **associated data** and it is also bound into
the key (section 5.3). The container is exactly `52 + body length + 16` bytes; any other
length is refused, as is any byte after the tag. The reader opens the container before it
parses the body, so a body is never looked at unless the tag has verified.

## 4. Long-term identity

**Proposed: restore the identity key pair itself.** Do not create a new device key signed by
the restored identity.

Why:

1. **The identity key is the member key.** In every group, a member is identified and every
   governance event is signed by the libsignal identity key (GROUP_MECHANICS section 14).
   A contact's ID is the hash of it. A new key would be a new member and a new contact
   everywhere, which is "start again with a new identity", the thing a backup exists to
   avoid.
2. **There is no device layer to hang a new key on.** One device per identity (owner,
   27 November 2026) removed device records and `AddDevice`. A signed device key would
   bring that layer back, and with it its rules, revocation and group events.
3. **Libsignal ties the identity key to key agreement as well as signing** (PQXDH uses it
   as the identity input). A separate "device key" would not replace it in sessions.

The cost, stated: **the backup contains the one key that cannot be replaced without
leaving every group and every friendship.** Anyone who holds a readable backup holds the
person's identity. The rest of this document is built around that:

- the backup is always sealed on the phone (section 5), and the only copy that rests unsealed
  is never stored (section 6.2);
- a restore **moves** the identity: a signed, ever-increasing **device epoch** (section 8)
  lets friends and groups prefer the newest phone and refuse older ones;
- the threat model (section 13) says plainly that a stolen backup plus its unlock factor is
  a full takeover, and that the person's recourse is to leave and start a new identity.

Nothing else about the identity moves. The registration ID is new. The signed pre-keys,
Kyber pre-keys and one-time pre-keys are new, with new IDs that are never reused
(encrypted pairing, "Regeneration never reuses a one-time prekey").

## 5. Encryption

### 5.1 Easy: what Yap adds to Android's encrypted backup

Android 9 and later can encrypt an app's backup with a key that depends on the phone's
screen lock, which Google cannot read (client-side encryption). From Android 12, an app can
mark a file as "include in a cloud backup **only if** client-side encryption is on"
(`requireFlags="clientSideEncryption"` in `data_extraction_rules.xml`; the exact attribute and
its behaviour are to be checked against Android's documentation at build time, and the
check is a build task in section 17).

Yap adds **no key and no cipher** on top of this. Adding a cipher whose key lives on the
phone (an Android Keystore key, say) would make the backup unopenable on a new phone, and a
key derived from the screen lock is not readable by an app. What Yap adds is these rules:

1. **Easy is offered only on Android 12 and later**, where the file can be tied to
   client-side encryption (`minSdk` is 26; Android 9 to 11 phones are offered Strict or a
   place of their choosing only). On those older versions the file is **excluded** in
   `backup_rules.xml`, so a phone that cannot require client-side encryption cannot send it
   in the clear.
2. The Easy file is included only through that flag. If client-side encryption is off, **Android
   leaves the file out**, and Yap cannot tell. The Easy screen says so: "Android decides
   when and whether to back up" and shows the last time **Yap handed the file to Android**,
   never "backed up".
3. The file name is fixed (`yap-profile-backup-v1.ybk`) and says nothing about the person.
   The body is padded to a multiple of 4 KiB (section 3.2), so its size leaks little.
4. The body is never left on the phone's storage (section 6.2).
5. A restored file is deleted after use (section 7).

What Easy does **not** give, and the Easy screen says: protection stronger than the screen
lock. A short PIN is weak (section 13). Yap cannot check how Google protects the key.

### 5.2 The recovery code (Strict and a place you choose)

**Decided:** 64 characters in groups of four; Yap never stores it; the person may save it as
a file or write it down.

**Proposed format:**

- Alphabet: Crockford base32, `0123456789ABCDEFGHJKMNPQRSTVWXYZ` (32 symbols, no I, L, O or U).
- 60 random symbols from the phone's secure random source (300 bits), then a **4-symbol check
  group**, shown as 16 groups of four separated by hyphens.
- Check group: the first 20 bits of
  `SHA-256("Yap recovery code check v1" || 0x00 || the 60 symbols)`, written as 4 symbols.
  It exists only so the screen can say "check group 7" for a typing mistake before doing
  any work. It is not a secret, and it adds nothing to security. A reviewer who thinks it
  is not worth the extra rule can have it removed (Q10).
- Typed codes are normalised: upper case, hyphens and spaces removed, `O` read as `0`, `I`
  and `L` as `1`. A code must be exactly 64 symbols after that.
- The code is shown **once**, when Strict or a place is turned on. The screen asks the person
  to re-enter two groups chosen at random before it finishes, to show it has been saved. It
  is not kept: not in the engine snapshot, not in `ChatPrefs`, not in logs.
- A person who loses the code loses the backup. Turning the setting on again makes a new
  code and a new container; the old container cannot be opened with it.

### 5.3 Deriving the key, and sealing

```
key = HKDF-SHA256(ikm  = the 60 random symbols as ASCII bytes,
                  salt = the container's 16-byte salt,
                  info = "Yap backup key v1" || 0x00 || the 52-byte container header)  -> 32 bytes
ciphertext || tag = XChaCha20-Poly1305(key, nonce, plaintext = padded body,
                                        aad = the 52-byte container header)
```

- **Why HKDF and not Argon2id** (the plan's hint, justified): a password-hashing function
  exists to slow down guesses at a **low-entropy** secret. This code is 300 bits of uniform
  randomness chosen by the phone, so guessing it is out of reach whatever the cost of one
  guess. A memory-hard function would add cost on a small phone and a second thing to
  review, for no gain. HKDF-SHA256 is already used across the project (pair secrets, outer
  layer, pairing PSK), through the maintained RustCrypto `hkdf` crate. **If Yap ever lets a
  person choose a typed passphrase, Argon2id (or similar) becomes mandatory first.** Version 1
  does not allow that. A reviewer who wants a stretching step regardless is invited to say so (Q10).
- **Why XChaCha20-Poly1305:** the project already uses it, from the RustCrypto
  `chacha20poly1305` crate, for the outer layer (group encryption section 3.4), with 24-byte
  random nonces. A fresh random salt **and** nonce per container means no (key, nonce) pair
  repeats even if the same code seals many containers over years.
- **The header is authenticated twice**: as AAD, and inside the key derivation. Changing the
  KDF or cipher identifier, the salt, the nonce or the length makes the tag fail.
- **Failure is one answer.** A wrong code, a damaged file and a tampered file all give "That
  code does not open this backup." The reader never says which, writes nothing, and keeps no
  count: the file is offline, so a counter protects nothing, and 300 bits does.

### 5.4 What is new, and what is not

Reused, unchanged: libsignal identity signing, `YGK1` signed bundles (section 3.2 of group
encryption), HKDF-SHA256, XChaCha20-Poly1305 with random 24-byte nonces, HMAC-SHA256 labels
(pair secret chain), the outer layer, Noise `NNpsk0` over `25519/ChaChaPoly/SHA256`, and
libsignal's PQXDH and session set-up.

New, and each needs the review in the review request:

1. The formats `YBK1` and `YBS1`, and the use of the recovery code as the HKDF input with the
   header bound in (section 5.3). No new primitive.
2. The recovery code's format and check group (section 5.2).
3. The **device epoch** and its ordering rule (section 8).
4. The **new phone notice** `YNP1` (kinds 1, 2, 3), a new outer-layer **content type
   `0x04`**, and a new **bundle purpose `3`** (section 9).
5. The governance events **`MemberReturn`** and **`BackupPolicy`**, and the rule that a
   member's key generations are ordered by epoch first (section 10). These change `groups/`.
6. The transfer QR `YTR1`, the transfer's use of `Noise_NNpsk0`, and a **six-digit
   comparison code** derived from the handshake hash (section 12).

## 6. Where the file goes (Android)

### 6.1 The files

| Setting | File | Path | In the system backup? |
| --- | --- | --- | --- |
| Off | none | | no |
| Easy | plain body `YBK1` | `filesDir/backup/yap-profile-backup-v1.ybk`, **only while a backup runs** (section 6.2) | included with `requireFlags="clientSideEncryption"` (Android 12 and later), excluded earlier |
| Strict | sealed `YBS1` | `filesDir/backup/yap-profile-backup-v1.ybs` | included without a flag (it is sealed) on every version |
| A place you choose | sealed `YBS1` | the file the person picked (section 6.3) | not in the system backup |

`allowBackup` becomes `true` and both XML rules files gain a single include for the files
above and keep the existing excludes for everything else. `device-transfer` stays
**excluded** (phone to phone has its own protocol). The manifest and the rules files are
protected, so this needs the owner's approval in the building session.

Only one of the two backup files exists at a time. **Off** deletes both. Turning Strict
on deletes the Easy file, and the reverse. The Off, Strict and "place" screens say what
Yap did: the file is gone from the phone. They cannot promise Google or the other cloud has
erased every copy (Decided, plan).

### 6.2 No readable copy at rest (Proposed requirement)

A plain body contains the identity private key. A file of it left in `filesDir/backup/` would
sit outside the Android Keystore protection the engine's store has, readable by anything that
reads the app's files (an image of an unlocked phone, a rooted phone, a debugging bridge).

Requirement: **the plain body exists on storage only while Android is running the backup.**
The intended way is a `BackupAgent` whose `onFullBackup` asks the engine for a fresh body, writes it
to the cache directory, passes it to the platform and deletes it before returning. If that cannot
be done reliably on a given Android version, **Easy is not offered there**. A standing plaintext
file is not an acceptable fallback. This is **Open question Q8** because it is an Android
behaviour that must be proved on real phones and the owner may prefer to limit Easy.

Strict and "a place" are not affected: their files are sealed.

### 6.3 A place you choose

The person picks a place **once** with the system file picker (the Storage Access Framework).
Yap keeps the persistable permission for it (`takePersistableUriPermission`) and no storage
permission. It writes at most **once a day**, only when something changed and the phone is
idle, and also when the person taps "Back up now".

- **A write is followed by a read-back.** Yap reads the file again, checks the length and
  that the tag verifies with the recovery code held in memory for that call, and only then
  records "last success". If the read-back fails or the place has gone, the setting shows
  "Backup hasn't worked since <last success>" and **never says it is fine**.
- **A single file can be lost by a crash mid-write.** Opening an existing document for
  writing truncates it. The safer layout is **two slots** in a folder the person picks
  (`yap-backup-a.ybs`, `yap-backup-b.ybs`), written alternately, each with its own backup counter, and restore
  takes the one with the higher counter that verifies. The plan says "one file", so this is
  **Open question Q7**. If the owner prefers one file, the read-back above is the only
  protection and a crash while writing can leave the person with no backup.
- Restoring: on the new phone the person picks the file (or either of the two), types the
  code, and section 7 follows. Phone numbers, accounts and cloud apps are never known to
  Yap.
- Always sealed, always with a recovery code. There is no unsealed form of "a place".

### 6.4 Who may change the setting

Opening the backup settings, turning a mode on, showing the code and "Back up now" ask for
the app lock when it is on. (Proposed. Without it, a person with a briefly unlocked phone can
turn on a place they control and take the whole identity. See section 13.)

## 7. Restoring

1. **Only into an empty store** (Proposed, from the endpoint contract: "never silently
   replace a restored or corrupt identity"). If the phone already has an identity, the
   restore screen says so and offers only "Erase this phone's Yap data first", which uses the
   existing reset path and asks for confirmation.
2. **Find the file.** Easy and Strict: the file Android put under `filesDir/backup/` before
   the first launch. A place: the file the person picks. Phone to phone: section 12.
3. **Open it.** Easy: parse the plain body. Strict and a place: the person types the code,
   the check group is checked, then the container is opened (section 5.3) and the body parsed
   (section 3.4). A failure ends here with nothing written.
4. **Check the clock.** If `created` is more than 2 days ahead of the phone's clock, refuse
   with "Check your clock". The new phone's clock is often wrong at set-up, and a restore must
   not use it to set an epoch (section 8).
5. **Build the new store in memory.** One engine operation, `backup_restore`, makes:
   - the identity from the body, a new registration ID, and **new** signed pre-key, Kyber
     pre-key and one-time pre-keys with new IDs;
   - a **new** relay route and destination token, a new profile record, the friends as
     contacts in a new phase **`restored`** (no session, no hint, no outgoing ciphertext),
     the groups in a new phase **`returning`**, the settings, and `device_epoch` from
     section 8;
   - pair secrets (if Q1 is yes) stepped forward from the body's week to the phone's current
     week, at most 520 steps; more is refused as a clock error, which is the existing rule in
     rotating address labels section 1.
6. **Commit once.** The new snapshot is encrypted with a **new** Android Keystore key and
   committed atomically, as every engine transaction is. **Nothing is sent, and no
   notice is scheduled, before the commit.** A crash before it leaves an empty store and the
   same restore can be tried again.
7. **Delete the restored file** from the phone (overwrite then delete, best effort), and
   say what Yap cannot check.
8. **Then** the notices of sections 9 and 10 are scheduled, in the same transaction as step 6 so
   a crash cannot leave a restored phone that never tells anyone.

A restore never imports history, so the chat list shows each friend with the note "Waiting to
reconnect" until their reply arrives (section 9).

Friends added **after** the backup are not in it. Those friends still talk to the old phone.
After a restore the new phone has no record of them, so nothing it sends reaches them and
nothing they send is readable on it. The restore screen says so, and the person pairs again
in person. This is a stated limit (section 13).

## 8. The device epoch

Every identity has a **device epoch**, a 64-bit unsigned number kept in the engine state.
The first phone has epoch `0`. It is the thing friends and groups use to decide which phone
is current.

**Proposed rule:** on restore, the new phone sets

```
device_epoch = max(backup.device_epoch + 1, floor(effective_time_ms / 1000))
```

where `effective_time_ms` is the engine's effective time (the maximum of wall time and
the monotonic clock rule in the endpoint contract), and **never less than the backup's
epoch plus one**.

Why a time in seconds and not a plain counter:

- A counter restored from a **stale backup** repeats. Restore from backup A on phone P1,
  lose P1, restore from the same backup on P2: both would claim the same epoch. A time-based
  epoch is already larger on P2.
- Two phones restoring in the **same second** from the same backup can still claim the same
  epoch. Receivers treat that as a conflict (below), not as a tie to break silently.

What receivers do (friends and groups, with the same rule):

- Each receiver keeps, per contact and per group member, `seen_epoch` and the digest of the
  notice that set it, inside the same snapshot transaction as the session change (section 9.4).
- **Accept** a notice whose epoch is **greater than** `seen_epoch`, and **not more than 2 days
  ahead** of the receiver's working time in seconds (the same skew as other time checks
  in the project).
- **Refuse** an epoch that is lower than or equal to `seen_epoch`, **except** an exact repeat
  of the notice already accepted (same digest), which is answered idempotently by re-sending
  the stored reply.
- An **equal epoch with a different digest** is shown to the person as "Someone is using
  Ravi's identity on two phones" and nothing is accepted. It means a stolen backup, a
  double restore in one second, or a bug. Keep the first until the person acts.
- A **future** epoch (more than 2 days ahead) is held, not applied, until the receiver's time
  catches up, up to 30 days, then dropped.

A wrong clock on the new phone is therefore not harmful if too early (the epoch is still at
least the backup's plus one) and is limited to two days if too late. A phone whose clock is
more than two days ahead can lock itself out of the *next* restore until real time passes.
This is the same shape of limit as audit finding 3 and is named in section 13.

The epoch is **not** a counter against message-key reuse. Section 9.5 does that.

## 9. Telling friends: the new phone notice

### 9.1 Why a notice, and how it is carried

After a restore the new phone has the friend's identity key, and, if Q1 is yes, the **pair
secret** the two phones share. The notice is a message in the existing one-to-one outer
layer, so it uses the existing labels and wrappers:

- The label and the outer key come from the pair secret for the week of the notice's
  creation, **exactly as for any message** (rotating address labels sections 1, 3 and 5).
- A new outer-layer **content type `0x04`** ("new phone notice") is added next to `0x01` and
  `0x02`. A receiver accepts `0x04` only under a contact's own outer key.
- The notice is authenticated by **an identity signature**, not by the outer layer. Anyone who
  holds the pair secret (the friend, the old phone, and the new phone) can wrap; only the
  identity key can sign.

**If Q1 is no**, there is no pair secret, no label and no outer key, so a notice cannot be
sent. Each friend's row then shows "Scan to reconnect" and the person pairs again in person
(the existing flow, which keeps the name and the verified mark). Nothing else in this
section applies. This is the cost of the stricter reading of the plan's rule, and it is why
Q1 is the first open question.

### 9.2 The three messages (`YNP1`)

All integers big-endian. Each is the **plaintext inside the outer layer**, content type `0x04`.
Signatures use libsignal's identity signing, as pairing confirmations do. A domain separator
ends in a real `0x00` byte, never the characters backslash and zero.

**Kind 1, notice (new phone to friend).** Exactly **1,934** bytes.

| Field | Bytes |
| --- | --- |
| tag `YNP1` | 4 |
| kind `01` | 1 |
| epoch | 8 |
| created (ms) | 8 |
| recipient identity key | 33 |
| receiver hint | 16 |
| signed bundle `YGK1`, **purpose 3** (returning phone) | 1,784 |
| destination token | 16 |
| signature | 64 |

The signature covers `"Yap new phone notice v1" || 0x00` followed by every byte above it.
It names the **recipient**, so a notice cannot be forwarded to a different friend and
accepted there. `receiver hint` is the fresh hint the friend must put in messages to this
phone (as in pairing, receiver-assigned and random). `destination token` is the
phone's new public destination token (the same value a QR carries); matching it to the
local mesh v3.1 header at build time is a build task.

**Kind 2, reply (friend to new phone).** Exactly **133** bytes.

| Field | Bytes |
| --- | --- |
| tag `YNP1` | 4 |
| kind `02` | 1 |
| epoch (copied from the notice) | 8 |
| notice digest, `SHA-256("Yap new phone notice digest v1" || 0x00 || the 1,934 notice bytes)` | 32 |
| receiver hint (the friend's fresh hint for the new phone to use) | 16 |
| created (ms) | 8 |
| signature (friend's identity key) over `"Yap new phone reply v1" || 0x00 ||` all above | 64 |

**Kind 3, superseded (friend to the old phone).** Exactly **1,939** bytes: `YNP1`, kind `03`,
then the exact 1,934 notice bytes. Section 11 says when it is sent.

**Bundle purpose 3.** The purpose table in group encryption section 3.2 gives each route exactly
one purpose. This adds one row: **`YNP1` kind 1 accepts only purpose 3**, and every other
route refuses purpose 3. The purpose byte is outside the bundle's signatures (a known property
of that table), so the route's check is the only protection, as for the other rows.
The bundle has no one-time pre-key, like the group bundles, and a replayed first message is
refused by libsignal's used-base-key record for the last-resort keys, which Yap keeps
(group encryption section 3.2).

### 9.3 How a friend's phone checks that a notice is genuine

In this order, cheapest first, and **nothing is changed until all pass**:

1. The outer layer opens under the contact's pair secret for the creation week (current or
   previous), with content type `0x04`. A stranger cannot produce this.
2. The length is exactly 1,934; the tag, kind and purpose are right.
3. The recipient identity is this phone's own.
4. `created` is within 30 days before and 2 days after the working time, and the epoch
   rule of section 8 passes.
5. The signature verifies under the **contact's stored identity key**, the key this person
   verified or accepted when pairing, and the bundle's identity key is the same key.
6. The bundle verifies (the two signatures, the Kyber key length, the purpose).
7. The attempt count: at most 4 notice attempts per contact per day, counted before steps 5
   and 6, the same shape as the group set-up limit (group encryption section 3.2).

A notice that passes means: **whoever holds the identity key signed it.** It does not mean
the same human holds it, and the person's friends are told so (section 9.6).

### 9.4 What the friend's phone does, in one transaction

1. **Retires the old session** by the operation the endpoint contract already defines for
   re-pairing: it removes the old hint and session, cancels outgoing ciphertext for that
   contact, marks affected history "unconfirmed" and removes old pairing control records.
   It does not recall copies held elsewhere.
2. Records `seen_epoch`, the notice digest, the new destination token and the new hint.
3. Builds the kind 2 reply and stores its exact bytes for re-sending.
4. Opens a new session **to the notice's bundle** and creates the bootstrap, kind `03`, with
   the existing bootstrap rules (the empty first message; reply kind `04`). The friend is the
   **initiator** here, whatever the identity order, because it is the only side holding the
   other's bundle. If both phones sent notices at once (both restored), the smaller identity
   key initiates and the larger answers. Both then use the bundle in the other's notice.
5. Shows the note in the chat, and shows it before the first new message.

Everything is committed before anything is sent or acknowledged, as in the endpoint contract.

### 9.5 Why no message key can repeat

1. **The backup holds no key from which a message key is derived.** It holds the identity key
   (used for signing and as the identity input of PQXDH) and, if Q1 is yes, the pair secret
   (which derives labels and the outer wrapper's key). Message keys come from ratchets seeded
   by fresh ephemeral and pre-key material on **both** ends.
2. **All of that material is new after a restore:** the signed and Kyber pre-keys, the
   registration ID, the ratchet and base keys, the sender-key chain, signing keys and
   distribution IDs, label keys and inbox keys, drawn from the secure random source.
3. **The two restored copies of one backup never share a stream.** A second restore from the
   same file makes its own random keys. Two phones with the same identity have different
   sessions, so they cannot produce the same key stream.
4. **The wrapping layer uses random 24-byte nonces,** so no counter is restored and none can
   roll back.
5. **A friend's phone never resumes the old session** after a notice (step 1 above), and never
   re-encrypts an old plaintext under the new session unless the person chooses "Send
   again".
6. **A replayed or rolled-back notice** is refused by the epoch rule. If a *friend's own
   store* was rolled back to before the notice, it could accept the notice again and open
   another session to a bundle whose private half the restored phone may already have replaced.
   That wastes a session and sends into the void. It does not repeat a message key on its
   own, and the real rollback hazard (audit finding 4, which rewinds a ratchet) is **not
   solved or made worse by this specification**. It remains open there.

### 9.6 What the friend sees, and delay

The chat shows a short note, "Ravi set up Yap on a new phone", with the date. **Open
question Q2:** whether the friend's phone applies the notice by itself (proposed) or waits
for a tap ("Ravi may have a new phone. Was this Ravi?"). A tap would let a friend catch a
stolen backup used by someone else, with a call or a visit, before any new session exists.
It costs one step per friend.

The new phone sends a notice to each contact and **resends it** with backoff (1 hour, then
daily) for up to 30 days, or until the friend's reply arrives. The envelope lifetime is
unchanged (24 hours); each resend is a new envelope with the same notice bytes and a fresh
outer wrapper under the current hour. A friend who was offline for a week still gets it,
inside the 30 days.

## 10. Rejoining groups

### 10.1 Where this is anchored

[GROUP_MECHANICS.md](../GROUP_MECHANICS.md) section 5 (a member who returns after leaving
or removal goes through a new proposal) and section 2 of [group
encryption](group-encryption-v1.md) (choice 1 of its section 2: a newcomer gets current keys
only; section 3.8 rejoining; section 3.11 catch-up sessions and inbox keys) are the rules this
builds on. A restored
member is **not** a newcomer: the group never removed them and their identity key is
still an active member's key. They need three things the group already knows how to give a
late member: **an address** for them, **current keys** from each other member, and
**the group's current state**.

### 10.2 A new signed event: `MemberReturn`

**Proposed. Needs the owner's approval and a `groups/` change.** The next free
event number is assigned at build time (numbers 18 to 23 are taken or planned; do not hard
code this document's choice).

| Field | Bytes |
| --- | --- |
| epoch | 8 |
| new **catch-up bundle** (`YGK1`, purpose 1) | 1,784 |
| new **fallback inbox key** | 32 |

Signed by the member's identity key, like every governance event, with the heads from the
rejoin record as parents. It is about 1.9 KB, well inside the event limit.

**Validity** (`check`): the author is an active member at the event's parents; its epoch is
greater than the member's last `MemberReturn` epoch in the log (0 if none); the bundle
verifies, belongs to the author, and has purpose 1. A `MemberReturn` by someone who is not an
active member at its parents is **stored and ignored**, like any other invalid event. So a
stranger with a copied group ID, a removed member, or a member who has left, cannot use it:
the stranger has no key that signs as an active member.

**Apply:** the member's catch-up bundle and fallback inbox key are replaced; their recorded
`device epoch` is raised.

**Ordering of a member's key generations.** A member's sending-key generation is ordered by
`(device epoch, generation)`, epoch first. A hand-over under a lower epoch than the one held
is refused, and a new epoch starts the generation count again (group encryption section 3.6 keeps
the "never accept an older one in place of a newer one" rule). That is what stops a stale phone's
keys replacing the new phone's.

**Open question Q4:** whether a member's later events that are **not** causally after their
`MemberReturn` (made on the old phone) are ignored. See section 11.

### 10.3 The steps

1. The new phone puts each group in `returning`. It sends **nothing** to the group yet, and does
   not mark itself able to read or write.
2. For each rendezvous member (up to 8), it opens a fresh session to that member's catch-up
   bundle and sends a **catch-up piece** to that member's fallback inbox, as catch-up works
   today (group encryption section 3.11). The piece's first payload is the **permitted first
   payload** (the sender's current bundle and log heads) **plus the `MemberReturn` event**. The
   event is a signed, public-to-members governance event and carries no key, so it does not
   widen what a captured catch-up key can open. Whether the first-payload rule allows it is
   a point for the reviewer, and the group review request says so.
3. Members apply the set-up limits that already exist: the sender must be an **active member**
   (cheap check before the expensive post-quantum work), at most 4 new sessions a day per
   member. This is the exact case section 3.2 of group encryption names ("after a restore,
   say, waits a day"). The new phone therefore spreads its set-ups and may take a day to reach
   everyone.
4. A member that processes the event: replaces the bundle and inbox key, **retires** its session
   and keys for the old phone (the sessions in group encryption sections 3.6 and 3.11), answers
   with its own bundle and log heads over the new session, and, once the answer is decrypted,
   resynchronises the log and sends its **current sending key** as for a late joiner (section
   3.7 and 3.3 step 6). The returned member never receives older keys, so **messages sent while they
   were away stay unreadable** and the chat starts fresh, as the plan says.
5. The returned member's phone sends its **own new** sending key to each member that
   answered, as every member does after admission.
6. Until a member answers, the group shows "Waiting for members". After 7 days with no answer
   it shows "This group may have changed. Ask a member." The person can leave it.

**Key change on a return** (Open, Q3). Every member changing their sending key on a return
(with no removed party) is what stops the **old phone** reading group messages from then
on. It costs a full set of hand-overs, as a removal does (group encryption section 3.9: about
16,000 in a full group of 128). The alternative is to rely on the weekly key change, so the old
phone could read for up to a week. This is a cost and risk decision for the owner.

### 10.4 A returning member, a stranger, and a stolen copy

| Who | Outcome |
| --- | --- |
| The same person's restored phone | Signs `MemberReturn` as an active member. Accepted. |
| A stranger who copied the group ID | Cannot sign as any active member. Their set-up is refused by the cheap membership check, before any expensive work. The group ID is not secret and gives nothing. |
| A removed or departed member | Their identity is not active. The event is ignored and no key is handed over. They return only by a new proposal (GROUP_MECHANICS section 5). |
| Someone holding a stolen backup **and its code** | Is the member, as far as anyone can tell (section 13). |
| Someone holding only the stolen group rejoin record | Learns up to 8 members' identity keys and bundles. Cannot sign. |

### 10.5 The group opt-out: `BackupPolicy`

**Decided (plan):** a group can say "members can't back up this group", set by admins, and in a
collective by anyone. **Planner's reading, needs the owner's confirmation:** that this follows
the same authority as editing the group's info (GROUP_MECHANICS section 2a: in a normal group any admin
including the SuperAdmin; in a collective any member), and the same clash rule (latest in the
log order wins; the SuperAdmin beats other admins).

**Proposed:** a new signed event **`BackupPolicy { members_may_back_up: bool }`** with the same
authority, ordering and clash rule as `GroupInfo`. It is a separate event, not a field in
`GroupInfo`, so that a name edit made by another admin during a split cannot silently turn the
flag back (a `GroupInfo` record is whole: the winner decides everything).

- The default is **on** (members may back up). The creation screen does not ask.
- The flag appears in the group details: "Members can't back up this group", and a
  chat line is added when it changes, like the other group changes.
- **What an honest phone does:** leaves the group out of its own backups, and removes it from the
  next one it writes (Strict, a place and Easy), with the notice "Yap handed Android a new
  backup without this group".
- **What it cannot do:** erase a backup that already holds the group, or stop a modified
  app. The screen says so. The flag is a rule that honest software follows. It is not a lock.
- **A returning member of an opted-out group** has no rejoin record. They are still an
  active member, so the ordinary new-proposal route does not fit (the identity is already
  in). The proposed route is the **in-person invitation of group encryption section 3.3**, with
  one change: when the sponsor's phone sees that the joiner's identity is **already an active
  member**, it does not propose an admission. It sends the joiner the log over the session
  and lets the joiner author a `MemberReturn`. This is **Open question Q5**; the other route
  is to have the member removed and proposed again, which is heavier and shows the group a
  removal.

## 11. The old phone

### 11.1 What friends and groups do

- **Friends:** after a valid notice (section 9.4) they have retired the old session and
  address all new messages to the new phone only. Anything the old phone sends carries the old
  receiver hint, which is **unknown**, and unknown hints are dropped without work
  (endpoint contract).
- **Groups:** members retire sessions and keys for the old phone (section 10.3 step 4). The old
  phone's messages arrive under an older epoch and are refused.

### 11.2 How the old phone itself learns

It may be off, lost or in a drawer. If it comes back and is in use:

1. **A friend receives a message under a retired hint** within 30 days of retiring it. The
   friend keeps a small **tombstone** (the retired hint and the epoch) for that long, so it
   can recognise it. It sends **one kind 3 message** (section 9.2) to that contact, at most
   once per 24 hours, wrapped under the pair outer key (which both phones share). Kind 3
   holds the exact signed notice, so the old phone can check it with **its own** identity key:
   it needs no trust in the friend. The friend cannot invent one, only replay a real notice,
   and replay is harmless: the old phone acts only on a notice whose epoch is **greater** than its own.
2. **A group the old phone is still in** delivers `MemberReturn` as part of the log, if it
   can still receive it (it cannot after the key change in section 10.3, which is why Q3
   matters).

### 11.3 What the old phone does (Proposed)

On a valid notice with a greater epoch, the engine enters **`moved`**, persisted so it
survives a restart:

- it stops sending and receiving as this identity (every send, receive, pairing and group op
  is refused);
- the app shows "Yap is now on another phone. This phone is no longer this person's Yap."
  and offers **Erase this phone's Yap data** (the existing reset);
- it does **not** wipe itself without being asked (**Open question Q6**). Automatic wiping
  would let anyone holding a stolen backup and code wipe the real person's working phone by
  sending a notice. Locking gives them the same power to **lock** it, which is already part of the
  threat in section 13.

### 11.4 If the old phone keeps sending

- To a friend that has retired it: dropped (unknown hint), and one kind 3 is sent back.
- To a group, after the key change: its sending key is refused (a lower epoch), and it cannot
  read the new keys.
- **Authoring governance events** as the member is the part that is **not** solved by the
  above. The old phone holds the identity key, so its signed events are valid by signature
  and by the rules. **Open question Q4:** a rule that an event authored by a member is
  **ignored** unless it is the member's latest `MemberReturn`, has it as an ancestor, or is
  an ancestor of it. That rule makes the old phone's later events (votes, proposals, a leave)
  inert, deterministically, from the log alone. Its cost is that an event made on the old
  phone *just before* the person moved, and not yet seen by the new phone, is lost. It is a
  governance rule change and needs the owner's decision. Without it, an old phone that still
  has the log and can still send is still able to act as the member.

**The honest summary for the screen and for the owner:** "the old phone stops working" is a
property of honest software and of the friends and members who follow the epoch. It is **not**
a promise against someone who holds the old phone **and** its unlocked Yap data. A person who
has lost a phone to someone hostile should treat the identity as compromised: leave groups and
start a new identity.

## 12. Phone to phone

**Decided:** the new phone shows a QR, the old phone scans it and confirms on screen, the same
contents a backup holds are sent encrypted to a one-time key, and the old phone then stops
working as this person. It works whatever the backup setting. It is built last.

### 12.1 No change to the protected mesh code (Proposed)

The existing local transport (`LocalMesh.kt`, `MeshHub.kt`, `MeshService.kt`, `MeshBluetooth.kt`,
`MeshWifi*.kt`) carries pairing and messages. A transfer does **not** use it. It opens its own
short-lived TCP connection with a new class (`PhoneTransfer.kt`, a screen-side file) and
asks the engine for the handshake and the transfer operations. The engine, `native/` and the
bridge are protected, so those operations need approval, but **no mesh file is edited**.
If a reviewer or the owner would rather reuse the mesh link, that edit would need its own approval.

Two ways to reach the other phone, both standard Android APIs, neither in the mesh code:

1. **Same Wi-Fi network** (`transport 1`): the new phone listens on a port on its Wi-Fi address and
   the QR holds the address and port. This fails on a network with **client isolation** (many
   guest and public networks).
2. **A local-only hotspot** (`transport 2`): the new phone starts a local-only hotspot and the QR holds
   its name and the one-time passphrase Android made; the old phone joins it with a
   specific-network request that the system asks the person to approve (Android 10 and later). The hotspot
   passphrase is only the road: the secrecy comes from the Noise key below.

Permissions the hotspot path may need (nearby Wi-Fi devices or location, and a change to the Wi-Fi
state) would go in the manifest, which is protected and needs approval. This is **Open question
Q12**; the first version could be transport 1 only.

### 12.2 The QR: `YTR1`

All integers big-endian. Text form `yap:t1:` then base64url without padding.

| Field | Bytes | Rule |
| --- | --- | --- |
| tag `YTR1` | 4 | |
| version | 1 | `1` |
| transport | 1 | `1` same network, `2` hotspot |
| attempt nonce | 16 | random |
| expires (ms) | 8 | at most 10 minutes after creation |
| one-time key | 32 | random, never shown elsewhere, never reused |
| port | 2 | |
| address length | 1 | `4` or `16` |
| address | n | |
| (transport 2 only) SSID length, SSID | 1, 1 to 32 | |
| (transport 2 only) passphrase length, passphrase | 1, 8 to 63 | |

The old phone refuses a code that has expired (by its own working time), has any other
version or transport, has trailing bytes, or whose address is not on a private range
(a transfer never connects to the public internet).

### 12.3 The connection and its checks

1. **Handshake.** `Noise_NNpsk0_25519_ChaChaPoly_SHA256`, as in encrypted pairing section 2,
   with the old phone as initiator and the new phone as responder.
   `psk = HKDF-SHA256(ikm = one-time key, salt = "Yap transfer psk v1", info = attempt nonce)`.
   The prologue is `"Yap transfer v1"` followed by the QR's raw bytes. The same Rust Noise
   library the pairing design already names is used, with libsignal's identity keys never used as
   Noise keys.
2. **One attempt.** The new phone accepts one connection that passes the handshake, then
   closes the listener. At most 3 failed handshakes end the attempt. The key is wiped on
   success, failure or expiry. A QR is never reused, and a restart makes a new one.
3. **A comparison code.** After the handshake both phones show six digits made from the
   handshake hash:
   `sas = HKDF-SHA256(ikm = handshake hash, salt = "Yap transfer code v1", info = "")`, first 4
   bytes as a number modulo 1,000,000, shown as `123 456`. The person looks at both screens.
   **Why:** the QR is on a screen. Someone who photographed it could connect to the new phone
   before the real old phone. They would get a different handshake hash and a different code,
   so the person sees two codes that differ. The old phone then also shows "Move <name>'s Yap
   to this new phone?" and the **old phone's confirmation is required before anything moves**.
4. **Messages** inside Noise (one type byte, then fixed fields, trailing bytes refused, wrong
   phase aborts): `01` ready (new to old), `02` code confirmed (each side, 1 byte), `03` data
   (`seq` 4, `len` 2, bytes; at most 60,000 bytes per message), `04` end (total length 4,
   SHA-256 of the body), `05` committed (new to old), `06` refused (new to old, one reason
   byte).
5. **What moves.** The same `YBK1` body a backup would hold (section 3.2), built in the old
   phone's engine. Nothing moves until both people confirm. The new phone parses and checks it
   strictly, commits (section 7 steps 5 and 6) and answers `05`. **The old phone locks itself
   (section 11.3, `moved`) only after `05`.** If the connection fails before `05`, nothing
   changes on the old phone, and the new phone has committed nothing. If it fails after the new phone
   committed but before the old phone heard, the notices and a kind 3 reply (section 11.2)
   still lock the old phone later.
6. **After.** The new phone sends its notices (sections 9 and 10) with a new device epoch
   (section 8).
7. **What it does not move:** messages, queued outgoing messages and anything section 3.1 does not
   hold. The old phone says so before the confirmation: "Messages still waiting to send will
   not move."

## 13. Threat model and stated limits

**What this protects against:** a cloud provider or someone who copies a backup file (they
need the screen lock, the recovery code, or both, depending on the setting); a friend, a
stranger or a replayed notice moving a person to a phone they do not hold; a rolled-back or
duplicated restore reusing a message key; a phone that is lost and found again acting as if
nothing happened; a stranger who has only a group ID.

**What it does not protect against:**

| Case | What happens |
| --- | --- |
| **A stolen backup and its unlock factor** (Easy: the account and the old screen lock; Strict or a place: the file and the code) | The holder restores as the person: the identity key is in it. They can sign as the person, start sessions, and, by sending a higher epoch, **lock the real person's phone**. The real person's only recourse is to leave and start again. |
| **A seized and unlocked phone** | Everything on it is open, including the backup settings. An attacker could turn a place on and take the identity. The app lock (section 6.4) is the only protection, and only if on. Turning backup on or showing the code needs it. |
| **A compromised Google account** | Easy: the account alone is not enough, because the key also depends on the old phone's screen lock. With the lock too, the attacker has the identity. Strict is not affected by the account, and its container is sealed with a code Google never held. |
| **A weak screen lock** (Easy) | Easy is exactly as strong as the lock. Android limits guessing on Google's side with secure hardware, and Yap cannot check that. A four-digit PIN is a weak factor. The Easy screen says so. |
| **A lost recovery code** | The backup cannot be opened by anyone, Yap included. Strict then gives nothing. The plan accepts this. |
| **A cloud provider for "a place"** | Sees a sealed file, its size (padded to 4 KiB steps), and when it changes. It cannot read it. It can delete or hold it back. |
| **A friend added after the last backup** | Is not in it. After a restore the person pairs with that friend again. |
| **An old phone that is hostile** | Holds the identity key. Section 11.4 applies: it may still author events as the member unless Q4 is decided yes. |
| **A wrong clock** | The epoch is at least the backup's plus one, so a too-early clock is harmless. A clock more than two days ahead can block the next restore until real time passes (audit finding 3's shape). |
| **Rolled-back receiver store** (audit finding 4) | Not solved here (section 9.5, item 6). |
| **A modified app** | Can ignore `BackupPolicy`, keep an old backup, and ignore the epoch on its own phone. |
| **A readable body during a backup** | A body is built briefly to be handed to Android (section 6.2). A process dump at that moment could see it. Yap's secrets are in memory anyway (audit finding 6, JNI). |
| **Metadata** | A friend learns a person moved. A group learns it. The notice and set-ups follow the usual mesh visibility rules. Nothing here hides that from a member. |

None of this is anonymity, and none of it is an audit. See [SECURITY.md](../SECURITY.md).

## 14. Tests that must exist

**Format and parsing** (a test-vector set in `experiments/backup-vectors/`, in the style of
`experiments/outer-layer-vectors/`, so a second implementation can check it):
- every field's bound, one over and one under, for `YBK1`, `YBS1`, `YNP1` (kinds 1 to 3) and `YTR1`;
- refused: an unknown version, flag, KDF or cipher identifier; a bad length; a count past its
  limit; non-zero padding; a length that is not a multiple of 4,096; **trailing bytes** after
  the padding, after the tag, after a notice, after a QR; invalid UTF-8; a private key that does
  not make the public key; a duplicate friend or group; a friend equal to oneself;
- a body or container above 2 MiB is refused before parsing; parsing a refused input changes no
  state;
- a backup **never contains ratchet or session state**: decode a real engine's backup and
  assert that it holds exactly the fields in section 3 (checked by decoding it, as the plan asks);
- Off leaves no file, and the backup rules output includes no path for the engine store.

**Encryption:**
- Strict and a place: a correct code opens it; a wrong code, a one-bit change in any header
  field, the ciphertext or the tag, and a swapped salt are all refused with the same message and
  no side effect;
- a code with a typing mistake in the check group is caught before any work; `O`, `I`, `L`
  normalisation works; a code of the wrong length is refused;
- two containers from the same code have different keys (different salts) and nonces;
- the recovery code is never found in the snapshot, `ChatPrefs`, logs, saved state or the
  restored file;
- the plain Easy body is not on storage before or after a backup run (check the directory).

**Restore:**
- restore into a non-empty store is refused; into an empty one it succeeds and commits **once**;
  a crash at each step leaves either an empty store or a complete one;
- the restored phone has a new registration ID and new pre-keys with new IDs, no session, no hint
  and no outbox;
- **restoring twice, or restoring an older backup, never makes a message key repeat:** restore
  the same backup on two engines, exchange messages with the same friend from each, and assert
  that no (key, nonce) pair and no ratchet public key is shared; restore an older backup after
  a newer one and assert the epoch still rises;
- a pair secret older than 520 weeks is refused; a normal one steps forward to the same value the friend holds;
- a clock more than 2 days ahead of `created` is refused with "Check your clock".

**The notice (friends):**
- a genuine notice is accepted and the old session is retired in one step; messages queued for the
  old phone are cancelled and marked unconfirmed;
- refused, with no state change: a notice for another recipient; a forged signature; a wrong
  identity; a bundle with a bad signature; purpose other than 3; an old or equal epoch; an
  epoch more than 2 days ahead (held, then applied when time passes); a replay; the same epoch
  with a different digest (shown as a conflict);
- an exact repeat re-sends the stored reply and changes nothing;
- the 4-attempts-a-day limit counts attempts, not successes;
- both friends restored at once: the smaller identity key initiates and exactly one session
  results;
- a notice sent to a friend who was offline for 29 days is accepted; one older than 30 days is not;
- a rolled-back friend store accepting the same notice twice does not repeat a message key.

**Groups:**
- a returning member gets the **current** keys, and **cannot** read messages sent while away;
- **a stranger with a copied group ID** gets nothing and costs no post-quantum work;
- a removed member and a member who left cannot return with `MemberReturn`;
- `MemberReturn` with a lower or equal epoch, a bundle of the wrong purpose, a bundle that is not
  the author's, or an author who is not active is stored and ignored;
- generations order by epoch first, so the old phone's older hand-over never replaces the
  new phone's;
- the 4-new-sessions-a-day limit slows a returning member and does not break it;
- a group with `BackupPolicy` set is absent from the next backup of every honest member; the
  `BackupPolicy` clash rule (SuperAdmin beats other admins, latest wins) and its authority match `GroupInfo`;
- a returning member in an opted-out group rejoins by the in-person route (if Q5 is yes);
- three-member test: two stay, one restores, all three then exchange messages;
- if Q4 is yes: an event authored by the old phone after the return is ignored by every phone
  and the log still converges.

**The old phone:**
- it locks (`moved`) on a valid higher-epoch notice and refuses every operation afterwards,
  including after a restart;
- it does not lock on a lower or equal epoch, a forged notice, or a notice for another identity;
- a message from the old phone to a friend that retired it is dropped, and one kind 3 reply
  per 24 hours is sent;

**Android:**
- the backup rules include only the files in section 6.1, and exclude the engine store, the
  relay database and `noBackupFilesDir` on every API level used;
- Easy is not offered below Android 12;
- a place: a removed or unreachable place gives "Backup hasn't worked since", never success; the
  read-back catches a short write; a two-slot (if Q7 yes) restore takes the higher valid counter;
- the setting changes ask for the app lock when it is on.

**Phone to phone:**
- a code that has been used, has expired, has trailing bytes or is on a public address is refused;
- after the QR is photographed and a second device connects first, the six-digit codes differ and
  nothing moves;
- **nothing moves until the old phone confirms**; refusing on either side moves nothing and
  changes nothing on the old phone;
- a connection dropped before the new phone's `committed` leaves the old phone unlocked and the
  new one empty;
- the same body is delivered whatever its size, up to the cap, with a wrong total length or hash refused;
- no file under the mesh code is changed by the build (a check in review).

**Two-phone and real-phone tests** (the real-phone check rule applies; emulator results are not
evidence of Android's backup behaviour): old phone then a reset or different phone for
Easy and for Strict; a place through at least two different providers; a three-phone group test
where one comes back.

## 15. What this touches, and what it makes out of date

Protected code, so each part needs the owner's approval in the session that builds it:
`endpoint/` (backup export and restore, device epoch, notice handling, session retirement,
group rejoin steps, transfer operations); `groups/` (`MemberReturn`, `BackupPolicy`, epoch
ordering of key generations, and Q4 if yes); `native/`; `SecureModel.kt`,
`EndpointRepository.kt` and `NativeBridge.kt`; `AndroidManifest.xml`, `backup_rules.xml` and
`data_extraction_rules.xml`. Screens (the setup question, settings, restore, transfer) are open
to UI work.

**Documents this makes out of date once built** (not edited here):
- SECURITY.md, "Security goals": the sentence that a lost device is cut off "and the person
  starts again with a new identity", and "Decisions still requiring": "Identities are not
  recoverable".
- ARCHITECTURE.md, "Identity and membership": "A lost or replaced phone starts a new identity".
- GROUP_MECHANICS.md section 5 (a lost phone's owner is removed and rejoins with a new identity),
  section 6 ("Interaction with backups" is listed as open), and section 13.
- The endpoint contract's "never silently replace a restored/corrupt identity" and the
  backup-exclusion rule: they stay true; the contract needs a short addition.
- Group encryption section 3.2 (the purpose table), section 3.4 (outer-layer content types), section
  3.6 (generation ordering).
- The debug release notes' recovery statements.

## 16. Open questions for the owner

Each is a judgement call. This document does not decide any of them. Recommended answers are
marked and are the ones the text above assumes unless it says otherwise.

| # | Question | Recommended |
| --- | --- | --- |
| **Q1** | **Pair secrets in the backup.** Without a pair secret a restored phone cannot reach a friend, so a friend can only come back by scanning again. With it, the backup holds an addressing secret for every friend (section 9.1). It is not a message key and not a ratchet, but the plan says "no ratchet or session state". A copy of a phone leaks the same thing (rotating labels section 1). | Yes, include, and confirm this is allowed by the plan's rule |
| **Q2** | A friend's phone applies a valid notice by itself, or waits for a tap ("Was this Ravi?"). | Apply by itself, with the note and a "This wasn't them" action |
| **Q3** | On a return, every member changes their sending key at once (a full set of hand-overs), or wait for the weekly change (the old phone may read for up to a week). | Change at once |
| **Q4** | A new group rule: events a member authors that are not part of or after their latest `MemberReturn` are ignored, so a stale phone cannot act as them. | Yes, and decide the cost: events made just before the move may be lost |
| **Q5** | The opt-out: confirm the authority (any admin, or any member of a collective, like `GroupInfo`), and how a member of an opted-out group returns (in-person invitation that sees an existing member, or removal and a new proposal). | Confirm the authority; use the in-person route |
| **Q6** | The old phone, on a valid notice: lock and offer erase, or erase itself. | Lock and offer erase |
| **Q7** | "A place you choose": one file as the plan says (a crash mid-write can leave no backup), or a folder with two files written alternately. | Two files |
| **Q8** | Easy: allowed only if the plain body never rests on storage between backups (a `BackupAgent` that builds and deletes it). If that cannot be proved on real phones, is Easy still wanted, and if so with a standing file? | Do not offer Easy with a standing file |
| **Q9** | A rejoin record (up to 8 members, no log) or the full governance log in the backup; the cap on groups (64 here, there is none today); what to do when a backup is too large; group photos are left out. | Rejoin record, 64 groups, refuse and say |
| **Q10** | The recovery code's check group and HKDF instead of a stretching function. A reviewer may prefer Argon2id regardless, or no check group. | As written |
| **Q11** | The epoch as a time in seconds with the "equal epoch is a conflict" rule, against a counter. | As written |
| **Q12** | Phone to phone: same network only first, or also the local-only hotspot (new manifest permissions); the six-digit comparison code. | Same network first; keep the code |
| **Q13** | Every item in section 5.4's "new" list needs an outside review before it is built. Which review route, and the order. | Review the container and notice first |
| **Q14** | When the docs in section 15 are corrected: now, or when the feature ships. | When the first part ships |

### Owner answers (3 December 2026)

All recommended answers are accepted, Q1 to Q14. Specifically:

- **Q1** include pair secrets;
- **Q2** apply by itself, with a "This wasn't them" action;
- **Q3** change keys at once;
- **Q4** yes, accepting that events made just before the move may be lost;
- **Q5** the authority is confirmed (any admin, or any member of a collective), with the
  in-person route;
- **Q6** lock and offer erase;
- **Q7** two files;
- **Q8** Easy is offered only if the plain body never rests on storage, otherwise not at all
  (no standing file);
- **Q9** rejoin record, 64 groups, refuse and say;
- **Q10 and Q11** as written, subject to the outside review;
- **Q12** same network first, keeping the six-digit code;
- **Q13** review the container and notice first;
- **Q14** correct the docs when the first part ships.

The planner took Q7, Q9, Q10, Q11, Q13 and Q14 as recommended. The owner chose Q8 explicitly
and accepted the rest.

## 17. Order of work

1. **Answer Q1 to Q14.** Get the review of this specification (the review request is in
   `docs/audit/`). Nothing below starts before that.
2. **Engine, with tests, no Android:** `YBK1`, `YBS1`, the recovery code and the vectors; the
   export and restore operations; the device epoch; session retirement; notices (`YNP1`).
3. **Groups, with tests:** `MemberReturn`, `BackupPolicy`, epoch-first generation order, and Q4 if yes.
4. **Android: Off, Easy and Strict.** The setup question, settings, the restore screen, the rules
   XML, the `BackupAgent` and the real-phone checks of what Android restores. Check Android's
   documentation for `requireFlags` on the versions used, and what runs at restore time.
5. **A place you choose:** the file picker, the scheduled rewrite, read-back and the warning.
6. **Phone to phone:** the transfer operations, `YTR1`, the screens, the connection.
7. **Two-phone and three-member group tests on real phones.**

Each protected change goes through the owner's direct approval, one session at a time, and
an emulator result alone is never read as evidence of Android's backup behaviour, physical
validation or production readiness.

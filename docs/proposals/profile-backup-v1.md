# Proposal: backing up your profile, friends and groups

Status: **owner decisions made; specification next** (3 December 2026). No cryptography, byte formats or group rules
are fixed here. Each point marked *open* needs a written specification and review before
anyone builds it, as [SECURITY.md](../SECURITY.md) asks. Backup strategy is already listed
there as an open question.

## The goal

If someone loses or replaces their phone, they should not have to start from nothing. They
should be able to get back:

- their profile (name and photo);
- their friends list;
- the groups they belong to.

Old messages are **not** part of version 1.

Yap's users differ a lot. Someone using it for nights out wants their friends back with no
fuss. Someone using it at a protest may want nothing stored anywhere. So backup is a choice
of several settings, not one fixed behaviour. Some people also avoid Google altogether (for
example on GrapheneOS), so Google must never be the only way.

## The settings

| Setting | Who it suits | What happens |
| --- | --- | --- |
| **Off** | People who want nothing to leave the phone | No backup. A new phone means pairing again. |
| **Easy** | Most people | Automatic backup, locked with the phone's screen lock (PIN, pattern or password). On a new phone: sign in to the same Google account and enter the old phone's screen lock. |
| **Strict** | People who don't trust their Google account or screen lock to stay private | Like Easy, but the backup is locked with a recovery code that only the person holds. Losing the code means losing the backup. |
| **A place you choose** | People without Google, or who prefer another cloud | The person picks any cloud app or folder once (Dropbox, OneDrive, Proton Drive, Nextcloud, Samsung's cloud, a USB stick and so on). Yap keeps one encrypted file there up to date. It's always locked with a recovery code, because Yap can't know how private that place is. |

**Phone to phone** is separate from these settings and works whatever the backup setting is.
With both phones together, the new phone shows a QR code, the old phone scans it, and
everything moves across nearby with no cloud involved. It only works while the person still
has the old phone.

The person chooses during setup ("Back up your profile?" with the choices and one line on
each, plus "Moving from another phone? Scan to move across"). They can change it later in Settings. Turning a backup off deletes the copy that
was stored, and the screen says plainly that Yap can't promise Google has erased every copy.

## Rules that hold in every setting

1. **Always encrypted on the phone before it leaves.** Even in Easy mode, Google must not be
   able to read the backup. A group list shows who is in which group, so a readable backup
   from one careless member could expose everyone in a protest group.
2. **Only long-term identity, never chat keys.** The keys that change as people chat (the
   ratchet and session state) are never backed up. Restoring an old copy of them could reuse
   message keys. That is the same danger as finding 4 in the
   [security audit](../audit/2026-11-25-security-audit.md). After a restore, every chat
   starts a fresh session.
3. **The engine's own store stays out of the system backup.** `endpoint-v1.bin` and the relay
   database stay in `noBackupFilesDir`. The backup is a separate, small file made for the
   purpose.
4. **Honest wording.** The app never says a backup is "safe forever" or "deleted
   everywhere". It says what Yap did and what it can't check.

## What a backup holds (version 1)

- Profile: display name and photo.
- Long-term identity: what lets friends recognise that it's still the same person. *Open:*
  exactly which keys, and whether a new device key is signed by a restored identity key or
  the identity key itself is restored.
- Friends: each friend's identity, the name you gave them, and whether you verified them.
- Groups: each group's ID, its current info, and your membership details. *Open:* what is
  needed to rejoin (see below).
- Small settings: chat tabs, pins, mutes and archive. These live in `ChatPrefs` and are not
  secret.

Not included: messages, attachments, voice notes, drafts, and anything from the mesh or relay
stores.

## Coming back on a new phone

1. During setup, Yap finds a backup and asks for the screen lock (Easy) or the recovery code
   (Strict).
2. It restores the profile, friends, groups and settings, then makes fresh chat sessions.
3. Friends see a short note, such as "Ravi set up Yap on a new phone". *Open:* how a friend's
   phone checks this note is genuine before trusting the new device.
4. In each group, other members' phones hand the group keys to the returning member, as they
   do now for someone who joins late. *Open:* how members tell a returning member from a
   stranger. This follows the rules in [GROUP_MECHANICS.md](../GROUP_MECHANICS.md) and needs
   the owner's decision.
5. *Open:* what happens to the **old** phone if it still exists (for example it was stolen,
   not lost). Should it stop working for this person, and how do friends learn which device
   is current?

## Where the backup is kept (choices for review)

Both choices keep Yap from running any backup server.

- **(a) Android's own backup, with client-side encryption.** Android 9 and later encrypt app
  backups with the phone's screen lock, and Android 12 and later let an app put a file in the
  backup only when that encryption is on. That gives Easy mode with no Google sign-in screen
  and no app registration with Google. The limit is that Android decides when to back up
  (roughly daily) and restores only while a new phone is being set up.
- **(b) Google Block Store for the backup key, plus a Google Drive app folder for the backup
  itself.** Yap controls when backups happen and can restore at any time, but it needs Google
  sign-in and registering the app with Google.

Strict mode works with either choice: the backup is wrapped with the recovery code before
being handed over.

**A place you choose** uses Android's own file picker (the Storage Access Framework), so any
cloud app on the phone that offers storage works, and Yap needs no code for each provider and
no new permission. Yap keeps permission to that one file and rewrites it after changes, at
most about once a day and only when the phone is idle. If the place stops working (the app is
removed or the person signs out), Settings shows "Backup hasn't worked since …" and never
says it's fine. Restoring: on the new phone, choose the file and enter the recovery code.
*Open:* the same encryption specification as Strict.

**Phone to phone:**
1. The new phone, during setup, shows a QR code holding a one-time key and how to reach it.
2. The old phone scans it, confirms on screen ("Move dev's Yap to this new phone?"), and sends
   the same contents a backup would hold, encrypted to that one-time key.
3. The old phone then stops working as this person, as decided under "the old phone".

*Open:* the transfer protocol, including how the QR key is used and how the two phones
connect (nearby Wi-Fi or Bluetooth). The nearby messaging code is protected, so a transfer
that reuses it needs its own approval. A simpler first version could use a direct local Wi-Fi
connection that the transfer opens itself. *Open:* the key-derivation and encryption details, which must be specified
and reviewed and must not be improvised.

Planner's suggestion: start with (a). It's simpler, needs no sign-in, and fits "Easy" best.

## Decided (owner, 3 December 2026)

- What new users start on: Yap asks during setup, with nothing chosen in advance.
- Groups can say "members can't back up this group". Following the existing pattern, admins
  set it, and in a collective anyone can. (The owner answered "yes"; who sets it is the
  planner's reading, to be confirmed in the specification review.)
- Restoring on a new phone makes the old phone stop working for that person.
- Easy mode uses Android's own encrypted backup, choice (a).
- Recovery code: 64 characters in groups of four; Yap never stores it.
- Build order: Off, Easy and Strict first, then "a place you choose", then phone to phone
  (the planner's call, as recommended).

## Decisions as they were asked

1. **The setting new users start on.** Recommended: ask during setup, with nothing chosen in
   advance.
2. **A group setting.** Can a group say "members can't back up this group", which leaves the
   group out of their backup? This is a governance question, so it has no default:
   - (a) No such setting.
   - (b) Admins can set it (and in a collective, anyone).
   - (c) Something else.
3. **The old phone.** When someone restores on a new phone, should the old phone stop
   working for them? Recommended: yes. Friends' and groups' phones stop sending to the old
   device once they hear about the new one.
4. **Where it's kept.** (a) or (b) above. Recommended: (a).
5. **Which ways to build first.** Recommended: Off, Easy and Strict first; then "a place
   you choose" (small once Strict exists, since it's the same file); then phone to phone (it
   needs its own transfer protocol).
6. **Recovery code format.** Recommended: 64 characters shown in groups of four, with the
   choice to save it as a file or write it down. Yap never stores it.

## What it touches

This is mostly protected code, so each part needs the owner's direct approval in the session
that builds it:

- `endpoint/` (export and import of identity, friends and groups, plus starting fresh
  sessions);
- `groups/` (rejoining as a returning member);
- `SecureModel.kt` and `EndpointRepository.kt`;
- `AndroidManifest.xml` and the backup rules XML;
- for phone to phone, the nearby messaging code if the transfer reuses it.

The screens (setup question, Settings entry and restore screen) are open to UI work.

## Order of work

1. Answer the decisions above.
2. Write the specification: exact contents, encryption and key derivation for Strict, the
   "new phone" announcement, rejoining groups, and what happens to the old phone. It goes
   through review like the group encryption documents.
3. Engine: export, import and fresh sessions, with tests, including a restore that must not
   reuse any message key.
4. Android: Off, Easy and Strict, the setup question, the restore screen and backup rules.
5. "A place you choose": file picker, scheduled rewrite, and the "hasn't worked since" warning.
6. Phone to phone: its own short specification and review, then the QR code and transfer.
7. Two-phone test (old phone, then a reset or different phone), plus a group test with three
   members where one comes back.

## Tests that must exist

- A backup never contains ratchet or session state (checked by decoding it).
- Restoring twice, or restoring an older backup, never makes a message key repeat.
- Strict mode can't be opened without the recovery code, and a wrong code is refused cleanly.
- Off mode leaves nothing in the backup rules' output.
- "A place you choose" can't be opened without the recovery code, and a missing or removed
  place shows the warning rather than claiming success.
- Phone to phone refuses a QR code that has already been used or has expired, and moves
  nothing until the old phone confirms.
- A returning group member gets the current group keys. A stranger with a copied group ID
  does not.

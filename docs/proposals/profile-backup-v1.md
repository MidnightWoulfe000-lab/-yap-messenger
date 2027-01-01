# Backing up your profile, friends and groups

If you lose or replace your phone, you should not have to start from nothing. This is the plan for getting your profile,
friends and groups back. The byte formats and rules are in the [specification](profile-backup-spec-v1.md).

**Where it stands**

- **Decided:** four backup settings, plus a separate phone-to-phone move. Messages are never in a backup.
- **Built:** Off, Easy and Strict, including the restore screen and rejoining groups. Debug builds only, Android only.
- **Left:** "a place you choose", phone to phone, and testing on real phones. No real-phone test has been completed.
- **Rough edges** are listed [below](#known-shortcomings).

The design was reviewed with AI tools, not independently audited.

## The settings

Yap's users differ. Someone using it for nights out wants their friends back with no fuss. Someone using it at a protest
may want nothing stored anywhere. So backup is a choice. Some people also avoid Google altogether (for example on
GrapheneOS), so Google must never be the only way.

| Setting | Who it suits | What happens | Built? |
| --- | --- | --- | --- |
| **Off** | You want nothing to leave the phone | No backup. A new phone means adding friends again. | Yes |
| **Easy** | Most people | Android's own encrypted backup, locked by your screen lock (PIN, pattern or password). Needs Android 12 or later. | Yes |
| **Strict** | You don't trust your Google account or screen lock to stay private | Like Easy, but sealed with a recovery code that only you hold. Lose the code and you lose the backup. | Yes |
| **A place you choose** | You have no Google account, or prefer another cloud | You pick a folder once, in any cloud app or on a USB stick. Yap keeps an encrypted backup there, always sealed with a recovery code. | No |

The recovery code is 64 characters in groups of four. Yap shows it once and does not keep it. It does keep a key made
from it, so that it can write later backups.

You can change the setting at any time under Settings, Data & storage, Backup. Turning backup off deletes Yap's file and
key from the phone. Yap cannot delete copies that Android or Google may already hold, and the screen says so.

**Phone to phone** (not built) works whatever the setting, as long as you still have the old phone. The new phone shows a
QR code, the old phone scans it, you confirm, and everything moves across directly with no cloud. An NFC tap can be used
in place of a scan.

## What is in a backup

- Your name and photo.
- Your identity key, which is what lets friends recognise that it is still you.
- Your friends: their identity, the name you gave them, whether you verified them, and the shared secret used to reach them.
- A short record of each group you are in: enough to ask a few members to let you back in, not the whole history.
- Small settings: pins, mutes, archived chats and chat tabs.

Messages, attachments, voice notes and drafts are not included. Neither are the keys that change as you chat. Restoring
an old copy of those could reuse message keys (finding 4 in the [security audit](../audit/2026-11-25-security-audit.md)),
so every chat starts fresh.

## Coming back on a new phone

1. Yap finds the backup before it makes anything, and asks for your recovery code if you used Strict.
2. It restores your profile, friends, groups and settings, and makes all new chat keys.
3. It tells your friends, signed with your identity key. Their phones start new chats with the new one.
4. In each group, members who receive your return hand you their current keys. You cannot read what was sent while you
   were away.
5. Your old phone locks itself when it hears about the new one.

A restore only ever moves you. It does not add a second device, and it cannot be used to add anyone who was not already
your friend. Friends are added in person or from a shared group.

A group can be set so that members can't back it up. Admins set this, or anyone in a collective. Honest copies of Yap
leave the group out of their next backup. It cannot erase older backups or stop a modified app.

## Rules for every setting

- The backup is encrypted before it leaves the phone. A group record shows who is in a group, so one careless member's
  readable backup could expose others.
- Yap's main encrypted store never goes into Android's backup. The backup is a separate small file.
- Yap never says a backup is safe or deleted everywhere. It says what it did and what it can't check.

## Known shortcomings

- No real-phone result. The Android side has only been tried on emulators
  ([notes](../audit/2026-12-16-backup-android-b3.md)).
- There is no screen yet for the group "members can't back up" switch, for the note that a friend has a new phone, for
  rejecting such a notice ("This wasn't them"), or for the warning that one identity is being used on two phones.
- Android decides when and whether Easy and Strict backups run.
- With Easy, a readable copy of the backup is on the phone while Android runs a backup. If Yap is stopped part way
  through, it stays until Yap next starts.
- Friends added after your last backup have to be added again.
- A group may not let you back in automatically, for example from an old backup. Then a member has to add you in person.
- Someone with your backup and its code or screen lock can become you. Someone hostile holding your old phone can't be
  reliably locked out. In either case, leave your groups and start a new identity.
- Other rough edges will be sorted out later.

## Order of work

1. Specification. Done.
2. Engine: export, import, notices and fresh chats. Done.
3. Rejoining groups. Done.
4. Android: Off, Easy and Strict. Done in debug builds.
5. A place you choose.
6. Phone to phone.
7. Tests on real phones, including a three-person group where one comes back.

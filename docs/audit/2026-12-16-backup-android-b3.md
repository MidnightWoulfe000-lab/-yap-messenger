# Profile backup, build task B3: what Android's documentation says, and what an emulator showed

These are the Android facts that Yap's profile backup relies on, and what I could and could not test. It is for anyone
checking stage 4 (Off, Easy and Strict) of the [backup specification](../proposals/profile-backup-spec-v1.md), build
task B3. The tests were run on 16 December 2026.

**No real-phone result exists.** An emulator result is not evidence of how Google's or any manufacturer's backup
transport behaves. The list of what still needs a phone is in section 4.

## 1. The exact cloud-encryption condition (from Android's documentation)

Sources (read on 16 December 2026):

- Auto Backup for Apps: <https://developer.android.com/identity/data/autobackup>
- BackupAgent reference: <https://developer.android.com/reference/android/app/backup/BackupAgent>
- Android 12 backup and restore changes: <https://developer.android.com/about/versions/12/backup-restore>
- Test backup and restore: <https://developer.android.com/identity/data/testingbackup>

What they say, and what Yap does about it:

1. **Client-side encryption** is on for a backup when the device runs Android 9 or later, the user has turned backup on, **and** has set a
   screen lock (PIN, pattern or password). A phone that was upgraded to Android 9 must have backup turned off and on again before the
   backup is encrypted with the client-side secret. Yap cannot see any of that. It only sees the transport flag.
2. **Android 11 and lower, `full-backup-content`:** `<include ... requireFlags="clientSideEncryption">` is available from Android 9 (API 28), per file.
   This attribute belongs only to this older file (spec section 5.1). Yap does not use it, because Easy is not
   offered below Android 12 (product choice, spec 5.1 rule 1), and the sealed Strict file needs no flag.
3. **Android 12 and later, `data-extraction-rules`:** the encryption condition is the attribute `disableIfNoEncryptionCapabilities="true|false"` on the
   **whole `<cloud-backup>` element**, not on one file. Yap deliberately **does not set it**: it would also stop the sealed Strict file being backed
   up for a person with no client-side encryption. The Easy decision is made in code (point 5).
4. If a `<device-transfer>` section is missing, device-to-device transfer is fully enabled for everything except `no_backup` and cache. Yap
   writes the section out and excludes every domain. When the XML names an `<include>`, only the named files are backed up for that
   domain, and an `<exclude>` always wins over an `<include>`.
5. **Transport flags in a custom agent:** `FLAG_CLIENT_SIDE_ENCRYPTION_ENABLED` (value 1) and `FLAG_DEVICE_TO_DEVICE_TRANSFER` (value 2),
   read from `FullBackupDataOutput.getTransportFlags()` (API 28). `YapBackupAgent` builds the readable Easy copy only when the run is on Android 12 or later,
   the first flag is set and the second is not (`BackupAdmission.easyRun`). The flags say the run **advertises** encryption; they cannot show an
   upload finished, so the Easy screen says only when Yap last handed Android a file.
6. **Restricted backup mode.** On Android 15 and lower, Auto Backup always runs the app in restricted mode: no activity, no content providers, no broadcasts,
   and the plain `Application` class is used instead of any subclass. Yap has no `Application` subclass and the agent does not rely on
   one. On Android 16 and later the system and transport may choose; Yap has not set `PROPERTY_USE_RESTRICTED_BACKUP_MODE`, and this is untested.
7. **Full backup needs `fullBackupOnly`.** With a custom agent the system expects key-value backup unless `android:fullBackupOnly="true"` is set. It is set.
8. `fullBackupFile` silently skips files under `getNoBackupFilesDir()` (the engine store, the carrier store and the pending restore live there), and
   these directories are always excluded even if included. Nothing in the rules can reach them.
9. A backup is only run for apps that are not in the "stopped" state, at most about daily, on Wi-Fi and while idle. A phone may never back up.
10. Google's real transport is not documented by these pages beyond the points above. **How it protects the key, and whether it
    honours `disableIfNoEncryptionCapabilities` the same way on every manufacturer's build, is not something Yap can check.**

## 2. Rules written (exact)

`allowBackup="true"`, `fullBackupOnly="true"`, `backupAgent=".YapBackupAgent"` and two rule files. In short:

- `backup_rules.xml` (Android 6 to 11): one include, `file` domain `backup/yap-profile-backup-v1.ybs`, and no excludes. An
  include means nothing else in any domain is backed up. The Easy file is not named, so it is left out on every version
  this file serves. (There is no `file` exclude, because an exclude beats an include and would remove the included file.)
- `data_extraction_rules.xml` (Android 12 and later): `cloud-backup` includes the `.ybs` and `.ybk` files and nothing
  else; `device-transfer` excludes every domain.

The emulator runs below used an earlier version of these files, which also listed excludes. Those were removed afterwards
because the includes already limit the backup, and the runs have not been repeated.

## 3. What was tested on an emulator

Emulator images available here: Android 9 (API 28, AOSP, x86_64) and Android 15 (API 35, AOSP, x86_64). **API 26, 27, 29, 30 and 31 to 34 were not run.**
Transport: Android's local transport through `bmgr`. It stands in for a cloud transport; `settings put secure backup_local_transport_parameters
is_encrypted=true` (API 35) makes it advertise client-side encryption.

| Check | API | Result |
| --- | --- | --- |
| `bmgr backupnow` with a sealed file, an Easy file and an unrelated file in `filesDir` | 28 | Only `f/backup/yap-profile-backup-v1.ybs` was written to the backup (`file_backup_helper` log). The Easy file and the other file were not. Rules for Android 6 to 11 work as written. |
| Easy mode, transport says encrypted | 35 | The backup held one file, `f/backup/yap-profile-backup-v1.ybk` (6.6 KB with tar framing), made from a real engine export. `filesDir/backup` was empty again afterwards (removed before the call returned). |
| Easy mode, transport says not encrypted | 35 | The backup held nothing: the agent made no Easy file. |
| Restore callback with the Easy backup, on a freshly installed app | 35 | The plain file was **not** written to `filesDir`. The bytes were kept as `no_backup/backup-pending/easy-restore.bin`, wrapped by a new Keystore key, and `files/` stayed empty. App code did run before first launch (the agent process). |
| Keystore wrap, read, 14-day expiry and delete of the pending restore; the start-up sweep of a readable file | 28 | Passed in an instrumented test on the emulator's Keystore. |
| Restore of the Strict file through `bmgr restore` | 28 | **Inconclusive.** The local transport on this image returned an empty restore stream, so the round trip was not shown. The restore code path for `.ybs` is the platform default and is untested here. |
| Rules for API 26 and 27, 29 and 30, 31 to 34 | | Not run. |
| Device-to-device transfer exclusion | | **Cannot be tested here.** The only D2D transport is Google's, and it needs a Google-enabled image and phone. The XML is written and reviewed, nothing more. |
| Process death during a backup run, the sweep afterwards | | Not shown end to end. The sweep and the `finally` delete are unit and instrumented tested; killing the process in the middle of a real run was not done. |

Testing found these problems, which are fixed:

- Android's restore kills the app's processes when it finishes (`killAfterRestore`). On a fresh `adb install` with a backup set present, that
  can cut the first creation of the encrypted database short, leaving a file with no attachment tables that cannot be opened. It never held an identity,
  so the repository now deletes it (and its empty attachment folder) when, and only when, it fails with "no such table: file_delete_intents", and makes it again.
  This showed up as 5 failing tests in `YapUiTest` before the fix and none after. On a real phone the platform restores before the app can be launched, so
  this is a guard, not a known real-world case.
- The backup agent opened the model on every run. It now does so only when Easy or Strict is on, so a run with Off creates and opens nothing.
- The agent first refused to keep a restored Easy file if a database file already existed; Android can run a process between install and restore, so the check is now made when Yap opens
  (a pending copy is used only for an empty store and is deleted otherwise).

## 3.1 Test totals

At the time of these runs, all unit tests passed (42 suites, 17 new). On the API 35 emulator, the whole instrumented
suite before the last fix gave 150 of 160 passes. Nine of the 10 failures also happen without the backup work (checked
on commit `ed841cf`): `GapUiTest` x4, `ChatListMenuUiTest`, `ForwardScreenUiTest` (search), `MessageDetailsUiTest` and
`YapUiTest` x2. They are tests looking for old screen text (for example "Privacy & security") and layout checks. The
tenth was a `YapUiTest` case caused by the first problem above. After the fix, `YapUiTest` and the 7 new `BackupUiTest`
cases were run again and only the 2 older `YapUiTest` failures remained. A full API 28 run was stopped when one test
hung; it showed the same kind of failures (26) and is not counted.

## 4. What needs a real phone (nothing below has a result)

1. Whether the phone's real transport sets `FLAG_CLIENT_SIDE_ENCRYPTION_ENABLED` as the emulator's does, with a screen lock, without one, and after the lock is changed or removed.
2. Whether a manufacturer transport (not Google's) honours the include rules and the flags.
3. A true cloud round trip: back up on one phone, restore on another or after a reset, for Easy and for Strict, including that nothing readable is left in `filesDir`.
4. Phone-to-phone (D2D) transfer: that nothing of Yap's moves.
5. Process death during a real backup run, and the sweep at next start.
6. Android 16 and later restricted-mode behaviour.
7. The ordering between package install and restore on a real set-up wizard (that no Yap component runs and makes an identity first). The emulator test used `adb install`
   followed by `bmgr restore`, which is not the same ordering.
8. A real Android 15 phone with gesture navigation: the screens' edge and dialog layout. They were checked on the API 35 emulator only.

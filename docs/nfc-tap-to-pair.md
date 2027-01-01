# Tap to pair (NFC)

Two phones held back to back can pair without scanning. This page is for anyone who wants to know how the tap works. It is built and in the Android debug app. I have tested pairing friends by tapping on my own phones. The app's security has not been independently audited.

The tap carries exactly the text of the QR code: no new payload and no new cryptography. The phone that receives it goes through the same import and confirmation as a scanned QR code.

## How it works

- While the Add a friend page is open (reached from the pull-down on Settings, or the chat list) the phone answers as an NFC card using Android host card emulation (`YapNfcService`). It stops the moment the page closes, the app is paused, the screen turns off or the phone locks.
- The phone on the Add a friend page reads with NFC reader mode (`enableReaderMode`) and passes the text to the same place a scanned QR code goes (`SecureModel.scannedQr`).
- Phones with no NFC show nothing about it. With NFC turned off, the page says "Turn on NFC to tap phones" and offers the system NFC settings.

## The card protocol

Application ID: **`F0 59 41 50 50 41 49 52 01`** (`F0` is the proprietary range; the rest spells "YAPPAIR" and a version byte).

| Command | Bytes | Reply |
| --- | --- | --- |
| Select | `00 A4 04 00 09 <AID> 00` | `90 00`; `6A 82` for any other name, or when no code is showing |
| Read | `80 B0 <offset hi> <offset lo> <Le>` | up to 240 bytes of the text from that offset, then `90 00`. A shorter (or empty) slice is the end |

Anything else is refused: `69 85` (read before select), `6B 00` (offset past the end), `6D 00` (unknown instruction), `6E 00` (unknown class), `67 00` (too short).

## Testing

The card and reader logic have unit tests (`NfcPairingTest`). Emulators have no NFC, so the real tap needs two phones.

## Guided steps

Every tap screen says plainly what to do and what it is waiting for (`TapSteps.kt`).

- **Add a friend** leads with one step: hold the phones back to back. The QR code sits below as "No NFC? Use a QR code instead". A phone with no NFC shows the QR code as the main view and says why. Both phones take turns reading and answering, because a phone cannot be a card while it is reading.
- **Group invite is one hold.** Both phones answer as a card and read in turns, as friends do, so one hold gives each phone the other's code: the same two scans the QR flow makes, and the engine takes them in either order before the nearby link starts (as in `group_end_to_end.rs`). Nothing in the reviewed protocol changes ([encrypted-pairing.md](proposals/encrypted-pairing.md): the inviter's role comes from who showed the group code, not from who scanned first). When the invitation arrives, the newcomer's phone sends the join request by itself (the tap is the person's "yes"; with "Hide my real name in groups" and no name yet, it asks for one first). The admin then gets a popup, "Let <name> into <group>?" (it shows the name the newcomer's phone sent during the tap: their profile name, or the name chosen for this group when they hide their real one; it is labelled as the name on their phone, not proof of who they are, and falls back to "them" when there is none), whose **Let in** is the group's existing "Let in", so the group's approval rules still decide; **Not now** leaves the request under the group's details. The one trade-off I accept: someone who bumps the admin's phone while the invite page is open receives the invitation and so learns that the group exists, but cannot get in without the admin's yes.
- **Start again.** If a tap goes wrong, the phone that read stops reading and its code stays held. Add a friend, Invite to Group and Join a group then show **Start again**, which forgets the tap, swaps the held code for a fresh one (`offer` with `force`) and reads again.
- Each finished step shows a tick and the person's name, and gives a short buzz (the view's haptic feedback, so no extra permission).
- Problems are said in plain words with a fix: NFC off (button to the NFC settings), no NFC (use the QR code), phones pulled apart too soon, wrong phone or wrong step, and nothing tapped after 45 seconds. "Use the QR code instead" is always there.

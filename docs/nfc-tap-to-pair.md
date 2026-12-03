# Tap to pair (NFC)

Two phones held back to back can pair without scanning. It carries exactly the text of the QR code: no new payload and no new cryptography. The phone that receives it goes through the same import and confirmation as a scanned QR code.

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

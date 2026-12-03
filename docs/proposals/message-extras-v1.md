# Proposal: replies, reactions, forwarding, edits, deleting for everyone, mentions and disappearing messages

Status: **phase 1 decided, building** (3 December 2026). Phases 2 to 4 still wait for the
owner's decisions. Phase 1 formats are below; later phases get theirs written here before any
code is written.

## Why this needs the engine

Polish batch 1 only changes screens. These features are different: they make phones
send each other new kinds of messages, so they change the encrypted message formats in
`endpoint/` and the Android files that pass messages through (`SecureModel.kt`,
`EndpointRepository.kt`, `NativeBridge.kt`). Those are protected, so every phase needs
the owner's direct approval in the session that builds it, and a two-phone test before
the next phase starts.

## What we already have

Every message already carries an ID that both sides know:

- one-to-one: the 16-byte message ID that receipts (`YEP1` kind `02`) point back to;
- groups: the 16-byte message ID in every `YGM1` header.

So a reply, reaction, edit or deletion can name the message it is about. Both formats
also have a kind byte with free values, so new message types slot in without touching
encryption, keys, sessions or the mesh.

Today text is strict: `YEP1` kind `01` and `YGM1` kind 1 are a length and the text, and
nothing else is allowed after them. So we can't bolt extra fields onto ordinary text.

## Proposed shape (same for one-to-one and groups)

1. **Text with extras**: a new kind holding the text plus optional fields:
   - **replying to** (message ID, plus a short copy of the quoted text);
   - **mentions** (groups only);
   - **forwarded** flag.

   Plain text with none of these keeps using today's kind.
2. **Reaction**: a new kind. It names the message and carries one emoji, or nothing to
   take the reaction away.
3. **Edit**: a new kind. It names the message and carries the new text.
4. **Delete for everyone**: a new kind. It names the message.

Each also arrives in the group version through `YGM1`, under the sender key, so in both
cases the message comes from the sender it says it does. A phone only accepts an edit or
deletion from the person who sent the original.

**Things arrive out of order on the mesh.** A reaction or edit can turn up before the
message it is about. Proposal: keep it for up to 7 days (bounded, like the outgoing store)
and apply it if the message shows up, otherwise drop it.

## Phases

| Phase | What | Why this order |
| --- | --- | --- |
| 1 | Reply, reactions, forward | What people use most; all three are small |
| 2 | Edit, delete for everyone | Both change a message that's already shown, so they share the same checks |
| 3 | Mentions | Needs mute from polish batch 1, since a mention gets through a muted group |
| 4 | Disappearing messages | A security feature, so it gets its own written spec and a SECURITY.md check |

Each phase is one session: engine first, then screens, then unit, engine and connected
tests, then a debug build for the two-phone test.

## Decided for phase 1 (owner, 3 December 2026)

- Reply: carries the original's ID plus a short copy of its text, up to 100 characters (1a).
- Reactions: one per person per message, and a new one replaces it (2a).
- Reaction notifications: yes for reactions to your own messages, never in a muted chat (3a).
- Forwarded messages say "Forwarded" (4a).
- Forwarding a photo or file sends it again under a new file key (5a, planner's call:
  it is the same as attaching it fresh).

## Phase 1 formats

Written 3 December 2026, before any code. Nothing here adds cryptography: both new kinds sit
inside the existing `YEP1` (one-to-one) and `YGM1` (group, sender key) encryption, and the
`YEP1` metadata binding and the `YGM1` header are unchanged. All integers are big-endian.
Plain text stays exactly as today (`YEP1` kind `01`, `YGM1` kind 1).

### New kind numbers

| Layer | Text with extras | Reaction | Already used |
| --- | --- | --- | --- |
| `YEP1` | `07` | `08` | `01` text, `02` receipt, `03`/`04` bootstrap, `05` manifest, `06` piece |
| `YGM1` | `04` | `05` | 1 text, 2 attachment, 3 event, 7 forward, 8 scramble |

### Text with extras (`YEP1` `07`, `YGM1` 4)

The payload is:

| Field | Size | Rule |
| --- | --- | --- |
| flags | 1 | bit 0 = forwarded, bit 1 = reply. Bits 2 to 7 must be 0. At least one of bits 0 and 1 must be set (otherwise it is plain text and must use the plain kind). |
| reply target | 16, only if bit 1 | the ID of the message being answered: for `YEP1` the envelope header ID (the ID receipts use), for `YGM1` the 16-byte message ID in the header |
| quote length | 2, only if bit 1 | length in bytes of the quote, 0 to 400 |
| quote | that many bytes, only if bit 1 | UTF-8, at most 100 characters, no control characters. May be empty (for a reply to a photo the quote is empty and the screen shows the attachment type from the original, if it has it) |
| text length | 4 | 1 to 4,096 |
| text | that many bytes | UTF-8 |

Nothing may follow the text. The quote is a copy made by the sender; it is shown as "what the sender
said it was replying to" and is replaced by the real message if the original is on the phone.
A reply may point at any message in the same chat; a target that is not there is shown
as the quote alone.

### Reaction (`YEP1` `08`, `YGM1` 5)

| Field | Size | Rule |
| --- | --- | --- |
| target | 16 | the message ID being reacted to (same IDs as above) |
| emoji length | 1 | 0 to 64 |
| emoji | that many bytes | UTF-8, exactly one emoji and at most 16 code points: a symbol or pictograph, a flag (two regional indicators) or a keycap, then any variation selectors, skin tones and tag characters, optionally joined to more of the same by zero-width joiners (families, professions). Two emoji, text, spaces and control characters are refused. Length 0 removes the sender's reaction |

Nothing may follow. The reactor is the authenticated sender (the contact, or the group member who
signed the sender-key message), so nobody can react as someone else. One reaction per person per
message: the one with the newer creation time replaces the older, and an older one that arrives
late is ignored. The screen offers six quick emoji and a picker for any other single emoji.

### Refusals

A phone refuses (and does not store, answer or relay as valid) any of these: unknown flags,
flags with neither bit set, a quote or emoji longer than allowed, bad UTF-8, control characters,
a length that does not match the bytes left, an empty text, trailing bytes, and a reaction or
reply in a group from someone who is not an active member. A refused message is dropped like any
other bad message.

### Out of order, and expiry

A reaction whose target is not on the phone yet is kept in a pending list for up to 7 days from
the day it arrived, at most 256 in all and 32 per target. When the target arrives it is applied.
After 7 days, or when the list is full (oldest goes first), it is dropped. Reactions from a
person to a message that was deleted on this phone are dropped. Pending reactions are kept
inside the encrypted store with everything else.

### Receipts, storage and counts

One-to-one kinds `07` and `08` get a delivery receipt (kind `02`) like text, and count as data
messages for the outgoing store limits. Group messages carry no receipts. A reaction is not a chat
row: it is stored on the message it belongs to. A reply and a forward are chat rows.

### Forwarding

A forwarded text is sent as text with extras with bit 0 set (and no reply). A forwarded photo or
file is sent again as a fresh attachment with a new file key, as if attached. **Limit:**
the attachment manifest (`YAM1`) has no spare field, and changing it touches `core/`, so a forwarded
photo or file does not carry the "Forwarded" label in phase 1. The forwarded text does.

### Reaction notifications

The engine reports each applied reaction to the screen layer, saying whether it is on a message the
user sent. The notification is raised only for the user's own messages, and never in a muted chat.

## Decisions for the owner

These are product and privacy choices, so the planner doesn't make them. The recommended
option is listed first.

**Reply**
1. What does the reply carry?
   - **(a)** The original's ID plus a short copy of its text (up to 100 characters), so
     the quote still shows if the other phone deleted or never got the original.
   - (b) The ID only. That's smaller, but the quote is blank when the original is missing.

**Reactions**
2. How many reactions per person on one message?
   - **(a)** One, and a new one replaces it (WhatsApp).
   - (b) Several.
3. Does a reaction give a notification?
   - **(a)** Yes for reactions to your own messages, and never in a muted chat.
   - (b) Never.

**Forward**
4. Should a forwarded message say "Forwarded"?
   - **(a)** Yes (WhatsApp).
   - (b) No, it looks like a fresh message. Then forwarding needs no engine change at all
     and can move into a screen-only batch.
5. Forwarding a photo or file:
   - **(a)** Send it again under a new file key (simple, and the same as attaching it
     fresh).
   - (b) Nothing else is planned.

**Edit**
6. How long after sending can you edit?
   - **(a)** 15 minutes (WhatsApp).
   - (b) Any time.
   - (c) 1 hour.
7. What do others see?
   - **(a)** The new text with "Edited".
   - (b) The same, plus a way to see the old text.

**Delete for everyone**
8. Time limit:
   - **(a)** 2 days (WhatsApp).
   - (b) Any time.
   - (c) 1 hour.
9. Who can delete someone else's message in a group? This is a governance question, so it
   has no default:
   - (a) Nobody: only the sender.
   - (b) Admins, and in a collective, anyone.
   - (c) Something else.
10. What the sender sees afterwards:
    - **(a)** "You asked the others' phones to delete this. Yap can't check that they did."
    - It must never claim the message is gone from other phones.

**Mentions**
11. Can a mention get through a muted group?
    - **(a)** Yes (WhatsApp).
    - (b) No.
12. Is there an @everyone?
    - **(a)** No.
    - (b) Admins only.
    - (c) Anyone.

**Disappearing messages** (phase 4; you can answer these later)
13. Who can turn it on?
    - **(a)** Either person in a one-to-one chat, and admins (anyone in a collective) in a
      group.
    - (b) Something else.
14. Timer choices:
    - **(a)** 24 hours, 7 days, 90 days (WhatsApp).
    - (b) Other values.
15. When does the timer start?
    - **(a)** When the message is sent.
    - (b) When it's first seen.
    - Either way, the screen must say that someone can still screenshot or copy a message
      first.

## What stays out

Group 3 (read receipts, typing, last seen, contact sync, online status) is not being
built: owner decision, 2 December 2026.

## Tests for every phase

- **Engine tests:** encode and decode each new kind; refuse bad lengths, unknown kinds and
  trailing bytes; refuse an edit or deletion from someone other than the sender; handle
  out-of-order arrival (reaction before message) and the 7-day drop.
- **Group end-to-end test:** with three members, check that a reply, reaction, edit and
  deletion reach everyone, including a member who catches up later.
- **Android tests:** UI tests for the long-press menu entries, and connected tests on
  `yap_test`.
- **Real phones:** both phones update and exchange each new kind in a one-to-one chat and
  in a group, before the next phase begins.

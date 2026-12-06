# Internet v2, stage 1: held-for-later messages through Tor

**Status: built; confirmed working between two phones by the owner (6 December 2026). Not independently reviewed.**
This is the first piece of [Internet v2](internet-v2.md). It adds no cryptography: messages
are the same sealed envelopes the mesh carries, and the new parts are transport only
(Tor through Arti, and public Nostr relays).

## What it does

When a friend is not nearby, a message also goes to public Nostr relays through Tor. The
friend's Yap collects it from there when it is online. This works without either phone
being online at the same time, and without the owner running a server.

Not in stage 1: the direct route (onion addresses), Google push and UnifiedPush, mesh
phones passing strangers' messages on, and the old relay's removal.

## How it fits the existing code

- The unit is unchanged: one sealed envelope (at most 65,536 bytes) and its 48-byte relay
  key, as returned by the endpoint's `pending` operation. The destination label is in the
  envelope header.
- Incoming envelopes go to the endpoint's existing `receive` operation, which already drops
  duplicates and anything it cannot open. Delivery receipts are envelopes, so they travel
  the same way.
- When a post is stored by at least two relays, the host calls the existing `ack` with the
  relay key, as the old relay did.

## Posting

- Each envelope becomes one Nostr event:
  - kind 4242 (a regular kind with no other meaning; the [survey](../../experiments/arti-nostr/README.md)
    showed the reliable relays accept it);
  - content: the envelope, base64;
  - one tag `["t", <label as 32 hex characters>]`;
  - a NIP-40 `expiration` tag equal to the envelope's own expiry;
  - signed with a fresh random key used once (rust-nostr).
- **Which relays:** a built-in, ordered list of the relays that passed the survey. For each
  label, both phones rank the list by SHA-256(label || relay URL) and use the same order. The
  sender posts to the first three that accept; the collector asks the first five. No list
  needs to be shared or announced.
- Each post uses its own Tor circuit (a new Arti isolation group).

## Collecting

- A new read-only endpoint operation, `expected_labels {since, until}`, returns the labels
  this phone should collect: each contact's incoming label and each group's label, for each
  hour in the range (at most 25 hours back and 1 hour ahead, as `receive` already accepts).
- **Linking (open question 2 in Internet v2), decided for stage 1:** one Tor circuit per
  label, and one label per request. A relay then sees separate, unlinked requests rather
  than one list of a person's labels. Timing can still hint that requests are related; that
  is stated, not solved.
- To keep the number of requests down, a phone asks only for hours it has not already
  collected (`since` filter), so after the first catch-up it asks for the current hour's
  labels and, near the hour, the next.
- Collected events are checked (signature, kind, tag, size), decoded, and passed to
  `receive`.

## When it runs (wake-ups: "Just Yap")

- While Yap is open: collect every 30 seconds and post as soon as `pending` has something.
- In the background: while the existing mesh service is running, every 15 minutes.
- Arti starts when first needed and keeps its directory cache in the app's private storage.

## Settings

- One switch, **Messages over the internet**, on by default, in Network & connections. With
  it off, nothing touches the internet. All security levels allow it (it always goes through
  Tor).
- No relay addresses to type. The old "relay" settings stay hidden until stage 2 removes them.

## Limits stated honestly

- Large envelopes (attachment pieces, about 80 KB as base64) may be refused by some relays;
  stage 1 records refusals and falls back down the relay order.
- Relays can see that some Tor user posted or asked for a label at a given time, and how big
  the event was. They cannot read messages or link labels to people.
- Relays may keep events past their expiry. They stay sealed.
- Battery and data use on real phones are not measured yet.

## Tests

- Rust unit tests: event building and parsing, relay ordering, `expected_labels`.
- A Rust integration test that posts and collects through a local fake relay (no network).
- One manual test against the real relays through Tor (the experiment already does this).
- On two emulators: a message sent with the mesh off arrives through the internet route.
- The owner's real-phone test before anything is called working.

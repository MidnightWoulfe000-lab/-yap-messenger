# Showing how a message travelled

Status: superseded by [mesh-v3.1-route-and-friend-labels.md](mesh-v3.1-route-and-friend-labels.md), which has the full list of changes.

## What the screen does today

Message details has a **Route** row. It can say "Direct, no relays" or "Via N relays". For real messages
it says "Not recorded on this phone yet", because the app's message model has no route information.
Only the labelled design preview shows direct and relayed examples (`MessageRoute.kt`).
The screen must never guess a route for a live message.

## What exists underneath

The message envelope (`core/src/envelope.rs`) has a one-byte hop budget. It starts at `MAX_HOPS` (8) and
each phone that passes a message on reduces it by one (`relay.rs` rejects a message at zero). So a phone
that receives a message can see how much budget is left.

## What would be needed

1. When a message is received, read the remaining hop budget from the envelope header and pass it up
   to the Kotlin layer. This touches `SecureModel.kt` and the native bridge, and possibly the Rust
   `native/` code, all of which are protected.
2. Add an optional field to `ChatMessage` (also protected), for example `hopsLeft: Int?`.
3. `messageRoute()` then turns it into `Direct` (8 left) or `Relayed(8 - left)`. This is the only UI
   change needed.

## Limits to state honestly

- The hop byte is not authenticated (`envelope.rs` excludes it when checking a copy), so any phone on the
  path could change it. The screen should say "reported", not "verified".
- The count only holds if every sender starts at 8. If a sender is re-stamped or starts lower, the count is
  wrong. This needs checking in the relay code.
- Messages **you sent** have no equivalent: you only learn that a nearby phone or relay accepted
  custody. Showing the route of a sent message needs the delivery receipt to carry the hop count back,
  which is a protocol change. It is a separate proposal and needs a security review.
- A hop count says how many phones passed a message on. It does not say who they were, and the screen
  must not suggest it does.

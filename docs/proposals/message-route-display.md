# Showing how a message travelled

This is about the message details screen in Yap: what it says about the route a message took. It is built and in the debug app. It is not independently audited.

A draft with a wider plan, including a hop count for messages you send, is in [mesh-v3.1-route-and-friend-labels.md](mesh-v3.1-route-and-friend-labels.md). What is described here is what the app does.

## What the screen shows

The journey never says who carried a message. The **Route** row shows only how many phones passed it on, or "Direct".

- **Received messages**, one-to-one and group: the starting hops (`MAX_HOPS`, 8, in `core/src/envelope.rs`) minus the hops left when the envelope arrived. "Direct" for 0, otherwise "Passed on by N phones". The label says the number is **as the envelope reports it, not proven**, because the hop count is not covered by the encryption's checks and a carrier could change it.
- **Sent messages:** "Route not known for messages you send".
- **Messages from before the count was kept:** "Not recorded for this message".

A second row, **How it travelled**, appears when the app knows it: nearby, over the internet (through Tor) or direct from phone to phone. It names no device and no relay.

It is built as `hops_left` on each received message (`StoredMessage`, and the group chat entries), read from the envelope header on arrival, with `messageRoute()`, `describe()` and `travelLine()` in `MessageRoute.kt`.

## Limits

- A hop count says how many phones passed a message on. It does not say who they were, and the screen must not suggest it does.
- The screen must never guess a route.
- Showing the hop count for a message you sent would need the delivery receipt to carry it back. That is a protocol change and needs its own security review.

# Mesh v3.1: show how a message travelled, and name friends on the Network screen

**Status: an early draft, now replaced.** The design is in
[mesh v3.1](local-mesh-v3.1-group-envelopes.md), Part 2 (message routes) and Part 3 (friend
names). Read that instead.

The idea was two things on top of the nearby mesh:

- **A. Route on Message details.** "Direct" or "Via N relays", from the hop byte in the envelope
  header. **Partly built:** received messages record it and Message details shows it, as
  reported and not proven. Sent messages don't show it.
- **B. Friend names on Mesh activity.** A live link to a paired friend would show their name.
  **Not built.** It needs a security review first.

Both must keep the rule from [local mesh v2](local-mesh-v2.md): nothing sent to nearby
strangers may be permanent or trackable.

The limits that matter: the hop byte is not authenticated, so a carrier can change it; it counts
the first copy to arrive, not the shortest path; and it never says who passed a message on.

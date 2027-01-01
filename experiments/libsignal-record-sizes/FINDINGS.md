# Why libsignal session records outgrow 512 KiB, and the options

For anyone checking Yap's storage limits. Measured on 28 November 2026. The app took option A below: it refuses to
store a session record over 512 KiB (`endpoint/src/store.rs`). Pinned libsignal `257105c55a7389ca6b1e85185e2769465e6729f1`
(v0.104.0, source at `../.tools/libsignal-v0.104.0/rust/protocol/src`). Measurements are from
`results/record-sizes.md` (desktop, one run, largest seen). Nothing here changes libsignal, and
nothing was written that edits a record.

## 1. Can the app limit or drop archived states without patching libsignal?

**Not through a public libsignal call. Yes by other means.**

What the public API gives (`rust/protocol/src/state/session.rs`, `lib.rs`):
- `SessionRecord::new_fresh()`, `deserialize(&[u8])`, `serialize()`, `archive_current_state()`,
  `has_usable_sender_chain(now)`, `current_pq_state()`.
- **No** call to count, list, trim or drop archived states, and none to drop skipped message keys.
  `previous_sessions` is a private field. The 40-state cap (`ARCHIVED_STATES_MAX_LENGTH`,
  `consts.rs:11`) is applied by libsignal itself when a new state is archived (`session.rs:816`, oldest popped).
- The `proto` module that defines the record is private (`lib.rs:36`, `mod proto;`).

What the app does control: **the `SessionStore` implementation** (`load_session`, `store_session`). Every record
passes through it as bytes. So the app can, without touching libsignal:
- **a.** refuse or abort a transaction whose stored record is over a limit (a check, no edit);
- **b.** replace a record with `SessionRecord::new_fresh()` (delete the session);
- **c.** edit the serialised bytes before storing and hand the edited bytes back to
  `SessionRecord::deserialize`. The record is a protobuf (`RecordStructure` in `proto/storage.proto`: field 1 the
  current state, field 2 repeated bytes for archived states, "sessions at the end are older and will get
  trimmed"). Dropping field-2 entries needs only a field walker over the top level. Dropping skipped keys needs
  one level deeper (`SessionStructure.receiver_chains[].message_keys`). This relies on libsignal's stored format at
  this pinned revision, so it needs test vectors and a recheck on any libsignal change. **I have not written or run it.**

## 2. What makes the record grow (measured)

Caps in libsignal (`consts.rs`): 40 archived states, 5 receiver chains per state, **2,000 kept skipped
message keys per chain** (older ones popped), forward jump up to 25,000 steps. The jump limit does not bound
size, because only the newest 2,000 keys are kept.

| Scenario (receiver side) | Bytes |
| --- | ---: |
| live state, one exchange, no gaps | 635 |
| 40 archived states, each one exchange, **no skipped keys** | 26,035 |
| one state, 1 chain with a 2,000-key gap | 150,659 |
| one state, 5 chains each with a 2,000-key gap (the most one state holds) | 466,627 |
| current + 40 archived, each with 1 gapped chain (the 6.2 MB figure) | 6,179,989 |
| current + 40 archived, each with 5 gapped chains (largest the caps allow, built here) | **19,131,707** |
| per skipped key | about 75 |

So: **skipped message keys are the cause**. Archived states with no gaps are cheap (about 650 bytes each, 26 KB
for 40). A gapped chain costs about 150 KB, and a state is bounded by 5 chains, about 467 KB. Archived states
multiply that by up to 41. Both together reach 19.1 MB; the archive count alone does not.

**Sender-key records are bounded by the caps and fit.** 5 states per distribution ID x 2,000 keys x about 39
bytes = **389,790 bytes**, under 512 KiB, however large a jump the sender makes (libsignal keeps only the newest
2,000). No action is needed for them.

## 3. Worst case under the limits the proposals already set

- **One session per contact identity**, one per (group, member) (storage §3): "one device per person" gives one session
  record per key, so the maximum is per record, not per person.
- **The 2,000-step jump rule** (group §3.6) is written for **sender keys**. It does not bound one-to-one sessions, and it would
  not change the numbers anyway (libsignal keeps 2,000 whatever the jump).
- **Current state alone: at most about 467 KB** (5 chains x 2,000 keys), plus the unacknowledged pre-key message
  (about 2 KB) while one is pending. That is under 512 KiB.
- **Archived states** exist only if the contact (or a group member) sets up a new session over an existing one. I found
  **no stated rule limiting how often a contact can do that**. The 4-a-day per member and 64-an-hour phone-wide
  allowances (group §3.2, §3.11) are written for group set-ups; whether they apply to contact sessions is not
  stated. At 4 a day, 40 archived states take 10 days. Each archived state keeps whatever skipped keys the session had
  when it was replaced, so a hostile contact who first fills a chain with a 2,000-key gap and then re-sets-up can
  make each one about 150 to 467 KB.
- **Worst per session under the proposals as written: 19.1 MB** (measured by building it). One contact, one
  update, 4,954 pages. 128 contacts at that size would be 2.4 GB, over the 2 GB endpoint budget by itself.

## 4. Options and what each costs

Page costs: 133 pages measured for a 512 KiB session update; 1,692 for 6.18 MB and 4,954 for 19.1 MB (measured,
`../sqlcipher-store/results/schema-measurements.md`). Class allowances: essential 320, ordinary 1,024.

| Option | Resulting maximum record | Page cost of one update | What is lost or risked |
| --- | --- | --- | --- |
| **0. Do nothing** (keep "512 KiB" as a wish) | 19.1 MB | 4,954, over both allowances | The stated bound is false; a contact can make its own session, and the phone's budgets, unworkable. Not viable |
| **A. Refuse any operation whose stored record would exceed 512 KiB** (check in the store adapter, abort the transaction) | 512 KiB | about 133 | The message that would grow the record is not committed and not acknowledged, so the sender retries and is refused again: **delivery from that contact stalls** until the session is replaced. A hostile contact only blocks itself, but an honest burst near the limit also stalls |
| **B. Trim archived states when over a limit** (edit field 2 of the serialised record; oldest first) | 512 KiB is always reachable, because the current state alone is at most about 467 KB | about 120 to 133 | **Messages still in flight under an older, replaced session cannot be decrypted** (they were sent before the contact's new set-up). The live session and its skipped keys survive. Needs hand-written protobuf handling, vectors, and a recheck on any libsignal upgrade |
| **C. Trim skipped keys** (edit message keys in each chain, keep the newest N) | N per chain: for N = 200, about 75 KB per state, about 3 MB with 41 states; with B also, under 512 KiB | below 133 | **Late or reordered messages beyond the kept keys are lost** (mesh delay makes that plausible, which is why 2,000 was chosen). Deeper protobuf handling than B |
| **D. Limit set-ups** (per contact per day, extend the group allowance to contact sessions) | with L archived states kept: about (1 + L) x 467 KB. L = 0 fits 512 KiB, L = 1 is 933 KB | scales with L | Does not cap below 512 KiB on its own unless combined with B or a refusal to replace an existing session. An honest re-set-up (a phone restored from a copy) waits until the allowance resets |
| **E. Delete and re-create the session when over the limit** (`SessionRecord::new_fresh()`) | 512 KiB | small | **All of that session is lost**: current chains, skipped keys, in-flight messages in both directions, anything not yet acknowledged. A contact session cannot be re-made without pairing again (storage §3, pairing). A group-member session can be re-made by the catch-up path (group §3.11) without a person |
| **F. Raise the ceiling and the budget to the measured worst case** | 19.1 MB per session | 4,954, so the essential allowance (320) would have to be about 5,000 pages and the ordinary one the same | Not workable inside the 2 GB budget: 128 contacts at the ceiling is 2.4 GB, plus group sessions. Raising only to the 6.2 MB figure is not a bound: 19.1 MB was reached |

Notes on the options:
- **B alone** gives a true 512 KiB bound with the least loss; the loss (in-flight messages under a replaced session) is
  the same loss libsignal already accepts when it pops the 41st archived state.
- **A is the only option that needs no format knowledge**, but it can stall a conversation.
- **C** is the only option that changes what the live session can decrypt.
- Whichever is chosen, a measured bound should be re-run on the pinned libsignal with vectors that build the
  worst case (this experiment's builder does).
- Unmeasured: the trimmed-record sizes in B and C are derived from the measured per-key and per-state sizes, not built.

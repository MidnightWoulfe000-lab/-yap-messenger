# Flare spread simulation (stage 1 experiment)

A desktop simulation of how [Flare](../../docs/proposals/flare-v1.md) flares would spread through a
crowd, used to choose the limits on passing them on. It does not touch the app and has no
dependencies. **Everything here is simulated under the assumptions below. Nothing was measured on a
real phone or radio, or at a real event.**

In short: small crowds work well, and in very large ones most flares only reach people near the
poster. The app has since set both limits to 40 a minute, twice what is suggested at the end of this
page, to be tuned on real phones.

## Reproduce

```
cd experiments/flare-spread-sim
cargo run --release > results.md
```

Fixed seed (`20261220`), so the output is identical on every run. It takes about 80 seconds.
`results.md` is the full output (sections A to E). Delete `target/` afterwards.

## What it models

Rules modelled: a flare ID is never accepted or passed on twice; an
offer/want step means a link never sends a flare the other phone already has (or is already
receiving from someone else); each phone has a **passing-on budget** (flares a minute,
newest first, the rest dropped after 60 seconds waiting; a phone's own posts count against
its budget); each link has an **incoming cap** (flares accepted a minute per link); and a
**reserve** of every link's capacity is kept for messages.

Posting: each posting phone posts about 2 flares a minute (randomly timed), for 5 minutes;
each flare is a 190 KB clip or a 75 KB photo, 50/50. Reach is measured for flares posted
between minute 1 and minute 5, at minute 10. Phones never join or leave. The 20-minute memory is
longer than the 10-minute run, so repeat-checking is exact and expiry is not modelled.

### Assumptions (not measurements)

| Assumption | Value | Where it comes from |
| --- | --- | --- |
| Crowd density | 1 phone per 5 square metres, uniform random | Assumption (a packed crowd) |
| Radio range | 8 m, so about 40 phones in range | Assumption |
| Links per phone | up to 6, chosen at random from phones in range | Assumption; Yap keeps only a few links open |
| Link speed | 70% Bluetooth at 40 KB/s each way, 30% Wi-Fi class at 1 MB/s each way | **Assumptions**, chosen to be plausible, not taken from a test. Bluetooth LE 2M PHY is 2 Mbit/s raw and real throughput is far lower; real Yap links are unmeasured |
| Offers and wants | free and instant | Assumption; offers cost real bytes and time |
| Message traffic | 10% of seconds a burst using 25% of the link, otherwise 2% | Assumption |
| "Squeezed" | flare bytes plus message demand in a second exceed the link | Counted over link-seconds where flares were sent |
| Rogue phone | the phone nearest the centre, ignores its budget, invents 200 190 KB flares a minute | Assumption |
| Nearby messaging itself | not simulated | The sim only checks that a reserve of capacity is left |

Static positions, no radio interference, no retries, no phones being put away: the real
world is worse in all of these, so read the numbers as an optimistic shape, not a forecast.

## Results (simulation)

"Reach" is the share of all phones holding a flare at minute 10. It is bimodal: a flare either
takes off or dies near where it started, so the 10th percentile is often 0%. Cap equals
budget in section A. 30% of each link is reserved for messages. Full tables are in `results.md`.

| Phones | Posting share | Budget a minute | Reach, median | Reach, 10th pct | Flares reaching half the phones | Median seconds to half | MB per phone per minute received |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 50 | 10% | 10 | 100% | 100% | 100% | 9 | 1.30 |
| 50 | 30% | 20 | 100% | 100% | 97% | 10 | 2.89 |
| 50 | 100% | 40 | 96% | 2% | 79% | 19 | 9.69 |
| 500 | 10% | 10 | 0% | 0% | 27% | 59 | 3.13 |
| 500 | 10% | 20 | 43% | 0% | 49% | 47 | 5.60 |
| 500 | 10% | 40 | 97% | 0% | 76% | 47 | 9.54 |
| 500 | 10% | 80 | 98% | 96% | 100% | 17 | 11.68 |
| 500 | 30% | 20 | 0% | 0% | 19% | 77 | 6.92 |
| 500 | 30% | 40 | 23% | 0% | 39% | 97 | 11.23 |
| 5,000 | 10% | 20 | 0% | 0% | 8% | 232 | 6.17 |
| 5,000 | 10% | 40 | 1% | 0% | 8% | 313 | 11.33 |
| 5,000 | 30% | 40 | 0% | 0% | 1% | 312 | 11.88 |
| 5,000 | 100% | 40 | 0% | 0% | 0% | 291 | 12.66 |

Message reserve (500 phones, 30% posting, budget 10): with no reserve, messages would have
been squeezed in 68% of busy link-seconds; 10% reserved, 7.1%; 30% or 50% reserved, 0%
(given the message demand assumed above, so it holds only while message bursts stay below
the reserve).

One rogue phone (500 phones, 10% posting, budget 40, honest flares' median reach):

| Case | Median reach | MB per phone per minute |
| --- | --- | --- |
| No rogue | 97% | 9.54 |
| Rogue, no per-link cap | 86% | 11.66 |
| Rogue, cap 40 | 93% | 10.53 |
| Rogue, cap 20 | 94% | 10.42 |
| Rogue, cap 10 | 94% | 8.12 |
| Rogue, cap 5 | 1% | 4.02 |

## What it says

- **Small crowds are fine.** With 50 phones nearly every flare reaches nearly everyone in
  seconds, at budgets of 10 to 20.
- **Reach is limited by the budget against the number of flares in the air.** A flare keeps
  spreading only if each phone that gets it passes it on often enough to reach more than one
  more phone. When a phone sees far more flares than its budget, most die out close to the
  poster. So Flare can promise "many nearby", not "everyone". At 500 phones with 50
  flares a minute, a budget of 40 is needed for near-complete reach; at 5,000 phones none
  of the tested budgets (up to 80) reached more than a few per cent of the crowd within 5 minutes.
- **Cost rises with budget.** About 5.6 MB per phone per minute at budget 20 and 9.5 at 40
  (roughly 90 and 160 KB/s received, on average), a large radio and battery load that only
  real phones can price.
- **The per-link cap only helped a little here.** One rogue lowered honest reach from 97%
  to 86%; a cap of 10 to 40 a minute recovered it to 93 to 94%. A cap far below the honest
  budget (5 against 40) throttles honest phones too. So the cap should not be lower than the budget.
  A rogue can still cost its neighbourhood something.

## What the model suggests (to be checked on real phones)

- **Budget: 20 flares a minute passed on**, newest first. It halves the load of 40 and
  keeps small and medium crowds working. 40 is the upper value to test on phones if 20
  proves too stingy and battery allows; above that needs measurements.
- **Per-link incoming cap: 20 flares a minute**, equal to the budget, so an honest
  neighbour never hits it and a rogue is limited to what an honest phone could send down
  that link. Never set it below the budget.
- **Keep 30% of every link for messages** (0% squeezed in the model).
- Treat "reach in big crowds is local" as the honest product promise.

Both numbers are model outputs under assumed link speeds and are unvalidated.

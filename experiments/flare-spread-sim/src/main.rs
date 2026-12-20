//! Flare spread simulation (stage 1 experiment, docs/proposals/flare-v1.md).
//! Standalone, no dependencies, fixed seed. Every number it prints is a simulation
//! result under the assumptions in README.md. It says nothing about real phones.

use std::collections::VecDeque;

const SEED: u64 = 20261220;

// ---- Assumptions (see README.md) ----
const DENSITY_M2_PER_PHONE: f64 = 5.0; // one phone per 5 square metres, a packed crowd
const RANGE_M: f64 = 8.0; // short radio range
const MAX_LINKS: usize = 6; // links a phone keeps open
const WIFI_SHARE: f64 = 0.3; // share of links that are Wi-Fi class
const RATE_WIFI: f64 = 1_000_000.0; // bytes a second each way (assumption)
const RATE_BT: f64 = 40_000.0; // bytes a second each way (assumption)
const CLIP_BYTES: u32 = 190_000;
const PHOTO_BYTES: u32 = 75_000;
const POST_PER_MIN: f64 = 2.0;
const POST_END: u32 = 300; // posting stops at 5 minutes
const RUN_END: u32 = 600; // run to 10 minutes so late flares can finish
const MEASURE_FROM: u32 = 60; // measure flares posted from 1 minute on
const MEMORY_S: u32 = 1200; // 20-minute memory: longer than the run, so dedupe is exact
const QUEUE_MAX_AGE: u32 = 60; // a waiting flare older than this is dropped
const ACTIVE_MAX_AGE: u32 = 90; // stop offering a flare after this long
const MSG_BURST_PROB: f64 = 0.10; // message demand model: 10% of seconds a burst
const MSG_BURST_FRAC: f64 = 0.25; // burst uses 25% of link rate
const MSG_IDLE_FRAC: f64 = 0.02; // otherwise 2%
const ROGUE_PER_MIN: f64 = 200.0;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn f(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

#[derive(Clone)]
struct Case {
    n: usize,
    share: f64,
    budget: f64, // flares passed on a minute
    cap: u32,    // flares accepted per link per minute, 0 = no cap
    reserve: f64,
    rogue: bool,
}

struct Dir {
    from: usize,
    to: usize,
    rate: f64,
    cur: Option<(u32, f64)>, // flare id, bytes left
    starts: VecDeque<u32>,   // start times in the last minute (for the cap)
}

struct Result {
    cov_med: f64,
    cov_p10: f64,
    t50_med: f64,
    reach50: f64,
    mb_per_phone_min: f64,
    squeezed: f64,
    flares: usize,
    near_med: f64,
    near_p10: f64,
    component: f64,
}

fn set(v: &mut [u64], i: u32) {
    v[(i / 64) as usize] |= 1 << (i % 64);
}
fn get(v: &[u64], i: u32) -> bool {
    v[(i / 64) as usize] >> (i % 64) & 1 == 1
}
fn clear(v: &mut [u64], i: u32) {
    v[(i / 64) as usize] &= !(1 << (i % 64));
}
fn pct(v: &mut Vec<f64>, p: f64) -> f64 {
    if v.is_empty() {
        return f64::NAN;
    }
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[((v.len() - 1) as f64 * p).round() as usize]
}

fn run(c: &Case) -> Result {
    let n = c.n;
    let mut rng = Rng(SEED ^ (n as u64).wrapping_mul(0x9E3779B97F4A7C15));
    for _ in 0..4 {
        rng.next();
    }
    // Placement: uniform in a square.
    let side = (n as f64 * DENSITY_M2_PER_PHONE).sqrt();
    let pos: Vec<(f64, f64)> = (0..n).map(|_| (rng.f() * side, rng.f() * side)).collect();
    // Candidate pairs within range via a grid.
    let cells = ((side / RANGE_M).ceil() as usize).max(1);
    let mut grid = vec![Vec::new(); cells * cells];
    let cell = |p: (f64, f64)| {
        (
            ((p.0 / RANGE_M) as usize).min(cells - 1),
            ((p.1 / RANGE_M) as usize).min(cells - 1),
        )
    };
    for (i, p) in pos.iter().enumerate() {
        let (cx, cy) = cell(*p);
        grid[cy * cells + cx].push(i);
    }
    let mut pairs = Vec::new();
    for i in 0..n {
        let (cx, cy) = cell(pos[i]);
        for dy in -1i32..=1 {
            for dx in -1i32..=1 {
                let (x, y) = (cx as i32 + dx, cy as i32 + dy);
                if x < 0 || y < 0 || x >= cells as i32 || y >= cells as i32 {
                    continue;
                }
                for &j in &grid[y as usize * cells + x as usize] {
                    if j > i {
                        let d = ((pos[i].0 - pos[j].0).powi(2) + (pos[i].1 - pos[j].1).powi(2)).sqrt();
                        if d <= RANGE_M {
                            pairs.push((i, j));
                        }
                    }
                }
            }
        }
    }
    // Random order, so links are not just nearest neighbours.
    for k in (1..pairs.len()).rev() {
        let j = rng.below(k + 1);
        pairs.swap(k, j);
    }
    let mut deg = vec![0usize; n];
    let mut dirs: Vec<Dir> = Vec::new();
    let mut nbrs: Vec<Vec<usize>> = vec![Vec::new(); n];
    for (a, b) in pairs {
        if deg[a] < MAX_LINKS && deg[b] < MAX_LINKS {
            deg[a] += 1;
            deg[b] += 1;
            nbrs[a].push(b);
            nbrs[b].push(a);
            let rate = if rng.f() < WIFI_SHARE { RATE_WIFI } else { RATE_BT };
            for (f, t) in [(a, b), (b, a)] {
                dirs.push(Dir { from: f, to: t, rate, cur: None, starts: VecDeque::new() });
            }
        }
    }
    // Largest component and hop distance from the rogue (the phone nearest the centre).
    let bfs = |src: usize| {
        let mut d = vec![u32::MAX; n];
        let mut q = VecDeque::new();
        d[src] = 0;
        q.push_back(src);
        while let Some(u) = q.pop_front() {
            for &v in &nbrs[u] {
                if d[v] == u32::MAX {
                    d[v] = d[u] + 1;
                    q.push_back(v);
                }
            }
        }
        d
    };
    let mut best = 0;
    let mut seen = vec![false; n];
    for s in 0..n {
        if !seen[s] {
            let d = bfs(s);
            let mut cnt = 0;
            for i in 0..n {
                if d[i] != u32::MAX {
                    seen[i] = true;
                    cnt += 1;
                }
            }
            best = best.max(cnt);
        }
    }
    let centre = (0..n)
        .min_by(|&a, &b| {
            let f = |i: usize| (pos[i].0 - side / 2.0).powi(2) + (pos[i].1 - side / 2.0).powi(2);
            f(a).partial_cmp(&f(b)).unwrap()
        })
        .unwrap();
    let rogue = if c.rogue { Some(centre) } else { None };
    let dist = bfs(centre);

    // Posters.
    let mut poster = vec![false; n];
    let want = ((n as f64 * c.share).round() as usize).max(1);
    let mut chosen = 0;
    while chosen < want {
        let i = rng.below(n);
        if !poster[i] && Some(i) != rogue {
            poster[i] = true;
            chosen += 1;
        }
    }
    let expected = want as f64 * POST_PER_MIN * POST_END as f64 / 60.0;
    let max_flares = (expected * 1.3) as usize + 300 + if c.rogue { 1500 } else { 0 };
    let words = max_flares / 64 + 1;
    let mut has = vec![vec![0u64; words]; n];
    let mut pending = vec![vec![0u64; words]; n];
    let mut size: Vec<u32> = Vec::new();
    let mut post_t: Vec<u32> = Vec::new();
    let mut honest: Vec<bool> = Vec::new();
    let mut count: Vec<u32> = Vec::new();
    let mut count_near: Vec<u32> = Vec::new();
    let mut t50: Vec<u32> = Vec::new();
    let mut queue: Vec<Vec<(u32, u32)>> = vec![Vec::new(); n]; // (flare, time queued)
    let mut active: Vec<Vec<(u32, u32)>> = vec![Vec::new(); n]; // (flare, time activated)
    let mut tokens = vec![c.budget; n];
    let mut out_dirs: Vec<Vec<usize>> = vec![Vec::new(); n];
    for (k, d) in dirs.iter().enumerate() {
        out_dirs[d.from].push(k);
    }
    let near_total = (0..n).filter(|&i| dist[i] <= 3).count().max(1) as u32;
    let _ = MEMORY_S;

    let mut recv_bytes_window = 0f64;
    let (mut link_secs, mut squeezed, mut at_cap_secs, mut busy_secs) = (0u64, 0u64, 0u64, 0u64);
    let mut rogue_acc = 0.0;
    let new_flare = |p: usize, sz: u32, t: u32, h: bool, has: &mut Vec<Vec<u64>>, count: &mut Vec<u32>,
                         count_near: &mut Vec<u32>, size: &mut Vec<u32>, post_t: &mut Vec<u32>,
                         honest: &mut Vec<bool>, t50: &mut Vec<u32>| -> Option<u32> {
        if size.len() >= max_flares {
            return None;
        }
        let id = size.len() as u32;
        size.push(sz);
        post_t.push(t);
        honest.push(h);
        count.push(1);
        count_near.push(if dist[p] <= 3 { 1 } else { 0 });
        t50.push(if n <= 2 { t } else { u32::MAX });
        set(&mut has[p], id);
        Some(id)
    };

    for t in 0..RUN_END {
        // 1. Posting.
        if t < POST_END {
            for p in 0..n {
                if poster[p] && rng.f() < POST_PER_MIN / 60.0 {
                    let sz = if rng.f() < 0.5 { CLIP_BYTES } else { PHOTO_BYTES };
                    if let Some(id) = new_flare(p, sz, t, true, &mut has, &mut count, &mut count_near, &mut size,
                                                &mut post_t, &mut honest, &mut t50) {
                        queue[p].push((id, t));
                    }
                }
            }
            if let Some(r) = rogue {
                rogue_acc += ROGUE_PER_MIN / 60.0;
                while rogue_acc >= 1.0 {
                    rogue_acc -= 1.0;
                    if let Some(id) = new_flare(r, CLIP_BYTES, t, false, &mut has, &mut count, &mut count_near,
                                                &mut size, &mut post_t, &mut honest, &mut t50) {
                        queue[r].push((id, t));
                    }
                }
            }
        }
        // 2. Budget: promote the newest waiting flares to "passing on".
        for p in 0..n {
            if Some(p) == rogue {
                let q = std::mem::take(&mut queue[p]);
                for (id, _) in q {
                    active[p].push((id, t));
                }
            } else {
                tokens[p] = (tokens[p] + c.budget / 60.0).min(c.budget);
                queue[p].retain(|&(_, qt)| t - qt <= QUEUE_MAX_AGE);
                while tokens[p] >= 1.0 {
                    match queue[p].pop() {
                        Some((id, _)) => {
                            active[p].push((id, t));
                            tokens[p] -= 1.0;
                        }
                        None => break,
                    }
                }
            }
            active[p].retain(|&(_, at)| t - at <= ACTIVE_MAX_AGE);
        }
        // 3. Transfers, one second.
        for k in 0..dirs.len() {
            let (a, b, rate) = (dirs[k].from, dirs[k].to, dirs[k].rate);
            if dirs[k].cur.is_none() && active[a].is_empty() {
                continue;
            }
            let allowed = rate * (1.0 - if Some(a) == rogue { 0.0 } else { c.reserve });
            let mut budget = allowed;
            let mut sent = 0.0;
            loop {
                if dirs[k].cur.is_none() {
                    // find the next flare b lacks, newest first
                    while let Some(&f) = dirs[k].starts.front() {
                        if t >= f + 60 {
                            dirs[k].starts.pop_front();
                        } else {
                            break;
                        }
                    }
                    let capped = c.cap > 0 && dirs[k].starts.len() as u32 >= c.cap;
                    if capped {
                        at_cap_secs += 1;
                        break;
                    }
                    let mut pick = None;
                    for &(f, _) in active[a].iter().rev() {
                        if !get(&has[b], f) && !get(&pending[b], f) {
                            pick = Some(f);
                            break;
                        }
                    }
                    match pick {
                        Some(f) => {
                            set(&mut pending[b], f);
                            dirs[k].starts.push_back(t);
                            dirs[k].cur = Some((f, size[f as usize] as f64));
                        }
                        None => break,
                    }
                }
                let (f, left) = dirs[k].cur.unwrap();
                let take = left.min(budget);
                budget -= take;
                sent += take;
                if t >= MEASURE_FROM && t < POST_END {
                    recv_bytes_window += take;
                }
                if take >= left {
                    dirs[k].cur = None;
                    clear(&mut pending[b], f);
                    set(&mut has[b], f);
                    let fi = f as usize;
                    count[fi] += 1;
                    if dist[b] <= 3 {
                        count_near[fi] += 1;
                    }
                    if count[fi] as usize * 2 >= n && t50[fi] == u32::MAX {
                        t50[fi] = t + 1;
                    }
                    if Some(b) != rogue {
                        queue[b].push((f, t));
                    }
                    if budget < 1.0 {
                        break;
                    }
                } else {
                    dirs[k].cur = Some((f, left - take));
                    break;
                }
            }
            if sent > 0.0 {
                busy_secs += 1;
                // Message demand on this link this second, against what is left.
                let d = rate * if rng.f() < MSG_BURST_PROB { MSG_BURST_FRAC } else { MSG_IDLE_FRAC };
                if sent + d > rate {
                    squeezed += 1;
                }
            }
            link_secs += 1;
        }
    }
    let _ = link_secs;
    // Collect.
    let mut cov = Vec::new();
    let mut near = Vec::new();
    let mut t50s = Vec::new();
    let mut reached = 0usize;
    let mut total = 0usize;
    for i in 0..size.len() {
        if !honest[i] || post_t[i] < MEASURE_FROM || post_t[i] >= POST_END {
            continue;
        }
        total += 1;
        cov.push(count[i] as f64 / n as f64);
        near.push(count_near[i] as f64 / near_total as f64);
        if t50[i] != u32::MAX {
            reached += 1;
            t50s.push((t50[i] - post_t[i]) as f64);
        }
    }
    let minutes = (POST_END - MEASURE_FROM) as f64 / 60.0;
    Result {
        cov_med: pct(&mut cov.clone(), 0.5),
        cov_p10: pct(&mut cov, 0.1),
        t50_med: pct(&mut t50s, 0.5),
        reach50: if total > 0 { reached as f64 / total as f64 } else { f64::NAN },
        mb_per_phone_min: recv_bytes_window / n as f64 / minutes / 1e6,
        squeezed: if busy_secs > 0 { squeezed as f64 / busy_secs as f64 } else { 0.0 },
        flares: total,
        near_med: pct(&mut near.clone(), 0.5),
        near_p10: pct(&mut near, 0.1),
        component: best as f64 / n as f64,
    }
}

fn main() {
    println!("# Flare spread simulation results (simulation, seed {})\n", SEED);
    println!("All figures are simulation output under the assumptions in README.md.\n");
    println!("## A. Crowd size, posting share and passing-on budget (cap = budget a minute per link, 30% reserved for messages)\n");
    println!("| Phones | Posting share | Budget/min | Flares measured | Reach, median | Reach, 10th pct | Flares reaching half | Median s to half | MB/phone/min | Busy link-secs where messages would be squeezed |");
    println!("| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |");
    for &n in &[50usize, 500, 5000] {
        for &share in &[0.1, 0.3, 1.0] {
            for &b in &[5.0, 10.0, 20.0, 40.0] {
                let r = run(&Case { n, share, budget: b, cap: b as u32, reserve: 0.3, rogue: false });
                println!(
                    "| {} | {:.0}% | {} | {} | {:.0}% | {:.0}% | {:.0}% | {:.0} | {:.2} | {:.1}% |",
                    n, share * 100.0, b, r.flares, r.cov_med * 100.0, r.cov_p10 * 100.0,
                    r.reach50 * 100.0, r.t50_med, r.mb_per_phone_min, r.squeezed * 100.0
                );
            }
        }
    }
    println!("\n## B. Message reserve (500 phones, 30% posting, budget 10, cap 10)\n");
    println!("| Reserved for messages | Reach, median | Reach, 10th pct | MB/phone/min | Busy link-secs where messages would be squeezed |");
    println!("| --- | --- | --- | --- | --- |");
    for &res in &[0.0, 0.1, 0.3, 0.5] {
        let r = run(&Case { n: 500, share: 0.3, budget: 10.0, cap: 10, reserve: res, rogue: false });
        println!("| {:.0}% | {:.0}% | {:.0}% | {:.2} | {:.1}% |", res * 100.0, r.cov_med * 100.0,
                 r.cov_p10 * 100.0, r.mb_per_phone_min, r.squeezed * 100.0);
    }
    println!("\n## C. One rogue phone (500 phones, 10% posting, budget 40), invents {} flares a minute", ROGUE_PER_MIN);
    println!("\nReach is for honest flares only. 'Within 3 hops' is the phones near the rogue.\n");
    println!("| Case | Reach, median | Reach, 10th pct | Within 3 hops, median | Within 3 hops, 10th pct | MB/phone/min |");
    println!("| --- | --- | --- | --- | --- | --- |");
    let cases = [
        ("No rogue, cap 40", false, 40u32),
        ("Rogue, no per-link cap", true, 0),
        ("Rogue, cap 40 a minute", true, 40),
        ("Rogue, cap 20 a minute", true, 20),
        ("Rogue, cap 10 a minute", true, 10),
        ("Rogue, cap 5 a minute", true, 5),
    ];
    for (name, rogue, cap) in cases {
        let r = run(&Case { n: 500, share: 0.1, budget: 40.0, cap, reserve: 0.3, rogue });
        println!("| {} | {:.0}% | {:.0}% | {:.0}% | {:.0}% | {:.2} |", name, r.cov_med * 100.0, r.cov_p10 * 100.0,
                 r.near_med * 100.0, r.near_p10 * 100.0, r.mb_per_phone_min);
    }
    println!("\n## E. Larger budgets (cap = budget, 30% reserved)\n");
    println!("| Phones | Posting share | Budget/min | Reach, median | Reach, 10th pct | Flares reaching half | Median s to half | MB/phone/min | Squeezed |");
    println!("| --- | --- | --- | --- | --- | --- | --- | --- | --- |");
    for &(n, share) in &[(500usize, 0.1), (500, 0.3), (5000, 0.1)] {
        for &b in &[60.0, 80.0] {
            let r = run(&Case { n, share, budget: b, cap: b as u32, reserve: 0.3, rogue: false });
            println!("| {} | {:.0}% | {} | {:.0}% | {:.0}% | {:.0}% | {:.0} | {:.2} | {:.1}% |", n, share * 100.0, b,
                     r.cov_med * 100.0, r.cov_p10 * 100.0, r.reach50 * 100.0, r.t50_med, r.mb_per_phone_min, r.squeezed * 100.0);
        }
    }
    println!("\n## D. Network built for each size\n");
    println!("| Phones | Share of phones in the largest connected group |");
    println!("| --- | --- |");
    for &n in &[50usize, 500, 5000] {
        let r = run(&Case { n, share: 0.1, budget: 10.0, cap: 10, reserve: 0.3, rogue: false });
        println!("| {} | {:.0}% |", n, r.component * 100.0);
    }
}

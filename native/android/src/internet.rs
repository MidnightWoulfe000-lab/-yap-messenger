//! Internet v2 stage 1 operations (docs/proposals/internet-v2-stage1.md): sealed envelopes held
//! on public Nostr relays, reached through Tor. These calls never touch the endpoint database
//! and take none of its locks, so a slow network cannot hold up a message being written. The
//! host calls them from a background thread, never the main thread.
//!
//! * `internet_post {path, bytes}` gives `{stored, tried, failures, stored_hosts, refused}`;
//!   `refused` is `[{host, kind}]`, kind being `rate-limited`, `too-large`, `blocked`, `invalid` or
//!   `other`.
//! * `internet_collect {path, labels:[{label, since}]}` gives `{results:[{label, answered,
//!   answered_hosts, count}], envelopes:[bytes]}`; `label` is 32 hex characters and `since` is in seconds.
//!
//! Stage 2 (docs/proposals/internet-v2-stage2.md):
//! * `internet_push {path, url}` sends an empty HTTPS POST through Tor and gives `{status}`.
//! * `internet_direct_send {path, address, bytes}` hands one envelope to a friend's onion service
//!   and gives `{taken}` (and `reason` when it could not).
//! * `internet_onion_start {path, nickname}` hosts an onion service (same nickname, same address)
//!   and gives `{address}`; `internet_onion_stop {path}` stops it.
//! * `internet_onion_pull {path, wait_ms}` gives `{envelopes:[{id, bytes}]}` received by the
//!   service; the host calls `receive` and answers each with `internet_onion_verdict {path, id,
//!   taken}`, which is what the sending phone is told.
//!
//! * `internet_onion_wait {path, wait_ms}` waits (up to a minute) for Tor to report the onion
//!   service published and gives `{published, reason}`; the host announces the address only then.
//! * `internet_direct_warm {path, address}` connects to a friend's onion service and sends a
//!   keep-alive frame, so the circuit and descriptor are ready for a later hand-over; gives `{warm}`.
//!
//! Built-in wake-ups:
//! * `internet_listen {path, url, since, wait_ms}` listens to this phone's own ntfy topic through
//!   Tor for up to `wait_ms` (at most 10 minutes) and gives `{message: bool, id}`; `since` is a
//!   unix time in seconds or a message id.
//!
//! Speed (docs/proposals/internet-v2-stage2.md, "Speed"):
//! * `internet_ready {path}` starts Tor now and gives `{ready, ms}`, so a send never waits for it.
//! * `internet_warm {path, labels:[hex]}` opens the relay connections a post to each label would
//!   use, on that label's own circuit group, and gives `{opened, ms}`. They close after 60 s idle.
//! * `internet_post_start {path, bytes}` posts in the background and gives `{id}`;
//!   `internet_post_wait {path, id, target, wait_ms}` waits until `target` relays have stored it (or
//!   the post is over) and gives `{stored, tried, finished, error, stored_hosts, ready_ms, first_ms, second_ms}`.
//!   `stored_hosts` names the relays (hosts only, no label or content). `internet_post` is the
//!   same in one blocking call.
//!
//! Live subscriptions (docs/proposals/internet-v2-stage2.md, "Speed"): relay requests that stay
//! open after the stored envelopes, so new ones arrive at once. Each label keeps its own circuit
//! group for all of its relays, as `internet_collect` does.
//! * `internet_live_start {path, labels:[{label, since}]}` gives `{id}` at once (Tor and the relays
//!   are reached in the background); at most four are open, the oldest is closed for a fifth.
//! * `internet_live_poll {path, id, wait_ms}` waits (up to 5 s) for at least one envelope and gives
//!   `{envelopes:[bytes], results:[{label, answered_hosts}], open}`; `answered_hosts` are the relays
//!   that have sent end-of-stored-events for that label so far.
//! * `internet_live_update {path, id, labels:[{label, since}]}` makes the subscribed labels exactly
//!   these; `internet_live_stop {path, id}` closes everything.
//!
//! Relay health (docs/proposals/internet-v2-stage2.md, "Relay health and onion relays"):
//! * `internet_relay_health {path}` gives `{relays:[{host, ok, refused, timeouts, connect_failed,
//!   last_reason, unhealthy_until_ms}]}` for every relay this phone has used since Yap started;
//!   `unhealthy_until_ms` is unix milliseconds, 0 when the relay is not backed off. Also in
//!   `internet_post_wait`: `refused:[{host, kind}]`.
//! * `internet_onion_probe {path}` gives `{probed:[{host, scheme}]}`: it tries `ws://` then
//!   `wss://` on the onion address of each relay that lists one and is due (at most once per
//!   back-off period), and `scheme` is `"ws"`, `"wss"` or null. Only a completed probe makes the
//!   onion route preferred for real traffic. The host calls it in the background, never in a send.
//!
//! `path` is the directory for Arti's state and cache. Arti starts on the first call.
use anyhow::{ensure, Result};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, VecDeque},
    path::PathBuf,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, LazyLock, Mutex, OnceLock,
    },
    time::{Duration, Instant},
};
use yap_core::envelope::Envelope;
use yap_endpoint::bytes;
use yap_internet::{direct, event::parse_hex_label, Client, PostProgress, TorConnector};

/// Network work has its own threads, apart from everything else in the library.
static RUNTIME: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
static CLIENT: OnceLock<Client<TorConnector>> = OnceLock::new();

/// Waiting for Tor to start (up to 150 s) and then posting to a few relays.
const POST_LIMIT: Duration = Duration::from_secs(240);
const COLLECT_LIMIT: Duration = Duration::from_secs(240);
/// Most labels one call may ask for; the host asks in smaller batches.
const MAX_LABELS: usize = 64;
/// A wake-up POST: building the circuit, TLS and the answer.
const PUSH_LIMIT: Duration = Duration::from_secs(60);
/// Direct hand-over: reaching the other phone's onion service, then its answer.
/// Real-Tor connects have taken 4 s to over two minutes, and run on a background thread.
const DIRECT_CONNECT: Duration = Duration::from_secs(60);
const DIRECT_HANDOVER: Duration = Duration::from_secs(15);
/// Starting an onion service (Tor must be running first).
const ONION_START_LIMIT: Duration = Duration::from_secs(240);

/// Starting Tor ahead of the first post.
const READY_LIMIT: Duration = Duration::from_secs(170);
/// Most labels one live subscription may hold, and most subscriptions open at once.
const MAX_LIVE_LABELS: usize = 32;
const MAX_LIVE: usize = 4;
/// The longest one live poll waits.
const LIVE_POLL_MAX_MS: u64 = 5_000;
/// Probing relays' onion addresses (two tries of a few seconds each per relay).
const ONION_PROBE_LIMIT: Duration = Duration::from_secs(60);
/// Opening a label's relay connections ahead of a post.
const WARM_LIMIT: Duration = Duration::from_secs(40);

/// How a background post is going (see `internet_post_start`).
#[derive(Clone, Default)]
struct JobState {
    progress: PostProgress,
    error: Option<String>,
}

impl JobState {
    fn finished(&self) -> bool {
        self.progress.finished || self.error.is_some()
    }
}

static JOBS: LazyLock<Mutex<HashMap<u64, tokio::sync::watch::Receiver<JobState>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
static NEXT_JOB: AtomicU64 = AtomicU64::new(1);

type Live = Arc<yap_internet::LiveSubscription<TorConnector>>;
static LIVE: LazyLock<Mutex<Vec<(u64, Live)>>> = LazyLock::new(|| Mutex::new(Vec::new()));

fn live_labels(args: &Value) -> Result<Vec<([u8; 16], u64)>> {
    let labels = args["labels"]
        .as_array()
        .ok_or_else(|| anyhow::anyhow!("labels missing"))?;
    ensure!(labels.len() <= MAX_LIVE_LABELS, "too many labels");
    labels
        .iter()
        .map(|item| {
            let label = item["label"]
                .as_str()
                .and_then(parse_hex_label)
                .ok_or_else(|| anyhow::anyhow!("invalid label"))?;
            Ok((label, item["since"].as_u64().unwrap_or(0)))
        })
        .collect()
}

fn live_find(args: &Value) -> Result<Live> {
    let id = args["id"]
        .as_u64()
        .ok_or_else(|| anyhow::anyhow!("id missing"))?;
    LIVE.lock()
        .unwrap_or_else(|p| p.into_inner())
        .iter()
        .find(|(i, _)| *i == id)
        .map(|(_, live)| live.clone())
        .ok_or_else(|| anyhow::anyhow!("unknown live subscription"))
}

/// `[{host, kind}]` for the relays that refused a post.
fn refused_json(refused: &[yap_internet::Refusal]) -> Vec<Value> {
    refused
        .iter()
        .map(|r| json!({"host":r.host,"kind":r.kind}))
        .collect()
}

fn runtime() -> Result<&'static tokio::runtime::Runtime> {
    if let Some(runtime) = RUNTIME.get() {
        return Ok(runtime);
    }
    let built = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(3)
        .thread_name("yap-internet")
        .enable_all()
        .build()?;
    Ok(RUNTIME.get_or_init(|| built))
}

fn client(path: &str) -> Result<&'static Client<TorConnector>> {
    if let Some(client) = CLIENT.get() {
        return Ok(client);
    }
    let built = yap_internet::tor_client(PathBuf::from(path)).map_err(|e| anyhow::anyhow!(e))?;
    Ok(CLIENT.get_or_init(|| built))
}

pub fn call(op: &str, args: &Value, now: u64, check_path: fn(&str) -> Result<()>) -> Result<Value> {
    let path = args["path"]
        .as_str()
        .ok_or_else(|| anyhow::anyhow!("internet path missing"))?;
    check_path(path)?;
    let runtime = runtime()?;
    let client = client(path)?;
    let data = match op {
        "internet_post" => {
            let raw = bytes::decode(
                args["bytes"]
                    .as_str()
                    .ok_or_else(|| anyhow::anyhow!("envelope missing"))?,
                65_536,
            )?;
            let header = Envelope::decode(&raw)
                .map_err(|e| anyhow::anyhow!("not an envelope: {e:?}"))?
                .header();
            ensure!(header.expires_ms > now, "envelope has expired");
            let report = runtime.block_on(async {
                tokio::time::timeout(
                    POST_LIMIT,
                    client.post(&raw, &header.destination, header.expires_ms),
                )
                .await
            });
            let report = match report {
                Ok(report) => report.map_err(|e| anyhow::anyhow!(e))?,
                Err(_) => anyhow::bail!("posting timed out"),
            };
            json!({"stored":report.stored,"tried":report.tried,"failures":report.failures,
                "stored_hosts":report.stored_hosts,"refused":refused_json(&report.refused),
                "ready_ms":report.ready_ms,"first_ms":report.first_ms,"second_ms":report.second_ms})
        }
        "internet_ready" => {
            // Starts Tor (or confirms it is running) so a later post never waits for it.
            let started = Instant::now();
            let ready =
                runtime.block_on(async { tokio::time::timeout(READY_LIMIT, client.ready()).await });
            match ready {
                Ok(Ok(())) => json!({"ready":true,"ms":started.elapsed().as_millis() as u64}),
                Ok(Err(reason)) => json!({"ready":false,"reason":reason}),
                Err(_) => json!({"ready":false,"reason":"tor did not start in time"}),
            }
        }
        "internet_warm" => {
            // Opens the relay connections a post to each label would use, on that label's own
            // circuit group. Never more than four labels at a time.
            let labels = args["labels"]
                .as_array()
                .ok_or_else(|| anyhow::anyhow!("labels missing"))?;
            ensure!(labels.len() <= 4, "too many labels");
            let started = Instant::now();
            let mut opened = 0usize;
            for item in labels {
                let label = item
                    .as_str()
                    .and_then(parse_hex_label)
                    .ok_or_else(|| anyhow::anyhow!("invalid label"))?;
                let one = runtime.block_on(async {
                    tokio::time::timeout(WARM_LIMIT, client.warm(&label)).await
                });
                match one {
                    Ok(Ok(n)) => opened += n,
                    Ok(Err(e)) => anyhow::bail!(e),
                    Err(_) => anyhow::bail!("warming timed out"),
                }
            }
            json!({"opened":opened,"ms":started.elapsed().as_millis() as u64})
        }
        "internet_post_start" => {
            // Starts posting in the background and gives an id; `internet_post_wait` follows it.
            let raw = bytes::decode(
                args["bytes"]
                    .as_str()
                    .ok_or_else(|| anyhow::anyhow!("envelope missing"))?,
                65_536,
            )?;
            let header = Envelope::decode(&raw)
                .map_err(|e| anyhow::anyhow!("not an envelope: {e:?}"))?
                .header();
            ensure!(header.expires_ms > now, "envelope has expired");
            let (tx, rx) = tokio::sync::watch::channel(JobState::default());
            let tx = Arc::new(tx);
            let id = NEXT_JOB.fetch_add(1, Ordering::Relaxed);
            {
                let mut jobs = JOBS.lock().unwrap_or_else(|p| p.into_inner());
                if jobs.len() >= 64 {
                    jobs.retain(|_, rx| !rx.borrow().finished());
                }
                ensure!(jobs.len() < 64, "too many posts in flight");
                jobs.insert(id, rx);
            }
            let observer: yap_internet::Observer = {
                let tx = tx.clone();
                Arc::new(move |p| {
                    tx.send_modify(|s| s.progress = p);
                })
            };
            let label = header.destination;
            let expires = header.expires_ms;
            runtime.spawn(async move {
                let outcome = tokio::time::timeout(
                    POST_LIMIT,
                    client.post_early(&raw, &label, expires, observer),
                )
                .await;
                let error = match outcome {
                    Ok(Ok(_)) => None,
                    Ok(Err(e)) => Some(e),
                    Err(_) => Some("posting timed out".to_owned()),
                };
                tx.send_modify(|s| s.error = error);
            });
            json!({"id":id})
        }
        "internet_post_wait" => {
            // Waits (up to `wait_ms`) until `target` relays have stored the envelope, or the post
            // is over, and says how it stands. Numbers only: no relay names.
            let id = args["id"]
                .as_u64()
                .ok_or_else(|| anyhow::anyhow!("id missing"))?;
            let target = args["target"].as_u64().unwrap_or(2) as usize;
            let wait =
                Duration::from_millis(args["wait_ms"].as_u64().unwrap_or(30_000).min(300_000));
            let mut rx = JOBS
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .get(&id)
                .cloned()
                .ok_or_else(|| anyhow::anyhow!("unknown post"))?;
            let _ = runtime.block_on(async {
                tokio::time::timeout(
                    wait,
                    rx.wait_for(|s| {
                        s.error.is_some() || s.finished() || s.progress.stored >= target
                    }),
                )
                .await
            });
            let state = rx.borrow().clone();
            if state.finished() {
                JOBS.lock().unwrap_or_else(|p| p.into_inner()).remove(&id);
            }
            json!({"stored":state.progress.stored,"tried":state.progress.tried,
                "finished":state.finished(),"error":state.error,
                "stored_hosts":state.progress.stored_hosts,
                "refused":refused_json(&state.progress.refused),
                "ready_ms":state.progress.ready_ms,"first_ms":state.progress.first_ms,
                "second_ms":state.progress.second_ms})
        }
        "internet_relay_health" => {
            // What this phone has seen of each relay since Yap started (memory only): hosts,
            // counts and the relay's own reason text, never a label or message content.
            let relays: Vec<Value> = client
                .health()
                .snapshot()
                .into_iter()
                .map(|(host, h)| {
                    json!({"host":host,"ok":h.ok,"refused":h.refused,"timeouts":h.timeouts,
                        "connect_failed":h.connect_failed,"last_reason":h.last_reason,
                        "unhealthy_until_ms":h.unhealthy_until_ms})
                })
                .collect();
            json!({"relays":relays})
        }
        "internet_onion_probe" => {
            // Background only: tries the onion address of each relay that lists one and is due
            // (at most once per back-off). Real posts and collects never wait for it. Gives the
            // relays probed now, with the scheme that worked (null when none did).
            let probed = runtime.block_on(async {
                tokio::time::timeout(ONION_PROBE_LIMIT, client.probe_onions()).await
            });
            let probed = match probed {
                Ok(probed) => probed.map_err(|e| anyhow::anyhow!(e))?,
                Err(_) => anyhow::bail!("probing timed out"),
            };
            let list: Vec<Value> = probed
                .iter()
                .map(|p| json!({"host":p.host,"scheme":p.works}))
                .collect();
            json!({"probed":list})
        }
        "internet_collect" => {
            let labels = args["labels"]
                .as_array()
                .ok_or_else(|| anyhow::anyhow!("labels missing"))?;
            ensure!(labels.len() <= MAX_LABELS, "too many labels");
            let wanted: Vec<([u8; 16], u64)> = labels
                .iter()
                .map(|item| {
                    let label = item["label"]
                        .as_str()
                        .and_then(parse_hex_label)
                        .ok_or_else(|| anyhow::anyhow!("invalid label"))?;
                    Ok((label, item["since"].as_u64().unwrap_or(0)))
                })
                .collect::<Result<_>>()?;
            let results = runtime.block_on(async {
                tokio::time::timeout(COLLECT_LIMIT, client.collect(&wanted)).await
            });
            let results = match results {
                Ok(results) => results.map_err(|e| anyhow::anyhow!(e))?,
                Err(_) => anyhow::bail!("collecting timed out"),
            };
            let mut envelopes = Vec::new();
            let summary: Vec<Value> = results
                .iter()
                .map(|r| {
                    envelopes.extend(r.envelopes.iter().map(|e| bytes::encode(e)));
                    json!({"label":bytes::hex(&r.label),"answered":r.answered,"answered_hosts":r.answered_hosts,"count":r.envelopes.len()})
                })
                .collect();
            json!({"results":summary,"envelopes":envelopes})
        }
        "internet_live_start" => {
            let wanted = live_labels(args)?;
            let live: Live = {
                let _inside = runtime.enter();
                Arc::new(client.live_start(&wanted))
            };
            let id = NEXT_JOB.fetch_add(1, Ordering::Relaxed);
            let mut open = LIVE.lock().unwrap_or_else(|p| p.into_inner());
            if open.len() >= MAX_LIVE {
                // The oldest is closed (dropping the last handle stops it).
                open.remove(0).1.stop();
            }
            open.push((id, live));
            json!({"id":id})
        }
        "internet_live_poll" => {
            let live = live_find(args)?;
            let wait = Duration::from_millis(
                args["wait_ms"]
                    .as_u64()
                    .unwrap_or(LIVE_POLL_MAX_MS)
                    .min(LIVE_POLL_MAX_MS),
            );
            let polled = runtime.block_on(live.poll(wait));
            let results: Vec<Value> = polled
                .results
                .iter()
                .map(|r| json!({"label":bytes::hex(&r.label),"answered_hosts":r.answered_hosts}))
                .collect();
            let envelopes: Vec<String> =
                polled.envelopes.iter().map(|e| bytes::encode(e)).collect();
            json!({"envelopes":envelopes,"results":results,"open":polled.open})
        }
        "internet_live_update" => {
            let live = live_find(args)?;
            live.update(&live_labels(args)?);
            json!({})
        }
        "internet_live_stop" => {
            let id = args["id"]
                .as_u64()
                .ok_or_else(|| anyhow::anyhow!("id missing"))?;
            let mut open = LIVE.lock().unwrap_or_else(|p| p.into_inner());
            if let Some(at) = open.iter().position(|(i, _)| *i == id) {
                open.remove(at).1.stop();
            }
            json!({})
        }
        "internet_push" => {
            let url = args["url"]
                .as_str()
                .ok_or_else(|| anyhow::anyhow!("push address missing"))?;
            // Errors never carry the address.
            let status = runtime
                .block_on(yap_internet::push::post_empty(
                    client.connector().as_ref(),
                    url,
                    PUSH_LIMIT,
                ))
                .map_err(|e| anyhow::anyhow!(e))?;
            json!({"status":status})
        }
        "internet_listen" => {
            let url = args["url"]
                .as_str()
                .ok_or_else(|| anyhow::anyhow!("push address missing"))?;
            let since = args["since"]
                .as_str()
                .ok_or_else(|| anyhow::anyhow!("since missing"))?;
            let wait = args["wait_ms"]
                .as_u64()
                .unwrap_or(60_000)
                .clamp(1_000, 600_000);
            // Errors never carry the address.
            let got = runtime
                .block_on(yap_internet::push::listen_once(
                    client.connector().as_ref(),
                    url,
                    since,
                    Duration::from_millis(wait),
                ))
                .map_err(|e| anyhow::anyhow!(e))?;
            match got {
                Some(id) => json!({"message":true,"id":id}),
                None => json!({"message":false}),
            }
        }
        "internet_direct_send" => {
            let address = args["address"]
                .as_str()
                .ok_or_else(|| anyhow::anyhow!("onion address missing"))?;
            ensure!(
                address.len() == 62 && address.ends_with(".onion"),
                "onion address is not valid"
            );
            let raw = bytes::decode(
                args["bytes"]
                    .as_str()
                    .ok_or_else(|| anyhow::anyhow!("envelope missing"))?,
                65_536,
            )?;
            let target = yap_internet::relays::Address {
                host: address.to_owned(),
                port: direct::PORT,
                tls: false,
            };
            let outcome = runtime.block_on(direct::send(
                client.connector().as_ref(),
                &target,
                &raw,
                DIRECT_CONNECT,
                DIRECT_HANDOVER,
            ));
            match outcome {
                Ok(taken) => json!({"taken":taken}),
                Err(reason) => json!({"taken":false,"reason":reason}),
            }
        }
        "internet_onion_start" => {
            let nickname = args["nickname"]
                .as_str()
                .ok_or_else(|| anyhow::anyhow!("nickname missing"))?;
            ensure!(
                !nickname.is_empty()
                    && nickname.len() <= 40
                    && nickname
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-'),
                "nickname is not valid"
            );
            let address = runtime.block_on(onion_start(runtime, client, nickname))?;
            json!({"address":address})
        }
        "internet_onion_wait" => {
            let wait = Duration::from_millis(args["wait_ms"].as_u64().unwrap_or(0).min(60_000));
            let host = ONION
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .as_ref()
                .map(|o| o.host.clone());
            let Some(host) = host else {
                anyhow::bail!("onion service is not running");
            };
            match runtime.block_on(host.wait_published(wait)) {
                Ok(()) => json!({"published":true}),
                Err(reason) => json!({"published":false,"reason":reason}),
            }
        }
        "internet_direct_warm" => {
            let address = args["address"]
                .as_str()
                .ok_or_else(|| anyhow::anyhow!("onion address missing"))?;
            ensure!(
                address.len() == 62 && address.ends_with(".onion"),
                "onion address is not valid"
            );
            let target = yap_internet::relays::Address {
                host: address.to_owned(),
                port: direct::PORT,
                tls: false,
            };
            let hold =
                Duration::from_millis(args["hold_ms"].as_u64().unwrap_or(20_000).min(60_000));
            match runtime.block_on(direct::warm(
                client.connector().as_ref(),
                &target,
                DIRECT_CONNECT,
            )) {
                Ok(mut stream) => {
                    // The connection stays open for `hold`, then is closed.
                    runtime.spawn(async move {
                        use tokio::io::AsyncWriteExt;
                        tokio::time::sleep(hold).await;
                        let _ = stream.shutdown().await;
                    });
                    json!({"warm":true})
                }
                Err(reason) => json!({"warm":false,"reason":reason}),
            }
        }
        "internet_onion_stop" => {
            *ONION.lock().unwrap_or_else(|p| p.into_inner()) = None;
            json!({})
        }
        "internet_onion_pull" => {
            let wait = args["wait_ms"].as_u64().unwrap_or(0).min(5_000);
            let shared = ONION
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .as_ref()
                .map(|o| o.shared.clone());
            let Some(shared) = shared else {
                return Ok(json!({"ok":true,"data":{"envelopes":[]}}));
            };
            let items = runtime.block_on(shared.pull(Duration::from_millis(wait)));
            let list: Vec<Value> = items
                .into_iter()
                .map(|(id, raw)| json!({"id":id,"bytes":bytes::encode(&raw)}))
                .collect();
            json!({"envelopes":list})
        }
        "internet_onion_verdict" => {
            let id = args["id"]
                .as_u64()
                .ok_or_else(|| anyhow::anyhow!("id missing"))?;
            let taken = args["taken"].as_bool().unwrap_or(false);
            if let Some(shared) = ONION
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .as_ref()
                .map(|o| o.shared.clone())
            {
                shared.verdict(id, taken);
            }
            json!({})
        }
        _ => anyhow::bail!("unknown internet operation"),
    };
    Ok(json!({"ok":true,"data":data}))
}

/// The running onion service and what it has received but the host has not yet answered.
static ONION: Mutex<Option<Onion>> = Mutex::new(None);

struct Onion {
    nickname: String,
    address: String,
    shared: Arc<Shared>,
    host: Arc<yap_internet::OnionHost>,
    accept_task: tokio::task::JoinHandle<()>,
}

impl Drop for Onion {
    fn drop(&mut self) {
        self.accept_task.abort();
    }
}

/// Envelopes taken off the onion service wait here for the host. The host calls `receive` and says
/// whether it took custody; only then is the sender answered.
#[derive(Default)]
struct Shared {
    queue: Mutex<VecDeque<(u64, Vec<u8>)>>,
    waiting: Mutex<HashMap<u64, tokio::sync::oneshot::Sender<bool>>>,
    notify: tokio::sync::Notify,
    next: AtomicU64,
}

/// Most envelopes waiting for the host at once.
const MAX_WAITING: usize = 32;

impl Shared {
    /// Called by the server for each envelope: waits for the host's answer.
    async fn offer(&self, raw: Vec<u8>) -> bool {
        let (tx, rx) = tokio::sync::oneshot::channel();
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        {
            let mut waiting = self.waiting.lock().unwrap_or_else(|p| p.into_inner());
            if waiting.len() >= MAX_WAITING {
                return false;
            }
            waiting.insert(id, tx);
        }
        self.queue
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .push_back((id, raw));
        self.notify.notify_one();
        // If the server gives up (hand-over time), this future is dropped and the entry is tidied.
        struct Tidy<'a>(&'a Shared, u64);
        impl Drop for Tidy<'_> {
            fn drop(&mut self) {
                self.0
                    .waiting
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .remove(&self.1);
            }
        }
        let _tidy = Tidy(self, id);
        rx.await.unwrap_or(false)
    }

    /// Envelopes for the host, waiting up to `wait` for the first.
    async fn pull(&self, wait: Duration) -> Vec<(u64, Vec<u8>)> {
        let take = || {
            let waiting = self.waiting.lock().unwrap_or_else(|p| p.into_inner());
            let mut queue = self.queue.lock().unwrap_or_else(|p| p.into_inner());
            // Drop those whose sender has already given up.
            queue.retain(|(id, _)| waiting.get(id).is_some_and(|tx| !tx.is_closed()));
            queue.drain(..).collect::<Vec<_>>()
        };
        let items = take();
        if !items.is_empty() || wait.is_zero() {
            return items;
        }
        let _ = tokio::time::timeout(wait, self.notify.notified()).await;
        take()
    }

    fn verdict(&self, id: u64, taken: bool) {
        if let Some(tx) = self
            .waiting
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .remove(&id)
        {
            let _ = tx.send(taken);
        }
    }
}

/// Starts (or keeps) the onion service called `nickname`; a different nickname replaces it.
async fn onion_start(
    runtime: &'static tokio::runtime::Runtime,
    client: &'static Client<TorConnector>,
    nickname: &str,
) -> Result<String> {
    {
        let guard = ONION.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(running) = guard.as_ref() {
            if running.nickname == nickname {
                return Ok(running.address.clone());
            }
        }
    }
    *ONION.lock().unwrap_or_else(|p| p.into_inner()) = None;
    let connector = client.connector();
    let (tx, mut rx) = tokio::sync::mpsc::channel(16);
    let host = tokio::time::timeout(ONION_START_LIMIT, connector.host_onion(nickname, tx))
        .await
        .map_err(|_| anyhow::anyhow!("onion service did not start in time"))?
        .map_err(|e| anyhow::anyhow!(e))?;
    forget_old_onion_keys(&connector.state_dir(), nickname);
    let shared = Arc::new(Shared::default());
    let limits = Arc::new(direct::Limits::default());
    let window = Arc::new(direct::RateWindow::default());
    let slots = Arc::new(tokio::sync::Semaphore::new(limits.connections));
    let serving = shared.clone();
    let accept_task = runtime.spawn(async move {
        while let Some(stream) = rx.recv().await {
            let Ok(permit) = slots.clone().try_acquire_owned() else {
                continue;
            };
            let (shared, limits, window) = (serving.clone(), limits.clone(), window.clone());
            tokio::spawn(async move {
                let _permit = permit;
                direct::serve(stream, &limits, &window, |raw| shared.offer(raw)).await;
            });
        }
    });
    let address = host.address.clone();
    *ONION.lock().unwrap_or_else(|p| p.into_inner()) = Some(Onion {
        nickname: nickname.to_owned(),
        address: address.clone(),
        shared,
        host: Arc::new(host),
        accept_task,
    });
    Ok(address)
}

/// Removes the keys of onion services other than the current one, so an address that was replaced
/// is gone for good and cannot be brought back.
fn forget_old_onion_keys(state: &std::path::Path, keep: &str) {
    let Ok(entries) = std::fs::read_dir(state.join("keystore").join("hss")) else {
        return;
    };
    for entry in entries.flatten() {
        if entry.file_name().to_string_lossy() != keep {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

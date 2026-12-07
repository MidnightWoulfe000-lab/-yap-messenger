//! Posting and collecting over any [`Connector`]. Tor is one connector; the tests use a plain
//! local socket.

use crate::event::{self, parse_hex_label};
use crate::health::{Failure, Health, Kind, now_ms};
use crate::relays::{self, Address, COLLECT_FROM, POST_TO, PostWalk};
use futures_util::{
    FutureExt, SinkExt, StreamExt, future::BoxFuture, stream, stream::FuturesUnordered,
};
use nostr::prelude::{Event, EventId};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    future::Future,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio_tungstenite::{
    WebSocketStream,
    tungstenite::{Message, protocol::WebSocketConfig},
};

pub trait Io: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Io for T {}
type Ws = WebSocketStream<Box<dyn Io>>;

/// How the client reaches a relay. `Isolation` groups connections that may share a Tor circuit.
pub trait Connector: Send + Sync + 'static {
    type Isolation: Clone + Send + Sync + 'static;
    /// A fresh isolation group: connections made with it never share a circuit with others.
    fn isolation(&self) -> Self::Isolation;
    /// Gets ready to connect (for Tor: builds the first circuits). Called before each request.
    fn ready(&self) -> impl Future<Output = Result<(), String>> + Send {
        async { Ok(()) }
    }
    /// A raw byte stream to the relay: TLS is already done when `address.tls` is set.
    fn connect(
        &self,
        address: &Address,
        isolation: &Self::Isolation,
    ) -> impl Future<Output = Result<Box<dyn Io>, String>> + Send;
}

#[derive(Debug, Clone, Copy)]
pub struct Timeouts {
    /// Opening the stream and the WebSocket.
    pub connect: Duration,
    /// Opening a connection to a relay's onion address (a probe, or real traffic once a probe has
    /// proved it), before going to clearnet. Short: the onion route must never slow anything down.
    pub onion: Duration,
    /// Waiting for a relay's answer to one post or one request.
    pub request: Duration,
}

impl Default for Timeouts {
    fn default() -> Self {
        Self {
            connect: Duration::from_secs(20),
            onion: Duration::from_secs(5),
            request: Duration::from_secs(15),
        }
    }
}

/// One onion probe: the relay's host and the scheme that completed a handshake (`ws` or `wss`),
/// or `None` when neither did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OnionProbe {
    pub host: String,
    pub works: Option<&'static str>,
}

/// A relay that said no to a post, for the host's log: its host and the kind of reason.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    pub host: String,
    pub kind: &'static str,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct PostReport {
    /// Relays that said the event is stored.
    pub stored: usize,
    /// Relays tried.
    pub tried: usize,
    /// Why the others failed (relay host and reason; no label or message content).
    pub failures: Vec<String>,
    /// Milliseconds spent getting Tor ready before the first relay was tried (0 when it was ready).
    pub ready_ms: u64,
    /// Milliseconds from the start of the post until the first and the second relay stored the
    /// event (0 when that never happened). Durations only.
    pub first_ms: u64,
    pub second_ms: u64,
    /// Hosts (not full addresses) of the relays that said the event is stored.
    pub stored_hosts: Vec<String>,
    /// The relays that answered with a refusal, and the kind of reason (`rate-limited`,
    /// `too-large`, `blocked`, `invalid` or `other`).
    pub refused: Vec<Refusal>,
}

/// How a post is going, for hosts that act at the first relay's answer (the wake-up) and at the
/// second (stored). `finished` is true once every relay tried has answered.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct PostProgress {
    pub stored: usize,
    pub tried: usize,
    pub ready_ms: u64,
    pub first_ms: u64,
    pub second_ms: u64,
    pub finished: bool,
    /// Hosts of the relays that have stored the event so far.
    pub stored_hosts: Vec<String>,
    /// The relays that have refused it so far, and the kind of reason.
    pub refused: Vec<Refusal>,
}

/// Called each time a relay answers a post, from whichever task saw the answer.
pub type Observer = Arc<dyn Fn(PostProgress) + Send + Sync>;

/// Relay connections stay open this long without use, then are closed.
pub const WARM_IDLE: Duration = Duration::from_secs(60);
/// A reused connection that has not answered in this long is replaced by a fresh one.
const REUSED_ANSWER: Duration = Duration::from_secs(5);

#[derive(Debug, Default, PartialEq, Eq)]
pub struct LabelResult {
    pub label: [u8; 16],
    /// Relays that answered the request to its end.
    pub answered: usize,
    /// Hosts (not full addresses) of the relays that answered.
    pub answered_hosts: Vec<String>,
    /// Distinct, verified envelopes.
    pub envelopes: Vec<Vec<u8>>,
}

/// More events than this from one relay for one label in one request are ignored.
const MAX_EVENTS_PER_REQUEST: usize = 200;
/// Labels collected at once; each has its own Tor circuit.
const LABELS_AT_ONCE: usize = 3;
/// One WebSocket message: the largest event with its JSON, plus room.
const MAX_MESSAGE: usize = 256 * 1024;

/// Open relay connections kept ready for one label, with the isolation group they use. A label
/// never shares a group, and so never a circuit, with another label.
struct Slot<I> {
    isolation: I,
    conns: HashMap<String, Ws>,
    last: Instant,
}

struct Pool<I> {
    slots: Mutex<HashMap<[u8; 16], Slot<I>>>,
    idle_ms: AtomicU64,
}

impl<I: Clone + Send + Sync + 'static> Pool<I> {
    fn idle(&self) -> Duration {
        Duration::from_millis(self.idle_ms.load(Ordering::Relaxed))
    }

    /// The label's isolation group, made on first use and kept while the label is in use.
    fn isolation(self: &Arc<Self>, label: &[u8; 16], make: impl FnOnce() -> I) -> I {
        let isolation = {
            let mut slots = self.slots.lock().unwrap_or_else(|p| p.into_inner());
            let slot = slots.entry(*label).or_insert_with(|| Slot {
                isolation: make(),
                conns: HashMap::new(),
                last: Instant::now(),
            });
            slot.last = Instant::now();
            slot.isolation.clone()
        };
        self.schedule();
        isolation
    }

    fn has(&self, label: &[u8; 16], url: &str) -> bool {
        let slots = self.slots.lock().unwrap_or_else(|p| p.into_inner());
        slots.get(label).is_some_and(|s| s.conns.contains_key(url))
    }

    /// A kept connection that is still open, if there is one.
    fn take(&self, label: &[u8; 16], url: &str) -> Option<Ws> {
        let mut ws = {
            let mut slots = self.slots.lock().unwrap_or_else(|p| p.into_inner());
            let slot = slots.get_mut(label)?;
            slot.last = Instant::now();
            slot.conns.remove(url)?
        };
        // Anything the relay has already said about closing shows up on a poll that does not wait.
        match ws.next().now_or_never() {
            None | Some(Some(Ok(Message::Text(_) | Message::Ping(_) | Message::Pong(_)))) => {
                Some(ws)
            }
            _ => None,
        }
    }

    fn give(self: &Arc<Self>, label: &[u8; 16], url: &str, ws: Ws) {
        {
            let mut slots = self.slots.lock().unwrap_or_else(|p| p.into_inner());
            let Some(slot) = slots.get_mut(label) else {
                return;
            };
            slot.last = Instant::now();
            slot.conns.insert(url.to_owned(), ws);
        }
        self.schedule();
    }

    /// Closes what has been idle for too long (dropping a connection closes it).
    fn reap(&self) {
        let idle = self.idle();
        self.slots
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .retain(|_, slot| slot.last.elapsed() < idle);
    }

    fn count(&self) -> usize {
        let slots = self.slots.lock().unwrap_or_else(|p| p.into_inner());
        slots.values().map(|s| s.conns.len()).sum()
    }

    fn schedule(self: &Arc<Self>) {
        let Ok(handle) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let pool = self.clone();
        handle.spawn(async move {
            tokio::time::sleep(pool.idle() + Duration::from_millis(50)).await;
            pool.reap();
        });
    }
}

struct Inner<C: Connector> {
    connector: Arc<C>,
    timeouts: Timeouts,
    pool: Arc<Pool<C::Isolation>>,
    /// Waits (milliseconds) before a live subscription's dropped relay is tried again; the last
    /// one repeats.
    live_backoff_ms: Mutex<Vec<u64>>,
    /// What this phone has seen of each relay (memory only; see `health.rs`).
    health: Arc<Health>,
    /// Clearnet relay URL to its onion host, for the relays that list one.
    onions: HashMap<String, String>,
}

/// The key a relay's health is kept under: its host, plus the port when it is not the usual one
/// (only local test relays have those).
fn health_key(url: &str) -> String {
    match Address::parse(url) {
        Ok(a) if a.port == if a.tls { 443 } else { 80 } => a.host,
        Ok(a) => format!("{}:{}", a.host, a.port),
        Err(_) => String::new(),
    }
}

/// The reason in a relay's `["NOTICE", text]` or `["CLOSED", sub, text]`.
fn relay_words(v: &Value) -> String {
    let text = if v[0] == "CLOSED" { &v[2] } else { &v[1] };
    text.as_str()
        .filter(|t| !t.is_empty())
        .unwrap_or("no reason")
        .chars()
        .take(80)
        .collect()
}

/// A failed WebSocket handshake: an HTTP answer says something about why.
fn handshake_failure(e: &tokio_tungstenite::tungstenite::Error) -> Failure {
    use tokio_tungstenite::tungstenite::Error;
    match e {
        Error::Http(response) => {
            let status = response.status().as_u16();
            let reason = format!("websocket: HTTP {status}");
            match status {
                429 => Failure::new(Kind::RateLimited, reason),
                401..=403 => Failure::new(Kind::Blocked, reason),
                _ => Failure::connect(reason),
            }
        }
        other => Failure::connect(format!("websocket: {other}")),
    }
}

impl<C: Connector> Inner<C> {
    fn unhealthy(&self, url: &str) -> bool {
        self.health.is_unhealthy(&health_key(url), now_ms())
    }

    /// Records how an operation on `url` went.
    fn note(&self, url: &str, outcome: Result<(), &Failure>) {
        match outcome {
            Ok(()) => self.health.ok(&health_key(url)),
            Err(failure) => {
                self.health.failed(&health_key(url), failure, now_ms());
            }
        }
    }

    /// Opens a connection to a relay. Real traffic uses the clearnet address, unless a probe
    /// (see [`Client::probe_onions`]) has completed a WebSocket handshake with the relay's onion
    /// address: then the onion route is tried first, with the short onion limit, and on any
    /// failure the same call goes straight on to clearnet and the preference is dropped until a
    /// later probe proves it again. An onion failure is recorded for the onion route only; the
    /// relay is the same either way, so the route changes nothing about where messages are stored.
    async fn open(&self, url: &str, isolation: &C::Isolation) -> Result<Ws, Failure> {
        if let Some(host) = self.onions.get(url) {
            let key = health_key(url);
            if let Some(scheme) = self.health.onion_scheme(&key) {
                let onion = format!("{scheme}://{host}");
                match self
                    .open_route(&onion, isolation, self.timeouts.onion)
                    .await
                {
                    Ok(ws) => return Ok(ws),
                    Err(failure) => self.health.onion_failed(&key, &failure.reason, now_ms()),
                }
            }
        }
        self.open_route(url, isolation, self.timeouts.connect).await
    }

    async fn open_route(
        &self,
        url: &str,
        isolation: &C::Isolation,
        limit: Duration,
    ) -> Result<Ws, Failure> {
        let address = Address::parse(url).map_err(Failure::connect)?;
        let work = async {
            let stream = self
                .connector
                .connect(&address, isolation)
                .await
                .map_err(Failure::connect)?;
            let config = WebSocketConfig::default()
                .max_message_size(Some(MAX_MESSAGE))
                .max_frame_size(Some(MAX_MESSAGE));
            let (ws, _) =
                tokio_tungstenite::client_async_with_config(url.to_owned(), stream, Some(config))
                    .await
                    .map_err(|e| handshake_failure(&e))?;
            Ok::<Ws, Failure>(ws)
        };
        match tokio::time::timeout(limit, work).await {
            Ok(r) => r,
            Err(_) => Err(Failure::timeout("connect timed out")),
        }
    }

    /// Sends the event and waits for the relay's OK. The connection comes back for reuse.
    async fn send_event(&self, mut ws: Ws, built: &Event, answer: Duration) -> Result<Ws, Failure> {
        ws.send(Message::text(json!(["EVENT", built]).to_string()))
            .await
            .map_err(|e| Failure::connect(e.to_string()))?;
        let id = built.id.to_hex();
        let wait = async {
            loop {
                match next_json(&mut ws).await? {
                    v if v[0] == "OK" && v[1] == id.as_str() => {
                        return if v[2] == true {
                            Ok(())
                        } else {
                            Err(Failure::refused(
                                &v[3]
                                    .as_str()
                                    .unwrap_or("no reason")
                                    .chars()
                                    .take(80)
                                    .collect::<String>(),
                            ))
                        };
                    }
                    v if v[0] == "NOTICE" => return Err(Failure::refused(&relay_words(&v))),
                    _ => {}
                }
            }
        };
        match tokio::time::timeout(answer, wait).await {
            Ok(Ok(())) => Ok(ws),
            Ok(Err(e)) => Err(e),
            Err(_) => Err(Failure::timeout("no answer in time")),
        }
    }

    /// One relay: a kept connection when there is one (a fresh one if it has gone stale), else a
    /// new one on the label's isolation group. A good connection is kept for the next post.
    async fn post_one(
        self: Arc<Self>,
        label: [u8; 16],
        url: String,
        built: Arc<Event>,
        isolation: C::Isolation,
    ) -> (String, Result<(), Failure>) {
        if let Some(ws) = self.pool.take(&label, &url) {
            match self
                .send_event(ws, &built, REUSED_ANSWER.min(self.timeouts.request))
                .await
            {
                Ok(ws) => {
                    self.pool.give(&label, &url, ws);
                    self.note(&url, Ok(()));
                    return (url, Ok(()));
                }
                Err(e) if e.is_refusal() => {
                    self.note(&url, Err(&e));
                    return (url, Err(e));
                }
                // A kept connection that has gone stale says nothing about the relay.
                Err(_) => {}
            }
        }
        let result = match self.open(&url, &isolation).await {
            Err(e) => Err(e),
            Ok(ws) => match self.send_event(ws, &built, self.timeouts.request).await {
                Ok(ws) => {
                    self.pool.give(&label, &url, ws);
                    Ok(())
                }
                Err(e) => Err(e),
            },
        };
        self.note(&url, result.as_ref().map(|_| ()));
        (url, result)
    }
}

pub struct Client<C: Connector> {
    inner: Arc<Inner<C>>,
    connector: Arc<C>,
    relays: Vec<String>,
}

impl<C: Connector> Client<C> {
    pub fn new(connector: C, relays: Vec<String>, timeouts: Timeouts) -> Self {
        Self::with_onions(connector, relays, timeouts, Vec::new())
    }

    /// As [`Client::new`], with onion addresses for some relays: `(clearnet URL, onion host)`.
    /// The ranking still uses the clearnet URLs only, so the onion addresses move nothing.
    pub fn with_onions(
        connector: C,
        relays: Vec<String>,
        timeouts: Timeouts,
        onions: Vec<(String, String)>,
    ) -> Self {
        let connector = Arc::new(connector);
        Self {
            inner: Arc::new(Inner {
                connector: connector.clone(),
                timeouts,
                pool: Arc::new(Pool {
                    slots: Mutex::default(),
                    idle_ms: AtomicU64::new(WARM_IDLE.as_millis() as u64),
                }),
                live_backoff_ms: Mutex::new(LIVE_BACKOFF_MS.to_vec()),
                health: Arc::new(Health::default()),
                onions: onions.into_iter().collect(),
            }),
            connector,
            relays,
        }
    }

    /// What this phone has seen of each relay.
    pub fn health(&self) -> &Arc<Health> {
        &self.inner.health
    }

    /// Probes the onion address of each relay that lists one and is due (not proven, and its
    /// back-off is over; so at most once per back-off period). A probe tries `ws://` then `wss://`
    /// with the short onion limit on its own isolation group, and only a completed WebSocket
    /// handshake makes the onion route preferred, with that scheme. It carries no label or
    /// message. Meant to run in the background beside the warm-up; real posts and collects never
    /// wait for it. Gives the relays probed this time.
    pub async fn probe_onions(&self) -> Result<Vec<OnionProbe>, String> {
        let mut due: Vec<(String, String, String)> = Vec::new();
        for (clear, host) in &self.inner.onions {
            let key = health_key(clear);
            if self.inner.health.try_start_probe(&key, now_ms()) {
                due.push((key, clear.clone(), host.clone()));
            }
        }
        if due.is_empty() {
            return Ok(Vec::new());
        }
        self.connector.ready().await?;
        let mut probed = Vec::new();
        for (key, _, host) in due {
            let isolation = self.connector.isolation();
            let mut works = None;
            let mut reason = String::new();
            for scheme in ["ws", "wss"] {
                let url = format!("{scheme}://{host}");
                match self
                    .inner
                    .open_route(&url, &isolation, self.inner.timeouts.onion)
                    .await
                {
                    Ok(mut ws) => {
                        let _ = ws.close(None).await;
                        works = Some(scheme);
                        break;
                    }
                    Err(failure) => reason = failure.reason,
                }
            }
            match works {
                Some(scheme) => self.inner.health.onion_proved(&key, scheme),
                None => self.inner.health.onion_failed(&key, &reason, now_ms()),
            }
            probed.push(OnionProbe { host: key, works });
        }
        Ok(probed)
    }

    /// The connector, for direct hand-over and wake-ups.
    pub fn connector(&self) -> &Arc<C> {
        &self.connector
    }

    /// How long a kept relay connection may sit unused before it is closed (default [`WARM_IDLE`]).
    pub fn set_idle(&self, idle: Duration) {
        self.inner
            .pool
            .idle_ms
            .store(idle.as_millis() as u64, Ordering::Relaxed);
    }

    /// Replaces the waits before a live subscription retries a dropped relay (the last repeats).
    pub fn set_live_backoff(&self, waits: Vec<Duration>) {
        let ms: Vec<u64> = waits.iter().map(|d| d.as_millis() as u64).collect();
        if !ms.is_empty() {
            *self
                .inner
                .live_backoff_ms
                .lock()
                .unwrap_or_else(|p| p.into_inner()) = ms;
        }
    }

    /// Relay connections currently kept ready.
    pub fn kept_connections(&self) -> usize {
        self.inner.pool.count()
    }

    /// Gets Tor ready (builds its first circuits) without posting anything.
    pub async fn ready(&self) -> Result<(), String> {
        self.connector.ready().await
    }

    /// Opens connections to the relays this label would be posted to, on the label's own isolation
    /// group, so a post that follows finds them ready. They close after the idle time. Returns how
    /// many were opened (relays that already had one are skipped).
    pub async fn warm(&self, label: &[u8; 16]) -> Result<usize, String> {
        self.connector.ready().await?;
        let isolation = self
            .inner
            .pool
            .isolation(label, || self.connector.isolation());
        let ranked = relays::rank(label, &self.relays);
        // The relays a post would go to now (an unhealthy one is passed over as a post would).
        let mut walk = PostWalk::new(&ranked);
        let mut targets = Vec::new();
        while targets.len() < POST_TO {
            match walk.next_target(|u| self.inner.unhealthy(u)) {
                Some(url) => targets.push(url),
                None => break,
            }
        }
        let wanted: Vec<&String> = targets
            .iter()
            .filter(|url| !self.inner.pool.has(label, url))
            .collect();
        let opened = futures_util::future::join_all(wanted.iter().map(|url| async {
            match self.inner.open(url, &isolation).await {
                Ok(ws) => {
                    self.inner.pool.give(label, url, ws);
                    true
                }
                Err(_) => false,
            }
        }))
        .await;
        Ok(opened.into_iter().filter(|ok| *ok).count())
    }

    /// Posts one envelope to the first three relays of the label's ranking that accept it, going
    /// down the list when one refuses or fails, and returns when all of them have answered.
    pub async fn post(
        &self,
        envelope: &[u8],
        label: &[u8; 16],
        expires_ms: u64,
    ) -> Result<PostReport, String> {
        self.post_core(envelope, label, expires_ms, false, Arc::new(|_| {}))
            .await
    }

    /// As [`Client::post`], but returns as soon as two relays have stored the event; the third
    /// carries on in the background. `observer` hears each answer, including the later ones and a
    /// final one with `finished` set.
    pub async fn post_early(
        &self,
        envelope: &[u8],
        label: &[u8; 16],
        expires_ms: u64,
        observer: Observer,
    ) -> Result<PostReport, String> {
        self.post_core(envelope, label, expires_ms, true, observer)
            .await
    }

    async fn post_core(
        &self,
        envelope: &[u8],
        label: &[u8; 16],
        expires_ms: u64,
        early: bool,
        observer: Observer,
    ) -> Result<PostReport, String> {
        let started = Instant::now();
        let built = Arc::new(event::build(envelope, label, expires_ms)?);
        self.connector.ready().await?;
        let ready_ms = started.elapsed().as_millis() as u64;
        let isolation = self
            .inner
            .pool
            .isolation(label, || self.connector.isolation());
        let ranked = relays::rank(label, &self.relays);
        let mut report = PostReport {
            ready_ms,
            ..Default::default()
        };
        let progress = |r: &PostReport, finished: bool| PostProgress {
            stored: r.stored,
            tried: r.tried,
            ready_ms: r.ready_ms,
            first_ms: r.first_ms,
            second_ms: r.second_ms,
            finished,
            stored_hosts: r.stored_hosts.clone(),
            refused: r.refused.clone(),
        };
        let mut pending: FuturesUnordered<BoxFuture<'static, (String, Result<(), Failure>)>> =
            FuturesUnordered::new();
        let mut walk = PostWalk::new(&ranked);
        loop {
            // Up to three relays at once; a failure starts the next one down the ranking. A relay
            // this phone marks unhealthy is passed over within the budget `PostWalk` keeps, so the
            // post stays among the relays any collector asks (see `relays.rs`).
            while report.stored + pending.len() < POST_TO {
                let Some(url) = walk.next_target(|u| self.inner.unhealthy(u)) else {
                    break;
                };
                pending.push(Box::pin(self.inner.clone().post_one(
                    *label,
                    url,
                    built.clone(),
                    isolation.clone(),
                )));
            }
            let Some((url, result)) = pending.next().await else {
                break;
            };
            report.tried += 1;
            match result {
                Ok(()) => {
                    report.stored += 1;
                    report.stored_hosts.push(short(&url));
                    let at = started.elapsed().as_millis() as u64;
                    if report.stored == 1 {
                        report.first_ms = at;
                    } else if report.stored == 2 {
                        report.second_ms = at;
                    }
                }
                Err(failure) => {
                    walk.failed();
                    if failure.is_refusal() {
                        report.refused.push(Refusal {
                            host: short(&url),
                            kind: failure.kind.name(),
                        });
                    }
                    report.failures.push(format!("{}: {failure}", short(&url)));
                }
            }
            observer(progress(&report, false));
            if early && report.stored >= 2 {
                if pending.is_empty() {
                    observer(progress(&report, true));
                } else {
                    // The rest finish on their own and are heard through the observer.
                    let (mut tail, observer) = (progress(&report, false), observer.clone());
                    tokio::spawn(async move {
                        while let Some((url, result)) = pending.next().await {
                            tail.tried += 1;
                            if result.is_ok() {
                                tail.stored += 1;
                                tail.stored_hosts.push(short(&url));
                            } else if let Err(failure) = &result
                                && failure.is_refusal()
                            {
                                tail.refused.push(Refusal {
                                    host: short(&url),
                                    kind: failure.kind.name(),
                                });
                            }
                            observer(tail.clone());
                        }
                        tail.finished = true;
                        observer(tail);
                    });
                }
                return Ok(report);
            }
        }
        observer(progress(&report, true));
        Ok(report)
    }

    /// Collects for each `(label, since)` (since in seconds): its own circuit, and the first five
    /// relays of its ranking. Never more than three labels at once.
    pub async fn collect(&self, wanted: &[([u8; 16], u64)]) -> Result<Vec<LabelResult>, String> {
        self.connector.ready().await?;
        let results = stream::iter(wanted.iter().copied())
            .map(|(label, since)| self.collect_label(label, since))
            .buffered(LABELS_AT_ONCE)
            .collect::<Vec<_>>()
            .await;
        Ok(results)
    }

    async fn collect_label(&self, label: [u8; 16], since: u64) -> LabelResult {
        let isolation = self.connector.isolation();
        let ranked = relays::rank(&label, &self.relays);
        // The label's five ranked relays, always, plus one more down the ranking for each of them
        // this phone marks unhealthy (see `relays.rs`).
        let asked = relays::collect_set(&ranked, |u| self.inner.unhealthy(u));
        let answers = futures_util::future::join_all(
            asked
                .iter()
                .map(|url| self.collect_one(url, &label, since, &isolation)),
        )
        .await;
        let mut result = LabelResult {
            label,
            ..Default::default()
        };
        let mut seen: HashSet<EventId> = HashSet::new();
        for (url, events) in asked.iter().zip(answers) {
            let Ok(events) = events else { continue };
            result.answered += 1;
            result.answered_hosts.push(short(url));
            for ev in events {
                if !seen.insert(ev.id) {
                    continue;
                }
                if let Ok(bytes) = event::parse(&ev, &label) {
                    result.envelopes.push(bytes);
                }
            }
        }
        result
    }

    /// `Ok(events)` once the relay has sent EOSE (or the request ran out of time with some events).
    /// Records the outcome for the relay's health.
    async fn collect_one(
        &self,
        url: &str,
        label: &[u8; 16],
        since: u64,
        isolation: &C::Isolation,
    ) -> Result<Vec<Event>, Failure> {
        let result = self.collect_one_inner(url, label, since, isolation).await;
        match &result {
            Ok((_, None)) => self.inner.note(url, Ok(())),
            Ok((_, Some(partial))) | Err(partial) => self.inner.note(url, Err(partial)),
        }
        result.map(|(events, _)| events)
    }

    /// Events, and a failure to record when the relay never reached EOSE but sent some events.
    async fn collect_one_inner(
        &self,
        url: &str,
        label: &[u8; 16],
        since: u64,
        isolation: &C::Isolation,
    ) -> Result<(Vec<Event>, Option<Failure>), Failure> {
        let mut ws = self.inner.open(url, isolation).await?;
        let request =
            json!(["REQ", "yap", {"kinds":[event::KIND], "#t":[event::hex(label)], "since":since}]);
        ws.send(Message::text(request.to_string()))
            .await
            .map_err(|e| Failure::connect(e.to_string()))?;
        let mut events = Vec::new();
        let mut finished = false;
        let wait = async {
            loop {
                let v = match next_json(&mut ws).await {
                    Ok(v) => v,
                    Err(e) => return Err(e),
                };
                if v[0] == "EVENT" && v[1] == "yap" {
                    if events.len() < MAX_EVENTS_PER_REQUEST
                        && let Ok(ev) = Event::from_json(v[2].to_string())
                    {
                        events.push(ev);
                    }
                } else if v[0] == "EOSE" {
                    finished = true;
                    return Ok(());
                } else if v[0] == "CLOSED" || v[0] == "NOTICE" {
                    return Err(Failure::refused(&relay_words(&v)));
                }
            }
        };
        let outcome = tokio::time::timeout(self.inner.timeouts.request, wait).await;
        let _ = ws
            .send(Message::text(json!(["CLOSE", "yap"]).to_string()))
            .await;
        let _ = ws.close(None).await;
        match outcome {
            Ok(Ok(())) => Ok((events, None)),
            Ok(Err(e)) => Err(e),
            // Out of time: keep what arrived, but do not count the relay as having answered fully.
            Err(_) if !finished && !events.is_empty() => Ok((
                events,
                Some(Failure::timeout("no end of stored events in time")),
            )),
            Err(_) => Err(Failure::timeout("no answer in time")),
        }
    }
}

// ---- Live subscriptions -------------------------------------------------------------------

/// Waits before a dropped relay is tried again: 1 s, 2 s, 5 s, 15 s, then 30 s each time.
const LIVE_BACKOFF_MS: [u64; 5] = [1_000, 2_000, 5_000, 15_000, 30_000];
/// Envelopes waiting for the host; when more arrive the oldest are dropped.
const LIVE_QUEUE: usize = 500;
/// Event ids remembered for removing duplicates across relays and reconnects.
const LIVE_SEEN: usize = 4096;
/// The relays asked for each label while live: the ones a post goes to first.
const LIVE_RELAYS: usize = POST_TO;
/// A ping goes out this often so an idle connection that has died is noticed.
const LIVE_PING: Duration = Duration::from_secs(40);
/// A reconnect asks from this long before the newest event seen.
const LIVE_OVERLAP: u64 = 60;
const LIVE_SUB: &str = "yap-live";

/// What a [`LiveSubscription`] holds for one label.
struct LiveLabel {
    /// Seconds: the newest `created_at` seen, 0 when none.
    newest: u64,
    /// Relay hosts that have sent EOSE on a connection that is still up.
    answered: Vec<String>,
    tasks: Vec<tokio::task::JoinHandle<()>>,
}

#[derive(Default)]
struct LiveState {
    labels: HashMap<[u8; 16], LiveLabel>,
    queue: VecDeque<Vec<u8>>,
    seen: HashSet<EventId>,
    order: VecDeque<EventId>,
}

struct LiveShared {
    state: Mutex<LiveState>,
    notify: tokio::sync::Notify,
    stopped: AtomicBool,
}

impl LiveShared {
    fn lock(&self) -> std::sync::MutexGuard<'_, LiveState> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn already(&self, id: &EventId) -> bool {
        self.lock().seen.contains(id)
    }

    /// Queues a verified envelope once, however many relays send it.
    fn accept(&self, label: &[u8; 16], id: EventId, created: u64, bytes: Vec<u8>) {
        {
            let mut state = self.lock();
            if !state.seen.insert(id) {
                return;
            }
            state.order.push_back(id);
            if state.order.len() > LIVE_SEEN
                && let Some(old) = state.order.pop_front()
            {
                state.seen.remove(&old);
            }
            if let Some(l) = state.labels.get_mut(label) {
                l.newest = l.newest.max(created);
            }
            state.queue.push_back(bytes);
            while state.queue.len() > LIVE_QUEUE {
                state.queue.pop_front();
            }
        }
        self.notify.notify_one();
    }

    /// Where a reconnect asks from: a minute before the newest event seen, else `first`.
    fn resume_since(&self, label: &[u8; 16], first: u64) -> u64 {
        match self.lock().labels.get(label) {
            Some(l) if l.newest > 0 => l.newest.saturating_sub(LIVE_OVERLAP).max(first),
            _ => first,
        }
    }

    fn set_answered(&self, label: &[u8; 16], host: &str, answered: bool) {
        if let Some(l) = self.lock().labels.get_mut(label) {
            l.answered.retain(|h| h != host);
            if answered {
                l.answered.push(host.to_owned());
            }
        }
    }
}

/// What one live poll found.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct LivePoll {
    pub envelopes: Vec<Vec<u8>>,
    /// For each label, the relays that have sent EOSE for it so far.
    pub results: Vec<LiveLabelState>,
    /// False once the subscription has been stopped.
    pub open: bool,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct LiveLabelState {
    pub label: [u8; 16],
    pub answered_hosts: Vec<String>,
}

/// Open subscriptions for some labels on their relays, kept open after the stored events so new
/// ones arrive at once. Each label has its own isolation group (so its own Tor circuit) for all of
/// its relays, as in [`Client::collect`]. Dropping or stopping it closes every connection.
pub struct LiveSubscription<C: Connector> {
    inner: Arc<Inner<C>>,
    relays: Vec<String>,
    shared: Arc<LiveShared>,
    handle: tokio::runtime::Handle,
}

impl<C: Connector> Client<C> {
    /// Starts a live subscription for each `(label, since)` (seconds). Returns at once: Tor and the
    /// relays are reached in the background. Must be called inside a tokio runtime.
    pub fn live_start(&self, wanted: &[([u8; 16], u64)]) -> LiveSubscription<C> {
        let live = LiveSubscription {
            inner: self.inner.clone(),
            relays: self.relays.clone(),
            shared: Arc::new(LiveShared {
                state: Mutex::default(),
                notify: tokio::sync::Notify::new(),
                stopped: AtomicBool::new(false),
            }),
            handle: tokio::runtime::Handle::current(),
        };
        live.update(wanted);
        live
    }
}

impl<C: Connector> LiveSubscription<C> {
    /// Makes the subscribed labels exactly `wanted`: new ones start, missing ones close. A label
    /// already subscribed keeps its connections and its `since`.
    pub fn update(&self, wanted: &[([u8; 16], u64)]) {
        if self.shared.stopped.load(Ordering::Relaxed) {
            return;
        }
        let mut state = self.shared.lock();
        let keep: HashSet<[u8; 16]> = wanted.iter().map(|(l, _)| *l).collect();
        state.labels.retain(|label, l| {
            let kept = keep.contains(label);
            if !kept {
                l.tasks.iter().for_each(|t| t.abort());
            }
            kept
        });
        for (label, since) in wanted {
            if state.labels.contains_key(label) {
                continue;
            }
            // One isolation group for this label, whichever relay and however often it reconnects.
            let isolation = self.inner.connector.isolation();
            let ranked = Arc::new(relays::rank(label, &self.relays));
            // The label's first three relays always; the next two only while this phone marks one
            // of the earlier ones unhealthy, so that three working relays stay open.
            let tasks = (0..COLLECT_FROM.min(ranked.len()))
                .map(|position| {
                    let spare = (position >= LIVE_RELAYS).then(|| Spare {
                        ranked: ranked.clone(),
                        position,
                    });
                    self.handle.spawn(live_relay(
                        self.inner.clone(),
                        self.shared.clone(),
                        *label,
                        ranked[position].clone(),
                        isolation.clone(),
                        *since,
                        spare,
                    ))
                })
                .collect();
            state.labels.insert(
                *label,
                LiveLabel {
                    newest: 0,
                    answered: Vec::new(),
                    tasks,
                },
            );
        }
    }

    /// Envelopes that have arrived, waiting up to `wait` for the first when none has.
    pub async fn poll(&self, wait: Duration) -> LivePoll {
        let take = || self.shared.lock().queue.drain(..).collect::<Vec<_>>();
        let mut envelopes = take();
        if envelopes.is_empty() && !wait.is_zero() && !self.shared.stopped.load(Ordering::Relaxed) {
            let _ = tokio::time::timeout(wait, self.shared.notify.notified()).await;
            envelopes = take();
        }
        let state = self.shared.lock();
        let mut results: Vec<LiveLabelState> = state
            .labels
            .iter()
            .map(|(label, l)| LiveLabelState {
                label: *label,
                answered_hosts: l.answered.clone(),
            })
            .collect();
        results.sort_by_key(|r| r.label);
        LivePoll {
            envelopes,
            results,
            open: !self.shared.stopped.load(Ordering::Relaxed),
        }
    }

    /// Closes every connection and ends the subscription.
    pub fn stop(&self) {
        self.shared.stopped.store(true, Ordering::Relaxed);
        let mut state = self.shared.lock();
        for l in state.labels.values() {
            l.tasks.iter().for_each(|t| t.abort());
        }
        state.labels.clear();
        drop(state);
        self.shared.notify.notify_one();
    }
}

impl<C: Connector> Drop for LiveSubscription<C> {
    fn drop(&mut self) {
        self.stop();
    }
}

/// One label on one relay for as long as the subscription lives: connect, ask, hand over what
/// arrives, and on any drop wait (1 s, 2 s, 5 s, ... 30 s) and ask again from a minute before the
/// newest event seen.
async fn live_relay<C: Connector>(
    inner: Arc<Inner<C>>,
    shared: Arc<LiveShared>,
    label: [u8; 16],
    url: String,
    isolation: C::Isolation,
    first_since: u64,
    spare: Option<Spare>,
) {
    let host = short(&url);
    let mut failures = 0usize;
    loop {
        // A spare stays disconnected until a relay ahead of it is unhealthy.
        while spare.as_ref().is_some_and(|s| !s.needed(&inner)) {
            tokio::time::sleep(SPARE_CHECK).await;
        }
        // A relay this phone has marked unhealthy is left alone until its back-off is over; the
        // spares behind it cover for it meanwhile.
        let until = inner.health.unhealthy_until_ms(&health_key(&url));
        let left = until.saturating_sub(now_ms());
        if left > 0 {
            tokio::time::sleep(Duration::from_millis(left)).await;
        }
        let since = shared.resume_since(&label, first_since);
        let healthy = live_session(
            &inner,
            &shared,
            &label,
            &url,
            &isolation,
            since,
            spare.as_ref(),
        )
        .await;
        shared.set_answered(&label, &host, false);
        if healthy {
            failures = 0;
        }
        let wait = {
            let waits = inner
                .live_backoff_ms
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            waits[failures.min(waits.len() - 1)]
        };
        failures += 1;
        tokio::time::sleep(Duration::from_millis(wait)).await;
    }
}

/// How often a live spare checks whether it is still needed.
const SPARE_CHECK: Duration = Duration::from_secs(10);

/// A live connection beyond the first three of a label's ranking.
struct Spare {
    ranked: Arc<Vec<String>>,
    position: usize,
}

impl Spare {
    fn needed<C: Connector>(&self, inner: &Inner<C>) -> bool {
        relays::spare_needed(&self.ranked, self.position, LIVE_RELAYS, |u| {
            inner.unhealthy(u)
        })
    }
}

/// One connection. True when the relay got as far as EOSE before it ended.
async fn live_session<C: Connector>(
    inner: &Arc<Inner<C>>,
    shared: &Arc<LiveShared>,
    label: &[u8; 16],
    url: &str,
    isolation: &C::Isolation,
    since: u64,
    spare: Option<&Spare>,
) -> bool {
    let host = short(url);
    let host = host.as_str();
    if inner.connector.ready().await.is_err() {
        return false;
    }
    let mut ws = match inner.open(url, isolation).await {
        Ok(ws) => ws,
        Err(failure) => {
            inner.note(url, Err(&failure));
            return false;
        }
    };
    let request =
        json!(["REQ", LIVE_SUB, {"kinds":[event::KIND], "#t":[event::hex(label)], "since":since}]);
    if ws.send(Message::text(request.to_string())).await.is_err() {
        inner.note(url, Err(&Failure::connect("could not send the request")));
        return false;
    }
    let mut healthy = false;
    let mut ping = tokio::time::interval(LIVE_PING);
    ping.tick().await;
    let mut spare_check = tokio::time::interval(SPARE_CHECK);
    spare_check.tick().await;
    // A connection that ends before EOSE is a failure for the relay's health; one that ends
    // after it (the relay dropped an idle connection) is not.
    let dropped = |healthy: bool| {
        if !healthy {
            inner.note(
                url,
                Err(&Failure::connect("connection ended before stored events")),
            );
        }
        healthy
    };
    loop {
        tokio::select! {
            _ = spare_check.tick() => {
                if spare.is_some_and(|s| !s.needed(inner)) {
                    return healthy;
                }
            }
            _ = ping.tick() => {
                if ws.send(Message::Ping(Vec::new().into())).await.is_err() {
                    return dropped(healthy);
                }
            }
            message = ws.next() => {
                let text = match message {
                    Some(Ok(Message::Text(text))) => text,
                    Some(Ok(Message::Close(_))) | Some(Err(_)) | None => return dropped(healthy),
                    Some(Ok(_)) => continue,
                };
                let Ok(v) = serde_json::from_str::<Value>(text.as_str()) else { continue };
                if v[0] == "EVENT" && v[1] == LIVE_SUB {
                    let Ok(ev) = Event::from_json(v[2].to_string()) else { continue };
                    if shared.already(&ev.id) {
                        continue;
                    }
                    // The same checks as a collect: id, signature, kind, label tag and size.
                    if let Ok(bytes) = event::parse(&ev, label) {
                        shared.accept(label, ev.id, ev.created_at.as_secs(), bytes);
                    }
                } else if v[0] == "EOSE" && v[1] == LIVE_SUB {
                    healthy = true;
                    inner.note(url, Ok(()));
                    shared.set_answered(label, host, true);
                } else if v[0] == "CLOSED" || v[0] == "NOTICE" {
                    inner.note(url, Err(&Failure::refused(&relay_words(&v))));
                    return healthy;
                }
            }
        }
    }
}

async fn next_json(ws: &mut Ws) -> Result<Value, Failure> {
    loop {
        match ws.next().await {
            None => return Err(Failure::connect("connection closed")),
            Some(Err(e)) => return Err(Failure::connect(e.to_string())),
            Some(Ok(Message::Text(text))) => {
                return serde_json::from_str(text.as_str())
                    .map_err(|_| Failure::connect("bad JSON"));
            }
            Some(Ok(Message::Close(_))) => return Err(Failure::connect("closed by relay")),
            Some(Ok(_)) => {}
        }
    }
}

/// The relay's host for failure notes.
fn short(url: &str) -> String {
    Address::parse(url).map(|a| a.host).unwrap_or_default()
}

/// Parses `[label_hex, ...]` for hosts that hand labels over as text.
pub fn labels_from_hex<'a>(items: impl Iterator<Item = &'a str>) -> Vec<[u8; 16]> {
    items.filter_map(parse_hex_label).collect()
}

//! Posting and collecting against fake relays on localhost: plain TCP and WebSocket, no Tor and
//! no network. The relays keep events in memory, answer EVENT with OK, and answer REQ with the
//! stored events whose `#t` tag and `since` match, then EOSE.

use futures_util::{SinkExt, StreamExt};
use nostr::prelude::{Event, EventBuilder, FinalizeEvent, Keys, Kind, Tag};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
use tokio::net::{TcpListener, TcpStream};
use tokio_tungstenite::tungstenite::Message;
use yap_internet::{
    client::{Client, Connector, Io, Timeouts},
    event,
    relays::{self, Address},
};

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Normal,
    /// Answers every EVENT with OK false.
    Refuse,
    /// Accepts connections and never answers.
    Silent,
    /// Sends bad events with the right label, then EOSE.
    Poisoned,
}

#[derive(Clone)]
enum Push {
    /// A stored event, for open subscriptions that match it.
    Event(Event),
    /// Drops every connection.
    Kill,
}

struct FakeRelay {
    url: String,
    events: Arc<Mutex<Vec<Event>>>,
    pushes: tokio::sync::broadcast::Sender<Push>,
    /// Connections accepted so far, and connections still open.
    accepted: Arc<std::sync::atomic::AtomicUsize>,
    open: Arc<std::sync::atomic::AtomicUsize>,
}

impl FakeRelay {
    /// Stores an event as if posted, and sends it to open subscriptions.
    fn publish(&self, ev: Event) {
        self.events.lock().unwrap().push(ev.clone());
        let _ = self.pushes.send(Push::Event(ev));
    }
    fn kill_connections(&self) {
        let _ = self.pushes.send(Push::Kill);
    }
}

async fn start(mode: Mode) -> FakeRelay {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}", listener.local_addr().unwrap());
    let events: Arc<Mutex<Vec<Event>>> = Arc::default();
    let store = events.clone();
    let (pushes, _) = tokio::sync::broadcast::channel::<Push>(64);
    let accepted: Arc<std::sync::atomic::AtomicUsize> = Arc::default();
    let open: Arc<std::sync::atomic::AtomicUsize> = Arc::default();
    let (tx, count_accepted, count_open) = (pushes.clone(), accepted.clone(), open.clone());
    tokio::spawn(async move {
        loop {
            let Ok((tcp, _)) = listener.accept().await else {
                return;
            };
            let store = store.clone();
            let mut pushed = tx.subscribe();
            let (count_accepted, count_open, tx) =
                (count_accepted.clone(), count_open.clone(), tx.clone());
            tokio::spawn(async move {
                let Ok(mut ws) = tokio_tungstenite::accept_async(tcp).await else {
                    return;
                };
                count_accepted.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                count_open.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                struct Leave(Arc<std::sync::atomic::AtomicUsize>);
                impl Drop for Leave {
                    fn drop(&mut self) {
                        self.0.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
                    }
                }
                let _leave = Leave(count_open);
                // Subscriptions on this connection: id and label tag.
                let mut subs: Vec<(Value, String)> = Vec::new();
                if mode == Mode::Silent {
                    while ws.next().await.is_some() {}
                    return;
                }
                loop {
                    let text = tokio::select! {
                        message = ws.next() => match message {
                            Some(Ok(Message::Text(text))) => text,
                            Some(Ok(_)) => continue,
                            _ => return,
                        },
                        push = pushed.recv() => {
                            match push {
                                Ok(Push::Kill) => return,
                                Ok(Push::Event(ev)) => {
                                    for (id, tag) in &subs {
                                        let tagged = ev.tags.iter().any(|t| {
                                            t.as_slice().first().map(String::as_str) == Some("t")
                                                && t.content() == Some(tag.as_str())
                                        });
                                        if tagged {
                                            ws.send(Message::text(json!(["EVENT", id, ev]).to_string()))
                                                .await
                                                .unwrap();
                                        }
                                    }
                                }
                                Err(_) => {}
                            }
                            continue;
                        }
                    };
                    let v: Value = serde_json::from_str(text.as_str()).unwrap();
                    match v[0].as_str() {
                        Some("EVENT") => {
                            let ev = Event::from_json(v[1].to_string()).unwrap();
                            let ok = mode != Mode::Refuse && ev.verify().is_ok();
                            if ok {
                                store.lock().unwrap().push(ev.clone());
                                let _ = tx.send(Push::Event(ev.clone()));
                            }
                            let note = if ok { "" } else { "blocked: not allowed" };
                            ws.send(Message::text(
                                json!(["OK", ev.id.to_hex(), ok, note]).to_string(),
                            ))
                            .await
                            .unwrap();
                        }
                        Some("REQ") => {
                            let filter = &v[2];
                            let tag = filter["#t"][0].as_str().unwrap().to_owned();
                            let since = filter["since"].as_u64().unwrap_or(0);
                            subs.retain(|(id, _)| *id != v[1]);
                            subs.push((v[1].clone(), tag.clone()));
                            assert_eq!(filter["kinds"][0], 4242);
                            let found: Vec<Event> = store
                                .lock()
                                .unwrap()
                                .iter()
                                .filter(|e| e.created_at.as_secs() >= since)
                                .filter(|e| {
                                    e.tags.iter().any(|t| {
                                        t.as_slice().first().map(String::as_str) == Some("t")
                                            && t.content() == Some(tag.as_str())
                                    })
                                })
                                .cloned()
                                .collect();
                            for ev in found {
                                ws.send(Message::text(json!(["EVENT", v[1], ev]).to_string()))
                                    .await
                                    .unwrap();
                            }
                            if mode == Mode::Poisoned {
                                // Wrong signature, wrong label, junk: all must be dropped.
                                let keys = Keys::generate();
                                let other = EventBuilder::new(Kind::Custom(4242), "AAAA")
                                    .tag(Tag::parse(["t".to_owned(), "00".repeat(16)]).unwrap())
                                    .finalize(&keys)
                                    .unwrap();
                                ws.send(Message::text(json!(["EVENT", v[1], other]).to_string()))
                                    .await
                                    .unwrap();
                                ws.send(Message::text(
                                    json!(["EVENT", v[1], {"junk":1}]).to_string(),
                                ))
                                .await
                                .unwrap();
                            }
                            ws.send(Message::text(json!(["EOSE", v[1]]).to_string()))
                                .await
                                .unwrap();
                        }
                        _ => {}
                    }
                }
            });
        }
    });
    FakeRelay {
        url,
        events,
        pushes,
        accepted,
        open,
    }
}

/// A plain TCP connection to the fake relay; counts how many isolation groups were asked for.
struct Local {
    groups: Arc<Mutex<u64>>,
    /// Connections opened, to show that kept ones are reused.
    connects: Arc<std::sync::atomic::AtomicU64>,
    /// Stand-in onion addresses that lead to a local port; any other `.onion` host is unreachable.
    onion_ports: Arc<Mutex<std::collections::HashMap<String, u16>>>,
    /// Every host (and port) dialled, in order.
    dialled: Arc<Mutex<Vec<String>>>,
}

impl Connector for Local {
    type Isolation = u64;
    fn isolation(&self) -> u64 {
        let mut g = self.groups.lock().unwrap();
        *g += 1;
        *g
    }
    async fn connect(&self, address: &Address, _: &u64) -> Result<Box<dyn Io>, String> {
        self.connects
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        self.dialled
            .lock()
            .unwrap()
            .push(format!("{}:{}", address.host, address.port));
        if address.host.ends_with(".onion") {
            // Stand-ins: one that never answers, and one that only takes TLS (`wss`).
            if address.host.starts_with("hang") {
                std::future::pending::<()>().await;
            }
            if address.host.starts_with("tls-only") && !address.tls {
                return Err("onion service refused plain connection".into());
            }
            let port = self.onion_ports.lock().unwrap().get(&address.host).copied();
            let port = port.ok_or("onion service not reachable")?;
            let tcp = TcpStream::connect(("127.0.0.1", port))
                .await
                .map_err(|e| e.to_string())?;
            return Ok(Box::new(tcp));
        }
        let tcp = TcpStream::connect((address.host.as_str(), address.port))
            .await
            .map_err(|e| e.to_string())?;
        Ok(Box::new(tcp))
    }
}

fn client(urls: &[&FakeRelay]) -> (Client<Local>, Arc<Mutex<u64>>) {
    let (client, groups, _) = client_counting(urls);
    (client, groups)
}

fn client_counting(
    urls: &[&FakeRelay],
) -> (
    Client<Local>,
    Arc<Mutex<u64>>,
    Arc<std::sync::atomic::AtomicU64>,
) {
    let (client, groups, connects, _, _) = client_with_onions(urls, Vec::new());
    (client, groups, connects)
}

type OnionPorts = Arc<Mutex<std::collections::HashMap<String, u16>>>;
type Dialled = Arc<Mutex<Vec<String>>>;

/// A client whose relays may list onion addresses (`(clearnet url, onion url)`); the returned map
/// says which local port each stand-in onion host leads to, and the list what was dialled.
fn client_with_onions(
    urls: &[&FakeRelay],
    onions: Vec<(String, String)>,
) -> (
    Client<Local>,
    Arc<Mutex<u64>>,
    Arc<std::sync::atomic::AtomicU64>,
    OnionPorts,
    Dialled,
) {
    let groups = Arc::new(Mutex::new(0));
    let connects = Arc::new(std::sync::atomic::AtomicU64::new(0));
    let onion_ports: OnionPorts = Arc::default();
    let dialled: Dialled = Arc::default();
    let timeouts = Timeouts {
        connect: std::time::Duration::from_secs(2),
        onion: std::time::Duration::from_secs(1),
        request: std::time::Duration::from_millis(800),
    };
    (
        Client::with_onions(
            Local {
                groups: groups.clone(),
                connects: connects.clone(),
                onion_ports: onion_ports.clone(),
                dialled: dialled.clone(),
            },
            urls.iter().map(|r| r.url.clone()).collect(),
            timeouts,
            onions,
        ),
        groups,
        connects,
        onion_ports,
        dialled,
    )
}

const LABEL: [u8; 16] = [9; 16];

#[tokio::test]
async fn a_post_is_stored_by_three_relays_and_collected_with_one_circuit_per_label() {
    let relays: Vec<FakeRelay> =
        futures_util::future::join_all((0..6).map(|_| start(Mode::Normal))).await;
    let refs: Vec<&FakeRelay> = relays.iter().collect();
    let (client, groups) = client(&refs);
    let envelope = vec![0xee; 3000];
    let report = client
        .post(&envelope, &LABEL, 1_900_000_000_000)
        .await
        .unwrap();
    assert_eq!(report.stored, 3);
    assert_eq!(report.tried, 3);
    assert_eq!(*groups.lock().unwrap(), 1, "one post, one isolation group");
    // Exactly the first three of the label's ranking hold it.
    let urls: Vec<String> = relays.iter().map(|r| r.url.clone()).collect();
    let ranked = relays::rank(&LABEL, &urls);
    for (i, url) in ranked.iter().enumerate() {
        let held = relays
            .iter()
            .find(|r| &r.url == url)
            .unwrap()
            .events
            .lock()
            .unwrap()
            .len();
        assert_eq!(held, usize::from(i < 3), "relay {i} of the ranking");
    }

    // Collecting: the same ranking finds it; other labels find nothing; one group per label.
    let before = *groups.lock().unwrap();
    let other = [3u8; 16];
    let got = client.collect(&[(LABEL, 0), (other, 0)]).await.unwrap();
    assert_eq!(*groups.lock().unwrap() - before, 2);
    assert_eq!(got[0].label, LABEL);
    assert_eq!(
        got[0].envelopes,
        vec![envelope.clone()],
        "found once, not once per relay"
    );
    assert!(got[0].answered >= 1);
    assert_eq!(got[0].answered_hosts.len(), got[0].answered);
    assert!(
        got[0].answered_hosts.iter().all(|h| h == "127.0.0.1"),
        "hosts only, no ports or paths"
    );
    assert!(got[1].envelopes.is_empty());
    assert_eq!(got[1].answered, 5, "the first five relays were asked");

    // `since` in the future filters it out.
    let later = client.collect(&[(LABEL, u64::MAX / 2)]).await.unwrap();
    assert!(later[0].envelopes.is_empty());
}

#[tokio::test]
async fn a_refusing_or_silent_relay_is_skipped_down_the_ranking() {
    let mut relays = vec![start(Mode::Refuse).await, start(Mode::Silent).await];
    for _ in 0..4 {
        relays.push(start(Mode::Normal).await);
    }
    let refs: Vec<&FakeRelay> = relays.iter().collect();
    let (client, _) = client(&refs);
    let report = client
        .post(b"sealed", &LABEL, 1_900_000_000_000)
        .await
        .unwrap();
    // Three accepted, and the two bad ones were tried only if they ranked in the way.
    assert_eq!(report.stored, 3);
    assert_eq!(report.stored + report.failures.len(), report.tried);
    let held: usize = relays.iter().map(|r| r.events.lock().unwrap().len()).sum();
    assert_eq!(held, 3);
    for note in &report.failures {
        assert!(
            note.contains("refused") || note.contains("in time"),
            "{note}"
        );
    }
}

#[tokio::test]
async fn when_every_relay_fails_nothing_is_stored_and_it_returns() {
    let relays = [start(Mode::Refuse).await, start(Mode::Silent).await];
    let refs: Vec<&FakeRelay> = relays.iter().collect();
    let (client, _) = client(&refs);
    let started = std::time::Instant::now();
    let report = client
        .post(b"sealed", &LABEL, 1_900_000_000_000)
        .await
        .unwrap();
    assert_eq!(report.stored, 0);
    assert_eq!(report.failures.len(), 2);
    assert!(started.elapsed() < std::time::Duration::from_secs(5));
    // A dead address does not hang either.
    let mut dead = start(Mode::Silent).await;
    dead.url = "ws://127.0.0.1:1".into();
    let (client, _) = client_for(&dead);
    let report = client
        .post(b"sealed", &LABEL, 1_900_000_000_000)
        .await
        .unwrap();
    assert_eq!(report.stored, 0);
}

fn client_for(r: &FakeRelay) -> (Client<Local>, Arc<Mutex<u64>>) {
    client(&[r])
}

#[tokio::test]
async fn bad_events_from_a_relay_are_dropped() {
    let relay = start(Mode::Poisoned).await;
    let (client, _) = client(&[&relay]);
    let good = event::build(b"genuine", &LABEL, 1_900_000_000_000).unwrap();
    relay.events.lock().unwrap().push(good);
    let got = client.collect(&[(LABEL, 0)]).await.unwrap();
    assert_eq!(got[0].envelopes, vec![b"genuine".to_vec()]);
    assert_eq!(got[0].answered, 1);
}

/// Starts relays and returns them in the order `LABEL` ranks them, with the third one silent.
async fn two_good_then_a_silent_one() -> Vec<FakeRelay> {
    let mut relays: Vec<FakeRelay> = Vec::new();
    for _ in 0..4 {
        relays.push(start(Mode::Normal).await);
    }
    // Swap in a silent relay until it ranks third.
    loop {
        let silent = start(Mode::Silent).await;
        let mut urls: Vec<String> = relays.iter().map(|r| r.url.clone()).collect();
        urls.push(silent.url.clone());
        if relays::rank(&LABEL, &urls)[2] == silent.url {
            relays.push(silent);
            return relays;
        }
    }
}

#[tokio::test]
async fn an_early_post_does_not_wait_for_a_silent_third_relay_and_still_hears_the_end() {
    let relays = two_good_then_a_silent_one().await;
    let refs: Vec<&FakeRelay> = relays.iter().collect();
    let (client, _) = client(&refs);
    let seen: Arc<Mutex<Vec<yap_internet::PostProgress>>> = Arc::default();
    let sink = seen.clone();
    let started = std::time::Instant::now();
    let report = client
        .post_early(
            b"sealed",
            &LABEL,
            1_900_000_000_000,
            Arc::new(move |p| sink.lock().unwrap().push(p)),
        )
        .await
        .unwrap();
    assert_eq!(report.stored, 2);
    assert!(report.first_ms <= report.second_ms);
    assert_eq!(report.stored_hosts, vec!["127.0.0.1"; 2]);
    assert!(
        started.elapsed() < std::time::Duration::from_millis(500),
        "waited {:?} for a silent relay",
        started.elapsed()
    );
    // The silent relay gives up after the 800 ms answer limit; the observer then hears the end.
    tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
    let progress = seen.lock().unwrap().clone();
    assert!(
        progress.iter().any(|p| p.stored == 1),
        "the first relay is heard"
    );
    assert!(progress.iter().any(|p| p.stored == 2));
    assert!(progress.iter().all(|p| p.stored_hosts.len() == p.stored));
    assert_eq!(progress.iter().filter(|p| p.finished).count(), 1);
    assert!(progress.last().unwrap().finished);
}

#[tokio::test]
async fn warmed_connections_are_used_by_the_post_and_closed_when_idle() {
    let relays: Vec<FakeRelay> =
        futures_util::future::join_all((0..5).map(|_| start(Mode::Normal))).await;
    let refs: Vec<&FakeRelay> = relays.iter().collect();
    let (client, groups, connects) = client_counting(&refs);
    client.set_idle(std::time::Duration::from_millis(300));
    assert_eq!(client.warm(&LABEL).await.unwrap(), 3);
    assert_eq!(client.kept_connections(), 3);
    let after_warm = connects.load(std::sync::atomic::Ordering::Relaxed);
    assert_eq!(after_warm, 3);
    // Warming again opens nothing new.
    assert_eq!(client.warm(&LABEL).await.unwrap(), 0);

    let report = client
        .post(b"sealed", &LABEL, 1_900_000_000_000)
        .await
        .unwrap();
    assert_eq!(report.stored, 3);
    assert_eq!(report.stored_hosts.len(), 3);
    assert_eq!(
        connects.load(std::sync::atomic::Ordering::Relaxed),
        after_warm,
        "the post used the warm connections"
    );
    assert_eq!(*groups.lock().unwrap(), 1, "one label, one isolation group");

    // Another label gets its own group and its own connections.
    client
        .post(b"x", &[4u8; 16], 1_900_000_000_000)
        .await
        .unwrap();
    assert_eq!(*groups.lock().unwrap(), 2, "labels never share a group");

    // Idle ones are closed.
    tokio::time::sleep(std::time::Duration::from_millis(700)).await;
    assert_eq!(client.kept_connections(), 0);
}

// ---- Live subscriptions ---------------------------------------------------------------------

use std::time::Duration;
use yap_internet::LivePoll;

/// Polls until `want` envelopes have arrived in all (or the time is up).
async fn poll_until(
    live: &yap_internet::LiveSubscription<Local>,
    want: usize,
    limit: Duration,
) -> (Vec<Vec<u8>>, LivePoll) {
    let started = std::time::Instant::now();
    let mut got: Vec<Vec<u8>> = Vec::new();
    loop {
        let mut poll = live.poll(Duration::from_millis(200)).await;
        got.append(&mut poll.envelopes);
        if got.len() >= want || started.elapsed() > limit {
            return (got, poll);
        }
    }
}

async fn wait_for(limit: Duration, mut done: impl FnMut() -> bool) -> bool {
    let started = std::time::Instant::now();
    while started.elapsed() < limit {
        if done() {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    done()
}

fn three_relays_in_ranking(relays: &[FakeRelay]) -> Vec<&FakeRelay> {
    let urls: Vec<String> = relays.iter().map(|r| r.url.clone()).collect();
    relays::rank(&LABEL, &urls)
        .iter()
        .take(3)
        .map(|u| relays.iter().find(|r| &r.url == u).unwrap())
        .collect()
}

#[tokio::test]
async fn a_live_subscription_gives_stored_events_then_new_ones_and_each_once() {
    let relays: Vec<FakeRelay> =
        futures_util::future::join_all((0..4).map(|_| start(Mode::Normal))).await;
    let refs: Vec<&FakeRelay> = relays.iter().collect();
    let (client, groups) = client(&refs);
    let top = three_relays_in_ranking(&relays);

    // One event already stored on two of the three relays (same event id: seen twice).
    let stored = event::build(b"stored-before", &LABEL, 1_900_000_000_000).unwrap();
    top[0].events.lock().unwrap().push(stored.clone());
    top[1].events.lock().unwrap().push(stored);

    let live = client.live_start(&[(LABEL, 0)]);
    assert_eq!(*groups.lock().unwrap(), 1, "one label, one isolation group");
    let (got, poll) = poll_until(&live, 1, Duration::from_secs(5)).await;
    assert_eq!(got, vec![b"stored-before".to_vec()]);
    assert!(poll.open);

    // A relay has said EOSE (all three share one host name here, so it is listed once).
    let mut reported = false;
    for _ in 0..100 {
        let p = live.poll(Duration::ZERO).await;
        if p.results.len() == 1 && p.results[0].answered_hosts == ["127.0.0.1"] {
            reported = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(30)).await;
    }
    assert!(reported, "EOSE is reported by host");

    // A new event published after EOSE arrives live, and the same event from two relays is
    // delivered once.
    let fresh = event::build(b"after-eose", &LABEL, 1_900_000_000_000).unwrap();
    top[0].publish(fresh.clone());
    top[2].publish(fresh);
    let (got, _) = poll_until(&live, 1, Duration::from_secs(5)).await;
    assert_eq!(got, vec![b"after-eose".to_vec()]);
    let more = live.poll(Duration::from_millis(300)).await;
    assert!(
        more.envelopes.is_empty(),
        "delivered once, not once per relay"
    );
    assert_eq!(
        *groups.lock().unwrap(),
        1,
        "no new isolation group was made"
    );

    // A poll with nothing waiting returns at the limit; one with an event returns at once.
    let started = std::time::Instant::now();
    let empty = live.poll(Duration::from_millis(250)).await;
    assert!(empty.envelopes.is_empty());
    assert!(started.elapsed() >= Duration::from_millis(240));
    let late = event::build(b"quick", &LABEL, 1_900_000_000_000).unwrap();
    let waiting = live.poll(Duration::from_secs(5));
    let publisher = async {
        tokio::time::sleep(Duration::from_millis(100)).await;
        top[1].publish(late);
    };
    let started = std::time::Instant::now();
    let (poll, ()) = tokio::join!(waiting, publisher);
    assert_eq!(poll.envelopes, vec![b"quick".to_vec()]);
    assert!(started.elapsed() < Duration::from_secs(2));
}

#[tokio::test]
async fn live_events_are_checked_like_a_collect_and_other_labels_are_not_asked() {
    let relay = start(Mode::Poisoned).await;
    let (client, _) = client(&[&relay]);
    let live = client.live_start(&[(LABEL, 0)]);
    // The poisoned relay sends a wrong-label event and junk before EOSE; neither is delivered.
    assert!(
        wait_for(Duration::from_secs(3), || relay
            .open
            .load(std::sync::atomic::Ordering::Relaxed)
            == 1)
        .await
    );
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(live.poll(Duration::ZERO).await.envelopes.is_empty());
    let good = event::build(b"genuine", &LABEL, 1_900_000_000_000).unwrap();
    relay.publish(good);
    let (got, _) = poll_until(&live, 1, Duration::from_secs(5)).await;
    assert_eq!(got, vec![b"genuine".to_vec()]);
    // An event for another label is not sent to this subscription at all.
    let other = event::build(b"other", &[3u8; 16], 1_900_000_000_000).unwrap();
    relay.publish(other);
    assert!(
        live.poll(Duration::from_millis(300))
            .await
            .envelopes
            .is_empty()
    );
}

#[tokio::test]
async fn a_dropped_relay_reconnects_and_does_not_repeat_what_was_delivered() {
    let relays: Vec<FakeRelay> =
        futures_util::future::join_all((0..3).map(|_| start(Mode::Normal))).await;
    let refs: Vec<&FakeRelay> = relays.iter().collect();
    let (client, _) = client(&refs);
    client.set_live_backoff(vec![Duration::from_millis(50), Duration::from_millis(100)]);
    let live = client.live_start(&[(LABEL, 0)]);
    let accepted = || -> usize {
        relays
            .iter()
            .map(|r| r.accepted.load(std::sync::atomic::Ordering::Relaxed))
            .sum()
    };
    assert!(wait_for(Duration::from_secs(3), || accepted() == 3).await);

    let first = event::build(b"one", &LABEL, 1_900_000_000_000).unwrap();
    relays[0].publish(first);
    let (got, _) = poll_until(&live, 1, Duration::from_secs(5)).await;
    assert_eq!(got, vec![b"one".to_vec()]);

    // Every relay drops its connections; the subscription comes back on its own.
    for r in &relays {
        r.kill_connections();
    }
    assert!(
        wait_for(Duration::from_secs(5), || accepted() >= 6).await,
        "all three reconnected"
    );
    assert!(
        wait_for(Duration::from_secs(5), || relays
            .iter()
            .all(|r| r.open.load(std::sync::atomic::Ordering::Relaxed) == 1))
        .await
    );
    // The event already delivered is asked for again (the overlap) but not delivered twice; a new
    // one published after the reconnect is.
    tokio::time::sleep(Duration::from_millis(200)).await;
    let second = event::build(b"two", &LABEL, 1_900_000_000_000).unwrap();
    relays[1].publish(second);
    let (got, _) = poll_until(&live, 1, Duration::from_secs(5)).await;
    assert_eq!(got, vec![b"two".to_vec()]);
    assert!(
        live.poll(Duration::from_millis(300))
            .await
            .envelopes
            .is_empty()
    );
}

#[tokio::test]
async fn stopping_or_dropping_a_subscription_closes_its_connections_and_update_changes_labels() {
    let relays: Vec<FakeRelay> =
        futures_util::future::join_all((0..3).map(|_| start(Mode::Normal))).await;
    let refs: Vec<&FakeRelay> = relays.iter().collect();
    let (client, groups) = client(&refs);
    let open = || -> usize {
        relays
            .iter()
            .map(|r| r.open.load(std::sync::atomic::Ordering::Relaxed))
            .sum()
    };
    let other = [5u8; 16];
    let live = client.live_start(&[(LABEL, 0)]);
    assert!(wait_for(Duration::from_secs(3), || open() == 3).await);

    // Adding a label opens its own connections on its own group; removing one closes them.
    live.update(&[(LABEL, 0), (other, 0)]);
    assert!(wait_for(Duration::from_secs(3), || open() == 6).await);
    assert_eq!(*groups.lock().unwrap(), 2, "one group per label");
    live.update(&[(other, 0)]);
    assert!(wait_for(Duration::from_secs(3), || open() == 3).await);

    live.stop();
    assert!(
        wait_for(Duration::from_secs(3), || open() == 0).await,
        "stop closes everything"
    );
    let after = live.poll(Duration::from_millis(100)).await;
    assert!(!after.open);

    // Dropping does the same.
    let again = client.live_start(&[(LABEL, 0)]);
    assert!(wait_for(Duration::from_secs(3), || open() == 3).await);
    drop(again);
    assert!(wait_for(Duration::from_secs(3), || open() == 0).await);
}

#[tokio::test]
async fn the_live_queue_is_bounded_and_keeps_the_newest() {
    let relay = start(Mode::Normal).await;
    let (client, _) = client(&[&relay]);
    // 600 stored events: only the newest 500 are kept if nobody polls.
    for i in 0..600u32 {
        relay
            .events
            .lock()
            .unwrap()
            .push(event::build(&i.to_be_bytes(), &LABEL, 1_900_000_000_000).unwrap());
    }
    let live = client.live_start(&[(LABEL, 0)]);
    tokio::time::sleep(Duration::from_millis(2000)).await;
    let poll = live.poll(Duration::ZERO).await;
    assert_eq!(poll.envelopes.len(), 500);
    assert_eq!(
        poll.envelopes.last().unwrap(),
        &599u32.to_be_bytes().to_vec()
    );
}

// ---- Relay health and onion relays ---------------------------------------------------------

/// The key a relay's health is kept under in tests: local relays share a host, so it has the port.
fn health_key(r: &FakeRelay) -> String {
    r.url.trim_start_matches("ws://").to_owned()
}

/// Makes this client's phone think the relay is unhealthy, as three timeouts would.
fn mark_unhealthy(client: &Client<Local>, r: &FakeRelay) {
    let now = yap_internet::health::now_ms();
    for _ in 0..3 {
        client.health().failed(
            &health_key(r),
            &yap_internet::health::Failure::timeout("test"),
            now,
        );
    }
    assert!(client.health().is_unhealthy(&health_key(r), now));
}

fn by_rank<'a>(relays: &'a [FakeRelay], label: &[u8; 16]) -> Vec<&'a FakeRelay> {
    let urls: Vec<String> = relays.iter().map(|r| r.url.clone()).collect();
    relays::rank(label, &urls)
        .iter()
        .map(|u| relays.iter().find(|r| &r.url == u).unwrap())
        .collect()
}

fn held(r: &FakeRelay) -> usize {
    r.events.lock().unwrap().len()
}

#[tokio::test]
async fn a_message_is_found_when_sender_and_receiver_hold_different_health_data() {
    let relays: Vec<FakeRelay> =
        futures_util::future::join_all((0..9).map(|_| start(Mode::Normal))).await;
    let refs: Vec<&FakeRelay> = relays.iter().collect();
    let ranked = by_rank(&relays, &LABEL);
    // (relays the sender thinks unhealthy, relays the receiver thinks unhealthy), by ranking.
    let cases: Vec<(Vec<usize>, Vec<usize>)> = vec![
        (vec![], vec![]),
        (vec![0, 1], vec![]),
        (vec![0, 1], vec![2, 3, 4]),
        (vec![2, 3], vec![0, 1, 2]),
        ((0..9).collect(), (0..9).collect()),
        (vec![], vec![0, 1, 2, 3, 4]),
        (vec![1, 4], vec![0, 2, 3]),
    ];
    for (n, (sender_bad, receiver_bad)) in cases.iter().enumerate() {
        for r in &relays {
            r.events.lock().unwrap().clear();
        }
        let (sender, _) = client(&refs);
        let (receiver, _) = client(&refs);
        for i in sender_bad {
            mark_unhealthy(&sender, ranked[*i]);
        }
        for i in receiver_bad {
            mark_unhealthy(&receiver, ranked[*i]);
        }
        let envelope = format!("case {n}").into_bytes();
        let report = sender
            .post(&envelope, &LABEL, 1_900_000_000_000)
            .await
            .unwrap();
        assert_eq!(report.stored, 3, "case {n}");
        // Wherever the sender skipped to, it stayed inside the first five of the ranking.
        for (i, r) in ranked.iter().enumerate() {
            if held(r) > 0 {
                assert!(i < 5, "case {n}: posted to relay {i} of the ranking");
            }
        }
        // The sender passed over unhealthy relays while it was allowed to.
        if sender_bad.starts_with(&[0, 1]) {
            assert_eq!(held(ranked[0]) + held(ranked[1]), 0, "case {n}");
            assert!([2, 3, 4].iter().all(|i| held(ranked[*i]) == 1), "case {n}");
        }
        let got = receiver.collect(&[(LABEL, 0)]).await.unwrap();
        assert_eq!(got[0].envelopes, vec![envelope], "case {n}: not found");
        // The receiver asked the ranked five, plus one more for each it thinks unhealthy.
        let missing = receiver_bad.iter().filter(|i| **i < 5).count();
        let spare_relays = (5..9).filter(|i| !receiver_bad.contains(i)).count();
        assert_eq!(got[0].answered, 5 + missing.min(spare_relays), "case {n}");
    }
}

/// Six relays, the first of the ranking for `LABEL` being `mode` and the others normal.
async fn first_in_ranking_is(mode: Mode) -> Vec<FakeRelay> {
    loop {
        let mut relays = vec![start(mode).await];
        for _ in 0..5 {
            relays.push(start(Mode::Normal).await);
        }
        let special = relays[0].url.clone();
        let urls: Vec<String> = relays.iter().map(|r| r.url.clone()).collect();
        if relays::rank(&LABEL, &urls)[0] == special {
            return relays;
        }
    }
}

#[tokio::test]
async fn refusals_are_measured_and_a_relay_that_keeps_failing_is_left_alone() {
    let relays = first_in_ranking_is(Mode::Refuse).await;
    let refs: Vec<&FakeRelay> = relays.iter().collect();
    let (client, _) = client(&refs);
    let bad = &relays[0];
    for _ in 0..3 {
        let report = client
            .post(b"sealed", &LABEL, 1_900_000_000_000)
            .await
            .unwrap();
        assert_eq!(report.stored, 3);
        assert_eq!(report.refused.len(), 1);
        assert_eq!(report.refused[0].kind, "blocked");
        assert!(report.failures[0].contains("refused: blocked: not allowed"));
    }
    let snapshot = client.health().snapshot();
    let seen = &snapshot
        .iter()
        .find(|(k, _)| *k == health_key(bad))
        .unwrap()
        .1;
    assert_eq!(seen.refused, 3);
    assert!(seen.last_reason.starts_with("blocked: blocked:"));
    assert!(seen.unhealthy_until_ms > yap_internet::health::now_ms());
    assert!(snapshot.iter().any(|(_, h)| h.ok >= 3));
    // Now it is passed over: no new connection to it, and the post still reaches three relays.
    let before = bad.accepted.load(std::sync::atomic::Ordering::Relaxed);
    let report = client
        .post(b"sealed again", &LABEL, 1_900_000_000_000)
        .await
        .unwrap();
    assert_eq!(report.stored, 3);
    assert!(report.refused.is_empty());
    assert_eq!(
        bad.accepted.load(std::sync::atomic::Ordering::Relaxed),
        before
    );
    // A collector still asks it, and one relay more.
    let got = client.collect(&[(LABEL, 0)]).await.unwrap();
    assert_eq!(got[0].answered, 6);
}

#[tokio::test]
async fn a_live_spare_opens_only_while_a_ranked_relay_is_unhealthy() {
    let relays: Vec<FakeRelay> =
        futures_util::future::join_all((0..6).map(|_| start(Mode::Normal))).await;
    let refs: Vec<&FakeRelay> = relays.iter().collect();
    let ranked = by_rank(&relays, &LABEL);
    let (client, _) = client(&refs);
    mark_unhealthy(&client, ranked[0]);
    let live = client.live_start(&[(LABEL, 0)]);
    // The fourth relay of the ranking stands in; the fifth is not needed.
    assert!(
        wait_for(Duration::from_secs(3), || {
            ranked[3].open.load(std::sync::atomic::Ordering::Relaxed) == 1
        })
        .await
    );
    assert_eq!(
        ranked[4]
            .accepted
            .load(std::sync::atomic::Ordering::Relaxed),
        0
    );
    ranked[3].publish(event::build(b"via the spare", &LABEL, 1_900_000_000_000).unwrap());
    let (got, _) = poll_until(&live, 1, Duration::from_secs(3)).await;
    assert_eq!(got, vec![b"via the spare".to_vec()]);
}

fn onion_pair(relay: &FakeRelay, name: &str) -> (String, String) {
    (relay.url.clone(), format!("{name}.onion"))
}

fn port_of(relay: &FakeRelay) -> u16 {
    relay.url.rsplit(':').next().unwrap().parse().unwrap()
}

#[tokio::test]
async fn the_clearnet_address_is_used_until_a_probe_has_proved_the_onion_route() {
    let relay = start(Mode::Normal).await;
    let (client, _, _, ports, dialled) =
        client_with_onions(&[&relay], vec![onion_pair(&relay, "hang-forever")]);
    // A hanging onion service is never dialled by real traffic, so nothing waits for it.
    let started = std::time::Instant::now();
    let report = client
        .post(b"first", &LABEL, 1_900_000_000_000)
        .await
        .unwrap();
    let got = client.collect(&[(LABEL, 0)]).await.unwrap();
    assert_eq!(report.stored, 1);
    assert_eq!(got[0].envelopes, vec![b"first".to_vec()]);
    assert!(started.elapsed() < Duration::from_millis(900));
    assert_eq!(*dialled.lock().unwrap(), vec![health_key(&relay); 2]);

    // The probe is the only thing that dials it: it fails (short limit), is not repeated within the
    // back-off, and real traffic still goes to clearnet.
    let probed = client.probe_onions().await.unwrap();
    assert_eq!(probed.len(), 1);
    assert_eq!(probed[0].works, None);
    assert!(
        client.probe_onions().await.unwrap().is_empty(),
        "once per back-off"
    );
    let seen = &client.health().snapshot()[0].1;
    assert!(
        seen.last_reason.starts_with("connect-failed: onion:")
            || seen.last_reason.starts_with("timeout")
    );
    assert_eq!(seen.onion_scheme, None);
    assert_eq!(
        seen.unhealthy_until_ms, 0,
        "the relay itself is not unhealthy"
    );
    dialled.lock().unwrap().clear();
    let got = client.collect(&[(LABEL, 0)]).await.unwrap();
    assert_eq!(got[0].envelopes, vec![b"first".to_vec()]);
    assert_eq!(*dialled.lock().unwrap(), vec![health_key(&relay)]);
    let _ = ports;
}

#[tokio::test]
async fn a_probe_that_connects_makes_the_onion_route_preferred_with_the_scheme_that_worked() {
    // Plain `ws` works.
    let relay = start(Mode::Normal).await;
    let (client, _, _, ports, dialled) =
        client_with_onions(&[&relay], vec![onion_pair(&relay, "plain")]);
    ports
        .lock()
        .unwrap()
        .insert("plain.onion".into(), port_of(&relay));
    let probed = client.probe_onions().await.unwrap();
    assert_eq!(probed[0].works, Some("ws"));
    assert_eq!(client.health().snapshot()[0].1.onion_scheme, Some("ws"));
    dialled.lock().unwrap().clear();
    let report = client
        .post(b"via onion", &LABEL, 1_900_000_000_000)
        .await
        .unwrap();
    assert_eq!(report.stored, 1);
    assert_eq!(*dialled.lock().unwrap(), vec!["plain.onion:80".to_owned()]);
    assert_eq!(held(&relay), 1, "the same relay and the same storage");
    assert!(
        client.probe_onions().await.unwrap().is_empty(),
        "nothing left to prove"
    );

    // Only TLS works: `ws` is tried first, then `wss`.
    let relay = start(Mode::Normal).await;
    let (client, _, _, ports, dialled) =
        client_with_onions(&[&relay], vec![onion_pair(&relay, "tls-only")]);
    ports
        .lock()
        .unwrap()
        .insert("tls-only.onion".into(), port_of(&relay));
    let probed = client.probe_onions().await.unwrap();
    assert_eq!(probed[0].works, Some("wss"));
    assert_eq!(
        *dialled.lock().unwrap(),
        vec![
            "tls-only.onion:80".to_owned(),
            "tls-only.onion:443".to_owned()
        ]
    );
}

#[tokio::test]
async fn a_preferred_onion_route_that_fails_falls_straight_back_and_is_dropped() {
    let relay = start(Mode::Normal).await;
    let (client, _, _, ports, dialled) =
        client_with_onions(&[&relay], vec![onion_pair(&relay, "plain")]);
    ports
        .lock()
        .unwrap()
        .insert("plain.onion".into(), port_of(&relay));
    assert_eq!(client.probe_onions().await.unwrap()[0].works, Some("ws"));
    // The onion service goes away.
    ports.lock().unwrap().clear();
    dialled.lock().unwrap().clear();
    let started = std::time::Instant::now();
    let report = client
        .post(b"still sent", &LABEL, 1_900_000_000_000)
        .await
        .unwrap();
    assert_eq!(report.stored, 1);
    assert!(started.elapsed() < Duration::from_millis(900));
    assert_eq!(
        *dialled.lock().unwrap(),
        vec!["plain.onion:80".to_owned(), health_key(&relay)],
        "one onion try, then clearnet in the same post"
    );
    let seen = &client.health().snapshot()[0].1;
    assert_eq!(seen.onion_scheme, None, "preference dropped");
    assert_eq!(seen.connect_failed, 1);
    assert_eq!(seen.unhealthy_until_ms, 0);
    // The next connection does not try the onion route again.
    dialled.lock().unwrap().clear();
    client.collect(&[(LABEL, 0)]).await.unwrap();
    assert_eq!(*dialled.lock().unwrap(), vec![health_key(&relay)]);
}

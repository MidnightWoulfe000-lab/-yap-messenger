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

struct FakeRelay {
    url: String,
    events: Arc<Mutex<Vec<Event>>>,
}

async fn start(mode: Mode) -> FakeRelay {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}", listener.local_addr().unwrap());
    let events: Arc<Mutex<Vec<Event>>> = Arc::default();
    let store = events.clone();
    tokio::spawn(async move {
        loop {
            let Ok((tcp, _)) = listener.accept().await else {
                return;
            };
            let store = store.clone();
            tokio::spawn(async move {
                let Ok(mut ws) = tokio_tungstenite::accept_async(tcp).await else {
                    return;
                };
                if mode == Mode::Silent {
                    while ws.next().await.is_some() {}
                    return;
                }
                while let Some(Ok(Message::Text(text))) = ws.next().await {
                    let v: Value = serde_json::from_str(text.as_str()).unwrap();
                    match v[0].as_str() {
                        Some("EVENT") => {
                            let ev = Event::from_json(v[1].to_string()).unwrap();
                            let ok = mode != Mode::Refuse && ev.verify().is_ok();
                            if ok {
                                store.lock().unwrap().push(ev.clone());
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
    FakeRelay { url, events }
}

/// A plain TCP connection to the fake relay; counts how many isolation groups were asked for.
struct Local {
    groups: Arc<Mutex<u64>>,
}

impl Connector for Local {
    type Isolation = u64;
    fn isolation(&self) -> u64 {
        let mut g = self.groups.lock().unwrap();
        *g += 1;
        *g
    }
    async fn connect(&self, address: &Address, _: &u64) -> Result<Box<dyn Io>, String> {
        let tcp = TcpStream::connect((address.host.as_str(), address.port))
            .await
            .map_err(|e| e.to_string())?;
        Ok(Box::new(tcp))
    }
}

fn client(urls: &[&FakeRelay]) -> (Client<Local>, Arc<Mutex<u64>>) {
    let groups = Arc::new(Mutex::new(0));
    let timeouts = Timeouts {
        connect: std::time::Duration::from_secs(2),
        request: std::time::Duration::from_millis(800),
    };
    (
        Client::new(
            Local {
                groups: groups.clone(),
            },
            urls.iter().map(|r| r.url.clone()).collect(),
            timeouts,
        ),
        groups,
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
    let dead = FakeRelay {
        url: "ws://127.0.0.1:1".into(),
        events: Arc::default(),
    };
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

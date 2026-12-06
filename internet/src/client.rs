//! Posting and collecting over any [`Connector`]. Tor is one connector; the tests use a plain
//! local socket.

use crate::event::{self, parse_hex_label};
use crate::relays::{self, Address, COLLECT_FROM, POST_TO};
use futures_util::{SinkExt, StreamExt, stream};
use nostr::prelude::{Event, EventId};
use serde_json::{Value, json};
use std::{collections::HashSet, future::Future, sync::Arc, time::Duration};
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
    /// Waiting for a relay's answer to one post or one request.
    pub request: Duration,
}

impl Default for Timeouts {
    fn default() -> Self {
        Self {
            connect: Duration::from_secs(20),
            request: Duration::from_secs(15),
        }
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct PostReport {
    /// Relays that said the event is stored.
    pub stored: usize,
    /// Relays tried.
    pub tried: usize,
    /// Why the others failed (relay host and reason; no label or message content).
    pub failures: Vec<String>,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct LabelResult {
    pub label: [u8; 16],
    /// Relays that answered the request to its end.
    pub answered: usize,
    /// Distinct, verified envelopes.
    pub envelopes: Vec<Vec<u8>>,
}

/// More events than this from one relay for one label in one request are ignored.
const MAX_EVENTS_PER_REQUEST: usize = 200;
/// Labels collected at once; each has its own Tor circuit.
const LABELS_AT_ONCE: usize = 3;
/// One WebSocket message: the largest event with its JSON, plus room.
const MAX_MESSAGE: usize = 256 * 1024;

pub struct Client<C: Connector> {
    connector: Arc<C>,
    relays: Vec<String>,
    timeouts: Timeouts,
}

impl<C: Connector> Client<C> {
    pub fn new(connector: C, relays: Vec<String>, timeouts: Timeouts) -> Self {
        Self {
            connector: Arc::new(connector),
            relays,
            timeouts,
        }
    }

    /// The connector, for direct hand-over and wake-ups.
    pub fn connector(&self) -> &Arc<C> {
        &self.connector
    }

    /// Posts one envelope: to the first three relays of the label's ranking that accept it, going
    /// down the list when one refuses or fails.
    pub async fn post(
        &self,
        envelope: &[u8],
        label: &[u8; 16],
        expires_ms: u64,
    ) -> Result<PostReport, String> {
        let built = event::build(envelope, label, expires_ms)?;
        self.connector.ready().await?;
        let isolation = self.connector.isolation();
        let ranked = relays::rank(label, &self.relays);
        let mut report = PostReport::default();
        let mut next = 0;
        while report.stored < POST_TO && next < ranked.len() {
            let take = (POST_TO - report.stored).min(ranked.len() - next);
            let batch = &ranked[next..next + take];
            next += take;
            let results = futures_util::future::join_all(
                batch
                    .iter()
                    .map(|url| self.post_one(url, &built, &isolation)),
            )
            .await;
            for (url, result) in batch.iter().zip(results) {
                report.tried += 1;
                match result {
                    Ok(()) => report.stored += 1,
                    Err(reason) => report.failures.push(format!("{}: {reason}", short(url))),
                }
            }
        }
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
        let asked = &ranked[..COLLECT_FROM.min(ranked.len())];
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
        for events in answers.into_iter().flatten() {
            result.answered += 1;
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

    async fn open(&self, url: &str, isolation: &C::Isolation) -> Result<Ws, String> {
        let address = Address::parse(url)?;
        let work = async {
            let stream = self.connector.connect(&address, isolation).await?;
            let config = WebSocketConfig::default()
                .max_message_size(Some(MAX_MESSAGE))
                .max_frame_size(Some(MAX_MESSAGE));
            let (ws, _) =
                tokio_tungstenite::client_async_with_config(url.to_owned(), stream, Some(config))
                    .await
                    .map_err(|e| format!("websocket: {e}"))?;
            Ok::<Ws, String>(ws)
        };
        match tokio::time::timeout(self.timeouts.connect, work).await {
            Ok(r) => r,
            Err(_) => Err("connect timed out".into()),
        }
    }

    async fn post_one(
        &self,
        url: &str,
        built: &Event,
        isolation: &C::Isolation,
    ) -> Result<(), String> {
        let mut ws = self.open(url, isolation).await?;
        let sent = ws
            .send(Message::text(json!(["EVENT", built]).to_string()))
            .await;
        let result = match sent {
            Err(e) => Err(e.to_string()),
            Ok(()) => {
                let id = built.id.to_hex();
                let wait = async {
                    loop {
                        match next_json(&mut ws).await? {
                            v if v[0] == "OK" && v[1] == id.as_str() => {
                                return if v[2] == true {
                                    Ok(())
                                } else {
                                    Err(format!(
                                        "refused: {}",
                                        v[3].as_str()
                                            .unwrap_or("no reason")
                                            .chars()
                                            .take(80)
                                            .collect::<String>()
                                    ))
                                };
                            }
                            v if v[0] == "NOTICE" => return Err("relay sent a notice".to_owned()),
                            _ => {}
                        }
                    }
                };
                match tokio::time::timeout(self.timeouts.request, wait).await {
                    Ok(r) => r,
                    Err(_) => Err("no answer in time".into()),
                }
            }
        };
        let _ = ws.close(None).await;
        result
    }

    /// `Ok(events)` once the relay has sent EOSE (or the request ran out of time with some events).
    async fn collect_one(
        &self,
        url: &str,
        label: &[u8; 16],
        since: u64,
        isolation: &C::Isolation,
    ) -> Result<Vec<Event>, String> {
        let mut ws = self.open(url, isolation).await?;
        let request =
            json!(["REQ", "yap", {"kinds":[event::KIND], "#t":[event::hex(label)], "since":since}]);
        ws.send(Message::text(request.to_string()))
            .await
            .map_err(|e| e.to_string())?;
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
                    return Err("relay refused the request".to_owned());
                }
            }
        };
        let outcome = tokio::time::timeout(self.timeouts.request, wait).await;
        let _ = ws
            .send(Message::text(json!(["CLOSE", "yap"]).to_string()))
            .await;
        let _ = ws.close(None).await;
        match outcome {
            Ok(Ok(())) => Ok(events),
            Ok(Err(e)) => Err(e),
            // Out of time: keep what arrived, but do not count the relay as having answered fully.
            Err(_) if !finished && !events.is_empty() => Ok(events),
            Err(_) => Err("no answer in time".into()),
        }
    }
}

async fn next_json(ws: &mut Ws) -> Result<Value, String> {
    loop {
        match ws.next().await {
            None => return Err("connection closed".into()),
            Some(Err(e)) => return Err(e.to_string()),
            Some(Ok(Message::Text(text))) => {
                return serde_json::from_str(text.as_str()).map_err(|_| "bad JSON".to_owned());
            }
            Some(Ok(Message::Close(_))) => return Err("closed by relay".into()),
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

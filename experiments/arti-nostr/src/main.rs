//! Measures Arti and public Nostr relays for Yap's "Internet v2" proposal (step 2).
//! Everything sent is random bytes that expire within an hour.

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use arti_client::{StreamPrefs, TorClient, TorClientConfig, config::TorClientConfigBuilder};
use base64::{Engine, engine::general_purpose::STANDARD};
use futures_util::{SinkExt, StreamExt};
use nostr::prelude::{FinalizeEvent, Event, EventBuilder, Keys, Kind, Tag, Timestamp};
use rand::{Rng, seq::SliceRandom};
use serde_json::{Value, json};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio_tungstenite::{WebSocketStream, tungstenite::Message};

type Tor = TorClient<tor_rtcompat::PreferredRuntime>;

const RELAYS: [&str; 6] = [
    "relay.damus.io",
    "nos.lol",
    "relay.nostr.band",
    "nostr.mom",
    "relay.primal.net",
    "offchain.pub",
];
// A regular kind (1000-9999) so relays store it, with no real meaning.
const TEST_KIND: u16 = 4242;
const STEP_TIMEOUT: Duration = Duration::from_secs(30);

trait Io: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Io for T {}
type Ws = WebSocketStream<Box<dyn Io>>;

fn ms(t: Instant) -> u64 {
    t.elapsed().as_millis() as u64
}

fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs()
}

fn random_hex(n: usize) -> String {
    let mut b = vec![0u8; n];
    rand::rng().fill(&mut b[..]);
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// Opens TCP over Tor, then TLS, then the WebSocket. Returns the stream and the timings.
#[allow(deprecated)] // ring provider is fine for a measurement tool
async fn connect(tor: &Tor, host: &str, prefs: &StreamPrefs) -> Result<(Ws, Value), String> {
    let t = Instant::now();
    let tcp = tor.connect_with_prefs((host, 443), prefs).await.map_err(|e| format!("tor connect: {e}"))?;
    let tor_ms = ms(t);

    let t = Instant::now();
    let roots = rustls::RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let provider = std::sync::Arc::new(rustls::crypto::ring::default_provider());
    let cfg = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| e.to_string())?
        .with_root_certificates(roots)
        .with_no_client_auth();
    let name = rustls::pki_types::ServerName::try_from(host.to_string()).map_err(|e| e.to_string())?;
    let tls = tokio_rustls::TlsConnector::from(std::sync::Arc::new(cfg))
        .connect(name, tcp)
        .await
        .map_err(|e| format!("tls: {e}"))?;
    let tls_ms = ms(t);

    let t = Instant::now();
    let boxed: Box<dyn Io> = Box::new(tls);
    let (ws, _) = tokio_tungstenite::client_async(format!("wss://{host}/"), boxed)
        .await
        .map_err(|e| format!("websocket: {e}"))?;
    let ws_ms = ms(t);
    Ok((ws, json!({"tor_connect_ms": tor_ms, "tls_ms": tls_ms, "websocket_ms": ws_ms, "total_ms": tor_ms + tls_ms + ws_ms})))
}

async fn next_json(ws: &mut Ws) -> Result<Value, String> {
    loop {
        match tokio::time::timeout(STEP_TIMEOUT, ws.next()).await {
            Err(_) => return Err("timeout".into()),
            Ok(None) => return Err("closed".into()),
            Ok(Some(Err(e))) => return Err(e.to_string()),
            Ok(Some(Ok(Message::Text(s)))) => return serde_json::from_str(s.as_str()).map_err(|e| e.to_string()),
            Ok(Some(Ok(Message::Close(f)))) => return Err(format!("closed by relay: {f:?}")),
            Ok(Some(Ok(_))) => {}
        }
    }
}

fn build_event(label: &str, content: String) -> Result<Event, String> {
    let expires = Timestamp::from_secs(now_secs() + 3600);
    EventBuilder::new(Kind::Custom(TEST_KIND), content)
        .tag(Tag::parse(["t", label]).map_err(|e| e.to_string())?)
        .tag(Tag::expiration(expires))
        .finalize(&Keys::generate()) // fresh key, used once
        .map_err(|e| e.to_string())
}

/// Sends one event and waits for the relay's OK.
async fn post(ws: &mut Ws, event: &Event) -> Value {
    let t = Instant::now();
    let msg = json!(["EVENT", event]).to_string();
    if let Err(e) = ws.send(Message::text(msg)).await {
        return json!({"error": e.to_string()});
    }
    loop {
        match next_json(ws).await {
            Err(e) => return json!({"error": e, "ms": ms(t)}),
            Ok(v) if v[0] == "OK" && v[1] == event.id.to_hex() => {
                return json!({"accepted": v[2], "message": v[3], "ms": ms(t)});
            }
            Ok(v) if v[0] == "NOTICE" => return json!({"notice": v[1], "ms": ms(t)}),
            Ok(_) => {}
        }
    }
}

/// Asks for `{"#t":[label]}` and checks the same event id comes back.
async fn collect(ws: &mut Ws, label: &str, id: &str) -> Value {
    let t = Instant::now();
    let req = json!(["REQ", "yap", {"#t": [label]}]).to_string();
    if let Err(e) = ws.send(Message::text(req)).await {
        return json!({"error": e.to_string()});
    }
    let mut found: Option<u64> = None;
    loop {
        match next_json(ws).await {
            Err(e) => return json!({"error": e, "found": found.is_some(), "ms": ms(t)}),
            Ok(v) if v[0] == "EVENT" && v[2]["id"] == id => found = Some(ms(t)),
            Ok(v) if v[0] == "EOSE" => return json!({"found": found.is_some(), "found_ms": found, "eose_ms": ms(t)}),
            Ok(v) if v[0] == "CLOSED" || v[0] == "NOTICE" => {
                return json!({"found": found.is_some(), "relay_said": v, "ms": ms(t)});
            }
            Ok(_) => {}
        }
    }
}

async fn test_relay(tor: &Tor, host: &str, big: bool) -> Value {
    let label = random_hex(16);
    let mut bytes = [0u8; 600];
    rand::rng().fill(&mut bytes[..]);
    let event = match build_event(&label, STANDARD.encode(bytes)) {
        Ok(e) => e,
        Err(e) => return json!({"relay": host, "error": e}),
    };
    let id = event.id.to_hex();
    let mut out = json!({"relay": host, "event_id": id, "label": label});

    // Posting: its own isolation group, so its own circuit.
    let mut post_prefs = StreamPrefs::new();
    post_prefs.new_isolation_group();
    match connect(tor, host, &post_prefs).await {
        Err(e) => {
            out["post_connect_error"] = e.into();
            return out;
        }
        Ok((mut ws, timings)) => {
            out["post_connect"] = timings;
            out["post"] = post(&mut ws, &event).await;
            if big {
                let mut raw = vec![0u8; 45_000]; // 60,000 characters once base64 encoded
                rand::rng().fill(&mut raw[..]);
                out["big_event_content_chars"] = 60_000.into();
                out["big_event_post"] = match build_event(&random_hex(16), STANDARD.encode(raw)) {
                    Ok(e) => post(&mut ws, &e).await,
                    Err(e) => json!({"error": e}),
                };
            }
            let _ = ws.close(None).await;
        }
    }

    // Collecting: a different isolation group, so a different circuit.
    let mut get_prefs = StreamPrefs::new();
    get_prefs.new_isolation_group();
    match connect(tor, host, &get_prefs).await {
        Err(e) => out["collect_connect_error"] = e.into(),
        Ok((mut ws, timings)) => {
            out["collect_connect"] = timings;
            out["collect"] = collect(&mut ws, &label, &id).await;
            let _ = ws.close(None).await;
        }
    }
    out
}

#[tokio::main]
async fn main() {
    let dir = std::env::args().nth(1).expect("usage: arti-nostr <state-dir>");
    let base = std::path::Path::new(&dir);
    let warm = base.join("cache").exists();
    let cfg: TorClientConfig = TorClientConfigBuilder::from_directories(base.join("state"), base.join("cache"))
        .build()
        .expect("config");

    let t = Instant::now();
    let tor = match TorClient::create_bootstrapped(cfg).await {
        Ok(c) => c,
        Err(e) => {
            println!("{}", json!({"bootstrap_error": e.to_string(), "ms_before_error": ms(t)}));
            std::process::exit(1);
        }
    };
    let bootstrap_ms = ms(t);

    // Relay hosts may be given after the directory; otherwise three are picked at random.
    let mut relays: Vec<String> = std::env::args().skip(2).collect();
    if relays.is_empty() {
        let mut all = RELAYS.to_vec();
        all.shuffle(&mut rand::rng());
        relays = all.into_iter().take(3).map(String::from).collect();
    }
    let mut results = Vec::new();
    for (i, host) in relays.iter().enumerate() {
        results.push(test_relay(&tor, host, i == 0).await);
    }
    let summary = json!({
        "run": if warm { "warm (cache dir existed)" } else { "cold (empty dir)" },
        "bootstrap_ms": bootstrap_ms,
        "event_kind": TEST_KIND,
        "relays": results,
    });
    println!("{}", serde_json::to_string_pretty(&summary).unwrap());
}

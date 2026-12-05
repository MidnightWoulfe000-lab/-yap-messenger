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
    match tokio::time::timeout(Duration::from_secs(90), connect_inner(tor, host, prefs)).await {
        Ok(r) => r,
        Err(_) => Err("whole connection attempt timed out after 90 s".into()),
    }
}

#[allow(deprecated)]
async fn connect_inner(tor: &Tor, host: &str, prefs: &StreamPrefs) -> Result<(Ws, Value), String> {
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

/// Decodes an HTTP/1.1 chunked body.
fn dechunk(mut b: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    while let Some(p) = b.windows(2).position(|w| w == b"\r\n") {
        let size = usize::from_str_radix(std::str::from_utf8(&b[..p]).unwrap_or("0").split(';').next().unwrap_or("0").trim(), 16).unwrap_or(0);
        if size == 0 || b.len() < p + 2 + size {
            break;
        }
        out.extend_from_slice(&b[p + 2..p + 2 + size]);
        b = &b[(p + 2 + size + 2).min(b.len())..];
    }
    out
}

/// NIP-11: HTTPS GET of the relay's information document, through Tor.
#[allow(deprecated)]
async fn nip11(tor: &Tor, host: &str) -> Value {
    let t = Instant::now();
    let work = async {
        let mut prefs = StreamPrefs::new();
        prefs.new_isolation_group();
        let tcp = tor.connect_with_prefs((host, 443), &prefs).await.map_err(|e| format!("tor connect: {e}"))?;
        let roots = rustls::RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        let provider = std::sync::Arc::new(rustls::crypto::ring::default_provider());
        let cfg = rustls::ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .map_err(|e| e.to_string())?
            .with_root_certificates(roots)
            .with_no_client_auth();
        let name = rustls::pki_types::ServerName::try_from(host.to_string()).map_err(|e| e.to_string())?;
        let mut tls = tokio_rustls::TlsConnector::from(std::sync::Arc::new(cfg))
            .connect(name, tcp)
            .await
            .map_err(|e| format!("tls: {e}"))?;
        let req = format!("GET / HTTP/1.1\r\nHost: {host}\r\nAccept: application/nostr+json\r\nAccept-Encoding: identity\r\nUser-Agent: yap-arti-nostr-survey\r\nConnection: close\r\n\r\n");
        tokio::io::AsyncWriteExt::write_all(&mut tls, req.as_bytes()).await.map_err(|e| e.to_string())?;
        tokio::io::AsyncWriteExt::flush(&mut tls).await.map_err(|e| e.to_string())?;
        let mut buf = Vec::new();
        let mut chunk = [0u8; 8192];
        let mut last_err = String::new();
        while buf.len() < 1_000_000 {
            // Stop as soon as the whole body has arrived: some servers ignore "Connection: close".
            if let Some(h) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                let head = String::from_utf8_lossy(&buf[..h]).to_ascii_lowercase();
                let body = &buf[h + 4..];
                let len = head.lines().find_map(|l| l.strip_prefix("content-length:").and_then(|v| v.trim().parse::<usize>().ok()));
                if len.is_some_and(|n| body.len() >= n) || (head.contains("transfer-encoding: chunked") && body.ends_with(b"0\r\n\r\n")) {
                    break;
                }
            }
            match tokio::time::timeout(Duration::from_secs(15), tokio::io::AsyncReadExt::read(&mut tls, &mut chunk)).await {
                Ok(Ok(0)) => break,
                Ok(Ok(n)) => buf.extend_from_slice(&chunk[..n]),
                Ok(Err(e)) => {
                    last_err = e.to_string();
                    break;
                }
                Err(_) => {
                    last_err = "read timed out".into();
                    break;
                }
            }
        }
        let split = buf.windows(4).position(|w| w == b"\r\n\r\n").ok_or(format!("no HTTP response ({} bytes read, {last_err})", buf.len()))?;
        let head = String::from_utf8_lossy(&buf[..split]).to_string();
        let status = head.lines().next().unwrap_or("").to_string();
        let body = &buf[split + 4..];
        let body = if head.to_ascii_lowercase().contains("transfer-encoding: chunked") { dechunk(body) } else { body.to_vec() };
        Ok::<_, String>((status, serde_json::from_slice::<Value>(&body).ok(), String::from_utf8_lossy(&body[..body.len().min(120)]).to_string()))
    };
    match tokio::time::timeout(Duration::from_secs(60), work).await {
        Err(_) => json!({"error": "timed out after 60 s", "ms": ms(t)}),
        Ok(Err(e)) => json!({"error": e, "ms": ms(t)}),
        Ok(Ok((status, Some(doc), _))) => {
            let l = &doc["limitation"];
            json!({"status": status, "ms": ms(t), "software": doc["software"], "version": doc["version"],
                "limitation": {
                    "auth_required": l["auth_required"], "payment_required": l["payment_required"],
                    "restricted_writes": l["restricted_writes"], "max_message_length": l["max_message_length"],
                    "max_content_length": l["max_content_length"], "min_pow_difficulty": l["min_pow_difficulty"],
                    "max_event_tags": l["max_event_tags"]},
                "retention": doc["retention"], "supported_nips": doc["supported_nips"]})
        }
        Ok(Ok((status, None, head))) => json!({"status": status, "ms": ms(t), "note": "not a JSON document", "body_start": head}),
    }
}

fn pass(a: &Value) -> bool {
    a["post"]["accepted"] == true && a["collect"]["found"] == true
}

/// One 60,000-character event on its own connection.
async fn big_post(tor: &Tor, host: &str) -> Value {
    let mut prefs = StreamPrefs::new();
    prefs.new_isolation_group();
    match connect(tor, host, &prefs).await {
        Err(e) => json!({"connect_error": e}),
        Ok((mut ws, _)) => {
            let mut raw = vec![0u8; 45_000];
            rand::rng().fill(&mut raw[..]);
            let r = match build_event(&random_hex(16), STANDARD.encode(raw)) {
                Ok(e) => post(&mut ws, &e).await,
                Err(e) => json!({"error": e}),
            };
            let _ = ws.close(None).await;
            r
        }
    }
}

async fn survey_relay(tor: std::sync::Arc<Tor>, host: String) -> Value {
    let info = nip11(&tor, &host).await;
    let l = &info["limitation"];
    let mut out = json!({"relay": host, "nip11": info});
    if l["payment_required"] == true || l["auth_required"] == true {
        out["skipped"] = if l["payment_required"] == true { "payment required (NIP-11)" } else { "auth required (NIP-11)" }.into();
        return out;
    }
    let mut attempts = Vec::new();
    for i in 0..3 {
        if i > 0 {
            tokio::time::sleep(Duration::from_secs(5)).await;
        }
        let mut a = test_relay(&tor, &host, false).await;
        a["pass"] = pass(&a).into();
        attempts.push(a);
    }
    let passes = attempts.iter().filter(|a| a["pass"] == true).count();
    out["attempts"] = attempts.into();
    out["round_trips_passed"] = passes.into();
    if passes >= 2 {
        out["big_event_60000_chars"] = big_post(&tor, &host).await;
    }
    out
}

/// `arti-nostr nip11 <state-dir> <relays.txt> <out.json>`: only the NIP-11 documents, five at a time.
async fn nip11_only(tor: std::sync::Arc<Tor>, list: &str, out_path: &str) {
    let hosts: Vec<String> = std::fs::read_to_string(list)
        .expect("relay list")
        .lines()
        .map(|l| l.split('#').next().unwrap_or("").trim().to_string())
        .filter(|l| !l.is_empty())
        .collect();
    let sem = std::sync::Arc::new(tokio::sync::Semaphore::new(5));
    let mut tasks = Vec::new();
    for h in hosts {
        let (tor, sem) = (tor.clone(), sem.clone());
        tasks.push(tokio::spawn(async move {
            let _p = sem.acquire().await.unwrap();
            let mut r = nip11(&tor, &h).await;
            if r.get("error").is_some() {
                // one more try over a different circuit
                tokio::time::sleep(Duration::from_secs(5)).await;
                let first = r["error"].clone();
                r = nip11(&tor, &h).await;
                r["first_try_error"] = first;
            }
            json!({"relay": h, "nip11": r})
        }));
    }
    let mut results = Vec::new();
    for t in tasks {
        results.push(t.await.unwrap());
    }
    std::fs::write(out_path, serde_json::to_string_pretty(&json!({"date": "2026-12-05", "relays": results})).unwrap()).unwrap();
}

/// `arti-nostr survey <state-dir> <relays.txt> <out.json>`: NIP-11 then three round trips per relay,
/// five relays at a time.
async fn survey(tor: std::sync::Arc<Tor>, bootstrap_ms: u64, list: &str, out_path: &str) {
    let hosts: Vec<String> = std::fs::read_to_string(list)
        .expect("relay list")
        .lines()
        .map(|l| l.split('#').next().unwrap_or("").trim().to_string())
        .filter(|l| !l.is_empty())
        .collect();
    let sem = std::sync::Arc::new(tokio::sync::Semaphore::new(5));
    let mut tasks = Vec::new();
    for h in hosts {
        let (tor, sem) = (tor.clone(), sem.clone());
        tasks.push(tokio::spawn(async move {
            let _p = sem.acquire().await.unwrap();
            let r = survey_relay(tor, h.clone()).await;
            eprintln!("done {h}: passed {}", r["round_trips_passed"]);
            r
        }));
    }
    let mut results = Vec::new();
    for t in tasks {
        results.push(t.await.unwrap());
    }
    let summary = json!({"date": "2026-12-05", "bootstrap_ms": bootstrap_ms, "event_kind": TEST_KIND, "relays": results});
    std::fs::write(out_path, serde_json::to_string_pretty(&summary).unwrap()).unwrap();
}

#[tokio::main]
async fn main() {
    let mut args: Vec<String> = std::env::args().collect();
    let survey_mode = args.get(1).map(|a| a == "survey").unwrap_or(false);
    let nip11_mode = args.get(1).map(|a| a == "nip11").unwrap_or(false);
    if survey_mode || nip11_mode {
        args.remove(1);
    }
    let dir = args.get(1).cloned().expect("usage: arti-nostr <state-dir> | arti-nostr survey <state-dir> <relays.txt> <out.json>");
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

    if nip11_mode {
        nip11_only(tor, &args[2], &args[3]).await;
        return;
    }
    if survey_mode {
        survey(tor, bootstrap_ms, &args[2], &args[3]).await;
        return;
    }

    // Relay hosts may be given after the directory; otherwise three are picked at random.
    let mut relays: Vec<String> = args.iter().skip(2).cloned().collect();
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

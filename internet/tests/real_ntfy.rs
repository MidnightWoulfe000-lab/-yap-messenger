//! Subscribes to a random topic on ntfy.sh and posts to it. Needs the internet, so it is ignored
//! by default:
//!
//!     cargo test --test real_ntfy -- --ignored --nocapture --test-threads=1
//!
//! Directly it takes a few seconds; through Tor, up to a couple of minutes (set `YAP_TOR_DIR` to
//! reuse Arti's cache). The topic is random and never printed.

use nostr::prelude::Keys;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::net::TcpStream;
use yap_internet::{
    client::{Connector, Io},
    push::{listen_once, post_empty},
    relays::Address,
};

/// Plain TLS with no Tor: what "Connect directly" does.
struct Direct {
    tls: Arc<rustls::ClientConfig>,
}

impl Direct {
    #[allow(deprecated)]
    fn new() -> Self {
        let roots =
            rustls::RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let tls = rustls::ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_root_certificates(roots)
            .with_no_client_auth();
        Self { tls: Arc::new(tls) }
    }
}

impl Connector for Direct {
    type Isolation = ();
    fn isolation(&self) {}
    async fn connect(&self, address: &Address, _: &()) -> Result<Box<dyn Io>, String> {
        let tcp = TcpStream::connect((address.host.as_str(), address.port))
            .await
            .map_err(|e| e.to_string())?;
        let name = rustls::pki_types::ServerName::try_from(address.host.clone())
            .map_err(|e| e.to_string())?;
        let tls = tokio_rustls::TlsConnector::from(self.tls.clone())
            .connect(name, tcp)
            .await
            .map_err(|e| e.to_string())?;
        Ok(Box::new(tls))
    }
}

fn topic() -> String {
    let keys = Keys::generate().public_key().to_bytes();
    keys.iter().map(|b| format!("{b:02x}")).collect()
}

fn now_secs() -> String {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs()
        .to_string()
}

#[tokio::test]
#[ignore = "uses the internet"]
async fn direct_subscribe_receives_an_empty_post() {
    let url = format!(
        "{}/{}",
        std::env::var("YAP_NTFY_SERVER").unwrap_or_else(|_| "https://ntfy.sh".into()),
        topic()
    );
    let started = Instant::now();
    let listener = tokio::spawn({
        let url = url.clone();
        async move { listen_once(&Direct::new(), &url, &now_secs(), Duration::from_secs(60)).await }
    });
    tokio::time::sleep(Duration::from_secs(3)).await;
    let posted = Instant::now();
    let status = post_empty(&Direct::new(), &url, Duration::from_secs(30))
        .await
        .unwrap();
    let got = listener.await.unwrap().unwrap();
    println!(
        "direct: POST status {status}; woke {:?} after the POST (total {:?})",
        posted.elapsed(),
        started.elapsed()
    );
    assert!(got.is_some_and(|id| !id.is_empty()));
}

#[tokio::test]
#[ignore = "uses the internet through Tor"]
async fn through_tor_subscribe_receives_an_empty_post() {
    let dir = std::env::var_os("YAP_TOR_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("yap-internet-real-test"));
    let tor = Arc::new(yap_internet::tor_client(dir).unwrap());
    let url = format!(
        "{}/{}",
        std::env::var("YAP_NTFY_SERVER").unwrap_or_else(|_| "https://ntfy.sh".into()),
        topic()
    );
    let started = Instant::now();
    let listener = tokio::spawn({
        let (tor, url) = (tor.clone(), url.clone());
        async move {
            listen_once(
                tor.connector().as_ref(),
                &url,
                &now_secs(),
                Duration::from_secs(180),
            )
            .await
        }
    });
    // Let Tor start and the subscription open first.
    tokio::time::sleep(Duration::from_secs(40)).await;
    let posted = Instant::now();
    let status = post_empty(tor.connector().as_ref(), &url, Duration::from_secs(120)).await;
    println!("tor: post result {status:?} after {:?}", posted.elapsed());
    if status.is_err() {
        // Show whether the listening side worked on its own, then fail.
        let got = listener.await.unwrap();
        println!("tor: listener result {got:?} (nothing was posted)");
        panic!("the post through Tor failed");
    }
    let status = status.unwrap();
    let got = listener.await.unwrap();
    println!("tor: listener result {got:?}");
    println!(
        "tor: POST status {status}; woke {:?} after the POST (total {:?})",
        posted.elapsed(),
        started.elapsed()
    );
    assert!(got.unwrap().is_some_and(|id| !id.is_empty()));
}

/// Measures how reliably empty POSTs reach public ntfy servers through Tor (each attempt is a fresh
/// isolation group, and `post_empty` tries up to four circuits). Servers come from
/// `YAP_NTFY_SERVERS` (comma separated hosts); ten posts each, a few seconds apart.
#[tokio::test]
#[ignore = "uses the internet through Tor"]
async fn tor_post_reliability_per_server() {
    let dir = std::env::var_os("YAP_TOR_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("yap-internet-real-test"));
    let tor = yap_internet::tor_client(dir).unwrap();
    let servers = std::env::var("YAP_NTFY_SERVERS").unwrap_or_else(|_| "ntfy.sh".into());
    for host in servers.split(',') {
        let (mut ok, mut times, mut kinds) = (0, Vec::new(), Vec::<String>::new());
        for _ in 0..10 {
            let url = format!("https://{host}/{}", topic());
            let started = Instant::now();
            match post_empty(tor.connector().as_ref(), &url, Duration::from_secs(90)).await {
                Ok(200) => {
                    ok += 1;
                    times.push(started.elapsed());
                }
                Ok(status) => kinds.push(format!("status {status}")),
                Err(e) => kinds.push(e.replace(host, "<host>").chars().take(70).collect()),
            }
            tokio::time::sleep(Duration::from_secs(4)).await;
        }
        times.sort();
        println!(
            "{host}: {ok}/10 ok, median {:?}, failures {kinds:?}",
            times.get(times.len() / 2)
        );
    }
}

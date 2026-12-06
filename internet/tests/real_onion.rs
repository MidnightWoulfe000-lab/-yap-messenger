//! Real Tor: hosts an onion service with Arti, connects to it from a second Arti client, hands
//! over a test envelope, and sends an empty wake-up POST through Tor to a throwaway ntfy topic.
//! Needs the internet and several minutes, so it is ignored by default:
//!
//!     cargo test --test real_onion -- --ignored --nocapture
//!
//! Set `YAP_TOR_DIR` to reuse Arti's caches between runs. Prints timings and the status code only.

use nostr::prelude::Keys;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use yap_internet::{
    client::{Connector, Io},
    direct::{self, Limits, RateWindow},
    push,
    relays::Address,
    tor::TorConnector,
};

fn base() -> std::path::PathBuf {
    std::env::var_os("YAP_TOR_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("yap-internet-real-onion"))
}

fn random_word() -> String {
    Keys::generate().public_key().to_hex()[..12].to_owned()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "uses the internet through Tor"]
async fn an_onion_service_takes_an_envelope_from_a_second_client_through_tor() {
    let host = TorConnector::new(base().join("host")).unwrap();
    let client = TorConnector::new(base().join("client")).unwrap();

    let started = Instant::now();
    let (tx, mut rx) = tokio::sync::mpsc::channel::<Box<dyn Io>>(8);
    let hosted = host
        .host_onion(&format!("yap-test-{}", random_word()), tx)
        .await
        .expect("onion service starts");
    println!("host: bootstrapped and launched in {:?}", started.elapsed());
    assert!(hosted.address.ends_with(".onion") && hosted.address.len() == 62);

    let taken: Arc<Mutex<Vec<Vec<u8>>>> = Arc::default();
    let store = taken.clone();
    tokio::spawn(async move {
        let window = RateWindow::default();
        let limits = Limits::default();
        while let Some(stream) = rx.recv().await {
            let store = store.clone();
            direct::serve(stream, &limits, &window, |envelope| {
                let store = store.clone();
                async move {
                    store.lock().unwrap().push(envelope);
                    true
                }
            })
            .await;
        }
    });

    client.ready().await.expect("client tor starts");
    println!("client: bootstrapped in {:?}", started.elapsed());

    // Time until Tor itself reports the service published (what the app now waits for before announcing).
    let waited = hosted.wait_published(Duration::from_secs(240)).await;
    println!(
        "host: published? {:?} at {:?} after launch",
        waited,
        started.elapsed()
    );

    // A warm-up connection (keep-alive frame only) must be accepted and ignored by the server.
    let address0 = Address {
        host: hosted.address.clone(),
        port: direct::PORT,
        tls: false,
    };
    let began = Instant::now();
    let warm = direct::warm(&client, &address0, Duration::from_secs(120)).await;
    println!(
        "warm-up connect: ok={} in {:?}",
        warm.is_ok(),
        began.elapsed()
    );
    if let Ok(mut s) = warm {
        use tokio::io::AsyncWriteExt;
        let _ = s.shutdown().await;
    }

    // The service's descriptor takes a while to be published and found, so the first tries may fail.
    let envelope: Vec<u8> = Keys::generate().public_key().to_bytes().repeat(19);
    let address = Address {
        host: hosted.address.clone(),
        port: direct::PORT,
        tls: false,
    };
    let began = Instant::now();
    let mut attempt = 0;
    let outcome = loop {
        attempt += 1;
        let tried = Instant::now();
        let r = direct::send(
            &client,
            &address,
            &envelope,
            Duration::from_secs(120),
            Duration::from_secs(30),
        )
        .await;
        println!(
            "attempt {attempt}: {:?} after {:?} (total {:?})",
            r.as_ref()
                .map_err(|e| e.chars().take(60).collect::<String>()),
            tried.elapsed(),
            began.elapsed()
        );
        if matches!(r, Ok(true)) || began.elapsed() > Duration::from_secs(420) {
            break r;
        }
        tokio::time::sleep(Duration::from_secs(5)).await;
    };
    assert_eq!(outcome, Ok(true));
    assert_eq!(*taken.lock().unwrap(), vec![envelope]);
    println!("direct hand-over succeeded after {:?}", began.elapsed());

    // The wake-up POST: empty body, a random throwaway topic, through Tor. Status code only.
    let topic = format!("https://ntfy.sh/yap-wake-test-{}", random_word());
    let began = Instant::now();
    let status = push::post_empty(&client, &topic, Duration::from_secs(120))
        .await
        .expect("push post reaches ntfy");
    println!(
        "push POST through Tor: status {status} in {:?}",
        began.elapsed()
    );
    assert!(status < 300);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "uses the internet through Tor"]
async fn diagnosis_which_hosts_answer_through_tor() {
    let client = TorConnector::new(base().join("client")).unwrap();
    client.ready().await.unwrap();
    for url in [
        "https://ntfy.sh/",
        "https://ntfy.sh/",
        "https://ntfy.sh/",
        "https://ntfy.sh/",
        "https://unifiedpush.org/",
    ] {
        let began = Instant::now();
        let r = push::post_empty(&client, url, Duration::from_secs(100)).await;
        println!("{url}: {r:?} in {:?}", began.elapsed());
    }
}

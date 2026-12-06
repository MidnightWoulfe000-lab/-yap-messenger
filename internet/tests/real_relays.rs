//! Posts and collects through Tor against the real relays. Needs the internet and takes a minute
//! or two, so it is ignored by default:
//!
//!     cargo test --test real_relays -- --ignored --nocapture
//!
//! It sends 600 random bytes under a random label with a one-hour expiry. Set `YAP_TOR_DIR` to
//! reuse Arti's cache between runs.

use nostr::prelude::Keys;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

#[tokio::test]
#[ignore = "uses the internet through Tor"]
async fn a_post_through_tor_comes_back_from_the_relays() {
    let dir = std::env::var_os("YAP_TOR_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("yap-internet-real-test"));
    let client = yap_internet::tor_client(dir).unwrap();

    let mut label = [0u8; 16];
    label.copy_from_slice(&Keys::generate().public_key().to_bytes()[..16]);
    let envelope: Vec<u8> = Keys::generate().public_key().to_bytes().repeat(19);
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    let expires_ms = now.as_millis() as u64 + 3_600_000;

    let started = Instant::now();
    let report = client.post(&envelope, &label, expires_ms).await.unwrap();
    println!(
        "post: stored {} of {} tried in {:?}; failures: {:?}",
        report.stored,
        report.tried,
        started.elapsed(),
        report.failures
    );
    assert!(report.stored >= 2, "stored by fewer than two relays");

    let started = Instant::now();
    let found = client
        .collect(&[(label, now.as_secs().saturating_sub(120))])
        .await
        .unwrap();
    println!(
        "collect: {} relay(s) answered, {} envelope(s) in {:?}",
        found[0].answered,
        found[0].envelopes.len(),
        started.elapsed()
    );
    assert_eq!(found[0].envelopes, vec![envelope]);
}

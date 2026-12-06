//! Internet v2 stage 1 operations (docs/proposals/internet-v2-stage1.md): sealed envelopes held
//! on public Nostr relays, reached through Tor. These calls never touch the endpoint database
//! and take none of its locks, so a slow network cannot hold up a message being written. The
//! host calls them from a background thread, never the main thread.
//!
//! * `internet_post {path, bytes}` gives `{stored, tried, failures}`.
//! * `internet_collect {path, labels:[{label, since}]}` gives `{results:[{label, answered,
//!   count}], envelopes:[bytes]}`; `label` is 32 hex characters and `since` is in seconds.
//!
//! `path` is the directory for Arti's state and cache. Arti starts on the first call.
use anyhow::{ensure, Result};
use serde_json::{json, Value};
use std::{path::PathBuf, sync::OnceLock, time::Duration};
use yap_core::envelope::Envelope;
use yap_endpoint::bytes;
use yap_internet::{event::parse_hex_label, Client, TorConnector};

/// Network work has its own threads, apart from everything else in the library.
static RUNTIME: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
static CLIENT: OnceLock<Client<TorConnector>> = OnceLock::new();

/// Waiting for Tor to start (up to 150 s) and then posting to a few relays.
const POST_LIMIT: Duration = Duration::from_secs(240);
const COLLECT_LIMIT: Duration = Duration::from_secs(240);
/// Most labels one call may ask for; the host asks in smaller batches.
const MAX_LABELS: usize = 64;

fn runtime() -> Result<&'static tokio::runtime::Runtime> {
    if let Some(runtime) = RUNTIME.get() {
        return Ok(runtime);
    }
    let built = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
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
            json!({"stored":report.stored,"tried":report.tried,"failures":report.failures})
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
                    json!({"label":bytes::hex(&r.label),"answered":r.answered,"count":r.envelopes.len()})
                })
                .collect();
            json!({"results":summary,"envelopes":envelopes})
        }
        _ => anyhow::bail!("unknown internet operation"),
    };
    Ok(json!({"ok":true,"data":data}))
}

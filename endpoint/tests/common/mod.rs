#![allow(dead_code)]
pub mod flow;
pub mod groups_kit;
use serde_json::{Value, json};
use std::collections::VecDeque;
use yap_endpoint::engine::{State, transact};

pub struct Phone {
    pub state: State,
    pub now: u64,
    /// Stands in for the vault's `outbox` table: envelope bytes by relay key.
    pub outbox: std::collections::HashMap<Vec<u8>, Vec<u8>>,
    /// Every trace line the engine returned, in order.
    pub traces: Vec<String>,
}
impl Phone {
    pub async fn new(now: u64) -> Self {
        Self {
            state: transact(None, "init", &json!({}), now).await.unwrap().0,
            now,
            outbox: Default::default(),
            traces: Vec::new(),
        }
    }
    pub async fn call(&mut self, op: &str, args: Value) -> anyhow::Result<Value> {
        let (mut state, mut result) =
            transact(Some(self.state.clone()), op, &args, self.now).await?;
        for n in state.take_new_outbox() {
            self.outbox.insert(n.key, n.bytes);
        }
        self.state = state;
        for line in result["trace"].as_array().into_iter().flatten() {
            self.traces
                .push(line.as_str().unwrap_or_default().to_owned());
        }
        // The engine reports a refused group message as a drop, not an error (so the host never
        // locks on a routine refusal). These tests read a drop as the refusal it is.
        if op == "receive"
            && let Some(why) = result.get("dropped").and_then(Value::as_str)
        {
            anyhow::bail!("{why}");
        }
        if op == "pending" {
            for packet in result["packets"].as_array_mut().into_iter().flatten() {
                if packet.get("bytes").is_none() {
                    let key =
                        yap_endpoint::bytes::decode(packet["key"].as_str().unwrap(), 48).unwrap();
                    let raw = self.outbox[&key].clone();
                    let envelope = yap_core::envelope::Envelope::decode(&raw).unwrap();
                    packet["bytes"] = json!(yap_endpoint::bytes::encode(&raw));
                    packet["destination"] =
                        json!(yap_endpoint::bytes::encode(&envelope.header().destination));
                }
            }
        }
        Ok(result)
    }
    pub fn view(&self) -> Value {
        self.state.view().unwrap()
    }
    pub fn restart(&mut self) {
        self.state = self.state.reloaded().unwrap();
    }
    pub async fn envelopes(&mut self) -> Vec<Value> {
        self.call("pending", json!({"force":true})).await.unwrap()["packets"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|p| p["kind"] == "envelope")
            .cloned()
            .collect()
    }
}

/// `local` scans `remote`'s QR (the text on its screen).
pub async fn scan(local: &mut Phone, remote: &Phone, name: &str) -> Value {
    let qr = remote.view()["offer"]["qr"].clone();
    local
        .call("scan", json!({"qr":qr,"name":name}))
        .await
        .unwrap()
}

/// Delivers frames between two phones over one in-memory link (id 1) until nothing is left.
/// Frames for which `drop(frame_number, from_a)` is true are lost. Returns frames delivered.
pub async fn pump_with(
    a: &mut Phone,
    b: &mut Phone,
    mut drop: impl FnMut(usize, bool, &Value) -> bool,
) -> usize {
    let mut to_b: VecDeque<Value> = VecDeque::new();
    let mut to_a: VecDeque<Value> = VecDeque::new();
    let fa = a
        .call("pair_tick", json!({"links":[1],"my_name":"PhoneA"}))
        .await
        .unwrap();
    let fb = b
        .call("pair_tick", json!({"links":[1],"my_name":"PhoneB"}))
        .await
        .unwrap();
    to_b.extend(fa["frames"].as_array().unwrap().iter().cloned());
    to_a.extend(fb["frames"].as_array().unwrap().iter().cloned());
    let mut n = 0;
    while !to_a.is_empty() || !to_b.is_empty() {
        if let Some(f) = to_b.pop_front() {
            n += 1;
            if !drop(n, true, &f) {
                let r = b
                    .call(
                        "link_frame",
                        json!({"link":1,"kind":f["kind"],"bytes":f["bytes"],"my_name":"PhoneB"}),
                    )
                    .await
                    .unwrap_or_else(|_| json!({"frames":[]}));
                to_a.extend(r["frames"].as_array().unwrap().iter().cloned());
            }
        }
        if let Some(f) = to_a.pop_front() {
            n += 1;
            if !drop(n, false, &f) {
                let r = a
                    .call(
                        "link_frame",
                        json!({"link":1,"kind":f["kind"],"bytes":f["bytes"],"my_name":"PhoneA"}),
                    )
                    .await
                    .unwrap_or_else(|_| json!({"frames":[]}));
                to_b.extend(r["frames"].as_array().unwrap().iter().cloned());
            }
        }
        assert!(n < 200, "frames did not settle");
    }
    n
}
pub async fn pump(a: &mut Phone, b: &mut Phone) -> usize {
    pump_with(a, b, |_, _, _| false).await
}

pub async fn deliver(source: &mut Phone, destination: &mut Phone) {
    for packet in source.envelopes().await {
        let result = destination
            .call("receive", json!({"bytes":packet["bytes"]}))
            .await
            .unwrap();
        source
            .call("ack", json!({"key":result["custody"]}))
            .await
            .unwrap();
    }
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64
}

/// Both phones scan each other and the link carries the pairing through to Ready.
pub async fn paired() -> (Phone, Phone) {
    let now = now_ms();
    let mut a = Phone::new(now).await;
    let mut b = Phone::new(now).await;
    scan(&mut a, &b, "Bob").await;
    scan(&mut b, &a, "Alice").await;
    pump(&mut a, &mut b).await;
    assert_eq!(a.view()["contacts"][0]["ready"], true);
    assert_eq!(b.view()["contacts"][0]["ready"], true);
    (a, b)
}

/// Delivers frames both ways over link 1 until nothing is left, with no further ticks. `to_local`
/// are frames for `local`, `to_remote` for `remote`.
pub async fn settle(
    local: &mut Phone,
    remote: &mut Phone,
    to_local: VecDeque<Value>,
    to_remote: VecDeque<Value>,
) {
    settle_named(local, remote, to_local, to_remote, "", "").await
}

/// As `settle`, with the display names the two hosts hand to their engines.
pub async fn settle_named(
    local: &mut Phone,
    remote: &mut Phone,
    mut to_local: VecDeque<Value>,
    mut to_remote: VecDeque<Value>,
    local_name: &str,
    remote_name: &str,
) {
    for _ in 0..80 {
        if to_local.is_empty() && to_remote.is_empty() {
            return;
        }
        if let Some(f) = to_remote.pop_front() {
            let r = remote
                .call(
                    "link_frame",
                    json!({"link":1,"kind":f["kind"],"bytes":f["bytes"],"my_name":remote_name}),
                )
                .await
                .unwrap_or_else(|_| json!({"frames":[]}));
            to_local.extend(r["frames"].as_array().unwrap().iter().cloned());
        }
        if let Some(f) = to_local.pop_front() {
            let r = local
                .call(
                    "link_frame",
                    json!({"link":1,"kind":f["kind"],"bytes":f["bytes"],"my_name":local_name}),
                )
                .await
                .unwrap_or_else(|_| json!({"frames":[]}));
            to_remote.extend(r["frames"].as_array().unwrap().iter().cloned());
        }
    }
    panic!("frames did not settle");
}

/// `local` scans `remote`'s code; the frames the scan produces (the answer to an earlier find) and
/// everything they cause are delivered, as the host would.
pub async fn scan_and_send(local: &mut Phone, remote: &mut Phone, name: &str) -> Value {
    let answer = scan(local, remote, name).await;
    let frames: VecDeque<Value> = answer["frames"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into();
    settle(local, remote, VecDeque::new(), frames).await;
    answer
}

/// The shared `pump`, for a chosen link number (the host gives every connection its own).
pub async fn pump_link(a: &mut Phone, b: &mut Phone, link: u32) {
    let mut to_b = std::collections::VecDeque::new();
    let mut to_a = std::collections::VecDeque::new();
    let fa = a
        .call("pair_tick", json!({"links":[link],"my_name":"PhoneA"}))
        .await
        .unwrap();
    let fb = b
        .call("pair_tick", json!({"links":[link],"my_name":"PhoneB"}))
        .await
        .unwrap();
    to_b.extend(fa["frames"].as_array().unwrap().iter().cloned());
    to_a.extend(fb["frames"].as_array().unwrap().iter().cloned());
    let mut n = 0;
    while !to_a.is_empty() || !to_b.is_empty() {
        n += 1;
        assert!(n < 200, "frames did not settle");
        if let Some(f) = to_b.pop_front() {
            let r = b
                .call(
                    "link_frame",
                    json!({"link":link,"kind":f["kind"],"bytes":f["bytes"],"my_name":"PhoneB"}),
                )
                .await
                .unwrap_or_else(|_| json!({"frames":[]}));
            to_a.extend(r["frames"].as_array().unwrap().iter().cloned());
        }
        if let Some(f) = to_a.pop_front() {
            let r = a
                .call(
                    "link_frame",
                    json!({"link":link,"kind":f["kind"],"bytes":f["bytes"],"my_name":"PhoneA"}),
                )
                .await
                .unwrap_or_else(|_| json!({"frames":[]}));
            to_b.extend(r["frames"].as_array().unwrap().iter().cloned());
        }
    }
}

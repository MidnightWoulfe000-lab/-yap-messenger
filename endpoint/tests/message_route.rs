mod common;
use common::*;
use serde_json::json;

fn run<F: std::future::Future>(f: F) -> F::Output {
    futures::executor::block_on(f)
}

fn route_of(p: &Phone, mine: bool) -> Vec<String> {
    p.view()["messages"]
        .as_array()
        .unwrap()
        .iter()
        .rfind(|m| m["mine"] == mine)
        .map(|m| {
            m["via"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_str().unwrap().to_owned())
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn a_received_message_keeps_the_route_of_its_first_copy() {
    run(async {
        let (mut a, mut b) = paired().await;
        let id = a.view()["contacts"][0]["id"].clone();
        a.call("send", json!({"contact": id, "text": "hi"}))
            .await
            .unwrap();
        let packets = a.envelopes().await;
        let bytes = packets[0]["bytes"].clone();
        b.call("receive", json!({"bytes": bytes, "via": "internet"}))
            .await
            .unwrap();
        let again = b
            .call("receive", json!({"bytes": bytes, "via": "nearby"}))
            .await
            .unwrap();
        assert_eq!(again["duplicate"], true);
        assert_eq!(route_of(&b, false), vec!["internet"]);
    });
}

#[test]
fn a_message_without_a_known_route_shows_none() {
    run(async {
        let (mut a, mut b) = paired().await;
        let id = a.view()["contacts"][0]["id"].clone();
        a.call("send", json!({"contact": id, "text": "hi"}))
            .await
            .unwrap();
        let bytes = a.envelopes().await[0]["bytes"].clone();
        b.call("receive", json!({"bytes": bytes, "via": "carrier pigeon"}))
            .await
            .unwrap();
        assert!(route_of(&b, false).is_empty());
    });
}

#[test]
fn a_sent_message_records_each_transport_that_confirmed_it() {
    run(async {
        let (mut a, mut b) = paired().await;
        let id = a.view()["contacts"][0]["id"].clone();
        a.call("send", json!({"contact": id, "text": "hi"}))
            .await
            .unwrap();
        let bytes = a.envelopes().await[0]["bytes"].clone();
        let key = b.call("receive", json!({"bytes": bytes})).await.unwrap()["custody"].clone();
        a.call("ack", json!({"key": key, "via": "nearby"}))
            .await
            .unwrap();
        a.call("ack", json!({"key": key, "via": "internet"}))
            .await
            .unwrap();
        a.call("ack", json!({"key": key, "via": "internet"}))
            .await
            .unwrap();
        assert_eq!(route_of(&a, true), vec!["nearby", "internet"]);
    });
}

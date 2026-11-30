//! Group state inside the endpoint snapshot (stage 7, part 2): the governance log is rebuilt
//! from stored events, survives a restart, parks events that arrive before their parents, and
//! the "Waiting to be let in" entry turns into the group when the group arrives.
use serde_json::{Value, json};
use yap_endpoint::{bytes, engine};
use yap_groups::{BUNDLE_LEN, Body, Event, GroupId, Identity, JoinRequest, Log, Origin, Settings};

fn run<F: std::future::Future>(f: F) -> F::Output {
    futures::executor::block_on(f)
}

const NOW: u64 = 1_795_780_800_000;

fn request(who: &Identity, group: GroupId) -> JoinRequest {
    let k = who.key().0;
    JoinRequest::sign(who, group, vec![k[0]; BUNDLE_LEN], [k[1]; 32]).unwrap()
}

fn genesis(author: &Identity, second: &Identity, group: GroupId, review: bool) -> Event {
    let k = author.key().0;
    Event::create(
        author,
        group,
        vec![],
        Body::Genesis {
            settings: Settings::new(1, true, true, true, review).unwrap(),
            second: request(second, group),
            author_bundle: vec![k[0]; BUNDLE_LEN],
            author_fallback: [k[1]; 32],
            origin: Origin::Ordinary,
        },
    )
    .unwrap()
}

async fn call(
    state: engine::State,
    op: &str,
    args: Value,
) -> anyhow::Result<(engine::State, Value)> {
    engine::transact(Some(state), op, &args, NOW).await
}

async fn give(state: engine::State, event: &Event) -> anyhow::Result<(engine::State, Value)> {
    call(
        state,
        "group_event",
        json!({"event": bytes::encode(&event.encode())}),
    )
    .await
}

fn local(state: &engine::State) -> Identity {
    Identity::from_key_pair(state.crypto.identity.pair().unwrap())
}

fn restart(state: &engine::State) -> engine::State {
    serde_json::from_slice(&serde_json::to_vec(state).unwrap()).unwrap()
}

#[test]
fn a_group_the_phone_founds_is_rebuilt_after_a_restart() {
    run(async {
        let state = engine::State::new(NOW).await.unwrap();
        let me = local(&state);
        let friend = Identity::from_seed([2; 32]);
        let group = GroupId([7; 16]);
        let (state, out) = give(state, &genesis(&me, &friend, group, false))
            .await
            .unwrap();
        assert_eq!(out["member"], true);
        let state = restart(&state);
        let view = state.view().unwrap();
        let list = view["groups"]["list"].as_array().unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0]["members"], 2);
        assert_eq!(list[0]["member"], true);
        assert_eq!(list[0]["collective"], false);
        assert_eq!(view["groups"]["parked"], 0);
    });
}

#[test]
fn the_same_event_twice_changes_nothing() {
    run(async {
        let state = engine::State::new(NOW).await.unwrap();
        let me = local(&state);
        let g = genesis(&me, &Identity::from_seed([2; 32]), GroupId([7; 16]), false);
        let (state, _) = give(state, &g).await.unwrap();
        let (state, _) = give(state, &g).await.unwrap();
        let view = state.view().unwrap();
        assert_eq!(view["groups"]["list"][0]["events"], 1);
    });
}

#[test]
fn an_ordinary_group_cannot_start_as_a_collective() {
    run(async {
        let state = engine::State::new(NOW).await.unwrap();
        let me = local(&state);
        let bad = genesis(&me, &Identity::from_seed([2; 32]), GroupId([7; 16]), true);
        assert!(give(state, &bad).await.is_err());
    });
}

#[test]
fn an_event_before_its_parents_is_parked_then_taken_in_order() {
    run(async {
        let state = engine::State::new(NOW).await.unwrap();
        let (a, b, c) = (
            Identity::from_seed([1; 32]),
            Identity::from_seed([2; 32]),
            Identity::from_seed([3; 32]),
        );
        let group = GroupId([9; 16]);
        let mut log = Log::new(group);
        log.insert(genesis(&a, &b, group, false)).unwrap();
        log.append(
            &a,
            Body::Propose {
                request: request(&c, group),
            },
        )
        .unwrap();
        let events: Vec<Event> = log.events().into_iter().cloned().collect();
        assert_eq!(events.len(), 2);
        let (state, out) = give(state, &events[1]).await.unwrap();
        assert_eq!(out["parked"], true);
        assert_eq!(state.view().unwrap()["groups"]["parked"], 1);
        assert!(
            state.view().unwrap()["groups"]["list"]
                .as_array()
                .unwrap()
                .is_empty()
        );
        let (state, out) = give(state, &events[0]).await.unwrap();
        assert_eq!(out["events"], 2);
        let view = restart(&state).view().unwrap();
        assert_eq!(view["groups"]["parked"], 0);
        assert_eq!(view["groups"]["list"][0]["events"], 2);
        assert_eq!(view["groups"]["list"][0]["member"], false);
    });
}

#[test]
fn waiting_to_be_let_in_becomes_the_group_when_it_arrives() {
    run(async {
        let state = engine::State::new(NOW).await.unwrap();
        let me = local(&state);
        let (inviter, _other) = (Identity::from_seed([4; 32]), Identity::from_seed([5; 32]));
        let group = GroupId([3; 16]);
        let (state, _) = call(
            state,
            "group_waiting_add",
            json!({"group": bytes::encode(&group.0)}),
        )
        .await
        .unwrap();
        let state = restart(&state);
        let view = state.view().unwrap();
        assert_eq!(view["groups"]["waiting"].as_array().unwrap().len(), 1);
        assert_eq!(view["groups"]["waiting"][0]["since"], NOW);
        // The group arrives with the local phone as second founder, so it is a member.
        let (state, out) = give(state, &genesis(&inviter, &me, group, false))
            .await
            .unwrap();
        assert_eq!(out["member"], true);
        let view = state.view().unwrap();
        assert!(view["groups"]["waiting"].as_array().unwrap().is_empty());
        assert_eq!(view["groups"]["list"][0]["member"], true);
    });
}

#[test]
fn a_waiting_entry_can_be_removed_but_a_group_is_not_removed_that_way() {
    run(async {
        let state = engine::State::new(NOW).await.unwrap();
        let me = local(&state);
        let group = GroupId([3; 16]);
        let gid = bytes::encode(&group.0);
        let (state, _) = call(state, "group_waiting_add", json!({"group": gid}))
            .await
            .unwrap();
        let (state, _) = call(state, "group_waiting_remove", json!({"group": gid}))
            .await
            .unwrap();
        assert!(
            state.view().unwrap()["groups"]["waiting"]
                .as_array()
                .unwrap()
                .is_empty()
        );
        let (state, _) = give(
            state,
            &genesis(&me, &Identity::from_seed([2; 32]), group, false),
        )
        .await
        .unwrap();
        let (state, _) = call(state, "group_waiting_remove", json!({"group": gid}))
            .await
            .unwrap();
        assert_eq!(state.view().unwrap()["groups"]["list"][0]["member"], true);
    });
}

#[test]
fn bad_input_is_refused_and_leaves_no_trace() {
    run(async {
        let state = engine::State::new(NOW).await.unwrap();
        assert!(
            call(state.clone(), "group_event", json!({"event": "AAAA"}))
                .await
                .is_err()
        );
        assert!(
            call(state.clone(), "group_waiting_add", json!({"group": "AAAA"}))
                .await
                .is_err()
        );
        assert!(
            state.view().unwrap()["groups"]["list"]
                .as_array()
                .unwrap()
                .is_empty()
        );
    });
}

#[test]
fn a_join_request_is_signed_carries_a_valid_bundle_and_survives_a_restart() {
    run(async {
        let state = engine::State::new(NOW).await.unwrap();
        let me = local(&state);
        let gid = bytes::encode(&[8u8; 16]);
        let (state, out) = call(state, "group_join_request", json!({"group": gid}))
            .await
            .unwrap();
        let raw = bytes::decode(out["request"].as_str().unwrap(), 4096).unwrap();
        let request = JoinRequest::from_bytes(&raw).unwrap();
        assert_eq!(request.candidate, me.key());
        assert_eq!(request.group, GroupId([8; 16]));
        let bundle = yap_endpoint::ygk1::Ygk1::decode_on(
            &request.catch_up_bundle,
            yap_endpoint::ygk1::Route::JoinRequest,
        )
        .unwrap();
        assert_eq!(bundle.bundle_id, 1);
        // A second request uses a new bundle and a new fallback key.
        let state = restart(&state);
        let (_, again) = call(state, "group_join_request", json!({"group": gid}))
            .await
            .unwrap();
        assert_eq!(again["bundle_id"], 2);
        let raw2 = bytes::decode(again["request"].as_str().unwrap(), 4096).unwrap();
        let r2 = JoinRequest::from_bytes(&raw2).unwrap();
        assert_ne!(r2.fallback_inbox_key, request.fallback_inbox_key);
        // A damaged request is refused.
        let mut bad = raw.clone();
        let n = bad.len();
        bad[n - 1] ^= 1;
        assert!(JoinRequest::from_bytes(&bad).is_err());
    });
}

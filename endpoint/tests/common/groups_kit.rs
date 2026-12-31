//! Helpers for the group return tests (profile backup stage 3).
use super::Phone;
use libsignal_protocol::{IdentityKeyPair, PrivateKey};
use serde_json::{Value, json};
use yap_endpoint::engine::transact;
use yap_endpoint::{bytes, ygk1::Ygk1};
use yap_groups::{Body, Event, GroupId, Identity, JoinRequest, Settings};

/// The group identity of a phone.
pub fn identity_of(p: &Phone) -> Identity {
    Identity::from_key_pair(p.state.crypto.identity.pair().unwrap())
}

pub fn member_hex_of(p: &Phone) -> String {
    bytes::hex(&identity_of(p).key().0)
}

/// A member the test authors for: a made-up identity with a real purpose-1 catch-up bundle.
pub struct Fake {
    pub id: Identity,
    seed: u8,
}

impl Fake {
    pub fn new(seed: u8) -> Self {
        Self {
            id: Identity::from_seed([seed; 32]),
            seed,
        }
    }

    fn pair(&self) -> IdentityKeyPair {
        let private = PrivateKey::deserialize(&[self.seed; 32]).unwrap();
        let public = private.public_key().unwrap();
        IdentityKeyPair::new(public.into(), private)
    }

    /// A signed request to join `group`, with a real catch-up bundle and a fallback inbox key.
    pub fn request(&self, group: GroupId, bundle_id: u32, now: u64) -> JoinRequest {
        let (bundle, _, _) = Ygk1::create(&self.pair(), 1, bundle_id, 77, now).unwrap();
        JoinRequest::sign(&self.id, group, bundle.encode(), [self.seed ^ 0x5A; 32]).unwrap()
    }

    /// A catch-up bundle (purpose 1) of this member, for a `MemberReturn`.
    pub fn bundle(&self, bundle_id: u32, now: u64) -> Vec<u8> {
        Ygk1::create(&self.pair(), 1, bundle_id, 77, now)
            .unwrap()
            .0
            .encode()
    }
}

/// A made-up fallback inbox key for `who`. Never all zeros, which the engine refuses.
pub fn made_up_fallback(who: &Identity) -> [u8; 32] {
    [who.key().0[1] | 1; 32]
}

/// The founding event of a normal group made by `owner` with `second` as the second founder.
pub fn genesis_of(owner: &Identity, second: &Fake, group: GroupId, now: u64) -> Event {
    let k = owner.key().0;
    Event::create(
        owner,
        group,
        vec![],
        Body::Genesis {
            settings: Settings::new(1, true, true, false, false).unwrap(),
            second: second.request(group, 1, now),
            author_bundle: vec![k[0]; yap_groups::BUNDLE_LEN],
            author_fallback: made_up_fallback(owner),
            origin: yap_groups::Origin::Ordinary,
        },
    )
    .unwrap()
}

/// Gives the event to a phone as if it had arrived by any route.
pub async fn feed(p: &mut Phone, event: &Event) -> anyhow::Result<Value> {
    p.call(
        "group_event",
        json!({"event": bytes::encode(&event.encode())}),
    )
    .await
}

/// Every event of a group on this phone, parents first.
pub fn log_events(p: &Phone, group: &str) -> Vec<Event> {
    let want = bytes::decode(group, 16).unwrap();
    let mut rows: Vec<_> = p
        .state
        .group_log_rows()
        .unwrap()
        .into_iter()
        .filter(|r| r.group.as_slice() == want.as_slice())
        .collect();
    rows.sort_by_key(|r| (r.depth, r.hash));
    rows.iter()
        .map(|r| Event::decode(&r.event).unwrap())
        .collect()
}

/// A phone restored from a plain backup body, as the vault would build it.
pub async fn restored_from(body: &str, now: u64) -> (Phone, Value) {
    let (state, data) = transact(None, "backup_restore", &json!({"body": body}), now)
        .await
        .unwrap();
    let mut p = Phone {
        state,
        now,
        outbox: Default::default(),
        traces: Vec::new(),
    };
    for n in p.state.take_new_outbox() {
        p.outbox.insert(n.key, n.bytes);
    }
    (p, data)
}

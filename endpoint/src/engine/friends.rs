//! Adding a friend through a group (encrypted pairing §5).
//!
//! A member taps "Add as friend" on another member. A signed friend request travels to them as a
//! piece over the two phones' own group session (`YGF1` kind 1). If they accept, a signed accept
//! comes back the same way (kind 2). The two then set up their contact session: the phone with the
//! smaller identity key sends the contact bootstrap (kind 03), the other answers (kind 04), each
//! carried whole inside a group piece (`YGF1` kinds 3 and 4). After that they are ordinary friends.
//!
//! **Where this differs from §5, and why** (owner-approved, 4 December 2026; recorded in the proposal):
//! - Today's contacts are addressed by the pairing bundle's destination token and sender hint, not
//!   by rotating labels, so each side needs a `YPB1` pairing bundle from the other. The bundle field
//!   of the request and the accept therefore always carries the sender's `YPB1` pairing bundle (the
//!   same record the QR pairing link carries) instead of a responder-only `YGK1` bundle. The bundle
//!   is fresh for each request and its keys are kept until the request ends.
//! - Kinds 03 and 04 travel as the ordinary contact envelopes (with their usual envelope binding),
//!   carried whole inside the group piece. An envelope older than its 24-hour lifetime is made again
//!   from the same session rather than re-bound to the request.
//! - The pair secret and starting week are signed, sent and kept with the contact, but nothing uses
//!   them yet: contacts do not use rotating labels today, so the secret is not stepped forward.
//! - Pins on monthly group bundles do not apply: no group bundle is used.
//! - The contact limit is the endpoint's existing 64, not 128.
use super::group_keys::hex_to_32;
use super::*;
use sha2::{Digest, Sha256};
use yap_groups::MemberKey;

const YGF1: &[u8; 4] = b"YGF1";
const KIND_REQUEST: u8 = 1;
const KIND_ACCEPT: u8 = 2;
const KIND_BOOTSTRAP: u8 = 3;
const KIND_BOOTSTRAP_REPLY: u8 = 4;
const DAY_MS: u64 = 86_400_000;
const HOUR_MS: u64 = 3_600_000;
const WEEK_MS: u64 = 7 * DAY_MS;
/// A request is live for exactly 7 days from its created time.
const LIFE_MS: u64 = 7 * DAY_MS;
/// Records are kept this long after expiry, only to recognise and refuse a replay.
const KEEP_MS: u64 = 30 * DAY_MS;
/// A request (and a bootstrap) is resent at most this often.
const RESEND_MS: u64 = 6 * HOUR_MS;
/// A repeated request is answered with the cached accept at most this often.
const ANSWER_MS: u64 = HOUR_MS;
/// The clock rule's threshold: a created time further ahead than this is refused.
const AHEAD_MS: u64 = 2 * DAY_MS;
const OUTGOING_MAX: usize = 5;
const INCOMING_MAX: usize = 20;
const NAME_MAX: usize = 64;
const CONTACTS_MAX: usize = 64;

/// One friend request, sent or received, kept until 30 days after it expires.
#[derive(Clone, Serialize, Deserialize)]
pub struct FriendRequest {
    incoming: bool,
    /// The other phone's identity key (33 bytes).
    peer: Bytes,
    /// The other person's display name, from their signed request or accept.
    name: String,
    /// The group it was sent or first arrived through.
    group: String,
    created: u64,
    expires: u64,
    week: u64,
    secret: Bytes,
    /// The exact signed request.
    request: Bytes,
    /// The exact signed accept, once there is one (cached, so a repeat gets the same answer).
    #[serde(default)]
    accept: Option<Bytes>,
    /// This phone's own pairing bundle for this request (its keys are kept until it ends).
    #[serde(default)]
    bundle: Option<Bytes>,
    /// The other phone's pairing bundle.
    #[serde(default)]
    their_bundle: Option<Bytes>,
    /// requested, waiting, accepted, done, ignored, failed, expired, replaced.
    state: String,
    #[serde(default)]
    last_sent: u64,
    #[serde(default)]
    bootstrap_sent: u64,
}

/// The signed fields of a request or an accept.
struct Signed {
    id: [u8; 16],
    requester: [u8; 33],
    recipient: [u8; 33],
    name: String,
    week: u64,
    created: u64,
    expires: u64,
    secret: [u8; 32],
    bundle: Vec<u8>,
    signature: [u8; 64],
}

fn secret_digest(secret: &[u8; 32]) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(b"Yap friend secret v1\0");
    h.update(secret);
    h.finalize().into()
}

fn push_name(v: &mut Vec<u8>, name: &str) {
    v.push(name.len() as u8);
    v.extend_from_slice(name.as_bytes());
}

fn push_bundle(v: &mut Vec<u8>, bundle: &[u8]) {
    v.push(1);
    v.extend_from_slice(&(bundle.len() as u16).to_be_bytes());
    v.extend_from_slice(bundle);
}

impl Signed {
    /// The request's fields in order; `secret` is the pair secret on the wire and its digest when signing.
    fn request_fields(&self, secret: &[u8; 32]) -> Vec<u8> {
        let mut v = vec![1];
        v.extend_from_slice(&self.id);
        v.extend_from_slice(&self.requester);
        v.extend_from_slice(&self.recipient);
        push_name(&mut v, &self.name);
        v.extend_from_slice(&self.week.to_be_bytes());
        v.extend_from_slice(&self.created.to_be_bytes());
        v.extend_from_slice(&self.expires.to_be_bytes());
        v.extend_from_slice(secret);
        push_bundle(&mut v, &self.bundle);
        v
    }

    fn request_signing(&self) -> Vec<u8> {
        let mut v = b"Yap friend request v1\0".to_vec();
        v.extend(self.request_fields(&secret_digest(&self.secret)));
        v
    }

    fn accept_fields(&self) -> Vec<u8> {
        let mut v = vec![1];
        v.extend_from_slice(&self.id);
        v.extend_from_slice(&self.requester);
        v.extend_from_slice(&self.recipient);
        push_name(&mut v, &self.name);
        v.extend_from_slice(&self.expires.to_be_bytes());
        push_bundle(&mut v, &self.bundle);
        v
    }

    fn accept_signing(&self) -> Vec<u8> {
        let mut v = b"Yap friend accept v1\0".to_vec();
        v.extend(self.accept_fields());
        v
    }

    fn encode(&self, kind: u8) -> Vec<u8> {
        let mut v = if kind == KIND_REQUEST {
            self.request_fields(&self.secret)
        } else {
            self.accept_fields()
        };
        v.extend_from_slice(&self.signature);
        v
    }

    fn decode(kind: u8, b: &[u8]) -> Result<Self> {
        let mut r = Rd(b);
        ensure!(r.take(1)? == [1], "unknown friend request version");
        let id = r.take(16)?.try_into()?;
        let requester = r.take(33)?.try_into()?;
        let recipient = r.take(33)?.try_into()?;
        let n = r.take(1)?[0] as usize;
        ensure!(n <= NAME_MAX, "name too long");
        let name = String::from_utf8(r.take(n)?.to_vec())?;
        let (week, created) = if kind == KIND_REQUEST {
            (r.u64()?, r.u64()?)
        } else {
            (0, 0)
        };
        let expires = r.u64()?;
        let secret = if kind == KIND_REQUEST {
            r.take(32)?.try_into()?
        } else {
            [0; 32]
        };
        ensure!(r.take(1)? == [1], "a pairing bundle is required");
        let len = u16::from_be_bytes(r.take(2)?.try_into()?) as usize;
        let bundle = r.take(len)?.to_vec();
        let signature = r.take(64)?.try_into()?;
        ensure!(r.0.is_empty(), "trailing bytes");
        Ok(Self {
            id,
            requester,
            recipient,
            name,
            week,
            created,
            expires,
            secret,
            bundle,
            signature,
        })
    }

    fn verify(&self, kind: u8, signer: &[u8; 33]) -> Result<()> {
        let input = if kind == KIND_REQUEST {
            self.request_signing()
        } else {
            self.accept_signing()
        };
        ensure!(
            IdentityKey::decode(signer)?
                .public_key()
                .verify_signature(&input, &self.signature),
            "invalid friend request signature"
        );
        Ok(())
    }
}

struct Rd<'a>(&'a [u8]);
impl<'a> Rd<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        ensure!(self.0.len() >= n, "truncated");
        let (a, b) = self.0.split_at(n);
        self.0 = b;
        Ok(a)
    }
    fn u64(&mut self) -> Result<u64> {
        Ok(u64::from_be_bytes(self.take(8)?.try_into()?))
    }
}

fn ygf1(kind: u8, body: &[u8]) -> Vec<u8> {
    let mut v = YGF1.to_vec();
    v.push(kind);
    v.extend_from_slice(body);
    v
}

/// The name as it may be signed: at most 64 bytes of UTF-8, cut on a character boundary.
fn fit_name(name: &str) -> String {
    let mut out = String::new();
    for c in name.trim().chars() {
        if out.len() + c.len_utf8() > NAME_MAX {
            break;
        }
        out.push(c);
    }
    if out.is_empty() {
        "Yap user".into()
    } else {
        out
    }
}

fn member_of(identity: &[u8]) -> Result<MemberKey> {
    ensure!(identity.len() == 33 && identity[0] == 0x05, "identity key");
    Ok(MemberKey(identity[1..].try_into()?))
}

impl State {
    fn my_identity(&self) -> Result<[u8; 33]> {
        Ok(self
            .crypto
            .identity
            .pair()?
            .identity_key()
            .serialize()
            .as_ref()
            .try_into()?)
    }

    fn sign(&self, input: &[u8]) -> Result<[u8; 64]> {
        let pair = self.crypto.identity.pair()?;
        Ok(pair
            .private_key()
            .calculate_signature(input, &mut OsRng.unwrap_err())?
            .as_ref()
            .try_into()?)
    }

    /// A fresh pairing bundle for one friend request. Not an on-screen code: it is not in `offers`.
    async fn friend_bundle(&mut self, now: u64) -> Result<Vec<u8>> {
        let id = self.next_key;
        self.next_key = self
            .next_key
            .checked_add(1)
            .ok_or_else(|| anyhow::anyhow!("prekey identifiers exhausted"))?;
        PublicBundle::create(&mut self.crypto, id, self.route, now)
            .await?
            .encode()
    }

    /// A group both phones are current members of and have a session in: the request's own group
    /// first, then any other.
    fn friend_route(&self, peer: &MemberKey, prefer: &str) -> Option<String> {
        let me = self.me().ok()?;
        let hex = bytes::hex(&peer.0);
        let ok = |g: &str| {
            self.active_member_of(g, &me).unwrap_or(false)
                && self.active_member_of(g, peer).unwrap_or(false)
                && self.has_group_session(g, &hex)
        };
        if ok(prefer) {
            return Some(prefer.to_owned());
        }
        self.groups.groups.keys().find(|g| ok(g)).cloned()
    }

    fn shares_a_group(&self, peer: &MemberKey) -> bool {
        let Ok(me) = self.me() else { return false };
        self.groups.groups.keys().any(|g| {
            self.active_member_of(g, &me).unwrap_or(false)
                && self.active_member_of(g, peer).unwrap_or(false)
        })
    }

    async fn friend_send(
        &mut self,
        peer: &MemberKey,
        prefer: &str,
        body: &[u8],
        now: u64,
    ) -> Result<()> {
        let group = self.friend_route(peer, prefer).ok_or_else(|| {
            anyhow::anyhow!("Not connected to them yet. Try again in a little while")
        })?;
        self.queue_session_message(&group, peer, body, now).await
    }

    fn is_friend(&self, identity: &[u8]) -> bool {
        self.contacts
            .get(&pairing::contact_id(identity))
            .is_some_and(|c| !c.hidden)
    }

    fn live(r: &FriendRequest) -> bool {
        matches!(r.state.as_str(), "requested" | "waiting" | "accepted")
    }

    /// "Add as friend" on a member of `group`. `name` is the display name to send.
    pub(in crate::engine) async fn friend_request(
        &mut self,
        group: &str,
        member_hex: &str,
        name: &str,
        now: u64,
    ) -> Result<Value> {
        let peer = MemberKey(hex_to_32(member_hex)?);
        let me = self.me()?;
        ensure!(peer != me, "That's you");
        ensure!(
            self.active_member_of(group, &me)? && self.active_member_of(group, &peer)?,
            "You can only add someone who is in this group with you"
        );
        let mut peer_id = vec![0x05];
        peer_id.extend_from_slice(&peer.0);
        ensure!(!self.is_friend(&peer_id), "You're already friends");
        ensure!(
            !self
                .friends
                .values()
                .any(|r| Self::live(r) && r.peer.0 == peer_id),
            "There's already a friend request with them"
        );
        ensure!(
            !self.friends.values().any(|r| !r.incoming
                && r.peer.0 == peer_id
                && now < r.created.saturating_add(DAY_MS)),
            "You can send them one friend request a day"
        );
        ensure!(
            self.friends
                .values()
                .filter(|r| !r.incoming && Self::live(r))
                .count()
                < OUTGOING_MAX,
            "Too many friend requests in progress. Try again later"
        );
        let route = self.friend_route(&peer, group).ok_or_else(|| {
            anyhow::anyhow!("Not connected to them yet. Try again in a little while")
        })?;
        let mut rng = OsRng.unwrap_err();
        let mut id = [0u8; 16];
        rand::Rng::fill(&mut rng, &mut id);
        let mut secret = [0u8; 32];
        rand::Rng::fill(&mut rng, &mut secret);
        let bundle = self.friend_bundle(now).await?;
        let mut s = Signed {
            id,
            requester: self.my_identity()?,
            recipient: peer_id.as_slice().try_into()?,
            name: fit_name(name),
            week: now.saturating_sub(5 * 60_000) / WEEK_MS,
            created: now,
            expires: now + LIFE_MS,
            secret,
            bundle: bundle.clone(),
            signature: [0; 64],
        };
        s.signature = self.sign(&s.request_signing())?;
        let wire = s.encode(KIND_REQUEST);
        self.friend_send(&peer, &route, &ygf1(KIND_REQUEST, &wire), now)
            .await?;
        self.friends.insert(
            bytes::hex(&id),
            FriendRequest {
                incoming: false,
                peer: Bytes(peer_id),
                name: String::new(),
                group: route,
                created: now,
                expires: s.expires,
                week: s.week,
                secret: Bytes(secret.to_vec()),
                request: Bytes(wire),
                accept: None,
                bundle: Some(Bytes(bundle)),
                their_bundle: None,
                state: "requested".into(),
                last_sent: now,
                bootstrap_sent: 0,
            },
        );
        self.gt(format!(
            "friend request sent to {}",
            super::pair_ops::h4(&peer.0)
        ));
        Ok(json!({"request": bytes::hex(&id)}))
    }

    /// A `YGF1` piece from `sender`, opened by their group session in `group`.
    pub(in crate::engine) async fn friend_piece(
        &mut self,
        group: &str,
        sender: &MemberKey,
        plain: &[u8],
        now: u64,
    ) -> Result<Value> {
        ensure!(plain.len() > 5 && &plain[..4] == YGF1, "not a friend piece");
        let me = self.me()?;
        ensure!(
            self.active_member_of(group, &me)?,
            "this phone is not a member of that group"
        );
        let kind = plain[4];
        let body = &plain[5..];
        match kind {
            KIND_REQUEST => self.friend_request_in(group, sender, body, now).await,
            KIND_ACCEPT => self.friend_accept_in(sender, body, now).await,
            KIND_BOOTSTRAP | KIND_BOOTSTRAP_REPLY => {
                ensure!(body.len() > 16, "truncated bootstrap");
                let id = bytes::hex(&body[..16]);
                let r = self
                    .friends
                    .get(&id)
                    .cloned()
                    .ok_or_else(|| anyhow::anyhow!("no friend request for that bootstrap"))?;
                ensure!(
                    member_of(&r.peer.0)? == *sender
                        && now < r.expires
                        && matches!(r.state.as_str(), "accepted" | "done"),
                    "bootstrap does not match a live friend request"
                );
                let envelope = Envelope::decode(&body[16..])
                    .map_err(|_| anyhow::anyhow!("malformed bootstrap envelope"))?;
                ensure!(
                    envelope.header().destination == self.route,
                    "bootstrap is for another phone"
                );
                let taken = self.receive_contact(&envelope, now).await?;
                let contact_id = pairing::contact_id(&r.peer.0);
                if kind == KIND_BOOTSTRAP {
                    // Answer with kind 04, at most once an hour for repeats.
                    let reply = self
                        .contacts
                        .get(&contact_id)
                        .and_then(|c| c.bootstrap.clone());
                    if let Some(reply) = reply
                        && (taken["duplicate"] != true
                            || now >= r.bootstrap_sent.saturating_add(ANSWER_MS))
                    {
                        let mut b = body[..16].to_vec();
                        b.extend_from_slice(&reply.0);
                        self.friend_send(sender, &r.group, &ygf1(KIND_BOOTSTRAP_REPLY, &b), now)
                            .await?;
                        if let Some(x) = self.friends.get_mut(&id) {
                            x.bootstrap_sent = now;
                        }
                    }
                }
                self.friend_settle(now);
                Ok(json!({"friend_bootstrap": kind}))
            }
            _ => bail!("unknown friend piece"),
        }
    }

    async fn friend_request_in(
        &mut self,
        group: &str,
        sender: &MemberKey,
        body: &[u8],
        now: u64,
    ) -> Result<Value> {
        let s = Signed::decode(KIND_REQUEST, body)?;
        let mine = self.my_identity()?;
        ensure!(
            member_of(&s.requester)? == *sender,
            "request is not from its sender"
        );
        ensure!(s.recipient == mine, "request is for someone else");
        s.verify(KIND_REQUEST, &s.requester)?;
        let id = bytes::hex(&s.id);
        // The same signed request again (perhaps through another group): the same answer.
        if let Some(r) = self.friends.get(&id).cloned() {
            ensure!(r.request.0 == body, "a different request reuses that ID");
            if let Some(accept) = r.accept.clone()
                && now < r.expires
                && now >= r.last_sent.saturating_add(ANSWER_MS)
            {
                self.friend_send(sender, group, &ygf1(KIND_ACCEPT, &accept.0), now)
                    .await?;
                if let Some(x) = self.friends.get_mut(&id) {
                    x.last_sent = now;
                }
                return Ok(json!({"friend_accept_resent": true}));
            }
            return Ok(json!({"duplicate": true}));
        }
        ensure!(
            s.expires == s.created.saturating_add(LIFE_MS),
            "request lifetime is not 7 days"
        );
        ensure!(now < s.expires, "friend request has expired");
        ensure!(
            s.created <= now.saturating_add(AHEAD_MS),
            "friend request is from the future"
        );
        ensure!(
            s.week <= now / WEEK_MS,
            "starting week is ahead of this phone's"
        );
        let bundle = PublicBundle::decode(&s.bundle)?;
        bundle.validate()?;
        ensure!(
            bundle.identity == s.requester,
            "the bundle is not the requester's"
        );
        if self.is_friend(&s.requester) {
            self.gt("friend request ignored: already friends".into());
            return Ok(json!({"ignored": "already friends"}));
        }
        // Crossed requests: the smaller identity key's request wins.
        let crossed = self
            .friends
            .iter()
            .find(|(_, r)| !r.incoming && Self::live(r) && r.peer.0 == s.requester)
            .map(|(k, r)| (k.clone(), r.clone()));
        let auto = match &crossed {
            Some(_) if mine < s.requester => {
                self.gt("friend request crossed ours; ours wins".into());
                self.friends
                    .insert(id, self.incoming_record(group, &s, body, "replaced"));
                return Ok(json!({"ignored": "crossed, ours wins"}));
            }
            Some((theirs, r)) if r.state == "requested" => {
                if let Some(b) = r.bundle.as_ref() {
                    pairing::retire_offer_keys(&mut self.crypto, &b.0)?;
                }
                if let Some(x) = self.friends.get_mut(theirs) {
                    x.state = "replaced".into();
                }
                true
            }
            Some(_) => return Ok(json!({"ignored": "a crossed request is already accepted"})),
            None => false,
        };
        if !auto {
            ensure!(
                self.friends
                    .values()
                    .filter(|r| r.incoming && r.state == "waiting")
                    .count()
                    < INCOMING_MAX,
                "too many friend requests waiting"
            );
            ensure!(
                !self
                    .friends
                    .values()
                    .any(|r| r.incoming && r.state == "waiting" && r.peer.0 == s.requester),
                "a request from them is already waiting"
            );
        }
        self.friends
            .insert(id.clone(), self.incoming_record(group, &s, body, "waiting"));
        self.gt(format!(
            "friend request received from {}",
            super::pair_ops::h4(&sender.0)
        ));
        if auto {
            // Both asked: nothing more to ask the person.
            let name = self.profile.clone();
            self.friend_accept(&id, &name, now).await?;
            return Ok(json!({"friend_request": id, "accepted": true}));
        }
        Ok(json!({"friend_request": id}))
    }

    fn incoming_record(&self, group: &str, s: &Signed, body: &[u8], state: &str) -> FriendRequest {
        FriendRequest {
            incoming: true,
            peer: Bytes(s.requester.to_vec()),
            name: s.name.clone(),
            group: group.to_owned(),
            created: s.created,
            expires: s.expires,
            week: s.week,
            secret: Bytes(s.secret.to_vec()),
            request: Bytes(body.to_vec()),
            accept: None,
            bundle: None,
            their_bundle: Some(Bytes(s.bundle.clone())),
            state: state.into(),
            last_sent: 0,
            bootstrap_sent: 0,
        }
    }

    /// The person accepted a waiting request. `name` is the display name to send back.
    pub(in crate::engine) async fn friend_accept(
        &mut self,
        id: &str,
        name: &str,
        now: u64,
    ) -> Result<Value> {
        let r = self
            .friends
            .get(id)
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("That friend request has gone"))?;
        ensure!(
            r.incoming && r.state == "waiting",
            "That friend request is no longer waiting"
        );
        ensure!(now < r.expires, "That friend request has expired");
        let peer = member_of(&r.peer.0)?;
        let contact_id = pairing::contact_id(&r.peer.0);
        ensure!(
            !self.contacts.contains_key(&contact_id),
            "Finishing another connection with them. Try again in a minute"
        );
        ensure!(
            self.contacts.values().filter(|c| !c.hidden).count() < CONTACTS_MAX,
            "Contacts full"
        );
        let bundle = self.friend_bundle(now).await?;
        let mut s = Signed {
            id: bytes::unhex(id)?
                .try_into()
                .map_err(|_| anyhow::anyhow!("request id"))?,
            requester: r.peer.0.as_slice().try_into()?,
            recipient: self.my_identity()?,
            name: fit_name(name),
            week: 0,
            created: 0,
            expires: r.expires,
            secret: [0; 32],
            bundle: bundle.clone(),
            signature: [0; 64],
        };
        s.signature = self.sign(&s.accept_signing())?;
        let wire = s.encode(KIND_ACCEPT);
        self.friend_send(&peer, &r.group, &ygf1(KIND_ACCEPT, &wire), now)
            .await?;
        let theirs = r
            .their_bundle
            .clone()
            .ok_or_else(|| anyhow::anyhow!("request has no bundle"))?;
        self.friend_contact(&contact_id, &r, &bundle, &theirs.0, &wire, now)?;
        if let Some(x) = self.friends.get_mut(id) {
            x.state = "accepted".into();
            x.accept = Some(Bytes(wire));
            x.bundle = Some(Bytes(bundle));
            x.last_sent = now;
        }
        self.friend_bootstrap(id, now).await?;
        self.gt(format!(
            "friend request accepted: {}",
            super::pair_ops::h4(&peer.0)
        ));
        Ok(json!({"accepted": id, "contact": contact_id}))
    }

    /// The person chose Ignore. The record stays so a repeat is not asked again.
    pub(in crate::engine) fn friend_ignore(&mut self, id: &str) -> Result<Value> {
        let r = self
            .friends
            .get_mut(id)
            .ok_or_else(|| anyhow::anyhow!("That friend request has gone"))?;
        ensure!(
            r.incoming && r.state == "waiting",
            "That friend request is no longer waiting"
        );
        r.state = "ignored".into();
        Ok(json!({"ignored": id}))
    }

    async fn friend_accept_in(
        &mut self,
        sender: &MemberKey,
        body: &[u8],
        now: u64,
    ) -> Result<Value> {
        let s = Signed::decode(KIND_ACCEPT, body)?;
        ensure!(
            member_of(&s.recipient)? == *sender,
            "accept is not from its sender"
        );
        ensure!(
            s.requester == self.my_identity()?,
            "accept is for someone else"
        );
        s.verify(KIND_ACCEPT, &s.recipient)?;
        let id = bytes::hex(&s.id);
        let r = self
            .friends
            .get(&id)
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("no request of mine for that accept"))?;
        ensure!(
            !r.incoming && r.peer.0 == s.recipient,
            "accept does not match the request"
        );
        ensure!(
            s.expires == r.expires && now < r.expires,
            "accept for an expired request"
        );
        if r.state != "requested" {
            // A repeat (our request was resent): nothing new.
            return Ok(json!({"duplicate": true}));
        }
        let bundle = PublicBundle::decode(&s.bundle)?;
        bundle.validate()?;
        ensure!(bundle.identity == s.recipient, "the bundle is not theirs");
        let contact_id = pairing::contact_id(&s.recipient);
        ensure!(
            !self.contacts.contains_key(&contact_id),
            "a connection with them is still finishing"
        );
        ensure!(
            self.contacts.values().filter(|c| !c.hidden).count() < CONTACTS_MAX,
            "Contacts full"
        );
        let mine = r
            .bundle
            .clone()
            .ok_or_else(|| anyhow::anyhow!("request has no bundle"))?;
        let mut named = r.clone();
        named.name = s.name.clone();
        self.friend_contact(&contact_id, &named, &mine.0, &s.bundle, &r.request.0, now)?;
        if let Some(c) = self.contacts.get_mut(&contact_id) {
            c.remote_confirmation = Some(Bytes(body.to_vec()));
        }
        if let Some(x) = self.friends.get_mut(&id) {
            x.state = "accepted".into();
            x.name = s.name.clone();
            x.accept = Some(Bytes(body.to_vec()));
            x.their_bundle = Some(Bytes(s.bundle.clone()));
        }
        self.friend_bootstrap(&id, now).await?;
        self.gt(format!(
            "friend request answered by {}",
            super::pair_ops::h4(&sender.0)
        ));
        Ok(json!({"friend_accepted": id}))
    }

    /// Saves the other person as a "finishing" contact. `own` is this phone's signed message.
    fn friend_contact(
        &mut self,
        contact_id: &str,
        r: &FriendRequest,
        local: &[u8],
        remote: &[u8],
        own: &[u8],
        now: u64,
    ) -> Result<()> {
        let peer = PublicBundle::decode(remote)?;
        self.contacts.insert(
            contact_id.to_owned(),
            Contact {
                hidden: false,
                name: r.name.clone(),
                local: Bytes(local.to_vec()),
                remote: Bytes(remote.to_vec()),
                confirmation: Bytes(own.to_vec()),
                // The request (for the one who received it) or the accept (set by the caller).
                remote_confirmation: Some(r.request.clone()),
                ready: false,
                phase: FINISHING.into(),
                pair_secret: r.secret.clone(),
                week: r.week,
                bootstrap: None,
                setup_id: None,
                created: now,
                through: Some(r.group.clone()),
                deadline: Some(r.expires),
                secrets: BTreeMap::new(),
            },
        );
        self.crypto.identity.pin(
            &pairing::address(contact_id),
            &IdentityKey::decode(&peer.identity)?,
        )?;
        Ok(())
    }

    /// The phone with the smaller identity key sets up the contact session: kind 03 goes in a piece.
    async fn friend_bootstrap(&mut self, id: &str, now: u64) -> Result<()> {
        let Some(r) = self.friends.get(id).cloned() else {
            return Ok(());
        };
        if r.peer.0.as_slice() < self.my_identity()?.as_slice() {
            return Ok(()); // They start it.
        }
        let contact_id = pairing::contact_id(&r.peer.0);
        let Some(contact) = self.contacts.get(&contact_id).cloned() else {
            return Ok(());
        };
        if contact.ready {
            return Ok(());
        }
        // A cached kind 03 still inside its envelope lifetime is sent again as it is; otherwise one
        // is made (again) from the same session.
        let cached = contact
            .bootstrap
            .as_ref()
            .and_then(|b| Envelope::decode(&b.0).ok())
            .filter(|e| e.header().expires_ms > now.saturating_add(HOUR_MS));
        let envelope = match cached {
            Some(e) => e,
            None => {
                if contact.setup_id.is_none() {
                    let remote = PublicBundle::decode(&contact.remote.0)?;
                    process_prekey_bundle(
                        &pairing::address(&contact_id),
                        &pairing::address(&self.local_id()?),
                        &mut self.crypto.sessions,
                        &mut self.crypto.identity,
                        &remote.prekey_bundle()?,
                        UNIX_EPOCH + Duration::from_millis(now),
                        &mut OsRng.unwrap_err(),
                    )
                    .await?;
                }
                let e = self.encrypt(&contact_id, &contact, 3, &[], now).await?;
                let setup = e.header().id;
                self.queue(&contact_id, e.clone(), 3, now)?;
                self.contacts.get_mut(&contact_id).unwrap().setup_id = Some(setup);
                e
            }
        };
        let peer = member_of(&r.peer.0)?;
        let mut b = bytes::unhex(id)?;
        b.extend_from_slice(&envelope.encode());
        self.friend_send(&peer, &r.group, &ygf1(KIND_BOOTSTRAP, &b), now)
            .await?;
        if let Some(x) = self.friends.get_mut(id) {
            x.bootstrap_sent = now;
        }
        Ok(())
    }

    /// Marks requests whose contact is now Ready as done.
    fn friend_settle(&mut self, _now: u64) {
        let ready: Vec<String> = self
            .friends
            .iter()
            .filter(|(_, r)| r.state == "accepted")
            .filter(|(_, r)| {
                self.contacts
                    .get(&pairing::contact_id(&r.peer.0))
                    .is_some_and(|c| c.ready)
            })
            .map(|(k, _)| k.clone())
            .collect();
        for k in ready {
            if let Some(r) = self.friends.get_mut(&k) {
                r.state = "done".into();
            }
        }
    }

    /// Resends, expiry and clean-up; run with the group tick.
    pub(in crate::engine) async fn friend_tick(&mut self, now: u64) -> Result<Value> {
        self.friend_settle(now);
        self.friends
            .retain(|_, r| now < r.expires.saturating_add(KEEP_MS));
        let mut ended = Vec::new();
        for (id, r) in self.friends.clone() {
            if !Self::live(&r) {
                continue;
            }
            let peer = member_of(&r.peer.0)?;
            // Expired, or no group left to finish through: it ends here.
            if now >= r.expires || !self.shares_a_group(&peer) {
                let contact_id = pairing::contact_id(&r.peer.0);
                if r.state == "accepted" && self.contacts.get(&contact_id).is_some_and(|c| !c.ready)
                {
                    self.retire(&contact_id)?;
                } else if let Some(b) = r.bundle.as_ref() {
                    pairing::retire_offer_keys(&mut self.crypto, &b.0)?;
                }
                if let Some(x) = self.friends.get_mut(&id) {
                    x.state = if r.state == "waiting" {
                        "expired"
                    } else {
                        "failed"
                    }
                    .into();
                }
                ended.push(id);
                continue;
            }
            if r.state == "requested"
                && now >= r.last_sent.saturating_add(RESEND_MS)
                && self
                    .friend_send(&peer, &r.group, &ygf1(KIND_REQUEST, &r.request.0), now)
                    .await
                    .is_ok()
                && let Some(x) = self.friends.get_mut(&id)
            {
                x.last_sent = now;
            }
            if r.state == "accepted" && now >= r.bootstrap_sent.saturating_add(RESEND_MS) {
                let _ = self.friend_bootstrap(&id, now).await;
            }
        }
        if !ended.is_empty() {
            self.gt(format!("{} friend request(s) didn't finish", ended.len()));
        }
        Ok(json!({"ended": ended}))
    }

    /// For the screens: every request still worth showing.
    pub(in crate::engine) fn friend_requests_view(&self) -> Value {
        json!(
            self.friends
                .iter()
                .filter(|(_, r)| r.state != "replaced")
                .filter_map(|(id, r)| {
                    let peer = member_of(&r.peer.0).ok()?;
                    Some(json!({"id": id, "peer": bytes::hex(&peer.0), "name": r.name, "group": r.group,
                        "incoming": r.incoming, "state": r.state, "expires": r.expires}))
                })
                .collect::<Vec<_>>()
        )
    }
}

/// What a contact added through a group shows until the session is set up.
pub(super) const FINISHING: &str = "Finishing friend request";
/// What it shows after: it was not checked in person.
pub(super) const ADDED_THROUGH_GROUP: &str = "Added through a group, not checked in person";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_round_trips_and_its_signature_covers_the_secret() {
        let s = Signed {
            id: [7; 16],
            requester: [5; 33],
            recipient: [6; 33],
            name: "Ravi".into(),
            week: 2900,
            created: 1_000,
            expires: 1_000 + LIFE_MS,
            secret: [9; 32],
            bundle: vec![1, 2, 3],
            signature: [4; 64],
        };
        let wire = s.encode(KIND_REQUEST);
        let back = Signed::decode(KIND_REQUEST, &wire).unwrap();
        assert_eq!(back.encode(KIND_REQUEST), wire);
        // The secret is on the wire, but only its digest is signed.
        assert!(wire.windows(32).any(|w| w == [9; 32]));
        assert!(!s.request_signing().windows(32).any(|w| w == [9; 32]));
        let accept = s.encode(KIND_ACCEPT);
        assert_eq!(
            Signed::decode(KIND_ACCEPT, &accept)
                .unwrap()
                .encode(KIND_ACCEPT),
            accept
        );
    }

    #[test]
    fn names_are_cut_to_64_bytes_on_a_character_boundary() {
        let long = "é".repeat(40);
        let n = fit_name(&long);
        assert!(n.len() <= 64 && n.chars().all(|c| c == 'é'));
        assert_eq!(fit_name("  "), "Yap user");
    }
}

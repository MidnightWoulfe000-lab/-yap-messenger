//! Transactional endpoint state machine. The host must commit the returned state
//! before publishing any of its results. Errors discard the entire staged state.
use crate::{
    bytes::{self, Bytes},
    pairing::{self, PublicBundle},
    store::CryptoStore,
};
use anyhow::{Result, bail, ensure};
use libsignal_protocol::*;
use rand::{TryRngCore, rngs::OsRng};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    time::{Duration, UNIX_EPOCH},
};
use yap_core::attachment::{CLASS_SMALL, OuterKind, Piece, Yam1};
use yap_core::envelope::{BINDING_BYTES, Envelope, Header, MAX_LIFETIME_MS, Token};

mod authoring;
mod backup;
mod catchup;
mod flare;
mod friends;
mod group_info;
mod group_keys;
mod groups;
mod labelled;
mod old_keys;
mod pair_ops;
mod removals;
mod returns;
pub use flare::{FLARE_KIND, FlareOutcome};
pub use group_keys::{Handover, PeerKey};
pub use groups::{GroupStore, JoinRow, LogRow};
pub use pair_ops::Attempt;

pub const SNAPSHOT_MAX: usize = 8 * 1024 * 1024 - 64 * 1024; // reserve host settings/format overhead
#[derive(Clone, Serialize, Deserialize)]
pub struct State {
    version: u8,
    pub crypto: CryptoStore,
    route: Token,
    next_key: u32,
    next_ui: u64,
    last_time: u64,
    offers: BTreeMap<String, Offer>,
    attempts: BTreeMap<String, Attempt>,
    /// Our display name for the `01` message (set by the host with each link call).
    #[serde(default)]
    profile: String,
    current_offer: Option<String>,
    contacts: BTreeMap<String, Contact>,
    messages: Vec<StoredMessage>,
    outbox: BTreeMap<String, Pending>,
    read: BTreeMap<String, u64>,
    texts: BTreeMap<String, Accepted>,
    bootstraps: BTreeMap<String, Accepted>,
    controls: BTreeMap<String, Seen>,
    retry_windows: BTreeMap<String, RetryWindow>,
    /// Group governance logs, parked events and "Waiting to be let in" entries (stage 7).
    #[serde(default)]
    groups: GroupStore,
    /// Reactions that arrived before the message they are about (kept up to 7 days).
    #[serde(default)]
    pending_reactions: Vec<crate::extras::Pending>,
    /// Friend requests sent and received through groups, by request ID (encrypted pairing §5).
    #[serde(default)]
    friends: BTreeMap<String, friends::FriendRequest>,
    /// Profile backup, restore and the new phone notice (spec `profile-backup-spec-v1.md`).
    #[serde(default)]
    backup: backup::BackupState,
    /// Friends flares: the policy flag, the record of every flare manifest acknowledged, the class
    /// index and the fan-out jobs (flare engine specification 4).
    #[serde(default)]
    flares: flare::FlareState,
    /// What this call tells the vault and the host about flares. Taken at the end of every call.
    #[serde(skip)]
    flare_out: flare::FlareOut,
    /// The route the envelope being handled now arrived by ("nearby", "internet", "direct"),
    /// if the host said. Set for the length of one `receive` call, never saved.
    #[serde(skip)]
    arriving_via: Option<String>,
}
#[derive(Clone, Serialize, Deserialize)]
struct Offer {
    /// Group this code invites people to (set locally on the inviter's phone only).
    #[serde(default)]
    group: Option<String>,
    public: Bytes,
    /// The fresh 32-byte pairing key shown in this QR (never reused).
    key: Bytes,
    /// A phone sent a `PAIR_FIND` for this code: someone scanned it, so it must not rotate.
    #[serde(default)]
    handed: bool,
    bound: Option<String>,
}
#[derive(Clone, Serialize, Deserialize)]
struct Contact {
    /// A record kept only for a group join's pairwise session: never shown, removed with the attempt.
    #[serde(default)]
    hidden: bool,
    name: String,
    local: Bytes,
    remote: Bytes,
    confirmation: Bytes,
    remote_confirmation: Option<Bytes>,
    ready: bool,
    phase: String,
    /// The pair secret and starting week agreed in the channel (for rotating labels).
    pair_secret: Bytes,
    week: u64,
    /// The pair secret by week (rotating labels). Seeded from `pair_secret` by `prune`, which
    /// then clears `pair_secret`, steps forward each week and deletes weeks 26 hours after they end.
    #[serde(default)]
    secrets: BTreeMap<u64, Bytes>,
    /// The exact cached bootstrap bytes (initiator: kind 03; responder: kind 04), resent only
    /// through the pairing queue.
    bootstrap: Option<Bytes>,
    setup_id: Option<Token>,
    created: u64,
    /// The group a friend request came through (None: paired in person).
    #[serde(default)]
    through: Option<String>,
    /// For a contact added through a group: the request's signed expiry, its deadline to be Ready.
    #[serde(default)]
    deadline: Option<u64>,
}
/// One envelope for the vault to store (stage 5a).
pub struct NewOutbox {
    pub message_id: String,
    pub contact: String,
    pub key: Vec<u8>,
    pub created: u64,
    pub bytes: Vec<u8>,
    /// `0` any route, `1` the internet only (a friends flare and its receipts).
    pub route: u8,
}
#[derive(Clone, Serialize, Deserialize)]
struct Pending {
    contact: String,
    /// The encoded envelope. Not saved in the snapshot: the vault keeps it in the typed `outbox`
    /// table (stage 5a) and fills it in again where it is needed.
    #[serde(skip)]
    bytes: Bytes,
    /// The envelope's relay key.
    #[serde(default)]
    key: Bytes,
    kind: u8,
    expires: u64,
    created: u64,
    last_sent: u64,
    attempts: u32,
    /// `0` any route, `1` the internet only (4.2).
    #[serde(default)]
    route: u8,
    /// The 16-byte flare ID of an outgoing friends flare row, empty for everything else.
    #[serde(default)]
    flare: Bytes,
}
#[derive(Clone, Serialize, Deserialize)]
struct Accepted {
    digest: Bytes,
    response: Bytes,
    expires: u64,
    last_scheduled: u64,
    /// The route the stored receipt was made with, so a regenerated receipt is routed the same way.
    #[serde(default)]
    route: u8,
    /// `0` ordinary, `1` flare, `2` a piece that arrived before its manifest (4.4).
    #[serde(default)]
    class: u8,
    /// The attachment ID of a manifest or piece (empty for anything else).
    #[serde(default)]
    attachment: Bytes,
}
#[derive(Clone, Serialize, Deserialize)]
struct Seen {
    digest: Bytes,
    expires: u64,
    at: u64,
}
#[derive(Clone, Serialize, Deserialize)]
struct RetryWindow {
    start: u64,
    count: u32,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct StoredMessage {
    pub id: String,
    pub ui_id: u64,
    pub contact: String,
    pub mine: bool,
    pub body: String,
    pub created: u64,
    pub receipt_at: Option<u64>,
    pub status: String,
    pub generation: String,
    pub acknowledged_at: Option<u64>,
    /// Set for an attachment message (`YEP1` kind 5); the bytes live in the attachment store.
    #[serde(default)]
    pub attachment: Option<AttachmentInfo>,
    /// Hops left in the envelope when it arrived (received messages). The hop byte is outside the
    /// envelope's binding, so this is what the envelope reports, not something proven.
    #[serde(default)]
    pub hops_left: Option<u8>,
    /// The ID of the message this one answers, and the sender's copy of what it said (`YEP1` kind 7).
    #[serde(default)]
    pub reply_to: Option<String>,
    #[serde(default)]
    pub reply_quote: Option<String>,
    /// Marked "Forwarded" by the sender (`YEP1` kind 7).
    #[serde(default)]
    pub forwarded: bool,
    /// One reaction per person (`YEP1` kind 8 applies them).
    #[serde(default)]
    pub reactions: Vec<crate::extras::Reacted>,
    /// How the message is known to have travelled: for a received message the route of the first
    /// copy that opened; for a sent one each transport that confirmed it. Empty when not known.
    #[serde(default)]
    pub via: Vec<String>,
}
/// What a manifest says about an attachment, without its key.
#[derive(Clone, Serialize, Deserialize)]
pub struct AttachmentInfo {
    pub id: String,
    pub kind: u8,
    pub size: u64,
    pub encrypted_size: u64,
    pub name: String,
    pub mime: String,
    pub voice_ms: u32,
}
/// The file name that marks a profile photo sent automatically after pairing (a local convention:
/// the manifest has no field for it, see `stage4.md`).
pub const AVATAR_NAME: &str = "yap-avatar";
/// Sent in place of a new profile photo when the photo was removed: friends then show no photo.
pub const AVATAR_CLEAR_NAME: &str = "yap-avatar-clear";
/// A changed profile name, sent as a tiny hidden file (its bytes are the name in UTF-8).
pub const PROFILE_NAME_NAME: &str = "yap-profile-name";
/// A friend's UnifiedPush address, sent as a tiny hidden file (UTF-8; a single zero byte means
/// "stop sending wake-ups").
pub const PUSH_ENDPOINT_NAME: &str = "yap-push-endpoint";
/// A friend's onion address and the ISO week it was made for ("address week"; a single zero byte
/// means "none").
pub const ONION_NAME: &str = "yap-onion";
/// True for the hidden files that carry a friend's profile: they are never chat messages and
/// never count as unread.
pub fn is_profile_file(name: &str) -> bool {
    matches!(
        name,
        AVATAR_NAME | AVATAR_CLEAR_NAME | PROFILE_NAME_NAME | PUSH_ENDPOINT_NAME | ONION_NAME
    )
}
/// The file name that marks a group's picture sent to its members. Like the avatar it is not a chat
/// message: it is left out of the group chat view and adopted only if it matches the group's signed info.
pub const GROUP_PHOTO_NAME: &str = "yap-group-photo";
/// Message kinds that carry user content and are counted as such.
fn is_data(kind: u8) -> bool {
    matches!(kind, 1 | 5 | 6 | 7 | 8 | 9)
}

impl State {
    pub async fn new(now: u64) -> Result<Self> {
        let mut result = Self {
            version: 1,
            crypto: CryptoStore::default(),
            route: pairing::random_token(),
            next_key: 1,
            next_ui: 1,
            last_time: now,
            offers: BTreeMap::new(),
            attempts: BTreeMap::new(),
            profile: String::new(),
            current_offer: None,
            contacts: BTreeMap::new(),
            messages: Vec::new(),
            outbox: BTreeMap::new(),
            read: BTreeMap::new(),
            texts: BTreeMap::new(),
            bootstraps: BTreeMap::new(),
            controls: BTreeMap::new(),
            retry_windows: BTreeMap::new(),
            groups: GroupStore::default(),
            pending_reactions: Vec::new(),
            arriving_via: None,
            friends: BTreeMap::new(),
            backup: Default::default(),
            flares: Default::default(),
            flare_out: Default::default(),
        };
        result.make_offer(now, false).await?;
        Ok(result)
    }
    fn local_id(&self) -> Result<String> {
        Ok(pairing::contact_id(
            &self.crypto.identity.pair()?.identity_key().serialize(),
        ))
    }
    fn control_count(&self) -> usize {
        self.outbox.values().filter(|v| !is_data(v.kind)).count()
    }
    fn text_count(&self) -> usize {
        self.outbox.values().filter(|v| is_data(v.kind)).count()
    }
    fn generation(contact: &Contact) -> Result<String> {
        Ok(bytes::hex(&PublicBundle::decode(&contact.local.0)?.hint))
    }
    fn dedup_key(id: &str, contact: &Contact, message: Token) -> Result<String> {
        Ok(format!(
            "{id}:{}:{}",
            Self::generation(contact)?,
            bytes::hex(&message)
        ))
    }
    fn check(&self, now: u64) -> Result<()> {
        ensure!(self.version == 1, "unsupported endpoint state");
        ensure!(
            now >= self.last_time,
            "clock moved backwards; correct the clock to reopen this identity"
        );
        ensure!(
            self.contacts.len() <= 64
                && self.offers.len() <= 68
                && self.messages.len() <= 512
                && self.outbox.len() <= 512
                && self.texts.len() <= 4096
                && self.controls.len() <= 512
                && self.bootstraps.len() <= 64,
            "endpoint exceeds state limits"
        );
        Ok(())
    }
    /// How many reactions are waiting for their message.
    pub fn pending_reaction_count(&self) -> usize {
        self.pending_reactions.len()
    }
    fn prune(&mut self, now: u64) -> Result<()> {
        self.prune_attempts(now)?;
        self.step_pair_secrets(now);
        crate::extras::expire_pending(&mut self.pending_reactions, now);
        self.prune_group_keys(now);
        self.first_group_infos();
        self.author_member_names();
        self.stamp_info_changes(now);
        self.prune_group_photos(now);
        self.prune_flares(now);
        let expired: Vec<String> = self
            .offers
            .iter()
            .filter_map(|(nonce, offer)| {
                let bundle = PublicBundle::decode(&offer.public.0).ok()?;
                let mutual = offer
                    .bound
                    .as_ref()
                    .and_then(|id| self.contacts.get(id))
                    .is_some_and(|c| c.remote_confirmation.is_some());
                let deadline = if mutual {
                    bundle.created.saturating_add(MAX_LIFETIME_MS)
                } else {
                    bundle.expires
                };
                (deadline <= now).then(|| nonce.clone())
            })
            .collect();
        for nonce in expired {
            if let Some(offer) = self.offers.remove(&nonce) {
                pairing::retire_offer_keys(&mut self.crypto, &offer.public.0)?;
                if let Some(id) = offer.bound {
                    if let Some(contact) = self.contacts.get_mut(&id)
                        && !contact.ready
                    {
                        contact.phase = "Pairing expired; retire and pair again".into();
                    }
                    self.crypto.sessions.0.remove(&id);
                    self.crypto.identity.retire(&pairing::address(&id));
                    self.outbox.retain(|_, p| p.contact != id);
                }
                if self.current_offer.as_ref() == Some(&nonce) {
                    self.current_offer = None;
                }
            }
        }
        let expired: Vec<String> = self
            .outbox
            .iter()
            .filter(|(_, pending)| pending.expires <= now)
            .map(|(id, _)| id.clone())
            .collect();
        for id in expired {
            self.outbox.remove(&id);
            if let Some(m) = self
                .messages
                .iter_mut()
                .find(|m| m.mine && m.id == id && m.receipt_at.is_none())
            {
                m.status = "Expired without recipient confirmation".into();
            }
        }
        self.texts.retain(|_, v| v.expires > now);
        self.controls.retain(|_, v| v.expires > now);
        self.bootstraps.retain(|_, v| v.expires > now);
        self.retry_windows
            .retain(|_, v| now.saturating_sub(v.start) < 60_000);
        Ok(())
    }
    /// `force` is the person asking for a new code (after a pairing that went wrong): the code a
    /// friend has found is dropped and its keys retired, so their half-finished scan simply fails.
    async fn make_offer(&mut self, now: u64, force: bool) -> Result<()> {
        // A code a friend has already found (their `PAIR_FIND` matched it) stays until it expires:
        // replacing it would leave their scan pointing at a code that no longer exists.
        if !force
            && let Some(nonce) = self.current_offer.as_ref()
            && let Some(o) = self.offers.get(nonce)
            && o.handed
            && o.bound.is_none()
            && PublicBundle::decode(&o.public.0).is_ok_and(|b| b.expires > now)
        {
            if let Ok(me) = self.local_id() {
                pair_ops::trace(&me, "offer: kept the code a friend has found".into());
            }
            return Ok(());
        }
        if let Some(nonce) = self.current_offer.clone()
            && self.offers.get(&nonce).is_some_and(|o| o.bound.is_none())
        {
            let old = self.offers.remove(&nonce).unwrap();
            pairing::retire_offer_keys(&mut self.crypto, &old.public.0)?;
            self.current_offer = None;
        }
        ensure!(
            self.offers.values().filter(|o| o.bound.is_none()).count() < 4,
            "too many unbound pairing attempts"
        );
        let id = self.next_key;
        self.next_key = self
            .next_key
            .checked_add(1)
            .ok_or_else(|| anyhow::anyhow!("prekey identifiers exhausted"))?;
        let bundle = PublicBundle::create(&mut self.crypto, id, self.route, now).await?;
        let nonce = bytes::hex(&bundle.nonce);
        self.offers.insert(
            nonce.clone(),
            Offer {
                group: None,
                public: Bytes(bundle.encode()?),
                key: Bytes(pairing::random_key().to_vec()),
                handed: false,
                bound: None,
            },
        );
        if let Ok(me) = self.local_id()
            && let Some(o) = self.offers.get(&nonce)
            && let Ok(b) = PublicBundle::decode(&o.public.0)
            && let Ok(k) = o.key.0.as_slice().try_into()
            && let Ok(q) = b.qr_v2(k)
        {
            pair_ops::trace(
                &me,
                format!(
                    "offer: new code {} on screen (nonce {})",
                    pair_ops::h4(&q.bundle_hash),
                    &nonce[..8]
                ),
            );
        }
        self.current_offer = Some(nonce);
        Ok(())
    }
    async fn encrypt(
        &mut self,
        id: &str,
        contact: &Contact,
        kind: u8,
        payload: &[u8],
        now: u64,
    ) -> Result<Envelope> {
        self.encrypt_until(id, contact, kind, payload, now, None)
            .await
    }
    /// As `encrypt`, with the envelope's expiry given (a friends flare's is `posted + 24 hours`
    /// whenever the envelope is made, 4.4). `None` is the ordinary 24 hours from now.
    async fn encrypt_until(
        &mut self,
        id: &str,
        contact: &Contact,
        kind: u8,
        payload: &[u8],
        now: u64,
        expires: Option<u64>,
    ) -> Result<Envelope> {
        ensure!(
            !self.backup.reconnecting(id),
            "Waiting to reconnect: this friend has a new phone"
        );
        let remote = PublicBundle::decode(&contact.remote.0)?;
        // The session bootstrap travels on the pairing link by route and hint. Everything else is
        // addressed by the hour's label with a random hint (rotating address labels).
        let labelled = !matches!(kind, 3 | 4);
        let label = if labelled {
            Some(contact.outgoing_label(now)?)
        } else {
            None
        };
        let header = Header {
            class: 1,
            copies: 96,
            id: pairing::random_token(),
            destination: label.as_ref().map_or(remote.route, |l| l.0),
            sender_hint: if labelled {
                pairing::random_token()
            } else {
                remote.hint
            },
            created_ms: now,
            expires_ms: match expires {
                Some(at) => at,
                None => now
                    .checked_add(MAX_LIFETIME_MS)
                    .ok_or_else(|| anyhow::anyhow!("clock overflow"))?,
            },
            hops: 8,
        };
        let mut plain = b"YEP1".to_vec();
        plain.extend_from_slice(&header.binding());
        plain.push(kind);
        if kind == 1 {
            plain.extend_from_slice(&(payload.len() as u32).to_be_bytes());
        }
        plain.extend_from_slice(payload);
        let local_address = pairing::address(&self.local_id()?);
        let message = message_encrypt(
            &plain,
            &pairing::address(id),
            &local_address,
            &mut self.crypto.sessions,
            &mut self.crypto.identity,
            UNIX_EPOCH + Duration::from_millis(now),
            &mut OsRng.unwrap_err(),
        )
        .await?;
        let mut cipher = vec![message.message_type() as u8];
        cipher.extend_from_slice(message.serialize());
        if let Some((_, label_key)) = label {
            cipher = contact.wrap(&label_key, &header, &cipher)?;
        }
        Envelope::new(header, cipher)
            .map_err(|_| anyhow::anyhow!("encrypted message exceeds envelope bound"))
    }
    fn queue(&mut self, id: &str, envelope: Envelope, kind: u8, now: u64) -> Result<()> {
        self.queue_routed(id, envelope, kind, now, 0, &[])
    }
    /// Queues an envelope with its route (`1` is the internet only) and, for a friends flare row,
    /// the flare's ID (4.2).
    fn queue_routed(
        &mut self,
        id: &str,
        envelope: Envelope,
        kind: u8,
        now: u64,
        route: u8,
        flare: &[u8],
    ) -> Result<()> {
        if matches!(kind, 3 | 4) {
            // Bootstrap messages travel only through the pairing queue, never the outbox.
            let contact = self
                .contacts
                .get_mut(id)
                .ok_or_else(|| anyhow::anyhow!("contact not found"))?;
            contact.bootstrap = Some(Bytes(envelope.encode()));
            return Ok(());
        }
        let key = bytes::hex(&envelope.header().id);
        if self.outbox.contains_key(&key) {
            return Ok(());
        }
        ensure!(
            self.outbox.len() < 512
                && (if is_data(kind) {
                    self.text_count() < 448
                } else {
                    self.control_count() < 64
                }),
            "outgoing storage full; retry later"
        );
        self.outbox.insert(
            key,
            Pending {
                contact: id.to_owned(),
                key: Bytes(envelope.relay_key().to_vec()),
                bytes: Bytes(envelope.encode()),
                kind,
                expires: envelope.header().expires_ms,
                created: now,
                last_sent: 0,
                attempts: 0,
                route,
                flare: Bytes(flare.to_vec()),
            },
        );
        Ok(())
    }
    async fn send(&mut self, id: &str, text: &str, now: u64) -> Result<Value> {
        ensure!(
            !text.is_empty() && text.len() <= 4096,
            "messages must be 1–4096 UTF-8 bytes"
        );
        ensure!(
            self.messages.len() < 512 && self.text_count() < 448,
            "message storage is full; clear visible history or wait for receipts"
        );
        let contact = self
            .contacts
            .get(id)
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("contact not found"))?;
        ensure!(contact.ready, "mutual pairing is not complete");
        let envelope = self.encrypt(id, &contact, 1, text.as_bytes(), now).await?;
        let message_id = bytes::hex(&envelope.header().id);
        self.messages.push(StoredMessage {
            id: message_id.clone(),
            ui_id: self.next_ui,
            contact: id.to_owned(),
            mine: true,
            body: text.to_owned(),
            created: now,
            receipt_at: None,
            status: "Queued".into(),
            generation: Self::generation(&contact)?,
            acknowledged_at: None,
            attachment: None,
            hops_left: None,
            reply_to: None,
            reply_quote: None,
            forwarded: false,
            reactions: Vec::new(),
            via: Vec::new(),
        });
        self.next_ui += 1;
        self.queue(id, envelope, 1, now)?;
        Ok(json!({"message":message_id}))
    }
    /// Sends text with a reply and/or the forwarded mark (`YEP1` kind 7).
    async fn send_extras(
        &mut self,
        id: &str,
        text: &str,
        reply_to: Option<&str>,
        quote: &str,
        forwarded: bool,
        now: u64,
    ) -> Result<Value> {
        ensure!(
            self.messages.len() < 512 && self.text_count() < 448,
            "message storage is full; clear visible history or wait for receipts"
        );
        let contact = self
            .contacts
            .get(id)
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("contact not found"))?;
        ensure!(contact.ready, "mutual pairing is not complete");
        let reply = match reply_to {
            Some(t) => Some(crate::extras::Reply {
                target: bytes::unhex(t)?
                    .try_into()
                    .map_err(|_| anyhow::anyhow!("reply target"))?,
                quote: quote.to_owned(),
            }),
            None => None,
        };
        let payload = crate::extras::encode_extras(&crate::extras::Extras {
            forwarded,
            reply,
            text: text.to_owned(),
        })?;
        let envelope = self.encrypt(id, &contact, 7, &payload, now).await?;
        let message_id = bytes::hex(&envelope.header().id);
        self.messages.push(StoredMessage {
            id: message_id.clone(),
            ui_id: self.next_ui,
            contact: id.to_owned(),
            mine: true,
            body: text.to_owned(),
            created: now,
            receipt_at: None,
            status: "Queued".into(),
            generation: Self::generation(&contact)?,
            acknowledged_at: None,
            attachment: None,
            hops_left: None,
            reply_to: reply_to.map(str::to_owned),
            reply_quote: reply_to.map(|_| quote.to_owned()),
            forwarded,
            reactions: Vec::new(),
            via: Vec::new(),
        });
        self.next_ui += 1;
        self.queue(id, envelope, 7, now)?;
        Ok(json!({"message":message_id}))
    }

    /// Sends a reaction (`YEP1` kind 8): an empty `emoji` takes mine away. It replaces my earlier one.
    async fn send_reaction(
        &mut self,
        id: &str,
        target: &str,
        emoji: &str,
        now: u64,
    ) -> Result<Value> {
        let target_bytes: [u8; 16] = bytes::unhex(target)?
            .try_into()
            .map_err(|_| anyhow::anyhow!("reaction target"))?;
        let payload = crate::extras::encode_reaction(&target_bytes, emoji)?;
        ensure!(
            self.text_count() < 448,
            "outgoing storage full; retry later"
        );
        let contact = self
            .contacts
            .get(id)
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("contact not found"))?;
        ensure!(contact.ready, "mutual pairing is not complete");
        ensure!(
            self.messages
                .iter()
                .any(|m| m.contact == id && m.id == target),
            "that message is not in this chat"
        );
        let envelope = self.encrypt(id, &contact, 8, &payload, now).await?;
        let message_id = bytes::hex(&envelope.header().id);
        if let Some(m) = self
            .messages
            .iter_mut()
            .find(|m| m.contact == id && m.id == target)
        {
            crate::extras::apply_reaction(&mut m.reactions, "me", emoji, now);
        }
        self.queue(id, envelope, 8, now)?;
        Ok(json!({"message":message_id}))
    }

    /// Applies a reaction that arrived from `id`, or keeps it until its message turns up.
    /// Returns what the host needs to decide on a notification.
    fn take_reaction(&mut self, id: &str, r: &crate::extras::Reaction, at: u64, now: u64) -> Value {
        let target = bytes::hex(&r.target);
        if let Some(m) = self
            .messages
            .iter_mut()
            .find(|m| m.contact == id && m.id == target)
        {
            let before = m
                .reactions
                .iter()
                .find(|x| x.who == "them")
                .map(|x| x.emoji.clone());
            crate::extras::apply_reaction(&mut m.reactions, "them", &r.emoji, at);
            let after = m
                .reactions
                .iter()
                .find(|x| x.who == "them")
                .map(|x| x.emoji.clone());
            let changed = before != after && after.is_some();
            return json!({"type":"reaction","chat":id,"target":target,"emoji":r.emoji,
                "applied":true,"notify":changed && m.mine});
        }
        crate::extras::hold_pending(
            &mut self.pending_reactions,
            crate::extras::Pending {
                chat: id.to_owned(),
                target: target.clone(),
                who: "them".into(),
                emoji: r.emoji.clone(),
                at,
                received: now,
            },
            now,
        );
        json!({"type":"reaction","chat":id,"target":target,"emoji":r.emoji,"applied":false,"notify":false})
    }

    /// Queues an attachment: its manifest (kind 5) and every piece (kind 6), each as its own
    /// envelope. The host has already encrypted the file and holds the bytes in the store.
    async fn send_attachment(
        &mut self,
        id: &str,
        manifest: &[u8],
        pieces: &[Vec<u8>],
        now: u64,
    ) -> Result<Value> {
        let m = Yam1::decode(manifest)
            .map_err(|e| anyhow::anyhow!("invalid attachment manifest: {e:?}"))?;
        ensure!(m.equations_hold(), "invalid attachment manifest");
        ensure!(
            m.class == CLASS_SMALL && !pieces.is_empty() && pieces.len() <= 5,
            "an attachment is 1 to 5 pieces"
        );
        let mut total = 0u64;
        for raw in pieces {
            let piece = Piece::decode(raw, OuterKind::Contact, false)
                .map_err(|e| anyhow::anyhow!("invalid attachment piece: {e:?}"))?;
            ensure!(
                piece.id == m.id && piece.check_manifest(&m).is_ok(),
                "piece does not match its manifest"
            );
            total += piece.bytes.len() as u64;
        }
        ensure!(total == m.encrypted_size, "pieces do not cover the file");
        ensure!(
            self.messages.len() < 512 && self.text_count() + 1 + pieces.len() <= 448,
            "message storage is full; wait for receipts"
        );
        let contact = self
            .contacts
            .get(id)
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("contact not found"))?;
        ensure!(contact.ready, "mutual pairing is not complete");
        let envelope = self.encrypt(id, &contact, 5, manifest, now).await?;
        let message_id = bytes::hex(&envelope.header().id);
        self.messages.push(StoredMessage {
            id: message_id.clone(),
            ui_id: self.next_ui,
            contact: id.to_owned(),
            mine: true,
            body: attachment_label(&m),
            created: now,
            receipt_at: None,
            status: "Queued".into(),
            generation: Self::generation(&contact)?,
            acknowledged_at: None,
            attachment: Some(attachment_info(&m)),
            hops_left: None,
            reply_to: None,
            reply_quote: None,
            forwarded: false,
            reactions: Vec::new(),
            via: Vec::new(),
        });
        self.next_ui += 1;
        self.queue(id, envelope, 5, now)?;
        for raw in pieces {
            let piece = self.encrypt(id, &contact, 6, raw, now).await?;
            self.queue(id, piece, 6, now)?;
        }
        Ok(json!({"message":message_id}))
    }
    fn ready(&mut self, id: &str) -> Result<()> {
        let contact = self
            .contacts
            .get_mut(id)
            .ok_or_else(|| anyhow::anyhow!("contact missing"))?;
        if !contact.ready {
            contact.ready = true;
            contact.phase = if contact.through.is_some() {
                friends::ADDED_THROUGH_GROUP
            } else {
                "Paired and verified"
            }
            .into();
            let local = PublicBundle::decode(&contact.local.0)?;
            pairing::retire_offer_keys(&mut self.crypto, &contact.local.0)?;
            let nonce = bytes::hex(&local.nonce);
            self.offers.remove(&nonce);
            if self.current_offer.as_ref() == Some(&nonce) {
                self.current_offer = None;
            }
        }
        Ok(())
    }
    fn cached_response(
        &mut self,
        id: &str,
        cache_key: &str,
        bootstrap: bool,
        now: u64,
    ) -> Result<()> {
        let record = if bootstrap {
            self.bootstraps.get(cache_key)
        } else {
            self.texts.get(cache_key)
        }
        .cloned()
        .ok_or_else(|| anyhow::anyhow!("missing acceptance"))?;
        if now.saturating_sub(record.last_scheduled) < 10_000 {
            return Ok(());
        }
        if self.retry_windows.get(id).is_some_and(|w| w.count >= 6)
            || self
                .retry_windows
                .get("global")
                .is_some_and(|w| w.count >= 64)
            || self.control_count()
                >= if record.class != 0 {
                    flare::CONTROL_SHARE
                } else {
                    64
                }
        {
            return Ok(());
        }
        let envelope = Envelope::decode(&record.response.0)
            .map_err(|_| anyhow::anyhow!("corrupt stored receipt"))?;
        let kind = if bootstrap { 4 } else { 2 };
        self.queue_routed(id, envelope, kind, now, record.route, &[])?;
        for name in [id, "global"] {
            self.retry_windows
                .entry(name.to_owned())
                .or_insert(RetryWindow {
                    start: now,
                    count: 0,
                })
                .count += 1;
        }
        if bootstrap {
            self.bootstraps.get_mut(cache_key).unwrap().last_scheduled = now;
        } else {
            self.texts.get_mut(cache_key).unwrap().last_scheduled = now;
        }
        Ok(())
    }
    async fn receive(&mut self, raw: &[u8], now: u64) -> Result<Value> {
        let envelope = Envelope::decode(raw).map_err(|e| {
            self.gt(format!(
                "receive: envelope does not decode ({e:?}): {}",
                envelope_shape(raw)
            ));
            anyhow::anyhow!("malformed envelope")
        })?;
        let header = envelope.header();
        if header.class == yap_core::envelope::CLASS_MANY {
            // A refused group message is dropped, not an error: everything is put back as it was.
            let before = self.clone();
            return Ok(match self.group_receive(&envelope, now).await {
                Ok(v) => v,
                Err(e) => {
                    *self = before;
                    self.gt(format!("group message refused: {e}"));
                    json!({"dropped": e.to_string()})
                }
            });
        }
        // A one-to-one message addressed by a rotating label (rotating address labels).
        let found = self.incoming_matches(&header, now);
        if !found.is_empty() {
            let before = self.clone();
            return Ok(match self.receive_labelled(&envelope, found, now).await {
                Ok(v) => v,
                Err(e) => {
                    let budget = self.backup.budget_kept();
                    *self = before;
                    self.backup.set_budget(budget);
                    self.gt(format!("labelled message refused: {e}"));
                    json!({"dropped": e.to_string()})
                }
            });
        }
        if header.destination != self.route {
            // Not for my contact route: maybe a group piece addressed by label.
            // The same for a piece: a refused one is dropped and everything is put back, except
            // the set-up charge, which is taken before libsignal runs and never refunded.
            let before = self.clone();
            return Ok(match self.group_piece_receive(&envelope, now).await {
                Ok(v) => v,
                Err(e) => {
                    let charges = self.groups.pieces.charges();
                    *self = before;
                    self.groups.pieces.set_charges(charges);
                    self.gt(format!("piece refused: {e}"));
                    json!({"dropped": e.to_string()})
                }
            });
        }
        self.receive_contact(&envelope, now).await
    }
    /// An envelope on this phone's contact route: only the session bootstrap (kinds 3 and 4), which
    /// travels on the pairing link or inside a group piece, is accepted here. Everything else is
    /// addressed by label (`receive_labelled`).
    async fn receive_contact(&mut self, envelope: &Envelope, now: u64) -> Result<Value> {
        let header = envelope.header();
        ensure!(
            header.destination == self.route,
            "envelope is for another device"
        );
        ensure!(
            header.expires_ms > now && header.created_ms <= now.saturating_add(300_000),
            "envelope expired or future-dated"
        );
        let (id, contact) = self
            .contacts
            .iter()
            .find(|(_, c)| {
                PublicBundle::decode(&c.local.0).is_ok_and(|b| b.hint == header.sender_hint)
            })
            .map(|(id, c)| (id.clone(), c.clone()))
            .ok_or_else(|| anyhow::anyhow!("unknown sender hint"))?;
        self.receive_from(envelope, id, contact, envelope.ciphertext(), false, now)
            .await
    }
    /// The checks and effects shared by both paths, once the contact is known. `cipher` is the
    /// libsignal message (type byte first). `labelled` is a label-addressed envelope, which may
    /// carry anything but the session bootstrap; the route path carries only the bootstrap.
    async fn receive_from(
        &mut self,
        envelope: &Envelope,
        id: String,
        contact: Contact,
        cipher: &[u8],
        labelled: bool,
        now: u64,
    ) -> Result<Value> {
        let header = envelope.header();
        ensure!(
            contact.remote_confirmation.is_some(),
            "mutual verification is not complete"
        );
        ensure!(
            !contact.phase.starts_with("Pairing expired"),
            "pairing expired; retire and pair again"
        );
        ensure!(
            contact.ready
                || contact
                    .deadline
                    .unwrap_or(contact.created.saturating_add(MAX_LIFETIME_MS))
                    > now,
            "pairing expired; retire and pair again"
        );
        let cache_key = Self::dedup_key(&id, &contact, header.id)?;
        let key = envelope.relay_key();
        if let Some(accepted) = self.texts.get(&cache_key)
            && accepted.digest.0 == key
        {
            self.cached_response(&id, &cache_key, false, now)?;
            return Ok(json!({"custody":bytes::encode(&key),"duplicate":true}));
        }
        if let Some(accepted) = self.bootstraps.get(&cache_key)
            && accepted.digest.0 == key
        {
            self.cached_response(&id, &cache_key, true, now)?;
            return Ok(json!({"custody":bytes::encode(&key),"duplicate":true}));
        }
        if self
            .controls
            .get(&cache_key)
            .is_some_and(|accepted| accepted.digest.0 == key)
        {
            return Ok(json!({"custody":bytes::encode(&key),"duplicate":true}));
        }
        let message = match cipher.first() {
            Some(2) => CiphertextMessage::SignalMessage(SignalMessage::try_from(&cipher[1..])?),
            Some(3) => {
                CiphertextMessage::PreKeySignalMessage(PreKeySignalMessage::try_from(&cipher[1..])?)
            }
            _ => bail!("unsupported ciphertext type"),
        };
        let local_address = pairing::address(&self.local_id()?);
        let plain = message_decrypt(
            &message,
            &pairing::address(&id),
            &local_address,
            &mut self.crypto.sessions,
            &mut self.crypto.identity,
            &mut self.crypto.prekeys,
            &self.crypto.signed,
            &mut self.crypto.pq,
            &mut OsRng.unwrap_err(),
        )
        .await?;
        ensure!(
            plain.len() > 4 + BINDING_BYTES
                && &plain[..4] == b"YEP1"
                && plain[4..4 + BINDING_BYTES] == header.binding(),
            "authenticated metadata mismatch"
        );
        ensure!(
            !self.texts.contains_key(&cache_key)
                && !self.bootstraps.contains_key(&cache_key)
                && !self.controls.contains_key(&cache_key),
            "authenticated message ID collision"
        );
        let kind = plain[4 + BINDING_BYTES];
        ensure!(
            labelled != matches!(kind, 3 | 4),
            "this kind of message does not belong on this path"
        );
        let payload = &plain[4 + BINDING_BYTES + 1..];
        let mut event = Value::Null;
        match kind {
            1 | 5 | 6 | 7 | 8 | 9 => {
                ensure!(
                    contact.ready || contact.setup_id.is_some(),
                    "session bootstrap is required first"
                );
                // Friends flares (4.4): the class of this envelope, its receipt route and what the
                // vault is to be told. Ordinary kinds keep class 0 and route 0.
                let mut class = 0u8;
                let mut route = 0u8;
                let mut attachment: Vec<u8> = Vec::new();
                let mut suppressed = false;
                let mut flare_manifest: Option<flare::Manifest> = None;
                // What the message shows (nothing for a piece) and what the host must store.
                let mut text = String::new();
                let mut info = None;
                let mut extras = None;
                let mut reaction = None;
                match kind {
                    7 => {
                        let e = crate::extras::decode_extras(payload)?;
                        text = e.text.clone();
                        extras = Some(e);
                    }
                    8 => {
                        reaction = Some(crate::extras::decode_reaction(payload)?);
                    }
                    1 => {
                        ensure!(payload.len() >= 4, "truncated text");
                        let length = u32::from_be_bytes(payload[..4].try_into()?) as usize;
                        ensure!(
                            length > 0 && length <= 4096 && payload.len() == 4 + length,
                            "invalid text length"
                        );
                        text = std::str::from_utf8(&payload[4..])?.to_owned();
                    }
                    5 => {
                        let m = Yam1::decode(payload)
                            .map_err(|e| anyhow::anyhow!("invalid attachment manifest: {e:?}"))?;
                        ensure!(m.equations_hold(), "invalid attachment manifest");
                        attachment = m.id.to_vec();
                        if self.flare_record_exists(&id, &bytes::hex(&m.id)) {
                            // The first manifest for this contact and ID was a flare's: this one is
                            // acknowledged and dropped (first manifest wins, 4.4).
                            suppressed = true;
                        } else {
                            text = attachment_label(&m);
                            event = json!({"type":"manifest","contact":id,"id":bytes::hex(&m.id),
                                "kind":m.kind,"plaintext":m.plaintext_size,"encrypted":m.encrypted_size,
                                "segments":m.segments,"manifest":bytes::encode(payload),
                                "message":bytes::hex(&header.id),"created":header.created_ms});
                            info = Some(attachment_info(&m));
                        }
                    }
                    9 => {
                        let parsed = flare::Manifest::parse(payload)?;
                        attachment = parsed.yam.id.to_vec();
                        class = 1;
                        route = 1;
                        flare_manifest = Some(parsed);
                    }
                    _ => {
                        let piece = Piece::decode(payload, OuterKind::Contact, false)
                            .map_err(|e| anyhow::anyhow!("invalid attachment piece: {e:?}"))?;
                        attachment = piece.id.to_vec();
                        class = self.flare_class(&id, &bytes::hex(&piece.id));
                        route = u8::from(class == 1);
                        event = json!({"type":"piece","contact":id,"id":bytes::hex(&piece.id),
                            "offset":piece.offset,"total":piece.total,"bytes":bytes::encode(&piece.bytes)});
                    }
                }
                // A manifest of a friends flare and a piece of a known flare add no history row, so
                // a full history neither refuses nor delays them (4.1). Everything else is as before.
                let history_ok =
                    kind == 9 || (kind == 6 && class == 1) || self.messages.len() < 512;
                let control_limit = if class != 0 { flare::CONTROL_SHARE } else { 64 };
                ensure!(
                    history_ok && self.texts.len() < 4096 && self.control_count() < control_limit,
                    "incoming text storage is full"
                );
                if class != 0 {
                    self.flare_budget_allows(&id, class)?;
                }
                // The decision about a flare manifest: admitted, refused, a collision or a repeat.
                // It is made before the receipt so that a refusal that is not acknowledged leaves
                // nothing behind (the caller restores the state on an error).
                if let Some(parsed) = &flare_manifest {
                    event = self.flare_decide(&id, parsed, &header, now)?;
                } else if class == 1 && kind == 6 {
                    event = self.flare_piece_event(&id, event);
                }
                let receipt = self.encrypt(&id, &contact, 2, &header.id, now).await?;
                self.texts.insert(
                    cache_key.clone(),
                    Accepted {
                        digest: Bytes(key.to_vec()),
                        response: Bytes(receipt.encode()),
                        expires: header.expires_ms,
                        last_scheduled: now,
                        route,
                        class,
                        attachment: Bytes(attachment.clone()),
                    },
                );
                self.queue_routed(&id, receipt, 2, now, route, &[])?;
                if kind == 5 && !suppressed {
                    self.flare_note_ordinary(&id, &attachment, header.expires_ms);
                } else if kind == 9 {
                    self.flare_note_manifest(&id, &attachment, header.expires_ms);
                }
                if let Some(r) = reaction {
                    event = self.take_reaction(&id, &r, header.created_ms, now);
                } else if kind != 6 && kind != 9 && !suppressed {
                    let message_id = bytes::hex(&header.id);
                    let (reply_to, reply_quote, forwarded) = match &extras {
                        Some(e) => (
                            e.reply.as_ref().map(|r| bytes::hex(&r.target)),
                            e.reply.as_ref().map(|r| r.quote.clone()),
                            e.forwarded,
                        ),
                        None => (None, None, false),
                    };
                    let mut reactions = Vec::new();
                    for p in crate::extras::take_pending(
                        &mut self.pending_reactions,
                        &id,
                        &message_id,
                        now,
                    ) {
                        crate::extras::apply_reaction(&mut reactions, &p.who, &p.emoji, p.at);
                    }
                    self.messages.push(StoredMessage {
                        id: message_id,
                        ui_id: self.next_ui,
                        contact: id.clone(),
                        mine: false,
                        body: text,
                        created: header.created_ms,
                        receipt_at: None,
                        status: "Received · verified contact".into(),
                        generation: Self::generation(&contact)?,
                        acknowledged_at: None,
                        attachment: info,
                        hops_left: Some(header.hops),
                        reply_to,
                        reply_quote,
                        forwarded,
                        reactions,
                        via: self.arriving_via.iter().cloned().collect(),
                    });
                    self.next_ui += 1;
                }
                self.ready(&id)?;
            }
            2 => {
                ensure!(payload.len() == 16, "invalid receipt");
                let original = bytes::hex(payload);
                let generation = Self::generation(&contact)?;
                let queued = self
                    .outbox
                    .get(&original)
                    .is_some_and(|p| p.contact == id && is_data(p.kind));
                let message = self.messages.iter_mut().find(|m| {
                    m.mine && m.contact == id && m.id == original && m.generation == generation
                });
                ensure!(
                    queued || message.is_some(),
                    "receipt does not match a sent message"
                );
                if let Some(message) = message
                    && message.receipt_at.is_none()
                {
                    message.receipt_at = Some(now);
                    message.status = "Delivered".into();
                }
                self.outbox.remove(&original);
                self.remember_control(cache_key.clone(), key, header.expires_ms, now);
                self.ready(&id)?;
            }
            3 => {
                ensure!(payload.is_empty(), "invalid bootstrap");
                let remote = PublicBundle::decode(&contact.remote.0)?;
                let local = PublicBundle::decode(&contact.local.0)?;
                ensure!(
                    remote.identity < local.identity
                        && !contact.ready
                        && !self
                            .bootstraps
                            .keys()
                            .any(|k| k.starts_with(&format!("{id}:"))),
                    "unexpected session bootstrap"
                );
                let ack = self.encrypt(&id, &contact, 4, &header.id, now).await?;
                self.bootstraps.insert(
                    cache_key.clone(),
                    Accepted {
                        digest: Bytes(key.to_vec()),
                        response: Bytes(ack.encode()),
                        expires: header.expires_ms,
                        last_scheduled: now,
                        route: 0,
                        class: 0,
                        attachment: Bytes::default(),
                    },
                );
                self.queue(&id, ack, 4, now)?;
                self.ready(&id)?;
            }
            4 => {
                ensure!(
                    payload.len() == 16 && contact.setup_id.is_some_and(|v| v == payload),
                    "invalid bootstrap acknowledgement"
                );
                self.outbox.remove(&bytes::hex(payload));
                self.remember_control(cache_key.clone(), key, header.expires_ms, now);
                self.ready(&id)?;
            }
            _ => bail!("unsupported authenticated message kind"),
        }
        if event.get("type").and_then(Value::as_str) == Some("reaction") {
            return Ok(
                json!({"custody":bytes::encode(&key),"duplicate":false,"attachment":Value::Null,"reaction":event}),
            );
        }
        Ok(json!({"custody":bytes::encode(&key),"duplicate":false,"attachment":event}))
    }
    fn remember_control(&mut self, key: String, digest: [u8; 48], expires: u64, now: u64) {
        while self.controls.len() >= 512 {
            if let Some(oldest) = self
                .controls
                .iter()
                .min_by_key(|(_, v)| v.at)
                .map(|(k, _)| k.clone())
            {
                self.controls.remove(&oldest);
            } else {
                break;
            }
        }
        self.controls.insert(
            key,
            Seen {
                digest: Bytes(digest.to_vec()),
                expires,
                at: now,
            },
        );
    }
    fn pending(&mut self, now: u64, force: bool) -> Result<Value> {
        let mut packets = Vec::new();
        let mut attempted: Vec<(String, String)> = Vec::new();
        let mut order: Vec<_> = self
            .outbox
            .iter()
            .map(|(id, p)| (id.clone(), is_data(p.kind), p.last_sent, p.created))
            .collect();
        // Control rows first; then rows never listed, then the ones listed longest ago. Oldest
        // first would let 32 old group envelopes (which have no receipts to clear them) keep every
        // newer message out of the list.
        order.sort_by_key(|(_, data, sent, time)| (*data, *sent, *time));
        for (id, _, _, _) in order {
            if packets.len() >= 32 {
                break;
            }
            let pending = self.outbox.get_mut(&id).unwrap();
            let seconds = (1u64 << pending.attempts.min(6)).min(60);
            if force
                || pending.last_sent == 0
                || now.saturating_sub(pending.last_sent) >= seconds * 1000
            {
                let mut packet = if pending.bytes.0.is_empty() {
                    // The vault adds the destination and bytes from the `outbox` table.
                    json!({"kind":"envelope","contact":pending.contact,"key":bytes::encode(&pending.key.0)})
                } else {
                    let envelope = Envelope::decode(&pending.bytes.0)
                        .map_err(|_| anyhow::anyhow!("corrupt outbox envelope"))?;
                    json!({"kind":"envelope","contact":pending.contact,"destination":bytes::encode(&envelope.header().destination),"key":bytes::encode(&envelope.relay_key()),"bytes":bytes::encode(&pending.bytes.0)})
                };
                if pending.route == 1 {
                    // Internet only: no effort stamp, never offered on the mesh (4.2).
                    packet["route"] = json!("internet");
                }
                if !pending.flare.0.is_empty() {
                    attempted.push((bytes::hex(&pending.flare.0), pending.contact.clone()));
                }
                packets.push(packet);
                pending.last_sent = now;
                pending.attempts = pending.attempts.saturating_add(1);
            }
        }
        for (flare, contact) in attempted {
            self.flare_attempted(&flare, &contact);
        }
        Ok(json!({"packets":packets}))
    }
    fn ack(&mut self, key: &[u8], via: Option<&str>, now: u64) -> Result<Value> {
        ensure!(key.len() == 48, "invalid custody key");
        let found = self
            .outbox
            .iter()
            .find(|(_, p)| p.key.0 == key)
            .map(|(id, p)| (id.clone(), p.kind, !p.flare.0.is_empty()));
        if let Some((id, kind, is_flare)) = found {
            if is_flare {
                // A friends flare row has no message to mark and is not a group message.
            } else if is_data(kind) {
                if let Some(m) = self
                    .messages
                    .iter_mut()
                    .find(|m| m.id == id && m.mine && m.receipt_at.is_none())
                {
                    m.status = "Relayed · awaiting recipient".into();
                    m.acknowledged_at = Some(now);
                    if let Some(v) = via
                        && !m.via.iter().any(|x| x == v)
                    {
                        m.via.push(v.to_owned());
                    }
                } else {
                    // A group message: a nearby phone or the relay has it. Groups have no receipts.
                    self.group_message_accepted(&id, now);
                }
            } else if kind != 3 {
                self.outbox.remove(&id);
            }
        }
        Ok(json!({}))
    }
    fn retire(&mut self, id: &str) -> Result<()> {
        let contact = self
            .contacts
            .remove(id)
            .ok_or_else(|| anyhow::anyhow!("contact not found"))?;
        self.attempts.remove(id);
        self.backup_scanned(id);
        self.crypto.sessions.0.remove(id);
        self.crypto.identity.retire(&pairing::address(id));
        let local = PublicBundle::decode(&contact.local.0)?;
        pairing::retire_offer_keys(&mut self.crypto, &contact.local.0)?;
        let nonce = bytes::hex(&local.nonce);
        self.offers.remove(&nonce);
        if self.current_offer.as_ref() == Some(&nonce) {
            self.current_offer = None;
        }
        self.outbox.retain(|_, p| p.contact != id);
        self.flare_contact_gone(id);
        self.bootstraps
            .retain(|k, _| !k.starts_with(&format!("{id}:")));
        self.retry_windows.remove(id);
        self.read.remove(id);
        for m in &mut self.messages {
            if m.contact == id && m.mine && m.receipt_at.is_none() {
                m.status = "Session retired · unconfirmed".into();
            }
        }
        Ok(())
    }
    /// Envelopes queued since the last call, with their bytes, for the vault to write to the
    /// `outbox` table. The bytes are taken out of the state: it keeps only the key.
    pub fn take_new_outbox(&mut self) -> Vec<NewOutbox> {
        let mut out = Vec::new();
        for (id, p) in self.outbox.iter_mut() {
            if !p.bytes.0.is_empty() {
                out.push(NewOutbox {
                    message_id: id.clone(),
                    contact: p.contact.clone(),
                    key: p.key.0.clone(),
                    created: p.created,
                    bytes: std::mem::take(&mut p.bytes.0),
                    route: p.route,
                });
            }
        }
        out
    }
    /// The relay keys of everything still in the outbox.
    pub fn outbox_keys(&self) -> std::collections::HashSet<Vec<u8>> {
        self.outbox.values().map(|p| p.key.0.clone()).collect()
    }
    pub fn view(&self) -> Result<Value> {
        let identity = self.crypto.identity.pair()?;
        let fingerprint = pairing::contact_id(&identity.identity_key().serialize());
        let offer = self
            .current_offer
            .as_ref()
            .and_then(|id| self.offers.get(id));
        let offer = offer
            .map(|offer| -> Result<Value> {
                let b = PublicBundle::decode(&offer.public.0)?;
                let qr = b.qr_v2(offer.key.0.as_slice().try_into()?)?.text();
                Ok(json!({"qr":qr,"expires":b.expires,"reserved":offer.bound.is_some() || offer.handed}))
            })
            .transpose()?;
        let contacts=self.contacts.iter().filter(|(_,c)|!c.hidden).map(|(id,c)|->Result<Value>{let remote=PublicBundle::decode(&c.remote.0)?;
            let unread=self.messages.iter().filter(|m|m.contact==*id && !m.mine && m.ui_id>*self.read.get(id).unwrap_or(&0) && m.attachment.as_ref().is_none_or(|a|!is_profile_file(&a.name))).count();
            let local=PublicBundle::decode(&c.local.0)?;Ok(json!({"id":id,"name":c.name,"ready":c.ready,"phase":c.phase,"unread":unread,
                "fingerprint":id,"route":bytes::encode(&remote.route),"hint":bytes::encode(&local.hint),"through":c.through,"reconnecting":self.backup.reconnecting(id),"needs_scan":self.backup.needs_scan(id)}))}).collect::<Result<Vec<_>>>()?;
        Ok(
            json!({"identity":fingerprint,"route":bytes::encode(&self.route),"route_bytes":self.route,"offer":offer,
            "contacts":contacts,"messages":self.messages,"queued":self.outbox.len(),"groups":self.groups_view()?,"backup":self.backup_view(),"flares":self.flare_view(),"version":1}),
        )
    }
}

/// What an undecodable envelope looks like, without its content: length, magic, class, copies,
/// hops and the declared length against the real one.
pub fn envelope_shape(raw: &[u8]) -> String {
    let at = |i: usize| raw.get(i).map_or("-".to_owned(), |b| format!("{b:02x}"));
    let declared = raw
        .get(71..75)
        .map(|b| u32::from_be_bytes(b.try_into().unwrap()).to_string())
        .unwrap_or_else(|| "-".into());
    format!(
        "len {} magic {}{}{}{} class {} copies {} hops {} declared body {} actual {}",
        raw.len(),
        at(0),
        at(1),
        at(2),
        at(3),
        at(4),
        at(5),
        at(70),
        declared,
        raw.len().saturating_sub(75)
    )
}

pub async fn transact(
    state: Option<State>,
    op: &str,
    args: &Value,
    now: u64,
) -> Result<(State, Value)> {
    // A restore builds the whole state from a backup and runs only on an empty store (spec 7).
    let mut restored = None;
    let mut state = match state {
        Some(value) => {
            ensure!(
                op != "backup_restore",
                "This phone already has a Yap identity."
            );
            value
        }
        None if op == "backup_restore" => {
            let (made, data) = State::backup_restore(args, now).await?;
            restored = Some(data);
            made
        }
        None => {
            ensure!(
                op == "init",
                "endpoint state missing; identity reset is not automatic"
            );
            State::new(now).await?
        }
    };
    state.check(now)?;
    state.ensure_not_moved(op)?;
    state.prune(now)?;
    let text = |key: &str| -> Result<&str> {
        args.get(key)
            .and_then(Value::as_str)
            .ok_or_else(|| anyhow::anyhow!("missing {key}"))
    };
    let mut data = match op {
        "init" | "view" => json!({}),
        "backup_restore" => restored
            .take()
            .ok_or_else(|| anyhow::anyhow!("restore data missing"))?,
        "backup_key_set" => state.backup_key_set(text("code")?)?,
        "backup_key_clear" => state.backup_key_clear(),
        "backup_export" => state.backup_export(args, now)?,
        "backup_verify" => state.backup_verify(args)?,
        "backup_status" => state.backup_view(),
        "backup_tick" => state.backup_tick(now).await?,
        "offer" => {
            let force = args.get("force").and_then(Value::as_bool).unwrap_or(false);
            state.make_offer(now, force).await?;
            json!({"trace":state.take_trace()})
        }
        "scan" => {
            state
                .scan(
                    text("qr")?,
                    args.get("name").and_then(Value::as_str).unwrap_or(""),
                    args.get("join_group")
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                    args.get("group_name").and_then(Value::as_str),
                    now,
                )
                .await?
        }
        "pair_tick" => state.pair_tick(args, now)?,
        "link_frame" => state.link_frame(args, now).await?,
        "link_lost" => state.link_lost(args, now)?,
        "send" => state.send(text("contact")?, text("text")?, now).await?,
        "send_extras" => {
            state
                .send_extras(
                    text("contact")?,
                    text("text")?,
                    args.get("reply_to").and_then(Value::as_str),
                    args.get("quote").and_then(Value::as_str).unwrap_or(""),
                    args.get("forwarded")
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                    now,
                )
                .await?
        }
        "react" => {
            state
                .send_reaction(text("contact")?, text("target")?, text("emoji")?, now)
                .await?
        }
        "contact_name_set" => {
            state.set_contact_name(text("contact")?, text("name")?);
            json!({})
        }
        "flare_policy" => state.flare_policy(args, now)?,
        "flare_post_check" => state.flare_post_check(args, now)?,
        "flare_job_new" => state.flare_job_new(args, now)?,
        "flare_tick" => state.flare_tick(args, now)?,
        "flare_send" => state.flare_send(args, now).await?,
        "flare_discard" => state.flare_discard(args)?,
        "flare_reconcile" => state.flare_reconcile(args)?,
        "flare_cancel" => state.flare_cancel(args)?,
        "send_attachment" => {
            let pieces = args
                .get("pieces")
                .and_then(Value::as_array)
                .ok_or_else(|| anyhow::anyhow!("missing pieces"))?
                .iter()
                .map(|v| bytes::decode(v.as_str().unwrap_or(""), 61_440 + 25))
                .collect::<Result<Vec<_>>>()?;
            let manifest = bytes::decode(text("manifest")?, 4_096 + 512)?;
            state
                .send_attachment(text("contact")?, &manifest, &pieces, now)
                .await?
        }
        "receive" => {
            let raw = bytes::decode(text("bytes")?, 65536)?;
            state.arriving_via = via_arg(args);
            let out = state.receive(&raw, now).await;
            state.arriving_via = None;
            out?
        }
        "pending" => state.pending(
            now,
            args.get("force").and_then(Value::as_bool).unwrap_or(false),
        )?,
        "ack" => {
            let key = bytes::decode(text("key")?, 48)?;
            state.ack(&key, via_arg(args).as_deref(), now)?
        }
        "retire" => {
            state.retire(text("contact")?)?;
            json!({})
        }
        "clear_history" => {
            // Friends' profile files are not chat messages: they stay, as in "clear_chat".
            state.messages.retain(|m| {
                m.attachment
                    .as_ref()
                    .is_some_and(|a| is_profile_file(&a.name))
            });
            let groups: Vec<String> = state.groups.keys.chats.keys().cloned().collect();
            for group in groups {
                state.group_clear_chat(&group);
            }
            state.flare_clear_history();
            json!({})
        }
        "delete_message" => {
            let (contact, ui_id) = (
                text("contact")?,
                args.get("ui_id")
                    .and_then(Value::as_u64)
                    .ok_or_else(|| anyhow::anyhow!("ui_id is required"))?,
            );
            let mut removed = Vec::new();
            state.messages.retain(|m| {
                let gone = m.contact == contact && m.ui_id == ui_id;
                if gone && let Some(a) = &m.attachment {
                    removed.push(a.id.clone());
                }
                !gone
            });
            json!({"removed_attachments": removed})
        }
        "clear_chat" => {
            let contact = text("contact")?;
            // A contact's profile photo is not a chat message: it stays.
            let mut removed = Vec::new();
            state.messages.retain(|m| {
                let a = m.attachment.as_ref().filter(|a| !is_profile_file(&a.name));
                let gone = m.contact == contact && (a.is_some() || m.attachment.is_none());
                if gone && let Some(a) = a {
                    removed.push(a.id.clone());
                }
                !gone
            });
            json!({"removed_attachments": removed})
        }
        "delete_group_message" => {
            let removed = state.group_delete_message(text("group")?, text("id")?);
            json!({"deleted": removed.is_some(), "removed_attachments": removed.unwrap_or_default()})
        }
        "clear_group_chat" => {
            let removed = state.group_clear_chat(text("group")?);
            json!({"removed_attachments": removed})
        }
        "mark_group_read" => {
            state.group_mark_read(text("group")?);
            json!({})
        }
        "group_event" => {
            let raw = bytes::decode(text("event")?, 16 * 1024)?;
            state.group_event(&raw, now)?
        }
        "group_join_request" => state.group_join_request(text("group")?, now)?,
        "group_invite" => state.group_invite(text("group")?)?,
        "group_join_send" => state.group_join_send(args, now).await?,
        "group_key_new" => {
            state
                .group_key_new(
                    text("group")?,
                    text("recipient")?,
                    args.get("rotate").and_then(Value::as_bool).unwrap_or(false),
                    &[],
                    now,
                )
                .await?
        }
        "group_key_install" => {
            let raw = bytes::decode(text("handover")?, 1024)?;
            state.group_key_install(text("sender")?, &raw, now).await?
        }
        "group_send" => state.group_send(text("group")?, text("text")?, now).await?,
        "group_send_extras" => {
            state
                .group_send_extras(
                    text("group")?,
                    text("text")?,
                    args.get("reply_to").and_then(Value::as_str),
                    args.get("quote").and_then(Value::as_str).unwrap_or(""),
                    args.get("forwarded")
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                    now,
                )
                .await?
        }
        "group_react" => {
            state
                .group_react(text("group")?, text("target")?, text("emoji")?, now)
                .await?
        }
        "group_send_attachment" => {
            let pieces = args
                .get("pieces")
                .and_then(Value::as_array)
                .ok_or_else(|| anyhow::anyhow!("missing pieces"))?
                .iter()
                .map(|v| bytes::decode(v.as_str().unwrap_or(""), 61_440 + 25))
                .collect::<Result<Vec<_>>>()?;
            let manifest = bytes::decode(text("manifest")?, 4_096 + 512)?;
            state
                .group_send_attachment(text("group")?, &manifest, &pieces, now)
                .await?
        }
        "group_send_event" => {
            let raw = bytes::decode(text("event")?, 16 * 1024)?;
            state.group_send_event(text("group")?, &raw, now).await?
        }
        "group_label_known" => {
            let raw = bytes::decode(text("bytes")?, 65_536)?;
            state.group_label_known(&raw, now)?
        }
        "expected_labels" => state.expected_labels(
            args.get("since").and_then(Value::as_u64).unwrap_or(0),
            args.get("until")
                .and_then(Value::as_u64)
                .unwrap_or(u64::MAX),
            now,
        )?,
        "group_catchup_open" => {
            state
                .group_catchup_open(text("group")?, text("member")?, now)
                .await?
        }
        "group_catchup_tick" => state.group_catchup_tick(now)?,
        "group_removals_handle" => state.group_removals_handle(now).await?,
        "group_leave_local" => state.group_leave_local(text("group")?)?,
        "group_welcome" => state.group_welcome(now).await?,
        "group_retry_held" => state.group_retry_held(now).await?,
        "group_uninvite" => state.group_uninvite()?,
        "group_create" => state.group_create(args, now)?,
        "group_names_mode" => {
            let hide = args.get("hide").and_then(Value::as_bool).unwrap_or(false);
            state.group_names_mode(hide)
        }
        "group_name_set" => {
            state.set_my_group_name(text("group")?, text("name")?)?;
            json!({})
        }
        "group_info_set" => {
            state
                .group_author(text("group")?, "info", args, now)
                .await?
        }
        "group_photo_put" => {
            let raw = bytes::decode(text("bytes")?, 262_144)?;
            state.group_photo_put(&raw, now)?
        }
        "group_photo_get" => state.group_photo_get(text("hash")?)?,
        "group_approve"
        | "group_set_admin"
        | "group_change_settings"
        | "group_propose_settings"
        | "group_backup_policy"
        | "group_vote_settings"
        | "group_admit"
        | "group_propose_revoke"
        | "group_vote_revoke"
        | "group_leave" => {
            let action = op.trim_start_matches("group_");
            state
                .group_author(text("group")?, action, args, now)
                .await?
        }
        "group_connect" => state.group_connect(now).await?,
        "group_tick" => {
            // Each step runs on a copy and is kept only if it succeeds: a step that cannot finish
            // (no session yet, a full outbox) is reported, and never makes the whole call fail.
            macro_rules! step {
                ($method:ident) => {{
                    let mut trial = state.clone();
                    match Box::pin(trial.$method(now)).await {
                        Ok(v) => {
                            state = trial;
                            v
                        }
                        Err(e) => {
                            state.gt(format!("tick step {} failed: {e}", stringify!($method)));
                            json!({"error": e.to_string()})
                        }
                    }
                }};
            }
            let held = step!(group_retry_held);
            let removals = step!(group_removals_handle);
            let announced = step!(group_announce);
            let welcomed = step!(group_welcome);
            // Returns before hand-overs: a changed key goes out once, not twice.
            let returns = step!(group_returns_tick);
            let distributed = step!(group_distribute);
            let connected = step!(group_connect);
            let friends = step!(friend_tick);
            let backup = step!(backup_tick);
            let retried = {
                let mut trial = state.clone();
                match trial.group_catchup_tick(now) {
                    Ok(v) => {
                        state = trial;
                        v
                    }
                    Err(e) => {
                        state.gt(format!("tick step catch-up retry failed: {e}"));
                        json!({"error": e.to_string()})
                    }
                }
            };
            let did = |v: &Value, key: &str| {
                v.get(key)
                    .and_then(Value::as_array)
                    .is_some_and(|a| !a.is_empty())
            };
            if did(&welcomed, "welcomed")
                || did(&distributed, "handed_over")
                || did(&connected, "opened")
                || announced["announced"].as_u64().unwrap_or(0) > 0
                || removals["groups"].as_array().is_some_and(|a| !a.is_empty())
            {
                state.gt(format!(
                    "tick: welcomed {}, handed over {}, opened {}, announced {}",
                    welcomed["welcomed"].as_array().map_or(0, Vec::len),
                    distributed["handed_over"].as_array().map_or(0, Vec::len),
                    connected["opened"].as_array().map_or(0, Vec::len),
                    announced["announced"]
                ));
            }
            json!({"held": held, "removals": removals, "announced": announced, "welcomed": welcomed, "distributed": distributed, "connected": connected, "returns": returns, "retried": retried, "friends": friends, "backup": backup})
        }
        "friend_request" => {
            state
                .friend_request(
                    text("group")?,
                    text("member")?,
                    args.get("name").and_then(Value::as_str).unwrap_or(""),
                    now,
                )
                .await?
        }
        "friend_accept" => {
            state
                .friend_accept(
                    text("request")?,
                    args.get("name").and_then(Value::as_str).unwrap_or(""),
                    now,
                )
                .await?
        }
        "friend_ignore" => state.friend_ignore(text("request")?)?,
        "group_waiting_add" => state.group_waiting_add(text("group")?, now)?,
        "group_waiting_remove" => state.group_waiting_remove(text("group")?)?,
        "mark_read" => {
            let id = text("contact")?;
            if !state.contacts.contains_key(id) {
                // The chat of a contact that was retired is still open for a moment: nothing to mark.
                state.gt(format!(
                    "mark_read: contact {} is not here (retired), nothing to do",
                    pair_ops::h4(id.as_bytes())
                ));
                return Ok((state, json!({})));
            }
            let latest = state
                .messages
                .iter()
                .filter(|m| m.contact == id)
                .map(|m| m.ui_id)
                .max()
                .unwrap_or(0);
            state.read.insert(id.to_owned(), latest);
            json!({})
        }
        _ => bail!("unknown endpoint operation"),
    };
    state.last_time = now;
    state.flare_finish(&mut data);
    state.check(now)?;
    ensure!(
        serde_json::to_vec(&state)?.len() <= SNAPSHOT_MAX,
        "encrypted snapshot storage is full"
    );
    // The trace gathered since the last call goes back with this one (pairing calls add their own).
    if let Value::Object(map) = &mut data
        && !map.contains_key("trace")
    {
        let lines = state.take_trace();
        if !lines.is_empty() {
            map.insert("trace".into(), json!(lines));
        }
    }
    Ok((state, data))
}

pub fn execute(input: &str, now: u64) -> String {
    #[derive(Deserialize)]
    struct Request {
        state: Option<State>,
        op: String,
        #[serde(default)]
        args: Value,
    }
    let result = (|| -> Result<Value> {
        ensure!(
            input.len() <= 12 * 1024 * 1024,
            "native request exceeds limit"
        );
        let request: Request = serde_json::from_str(input)?;
        let (state, data) =
            futures::executor::block_on(transact(request.state, &request.op, &request.args, now))?;
        Ok(json!({"ok":true,"view":state.view()?,"state":state,"data":data}))
    })();
    match result {
        Ok(value) => value.to_string(),
        Err(error) => json!({"ok":false,"error":error.to_string()}).to_string(),
    }
}

fn attachment_label(m: &Yam1) -> String {
    match m.kind {
        yap_core::attachment::KIND_PHOTO => "Photo".into(),
        yap_core::attachment::KIND_VOICE => "Voice note".into(),
        _ if !m.name.is_empty() => m.name.clone(),
        _ => "File".into(),
    }
}

fn attachment_info(m: &Yam1) -> AttachmentInfo {
    AttachmentInfo {
        id: bytes::hex(&m.id),
        kind: m.kind,
        size: m.plaintext_size,
        encrypted_size: m.encrypted_size,
        name: m.name.clone(),
        mime: m.mime.clone(),
        voice_ms: m.voice_ms,
    }
}

/// The optional `via` argument of `receive` and `ack`: only the known routes are kept.
fn via_arg(args: &Value) -> Option<String> {
    args.get("via")
        .and_then(Value::as_str)
        .filter(|v| matches!(*v, "nearby" | "internet" | "direct"))
        .map(str::to_owned)
}

#[cfg(test)]
mod offer_tests {
    use super::*;

    fn current(state: &State) -> String {
        state.current_offer.clone().unwrap()
    }

    #[test]
    fn a_found_code_is_kept_unless_the_person_asks_for_a_new_one() {
        futures::executor::block_on(async {
            let mut state = State::new(1_000_000).await.unwrap();
            let found = current(&state);
            state.offers.get_mut(&found).unwrap().handed = true;
            state.make_offer(1_000_500, false).await.unwrap();
            assert_eq!(current(&state), found);
            state.make_offer(1_001_000, true).await.unwrap();
            assert_ne!(current(&state), found);
            assert!(!state.offers.contains_key(&found));
            assert_eq!(state.crypto.prekeys.0.len(), 1);
            assert_eq!(state.crypto.pq.0.len(), 1);
            assert_eq!(state.crypto.signed.0.len(), 1);
        });
    }

    #[test]
    fn failed_group_attempts_never_block_a_new_group() {
        futures::executor::block_on(async {
            let mut state = State::new(1_000_000).await.unwrap();
            let mut last = String::new();
            for n in 0..6 {
                let made = state
                    .group_create(&json!({ "name": format!("Try {n}") }), 1_000_000 + n)
                    .unwrap();
                last = made["group"].as_str().unwrap().to_owned();
            }
            assert_eq!(state.groups.creating.len(), 1);
            assert!(state.groups.creating.contains_key(&last));
            assert_eq!(state.groups.pending_info.len(), 1);
        });
    }
}

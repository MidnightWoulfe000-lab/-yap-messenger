//! Signed governance events and their canonical encoding.

use crate::keys::{context, Identity, MemberKey};
use crate::wire::{Reader, Writer};
use crate::{Error, Result};
use libsignal_protocol::{kem, IdentityKey, PublicKey};
use rand_core::{OsRng, RngCore};
use sha2::{Digest, Sha256};

pub type Hash = [u8; 32];

pub const MAX_PARENTS: usize = 16;
/// Most rejections one admission can answer.
pub const MAX_REJECTIONS: usize = 16;
pub const MAX_REASON_BYTES: usize = 1000;
/// Group info limits (group mechanics 2a, proposed): name 1 to 64 bytes, description 0 to 500,
/// photo at most the small-attachment limit.
pub const MAX_NAME_BYTES: usize = 64;
pub const MAX_DESCRIPTION_BYTES: usize = 500;
pub const MAX_PHOTO_BYTES: u64 = 262_144;
pub const MAX_EVENT_BYTES: usize = 8192;
/// Most members a group can have (user, 26 November 2026).
pub const MAX_MEMBERS: usize = 128;
/// Most members one vote's electorate can list: the whole group.
pub const MAX_ELECTORATE: usize = MAX_MEMBERS;
pub const MIN_OBJECTION_WINDOW_MINUTES: u64 = 1;
pub const MAX_OBJECTION_WINDOW_MINUTES: u64 = 60;

const MINUTE_MS: u64 = 60_000;
const VERSION: u8 = 1;
const EVENT_CONTEXT: &str = "yap-groups/v1/event";
const HASH_CONTEXT: &str = "yap-groups/v1/event-hash";
const JOIN_CONTEXT: &str = "yap-groups/v1/join-request";

/// Length of one `YGK1` bundle record (group encryption §3.2). `groups/` treats
/// the record as opaque bytes and checks only this length; the record's own
/// signature and purpose byte are the endpoint's to check.
pub const BUNDLE_LEN: usize = 1784;

/// Whether `bundle` is a well-formed catch-up bundle (a `YGK1` record of purpose 1) made by
/// `author`: exact length and tag, purpose 1, non-zero and equal bundle, signed pre-key and
/// post-quantum pre-key IDs, the author's own identity key, and both pre-key signatures verifying
/// under that identity. The profile backup specification (10.2) makes this part of the validity of
/// a `MemberReturn`: "the bundle verifies, belongs to the author and has purpose 1". The
/// endpoint's `Ygk1` decoder applies the same layout; this copy exists because `groups/` cannot
/// depend on the endpoint, and the endpoint's tests check the two against each other.
pub fn catch_up_bundle_is_valid_for(author: &MemberKey, bundle: &[u8]) -> bool {
    const KYBER_LEN: usize = 1569;
    if bundle.len() != BUNDLE_LEN || &bundle[..4] != b"YGK1" || bundle[4] != 1 {
        return false;
    }
    let u32at = |i: usize| u32::from_be_bytes(bundle[i..i + 4].try_into().expect("4 bytes"));
    let (bundle_id, registration_id) = (u32at(5), u32at(9));
    if bundle_id == 0 || registration_id == 0 {
        return false;
    }
    let identity = &bundle[13..46];
    if identity[0] != 0x05 || identity[1..] != author.0 {
        return false;
    }
    let (spk_id, spk, spk_sig) = (u32at(46), &bundle[50..83], &bundle[83..147]);
    let (kyber_id, kyber, kyber_sig) = (u32at(147), &bundle[151..151 + KYBER_LEN], &bundle[1720..]);
    if spk_id != bundle_id || kyber_id != bundle_id {
        return false;
    }
    let Ok(identity_key) = IdentityKey::decode(identity) else {
        return false;
    };
    let Ok(spk_public) = PublicKey::deserialize(spk) else {
        return false;
    };
    if !identity_key
        .public_key()
        .verify_signature(&spk_public.serialize(), spk_sig)
    {
        return false;
    }
    let Ok(kyber_public) = kem::PublicKey::deserialize(kyber) else {
        return false;
    };
    identity_key
        .public_key()
        .verify_signature(&kyber_public.serialize(), kyber_sig)
}

/// The picture of a group: the content hash and size of an ordinary small attachment.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Photo {
    pub hash: [u8; 32],
    pub size: u64,
}

/// Random group identifier, chosen by the founder. Every signature covers it,
/// so events cannot be replayed into another group.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct GroupId(pub [u8; 16]);

impl GroupId {
    pub fn random() -> Self {
        let mut bytes = [0u8; 16];
        OsRng.fill_bytes(&mut bytes);
        Self(bytes)
    }
}

/// Settings chosen once, at group creation (§3, §5).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Settings {
    objection_window_ms: u64,
    /// "Independent approval": from 5 members, the sponsor's approval does not count.
    pub independent_approval: bool,
    /// When false, the group cannot revoke anyone by vote.
    pub group_revoking: bool,
    /// "Group scramble": when true, a member revoked by vote is asked to wipe
    /// this group from their devices. It applies to every member, with no
    /// individual opt-out; joining a group with it on is the consent (§6).
    /// It has no effect while `group_revoking` is off.
    pub group_scramble: bool,
    /// "Rejection review": on makes the group a collective, with no admins;
    /// off makes it a normal group, with admins and a SuperAdmin (§3).
    pub rejection_review: bool,
    /// "Temporary groups enabled" (group §5a, bit 4 of the flags byte).
    pub temporary_groups: bool,
}

/// The two kinds of group (§3). Set by [`Settings::rejection_review`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum GroupType {
    /// Admins and a SuperAdmin, and no objections.
    Normal,
    /// No admins; new members go through rejection review.
    Collective,
}

impl Settings {
    pub fn new(
        objection_window_minutes: u64,
        independent_approval: bool,
        group_revoking: bool,
        group_scramble: bool,
        rejection_review: bool,
    ) -> Result<Self> {
        if !(MIN_OBJECTION_WINDOW_MINUTES..=MAX_OBJECTION_WINDOW_MINUTES)
            .contains(&objection_window_minutes)
        {
            return Err(Error::Malformed("objection window must be 1 to 60 minutes"));
        }
        Ok(Self {
            objection_window_ms: objection_window_minutes * MINUTE_MS,
            independent_approval,
            group_revoking,
            group_scramble,
            rejection_review,
            temporary_groups: false,
        })
    }

    /// The same settings with the temporary-groups flag set as given.
    pub fn with_temporary_groups(mut self, enabled: bool) -> Self {
        self.temporary_groups = enabled;
        self
    }

    pub fn objection_window_ms(&self) -> u64 {
        self.objection_window_ms
    }

    pub fn group_type(&self) -> GroupType {
        if self.rejection_review {
            GroupType::Collective
        } else {
            GroupType::Normal
        }
    }

    fn encode(&self, w: &mut Writer) {
        w.u64(self.objection_window_ms / MINUTE_MS);
        w.u8(self.independent_approval as u8
            | (self.group_revoking as u8) << 1
            | (self.group_scramble as u8) << 2
            | (self.rejection_review as u8) << 3
            | (self.temporary_groups as u8) << 4);
    }

    fn decode(r: &mut Reader) -> Result<Self> {
        let minutes = r.u64()?;
        let flags = r.u8()?;
        if flags & !0b1_1111 != 0 {
            return Err(Error::Malformed("unknown settings flag"));
        }
        Ok(Self::new(
            minutes,
            flags & 1 != 0,
            flags & 2 != 0,
            flags & 4 != 0,
            flags & 8 != 0,
        )?
        .with_temporary_groups(flags & 16 != 0))
    }
}

/// The candidate's own signed consent to join, with their fresh catch-up
/// bundle and fallback inbox key (group §5a). The signature covers both.
/// The sponsor embeds it in a proposal.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct JoinRequest {
    pub group: GroupId,
    pub candidate: MemberKey,
    pub signature: [u8; 64],
    /// One `YGK1` record of purpose 1, [`BUNDLE_LEN`] bytes.
    pub catch_up_bundle: Vec<u8>,
    pub fallback_inbox_key: [u8; 32],
}

impl JoinRequest {
    pub fn sign(
        identity: &Identity,
        group: GroupId,
        catch_up_bundle: Vec<u8>,
        fallback_inbox_key: [u8; 32],
    ) -> Result<Self> {
        if catch_up_bundle.len() != BUNDLE_LEN {
            return Err(Error::Malformed("bundle has the wrong length"));
        }
        let candidate = identity.key();
        let signature = identity.sign(&Self::message(
            group,
            candidate,
            &catch_up_bundle,
            &fallback_inbox_key,
        ));
        Ok(Self {
            group,
            candidate,
            signature,
            catch_up_bundle,
            fallback_inbox_key,
        })
    }

    /// The request as it travels (inside `YGJ1` kind 1 and `YGX1`).
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut w = Writer(Vec::new());
        self.encode(&mut w);
        w.0
    }

    /// Reads a request, checking its structure and signature. Trailing bytes are refused.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self> {
        let mut r = Reader::new(bytes);
        let request = Self::decode(&mut r)?;
        r.finish()?;
        if !request.verify() {
            return Err(Error::BadSignature);
        }
        Ok(request)
    }

    pub fn verify(&self) -> bool {
        self.catch_up_bundle.len() == BUNDLE_LEN
            && self.candidate.verify(
                &Self::message(
                    self.group,
                    self.candidate,
                    &self.catch_up_bundle,
                    &self.fallback_inbox_key,
                ),
                &self.signature,
            )
    }

    fn message(
        group: GroupId,
        candidate: MemberKey,
        bundle: &[u8],
        fallback: &[u8; 32],
    ) -> Vec<u8> {
        let mut w = Writer::default();
        w.fixed(&group.0);
        w.fixed(&candidate.0);
        w.var(bundle);
        w.fixed(fallback);
        context(JOIN_CONTEXT, &w.0)
    }

    fn encode(&self, w: &mut Writer) {
        w.fixed(&self.group.0);
        w.fixed(&self.candidate.0);
        w.fixed(&self.signature);
        w.var(&self.catch_up_bundle);
        w.fixed(&self.fallback_inbox_key);
    }

    fn decode(r: &mut Reader) -> Result<Self> {
        let group = GroupId(r.array()?);
        let candidate = MemberKey(r.array()?);
        let signature = r.array()?;
        let catch_up_bundle = decode_bundle(r)?;
        Ok(Self {
            group,
            candidate,
            signature,
            catch_up_bundle,
            fallback_inbox_key: r.array()?,
        })
    }
}

fn decode_bundle(r: &mut Reader) -> Result<Vec<u8>> {
    let bytes = r.var(BUNDLE_LEN)?;
    if bytes.len() != BUNDLE_LEN {
        return Err(Error::Malformed("bundle has the wrong length"));
    }
    Ok(bytes.to_vec())
}

/// Where a founding event comes from (group §5a, `Genesis`).
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Origin {
    /// An ordinary group. It may not start as a collective (owner decision,
    /// 29 November 2026); it becomes one later by the existing switch.
    Ordinary,
    /// A temporary group offered from an original group.
    Temporary {
        original_group: GroupId,
        offer_id: [u8; 16],
        /// The offering phone's log heads of the original group (1 to 16).
        heads: Vec<Hash>,
        /// The second founder's signed `AcceptOffer`, complete.
        second_accept: Box<Event>,
    },
}

/// What an event says. Ages are the signer's reading of the proposal's age
/// counter when it signed (§3, timed like scramble expiry in §6).
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Body {
    /// Creates the group with its two founders, who skip approval (§2).
    Genesis {
        settings: Settings,
        second: JoinRequest,
        /// The author's own fresh material, under the author's signature.
        author_bundle: Vec<u8>,
        author_fallback: [u8; 32],
        origin: Origin,
    },
    /// The author sponsors a new member.
    Propose {
        request: JoinRequest,
    },
    Approve {
        proposal: Hash,
        age_ms: u64,
    },
    /// A rejection (collectives only). It must give a reason, and keeps the
    /// person out unless the other members override it (§3).
    Object {
        proposal: Hash,
        age_ms: u64,
        reason: String,
        /// Members active in the last 30 days by the author's phone, sorted.
        /// Majorities count from this list, and only its members may vote.
        /// Empty means every current member, which is never easier to pass.
        electorate: Vec<MemberKey>,
    },
    /// A vote to let the person in despite one rejection. `age_ms` is the
    /// rejection's own age counter: the override has a fresh window.
    Override {
        proposal: Hash,
        rejection: Hash,
        age_ms: u64,
    },
    /// Issued by the sponsor once the window has passed on its own copy.
    /// `rejection_ages` gives the age of every rejection the sponsor has
    /// seen, each of whose override windows must also have passed.
    Admit {
        proposal: Hash,
        age_ms: u64,
        rejection_ages: Vec<(Hash, u64)>,
    },
    /// An admin of a normal group lets someone in directly.
    AdminAdd {
        request: JoinRequest,
    },
    /// An admin of a normal group removes a member.
    AdminRemove {
        target: MemberKey,
    },
    /// An admin makes someone an admin, or the SuperAdmin takes it away.
    SetAdmin {
        target: MemberKey,
        admin: bool,
    },
    /// The SuperAdmin changes the toolkit settings.
    ChangeSettings {
        settings: Settings,
    },
    /// A collective's members vote on new settings. The author supports it.
    ProposeSettings {
        settings: Settings,
        /// Members active in the last 30 days by the author's phone, sorted.
        /// Majorities count from this list, and only its members may vote.
        /// Empty means every current member, which is never easier to pass.
        electorate: Vec<MemberKey>,
    },
    VoteSettings {
        proposal: Hash,
    },
    /// A vote for the next SuperAdmin. `vacancy` is the event that left the
    /// seat empty.
    ElectSuperAdmin {
        vacancy: Hash,
        candidate: MemberKey,
    },
    /// Starts a group vote to revoke a member. The proposer's support counts.
    ProposeRevoke {
        target: MemberKey,
        /// Members active in the last 30 days by the author's phone, sorted.
        /// Majorities count from this list, and only its members may vote.
        /// Empty means every current member, which is never easier to pass.
        electorate: Vec<MemberKey>,
    },
    VoteRevoke {
        proposal: Hash,
    },
    /// The author leaves the group. No vote: a member may remove only themselves (group
    /// mechanics section 5, owner decision, 29 to 30 November 2026).
    Leave,
    /// The monthly bundle replacement (group §5a, 18).
    ReplaceBundle {
        bundle: Vec<u8>,
        current_inbox_key: [u8; 32],
    },
    /// A person accepts an offer of a temporary group (19). It travels in
    /// `YGX1` and inside the founding event; it is not a log event.
    AcceptOffer {
        temporary_group: GroupId,
        original_group: GroupId,
        admitting_event: Hash,
        settings: Settings,
        offer_id: [u8; 16],
        catch_up_bundle: Vec<u8>,
        fallback_inbox_key: [u8; 32],
    },
    /// The group's name, description and photo, whole (22; group mechanics 2a). The newest
    /// valid one in the log's order decides what everyone sees.
    GroupInfo {
        name: String,
        description: String,
        photo: Option<Photo>,
    },
    /// A member's own display name, as that member announces it to this group (23). Only about
    /// the author; the newest in the log's order is the name shown (group mechanics 2b).
    MemberName {
        name: String,
    },
    /// A member offers the group to a late arrival (20).
    InviteNearby {
        temporary_group: GroupId,
        original_group: GroupId,
        invited: MemberKey,
        offer_id: [u8; 16],
    },
    /// A member who restored their profile on a new phone announces new address material and
    /// their device epoch (profile backup specification 10.2, event 24). It replaces the
    /// member's catch-up bundle and fallback inbox key and records the epoch. It never changes
    /// membership, roles, votes, proposals or any other governance state.
    MemberReturn {
        epoch: u64,
        /// One `YGK1` record of purpose 1, [`BUNDLE_LEN`] bytes, made by the author.
        catch_up_bundle: Vec<u8>,
        fallback_inbox_key: [u8; 32],
    },
    /// Whether members may keep this group in their profile backups (profile backup
    /// specification 10.5, event 25). Same authority, order and clash rule as `GroupInfo`.
    BackupPolicy {
        members_may_back_up: bool,
    },
}

impl Body {
    fn encode(&self, w: &mut Writer) {
        match self {
            Body::Genesis {
                settings,
                second,
                author_bundle,
                author_fallback,
                origin,
            } => {
                w.u8(1);
                settings.encode(w);
                second.encode(w);
                w.var(author_bundle);
                w.fixed(author_fallback);
                match origin {
                    Origin::Ordinary => w.u8(0),
                    Origin::Temporary {
                        original_group,
                        offer_id,
                        heads,
                        second_accept,
                    } => {
                        w.u8(1);
                        w.fixed(&original_group.0);
                        w.fixed(offer_id);
                        w.u8(heads.len() as u8);
                        for head in heads {
                            w.fixed(head);
                        }
                        w.var(&second_accept.encode());
                    }
                }
            }
            Body::Propose { request } => {
                w.u8(2);
                request.encode(w);
            }
            Body::Approve { proposal, age_ms } => {
                w.u8(3);
                w.fixed(proposal);
                w.u64(*age_ms);
            }
            Body::Object {
                proposal,
                age_ms,
                reason,
                electorate,
            } => {
                w.u8(4);
                w.fixed(proposal);
                w.u64(*age_ms);
                w.var(reason.as_bytes());
                encode_electorate(w, electorate);
            }
            Body::Admit {
                proposal,
                age_ms,
                rejection_ages,
            } => {
                w.u8(5);
                w.fixed(proposal);
                w.u64(*age_ms);
                w.u8(rejection_ages.len() as u8);
                for (rejection, age) in rejection_ages {
                    w.fixed(rejection);
                    w.u64(*age);
                }
            }
            Body::ProposeRevoke { target, electorate } => {
                w.u8(6);
                w.fixed(&target.0);
                encode_electorate(w, electorate);
            }
            Body::VoteRevoke { proposal } => {
                w.u8(7);
                w.fixed(proposal);
            }
            Body::Leave => w.u8(21),
            Body::Override {
                proposal,
                rejection,
                age_ms,
            } => {
                w.u8(10);
                w.fixed(proposal);
                w.fixed(rejection);
                w.u64(*age_ms);
            }
            Body::AdminAdd { request } => {
                w.u8(11);
                request.encode(w);
            }
            Body::AdminRemove { target } => {
                w.u8(12);
                w.fixed(&target.0);
            }
            Body::SetAdmin { target, admin } => {
                w.u8(13);
                w.fixed(&target.0);
                w.u8(*admin as u8);
            }
            Body::ChangeSettings { settings } => {
                w.u8(14);
                settings.encode(w);
            }
            Body::ProposeSettings {
                settings,
                electorate,
            } => {
                w.u8(15);
                settings.encode(w);
                encode_electorate(w, electorate);
            }
            Body::VoteSettings { proposal } => {
                w.u8(16);
                w.fixed(proposal);
            }
            Body::ElectSuperAdmin { vacancy, candidate } => {
                w.u8(17);
                w.fixed(vacancy);
                w.fixed(&candidate.0);
            }
            Body::ReplaceBundle {
                bundle,
                current_inbox_key,
            } => {
                w.u8(18);
                w.var(bundle);
                w.fixed(current_inbox_key);
            }
            Body::AcceptOffer {
                temporary_group,
                original_group,
                admitting_event,
                settings,
                offer_id,
                catch_up_bundle,
                fallback_inbox_key,
            } => {
                w.u8(19);
                w.fixed(&temporary_group.0);
                w.fixed(&original_group.0);
                w.fixed(admitting_event);
                settings.encode(w);
                w.fixed(offer_id);
                w.var(catch_up_bundle);
                w.fixed(fallback_inbox_key);
            }
            Body::MemberName { name } => {
                w.u8(23);
                w.var(name.as_bytes());
            }
            Body::GroupInfo {
                name,
                description,
                photo,
            } => {
                w.u8(22);
                w.var(name.as_bytes());
                w.var(description.as_bytes());
                match photo {
                    None => w.u8(0),
                    Some(p) => {
                        w.u8(1);
                        w.fixed(&p.hash);
                        w.u64(p.size);
                    }
                }
            }
            Body::InviteNearby {
                temporary_group,
                original_group,
                invited,
                offer_id,
            } => {
                w.u8(20);
                w.fixed(&temporary_group.0);
                w.fixed(&original_group.0);
                w.fixed(&invited.0);
                w.fixed(offer_id);
            }
            Body::MemberReturn {
                epoch,
                catch_up_bundle,
                fallback_inbox_key,
            } => {
                // The bundle is a fixed 1,784 bytes with no length prefix, which is what makes a
                // return with 16 parents exactly 2,451 bytes (specification 10.2).
                w.u8(24);
                w.u64(*epoch);
                w.fixed(catch_up_bundle);
                w.fixed(fallback_inbox_key);
            }
            Body::BackupPolicy {
                members_may_back_up,
            } => {
                w.u8(25);
                w.u8(*members_may_back_up as u8);
            }
        }
    }

    fn decode(r: &mut Reader) -> Result<Self> {
        Ok(match r.u8()? {
            1 => {
                let settings = Settings::decode(r)?;
                let second = JoinRequest::decode(r)?;
                let author_bundle = decode_bundle(r)?;
                let author_fallback = r.array()?;
                let origin = match r.u8()? {
                    0 => Origin::Ordinary,
                    1 => {
                        let original_group = GroupId(r.array()?);
                        let offer_id = r.array()?;
                        let count = r.u8()? as usize;
                        if !(1..=MAX_PARENTS).contains(&count) {
                            return Err(Error::Malformed("bad offered-heads count"));
                        }
                        let mut heads = Vec::with_capacity(count);
                        for _ in 0..count {
                            heads.push(r.array()?);
                        }
                        let second_accept = Box::new(Event::decode(r.var(MAX_EVENT_BYTES)?)?);
                        Origin::Temporary {
                            original_group,
                            offer_id,
                            heads,
                            second_accept,
                        }
                    }
                    _ => return Err(Error::Malformed("bad temporary-origin byte")),
                };
                Body::Genesis {
                    settings,
                    second,
                    author_bundle,
                    author_fallback,
                    origin,
                }
            }
            2 => Body::Propose {
                request: JoinRequest::decode(r)?,
            },
            3 => Body::Approve {
                proposal: r.array()?,
                age_ms: r.u64()?,
            },
            4 => Body::Object {
                proposal: r.array()?,
                age_ms: r.u64()?,
                reason: String::from_utf8(r.var(MAX_REASON_BYTES)?.to_vec())
                    .map_err(|_| Error::Malformed("reason is not UTF-8"))?,
                electorate: decode_electorate(r)?,
            },
            5 => {
                let proposal = r.array()?;
                let age_ms = r.u64()?;
                let count = r.u8()? as usize;
                if count > MAX_REJECTIONS {
                    return Err(Error::Malformed("too many rejections"));
                }
                let mut rejection_ages: Vec<(Hash, u64)> = Vec::with_capacity(count);
                for _ in 0..count {
                    let rejection: Hash = r.array()?;
                    if rejection_ages
                        .last()
                        .is_some_and(|(last, _)| *last >= rejection)
                    {
                        return Err(Error::Malformed("rejections not in canonical order"));
                    }
                    rejection_ages.push((rejection, r.u64()?));
                }
                Body::Admit {
                    proposal,
                    age_ms,
                    rejection_ages,
                }
            }
            6 => Body::ProposeRevoke {
                target: MemberKey(r.array()?),
                electorate: decode_electorate(r)?,
            },
            7 => Body::VoteRevoke {
                proposal: r.array()?,
            },
            21 => Body::Leave,
            10 => Body::Override {
                proposal: r.array()?,
                rejection: r.array()?,
                age_ms: r.u64()?,
            },
            11 => Body::AdminAdd {
                request: JoinRequest::decode(r)?,
            },
            12 => Body::AdminRemove {
                target: MemberKey(r.array()?),
            },
            13 => Body::SetAdmin {
                target: MemberKey(r.array()?),
                admin: match r.u8()? {
                    0 => false,
                    1 => true,
                    _ => return Err(Error::Malformed("bad admin flag")),
                },
            },
            14 => Body::ChangeSettings {
                settings: Settings::decode(r)?,
            },
            15 => Body::ProposeSettings {
                settings: Settings::decode(r)?,
                electorate: decode_electorate(r)?,
            },
            16 => Body::VoteSettings {
                proposal: r.array()?,
            },
            17 => Body::ElectSuperAdmin {
                vacancy: r.array()?,
                candidate: MemberKey(r.array()?),
            },
            18 => Body::ReplaceBundle {
                bundle: decode_bundle(r)?,
                current_inbox_key: r.array()?,
            },
            19 => Body::AcceptOffer {
                temporary_group: GroupId(r.array()?),
                original_group: GroupId(r.array()?),
                admitting_event: r.array()?,
                settings: Settings::decode(r)?,
                offer_id: r.array()?,
                catch_up_bundle: decode_bundle(r)?,
                fallback_inbox_key: r.array()?,
            },
            20 => Body::InviteNearby {
                temporary_group: GroupId(r.array()?),
                original_group: GroupId(r.array()?),
                invited: MemberKey(r.array()?),
                offer_id: r.array()?,
            },
            24 => Body::MemberReturn {
                epoch: r.u64()?,
                catch_up_bundle: r.take(BUNDLE_LEN)?.to_vec(),
                fallback_inbox_key: r.array()?,
            },
            25 => Body::BackupPolicy {
                members_may_back_up: match r.u8()? {
                    0 => false,
                    1 => true,
                    _ => return Err(Error::Malformed("bad backup policy flag")),
                },
            },
            23 => Body::MemberName {
                name: String::from_utf8(r.var(MAX_NAME_BYTES)?.to_vec())
                    .map_err(|_| Error::Malformed("name is not text"))?,
            },
            22 => Body::GroupInfo {
                name: String::from_utf8(r.var(MAX_NAME_BYTES)?.to_vec())
                    .map_err(|_| Error::Malformed("name is not text"))?,
                description: String::from_utf8(r.var(MAX_DESCRIPTION_BYTES)?.to_vec())
                    .map_err(|_| Error::Malformed("description is not text"))?,
                photo: match r.u8()? {
                    0 => None,
                    1 => Some(Photo {
                        hash: r.array()?,
                        size: r.u64()?,
                    }),
                    _ => return Err(Error::Malformed("bad photo flag")),
                },
            },
            _ => return Err(Error::Malformed("unknown event type")),
        })
    }

    /// The electorate a vote names, if this event starts one.
    pub fn electorate(&self) -> Option<&[MemberKey]> {
        match self {
            Body::Object { electorate, .. }
            | Body::ProposeRevoke { electorate, .. }
            | Body::ProposeSettings { electorate, .. } => Some(electorate),
            _ => None,
        }
    }

    fn check(&self) -> Result<()> {
        if let Some(electorate) = self.electorate() {
            if electorate.len() > MAX_ELECTORATE {
                return Err(Error::Malformed("electorate too large"));
            }
            if electorate.is_empty() {
                return Err(Error::Malformed("electorate empty"));
            }
            if electorate.windows(2).any(|w| w[0] >= w[1]) {
                return Err(Error::Malformed("electorate not in canonical order"));
            }
        }
        if let Body::Admit { rejection_ages, .. } = self {
            if rejection_ages.len() > MAX_REJECTIONS {
                return Err(Error::Malformed("too many rejections"));
            }
            if rejection_ages.windows(2).any(|w| w[0].0 >= w[1].0) {
                return Err(Error::Malformed("rejections not in canonical order"));
            }
        }
        let bundle_ok = |b: &[u8]| b.len() == BUNDLE_LEN;
        match self {
            Body::Genesis {
                author_bundle,
                second,
                origin,
                ..
            } => {
                if !bundle_ok(author_bundle) || !bundle_ok(&second.catch_up_bundle) {
                    return Err(Error::Malformed("bundle has the wrong length"));
                }
                if let Origin::Temporary { heads, .. } = origin {
                    if !(1..=MAX_PARENTS).contains(&heads.len()) {
                        return Err(Error::Malformed("bad offered-heads count"));
                    }
                }
            }
            Body::Propose { request } | Body::AdminAdd { request }
                if !bundle_ok(&request.catch_up_bundle) =>
            {
                return Err(Error::Malformed("bundle has the wrong length"));
            }
            Body::MemberName { name } => {
                if name.trim().is_empty()
                    || name.len() > MAX_NAME_BYTES
                    || name.chars().any(char::is_control)
                {
                    return Err(Error::Malformed("bad member name"));
                }
            }
            Body::GroupInfo {
                name,
                description,
                photo,
            } => {
                if name.is_empty()
                    || name.len() > MAX_NAME_BYTES
                    || name.chars().any(char::is_control)
                    || name.trim().is_empty()
                {
                    return Err(Error::Malformed("bad group name"));
                }
                if description.len() > MAX_DESCRIPTION_BYTES
                    || description.chars().any(|c| c.is_control() && c != '\n')
                {
                    return Err(Error::Malformed("bad group description"));
                }
                if photo.is_some_and(|p| p.size == 0 || p.size > MAX_PHOTO_BYTES) {
                    return Err(Error::Malformed("bad group photo size"));
                }
            }
            Body::MemberReturn {
                catch_up_bundle, ..
            } if !bundle_ok(catch_up_bundle) => {
                return Err(Error::Malformed("bundle has the wrong length"));
            }
            Body::ReplaceBundle { bundle, .. } if !bundle_ok(bundle) => {
                return Err(Error::Malformed("bundle has the wrong length"));
            }
            Body::AcceptOffer {
                catch_up_bundle, ..
            } if !bundle_ok(catch_up_bundle) => {
                return Err(Error::Malformed("bundle has the wrong length"));
            }
            _ => {}
        }
        if let Body::Object { reason, .. } = self {
            if reason.trim().is_empty() {
                return Err(Error::Malformed("an objection needs a reason"));
            }
            if reason.len() > MAX_REASON_BYTES {
                return Err(Error::Malformed("reason too long"));
            }
        }
        Ok(())
    }
}

fn encode_electorate(w: &mut Writer, electorate: &[MemberKey]) {
    w.u8(electorate.len() as u8);
    for member in electorate {
        w.fixed(&member.0);
    }
}

fn decode_electorate(r: &mut Reader) -> Result<Vec<MemberKey>> {
    let count = r.u8()? as usize;
    if count > MAX_ELECTORATE {
        return Err(Error::Malformed("electorate too large"));
    }
    let mut out: Vec<MemberKey> = Vec::with_capacity(count);
    for _ in 0..count {
        let member = MemberKey(r.array()?);
        if out.last().is_some_and(|last| *last >= member) {
            return Err(Error::Malformed("electorate not in canonical order"));
        }
        out.push(member);
    }
    Ok(out)
}

/// A signed governance event. `parents` are the latest events the author had
/// seen; they give causal order without trusting any clock (§8).
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Event {
    pub group: GroupId,
    pub author: MemberKey,
    pub parents: Vec<Hash>,
    pub body: Body,
    pub signature: [u8; 64],
}

impl Event {
    pub fn create(
        identity: &Identity,
        group: GroupId,
        mut parents: Vec<Hash>,
        body: Body,
    ) -> Result<Self> {
        parents.sort_unstable();
        parents.dedup();
        if parents.len() > MAX_PARENTS {
            return Err(Error::Malformed("too many parents"));
        }
        body.check()?;
        let mut event = Self {
            group,
            author: identity.key(),
            parents,
            body,
            signature: [0; 64],
        };
        event.signature = identity.sign(&context(EVENT_CONTEXT, &event.unsigned()));
        if event.encode().len() > MAX_EVENT_BYTES {
            return Err(Error::Malformed("event too large"));
        }
        Ok(event)
    }

    fn unsigned(&self) -> Vec<u8> {
        let mut w = Writer::default();
        w.u8(VERSION);
        w.fixed(&self.group.0);
        w.fixed(&self.author.0);
        w.u8(self.parents.len() as u8);
        for parent in &self.parents {
            w.fixed(parent);
        }
        self.body.encode(&mut w);
        w.0
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut out = self.unsigned();
        out.extend_from_slice(&self.signature);
        out
    }

    /// Decodes and checks structure, limits and the author's signature.
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        if bytes.len() > MAX_EVENT_BYTES {
            return Err(Error::Malformed("event too large"));
        }
        let mut r = Reader::new(bytes);
        if r.u8()? != VERSION {
            return Err(Error::Malformed("unknown version"));
        }
        let group = GroupId(r.array()?);
        let author = MemberKey(r.array()?);
        let count = r.u8()? as usize;
        if count > MAX_PARENTS {
            return Err(Error::Malformed("too many parents"));
        }
        let mut parents = Vec::with_capacity(count);
        for _ in 0..count {
            let parent: Hash = r.array()?;
            // Strictly ascending, so each event has exactly one encoding.
            if parents.last().is_some_and(|last: &Hash| *last >= parent) {
                return Err(Error::Malformed("parents not in canonical order"));
            }
            parents.push(parent);
        }
        let body = Body::decode(&mut r)?;
        let signature = r.array()?;
        r.finish()?;
        body.check()?;
        let event = Self {
            group,
            author,
            parents,
            body,
            signature,
        };
        if !event.verify_signature() {
            return Err(Error::BadSignature);
        }
        Ok(event)
    }

    pub fn verify_signature(&self) -> bool {
        self.author
            .verify(&context(EVENT_CONTEXT, &self.unsigned()), &self.signature)
    }

    /// Covers everything except the signature. libsignal's signatures are
    /// randomised, so the same event signed twice must still have one hash.
    pub fn hash(&self) -> Hash {
        let mut h = Sha256::new();
        h.update(context(HASH_CONTEXT, &self.unsigned()));
        h.finalize().into()
    }
}

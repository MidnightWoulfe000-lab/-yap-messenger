//! The nearby-messaging carrier of mesh v3.1 §1.3–§1.4 as the app uses it (stage 5b): OFFER, WANT,
//! ENVELOPE / GROUP_ENVELOPE and ACK frames over any number of links, on the carrier database and
//! the endpoint database's outbox. Rust owns every rule and every counter; the host only moves
//! frames, checks effort stamps and tells this module whether an envelope is for this phone.
//!
//! Frame payloads (after the type byte), all from `local-mesh-v3.1-group-envelopes.md` §1.4:
//! * `OFFER` (11): offer ID (8), entry count (1, 1..=64), per entry relay key (48), class (1), given (1).
//! * `WANT` (12): offer ID (8), status (1), 64-bit big-endian map (8).
//! * `ENVELOPE` (4) / `GROUP_ENVELOPE` (9): offer ID (8), entry index (1), given (1), stamp (8), envelope.
//! * `ACK` (5): offer ID (8), entry index (1).
//!
//! Time is passed in by the caller (milliseconds). Not an audit; real radios are not exercised here.

use std::collections::HashMap;
use std::path::Path;

use yap_core::envelope::Envelope;

use crate::carrying::{
    Arrival, Carrier, Env, Frame, Limits, Outcome, Owner, Payload, Phone, WORK_CAP,
};
use crate::offers::{
    Answer, Err, Flavour, Key, Link, LinkId, MAX_ENTRIES, OfferId, Responder, Store,
};
use crate::seen;
use yap_sqlcipher::rusqlite;

pub const OFFER: u8 = 11;
pub const WANT: u8 = 12;
pub const ENVELOPE: u8 = 4;
pub const GROUP_ENVELOPE: u8 = 9;
pub const ACK: u8 = 5;
/// An envelope created this far ahead of the clock is refused (as the old relay did).
pub const MAX_FUTURE_SKEW_MS: i64 = 300_000;
const OWN_STAMPS_CAP: usize = 2_048;

type R<T> = Result<T, Err>;

fn class_limit(class: u8) -> Option<u8> {
    match class {
        1 => Some(96),
        2 => Some(255),
        _ => None,
    }
}

#[derive(Clone)]
struct InEntry {
    key: Key,
    class: u8,
    given: u8,
}

struct MeshLink {
    own: Link,
    carried: Link,
    /// The offer this phone received on the link last (one at a time).
    incoming: Option<(OfferId, Vec<InEntry>)>,
    /// A busy WANT was received: retry every 5 s instead of backing off.
    in_line: bool,
}

/// What `on_envelope` decided.
#[derive(Debug, PartialEq, Eq)]
pub struct Received {
    /// The `ACK` payload to send (always the same bytes at the same step, whatever was done).
    pub ack: Option<Vec<u8>>,
    /// The envelope for the host's endpoint (it is for this phone).
    pub deliver: Option<Vec<u8>>,
    pub outcome: Option<Outcome>,
}

pub struct Mesh {
    carrier: Store,
    outbox: Store,
    phone: Phone,
    links: HashMap<LinkId, MeshLink>,
    responder: Responder,
    own_stamps: HashMap<Key, [u8; 8]>,
    own_stamp_order: Vec<Key>,
    pub env: Env,
}

impl Mesh {
    /// Opens both databases (creating them when new): the carrier with its own key, the endpoint
    /// database (outbox, seen table, work records) with the vault's key.
    pub fn open(
        carrier_path: &Path,
        carrier_key: &[u8; 32],
        endpoint_path: &Path,
        endpoint_key: &[u8; 32],
        limits: Limits,
    ) -> R<Mesh> {
        let carrier = Store::attach(carrier_path, carrier_key, Flavour::Carrier)?;
        let outbox = Store::attach(endpoint_path, endpoint_key, Flavour::Outbox)?;
        let rules = Carrier::create(
            yap_sqlcipher::open(carrier_path, carrier_key, yap_sqlcipher::CARRIER_SQL)?,
            limits,
        )?;
        rules.conn.execute_batch("PRAGMA busy_timeout = 5000;")?;
        let endpoint =
            yap_sqlcipher::open(endpoint_path, endpoint_key, yap_sqlcipher::ENDPOINT_SQL)?;
        endpoint.execute_batch("PRAGMA busy_timeout = 5000;")?;
        let phone = Phone::new(endpoint, rules)?;
        phone.startup_reconcile()?;
        Ok(Mesh {
            carrier,
            outbox,
            phone,
            links: HashMap::new(),
            responder: Responder::new(),
            own_stamps: HashMap::new(),
            own_stamp_order: Vec::new(),
            env: Env {
                free_bytes: u64::MAX,
                refuse_when_full: false,
            },
        })
    }

    pub fn carrier_rows(&self) -> i64 {
        self.carrier.row_count()
    }
    pub fn outbox_rows(&self) -> i64 {
        self.outbox.row_count()
    }
    pub fn in_line(&self, link: LinkId) -> bool {
        self.responder.line().contains(&link)
    }

    /// The effort stamp of one of this phone's own envelopes, made by the host.
    pub fn set_own_stamp(&mut self, key: &[u8], stamp: [u8; 8]) {
        if self.own_stamps.insert(key.to_vec(), stamp).is_none() {
            self.own_stamp_order.push(key.to_vec());
            if self.own_stamp_order.len() > OWN_STAMPS_CAP {
                let old = self.own_stamp_order.remove(0);
                self.own_stamps.remove(&old);
            }
        }
    }

    pub fn link_open(&mut self, link: LinkId) {
        self.links.insert(
            link,
            MeshLink {
                own: Link::new(),
                carried: Link::new(),
                incoming: None,
                in_line: false,
            },
        );
    }

    /// The link closed: unsent reservations are released, sent ones are spent, state clears.
    pub fn link_close(&mut self, link: LinkId, now: u64) -> R<()> {
        if let Some(l) = self.links.remove(&link) {
            l.own.close(&mut self.outbox)?;
            l.carried.close(&mut self.carrier)?;
        }
        self.responder.close(link, now);
        Ok(())
    }

    /// Expiry and timers. Call every few seconds per link, and once with `link = None` is not needed.
    pub fn tick(&mut self, link: LinkId, now: u64) -> R<()> {
        self.responder.advance(now);
        let in_line = self.links.get(&link).is_some_and(|l| l.in_line);
        self.outbox.expire(now as i64)?;
        self.carrier.expire(now as i64)?;
        self.phone.carrier.expire(now as i64)?;
        if let Some(l) = self.links.get_mut(&link) {
            l.own.tick(&mut self.outbox, now, in_line)?;
            l.carried.tick(&mut self.carrier, now, in_line)?;
        }
        Ok(())
    }

    /// The next `OFFER` payload for a link, or None (nothing to offer, an offer is outstanding, or the
    /// retry time has not come). Own envelopes come first. Reservations are written before this returns.
    pub fn next_offer(&mut self, link: LinkId, now: u64) -> R<Option<Vec<u8>>> {
        let id: OfferId = rand::random();
        let Some(l) = self.links.get_mut(&link) else {
            return Ok(None);
        };
        if l.own.offer.is_some() || l.carried.offer.is_some() {
            return Ok(None);
        }
        // At most 768 reservation rows in total: a further OFFER waits until rows are free.
        let free = crate::offers::MAX_RESERVATIONS
            - self.outbox.reservation_rows()
            - self.carrier.reservation_rows();
        if free < MAX_ENTRIES as i64 {
            return Ok(None);
        }
        let (offer, store) = match l.own.next_offer(&mut self.outbox, id, now)? {
            Some(o) => (o, &self.outbox),
            None => match l.carried.next_offer(&mut self.carrier, id, now)? {
                Some(o) => (o, &self.carrier),
                None => return Ok(None),
            },
        };
        let mut out = offer.id.to_vec();
        out.push(offer.entries.len() as u8);
        for e in &offer.entries {
            let class = store.envelope(&e.entry.key).map_or(1, |x| x.0 as u8);
            out.extend_from_slice(&e.entry.key);
            out.push(class);
            out.push(e.entry.given);
        }
        Ok(Some(out))
    }

    /// A `WANT` arrived. Returns (frame type, payload) data frames to send for the wanted entries.
    pub fn on_want(&mut self, link: LinkId, frame: &[u8], now: u64) -> R<Vec<(u8, Vec<u8>)>> {
        let want = crate::offers::decode_want(frame)?;
        let Some(l) = self.links.get_mut(&link) else {
            return Err(Err::Ignored);
        };
        l.in_line = want.busy;
        let own = l.own.offer.as_ref().is_some_and(|o| o.id == want.offer);
        let (indexes, offer, own_side) = if own {
            let before = l.own.offer.clone();
            let i = l.own.on_want(&mut self.outbox, frame, now, l.in_line)?;
            (i, before, true)
        } else {
            let before = l.carried.offer.clone();
            let i = l
                .carried
                .on_want(&mut self.carrier, frame, now, l.in_line)?;
            (i, before, false)
        };
        let Some(offer) = offer else {
            return Ok(vec![]);
        };
        let mut frames = Vec::new();
        for i in indexes {
            let e = &offer.entries[i].entry;
            let store = if own_side {
                &self.outbox
            } else {
                &self.carrier
            };
            let Some((class, _, body)) = store.envelope(&e.key) else {
                continue;
            };
            let (stamp, body) = if own_side {
                match self.own_stamps.get(&e.key) {
                    Some(s) => (*s, body),
                    None => continue, // the host has not made the stamp yet
                }
            } else {
                // A carried envelope goes on one hop further; with none left it is not sent.
                let Some(stamp) = self.carrier.stamp(&e.key) else {
                    continue;
                };
                let Ok(env) = Envelope::decode(&body) else {
                    continue;
                };
                let Some(next) = env.forwarded() else {
                    continue;
                };
                (stamp, next.encode())
            };
            let mut p = offer.id.to_vec();
            p.push(i as u8);
            p.push(e.given);
            p.extend_from_slice(&stamp);
            p.extend_from_slice(&body);
            frames.push((if class == 2 { GROUP_ENVELOPE } else { ENVELOPE }, p));
        }
        Ok(frames)
    }

    /// An `ACK` arrived for an entry of this link's offer.
    pub fn on_ack(&mut self, link: LinkId, frame: &[u8]) -> R<()> {
        let Some(l) = self.links.get_mut(&link) else {
            return Err(Err::Ignored);
        };
        if frame.len() != 9 {
            return Err(Err::Refused("ACK length"));
        }
        let id: OfferId = frame[..8].try_into().unwrap();
        if l.own.offer.as_ref().is_some_and(|o| o.id == id) {
            l.own.on_ack(&mut self.outbox, frame)
        } else {
            l.carried.on_ack(&mut self.carrier, frame)
        }
    }

    /// An `OFFER` arrived: the `WANT` payload to answer with. Answered whole or not at all.
    pub fn on_offer(&mut self, link: LinkId, frame: &[u8], now: u64) -> R<Vec<u8>> {
        if frame.len() < 9 {
            return Err(Err::Refused("OFFER length"));
        }
        let id: OfferId = frame[..8].try_into().unwrap();
        let count = frame[8] as usize;
        if count == 0 || count > MAX_ENTRIES || frame.len() != 9 + count * 50 {
            return Err(Err::Refused("OFFER entries"));
        }
        let Some(l) = self.links.get_mut(&link) else {
            return Err(Err::Ignored);
        };
        let busy = |id: OfferId| {
            crate::offers::encode_want(&crate::offers::Want {
                offer: id,
                busy: true,
                map: 0,
            })
        };
        if self.responder.offer(link, count, now) == Answer::Busy {
            l.incoming = None;
            return Ok(busy(id));
        }
        let mut entries = Vec::new();
        let mut map = 0u64;
        for i in 0..count {
            let at = 9 + i * 50;
            let key: Key = frame[at..at + 48].to_vec();
            let (class, given) = (frame[at + 48], frame[at + 49]);
            let ok = class_limit(class).is_some_and(|max| given <= max);
            let held_transferable = self.phone.carrier.kind_of(&key)? == Some(1);
            let own = self.outbox.exists(&key);
            let wanted = ok
                && !own
                && if given == 0 {
                    !seen::seen(&self.phone.endpoint, &key, now as i64)?
                } else {
                    !held_transferable
                };
            if wanted {
                map |= 1 << i;
            }
            entries.push(InEntry { key, class, given });
        }
        l.incoming = Some((id, entries));
        Ok(crate::offers::encode_want(&crate::offers::Want {
            offer: id,
            busy: false,
            map,
        }))
    }

    /// An `ENVELOPE` or `GROUP_ENVELOPE` frame arrived. The host has already checked the effort
    /// stamp (`stamp` is returned to be stored beside a carried row) and says whether the envelope
    /// is for this phone (`mine`). Anything refused returns an error and no ACK.
    pub fn on_envelope(
        &mut self,
        link: LinkId,
        frame_type: u8,
        payload: &[u8],
        mine: bool,
        now: u64,
    ) -> R<Received> {
        if payload.len() < 18 {
            return Err(Err::Refused("envelope frame length"));
        }
        let id: OfferId = payload[..8].try_into().unwrap();
        let (index, given) = (payload[8] as usize, payload[9]);
        let stamp: [u8; 8] = payload[10..18].try_into().unwrap();
        let raw = &payload[18..];
        let Some(l) = self.links.get(&link) else {
            return Err(Err::Ignored);
        };
        let Some((offer, entries)) = &l.incoming else {
            return Err(Err::Ignored);
        };
        if *offer != id || index >= entries.len() {
            return Err(Err::Ignored);
        }
        let entry = entries[index].clone();
        let class_ok = matches!(
            (frame_type, entry.class),
            (ENVELOPE, 1) | (GROUP_ENVELOPE, 2)
        );
        if !class_ok || entry.given != given {
            return Err(Err::Refused("frame disagrees with the offer"));
        }
        let env = Envelope::decode(raw).map_err(|_| Err::Refused("malformed envelope"))?;
        let h = env.header();
        if h.class != entry.class
            || given > h.copies
            || env.relay_key().as_slice() != entry.key.as_slice()
        {
            return Err(Err::Refused("envelope disagrees with the offer"));
        }
        if h.expires_ms as i64 <= now as i64
            || h.created_ms as i64 > now as i64 + MAX_FUTURE_SKEW_MS
        {
            return Err(Err::Refused("envelope out of date"));
        }
        let ack = {
            let mut a = id.to_vec();
            a.push(index as u8);
            a
        };
        // One's own envelope coming back, or an envelope already held, is acknowledged and dropped.
        let mut outcome = None;
        if !self.outbox.exists(&entry.key) {
            if given == 0 {
                seen::record(&self.phone.endpoint, &entry.key, now as i64)?;
            }
            if !mine && h.hops == 0 {
                return Ok(Received {
                    ack: Some(ack),
                    deliver: None,
                    outcome: None,
                });
            }
            let arrival = match (given, entry.class) {
                (0, 1) => Arrival::Class1Last,
                (0, _) => Arrival::GroupLast,
                _ => Arrival::Split,
            };
            if !mine || given > 0 {
                self.phone.carrier.set_payload(Payload {
                    body: raw.to_vec(),
                    starting: h.copies as i64,
                    copies: if given == 0 { 1 } else { given as i64 },
                    last_copy: given == 0,
                    stamp: Some(stamp),
                });
                outcome = Some(self.phone.receive(
                    if frame_type == ENVELOPE {
                        Frame::Envelope4
                    } else {
                        Frame::Envelope9
                    },
                    arrival,
                    &entry.key,
                    raw.len() as i64,
                    None::<&Owner>,
                    &self.env,
                    now as i64,
                )?);
            }
        }
        Ok(Received {
            ack: Some(ack),
            deliver: mine.then(|| raw.to_vec()),
            outcome,
        })
    }

    /// Work records waiting in the endpoint store (own rows; capped at 2,000).
    pub fn work_records(&self) -> R<i64> {
        Ok(self.phone.work_count()?.min(WORK_CAP))
    }

    pub fn conn_for_tests(&self) -> &rusqlite::Connection {
        &self.phone.endpoint
    }
}

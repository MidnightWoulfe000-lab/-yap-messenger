//! Rotating address labels for one-to-one messages (docs/proposals/rotating-address-labels.md,
//! "As built"). Each contact's pair secret is stepped forward weekly (`step_pair_secrets`, run
//! by `prune` in every transaction). An envelope to a contact carries the hour's label as its
//! destination and a random hint, and its libsignal message is wrapped in the outer layer under
//! the label key of the week it was created in. The receiver works out the expected label of
//! each contact for the envelope's own creation hour, so no table is kept.
use super::*;
use crate::labels;
use yap_core::{envelope::CLASS_ONE, outer};

/// The most contacts whose label may match one envelope; more is treated as no match.
const MAX_MATCHES: usize = 4;
/// An envelope may be created up to this many hours before the receiver's current hour.
const HOURS_BEHIND: u64 = 25;
const FUTURE_MS: u64 = 300_000;

fn key33(bytes: &[u8]) -> Result<[u8; 33]> {
    bytes
        .try_into()
        .map_err(|_| anyhow::anyhow!("identity key is not 33 bytes"))
}

fn without_type_byte(key: &[u8; 33]) -> [u8; 32] {
    key[1..].try_into().expect("33 - 1 bytes")
}

impl Contact {
    /// This phone's identity key and the contact's, as 33-byte canonical encodings.
    pub(super) fn identities(&self) -> Result<([u8; 33], [u8; 33])> {
        let mine = PublicBundle::decode(&self.local.0)?.identity;
        let theirs = PublicBundle::decode(&self.remote.0)?.identity;
        Ok((key33(&mine)?, key33(&theirs)?))
    }

    /// The pair secret for a week, also in the transaction that created the contact (before
    /// `prune` has moved `pair_secret` into `secrets`).
    fn secret_at(&self, week: u64) -> Option<[u8; 32]> {
        if self.secrets.is_empty() {
            let seed: [u8; 32] = self.pair_secret.0.as_slice().try_into().ok()?;
            let one = BTreeMap::from([(self.week, Bytes(seed.to_vec()))]);
            return labels::secret_for(&one, week);
        }
        labels::secret_for(&self.secrets, week)
    }

    /// The label for a message this phone creates at `now`, and the week's label key.
    pub(super) fn outgoing_label(&self, now: u64) -> Result<(Token, [u8; 32])> {
        let secret = self
            .secret_at(labels::week_of(now))
            .ok_or_else(|| anyhow::anyhow!("This friend needs pairing again"))?;
        let (mine, theirs) = self.identities()?;
        let key = labels::label_key(&secret);
        let tag = labels::tag(&key, labels::direction(&mine, &theirs), outer::hour_of(now));
        Ok((tag, key))
    }

    /// The outer layer around a libsignal message this phone sends, bound to the header.
    pub(super) fn wrap(
        &self,
        label_key: &[u8; 32],
        header: &Header,
        cipher: &[u8],
    ) -> Result<Vec<u8>> {
        let (mine, theirs) = self.identities()?;
        let key = outer_key(label_key, &mine, &theirs, header.created_ms);
        let mut nonce = [0u8; outer::NONCE_BYTES];
        OsRng.try_fill_bytes(&mut nonce)?;
        Ok(outer::seal(
            &key,
            &nonce,
            &header.binding(),
            outer::CT_MESSAGE,
            cipher,
        ))
    }
}

pub(super) fn outer_key(
    label_key: &[u8; 32],
    sender: &[u8; 33],
    recipient: &[u8; 33],
    created_ms: u64,
) -> [u8; 32] {
    outer::derive_key(
        label_key,
        &outer::info(
            outer::KIND_CONTACT,
            &[0; 16],
            &without_type_byte(sender),
            &without_type_byte(recipient),
            outer::hour_of(created_ms),
        ),
    )
}

impl State {
    /// Seeds, steps forward and trims every contact's weekly secrets (see `labels::advance`).
    pub(super) fn step_pair_secrets(&mut self, now: u64) {
        let mut failed = 0;
        for contact in self.contacts.values_mut() {
            if contact.secrets.is_empty() {
                let Ok(seed) = <[u8; 32]>::try_from(contact.pair_secret.0.as_slice()) else {
                    continue;
                };
                contact.secrets.insert(contact.week, Bytes(seed.to_vec()));
                contact.pair_secret = Bytes::default();
            }
            if labels::advance(&mut contact.secrets, now).is_err() {
                failed += 1;
            }
        }
        failed += self.backup.step_restored_secrets(now);
        if failed > 0 {
            self.gt(format!(
                "clock error: {failed} contact(s) are more than {} weeks behind the clock",
                labels::MAX_STEPS
            ));
        }
    }

    /// The contacts whose incoming label for this envelope's creation hour is its destination.
    /// Empty when the envelope is outside the window or expired, or when more than four match.
    /// Read-only.
    pub(super) fn incoming_matches(&self, header: &Header, now: u64) -> Vec<(String, [u8; 32])> {
        let hour = outer::hour_of(header.created_ms);
        let this_hour = outer::hour_of(now);
        if header.class != CLASS_ONE
            || hour.saturating_add(HOURS_BEHIND) < this_hour
            || hour > this_hour.saturating_add(1)
            || header.created_ms > now.saturating_add(FUTURE_MS)
            || header.expires_ms <= now
        {
            return Vec::new();
        }
        let week = labels::week_of(header.created_ms);
        let mut found = Vec::new();
        for (id, contact) in &self.contacts {
            if contact.hidden {
                continue;
            }
            let (Some(secret), Ok((mine, theirs))) =
                (contact.secret_at(week), contact.identities())
            else {
                continue;
            };
            let key = labels::label_key(&secret);
            let tag = labels::tag(&key, labels::direction(&theirs, &mine), hour);
            if tag == header.destination {
                found.push((id.clone(), key));
            }
        }
        found.extend(
            self.backup
                .restored_matches(&self.crypto, header, week, hour),
        );
        if found.len() > MAX_MATCHES {
            return Vec::new();
        }
        found
    }

    /// The labels this phone should collect from the internet relays: each visible contact's
    /// incoming label and each held group key's label, for every hour from `since` to `until`
    /// (milliseconds), clamped to the window `receive` accepts (25 hours back, 1 hour ahead).
    /// Read-only. Pieces and the pairing route are not included.
    pub fn expected_labels(&self, since: u64, until: u64, now: u64) -> Result<Value> {
        let this_hour = outer::hour_of(now);
        let first = outer::hour_of(since).max(this_hour.saturating_sub(HOURS_BEHIND));
        let last = outer::hour_of(until).min(this_hour.saturating_add(1));
        let mut out: Vec<(String, u64)> = Vec::new();
        if first <= last {
            for contact in self.contacts.values() {
                if contact.hidden {
                    continue;
                }
                let Ok((mine, theirs)) = contact.identities() else {
                    continue;
                };
                for hour in first..=last {
                    let week = labels::week_of(hour.saturating_mul(outer::HOUR_MS));
                    let Some(secret) = contact.secret_at(week) else {
                        continue;
                    };
                    let key = labels::label_key(&secret);
                    let tag = labels::tag(&key, labels::direction(&theirs, &mine), hour);
                    out.push((crate::bytes::hex(&tag), hour));
                }
            }
            out.extend(self.backup.restored_labels(&self.crypto, first, last));
            for (slot, keys) in &self.groups.keys.peers {
                let Some((group, _)) = slot.split_once(':') else {
                    continue;
                };
                let Ok(gid) = crate::bytes::decode(group, 16)
                    .and_then(|b| <[u8; 16]>::try_from(b).map_err(|_| anyhow::anyhow!("group id")))
                else {
                    continue;
                };
                for key in keys {
                    let Ok(lk) = <[u8; 32]>::try_from(key.label_key.0.as_slice()) else {
                        continue;
                    };
                    for hour in first..=last {
                        let label = super::group_keys::group_label(&lk, &gid, hour);
                        out.push((crate::bytes::hex(&label), hour));
                    }
                }
            }
        }
        out.sort();
        out.dedup();
        Ok(json!({"labels": out.into_iter()
            .map(|(label, hour)| json!({"label": label, "hour": hour}))
            .collect::<Vec<_>>()}))
    }

    /// Opens the outer layer with each matching contact's key in turn; the first that opens as
    /// a libsignal message goes on into the shared contact logic.
    pub(super) async fn receive_labelled(
        &mut self,
        envelope: &Envelope,
        found: Vec<(String, [u8; 32])>,
        now: u64,
    ) -> Result<Value> {
        let header = envelope.header();
        for (id, label_key) in found {
            if !self.contacts.contains_key(&id) && self.backup.is_restored(&id) {
                // A friend restored from a backup: only new phone notices (content type 0x04)
                // can arrive, since there is no session yet.
                if let Some(body) =
                    self.backup
                        .open_restored(&self.crypto, &id, &label_key, envelope)
                {
                    return self.receive_new_phone(envelope, &id, &body, now);
                }
                continue;
            }
            let Some(contact) = self.contacts.get(&id).cloned() else {
                continue;
            };
            let (mine, theirs) = contact.identities()?;
            let key = outer_key(&label_key, &theirs, &mine, header.created_ms);
            match outer::open(
                &key,
                &header.binding(),
                outer::KIND_CONTACT,
                false,
                envelope.ciphertext(),
            ) {
                Ok((outer::CT_MESSAGE, cipher)) => {
                    return self
                        .receive_after_outer(envelope, id, contact, &cipher, now)
                        .await;
                }
                // Authenticated under this contact's key, but a content type `yap_core` does not
                // know: the new phone notice messages (spec 9.1).
                Err(outer::OpenError::ContentType(crate::backup::notice::CT_NEW_PHONE)) => {
                    if let Some(body) = crate::backup::notice::open_outer(
                        &key,
                        &header.binding(),
                        envelope.ciphertext(),
                    ) {
                        return self.receive_new_phone(envelope, &id, &body, now);
                    }
                }
                _ => {}
            }
        }
        bail!("no matching contact could open the outer layer")
    }
}

//! Group name, description and photo (group mechanics 2a).
//!
//! The info is a signed `GroupInfo` event in the group's log, so it travels like every other
//! governance event (a `YGM1` kind 3 group message under the sender key, members only) and a
//! newcomer gets it by replaying the log. The `groups` crate decides who may set it and which
//! change wins; nothing here repeats those rules.
//!
//! The picture itself is not in the event, only its hash and size. This phone keeps the bytes of
//! the pictures it chose or received (`group_photo_put`). The vault sends the picture to the group
//! as a hidden attachment (`GROUP_PHOTO_NAME`) and adopts one that matches the signed hash; until
//! then a member shows a plain placeholder (`have: false`).
use super::*;
use sha2::{Digest, Sha256};
use yap_groups::{Body, Photo};

/// Largest picture, the existing small-attachment limit.
pub const PHOTO_MAX: usize = 262_144;
/// Pictures kept on this phone in all.
const PHOTOS_MAX: usize = 8;
/// A picture no group's info refers to is kept this long (so it can be set), then dropped.
const UNUSED_MS: u64 = 3_600_000;

#[derive(Clone, Serialize, Deserialize)]
pub struct StoredPhoto {
    bytes: Bytes,
    put: u64,
}

fn hash32(text: &str) -> Result<[u8; 32]> {
    bytes::decode(text, 32)?
        .try_into()
        .map_err(|_| anyhow::anyhow!("a photo hash is 32 bytes"))
}

impl State {
    /// Reads the info fields of a request: a required `name`, an optional `description`, and an
    /// optional photo (`photo_hash` and `photo_size`). The limits are the `groups` crate's; they
    /// are checked by building the body into an event.
    pub(in crate::engine) fn info_body(&self, args: &Value) -> Result<Body> {
        let text = |k: &str| {
            args.get(k)
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_owned()
        };
        let photo = match args.get("photo_hash").and_then(Value::as_str) {
            Some(h) if !h.is_empty() => Some(Photo {
                hash: hash32(h)?,
                size: args
                    .get("photo_size")
                    .and_then(Value::as_u64)
                    .ok_or_else(|| anyhow::anyhow!("a photo needs its size"))?,
            }),
            _ => None,
        };
        let body = Body::GroupInfo {
            name: text("name"),
            description: text("description"),
            photo,
        };
        let probe = yap_groups::Identity::generate();
        yap_groups::Event::create(
            &probe,
            yap_groups::GroupId([0; 16]),
            vec![[0; 32]],
            body.clone(),
        )
        .map_err(|e| anyhow::anyhow!("{e:?}"))?;
        Ok(body)
    }

    /// Keeps a picture this person chose and returns its hash and size for the info.
    pub(in crate::engine) fn group_photo_put(&mut self, raw: &[u8], now: u64) -> Result<Value> {
        ensure!(
            !raw.is_empty() && raw.len() <= PHOTO_MAX,
            "a group photo is 1 to {PHOTO_MAX} bytes"
        );
        let hash: [u8; 32] = Sha256::digest(raw).into();
        let key = bytes::hex(&hash);
        if !self.groups.photos.contains_key(&key) {
            ensure!(
                self.groups.photos.len() < PHOTOS_MAX,
                "too many group photos on this phone"
            );
            self.groups.photos.insert(
                key,
                StoredPhoto {
                    bytes: Bytes(raw.to_vec()),
                    put: now,
                },
            );
        }
        Ok(json!({"hash": bytes::encode(&hash), "size": raw.len()}))
    }

    /// The bytes of a picture this phone holds, if it does.
    pub fn group_photo_bytes(&self, hash: &[u8; 32]) -> Option<Vec<u8>> {
        self.groups
            .photos
            .get(&bytes::hex(hash))
            .map(|p| p.bytes.0.clone())
    }

    /// The same, as the host's request answers it.
    pub(in crate::engine) fn group_photo_get(&self, hash: &str) -> Result<Value> {
        let key = bytes::hex(&hash32(hash)?);
        Ok(match self.groups.photos.get(&key) {
            Some(p) => json!({"bytes": bytes::encode(&p.bytes.0)}),
            None => json!({"bytes": null}),
        })
    }

    /// Drops pictures no group's current info refers to, an hour after they were put.
    pub(in crate::engine) fn prune_group_photos(&mut self, now: u64) {
        let used: std::collections::HashSet<String> = self
            .groups
            .groups
            .keys()
            .filter_map(|id| self.groups.log(id).ok()?.state().ok())
            .filter_map(|s| s.info?.photo.map(|p| bytes::hex(&p.hash)))
            .collect();
        self.groups
            .photos
            .retain(|k, p| used.contains(k) || now < p.put.saturating_add(UNUSED_MS));
    }
}

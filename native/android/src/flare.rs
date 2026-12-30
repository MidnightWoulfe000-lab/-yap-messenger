//! The host's door into the Flare engine (`flare/`): flare engine specification 5.2.
//!
//! **The engine is a proposal that has had no cryptographic review**; Flare is shown in debug
//! builds only. One thread in the Kotlin host, the flare thread, makes every call here.
//!
//! Inputs cross as a small JSON object plus, where there are bytes (a frame's payload or a post's
//! media), one byte array. Actions come back in one byte array, a run of records:
//! `u32 json length, json, u32 blob length, blob`, big-endian.

use anyhow::{anyhow, ensure, Result};
use serde_json::{json, Value};
use std::{collections::BTreeMap, sync::Mutex};
use yap_flare::{
    hidden::{HiddenList, SavedHidden},
    host::{Flags, InspectResult, Mime, PostRequest, Transport},
    names,
    rand::{self, TryRngCore},
    Action, Clock, Config, Engine, HideTarget, Input, InspectFacts, Settings, Track,
};

type SystemRng = rand::rand_core::UnwrapErr<rand::rngs::OsRng>;

struct Phone {
    engine: Engine<SystemRng>,
    out: Vec<u8>,
}

static PHONES: Mutex<(u64, BTreeMap<u64, Phone>)> = Mutex::new((0, BTreeMap::new()));

fn phones() -> std::sync::MutexGuard<'static, (u64, BTreeMap<u64, Phone>)> {
    PHONES.lock().unwrap_or_else(|poisoned| {
        // A panic mid-step may have left an engine half-updated: drop them all. Nothing of an
        // engine is durable, so the host simply has no Flare until it opens another.
        let mut guard = poisoned.into_inner();
        guard.1.clear();
        PHONES.clear_poison();
        guard
    })
}

pub fn open(store_cap: i64, boot_count: i32) -> Result<u64> {
    ensure!(store_cap > 0, "invalid store cap");
    let mut slot = phones();
    ensure!(slot.1.len() < 16, "too many Flare engines");
    let engine = Engine::new(
        Config {
            store_cap_bytes: usize::try_from(store_cap)?,
            boot_count: boot_count as u32,
        },
        rand::rngs::OsRng.unwrap_err(),
    );
    slot.0 += 1;
    let handle = slot.0;
    slot.1.insert(
        handle,
        Phone {
            engine,
            out: Vec::new(),
        },
    );
    Ok(handle)
}

pub fn close(handle: u64) {
    phones().1.remove(&handle);
}

pub fn input(handle: u64, input: &str, blob: Vec<u8>, mono_ms: u64, wall_ms: u64) -> Result<()> {
    let parsed = parse_input(&serde_json::from_str(input)?, blob)?;
    let mut slot = phones();
    let phone = slot
        .1
        .get_mut(&handle)
        .ok_or_else(|| anyhow!("no such Flare engine"))?;
    let actions = phone.engine.step(Clock { mono_ms, wall_ms }, parsed);
    for action in actions {
        if let Some((json, blob)) = encode(&phone.engine, action) {
            let text = json.to_string();
            phone
                .out
                .extend_from_slice(&(text.len() as u32).to_be_bytes());
            phone.out.extend_from_slice(text.as_bytes());
            phone
                .out
                .extend_from_slice(&(blob.len() as u32).to_be_bytes());
            phone.out.extend_from_slice(&blob);
        }
    }
    Ok(())
}

/// The actions waiting since the last poll (empty when there are none).
pub fn poll(handle: u64) -> Vec<u8> {
    phones()
        .1
        .get_mut(&handle)
        .map(|p| std::mem::take(&mut p.out))
        .unwrap_or_default()
}

/// A copy of a held flare's media for the host to own.
pub fn media(handle: u64, flare: &str) -> Result<Option<Vec<u8>>> {
    let id = array(flare)?;
    Ok(phones().1.get(&handle).and_then(|p| p.engine.media(&id)))
}

pub fn release(handle: u64, flare: &str, mono_ms: u64, wall_ms: u64) -> Result<()> {
    self::input(
        handle,
        &json!({"type":"release","flare":flare}).to_string(),
        Vec::new(),
        mono_ms,
        wall_ms,
    )
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn array<const N: usize>(text: &str) -> Result<[u8; N]> {
    ensure!(
        text.len() == 2 * N && text.bytes().all(|b| b.is_ascii_hexdigit()),
        "invalid identifier"
    );
    let mut out = [0u8; N];
    for (index, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[2 * index..2 * index + 2], 16)?;
    }
    Ok(out)
}

fn text<'a>(v: &'a Value, name: &str) -> Result<&'a str> {
    v[name].as_str().ok_or_else(|| anyhow!("{name} missing"))
}

fn number(v: &Value, name: &str) -> Result<u64> {
    v[name].as_u64().ok_or_else(|| anyhow!("{name} missing"))
}

fn flag(v: &Value, name: &str) -> Result<bool> {
    v[name].as_bool().ok_or_else(|| anyhow!("{name} missing"))
}

fn small<T: TryFrom<u64>>(v: &Value, name: &str) -> Result<T> {
    T::try_from(number(v, name)?).map_err(|_| anyhow!("{name} out of range"))
}

fn parse_input(v: &Value, blob: Vec<u8>) -> Result<Input> {
    Ok(match text(v, "type")? {
        "settings" => Input::Settings {
            settings: Settings {
                flare_on: flag(v, "flare_on")?,
                enhanced: flag(v, "enhanced")?,
                nearby_on: flag(v, "nearby_on")?,
                internet_on: flag(v, "internet_on")?,
            },
            flags: Flags(small(v, "flags")?),
        },
        "link_up" => Input::LinkUp {
            link: number(v, "link")?,
            transport: match text(v, "transport")? {
                "wifi" => Transport::Wifi,
                "aware" => Transport::WifiAware,
                "direct" => Transport::WifiDirect,
                _ => Transport::Bluetooth,
            },
        },
        "link_down" => Input::LinkDown {
            link: number(v, "link")?,
        },
        "frame" => Input::Frame {
            link: number(v, "link")?,
            frame_type: small(v, "frame_type")?,
            bytes: blob,
        },
        "overload" => Input::Overload {
            link: number(v, "link")?,
        },
        "written" => Input::Written {
            link: number(v, "link")?,
            frame: number(v, "frame")?,
            millis: number(v, "millis")?,
            ok: flag(v, "ok")?,
        },
        "dropped" => Input::Dropped {
            link: number(v, "link")?,
            frame: number(v, "frame")?,
        },
        "tick" => Input::Tick,
        "post" => Input::Post(PostRequest {
            post_ref: number(v, "post_ref")?,
            clip: flag(v, "clip")?,
            jpeg: flag(v, "jpeg")?,
            media: blob,
            width: small(v, "width")?,
            height: small(v, "height")?,
            duration_ms: small(v, "duration_ms")?,
            captured_at_s: small(v, "captured_at_s")?,
        }),
        "inspected" => Input::Inspected {
            session: number(v, "session")?,
            op: number(v, "op")?,
            flare: array(text(v, "flare")?)?,
            result: match text(v, "result")? {
                "facts" => InspectResult::Facts(facts(&v["facts"])?),
                "paused" => InspectResult::Paused,
                _ => InspectResult::Failed,
            },
        },
        "inspector_paused" => Input::InspectorPaused(flag(v, "paused")?),
        "hide" => Input::Hide(match v["poster"].as_str() {
            Some(key) => HideTarget::Poster(array(key)?),
            None => HideTarget::Flare(array(text(v, "flare")?)?),
        }),
        "hidden_load" => Input::HiddenLoad(hidden_from(&v["list"])?),
        "reject" => Input::Reject {
            session: number(v, "session")?,
            flare: array(text(v, "flare")?)?,
        },
        "release" => Input::Release {
            flare: array(text(v, "flare")?)?,
        },
        other => anyhow::bail!("unknown Flare input {other}"),
    })
}

fn facts(v: &Value) -> Result<InspectFacts> {
    Ok(InspectFacts {
        mime: v["mime"].as_str().map(|m| match m {
            "image/webp" => Mime::Webp,
            "image/jpeg" => Mime::Jpeg,
            _ => Mime::Other,
        }),
        width: small(v, "width")?,
        height: small(v, "height")?,
        duration_ms: small(v, "duration_ms")?,
        tracks: v["tracks"]
            .as_array()
            .ok_or_else(|| anyhow!("tracks missing"))?
            .iter()
            .map(|t| match t.as_str() {
                Some("video/avc") => Track::Avc,
                Some("video/hevc") => Track::Hevc,
                Some("audio/mp4a-latm") => Track::Aac,
                _ => Track::Other,
            })
            .collect(),
        location: flag(v, "location")?,
    })
}

fn hidden_from(v: &Value) -> Result<HiddenList> {
    let entries = v["entries"]
        .as_array()
        .ok_or_else(|| anyhow!("entries missing"))?;
    Ok(HiddenList {
        boot_count: small(v, "boot_count")?,
        saved_mono_ms: number(v, "saved_mono_ms")?,
        entries: entries
            .iter()
            .take(256)
            .map(|e| {
                Ok(SavedHidden {
                    key: array(text(e, "key")?)?,
                    remaining_mono_ms: number(e, "remaining_mono_ms")?,
                    end_wall_ms: number(e, "end_wall_ms")?,
                })
            })
            .collect::<Result<_>>()?,
    })
}

fn hidden_to(list: &HiddenList) -> Value {
    json!({
        "boot_count": list.boot_count,
        "saved_mono_ms": list.saved_mono_ms,
        "entries": list.entries.iter().map(|e| json!({
            "key": hex(&e.key),
            "remaining_mono_ms": e.remaining_mono_ms,
            "end_wall_ms": e.end_wall_ms,
        })).collect::<Vec<_>>(),
    })
}

/// One action as the host reads it. Friends effects are not passed on: the friends mode is run by
/// the endpoint, told by the host's own switch handling.
fn encode(engine: &Engine<SystemRng>, action: Action) -> Option<(Value, Vec<u8>)> {
    let none = Vec::new;
    Some(match action {
        Action::Send {
            link,
            frame_id,
            tag,
            frame,
        } => {
            let mut v = json!({"type":"send","link":link,"frame":frame_id});
            if let Some((offer, entry)) = tag {
                v["offer"] = json!(hex(&offer));
                v["entry"] = json!(entry);
            }
            (v, frame)
        }
        Action::CancelEntry { link, offer, entry } => (
            json!({"type":"cancel_entry","link":link,"offer":hex(&offer),"entry":entry}),
            none(),
        ),
        Action::Cancel { link } => (json!({"type":"cancel","link":link}), none()),
        Action::Close { link, reason } => (
            json!({"type":"close","link":link,"reason":format!("{reason:?}")}),
            none(),
        ),
        Action::Inspect {
            session,
            op,
            flare,
            media,
        } => (
            json!({"type":"inspect","session":session,"op":op,"flare":hex(&flare)}),
            media,
        ),
        Action::Deliver { flare, own } => {
            let held = engine.held(&flare)?;
            (
                json!({
                    "type":"deliver",
                    "flare":hex(&flare),
                    "own":own,
                    "clip":held.header.duration_ms > 0,
                    "poster":hex(&held.header.public_key),
                    "name":names::name_from_key(&held.header.public_key),
                }),
                none(),
            )
        }
        Action::Delete { flare } => (json!({"type":"delete","flare":hex(&flare)}), none()),
        Action::Notice(notice) => (
            json!({"type":"notice","notice":format!("{notice:?}")}),
            none(),
        ),
        Action::Session(session) => (json!({"type":"session","session":session}), none()),
        Action::HiddenSave(list) => (
            json!({"type":"hidden_save","list":hidden_to(&list)}),
            none(),
        ),
        Action::Friends(_) => return None,
        Action::Posted { post_ref, flare } => (
            json!({"type":"posted","post_ref":post_ref,"flare":hex(&flare)}),
            none(),
        ),
        Action::PostRefused { post_ref, reason } => (
            json!({"type":"post_refused","post_ref":post_ref,"reason":format!("{reason:?}")}),
            none(),
        ),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn records(mut bytes: &[u8]) -> Vec<(Value, Vec<u8>)> {
        fn take<'a>(b: &mut &'a [u8]) -> &'a [u8] {
            let n = u32::from_be_bytes(b[..4].try_into().unwrap()) as usize;
            let (part, rest) = b[4..].split_at(n);
            *b = rest;
            part
        }
        let mut out = Vec::new();
        while !bytes.is_empty() {
            let json = serde_json::from_slice(take(&mut bytes)).unwrap();
            out.push((json, take(&mut bytes).to_vec()));
        }
        out
    }

    fn step(h: u64, v: Value, blob: Vec<u8>) -> Vec<(Value, Vec<u8>)> {
        input(h, &v.to_string(), blob, 1_000, 1_800_000_000_000).unwrap();
        records(&poll(h))
    }

    fn jpeg() -> Vec<u8> {
        // SOI, one DQT, SOF0, SOS, a byte of scan, EOI: enough for the structural gate.
        vec![
            0xFF, 0xD8, 0xFF, 0xDB, 0, 3, 0, 0xFF, 0xC0, 0, 3, 8, 0xFF, 0xDA, 0, 3, 1, 0x55, 0xFF,
            0xD9,
        ]
    }

    #[test]
    fn a_post_crosses_the_bridge_and_is_delivered_after_inspection() {
        let h = open(10_000_000, 7).unwrap();
        step(
            h,
            json!({"type":"settings","flare_on":true,"enhanced":false,"nearby_on":true,"internet_on":false,"flags":0}),
            vec![],
        );
        step(
            h,
            json!({"type":"link_up","link":1,"transport":"wifi"}),
            vec![],
        );
        let out = step(
            h,
            json!({"type":"post","post_ref":5,"clip":false,"jpeg":true,"width":2,"height":2,"duration_ms":0,"captured_at_s":1_800_000_000u64}),
            jpeg(),
        );
        let (inspect, media) = out.iter().find(|(v, _)| v["type"] == "inspect").unwrap();
        assert_eq!(*media, jpeg());
        let out = step(
            h,
            json!({"type":"inspected","session":inspect["session"],"op":inspect["op"],"flare":inspect["flare"],
                "result":"facts","facts":{"mime":"image/jpeg","width":2,"height":2,"duration_ms":0,"tracks":[],"location":false}}),
            vec![],
        );
        assert!(out.iter().any(|(v, _)| v["type"] == "posted"));
        let offer = out.iter().find(|(v, _)| v["type"] == "send").unwrap();
        assert_eq!(offer.1[0], 32);
        let flare = inspect["flare"].as_str().unwrap();
        assert_eq!(media_of(h, flare), Some(jpeg()));
        release(h, flare, 1_000, 1_800_000_000_000).unwrap();
        close(h);
        assert_eq!(media_of(h, flare), None);
        assert!(input(h, r#"{"type":"tick"}"#, vec![], 1, 1).is_err());
    }

    fn media_of(h: u64, flare: &str) -> Option<Vec<u8>> {
        media(h, flare).unwrap()
    }

    #[test]
    fn hidden_lists_round_trip_and_bad_input_is_refused() {
        let h = open(10_000_000, 7).unwrap();
        let key = format!("05{}", "11".repeat(32));
        let out = step(h, json!({"type":"hide","poster":key}), vec![]);
        let list = &out
            .iter()
            .find(|(v, _)| v["type"] == "hidden_save")
            .unwrap()
            .0["list"];
        assert_eq!(list["entries"][0]["key"], key.as_str());
        let out = step(h, json!({"type":"hidden_load","list":list}), vec![]);
        assert!(out.iter().any(|(v, _)| v["type"] == "hidden_save"));
        assert!(input(h, r#"{"type":"nonsense"}"#, vec![], 1, 1).is_err());
        assert!(media(h, "zz").is_err());
        close(h);
    }
}

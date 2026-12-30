//! Small JNI host boundary. Endpoint secrets are committed by Android Keystore;
//! the separate native relay database contains only opaque envelopes.
mod backup;
mod flare;
mod internet;

use anyhow::{ensure, Result};
use jni::{
    objects::{JByteArray, JClass, JString},
    sys::{jboolean, jbyteArray, jint, jlong, jstring},
    JNIEnv,
};
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    sync::{Mutex, Once, OnceLock},
    time::{Duration, Instant},
};
use yap_core::relay::{Admission, Budget, Clock, Relay, RelayConfig};
use yap_endpoint::{bytes, carrying::Limits, mesh::Mesh, offers::Err as OfferErr, vault::Vault};

static RELAYS: OnceLock<Mutex<BTreeMap<String, Relay>>> = OnceLock::new();
/// Open endpoint databases by handle. The app opens one; tests open several.
static ENDPOINT: OnceLock<Mutex<(u64, BTreeMap<u64, Vault>)>> = OnceLock::new();
/// The nearby carrier (stage 5b): one per carrier database path.
static MESH: OnceLock<Mutex<BTreeMap<String, Mesh>>> = OnceLock::new();
static PANIC_HOOK: Once = Once::new();

/// Host-supplied filesystem paths must be absolute, free of `..` and NUL, and
/// bounded. The Kotlin host is trusted, but this keeps a future host bug (or a
/// crafted request) from steering the relay database to an arbitrary location.
fn check_path(path: &str) -> Result<()> {
    use std::path::{Component, Path};
    ensure!(
        !path.is_empty() && path.len() < 4096,
        "invalid native path length"
    );
    ensure!(!path.contains('\0'), "invalid native path");
    // Path::components() silently normalises interior "." segments, so inspect
    // the raw segments as well.
    ensure!(
        !path
            .split('/')
            .any(|segment| segment == "." || segment == ".."),
        "native path must not contain relative components"
    );
    let path = Path::new(path);
    ensure!(path.is_absolute(), "native path must be absolute");
    ensure!(
        path.components()
            .all(|c| !matches!(c, Component::ParentDir | Component::CurDir)),
        "native path must not contain relative components"
    );
    Ok(())
}

/// The 256-bit database key the host generated and keeps wrapped under Android Keystore:
/// exactly 64 hexadecimal characters.
fn parse_key(value: &Value) -> Result<[u8; 32]> {
    let text = value
        .as_str()
        .ok_or_else(|| anyhow::anyhow!("database key missing"))?;
    ensure!(
        text.len() == 64 && text.bytes().all(|b| b.is_ascii_hexdigit()),
        "invalid database key"
    );
    let mut key = [0u8; 32];
    for (index, byte) in key.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[2 * index..2 * index + 2], 16)?;
    }
    Ok(key)
}

/// Endpoint operations run against an open encrypted endpoint database. `endpoint_open` returns a
/// handle; every other request is small (`{"op","args","endpoint":handle}`). The engine state
/// never leaves native code.
fn endpoint_call(input: &str, now: u64) -> Result<String> {
    let request: Value = serde_json::from_str(input)?;
    let op = request["op"].as_str().unwrap_or_default();
    let slot = ENDPOINT.get_or_init(|| Mutex::new((0, BTreeMap::new())));
    // A panic inside an earlier call leaves nothing half-written: every change is one database
    // transaction. Keep the open databases and carry on.
    let mut slot = slot.lock().unwrap_or_else(|poisoned| {
        slot.clear_poison();
        poisoned.into_inner()
    });
    let (counter, open) = &mut *slot;
    match op {
        "endpoint_open" => {
            let path = request["args"]["path"]
                .as_str()
                .ok_or_else(|| anyhow::anyhow!("endpoint path missing"))?;
            check_path(path)?;
            let key = parse_key(&request["args"]["key"])?;
            ensure!(open.len() < 16, "too many open endpoint databases");
            let vault = Vault::open_at(std::path::Path::new(path), &key, now)?;
            *counter += 1;
            open.insert(*counter, vault);
            Ok(json!({"ok":true,"handle":*counter}).to_string())
        }
        "endpoint_close" => {
            if let Some(handle) = request["endpoint"].as_u64() {
                open.remove(&handle);
            }
            Ok(json!({"ok":true}).to_string())
        }
        _ => match request["endpoint"].as_u64().and_then(|h| open.get_mut(&h)) {
            Some(vault) => Ok(vault.execute(input, now)),
            None => anyhow::bail!("endpoint database is not open"),
        },
    }
}

fn relay_call(input: &str, now: u64) -> Result<Value> {
    let request: Value = serde_json::from_str(input)?;
    let op = request["op"]
        .as_str()
        .ok_or_else(|| anyhow::anyhow!("operation missing"))?;
    let args = &request["args"];
    let path = args["path"]
        .as_str()
        .ok_or_else(|| anyhow::anyhow!("relay path missing"))?;
    check_path(path)?;
    let mut relays = match RELAYS.get_or_init(|| Mutex::new(BTreeMap::new())).lock() {
        Ok(guard) => guard,
        Err(poisoned) => {
            // A panic inside a previous call may have left an in-memory Relay
            // half-updated. Durable state lives in redb (transactional), so drop
            // every open handle, clear the poison and reopen from disk on demand.
            // Previously one panic disabled relay storage until the app restarted.
            let mut guard = poisoned.into_inner();
            guard.clear();
            if let Some(m) = RELAYS.get() {
                m.clear_poison();
            }
            guard
        }
    };
    if op == "relay_close" {
        relays.remove(path);
        return Ok(json!({"ok":true}));
    }
    let clock = Clock {
        unix_ms: now,
        monotonic: Instant::now(),
    };
    if !relays.contains_key(path) {
        ensure!(relays.len() < 8, "too many native relay contexts");
        let relay = Relay::open(
            path,
            &parse_key(&args["db_key"])?,
            RelayConfig {
                // Carrier store: up to 10,000 envelopes (64 MiB cap, since one
                // envelope can be up to 64 KiB). When full, the oldest carried
                // envelopes are deleted to make room. The phone's own messages
                // live in the separate encrypted endpoint snapshot, not here.
                queue_envelopes: 10_000,
                queue_bytes: 64 * 1024 * 1024,
                recent_entries: 4096,
                recent_lifetime: Duration::from_secs(600),
                max_residence: Duration::from_secs(86_400),
                max_connections: 8,
                rate_window: Duration::from_secs(60),
                per_connection: Budget {
                    envelopes: 60,
                    bytes: 256 * 1024,
                },
                global: Budget {
                    envelopes: 240,
                    bytes: 1024 * 1024,
                },
                max_future_skew_ms: 300_000,
                evict_oldest_when_full: true,
            },
            clock,
        )
        .map_err(|e| anyhow::anyhow!(e.to_string()))?;
        relays.insert(path.to_owned(), relay);
    }
    let relay = relays.get_mut(path).unwrap();
    let data = match op {
        "relay_admit" => {
            let raw = bytes::decode(
                args["bytes"]
                    .as_str()
                    .ok_or_else(|| anyhow::anyhow!("envelope missing"))?,
                65536,
            )?;
            let peer = bytes::decode(
                args["peer"]
                    .as_str()
                    .ok_or_else(|| anyhow::anyhow!("peer missing"))?,
                16,
            )?
            .try_into()
            .map_err(|_| anyhow::anyhow!("invalid peer token"))?;
            // Spray-and-wait copies and the sender's effort stamp (checked by the
            // Kotlin host before admission) are stored beside the envelope.
            let copies = args["copies"]
                .as_u64()
                .map_or(1, |c| c.min(u64::from(yap_core::relay::MAX_COPIES)) as u8);
            let stamp = match args["stamp"].as_str() {
                Some(text) => Some(
                    <[u8; 8]>::try_from(bytes::decode(text, 8)?)
                        .map_err(|_| anyhow::anyhow!("invalid stamp"))?,
                ),
                None => None,
            };
            match relay
                .admit_carried(&raw, peer, copies, stamp, clock)
                .map_err(|e| anyhow::anyhow!(e.to_string()))?
            {
                Admission::Stored(key) | Admission::AlreadyStored(key) => {
                    json!({"custody":bytes::encode(&key)})
                }
                Admission::RecentlyForwarded => json!({"recent":true}),
                Admission::Rejected(_) => json!({"rejected":true}),
            }
        }
        "relay_pending" => {
            let peer = bytes::decode(
                args["peer"]
                    .as_str()
                    .ok_or_else(|| anyhow::anyhow!("peer missing"))?,
                16,
            )?
            .try_into()
            .map_err(|_| anyhow::anyhow!("invalid peer token"))?;
            // The host asks for more than it sends and skips envelopes it already
            // offered on this link, so a stuck head of the queue cannot starve the rest.
            let limit = args["limit"]
                .as_u64()
                .map_or(16, |l| l.clamp(1, 256) as usize);
            let pending = relay
                .pending_for(peer, clock, limit)
                .map_err(|e| anyhow::anyhow!(e.to_string()))?;
            json!({"packets":pending.into_iter().map(|p|json!({"kind":"envelope","key":bytes::encode(&p.key),"bytes":bytes::encode(&p.envelope.encode()),"destination":bytes::encode(&p.envelope.header().destination),"copies":p.copies,"stamp":p.stamp.map(|s|bytes::encode(&s))})).collect::<Vec<_>>()})
        }
        "relay_ack" => {
            let key = bytes::decode(
                args["key"]
                    .as_str()
                    .ok_or_else(|| anyhow::anyhow!("key missing"))?,
                48,
            )?
            .try_into()
            .map_err(|_| anyhow::anyhow!("invalid relay key"))?;
            json!({"released":relay.transfer_custody(key,clock).map_err(|e|anyhow::anyhow!(e.to_string()))?})
        }
        "relay_handoff" => {
            let key = bytes::decode(
                args["key"]
                    .as_str()
                    .ok_or_else(|| anyhow::anyhow!("key missing"))?,
                48,
            )?
            .try_into()
            .map_err(|_| anyhow::anyhow!("invalid relay key"))?;
            let given = args["given"]
                .as_u64()
                .ok_or_else(|| anyhow::anyhow!("given missing"))?
                .min(255) as u8;
            json!({"left":relay.hand_off(key,given,clock).map_err(|e|anyhow::anyhow!(e.to_string()))?})
        }
        "relay_count" => {
            relay
                .prune(clock)
                .map_err(|e| anyhow::anyhow!(e.to_string()))?;
            json!({"queued":relay.queued_count().map_err(|e|anyhow::anyhow!(e.to_string()))?})
        }
        _ => anyhow::bail!("unknown native relay operation"),
    };
    Ok(json!({"ok":true,"data":data}))
}

/// Nearby-messaging operations of mesh v3.1 §1.3–§1.4. Frames cross as base64url payloads (the type
/// byte is separate). A frame the rules refuse or ignore is `{"refused":true}`, never an error.
fn mesh_call(input: &str, now: u64) -> Result<Value> {
    let request: Value = serde_json::from_str(input)?;
    let op = request["op"].as_str().unwrap_or_default();
    let args = &request["args"];
    let path = args["path"]
        .as_str()
        .ok_or_else(|| anyhow::anyhow!("carrier path missing"))?;
    check_path(path)?;
    let mut meshes = match MESH.get_or_init(|| Mutex::new(BTreeMap::new())).lock() {
        Ok(guard) => guard,
        Err(poisoned) => {
            let mut guard = poisoned.into_inner();
            guard.clear();
            if let Some(m) = MESH.get() {
                m.clear_poison();
            }
            guard
        }
    };
    if op == "mesh_close" {
        meshes.remove(path);
        return Ok(json!({"ok":true}));
    }
    if !meshes.contains_key(path) {
        ensure!(meshes.len() < 4, "too many nearby carriers");
        let endpoint_path = args["endpoint_path"]
            .as_str()
            .ok_or_else(|| anyhow::anyhow!("endpoint path missing"))?;
        check_path(endpoint_path)?;
        let mesh = Mesh::open(
            std::path::Path::new(path),
            &parse_key(&args["db_key"])?,
            std::path::Path::new(endpoint_path),
            &parse_key(&args["endpoint_key"])?,
            Limits::REAL,
        )
        .map_err(|e| anyhow::anyhow!("{e:?}"))?;
        meshes.insert(path.to_owned(), mesh);
    }
    let mesh = meshes.get_mut(path).unwrap();
    let link = args["link"].as_u64().unwrap_or(0) as u32;
    let payload = |name: &str, max: usize| -> Result<Vec<u8>> {
        bytes::decode(
            args[name]
                .as_str()
                .ok_or_else(|| anyhow::anyhow!("{name} missing"))?,
            max,
        )
    };
    fn refusal<T>(r: std::result::Result<T, OfferErr>) -> Result<Option<T>> {
        match r {
            Ok(v) => Ok(Some(v)),
            Err(OfferErr::Refused(_)) | Err(OfferErr::Ignored) => Ok(None),
            Err(OfferErr::Db(e)) => anyhow::bail!("{e}"),
        }
    }
    let data = match op {
        "mesh_link_open" => {
            mesh.link_open(link);
            json!({})
        }
        "mesh_link_close" => {
            refusal(mesh.link_close(link, now))?;
            json!({})
        }
        "mesh_tick" => {
            refusal(mesh.tick(link, now))?;
            json!({})
        }
        "mesh_stamp" => {
            let key = payload("key", 48)?;
            let stamp: [u8; 8] = payload("stamp", 8)?
                .try_into()
                .map_err(|_| anyhow::anyhow!("invalid stamp"))?;
            mesh.set_own_stamp(&key, stamp);
            json!({})
        }
        "mesh_offer" => match refusal(mesh.next_offer(link, now))?.flatten() {
            Some(frame) => json!({"frame":bytes::encode(&frame)}),
            None => json!({}),
        },
        "mesh_offered" => match refusal(mesh.on_offer(link, &payload("bytes", 4096)?, now))? {
            Some(want) => json!({"frame":bytes::encode(&want)}),
            None => json!({"refused":true}),
        },
        "mesh_want" => match refusal(mesh.on_want(link, &payload("bytes", 32)?, now))? {
            Some(frames) => json!({"frames":frames.iter()
                .map(|(t, f)| json!({"type":t,"bytes":bytes::encode(f)})).collect::<Vec<_>>()}),
            None => json!({"refused":true}),
        },
        "mesh_ack" => match refusal(mesh.on_ack(link, &payload("bytes", 32)?))? {
            Some(()) => json!({}),
            None => json!({"refused":true}),
        },
        "mesh_envelope" => {
            let kind = args["type"].as_u64().unwrap_or(0) as u8;
            let mine = args["mine"].as_bool().unwrap_or(false);
            match refusal(mesh.on_envelope(link, kind, &payload("bytes", 65_600)?, mine, now))? {
                Some(got) => json!({
                    "ack":got.ack.as_deref().map(bytes::encode),
                    "deliver":got.deliver.as_deref().map(bytes::encode),
                }),
                None => json!({"refused":true}),
            }
        }
        "mesh_count" => json!({"carried":mesh.carrier_rows(),"own":mesh.outbox_rows()}),
        _ => anyhow::bail!("unknown native mesh operation"),
    };
    Ok(json!({"ok":true,"data":data}))
}

#[no_mangle]
pub extern "system" fn Java_org_yapmessenger_app_NativeBridge_execute(
    mut env: JNIEnv,
    _: JClass,
    input: JString,
    now: jlong,
) -> jstring {
    // Native panics never print private snapshot material into Android logcat.
    PANIC_HOOK.call_once(|| std::panic::set_hook(Box::new(|_| {})));
    let response = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> Result<String> {
        ensure!(now >= 0, "invalid clock");
        let input: String = env.get_string(&input)?.into();
        ensure!(input.len() <= 12 * 1024 * 1024, "native request too large");
        #[derive(serde::Deserialize)]
        struct Operation {
            op: String,
        }
        let operation: Operation = serde_json::from_str(&input)?;
        if operation.op == "storage_sync" {
            let header: Value = serde_json::from_str(&input)?;
            let path = header["args"]["path"]
                .as_str()
                .ok_or_else(|| anyhow::anyhow!("directory missing"))?;
            check_path(path)?;
            ensure!(
                std::path::Path::new(path).is_dir(),
                "storage directory missing"
            );
            std::fs::File::open(path)?.sync_all()?;
            Ok(json!({"ok":true}).to_string())
        } else if backup::handles(&operation.op) {
            // Profile backup operations that need no stored state (the rest go to the endpoint).
            let request: Value = serde_json::from_str(&input)?;
            Ok(backup::call(&operation.op, &request["args"])?.to_string())
        } else if operation.op.starts_with("mesh_") {
            Ok(mesh_call(&input, now as u64)?.to_string())
        } else if operation.op.starts_with("internet_") {
            // Network work: no endpoint lock is held, so a slow relay never blocks a message.
            let request: Value = serde_json::from_str(&input)?;
            Ok(
                internet::call(&operation.op, &request["args"], now as u64, check_path)?
                    .to_string(),
            )
        } else if operation.op.starts_with("relay_") {
            Ok(relay_call(&input, now as u64)?.to_string())
        } else {
            endpoint_call(&input, now as u64)
        }
    }));
    let text = match response {
        Ok(Ok(text)) => text,
        Ok(Err(error)) => json!({"ok":false,"error":error.to_string()}).to_string(),
        Err(_) => json!({"ok":false,"error":"Native operation failed; no result was committed"})
            .to_string(),
    };
    // A failed JNI call (for example get_string on a bad argument) can leave a
    // Java exception pending, which makes every later JNI call fail and would
    // return null into Kotlin. Clear it and always hand back a JSON error.
    let _ = env.exception_clear();
    match env.new_string(text) {
        Ok(value) => value.into_raw(),
        Err(_) => {
            let _ = env.exception_clear();
            match env.new_string(r#"{"ok":false,"error":"Native response could not be returned"}"#)
            {
                Ok(value) => value.into_raw(),
                Err(_) => std::ptr::null_mut(),
            }
        }
    }
}

/// Runs one Flare bridge call with native panics kept out of logcat; `None` when it failed.
fn flare_guarded<T>(env: &mut JNIEnv, call: impl FnOnce(&mut JNIEnv) -> Result<T>) -> Option<T> {
    PANIC_HOOK.call_once(|| std::panic::set_hook(Box::new(|_| {})));
    let out = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| call(env)));
    let _ = env.exception_clear();
    out.ok().and_then(Result::ok)
}

fn byte_array(env: &mut JNIEnv, bytes: Option<Vec<u8>>) -> jbyteArray {
    bytes
        .and_then(|b| env.byte_array_from_slice(&b).ok())
        .map_or(std::ptr::null_mut(), JByteArray::into_raw)
}

/// A new Flare engine; 0 when it could not be made.
#[no_mangle]
pub extern "system" fn Java_org_yapmessenger_app_NativeBridge_flareOpen(
    mut env: JNIEnv,
    _: JClass,
    store_cap: jlong,
    boot_count: jint,
) -> jlong {
    flare_guarded(&mut env, |_| flare::open(store_cap, boot_count)).map_or(0, |h| h as jlong)
}

#[no_mangle]
pub extern "system" fn Java_org_yapmessenger_app_NativeBridge_flareClose(
    mut env: JNIEnv,
    _: JClass,
    handle: jlong,
) {
    flare_guarded(&mut env, |_| {
        flare::close(handle as u64);
        Ok(())
    });
}

#[no_mangle]
pub extern "system" fn Java_org_yapmessenger_app_NativeBridge_flareInput(
    mut env: JNIEnv,
    _: JClass,
    handle: jlong,
    input: JString,
    blob: JByteArray,
    mono_ms: jlong,
    wall_ms: jlong,
) -> jboolean {
    let done = flare_guarded(&mut env, |env| {
        ensure!(mono_ms >= 0 && wall_ms >= 0, "invalid clock");
        let input: String = env.get_string(&input)?.into();
        ensure!(input.len() <= 64 * 1024, "Flare input too large");
        let blob = if blob.is_null() {
            Vec::new()
        } else {
            ensure!(env.get_array_length(&blob)? <= 1024 * 1024, "too large");
            env.convert_byte_array(&blob)?
        };
        flare::input(handle as u64, &input, blob, mono_ms as u64, wall_ms as u64)
    });
    done.is_some().into()
}

#[no_mangle]
pub extern "system" fn Java_org_yapmessenger_app_NativeBridge_flarePoll(
    mut env: JNIEnv,
    _: JClass,
    handle: jlong,
) -> jbyteArray {
    let out = flare_guarded(&mut env, |_| Ok(flare::poll(handle as u64)));
    byte_array(&mut env, out)
}

#[no_mangle]
pub extern "system" fn Java_org_yapmessenger_app_NativeBridge_flareMedia(
    mut env: JNIEnv,
    _: JClass,
    handle: jlong,
    flare: JString,
) -> jbyteArray {
    let out = flare_guarded(&mut env, |env| {
        let id: String = env.get_string(&flare)?.into();
        flare::media(handle as u64, &id)
    });
    byte_array(&mut env, out.flatten())
}

#[no_mangle]
pub extern "system" fn Java_org_yapmessenger_app_NativeBridge_flareRelease(
    mut env: JNIEnv,
    _: JClass,
    handle: jlong,
    flare: JString,
    mono_ms: jlong,
    wall_ms: jlong,
) {
    flare_guarded(&mut env, |env| {
        ensure!(mono_ms >= 0 && wall_ms >= 0, "invalid clock");
        let id: String = env.get_string(&flare)?.into();
        flare::release(handle as u64, &id, mono_ms as u64, wall_ms as u64)
    });
}

#[cfg(test)]
mod tests {
    use super::check_path;

    #[test]
    fn accepts_absolute_paths() {
        assert!(
            check_path("/data/user/0/org.yapmessenger.app/no_backup/messaging/relay-v2.db").is_ok()
        );
    }

    #[test]
    fn rejects_unsafe_paths() {
        for bad in [
            "",
            "relative/path",
            "./x",
            "/a/../etc/passwd",
            "/a/./b",
            "/a\0b",
        ] {
            assert!(check_path(bad).is_err(), "{bad:?} should be rejected");
        }
        assert!(check_path(&format!("/{}", "a".repeat(4096))).is_err());
    }

    #[test]
    fn keys_are_64_hex_characters() {
        use serde_json::json;
        assert_eq!(
            super::parse_key(&json!("0f".repeat(32))).unwrap(),
            [0x0f; 32]
        );
        for bad in [
            json!(null),
            json!("abcd"),
            json!("zz".repeat(32)),
            json!("0f".repeat(33)),
        ] {
            assert!(super::parse_key(&bad).is_err());
        }
    }

    #[test]
    fn endpoint_needs_opening_then_persists_and_refuses_a_wrong_key() {
        use super::endpoint_call;
        use serde_json::{json, Value};
        let dir = std::env::temp_dir().join(format!("yap-native-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("endpoint.db").to_string_lossy().replace('\\', "/");
        let open = |key: &str| -> anyhow::Result<u64> {
            let out = endpoint_call(
                &json!({"op":"endpoint_open","args":{"path":path,"key":key}}).to_string(),
                1,
            )?;
            Ok(serde_json::from_str::<Value>(&out)?["handle"]
                .as_u64()
                .unwrap())
        };
        let call = |handle: u64, op: &str| -> Value {
            serde_json::from_str(
                &endpoint_call(
                    &json!({"op":op,"args":{},"endpoint":handle}).to_string(),
                    1_000,
                )
                .unwrap(),
            )
            .unwrap()
        };
        // One test body: the endpoint slot is process-wide.
        assert!(endpoint_call(&json!({"op":"view","args":{}}).to_string(), 1).is_err());
        let first = open(&"11".repeat(32)).unwrap();
        let identity = call(first, "init")["view"]["identity"].clone();
        assert!(identity.is_string());
        endpoint_call(
            &json!({"op":"endpoint_close","endpoint":first}).to_string(),
            1,
        )
        .unwrap();
        assert!(endpoint_call(&json!({"op":"view","endpoint":first}).to_string(), 1).is_err());
        let second = open(&"11".repeat(32)).unwrap();
        assert_ne!(first, second);
        assert_eq!(call(second, "view")["view"]["identity"], identity);
        assert!(open(&"22".repeat(32)).is_err());
    }
}

//! Native operations for profile backup that need no stored state (stage 2 of
//! `docs/proposals/profile-backup-spec-v1.md`, version 1.3). Kotlin calls them in stage 4.
//!
//! The operations that read or change the engine state (`backup_export`, `backup_restore`,
//! `backup_key_set`, `backup_key_clear`, `backup_verify`, `backup_status`, `backup_tick`) go through
//! the endpoint vault like every other engine operation; their JSON contracts are in
//! `endpoint/src/engine/backup.rs`. These three run without any state, so they are answered here.
//! All binary fields are base64url without padding. A refusal is `{"ok": false, "error": text}`.
//!
//! * `backup_code_new` `{}` -> `{"ok": true, "data": {"code": "ABCD-...-WXYZ"}}`. A new recovery
//!   code: 60 random Crockford base32 symbols and a 4-symbol check group, 16 groups of four. Shown
//!   once. This call keeps nothing: the code is never stored by the native side.
//! * `backup_code_check` `{"code": text}` -> `{"ok": true, "data": {"valid": true}}` or
//!   `{"ok": true, "data": {"valid": false, "reason": "length" | "symbol" | "check"}}`. Normalises
//!   the typed text, refuses a symbol outside the alphabet, then checks the check group. Cheap: no
//!   key is derived. `reason: "check"` means a typing mistake somewhere (it cannot say where).
//! * `backup_inspect` `{"body": b64}` (Easy) or `{"container": b64, "code": text}` (Strict, a place)
//!   -> `{"ok": true, "data": {"backup_id": hex, "counter": n, "epoch": n, "created": ms,
//!   "friends": n, "groups": n, "dropped_refs": n, "size": n, "body_sha256": hex}}`. Opens (if
//!   sealed) and strictly parses the body without applying anything, for the restore screen's "Restore
//!   Ravi's Yap?" and for a read-back. A wrong code and a damaged container give the one answer
//!   "That code does not open this backup."
use anyhow::{ensure, Result};
use serde_json::{json, Value};
use yap_endpoint::{
    backup::{
        body::Body,
        code::{CodeError, RecoveryCode},
        seal::{self, KeySource},
    },
    bytes,
};

/// True for the operations this module answers.
pub fn handles(op: &str) -> bool {
    matches!(
        op,
        "backup_code_new" | "backup_code_check" | "backup_inspect"
    )
}

pub fn call(op: &str, args: &Value) -> Result<Value> {
    let data = match op {
        "backup_code_new" => json!({"code": RecoveryCode::generate().display()}),
        "backup_code_check" => {
            let text = args["code"].as_str().unwrap_or_default();
            match RecoveryCode::parse(text) {
                Ok(_) => json!({"valid": true}),
                Err(e) => json!({"valid": false, "reason": match e {
                    CodeError::Length => "length",
                    CodeError::Symbol => "symbol",
                    CodeError::Check => "check",
                }}),
            }
        }
        "backup_inspect" => {
            let padded = if let Some(c) = args["container"].as_str() {
                let container = bytes::decode(c, seal::CONTAINER_MAX)?;
                let code = RecoveryCode::parse(args["code"].as_str().unwrap_or_default())
                    .map_err(|e| anyhow::anyhow!("{e}"))?;
                seal::open(KeySource::Code(&code), &container)
                    .map_err(|e| anyhow::anyhow!("{e}"))?
            } else {
                let b = args["body"]
                    .as_str()
                    .ok_or_else(|| anyhow::anyhow!("missing body"))?;
                bytes::decode(b, yap_endpoint::backup::body::BODY_MAX)?
            };
            ensure!(!padded.is_empty(), "empty backup");
            let parsed = Body::decode(&padded).map_err(|e| anyhow::anyhow!("{e}"))?;
            let b = &parsed.body;
            json!({
                "backup_id": bytes::hex(&b.backup_id), "counter": b.counter, "epoch": b.epoch,
                "created": b.created_ms, "friends": b.friends.len(), "groups": b.groups.len(),
                "dropped_refs": parsed.dropped_refs, "size": padded.len(),
                "body_sha256": bytes::hex(&yap_endpoint::backup::body::digest(&padded)),
            })
        }
        _ => anyhow::bail!("unknown native backup operation"),
    };
    Ok(json!({"ok": true, "data": data}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_code_checks_and_a_typing_mistake_is_named() {
        let made = call("backup_code_new", &json!({})).unwrap();
        let code = made["data"]["code"].as_str().unwrap().to_owned();
        assert_eq!(code.len(), 16 * 4 + 15);
        let ok = call("backup_code_check", &json!({"code": code})).unwrap();
        assert_eq!(ok["data"]["valid"], true);
        let lower = call("backup_code_check", &json!({"code": code.to_lowercase()})).unwrap();
        assert_eq!(lower["data"]["valid"], true);
        let short = call("backup_code_check", &json!({"code": &code[..20]})).unwrap();
        assert_eq!(short["data"]["reason"], "length");
        let bad = call(
            "backup_code_check",
            &json!({"code": code.replacen(&code[..1], "U", 1)}),
        )
        .unwrap();
        assert_eq!(bad["data"]["reason"], "symbol");
        let mut typo = code.into_bytes();
        typo[0] = if typo[0] == b'7' { b'8' } else { b'7' };
        let typo = call(
            "backup_code_check",
            &json!({"code": String::from_utf8(typo).unwrap()}),
        )
        .unwrap();
        assert_eq!(typo["data"]["reason"], "check");
    }

    #[test]
    fn inspect_refuses_what_is_not_a_backup_and_one_answer_for_a_wrong_code() {
        assert!(call(
            "backup_inspect",
            &json!({"body": bytes::encode(&[0u8; 4096])})
        )
        .is_err());
        assert!(call("backup_inspect", &json!({})).is_err());
        let code = RecoveryCode::generate();
        let sealed = seal::seal_with_root(&code.root(), &vec![0u8; 4096]).unwrap();
        let other = RecoveryCode::generate().display();
        let e = call(
            "backup_inspect",
            &json!({"container": bytes::encode(&sealed), "code": other}),
        )
        .unwrap_err();
        assert_eq!(e.to_string(), "That code does not open this backup.");
        // Opened with the right code, the (non-backup) body is then refused by the strict parser.
        let e = call(
            "backup_inspect",
            &json!({"container": bytes::encode(&sealed), "code": code.display()}),
        )
        .unwrap_err();
        assert!(!e.to_string().contains("code"));
        assert!(handles("backup_inspect") && !handles("backup_export"));
    }
}

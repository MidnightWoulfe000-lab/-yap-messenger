//! One simulated phone: libsignal stores over the endpoint tables of gate 1's schema.

use std::future::Future;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::SystemTime;

use async_trait::async_trait;
use futures_util::FutureExt;
use libsignal_protocol::*;
use rand::TryRngCore;
use rand::rngs::OsRng;
use rusqlite::{Connection, OptionalExtension, params};
use uuid::Uuid;
pub use yap_gate2_last_resort::{
    ENDPOINT_SQL, Keys, Scope, SqlKyber, SqlSessions, addr, begin, commit, open, reopen, rollback,
};

pub const KEY: [u8; 32] = [0x42; 32];
pub const GROUP: [u8; 16] = [7; 16];
pub const REG: u32 = 7;

pub fn run<F: Future>(f: F) -> F::Output {
    f.now_or_never().expect("store calls are synchronous")
}

pub fn unhex(s: &str) -> Vec<u8> {
    (0..s.len() / 2)
        .map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap())
        .collect()
}

/// 32-byte member key: the identity key without its type byte (storage schema key width rule).
pub fn member_of(id: &IdentityKey) -> [u8; 32] {
    id.serialize()[1..].try_into().unwrap()
}

#[derive(Debug)]
struct DbErr(String);
impl std::fmt::Display for DbErr {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}
impl std::error::Error for DbErr {}

fn cb(m: &'static str) -> impl FnOnce(rusqlite::Error) -> SignalProtocolError {
    move |e| SignalProtocolError::ApplicationCallbackError(m, Box::new(DbErr(e.to_string())))
}

/// Signed pre-keys live in `group_prekeys.signed_record`, so deleting a bundle deletes its signed
/// pre-key together with its Kyber pre-key (group encryption 3.2).
pub struct SqlSigned {
    pub db: Rc<Connection>,
}

#[async_trait(?Send)]
impl SignedPreKeyStore for SqlSigned {
    async fn get_signed_pre_key(
        &self,
        id: SignedPreKeyId,
    ) -> Result<SignedPreKeyRecord, SignalProtocolError> {
        let b: Option<Vec<u8>> = self
            .db
            .query_row("SELECT signed_record FROM group_prekeys WHERE group_id = ? AND signed_prekey_id = ?", params![&GROUP[..], u32::from(id)], |r| r.get(0))
            .optional()
            .map_err(cb("get_signed_pre_key"))?;
        match b {
            Some(b) => SignedPreKeyRecord::deserialize(&b),
            None => Err(SignalProtocolError::InvalidSignedPreKeyId),
        }
    }
    async fn save_signed_pre_key(
        &mut self,
        _: SignedPreKeyId,
        _: &SignedPreKeyRecord,
    ) -> Result<(), SignalProtocolError> {
        Err(SignalProtocolError::InvalidState(
            "save_signed_pre_key",
            "the harness stores signed pre-keys through add_bundle".to_owned(),
        ))
    }
}

/// Sender-key records in `group_keys.sender_key_state`, one row per (member, distribution ID).
/// Stand-ins, stated plainly: `signing_public` and `label_key` hold placeholder bytes, and the
/// generation number is the order in which a member's distribution IDs were first stored.
pub struct SqlSender {
    pub db: Rc<Connection>,
}

#[async_trait(?Send)]
impl SenderKeyStore for SqlSender {
    async fn store_sender_key(
        &mut self,
        sender: &ProtocolAddress,
        dist: Uuid,
        rec: &SenderKeyRecord,
    ) -> Result<(), SignalProtocolError> {
        let member = unhex(sender.name());
        let bytes = rec.serialize()?;
        let n = self
            .db
            .execute("UPDATE group_keys SET sender_key_state = ? WHERE group_id = ? AND member = ? AND distribution_id = ?", params![&bytes, &GROUP[..], &member, &dist.as_bytes()[..]])
            .map_err(cb("store_sender_key"))?;
        if n == 0 {
            let generation: i64 = self
                .db
                .query_row("SELECT COALESCE(MAX(generation), 0) + 1 FROM group_keys WHERE group_id = ? AND member = ?", params![&GROUP[..], &member], |r| r.get(0))
                .map_err(cb("store_sender_key"))?;
            self.db
                .execute(
                    "INSERT INTO group_keys(group_id, member, generation, own, distribution_id, signing_public, sender_key_state, label_key, installed_ms) VALUES (?,?,?,0,?,?,?,?,0)",
                    params![&GROUP[..], &member, generation, &dist.as_bytes()[..], vec![0u8; 33], &bytes, vec![0u8; 32]],
                )
                .map_err(cb("store_sender_key"))?;
        }
        Ok(())
    }
    async fn load_sender_key(
        &mut self,
        sender: &ProtocolAddress,
        dist: Uuid,
    ) -> Result<Option<SenderKeyRecord>, SignalProtocolError> {
        let member = unhex(sender.name());
        let b: Option<Vec<u8>> = self
            .db
            .query_row("SELECT sender_key_state FROM group_keys WHERE group_id = ? AND member = ? AND distribution_id = ?", params![&GROUP[..], &member, &dist.as_bytes()[..]], |r| r.get(0))
            .optional()
            .map_err(cb("load_sender_key"))?;
        b.map(|b| SenderKeyRecord::deserialize(&b)).transpose()
    }
}

pub struct Phone {
    pub path: PathBuf,
    pub db: Rc<Connection>,
    pub ident: IdentityKeyPair,
    ids: InMemIdentityKeyStore,
    prekeys: InMemPreKeyStore,
    signed: SqlSigned,
    pub sessions: SqlSessions,
    pub kyber: SqlKyber,
    pub senders: SqlSender,
}

impl Phone {
    /// A new phone with an empty store file in `dir`.
    pub fn new(dir: &Path, name: &str) -> Phone {
        let path = dir.join(format!("{name}.db"));
        for ext in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{ext}", path.display()));
        }
        let c = open(&path, &KEY).unwrap();
        c.execute_batch(ENDPOINT_SQL).unwrap();
        c.execute_batch("CREATE TABLE sim_history(id TEXT PRIMARY KEY, body BLOB NOT NULL);")
            .unwrap();
        Phone::from_db(
            path,
            Rc::new(c),
            IdentityKeyPair::generate(&mut OsRng.unwrap_err()),
        )
    }

    /// A phone over an existing store file (a copy an attacker holds) and a known identity key pair.
    pub fn from_file(path: &Path, ident: IdentityKeyPair) -> Phone {
        Phone::from_db(
            path.to_path_buf(),
            Rc::new(reopen(path, &KEY).unwrap()),
            ident,
        )
    }

    fn from_db(path: PathBuf, db: Rc<Connection>, ident: IdentityKeyPair) -> Phone {
        Phone {
            path,
            ids: InMemIdentityKeyStore::new(ident, REG),
            prekeys: InMemPreKeyStore::new(),
            signed: SqlSigned { db: db.clone() },
            sessions: SqlSessions {
                db: db.clone(),
                scope: Scope::Group(GROUP),
            },
            kyber: SqlKyber {
                db: db.clone(),
                group: GROUP,
                member: None,
            },
            senders: SqlSender { db: db.clone() },
            db,
            ident,
        }
    }

    pub fn identity(&self) -> IdentityKey {
        *self.ident.identity_key()
    }
    pub fn member(&self) -> [u8; 32] {
        member_of(&self.identity())
    }
    fn local(&self) -> ProtocolAddress {
        addr(&self.identity().serialize())
    }

    /// A fresh signed pre-key and Kyber pre-key stored as one bundle; returns the public bundle.
    pub fn add_bundle(
        &mut self,
        bundle_id: u32,
        signed_id: u32,
        kyber_id: u32,
        purpose: i64,
        now_ms: i64,
    ) -> PreKeyBundle {
        let mut rng = OsRng.unwrap_err();
        let pair = KeyPair::generate(&mut rng);
        let sig = self
            .ident
            .private_key()
            .calculate_signature(&pair.public_key.serialize(), &mut rng)
            .unwrap();
        let signed = SignedPreKeyRecord::new(
            SignedPreKeyId::from(signed_id),
            Timestamp::from_epoch_millis(0),
            &pair,
            &sig,
        );
        let rec = KyberPreKeyRecord::generate(
            kem::KeyType::Kyber1024,
            KyberPreKeyId::from(kyber_id),
            self.ident.private_key(),
        )
        .unwrap();
        Keys::add_bundle(
            &self.db,
            &GROUP,
            bundle_id,
            purpose,
            signed_id,
            &signed.serialize().unwrap(),
            kyber_id,
            &rec.serialize().unwrap(),
            now_ms,
        )
        .unwrap();
        PreKeyBundle::new(
            REG,
            DeviceId::new(1).unwrap(),
            None,
            SignedPreKeyId::from(signed_id),
            signed.public_key().unwrap(),
            signed.signature().unwrap(),
            rec.id().unwrap(),
            rec.public_key().unwrap(),
            rec.signature().unwrap(),
            self.identity(),
        )
        .unwrap()
    }

    /// Opens a session to `to` from `bundle` (no message is made yet).
    pub fn start_session(&mut self, to: &[u8; 32], bundle: &PreKeyBundle) {
        let mut rng = OsRng.unwrap_err();
        let (remote, local) = (addr(to), self.local());
        run(process_prekey_bundle(
            &remote,
            &local,
            &mut self.sessions,
            &mut self.ids,
            bundle,
            SystemTime::now(),
            &mut rng,
        ))
        .unwrap();
    }

    pub fn encrypt(&mut self, to: &[u8; 32], text: &[u8]) -> CiphertextMessage {
        let mut rng = OsRng.unwrap_err();
        let (remote, local) = (addr(to), self.local());
        run(message_encrypt(
            text,
            &remote,
            &local,
            &mut self.sessions,
            &mut self.ids,
            SystemTime::now(),
            &mut rng,
        ))
        .unwrap()
    }

    /// Decrypts one message from `from` inside one store transaction (rolled back on error).
    pub fn receive(
        &mut self,
        from: &[u8; 32],
        msg: &CiphertextMessage,
    ) -> Result<Vec<u8>, SignalProtocolError> {
        let mut rng = OsRng.unwrap_err();
        let (remote, local) = (addr(from), self.local());
        self.kyber.member = Some(*from);
        begin(&self.db);
        let r = run(message_decrypt(
            msg,
            &remote,
            &local,
            &mut self.sessions,
            &mut self.ids,
            &mut self.prekeys,
            &self.signed,
            &mut self.kyber,
            &mut rng,
        ));
        if r.is_ok() {
            commit(&self.db)
        } else {
            rollback(&self.db)
        }
        r
    }

    pub fn make_skdm(&mut self, dist: Uuid) -> Vec<u8> {
        let mut rng = OsRng.unwrap_err();
        let me = addr(&self.member());
        run(create_sender_key_distribution_message(
            &me,
            dist,
            &mut self.senders,
            &mut rng,
        ))
        .unwrap()
        .serialized()
        .to_vec()
    }
    pub fn take_skdm(&mut self, from: &[u8; 32], skdm: &[u8]) -> Result<(), SignalProtocolError> {
        let m = SenderKeyDistributionMessage::try_from(skdm)?;
        run(process_sender_key_distribution_message(
            &addr(from),
            &m,
            &mut self.senders,
        ))
    }
    pub fn group_send(&mut self, dist: Uuid, text: &[u8]) -> Vec<u8> {
        let mut rng = OsRng.unwrap_err();
        let me = addr(&self.member());
        run(group_encrypt(&mut self.senders, &me, dist, text, &mut rng))
            .unwrap()
            .serialized()
            .to_vec()
    }
    pub fn group_recv(
        &mut self,
        from: &[u8; 32],
        bytes: &[u8],
    ) -> Result<Vec<u8>, SignalProtocolError> {
        run(group_decrypt(bytes, &mut self.senders, &addr(from)))
    }

    /// Truncating checkpoint of the write-ahead log, so a file copy holds the whole store.
    pub fn checkpoint(&self) {
        self.db
            .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))
            .unwrap();
    }
}

pub fn ciphertext_from(kind: u8, bytes: &[u8]) -> CiphertextMessage {
    match kind {
        0 => CiphertextMessage::SignalMessage(SignalMessage::try_from(bytes).unwrap()),
        _ => CiphertextMessage::PreKeySignalMessage(PreKeySignalMessage::try_from(bytes).unwrap()),
    }
}

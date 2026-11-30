//! `YGK1` signed bundle record (group encryption §3.2): 1,784 bytes.
use libsignal_protocol::{
    GenericSignedPreKey, IdentityKey, IdentityKeyPair, KeyPair, KyberPreKeyRecord, PublicKey,
    SignedPreKeyRecord, Timestamp, kem,
};
use rand::{TryRngCore, rngs::OsRng};

pub const LEN: usize = 1784;
const KYBER_LEN: usize = 1569;

#[derive(Debug, PartialEq, Eq)]
pub enum Refused {
    Length,
    Tag,
    Purpose,
    Identity,
    SignedPreKey,
    SignedPreKeySignature,
    Kyber,
    KyberSignature,
    /// Owner answer Q2: zero registration ID or bundle ID (our rule; not checked against libsignal).
    ZeroId,
    /// Owner answer Q2: signed or Kyber pre-key ID differs from the bundle ID.
    IdMismatch,
    /// Owner decision 29 Nov 2026: the route accepts exactly one purpose.
    WrongPurpose,
}

/// Routes that carry a `YGK1`, with the one purpose each accepts (group §3.2 purpose rule).
/// `FriendMessage` and `Ygc1` are the planner's reading of the text, not an owner decision.
#[derive(Clone, Copy, Debug)]
pub enum Route {
    JoinRequest,
    AcceptOffer,
    GenesisAuthor,
    ReplaceBundle,
    FriendMessage,
    Ygc1,
}

impl Route {
    pub fn purpose(self) -> u8 {
        match self {
            Route::JoinRequest | Route::AcceptOffer | Route::GenesisAuthor => 1,
            Route::ReplaceBundle | Route::FriendMessage | Route::Ygc1 => 2,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ygk1 {
    pub purpose: u8,
    pub bundle_id: u32,
    pub registration_id: u32,
    pub identity: [u8; 33],
    pub spk_id: u32,
    pub spk: [u8; 33],
    pub spk_sig: [u8; 64],
    pub kyber_id: u32,
    pub kyber: Vec<u8>,
    pub kyber_sig: [u8; 64],
}

impl Ygk1 {
    /// Makes a bundle with fresh signed and Kyber pre-keys, signed by `id`, and returns the
    /// private pre-key records the owner must keep to answer a first message built from it.
    pub fn create(
        id: &IdentityKeyPair,
        purpose: u8,
        bundle_id: u32,
        registration_id: u32,
        now_ms: u64,
    ) -> Result<(Self, SignedPreKeyRecord, KyberPreKeyRecord), Refused> {
        if bundle_id == 0 || registration_id == 0 {
            return Err(Refused::ZeroId);
        }
        if purpose != 1 && purpose != 2 {
            return Err(Refused::Purpose);
        }
        let mut rng = OsRng.unwrap_err();
        let spk = KeyPair::generate(&mut rng);
        let kp = kem::KeyPair::generate(kem::KeyType::Kyber1024, &mut rng);
        let spk_ser = spk.public_key.serialize();
        let kyber = kp.public_key.serialize().to_vec();
        let spk_sig = id
            .private_key()
            .calculate_signature(&spk_ser, &mut rng)
            .map_err(|_| Refused::SignedPreKeySignature)?;
        let kyber_sig = id
            .private_key()
            .calculate_signature(&kyber, &mut rng)
            .map_err(|_| Refused::KyberSignature)?;
        let at = Timestamp::from_epoch_millis(now_ms);
        let signed = SignedPreKeyRecord::new(bundle_id.into(), at, &spk, &spk_sig);
        let pq = KyberPreKeyRecord::new(bundle_id.into(), at, &kp, &kyber_sig);
        let bundle = Self {
            purpose,
            bundle_id,
            registration_id,
            identity: id.identity_key().serialize().as_ref().try_into().unwrap(),
            spk_id: bundle_id,
            spk: spk_ser.as_ref().try_into().unwrap(),
            spk_sig: spk_sig.as_ref().try_into().unwrap(),
            kyber_id: bundle_id,
            kyber,
            kyber_sig: kyber_sig.as_ref().try_into().unwrap(),
        };
        Ok((bundle, signed, pq))
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut o = Vec::with_capacity(LEN);
        o.extend_from_slice(b"YGK1");
        o.push(self.purpose);
        o.extend_from_slice(&self.bundle_id.to_be_bytes());
        o.extend_from_slice(&self.registration_id.to_be_bytes());
        o.extend_from_slice(&self.identity);
        o.extend_from_slice(&self.spk_id.to_be_bytes());
        o.extend_from_slice(&self.spk);
        o.extend_from_slice(&self.spk_sig);
        o.extend_from_slice(&self.kyber_id.to_be_bytes());
        o.extend_from_slice(&self.kyber);
        o.extend_from_slice(&self.kyber_sig);
        o
    }

    /// Decodes and validates: exact length, tag, purpose 1 or 2, keys parse, both signatures
    /// verify under the record's own identity key. Whether that identity is the *expected*
    /// one is the caller's check (see `decode_for`).
    pub fn decode(b: &[u8]) -> Result<Self, Refused> {
        if b.len() != LEN {
            return Err(Refused::Length);
        }
        if &b[..4] != b"YGK1" {
            return Err(Refused::Tag);
        }
        let purpose = b[4];
        if purpose != 1 && purpose != 2 {
            return Err(Refused::Purpose);
        }
        let u32at = |i: usize| u32::from_be_bytes(b[i..i + 4].try_into().unwrap());
        let mut p = 13;
        let identity: [u8; 33] = b[p..p + 33].try_into().unwrap();
        p += 33;
        let spk_id = u32at(p);
        p += 4;
        let spk: [u8; 33] = b[p..p + 33].try_into().unwrap();
        p += 33;
        let spk_sig: [u8; 64] = b[p..p + 64].try_into().unwrap();
        p += 64;
        let kyber_id = u32at(p);
        p += 4;
        let kyber = b[p..p + KYBER_LEN].to_vec();
        p += KYBER_LEN;
        let kyber_sig: [u8; 64] = b[p..p + 64].try_into().unwrap();
        let (bundle_id, registration_id) = (u32at(5), u32at(9));
        if bundle_id == 0 || registration_id == 0 {
            return Err(Refused::ZeroId);
        }
        if spk_id != bundle_id || kyber_id != bundle_id {
            return Err(Refused::IdMismatch);
        }
        let ik = IdentityKey::decode(&identity).map_err(|_| Refused::Identity)?;
        let spk_pub = PublicKey::deserialize(&spk).map_err(|_| Refused::SignedPreKey)?;
        if !ik
            .public_key()
            .verify_signature(&spk_pub.serialize(), &spk_sig)
        {
            return Err(Refused::SignedPreKeySignature);
        }
        let kp = kem::PublicKey::deserialize(&kyber).map_err(|_| Refused::Kyber)?;
        if !ik
            .public_key()
            .verify_signature(&kp.serialize(), &kyber_sig)
        {
            return Err(Refused::KyberSignature);
        }
        Ok(Self {
            purpose,
            bundle_id,
            registration_id,
            identity,
            spk_id,
            spk,
            spk_sig,
            kyber_id,
            kyber,
            kyber_sig,
        })
    }

    /// Decode, then refuse any purpose other than the route's.
    pub fn decode_on(b: &[u8], route: Route) -> Result<Self, Refused> {
        let r = Self::decode(b)?;
        if r.purpose != route.purpose() {
            return Err(Refused::WrongPurpose);
        }
        Ok(r)
    }

    /// Decode, then require the signer to be `expected` (e.g. the friend request's sender).
    pub fn decode_for(b: &[u8], expected: &[u8; 33]) -> Result<Self, Refused> {
        let r = Self::decode(b)?;
        if &r.identity != expected {
            return Err(Refused::Identity);
        }
        Ok(r)
    }
}

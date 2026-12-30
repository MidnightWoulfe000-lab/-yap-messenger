//! Flare engine: the pure logic behind nearby photo and clip sharing (plan stage 2).
//!
//! **Status: proposal, not cryptographically reviewed.** The throwaway key, the signature over the
//! header, the flare ID and the name conversion are all constructions proposed in
//! `docs/proposals/flare-engine-spec-v1.md` (version 12) and marked "Proposal, needs review" there.
//! They are implemented here exactly as written so that the review has something concrete to read.
//! **No cryptographic review has taken place and none is claimed.** Outside checks of the
//! specification covered functions, lengths and integration only. Nothing in this crate is an
//! anonymity guarantee, and nothing here is evidence about radios, batteries or real phones.
//! Flare stays debug-only until that review.
//!
//! The crate has no clock, no threads, no files and no network. The host (Kotlin, through the
//! native bridge, in a later stage) makes every call from one thread, passes the time with each
//! input and passes the random source in when it builds the [`Engine`]. The engine takes typed
//! [`Input`]s and returns typed [`Action`]s.
//!
//! Where the specification gives work to the vault, the endpoint or the host (the friends mode,
//! the platform inspector, the write token and pools of `MeshHub`, the files in the cache folder),
//! this crate only defines the interface: an [`Action`] or [`Input`] variant, or a flag.

pub mod budget;
pub mod dedupe;
pub mod engine;
pub mod frames;
pub mod gate;
pub mod header;
pub mod hidden;
pub mod host;
pub mod lane;
pub mod limits;
pub mod media;
pub mod names;
pub mod policy;
pub mod store;

/// Re-exported so that the native bridge can pass in the system random source without a second
/// dependency of its own.
pub use rand;

mod lists;
mod reassembly;
mod sender;

pub use engine::{Config, Engine};
pub use host::{
    Action, Clock, FriendsEffects, HideTarget, Input, InspectFacts, InspectResult, LinkId, Notice,
    PostRefusal, Settings, Track,
};

/// A 16-byte flare ID (see [`header::flare_id`]).
pub type FlareId = [u8; 16];
/// A 33-byte serialised libsignal public key, type byte first.
pub type PubKey = [u8; 33];

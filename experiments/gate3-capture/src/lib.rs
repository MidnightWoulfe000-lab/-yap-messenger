//! Gate 3 slice A (review item B7, without the outside review): what a captured phone store, plus
//! every recorded message, reveals at chosen moments.
//!
//! Test harness only. Not linked into the app. Not reviewed. Real libsignal (`257105c`) sessions
//! and sender keys over gate 1's real SQLCipher schema (via gate 2 slice 2's key-state code).
//! Host only: no emulator, phone, audit or independent-review claim.

pub mod attack;
pub mod phone;
pub mod scenario;

pub use attack::{Routes, attack};
pub use phone::*;
pub use scenario::{Kind, Rec, Snap, Who, World, world};

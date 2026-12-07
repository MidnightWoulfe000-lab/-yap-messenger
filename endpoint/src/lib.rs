//! Experimental native endpoint. Never expose a staged result before its
//! containing snapshot has been encrypted and atomically committed by the host.
pub mod attachments;
pub mod backup;
pub mod bytes;
pub mod carrying;
pub mod engine;
pub mod extras;
pub mod labels;
pub mod mesh;
pub mod noise_link;
pub mod offers;
pub mod pair_link;
pub mod pairing;
pub mod pieces;
pub mod seen;
pub mod store;
pub mod vault;
pub mod ygk1;

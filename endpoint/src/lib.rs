//! Experimental native endpoint. Never expose a staged result before its
//! containing snapshot has been encrypted and atomically committed by the host.
pub mod attachments;
pub mod bytes;
pub mod engine;
pub mod noise_link;
pub mod pair_link;
pub mod pairing;
pub mod store;
pub mod vault;
pub mod ygk1;

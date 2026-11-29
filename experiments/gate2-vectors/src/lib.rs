//! Gate 2, slice 1: pure encode/decode/validate code for the byte layouts in
//! group encryption §3.2 and §5a and encrypted pairing §5. Test code only; not linked into
//! the app; not reviewed; not an audit. No storage, clocks or sessions here.
pub mod friend;
pub mod ygk1;
pub mod ygm1;

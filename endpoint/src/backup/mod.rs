//! Profile backup, restore and moving to a new phone: the engine side (stage 2 of
//! `docs/proposals/profile-backup-spec-v1.md`, version 1.3).
//!
//! Everything in this module is pure: no clock, no store, no randomness except where a function
//! is named `generate`, `seal` or `new_*`. The engine operations that use it are in
//! `engine/backup.rs`.
//!
//! * [`code`]: the recovery code (section 5.2) and the key derivations (sections 5.3 and 5.3.1).
//! * [`body`]: the `YBK1` body and its exact, canonical parser (sections 3.2 to 3.4).
//! * [`seal`]: the `YBS1` container (sections 3.5 and 5.3).
//! * [`epoch`]: the device epoch and what a receiver does with a notice's epoch (section 8).
//! * [`notice`]: the `YNP1` new phone notice, kinds 1 to 3 (section 9.2).
//! * [`exchange`]: the friend restoration state machine (section 9.4).
pub mod body;
pub mod code;
pub mod epoch;
pub mod exchange;
pub mod notice;
pub mod seal;

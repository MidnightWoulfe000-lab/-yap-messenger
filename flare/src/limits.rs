//! The one table of limits (specification 1.2, 1.5, 1.7, 1.8, 1.10). All times are milliseconds.

pub const MIN_PHOTO: u32 = 1;
pub const MAX_PHOTO: u32 = 102_400;
pub const MAX_CLIP: u32 = 256_000;
pub const CHUNK_SIZE: usize = 16_384;
pub const MAX_CHUNKS: usize = 16;

pub const OFFER_MAX_ENTRIES: usize = 32;
/// A sender never puts more than this many entries in one offer.
pub const OFFER_SEND_ENTRIES: usize = 2;
pub const OFFER_ENTRY_LEN: usize = 20;
pub const OFFER_FIXED_LEN: usize = 9;

pub const HEADER_LEN: usize = 86;
pub const SIGNATURE_LEN: usize = 64;
pub const PUBKEY_LEN: usize = 33;

/// Wire sizes of the flare frames, used by the gate arithmetic and tests (1.2).
pub const MAX_FLARE_WIRE_BYTES: u64 = 256_404;

pub const SLOTS_PHONE: usize = 4;
pub const SLOTS_LINK: usize = 2;
pub const RESERVED_BYTES_PHONE: u64 = 1_024_000;

pub const HEAD_DEADLINE_MS: u64 = 15_000;
pub const CHUNK_IDLE_MS: u64 = 20_000;
pub const TRANSFER_TOTAL_MS: u64 = 120_000;
pub const STOPPED_GRACE_MS: u64 = 120_000;

pub const STRIKES_TO_CLOSE: usize = 3;
pub const STRIKE_WINDOW_MS: u64 = 60_000;

/// Posted-at checks (1.6). The wall clock is used.
pub const MAX_AGE_MS: u64 = 20 * 60 * 1000;
pub const MAX_FUTURE_MS: u64 = 5 * 60 * 1000;
pub const MAX_CAPTURE_GAP_S: u32 = 120;

/// How long Yap's own copy of a flare is held after receipt (monotonic).
pub const HOLD_MS: u64 = 20 * 60 * 1000;
/// Dedupe retention from creation (monotonic) (1.8).
pub const DEDUPE_RETAIN_MS: u64 = 25 * 60 * 1000;
pub const DEDUPE_CAPACITY: usize = 4_096;

/// Passing-on budget and per-link cap, a minute each (owner, Q11).
pub const BUDGET_PER_MIN: usize = 40;
pub const LINK_CAP_PER_MIN: usize = 40;
/// Phone-wide new-ID quota (1.7).
pub const NEW_ID_QUOTA_PER_MIN: usize = 120;
pub const RATE_WINDOW_MS: u64 = 60_000;
/// Posting limit, nearby (owner).
pub const POSTS_PER_MIN: usize = 2;

pub const FAILED_LIST_MAX: usize = 64;
pub const FORWARD_QUEUE_WAIT_MS: u64 = 60_000;
pub const OFFER_MIN_GAP_MS: u64 = 2_000;
pub const OFFER_ANSWER_WAIT_MS: u64 = 10_000;
pub const PROBE_INTERVAL_MS: u64 = 60_000;
pub const BUSY_BACKOFF_START_MS: u64 = 5_000;
pub const BUSY_BACKOFF_MAX_MS: u64 = 60_000;
pub const BUSY_MAX_ANSWERS: u8 = 3;

pub const CREDITS_PER_LINK: usize = 4;
pub const CREDIT_STALL_MS: u64 = 30_000;
/// The engine's own backlog of control frames for one link (host bug or rogue peer guard).
pub const LINK_OUT_QUEUE_MAX: usize = 64;
pub const MAX_LINKS: usize = 12;

pub const KEY_LIFETIME_MS: u64 = 6 * 60 * 60 * 1000;
pub const HIDDEN_LIFETIME_MS: u64 = 6 * 60 * 60 * 1000;
pub const HIDDEN_MAX: usize = 256;

/// Pacing: after a flare frame that took `t` ms to write, wait `0.43 * t` ms (1.7, 1.11).
pub const PACING_NUM: u64 = 43;
pub const PACING_DEN: u64 = 100;

/// Inspection (section 3).
pub const MAX_INSPECT_DURATION_MS: u32 = 15_500;
pub const INSPECT_DURATION_TOLERANCE_MS: u32 = 500;

/// Largest the store can ever need: 40 flares a minute for 20 minutes at 256,000 bytes (1.8).
pub const STORE_WORST_CASE_BYTES: usize = 204_800_000;

/// Flare gate figures, per 60-second window (1.10).
pub const GATE_LINK_FRAMES: u64 = 800;
pub const GATE_PHONE_FRAMES: u64 = 3_300;
pub const GATE_LINK_BYTES: u64 = 11_534_336;
pub const GATE_PHONE_BYTES: u64 = 33_554_432;

/// The held-media cap: the lower of the worst case and a quarter of the app's heap limit (1.8).
pub fn store_cap_for_heap(heap_limit_bytes: u64) -> usize {
    let quarter = heap_limit_bytes / 4;
    quarter.min(STORE_WORST_CASE_BYTES as u64) as usize
}

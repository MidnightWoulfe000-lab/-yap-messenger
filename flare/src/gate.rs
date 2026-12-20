//! The flare gate (specification 1.10): a per-link and a phone-wide allowance of frames and
//! bytes in 60-second windows, with three verdicts.
//!
//! This is the reference model of the class the host keeps in its new `FlareGate.kt`. It does not
//! replace `FloodGuard.kt`, and message admission never draws on it. It is here so the verdicts and
//! the arithmetic of 1.10 are fixed and tested without the Android side.

use crate::limits::*;
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// This link and the phone-wide allowance both have room.
    Ok,
    /// This link has used its own allowance: the link is closed, the sender is flooding.
    LinkOver,
    /// The link is within its own allowance but all links together have used the phone-wide one.
    /// The link stays open, nothing is blamed on it, the frame is discarded and `Overload(link)`
    /// is reported once.
    SharedOver,
}

#[derive(Clone, Copy, Debug, Default)]
struct Window {
    start: u64,
    frames: u64,
    bytes: u64,
    started: bool,
}

impl Window {
    /// A fixed 60-second window that starts at its first charge.
    fn roll(&mut self, now: u64) {
        if !self.started || now.saturating_sub(self.start) >= RATE_WINDOW_MS {
            *self = Window {
                start: now,
                frames: 0,
                bytes: 0,
                started: true,
            };
        }
    }
}

#[derive(Debug)]
pub struct FlareGate {
    link_frames: u64,
    link_bytes: u64,
    phone_frames: u64,
    phone_bytes: u64,
    links: HashMap<u64, Window>,
    phone: Window,
}

impl Default for FlareGate {
    fn default() -> Self {
        Self::new()
    }
}

impl FlareGate {
    /// The starting values of 1.10.
    pub fn new() -> Self {
        Self::with_limits(
            GATE_LINK_FRAMES,
            GATE_LINK_BYTES,
            GATE_PHONE_FRAMES,
            GATE_PHONE_BYTES,
        )
    }

    pub fn with_limits(
        link_frames: u64,
        link_bytes: u64,
        phone_frames: u64,
        phone_bytes: u64,
    ) -> Self {
        FlareGate {
            link_frames,
            link_bytes,
            phone_frames,
            phone_bytes,
            links: HashMap::new(),
            phone: Window::default(),
        }
    }

    /// Charge one frame of `size` bytes (the length-prefix size) on `link` at `now_mono`.
    pub fn charge(&mut self, link: u64, now_mono: u64, size: u64) -> Verdict {
        let w = self.links.entry(link).or_default();
        w.roll(now_mono);
        w.frames += 1;
        w.bytes += size;
        if w.frames > self.link_frames || w.bytes > self.link_bytes {
            return Verdict::LinkOver;
        }
        self.phone.roll(now_mono);
        if self.phone.frames + 1 > self.phone_frames || self.phone.bytes + size > self.phone_bytes {
            return Verdict::SharedOver;
        }
        self.phone.frames += 1;
        self.phone.bytes += size;
        Verdict::Ok
    }

    /// Forget a closed link's own window. The phone-wide window is not given back.
    pub fn forget(&mut self, link: u64) {
        self.links.remove(&link);
    }
}

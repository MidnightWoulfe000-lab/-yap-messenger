//! The control lane (specification 5.2), as a pure model.
//!
//! The host keeps this structure between the mesh readers and the flare thread. It holds **state,
//! not a history of events**, so it cannot grow with link churn: one record per link handle the
//! engine has not finished with (at most 24: 12 live plus 12 live and not yet consumed), each with
//! an `Overload` flag and at most 4 pending `Written`/`Dropped` reports (one per credit), and one
//! settings record with latched flags that are only ever added to until the engine consumes them.
//! That bounds it at 24 x (1 + 1 + 4) = 144 entries plus the settings record, whatever the churn.
//!
//! The Kotlin host owns the real one. This copy fixes the rules so that they can be tested here.
//! Frames queue behind the control inputs, bounded at 64 frames and 4 MiB.

use crate::host::{Flags, Input, LinkId, Settings, Transport};
use crate::policy::{flags_for_transition, hide_me_now_flags};
use std::collections::{BTreeMap, VecDeque};

pub const MAX_RECORDS: usize = 24;
pub const MAX_REPORTS: usize = 4;
pub const MAX_QUEUED_FRAMES: usize = 64;
pub const MAX_QUEUED_BYTES: usize = 4 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Report {
    Written { millis: u64, ok: bool },
    Dropped,
}

#[derive(Debug)]
struct Record {
    transport: Transport,
    /// The engine has not yet consumed this handle's `LinkUp`.
    up_pending: bool,
    down: bool,
    overload: bool,
    reports: BTreeMap<u64, Report>,
}

#[derive(Debug)]
struct Queued {
    seq: u64,
    link: LinkId,
    frame_type: u8,
    bytes: Vec<u8>,
}

#[derive(Debug)]
pub struct ControlLane {
    seq: u64,
    settings: Settings,
    settings_dirty: bool,
    settings_seq: u64,
    flags: Flags,
    tick: bool,
    records: BTreeMap<LinkId, Record>,
    frames: VecDeque<Queued>,
    frame_bytes: usize,
}

impl ControlLane {
    pub fn new(initial: Settings) -> Self {
        ControlLane {
            seq: 0,
            settings: initial,
            settings_dirty: false,
            settings_seq: 0,
            flags: Flags::NONE,
            tick: false,
            records: BTreeMap::new(),
            frames: VecDeque::new(),
            frame_bytes: 0,
        }
    }

    fn next_seq(&mut self) -> u64 {
        self.seq += 1;
        self.seq
    }

    /// Number of link records held.
    pub fn record_count(&self) -> usize {
        self.records.len()
    }

    /// Records plus overload flags plus reports plus the settings record: the "entries" bound.
    pub fn entry_count(&self) -> usize {
        self.records
            .values()
            .map(|r| 1 + usize::from(r.overload) + r.reports.len())
            .sum::<usize>()
            + usize::from(self.settings_dirty)
    }

    pub fn queued_frames(&self) -> usize {
        self.frames.len()
    }

    /// The latest value is kept and the latched flags the transition implies are merged in,
    /// whether or not nearby or friends mode was active at the time.
    pub fn set_settings(&mut self, next: Settings) {
        self.flags |= flags_for_transition(&self.settings, &next);
        self.settings = next;
        self.settings_dirty = true;
        self.settings_seq = self.next_seq();
    }

    /// "Hide me now": everything cleared in both modes, and `flare_on` stored off.
    pub fn hide_me_now(&mut self) {
        self.flags |= hide_me_now_flags();
        self.settings.flare_on = false;
        self.settings_dirty = true;
        self.settings_seq = self.next_seq();
    }

    pub fn tick(&mut self) {
        self.tick = true;
    }

    pub fn link_up(&mut self, link: LinkId, transport: Transport) {
        self.records.entry(link).or_insert(Record {
            transport,
            up_pending: true,
            down: false,
            overload: false,
            reports: BTreeMap::new(),
        });
    }

    /// A handle that goes up and down before the engine consumed its `LinkUp` is deleted outright,
    /// with its queued frames and reports.
    pub fn link_down(&mut self, link: LinkId) {
        let Some(rec) = self.records.get_mut(&link) else {
            return;
        };
        if rec.up_pending {
            self.records.remove(&link);
        } else {
            rec.down = true;
            rec.reports.clear();
        }
        self.remove_frames(link);
    }

    fn remove_frames(&mut self, link: LinkId) {
        let mut kept = VecDeque::with_capacity(self.frames.len());
        for f in self.frames.drain(..) {
            if f.link == link {
                self.frame_bytes -= f.bytes.len();
            } else {
                kept.push_back(f);
            }
        }
        self.frames = kept;
    }

    pub fn overload(&mut self, link: LinkId) {
        if let Some(r) = self.records.get_mut(&link) {
            r.overload = true;
        }
    }

    /// At most 4 pending reports a link, one per credit; a report for an unknown or closed handle
    /// is ignored.
    pub fn written(&mut self, link: LinkId, frame: u64, millis: u64, ok: bool) {
        self.report(link, frame, Report::Written { millis, ok });
    }

    pub fn dropped(&mut self, link: LinkId, frame: u64) {
        self.report(link, frame, Report::Dropped);
    }

    fn report(&mut self, link: LinkId, frame: u64, r: Report) {
        if let Some(rec) = self.records.get_mut(&link)
            && !rec.down
            && (rec.reports.len() < MAX_REPORTS || rec.reports.contains_key(&frame))
        {
            rec.reports.insert(frame, r);
        }
    }

    /// Queue a flare frame behind the control inputs. If it does not fit (64 frames or 4 MiB), it
    /// is dropped and the link's `Overload` flag is set, so an overflowing queue cannot hide the
    /// report that it overflowed. Returns whether it was queued.
    pub fn frame(&mut self, link: LinkId, frame_type: u8, bytes: Vec<u8>) -> bool {
        if !self.records.get(&link).is_some_and(|r| !r.down) {
            return false;
        }
        if self.frames.len() >= MAX_QUEUED_FRAMES
            || self.frame_bytes + bytes.len() > MAX_QUEUED_BYTES
        {
            self.overload(link);
            return false;
        }
        let seq = self.next_seq();
        self.frame_bytes += bytes.len();
        self.frames.push_back(Queued {
            seq,
            link,
            frame_type,
            bytes,
        });
        true
    }

    /// What the engine consumes next, in order: the settings record (flags applied first by the
    /// engine), link ups, reports, overloads, link downs, the tick, then the frames. When the
    /// settings record carries `CLEAR_NEARBY`, every queued frame numbered before it is discarded
    /// (it is all being cleared anyway).
    pub fn drain(&mut self) -> Vec<Input> {
        let mut out = Vec::new();
        if self.settings_dirty {
            if self.flags.contains(Flags::CLEAR_NEARBY) {
                let cutoff = self.settings_seq;
                let mut kept = VecDeque::new();
                for f in self.frames.drain(..) {
                    if f.seq < cutoff {
                        self.frame_bytes -= f.bytes.len();
                    } else {
                        kept.push_back(f);
                    }
                }
                self.frames = kept;
            }
            out.push(Input::Settings {
                settings: self.settings,
                flags: std::mem::take(&mut self.flags),
            });
            self.settings_dirty = false;
        }
        for (link, rec) in self.records.iter_mut() {
            if rec.up_pending {
                out.push(Input::LinkUp {
                    link: *link,
                    transport: rec.transport,
                });
                rec.up_pending = false;
            }
        }
        for (link, rec) in self.records.iter_mut() {
            for (frame, r) in std::mem::take(&mut rec.reports) {
                out.push(match r {
                    Report::Written { millis, ok } => Input::Written {
                        link: *link,
                        frame,
                        millis,
                        ok,
                    },
                    Report::Dropped => Input::Dropped { link: *link, frame },
                });
            }
            if std::mem::take(&mut rec.overload) {
                out.push(Input::Overload { link: *link });
            }
        }
        let down: Vec<LinkId> = self
            .records
            .iter()
            .filter(|(_, r)| r.down)
            .map(|(l, _)| *l)
            .collect();
        for l in down {
            out.push(Input::LinkDown { link: l });
            self.records.remove(&l);
        }
        if std::mem::take(&mut self.tick) {
            out.push(Input::Tick);
        }
        for f in self.frames.drain(..) {
            out.push(Input::Frame {
                link: f.link,
                frame_type: f.frame_type,
                bytes: f.bytes,
            });
        }
        self.frame_bytes = 0;
        out
    }
}

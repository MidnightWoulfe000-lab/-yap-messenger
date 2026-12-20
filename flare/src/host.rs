//! The host contract (specification 5.2): typed inputs, typed actions, the clock, credits,
//! cancellation and stale-result tags.
//!
//! One thread in the host, the flare thread, makes every call, so the engine needs no locks and
//! every step in 1.5 is atomic. All buffers are bounded as in 1.10.

use crate::frames::OfferId;
use crate::hidden::HiddenList;
use crate::{FlareId, PubKey};

/// A link handle issued by the host. Never reused. 1 to 12 live at a time.
pub type LinkId = u64;

/// Every input carries the time. `mono_ms` (`SystemClock.elapsedRealtime()`) is the only time used
/// for deadlines, rates, retention and the 6-hour key. `wall_ms` (`System.currentTimeMillis()`) is
/// used only to judge `posted at` and `captured at`, to stamp own posts, and for the saved
/// hidden-poster list after a reboot.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Clock {
    pub mono_ms: u64,
    pub wall_ms: u64,
}

/// The four independent switches (1.9). `allowed = flare_on and not enhanced`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    /// The user's stored Flare on/off choice. Default on.
    pub flare_on: bool,
    /// Enhanced security. Overrides `flare_on` without changing it.
    pub enhanced: bool,
    /// The existing "nearby messaging" switch.
    pub nearby_on: bool,
    /// The existing "messages over the internet" setting (friends mode).
    pub internet_on: bool,
}

impl Settings {
    pub fn allowed(&self) -> bool {
        self.flare_on && !self.enhanced
    }
    pub fn nearby_active(&self) -> bool {
        self.allowed() && self.nearby_on
    }
    pub fn friends_active(&self) -> bool {
        self.allowed() && self.internet_on
    }
}

impl Default for Settings {
    /// Flare is on by default (owner, Q4). Nothing else is on until the host says so.
    fn default() -> Self {
        Settings {
            flare_on: true,
            enhanced: false,
            nearby_on: false,
            internet_on: false,
        }
    }
}

/// The set of latched flags (5.2, "Control lane"). Only ever added to until the engine consumes
/// them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Flags(pub u8);

impl Flags {
    pub const CLEAR_NEARBY: Flags = Flags(1);
    pub const CANCEL_FRIENDS_SENDS: Flags = Flags(2);
    pub const HIDE_FRIENDS: Flags = Flags(4);
    pub const DELETE_FRIENDS: Flags = Flags(8);
    pub const CLEAR_HIDDEN_LIST: Flags = Flags(16);
    pub const NEW_SESSION: Flags = Flags(32);
    pub const NONE: Flags = Flags(0);
    pub const ALL_CLEARING: Flags = Flags(1 | 2 | 8 | 16 | 32);

    pub fn contains(self, other: Flags) -> bool {
        self.0 & other.0 == other.0
    }
    pub fn is_empty(self) -> bool {
        self.0 == 0
    }
}

impl std::ops::BitOr for Flags {
    type Output = Flags;
    fn bitor(self, rhs: Flags) -> Flags {
        Flags(self.0 | rhs.0)
    }
}

impl std::ops::BitOrAssign for Flags {
    fn bitor_assign(&mut self, rhs: Flags) {
        self.0 |= rhs.0;
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Transport {
    Bluetooth,
    Wifi,
    WifiAware,
    WifiDirect,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HideTarget {
    /// "Hide this flare": delete its media, keep its dedupe entry as hidden.
    Flare(FlareId),
    /// "Hide this poster": lasts 6 hours from the hide.
    Poster(PubKey),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Track {
    Avc,
    Hevc,
    Aac,
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mime {
    Webp,
    Jpeg,
    Other,
}

/// The typed facts the host's platform inspection reports (section 3, step 2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InspectFacts {
    /// Photos only.
    pub mime: Option<Mime>,
    pub width: u32,
    pub height: u32,
    /// Clips only.
    pub duration_ms: u32,
    pub tracks: Vec<Track>,
    pub location: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InspectResult {
    Facts(InspectFacts),
    /// The platform call failed or its 3-second deadline passed.
    Failed,
    /// The host's inspector is paused (two wedged threads): the request was not run.
    Paused,
}

/// What `Post` asks for. The media is already re-encoded by the host's capture code.
#[derive(Clone, Debug)]
pub struct PostRequest {
    /// Echoed back in `Posted` or `PostRefused`.
    pub post_ref: u64,
    pub clip: bool,
    pub jpeg: bool,
    pub media: Vec<u8>,
    pub width: u16,
    pub height: u16,
    pub duration_ms: u16,
    pub captured_at_s: u32,
}

#[derive(Clone, Debug)]
pub enum Input {
    Settings {
        settings: Settings,
        flags: Flags,
    },
    HideMeNow,
    LinkUp {
        link: LinkId,
        transport: Transport,
    },
    LinkDown {
        link: LinkId,
    },
    /// `bytes` is the payload (after the type byte).
    Frame {
        link: LinkId,
        frame_type: u8,
        bytes: Vec<u8>,
    },
    Overload {
        link: LinkId,
    },
    Written {
        link: LinkId,
        frame: u64,
        millis: u64,
        ok: bool,
    },
    Dropped {
        link: LinkId,
        frame: u64,
    },
    Tick,
    Post(PostRequest),
    Inspected {
        session: u64,
        op: u64,
        flare: FlareId,
        result: InspectResult,
    },
    InspectorPaused(bool),
    Hide(HideTarget),
    /// The stored hidden-poster list, sent once at start before `Settings`.
    HiddenLoad(HiddenList),
    /// The viewer could not decode the flare.
    Reject {
        session: u64,
        flare: FlareId,
    },
    /// The host has dropped its cache copy, cache file and player view.
    Release {
        flare: FlareId,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CloseReason {
    /// A payload length not allowed for its type.
    Framing,
    /// Three strikes within 60 seconds.
    Strikes,
    /// A frame's credit did not come back for 30 seconds.
    CreditStall,
    /// The engine's own backlog for the link overflowed.
    Backlog,
}

/// What a `Notice` tells the screen. The specification names the two kinds and nothing more:
/// `Hidden` follows a hide, `Enhanced` says Enhanced security has switched Flare off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Notice {
    Hidden,
    Enhanced,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PostRefusal {
    NotActive,
    InspectorPaused,
    RateLimit,
    ClockRange,
    CaptureTooOld,
    BadHeader,
    BadMedia,
    NoSlot,
    TableFull,
    InspectionFailed,
}

/// What the engine asks of the friends-mode vault, which this crate does not build. They follow
/// the latched flags and the table of 1.9 exactly; the endpoint turns them into its own work.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FriendsEffects {
    pub cancel_sends: bool,
    pub delete_held: bool,
    pub hide_held: bool,
    /// Flares hidden by an earlier switch-off are shown again (those not yet expired).
    pub show_again: bool,
    /// Friends mode is active after this step.
    pub active: bool,
}

impl FriendsEffects {
    pub fn any(&self) -> bool {
        self.cancel_sends || self.delete_held || self.hide_held || self.show_again
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    /// Queue one frame (type byte then payload). Costs one credit. `tag` is the offer and entry
    /// for a flare data frame, so `CancelEntry` can find it.
    Send {
        link: LinkId,
        frame_id: u64,
        tag: Option<(OfferId, u8)>,
        frame: Vec<u8>,
    },
    /// Remove the queued frames for this entry; each is reported `Dropped`.
    CancelEntry {
        link: LinkId,
        offer: OfferId,
        entry: u8,
    },
    /// Remove every queued frame of the link; each is reported `Dropped`.
    Cancel {
        link: LinkId,
    },
    Close {
        link: LinkId,
        reason: CloseReason,
    },
    Inspect {
        session: u64,
        op: u64,
        flare: FlareId,
        media: Vec<u8>,
    },
    /// A new item for the feed.
    Deliver {
        flare: FlareId,
        own: bool,
    },
    /// The host must drop its cache copy, cache file and any player view, and answer `Release`.
    Delete {
        flare: FlareId,
    },
    Notice(Notice),
    /// The new session number.
    Session(u64),
    /// The whole hidden-poster list, at most 256 entries, after every change.
    HiddenSave(HiddenList),
    Friends(FriendsEffects),
    Posted {
        post_ref: u64,
        flare: FlareId,
    },
    PostRefused {
        post_ref: u64,
        reason: PostRefusal,
    },
}

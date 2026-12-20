//! The switch policy of specification 1.9, as a pure function of the old and new settings.
//!
//! The effects follow the table row by row. They are the same whether the changes arrive one at a
//! time or merged into one record with latched flags (5.2): the flags carry the clearing that a
//! merged "off then on" would otherwise lose.

use crate::host::{Flags, FriendsEffects, Settings};

/// Flags a transition from `prev` to `next` sets by itself. A host or [`crate::lane::ControlLane`]
/// may add more (a merged intermediate transition), never remove any.
pub fn flags_for_transition(prev: &Settings, next: &Settings) -> Flags {
    let mut f = Flags::NONE;
    // Flare switched off by the user: nearby cleared, friends sends cancelled, held flares hidden.
    if prev.flare_on && !next.flare_on {
        f |= Flags::CLEAR_NEARBY | Flags::CANCEL_FRIENDS_SENDS | Flags::HIDE_FRIENDS;
        f |= Flags::NEW_SESSION;
    }
    // Enhanced security on: as "Hide me now" except flare_on is left alone.
    if !prev.enhanced && next.enhanced {
        f |= Flags::ALL_CLEARING;
    }
    // The nearby switch ends nearby mode only.
    if prev.nearby_on && !next.nearby_on {
        f |= Flags::CLEAR_NEARBY | Flags::NEW_SESSION;
    }
    f
}

/// Flags for "Hide me now" (everything cleared in both modes).
pub fn hide_me_now_flags() -> Flags {
    Flags::ALL_CLEARING
}

/// What happens to the friends side for these flags and this change of value.
pub fn friends_effects(prev: &Settings, next: &Settings, flags: Flags) -> FriendsEffects {
    let delete = flags.contains(Flags::DELETE_FRIENDS);
    let hide = flags.contains(Flags::HIDE_FRIENDS);
    FriendsEffects {
        cancel_sends: flags.contains(Flags::CANCEL_FRIENDS_SENDS),
        delete_held: delete,
        hide_held: hide && !delete,
        // Shown again when the user switches Flare back on (or a merged off-then-on). Deletion
        // wins over hiding for one flare and nothing deleted is restored, so after a delete there
        // is nothing left to show. Enhanced security going off restores nothing.
        show_again: next.friends_active() && !delete && (hide || (!prev.flare_on && next.flare_on)),
        active: next.friends_active(),
    }
}

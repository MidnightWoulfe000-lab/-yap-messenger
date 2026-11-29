//! Checks on a founding event (`Genesis`, group encryption §5a).
//!
//! `validate` is what the log needs to accept a founding event on its own.
//! `check_continuity` is the extra check for a temporary group, which needs the
//! original group's states and so cannot run inside the new log.

use crate::event::{Body, Origin, MAX_PARENTS};
use crate::state::GroupState;
use crate::{Error, Event, GroupId, Result};

/// Signature, size and consistency rules for a `Genesis`, judged without any
/// other group's log.
pub(crate) fn validate(event: &Event, group: GroupId) -> Result<()> {
    let Body::Genesis {
        settings,
        second,
        origin,
        ..
    } = &event.body
    else {
        return Err(Error::BadRoot);
    };
    if second.group != group || !second.verify() || second.candidate == event.author {
        return Err(Error::Malformed("bad second founder"));
    }
    match origin {
        // Owner decision, 29 November 2026: an ordinary group may not start as
        // a collective. It becomes one later by the existing switch.
        Origin::Ordinary => {
            if settings.rejection_review {
                return Err(Error::Malformed(
                    "an ordinary group cannot start as a collective",
                ));
            }
        }
        Origin::Temporary {
            original_group,
            offer_id,
            heads,
            second_accept,
        } => {
            if !(1..=MAX_PARENTS).contains(&heads.len()) {
                return Err(Error::Malformed("bad offered-heads count"));
            }
            if *original_group == group {
                return Err(Error::Malformed("original group is the new group"));
            }
            if second_accept.author != second.candidate || !second_accept.verify_signature() {
                return Err(Error::Malformed("bad second founder's acceptance"));
            }
            let Body::AcceptOffer {
                temporary_group,
                original_group: accepted_original,
                settings: accepted_settings,
                offer_id: accepted_offer,
                catch_up_bundle,
                fallback_inbox_key,
                ..
            } = &second_accept.body
            else {
                return Err(Error::Malformed("embedded event is not an acceptance"));
            };
            if *temporary_group != group
                || accepted_original != original_group
                || accepted_offer != offer_id
                || accepted_settings != settings
                || catch_up_bundle != &second.catch_up_bundle
                || fallback_inbox_key != &second.fallback_inbox_key
            {
                return Err(Error::Malformed("acceptance does not match the founding"));
            }
        }
    }
    Ok(())
}

/// The temporary group's continuity checks (group §5a, twentieth review A3):
/// the second founder's admitting event named in the acceptance must equal the
/// one derived at the offered heads **and** in the checker's own current state
/// of the original group, and the author's must be the same at both. Both must
/// be active at both. `at_heads` comes from `Log::state_at_heads`.
pub fn check_continuity(
    genesis: &Event,
    at_heads: &GroupState,
    current: &GroupState,
) -> Result<()> {
    let Body::Genesis {
        second,
        origin: Origin::Temporary { second_accept, .. },
        ..
    } = &genesis.body
    else {
        return Err(Error::Malformed("not a temporary founding event"));
    };
    let Body::AcceptOffer {
        admitting_event, ..
    } = &second_accept.body
    else {
        return Err(Error::Malformed("embedded event is not an acceptance"));
    };
    let joined = |state: &GroupState, key| {
        state
            .members
            .get(key)
            .filter(|_| state.is_active(key))
            .map(|m| m.joined_at)
    };
    let (author, candidate) = (&genesis.author, &second.candidate);
    let a = joined(at_heads, author);
    let b = joined(at_heads, candidate);
    if a.is_none() || b.is_none() {
        return Err(Error::Malformed(
            "a founder is not active at the offered heads",
        ));
    }
    if a != joined(current, author) || b != joined(current, candidate) {
        return Err(Error::Malformed("a founder's admission has changed"));
    }
    if b != Some(*admitting_event) {
        return Err(Error::Malformed("admitting event does not match"));
    }
    Ok(())
}

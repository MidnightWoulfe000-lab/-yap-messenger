//! Gate 6 slice C: test-side phones and relays for the group items of review B13.
//! Everything here is a stand-in written from the text: no libsignal sessions, no
//! radios, no wire envelope, no labels. Working time is passed in by the test
//! (milliseconds on one shared stopwatch); nothing reads a clock.

use yap_groups::{AgedItem, DeviceKey, Identity, Log, MemberKey, ScrambleCommand, ScrambleGuard};

pub const HOUR: u64 = 3_600_000;
pub const DAY: u64 = 24 * HOUR;

pub fn device_of(m: MemberKey) -> DeviceKey {
    DeviceKey(m.0)
}

/// A command parked on a phone: its signed hops and the working time it arrived.
#[derive(Clone)]
pub struct Parked {
    pub command: ScrambleCommand,
    pub aged: AgedItem,
    pub arrived: u64,
}

/// A group member's phone, as far as B13 needs it.
pub struct Phone {
    pub me: Identity,
    pub log: Log,
    pub guard: ScrambleGuard,
    pub parked: Vec<Parked>,
}

impl Phone {
    pub fn new(me: Identity, log: Log) -> Self {
        let guard = ScrambleGuard::new(device_of(me.key()), me.key(), None);
        Self {
            me,
            log,
            guard,
            parked: vec![],
        }
    }

    /// Stop and start: the log and parked commands are stored; the guard's
    /// in-memory "already handled" list is not (see the open question).
    pub fn restart(&mut self) {
        self.guard = ScrambleGuard::new(device_of(self.me.key()), self.me.key(), None);
    }

    pub fn park(&mut self, command: ScrambleCommand, aged: AgedItem, now: u64) {
        self.parked.push(Parked {
            command,
            aged,
            arrived: now,
        });
    }

    /// Judges a parked command at working time `now`: verified age (member hops
    /// only, by this phone's own log) plus the time it has been held here.
    pub fn judge(&mut self, index: usize, now: u64) -> yap_groups::Decision {
        let p = self.parked[index].clone();
        let state = self.log.state().expect("state");
        let carried = p
            .aged
            .verified_age_ms(|k| state.is_active(k))
            .expect("hops verify");
        let age = carried + now.saturating_sub(p.arrived);
        self.guard.handle(&p.command, age, now, Some(&state))
    }
}

/// A relay (any phone that holds an item for a while and passes it on).
pub struct Relay {
    pub who: Identity,
}

impl Relay {
    /// Adds this relay's hop for the time it held the item.
    pub fn pass(&self, item: &AgedItem, held_ms: u64) -> AgedItem {
        let mut next = item.clone();
        next.add_hop(&self.who, held_ms).expect("hop");
        next
    }
}

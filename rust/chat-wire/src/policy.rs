//! A PUBLIC ROOM'S POLICY ON CHAIN: the record the service keeps for a
//! room (its table 13), the bounded log of its changes, and what a device
//! reads from it FOR A RECORD'S OWN DATE.
//!
//! A room's lines and notes are never on chain; each device judges them
//! (`chat_core::room`). The judge is handed the room's settings and the
//! writer's rights AS THEY WERE WHEN THE LINE OR THE NOTE IS DATED, so
//! that a device that comes a year later judges a line as the devices
//! did that were there. So the chain keeps, beside what is in force now,
//! a log of what changed and when.
//!
//! THE LOG IS BOUNDED: the newest [`POLICY_LOG`] changes. When one more
//! comes the oldest is folded into the base (what stood at the time the
//! log reaches back to), and that time moves up to the folded change.
//! WHAT IS DATED BEFORE THAT TIME COULD NOT BE CHECKED ([`Read::BeyondReach`]):
//! the caller refuses it as history. Never a guess, and never "unknown
//! means held": a seat that the log no longer shows was not held, as far
//! as anybody can read. So 64 changes by a room's administrators cut
//! devices that come later off from older history: an act of the room's
//! government.
//!
//! ONE LOG, ONE REACH, for the settings and for the seats together. A
//! note is never dated before the line it speaks of (the held room
//! refuses one that is), so a delete that the log does not reach never
//! leaves its line showing: the line is dated no later, and is not
//! reached either.
//!
//! THE LOG HOLDS ONLY WHAT HISTORY READS: admins-only, the wait, the
//! timer, the effort of the work, and the seats (who held which rights).
//! THE INTERVAL OF THE WRITERS' RATE IS IN NO LOG: no history is ever
//! judged by it, and it is the setting turned most often. A change that
//! changes nothing takes no place either.
//!
//! The rule is here once, as pure functions: the service applies a change
//! with them and a device reads with them. Nothing here reads a chain or
//! a clock.

use crate::limits::MAX_ADMINS;
use crate::Account;
use psio::{PsszPack, PsszUnpack, ToPsszSchema};

/// The changes a room's log holds: the newest this many.
pub const POLICY_LOG: usize = 64;
/// Every right there is: what an administrator holds. (The chain keeps a
/// room's administrators and no separate rights.)
pub const EVERY_RIGHT: u32 = u32::MAX;
/// The longest wait after joining a room asks for, in seconds: 30 days.
pub const MAX_WAIT_S: u32 = 30 * 24 * 3600;
/// The longest interval of the writers' rate, in milliseconds: an hour.
/// (The judge holds a longer one to this.)
pub const MAX_EVERY_MS: u32 = 3_600_000;
/// The most effort a room asks of a line's work: so many leading zero
/// bits of the work's digest. 0: no work is asked.
pub const MAX_EFFORT: u32 = 40;
/// The most bytes of a packed [`Policy`].
pub const MAX_POLICY: usize = 4096;

/// What a line is judged by, beside its writer's standing.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PsszPack, PsszUnpack, ToPsszSchema)]
pub struct Settings {
    /// Only administrators write lines.
    pub admins_only: bool,
    /// How long after joining an account writes nothing, in seconds.
    pub wait_s: u32,
    /// The room's timer in seconds: a line ends that long after its date.
    /// 0: off.
    pub timer_s: u32,
    /// The effort of the work asked of a line; 0: none.
    pub effort: u32,
}

/// An account's seat: the rights it holds as an administrator of the
/// room. 0: none (in a change: the seat is taken away).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PsszPack, PsszUnpack, ToPsszSchema)]
pub struct Seat {
    pub account: Account,
    pub rights: u32,
}

/// What one entry of the log changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PsszPack, PsszUnpack, ToPsszSchema)]
pub enum Change {
    /// The settings in force from then on.
    Settings(Settings),
    /// A seat given, changed, or taken away.
    Seat(Seat),
}

/// One change, and the time from which it holds, in milliseconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PsszPack, PsszUnpack, ToPsszSchema)]
pub struct Entry {
    pub at_ms: u64,
    pub what: Change,
}

/// A room's policy as the chain keeps it.
#[derive(Debug, Clone, Default, PartialEq, Eq, PsszPack, PsszUnpack, ToPsszSchema)]
pub struct Policy {
    /// The time the log reaches back to, in milliseconds: what is dated
    /// before it could not be checked.
    pub since_ms: u64,
    /// What stood at that time: the settings, and the seats.
    pub base: Settings,
    #[psio(max = 16)]
    pub seats: Vec<Seat>,
    /// The changes since, the oldest first: at most `POLICY_LOG`.
    #[psio(max = 64)]
    pub log: Vec<Entry>,
    /// The interval of the writers' rate in force NOW, in milliseconds;
    /// 0: the room says none, and the second holds. In no log.
    pub every_ms: u32,
}

/// What stood at a time: the settings, and the rights an account held.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stood {
    pub settings: Settings,
    /// 0: it held no seat then.
    pub rights: u32,
}

/// What the log says of a time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Read {
    Stood(Stood),
    /// Dated before the log reaches: it could not be checked. Whoever
    /// reads this refuses the record as history.
    BeyondReach,
}

/// Why a change is not made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    /// A wait over `MAX_WAIT_S`, an effort over `MAX_EFFORT` or an
    /// interval over `MAX_EVERY_MS`.
    OverBound,
    /// One seat more than a room has (`MAX_ADMINS`).
    Full,
}

impl Policy {
    /// The policy of a room made at `at_ms` by `creator`: everybody
    /// writes at once, lines do not end, no work, the second; and the
    /// creator holds the one seat.
    pub fn new(at_ms: u64, creator: Account) -> Policy {
        Policy {
            since_ms: at_ms,
            seats: vec![Seat {
                account: creator,
                rights: EVERY_RIGHT,
            }],
            ..Policy::default()
        }
    }

    fn apply(settings: &mut Settings, seats: &mut Vec<Seat>, what: &Change) {
        match *what {
            Change::Settings(next) => *settings = next,
            Change::Seat(seat) => {
                seats.retain(|held| held.account != seat.account);
                if seat.rights != 0 {
                    seats.push(seat);
                }
            }
        }
    }

    /// What is in force now: the settings, and the seats (at most
    /// `MAX_ADMINS`).
    pub fn now(&self) -> (Settings, Vec<Seat>) {
        let (mut settings, mut seats) = (self.base, self.seats.clone());
        for entry in &self.log {
            Policy::apply(&mut settings, &mut seats, &entry.what);
        }
        (settings, seats)
    }

    /// A change takes its place, dated `at_ms` and never before the
    /// change before it; of a full log the oldest is folded into the base.
    fn log(&mut self, at_ms: u64, what: Change) {
        let last = self.log.last().map_or(self.since_ms, |entry| entry.at_ms);
        self.log.push(Entry {
            at_ms: at_ms.max(last),
            what,
        });
        while self.log.len() > POLICY_LOG {
            let oldest = self.log.remove(0);
            Policy::apply(&mut self.base, &mut self.seats, &oldest.what);
            self.since_ms = oldest.at_ms;
        }
    }

    /// The settings are these from `at_ms` on. Whether anything changed:
    /// settings that are in force already take no place in the log.
    pub fn set(&mut self, at_ms: u64, settings: Settings) -> Result<bool, Refused> {
        if settings.wait_s > MAX_WAIT_S || settings.effort > MAX_EFFORT {
            return Err(Refused::OverBound);
        }
        if self.now().0 == settings {
            return Ok(false);
        }
        self.log(at_ms, Change::Settings(settings));
        Ok(true)
    }

    /// The interval of the writers' rate is this from now on. It takes no
    /// place in the log, however often it is turned.
    pub fn set_every(&mut self, every_ms: u32) -> Result<bool, Refused> {
        if every_ms > MAX_EVERY_MS {
            return Err(Refused::OverBound);
        }
        let changed = self.every_ms != every_ms;
        self.every_ms = every_ms;
        Ok(changed)
    }

    /// `account` holds these rights from `at_ms` on (0: its seat is taken
    /// away). Whether anything changed.
    pub fn seat(&mut self, at_ms: u64, account: Account, rights: u32) -> Result<bool, Refused> {
        let seats = self.now().1;
        let held = seats.iter().find(|seat| seat.account == account);
        if held.map_or(0, |seat| seat.rights) == rights {
            return Ok(false);
        }
        if held.is_none() && seats.len() >= MAX_ADMINS {
            return Err(Refused::Full);
        }
        self.log(at_ms, Change::Seat(Seat { account, rights }));
        Ok(true)
    }

    /// WHAT STOOD AT `at_ms`, for a record of `account` dated then: the
    /// settings in force and the rights the account held, by every change
    /// dated at or before it. Dated before the log reaches: it could not
    /// be checked.
    pub fn at(&self, account: Account, at_ms: u64) -> Read {
        if at_ms < self.since_ms {
            return Read::BeyondReach;
        }
        let (mut settings, mut seats) = (self.base, self.seats.clone());
        for entry in self.log.iter().take_while(|entry| entry.at_ms <= at_ms) {
            Policy::apply(&mut settings, &mut seats, &entry.what);
        }
        let held = seats.iter().find(|seat| seat.account == account);
        Read::Stood(Stood {
            settings,
            rights: held.map_or(0, |seat| seat.rights),
        })
    }

    /// The packed record, for the chain's row.
    pub fn pack(&self) -> Vec<u8> {
        psio::to_pssz(self)
    }

    /// The record of a row's bytes; none: they are no policy.
    pub fn unpack(bytes: &[u8]) -> Option<Policy> {
        if bytes.len() > MAX_POLICY {
            return None;
        }
        let policy: Policy = psio::from_pssz(bytes).ok()?;
        let in_order = policy.log.windows(2).all(|pair| pair[0].at_ms <= pair[1].at_ms);
        let after = policy.log.first().map_or(true, |first| first.at_ms >= policy.since_ms);
        (in_order && after).then_some(policy)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MADE: u64 = 1_700_000_000_000;
    const S: u64 = 1000;
    const OWNER: Account = 1;
    const ALICE: Account = 2;

    fn settings(admins_only: bool, wait_s: u32, timer_s: u32, effort: u32) -> Settings {
        Settings {
            admins_only,
            wait_s,
            timer_s,
            effort,
        }
    }

    fn stood(settings: Settings, rights: u32) -> Read {
        Read::Stood(Stood { settings, rights })
    }

    #[test]
    fn a_change_holds_from_its_own_time_on_and_what_was_before_it_is_still_read() {
        let mut policy = Policy::new(MADE, OWNER);
        let open = Settings::default();
        let closed = settings(true, 60, 3600, 0);
        assert_eq!(policy.set(MADE + 10 * S, closed), Ok(true));
        assert_eq!(policy.set(MADE + 20 * S, open), Ok(true));
        assert_eq!(
            [
                policy.at(ALICE, MADE),
                policy.at(ALICE, MADE + 10 * S - 1),
                policy.at(ALICE, MADE + 10 * S),
                policy.at(ALICE, MADE + 20 * S - 1),
                policy.at(ALICE, MADE + 20 * S),
                policy.at(ALICE, u64::MAX),
            ],
            [
                stood(open, 0),
                stood(open, 0),
                stood(closed, 0),
                stood(closed, 0),
                stood(open, 0),
                stood(open, 0),
            ]
        );
        assert_eq!(policy.now().0, open);
        // Before the room was made nothing can be checked.
        assert_eq!(policy.at(ALICE, MADE - 1), Read::BeyondReach);
        // Settings that are in force already take no place; nor does a time that runs back move anything
        // before the change before it.
        assert_eq!((policy.set(MADE + 30 * S, open), policy.log.len()), (Ok(false), 2));
        assert_eq!(policy.set(MADE + 5 * S, closed), Ok(true));
        assert_eq!(policy.log[2].at_ms, MADE + 20 * S);
        // What a room may not ask.
        let over = [settings(false, MAX_WAIT_S + 1, 0, 0), settings(false, 0, 0, MAX_EFFORT + 1)];
        for settings in over {
            assert_eq!(policy.set(MADE + 40 * S, settings), Err(Refused::OverBound));
        }
        assert_eq!(policy.set(MADE + 40 * S, settings(false, MAX_WAIT_S, u32::MAX, MAX_EFFORT)), Ok(true));
    }

    /// The interval is the setting turned most often, and no history is
    /// judged by it. (Were it a change like the others, a hundred turns
    /// of it would push every other change out of the log, and nothing
    /// written before them could be checked.)
    #[test]
    fn the_interval_alone_takes_no_place_in_the_log_and_the_effort_takes_one() {
        let mut policy = Policy::new(MADE, OWNER);
        let timed = settings(false, 0, 3600, 0);
        assert_eq!(policy.set(MADE + S, timed), Ok(true));
        let before = policy.clone();
        // A HUNDRED CHANGES of the interval alone: the log is as it was, and a line dated before them is
        // still judged, by the settings of its own date.
        for n in 1..=100u32 {
            assert_eq!(policy.set_every(n * 1000), Ok(true));
        }
        assert_eq!((policy.every_ms, policy.set_every(100_000)), (100_000, Ok(false)));
        assert_eq!((&policy.log, policy.since_ms), (&before.log, before.since_ms));
        assert_eq!(
            [policy.at(ALICE, MADE), policy.at(ALICE, MADE + S)],
            [stood(Settings::default(), 0), stood(timed, 0)]
        );
        // ONE CHANGE of the effort takes one place.
        let worked = Settings { effort: 12, ..timed };
        assert_eq!(policy.set(MADE + 200 * S, worked), Ok(true));
        assert_eq!(policy.log.len(), before.log.len() + 1);
        assert_eq!(
            [policy.at(ALICE, MADE + 200 * S - 1), policy.at(ALICE, MADE + 200 * S)],
            [stood(timed, 0), stood(worked, 0)]
        );
        // An interval over an hour is refused, and an hour is taken.
        assert_eq!(policy.set_every(MAX_EVERY_MS + 1), Err(Refused::OverBound));
        assert_eq!(policy.set_every(MAX_EVERY_MS), Ok(true));
    }

    /// A right is read at the record's own date: what an administrator
    /// did stands for a device that comes after the seat was taken away.
    /// (Read "now", a delete by an account whose seat was taken away
    /// later would be refused by every device that comes after, and the
    /// line it took back would show there again.)
    #[test]
    fn a_seat_is_read_at_the_records_own_date() {
        let mut policy = Policy::new(MADE, OWNER);
        assert_eq!(policy.seat(MADE + 10 * S, ALICE, EVERY_RIGHT), Ok(true));
        assert_eq!(policy.seat(MADE + 20 * S, ALICE, 0), Ok(true));
        let open = Settings::default();
        assert_eq!(
            [
                policy.at(ALICE, MADE + 10 * S - 1),
                policy.at(ALICE, MADE + 10 * S),
                policy.at(ALICE, MADE + 20 * S - 1),
                policy.at(ALICE, MADE + 20 * S),
                // The owner's seat is from the room's first moment, and still held.
                policy.at(OWNER, MADE),
                policy.at(OWNER, MADE + 30 * S),
            ],
            [
                stood(open, 0),
                stood(open, EVERY_RIGHT),
                stood(open, EVERY_RIGHT),
                stood(open, 0),
                stood(open, EVERY_RIGHT),
                stood(open, EVERY_RIGHT),
            ]
        );
        // A seat as it is takes no place; a seventeenth seat is refused; rights that change take one.
        assert_eq!((policy.seat(MADE + 30 * S, ALICE, 0), policy.log.len()), (Ok(false), 2));
        assert_eq!(policy.seat(MADE + 30 * S, OWNER, EVERY_RIGHT), Ok(false));
        for account in 100..115 {
            assert_eq!(policy.seat(MADE + 30 * S, account, EVERY_RIGHT), Ok(true));
        }
        assert_eq!(policy.now().1.len(), MAX_ADMINS);
        assert_eq!(policy.seat(MADE + 30 * S, ALICE, EVERY_RIGHT), Err(Refused::Full));
        assert_eq!(policy.seat(MADE + 31 * S, 100, 2), Ok(true));
        assert_eq!(policy.at(100, MADE + 31 * S), stood(open, 2));
    }

    /// The log is bounded, and what it no longer reaches could not be
    /// checked: never "unknown means held".
    #[test]
    fn what_is_dated_before_the_log_reaches_could_not_be_checked() {
        let mut policy = Policy::new(MADE, OWNER);
        // Alice holds a seat for a while, in a room where only administrators write.
        let closed = settings(true, 0, 0, 0);
        policy.set(MADE + S, closed).unwrap();
        policy.seat(MADE + 2 * S, ALICE, EVERY_RIGHT).unwrap();
        policy.seat(MADE + 3 * S, ALICE, 0).unwrap();
        // While the log reaches her time, a note of hers dated into it is read with her rights, and so is a
        // line where only administrators write.
        assert_eq!(policy.at(ALICE, MADE + 2 * S), stood(closed, EVERY_RIGHT));
        // 64 MORE CHANGES: the timer, turned up a second each.
        for n in 1..=POLICY_LOG as u64 {
            let next = Settings { timer_s: n as u32, ..closed };
            assert_eq!(policy.set(MADE + (3 + n) * S, next), Ok(true));
        }
        // THE LOG HOLDS 64 and reaches back to the last change it folded: the taking away of her seat.
        assert_eq!((policy.log.len(), policy.since_ms), (POLICY_LOG, MADE + 3 * S));
        assert_eq!(policy.at(ALICE, MADE + 3 * S), stood(closed, 0));
        // HER NOTE AND HER LINE dated into her time in the seat: could not be checked. Not "she held it",
        // not "she did not": the caller refuses both as history.
        assert_eq!(policy.at(ALICE, MADE + 2 * S), Read::BeyondReach);
        assert_eq!(policy.at(ALICE, MADE + 3 * S - 1), Read::BeyondReach);
        // And the owner's, who holds the seat still: the same answer, for the same date.
        assert_eq!(policy.at(OWNER, MADE + 2 * S), Read::BeyondReach);
        assert_eq!(policy.at(OWNER, MADE + 3 * S), stood(closed, EVERY_RIGHT));
        // A NOTE IS NEVER OLDER THAN ITS LINE, so a delete that the log does not reach never leaves its line
        // showing: whatever is dated at or before a date that could not be checked could not be checked
        // either.
        let mut reached = false;
        for at in (MADE - S..=MADE + 70 * S).step_by(250) {
            let known = policy.at(ALICE, at) != Read::BeyondReach;
            assert!(known || !reached, "{at}");
            reached |= known;
        }
        assert!(reached);
    }

    /// The bounded log says, of every date it reaches, what the whole
    /// history says.
    #[test]
    fn from_its_reach_on_the_bounded_log_says_what_the_whole_history_says() {
        // The whole history, kept beside it: every change, never folded.
        let mut whole: Vec<Entry> = vec![];
        let mut policy = Policy::new(MADE, OWNER);
        let mut draw = 0x2545_f491_4f6c_dd1du64;
        let mut next = |below: u64| {
            draw ^= draw << 13;
            draw ^= draw >> 7;
            draw ^= draw << 17;
            draw % below
        };
        let mut at = MADE;
        for _ in 0..400 {
            at += next(3) * S;
            let before = policy.log.last().copied();
            let changed = if next(2) == 0 {
                let settings = settings(next(2) == 0, next(3) as u32, next(3) as u32, next(2) as u32);
                policy.set(at, settings)
            } else {
                policy.seat(at, 10 + next(20), [0, 2, EVERY_RIGHT][next(3) as usize])
            };
            if changed == Ok(true) {
                whole.push(*policy.log.last().unwrap());
            } else {
                assert_eq!(policy.log.last().copied(), before);
            }
            assert!(policy.log.len() <= POLICY_LOG && policy.seats.len() <= MAX_ADMINS);
            assert!(policy.pack().len() <= MAX_POLICY);
            assert_eq!(Policy::unpack(&policy.pack()), Some(policy.clone()));
        }
        assert!(whole.len() > 2 * POLICY_LOG && policy.since_ms > MADE);
        let history = |account: Account, at_ms: u64| {
            let (mut settings, mut seats) = (Settings::default(), Policy::new(MADE, OWNER).seats);
            for entry in whole.iter().filter(|entry| entry.at_ms <= at_ms) {
                Policy::apply(&mut settings, &mut seats, &entry.what);
            }
            let rights = seats.iter().find(|seat| seat.account == account).map_or(0, |seat| seat.rights);
            stood(settings, rights)
        };
        for at_ms in (MADE..=at + S).step_by(500) {
            for account in [OWNER, 10, 17, 29] {
                let read = policy.at(account, at_ms);
                if at_ms < policy.since_ms {
                    assert_eq!(read, Read::BeyondReach, "{at_ms}");
                } else {
                    assert_eq!(read, history(account, at_ms), "{account} at {at_ms}");
                }
            }
        }
    }

    #[test]
    fn a_full_policy_packs_within_its_bound_and_bytes_that_are_none_are_refused() {
        let mut policy = Policy::new(MADE, OWNER);
        for account in 100..115 {
            policy.seat(MADE, account, EVERY_RIGHT).unwrap();
        }
        for n in 0..2 * POLICY_LOG as u64 {
            policy.set(u64::MAX - n, settings(n % 2 == 0, MAX_WAIT_S, u32::MAX, MAX_EFFORT)).unwrap();
        }
        policy.set_every(MAX_EVERY_MS).unwrap();
        assert_eq!((policy.seats.len(), policy.log.len()), (MAX_ADMINS, POLICY_LOG));
        let packed = policy.pack();
        println!("POLICY-BYTES {}", packed.len());
        assert!(packed.len() <= MAX_POLICY, "{}", packed.len());
        assert_eq!(Policy::unpack(&packed), Some(policy.clone()));
        // Bytes that are no policy; and a log out of order is none either.
        assert_eq!(Policy::unpack(&packed[..packed.len() - 1]), None);
        assert_eq!(Policy::unpack(&vec![0; MAX_POLICY + 1]), None);
        let mut turned = policy.clone();
        turned.log.swap(0, 63);
        turned.log[0].at_ms = MADE + 9;
        turned.log[63].at_ms = MADE + 5;
        assert_eq!(Policy::unpack(&turned.pack()), None);
    }
}

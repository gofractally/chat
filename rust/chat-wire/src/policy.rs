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
//! HOW FAR THE LOG REACHES BACK before its newest change, where it does
//! not reach the room's making: EIGHT DAYS AT THE LEAST WHEREVER NO SEAT
//! ENDS, AND TWO DAYS AT THE LEAST WHATEVER IS DONE. Two rules hold the
//! eight days:
//! - ONE CALL TAKES ONE PLACE. A change of the seats is one entry that
//!   holds THE SEATS AFTER IT, all of them ([`Change::Seats`]), however
//!   many it gives and takes: sixteen seats changed at once are one
//!   place, not sixteen.
//! - A CHANGE THAT WOULD TAKE A PLACE IS REFUSED WHERE
//!   [`POLICY_PLACES_A_DAY`] PLACES WERE TAKEN IN THE 24 HOURS BEFORE IT
//!   ([`Refused::TooOften`]). So any nine changes that are counted so
//!   lie a day apart at the least, and a log of 64 of them reaches back
//!   eight days (to the change that was folded last).
//!
//! Two changes are never refused so, and each ends a seat: with them a
//! day can hold more than eight entries, and the two days are what is
//! left (below).
//!
//! OF THOSE PLACES, AN ADMINISTRATOR THAT IS NOT THE ROOM'S CREATOR TAKES
//! ONE ONLY WHERE FEWER THAN [`POLICY_PLACES_OF_OTHERS`] WERE TAKEN: the
//! rest are the creator's alone ([`By`]). Without that, one administrator
//! could take every place of every day by its own changes, and the
//! creator could change no setting and seat nobody. THE PLACES ARE
//! COUNTED WHOEVER TOOK THEM: an administrator is refused once four were
//! taken in the 24 hours before its call, though the creator took them
//! all.
//!
//! WHAT ONLY ENDS SEATS IS NEVER REFUSED FOR THAT COUNT. Two changes do:
//! - AN ADMINISTRATOR'S OWN LEAVING ([`Policy::leave`]): whoever wants
//!   out of a room's government gets out, on the day it asks.
//! - A CHANGE BY THE CREATOR THAT ONLY TAKES SEATS AWAY
//!   ([`Policy::set_seats`]): one that ends at least one seat, seats no
//!   account and adds to no seat's rights. THE CREATOR CAN ALWAYS TAKE A
//!   SEAT AWAY, whatever was done in the room that day. (Its change that
//!   also seats somebody or adds a right is counted and refused like any
//!   other; so is another administrator's that takes a seat away.)
//!
//! Each is a change like any other (one entry, the seats after it) and
//! COUNTS AMONG THE PLACES TAKEN for every change asked after it.
//!
//! WHAT THAT COSTS, said plainly. A day can hold more than eight
//! entries. A counted change is at most the eighth entry of any 24 hours
//! it lies in; every entry after the eighth ends a seat, and no seat is
//! given but by a counted change. A room has sixteen seats, and the
//! creator's is ended by no call of the service (this rule does not know
//! which seat that is: with it ended too there would be one entry more).
//! So AT MOST 23 ENTRIES IN ANY 24 HOURS, whoever acts together: eight,
//! and one end for each of the fifteen other seats. The log of 64 so
//! reaches back two days at the least, where the seats are filled and
//! emptied day after day; eight days wherever no seat ends.
//!
//! AND WHAT THE CREATOR LOSES. Entries take the creator's places whoever
//! made them, the others' leavings among them: where eight entries or
//! more lie in the 24 hours before, the creator's changes of the
//! SETTINGS and its SEATINGS WAIT UNTIL FEWER THAN EIGHT LIE IN THE 24
//! HOURS BEFORE THE CALL. One administrator can so spend the creator's
//! day (it seats seven with one change, and the seven leave). The
//! creator keeps that from being done again by taking the seats away,
//! which it is never refused; AND ITS OWN TAKING IS ONE OF THE ENTRIES
//! THAT LIE THERE, so the wait is no shorter for it but longer. (With
//! eight there it ends when the oldest is a day old; after a taking
//! nine lie there, and it ends when the second of them is.) A seat
//! that ended is given again only by a change that is counted: no
//! leaving is undone by the one that left.
//!
//! ONE LOG, ONE REACH, for the settings and for the seats together. A
//! note is never dated before the line it speaks of (the held room
//! refuses one that is), so a delete that the log does not reach never
//! leaves its line showing: the line is dated no later, and is not
//! reached either.
//!
//! THE LOG HOLDS ONLY WHAT HISTORY READS: admins-only, the wait, the
//! timer, the effort of the work, and the seats (who held which rights).
//! THE INTERVAL OF THE WRITERS' RATE IS IN NO LOG: it is read as it is
//! now for a record of whatever date (a device holds what comes as
//! history to the interval in force when it comes, by the records' own
//! dates), and it is the setting turned most often. It takes no place
//! and is never refused as too often. A change that changes nothing
//! takes no place either.
//!
//! The rule is here once, as pure functions: the service applies a change
//! with them and a device reads with them. Nothing here reads a chain or
//! a clock.

use crate::limits::MAX_ADMINS;
use crate::Account;
use psio::{JsonText, PsszPack, PsszUnpack, PsszView, ToPsszSchema};

/// The changes a room's log holds: the newest this many.
pub const POLICY_LOG: usize = 64;
/// The entries of the 24 hours before it with which a counted change
/// is refused: a change of the settings, or one of the seats that is
/// not only an end of seats, takes a place only where fewer than this
/// lie there. NOT THE MOST ENTRIES OF A DAY: what only ends seats is
/// never refused, and a day can hold 23 (the module).
pub const POLICY_PLACES_A_DAY: usize = 8;
/// Of them, the places taken by administrators that are not the room's
/// creator: such a one takes a place only where fewer than this were
/// taken in the 24 hours before.
pub const POLICY_PLACES_OF_OTHERS: usize = 4;
/// Those 24 hours, in milliseconds.
pub const POLICY_DAY_MS: u64 = 24 * 3600 * 1000;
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
/// The most bytes of a packed [`Policy`]: sixteen seats, and 64 changes
/// that may each hold sixteen seats (15,554 bytes as it is packed now).
pub const MAX_POLICY: usize = 16 * 1024;

/// What a line is judged by, beside its writer's standing.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PsszPack, PsszUnpack, PsszView, ToPsszSchema, JsonText,
)]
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
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PsszPack, PsszUnpack, PsszView, ToPsszSchema, JsonText,
)]
pub struct Seat {
    pub account: Account,
    pub rights: u32,
}

/// The seats of a room, all of them: at most `MAX_ADMINS`, each account
/// once, none with no rights, in the order of the accounts.
#[derive(Debug, Clone, Default, PartialEq, Eq, PsszPack, PsszUnpack, PsszView, ToPsszSchema, JsonText)]
pub struct Seats {
    #[psio(max = 16)]
    pub seats: Vec<Seat>,
}

/// What one entry of the log changed.
#[derive(Debug, Clone, PartialEq, Eq, PsszPack, PsszUnpack, PsszView, ToPsszSchema, JsonText)]
pub enum Change {
    /// The settings in force from then on.
    Settings(Settings),
    /// THE SEATS FROM THEN ON, all of them: one call that gives and takes
    /// many seats is one change.
    Seats(Seats),
}

/// One change, and the time from which it holds, in milliseconds.
#[derive(Debug, Clone, PartialEq, Eq, PsszPack, PsszUnpack, PsszView, ToPsszSchema, JsonText)]
pub struct Entry {
    pub at_ms: u64,
    pub what: Change,
}

/// Who asks for a change that takes a place in the log.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum By {
    /// The room's creator.
    Creator,
    /// Another of its administrators.
    Admin,
}

/// A room's policy as the chain keeps it: a typed member of the row of
/// the service's table 13, so that a query of the table shows these
/// members and the service's schema holds this record.
#[derive(Debug, Clone, Default, PartialEq, Eq, PsszPack, PsszUnpack, PsszView, ToPsszSchema, JsonText)]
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
    /// More seats than a room has (`MAX_ADMINS`).
    Full,
    /// It would take a place in the log, and as many places were taken
    /// in the 24 hours before it as may be, whoever took them:
    /// `POLICY_PLACES_A_DAY`, or `POLICY_PLACES_OF_OTHERS` where the one
    /// that asks is not the room's creator. (Never said of an
    /// administrator's own leaving, nor of the creator's change that
    /// only takes seats away.)
    TooOften,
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
        match what {
            Change::Settings(next) => *settings = *next,
            Change::Seats(next) => seats.clone_from(&next.seats),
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

    /// Whether `by` may take one more place at `at_ms`: fewer were taken
    /// in the 24 hours before it than `by` may take there.
    fn place(&self, at_ms: u64, by: By) -> Result<(), Refused> {
        let recent = |entry: &&Entry| entry.at_ms.saturating_add(POLICY_DAY_MS) > at_ms;
        let taken = self.log.iter().filter(recent).count();
        let most = match by {
            By::Creator => POLICY_PLACES_A_DAY,
            By::Admin => POLICY_PLACES_OF_OTHERS,
        };
        match taken < most {
            true => Ok(()),
            false => Err(Refused::TooOften),
        }
    }

    /// The settings are these from `at_ms` on, by `by`'s wish. Whether
    /// anything changed: settings that are in force already take no place
    /// in the log, and are never refused as too often.
    pub fn set(&mut self, at_ms: u64, settings: Settings, by: By) -> Result<bool, Refused> {
        if settings.wait_s > MAX_WAIT_S || settings.effort > MAX_EFFORT {
            return Err(Refused::OverBound);
        }
        if self.now().0 == settings {
            return Ok(false);
        }
        self.place(at_ms, by)?;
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

    /// Whether a change of the seats from `held` to `next` ONLY TAKES
    /// SEATS AWAY: it ends at least one seat, seats no account that held
    /// none, and adds no right to a seat that stays. (A seat that stays
    /// may hold fewer rights after it. A change that ends no seat is not
    /// one of these, whatever it does to the rights: each change that is
    /// never refused ends a seat, and so a day's entries are bounded by
    /// the seats there are.)
    fn only_takes(held: &[Seat], next: &[Seat]) -> bool {
        let rights = |seats: &[Seat], account: Account| {
            let seat = seats.iter().find(|seat| seat.account == account);
            seat.map_or(0, |seat| seat.rights)
        };
        let ends = held.iter().any(|seat| rights(next, seat.account) == 0);
        let adds = next.iter().any(|seat| seat.rights & !rights(held, seat.account) != 0);
        ends && !adds
    }

    /// THE SEATS ARE THESE from `at_ms` on, by `by`'s wish: all of them,
    /// each account's rights (one named with no rights holds no seat; of
    /// an account named twice the first naming holds). ONE CHANGE, however
    /// many seats it gives and takes: its entry holds the seats after it.
    /// Whether anything changed: seats that are held already take no
    /// place, and are never refused as too often.
    ///
    /// A CHANGE BY THE CREATOR THAT ONLY TAKES SEATS AWAY IS NEVER
    /// REFUSED AS TOO OFTEN, whatever was taken in the 24 hours before:
    /// one that ends at least one seat, seats nobody and adds to no
    /// seat's rights. Its entry counts among the places taken for
    /// whatever is asked after it, like a leaving's. Every other change
    /// of the seats is counted: the creator's that seats an account or
    /// adds a right (though it takes a seat away as well), and whatever
    /// another administrator asks.
    pub fn set_seats(&mut self, at_ms: u64, seats: &[Seat], by: By) -> Result<bool, Refused> {
        let mut next: Vec<Seat> = vec![];
        for seat in seats {
            if seat.rights != 0 && !next.iter().any(|named| named.account == seat.account) {
                next.push(*seat);
            }
        }
        next.sort_by_key(|seat| seat.account);
        if next.len() > MAX_ADMINS {
            return Err(Refused::Full);
        }
        let mut held = self.now().1;
        held.sort_by_key(|seat| seat.account);
        if held == next {
            return Ok(false);
        }
        if !(by == By::Creator && Policy::only_takes(&held, &next)) {
            self.place(at_ms, by)?;
        }
        self.log(at_ms, Change::Seats(Seats { seats: next }));
        Ok(true)
    }

    /// AN ADMINISTRATOR LEAVES THE ROOM BY ITS OWN ACT: the seat of
    /// `account` ends at `at_ms`. One change, whose entry holds the
    /// seats after it, AND NEVER REFUSED AS TOO OFTEN, whatever was
    /// taken in the 24 hours before: the day's count holds nobody in a
    /// seat. (Its entry counts among the places taken, for whatever is
    /// asked after it: the module.) Whether anything changed: an account
    /// that holds no seat leaves none, and takes no place.
    pub fn leave(&mut self, at_ms: u64, account: Account) -> bool {
        let mut seats = self.now().1;
        let held = seats.len();
        seats.retain(|seat| seat.account != account);
        if seats.len() == held {
            return false;
        }
        seats.sort_by_key(|seat| seat.account);
        self.log(at_ms, Change::Seats(Seats { seats }));
        true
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

    /// THE TIME OF THE NEWEST CHANGE THIS LOG HOLDS, in milliseconds;
    /// with none, the time the log reaches back to. From it on, what is
    /// read for a date ([`Policy::at`]) is what stands now
    /// ([`Policy::now`]): a record that its writer made by what stands
    /// now is read so where it is dated no earlier.
    pub fn changed_ms(&self) -> u64 {
        self.log.last().map_or(self.since_ms, |entry| entry.at_ms)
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
    use By::{Admin, Creator};

    const MADE: u64 = 1_700_000_000_000;
    const S: u64 = 1000;
    /// Three hours: changes this far apart are never too often.
    const H3: u64 = 3 * 3600 * S;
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

    /// The creator gives `account` these rights at `at_ms` (0: takes its
    /// seat away): the seats as they are, but for that one.
    fn seat(policy: &mut Policy, at_ms: u64, account: Account, rights: u32) -> Result<bool, Refused> {
        let mut seats = policy.now().1;
        seats.retain(|seat| seat.account != account);
        seats.push(Seat { account, rights });
        policy.set_seats(at_ms, &seats, Creator)
    }

    /// The owner and these accounts, each with every right.
    fn seated(accounts: std::ops::Range<Account>) -> Vec<Seat> {
        let all = std::iter::once(OWNER).chain(accounts);
        all.map(|account| Seat {
            account,
            rights: EVERY_RIGHT,
        })
        .collect()
    }

    #[test]
    fn a_change_holds_from_its_own_time_on_and_what_was_before_it_is_still_read() {
        let mut policy = Policy::new(MADE, OWNER);
        let open = Settings::default();
        let closed = settings(true, 60, 3600, 0);
        assert_eq!(policy.set(MADE + 10 * S, closed, Creator), Ok(true));
        assert_eq!(policy.set(MADE + 20 * S, open, Creator), Ok(true));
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
        assert_eq!((policy.set(MADE + 30 * S, open, Creator), policy.log.len()), (Ok(false), 2));
        assert_eq!(policy.set(MADE + 5 * S, closed, Creator), Ok(true));
        assert_eq!(policy.log[2].at_ms, MADE + 20 * S);
        // What a room may not ask.
        let over = [settings(false, MAX_WAIT_S + 1, 0, 0), settings(false, 0, 0, MAX_EFFORT + 1)];
        for settings in over {
            assert_eq!(policy.set(MADE + 40 * S, settings, Creator), Err(Refused::OverBound));
        }
        let most = settings(false, MAX_WAIT_S, u32::MAX, MAX_EFFORT);
        assert_eq!(policy.set(MADE + 40 * S, most, Creator), Ok(true));
    }

    /// The interval is the setting turned most often, and it is read as
    /// it is now for a record of whatever date. (Were it a change like
    /// the others, a hundred turns of it would push every other change
    /// out of the log, and nothing written before them could be
    /// checked.)
    #[test]
    fn the_interval_alone_takes_no_place_in_the_log_and_the_effort_takes_one() {
        let mut policy = Policy::new(MADE, OWNER);
        let timed = settings(false, 0, 3600, 0);
        assert_eq!(policy.set(MADE + S, timed, Creator), Ok(true));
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
        assert_eq!(policy.set(MADE + 200 * S, worked, Creator), Ok(true));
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
        assert_eq!(seat(&mut policy, MADE + 10 * S, ALICE, EVERY_RIGHT), Ok(true));
        assert_eq!(seat(&mut policy, MADE + 20 * S, ALICE, 0), Ok(true));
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
        // A seat as it is takes no place; rights that change take one.
        assert_eq!((seat(&mut policy, MADE + 30 * S, ALICE, 0), policy.log.len()), (Ok(false), 2));
        assert_eq!(seat(&mut policy, MADE + 30 * S, OWNER, EVERY_RIGHT), Ok(false));
        assert_eq!(seat(&mut policy, MADE + 31 * S, ALICE, 2), Ok(true));
        assert_eq!(
            [policy.at(ALICE, MADE + 31 * S - 1), policy.at(ALICE, MADE + 31 * S)],
            [stood(open, 0), stood(open, 2)]
        );
    }

    /// THE TIME OF THE NEWEST CHANGE is where the reading of a date turns
    /// into the reading of now: the room's making, until a change took a
    /// place. A change that changes nothing does not move it, nor does
    /// the interval of the rate, nor the folding of a full log.
    #[test]
    fn from_the_newest_change_on_what_is_read_for_a_date_is_what_stands_now() {
        const PIN: u32 = 16;
        let mut policy = Policy::new(MADE, OWNER);
        // No change yet: the room's making.
        assert_eq!(policy.changed_ms(), MADE);
        assert_eq!(seat(&mut policy, MADE + H3, ALICE, PIN), Ok(true));
        assert_eq!(policy.changed_ms(), MADE + H3);
        // A change that changes nothing is none, and the interval of the rate is in no log.
        assert_eq!(seat(&mut policy, MADE + 2 * H3, ALICE, PIN), Ok(false));
        assert_eq!(policy.set_every(5000), Ok(true));
        assert_eq!(policy.changed_ms(), MADE + H3);
        let waits = settings(true, 600, 0, 0);
        assert_eq!(policy.set(MADE + 3 * H3, waits, Creator), Ok(true));
        let newest = policy.changed_ms();
        assert_eq!(newest, MADE + 3 * H3);
        // IT IS WHERE THE READING OF A DATE TURNS INTO THE READING OF NOW: a record dated then is read by what
        // stands now, and one dated a millisecond before by what stood before.
        assert_eq!(policy.now().0, waits);
        assert_eq!(policy.at(ALICE, newest), stood(waits, PIN));
        assert_eq!(policy.at(ALICE, newest - 1), stood(settings(false, 0, 0, 0), PIN));
        // A full log folds its oldest changes into the base: the newest change is the newest still.
        for n in 0..POLICY_LOG as u64 + 3 {
            let at = MADE + (4 + n) * H3;
            assert_eq!(policy.set(at, settings(false, n as u32, 0, 0), Creator), Ok(true));
            assert_eq!(policy.changed_ms(), at);
        }
        assert!(policy.since_ms > MADE);
    }

    /// ONE CALL TAKES ONE PLACE. Fifteen seats given at once are one
    /// change, and so are fifteen taken away and fifteen others given:
    /// the entry holds the seats after it. (Once each seat given or taken
    /// was an entry: one call that changed sixteen took a quarter of the
    /// log, and four of them cut off everything written before.)
    #[test]
    fn one_change_of_the_seats_is_one_place_however_many_seats_it_changes() {
        let mut policy = Policy::new(MADE, OWNER);
        assert_eq!(policy.set_seats(MADE + S, &seated(100..115), Creator), Ok(true));
        assert_eq!(policy.set_seats(MADE + 2 * S, &seated(200..215), Creator), Ok(true));
        assert_eq!((policy.log.len(), policy.now().1.len()), (2, MAX_ADMINS));
        let open = Settings::default();
        assert_eq!(
            [
                policy.at(100, MADE + S - 1),
                policy.at(100, MADE + S),
                policy.at(100, MADE + 2 * S),
                policy.at(214, MADE + 2 * S - 1),
                policy.at(214, MADE + 2 * S),
                policy.at(OWNER, MADE + 2 * S),
            ],
            [
                stood(open, 0),
                stood(open, EVERY_RIGHT),
                stood(open, 0),
                stood(open, 0),
                stood(open, EVERY_RIGHT),
                stood(open, EVERY_RIGHT),
            ]
        );
        // The same seats in another order, with one named a second time and one named with no rights:
        // nothing changes, and no place is taken.
        let mut again = seated(200..215);
        again.reverse();
        again.push(Seat {
            account: 200,
            rights: 2,
        });
        again.push(Seat {
            account: 999,
            rights: 0,
        });
        assert_eq!((policy.set_seats(MADE + 3 * S, &again, Creator), policy.log.len()), (Ok(false), 2));
        // A seventeenth seat is refused.
        assert_eq!(policy.set_seats(MADE + 3 * S, &seated(200..216), Creator), Err(Refused::Full));
        assert_eq!(policy.log.len(), 2);
    }

    /// A NINTH CHANGE IN 24 HOURS IS REFUSED, of the settings and of the
    /// seats alike, until the first of the eight is 24 hours old. What
    /// changes nothing is no change, and the interval takes no place and
    /// is never refused.
    #[test]
    fn a_change_is_refused_where_eight_places_were_taken_in_the_24_hours_before() {
        let mut policy = Policy::new(MADE, OWNER);
        let timed = |n: u32| settings(false, 0, n, 0);
        let hour = 3600 * S;
        for n in 1..=8u32 {
            assert_eq!(policy.set(MADE + n as u64 * hour, timed(n), Creator), Ok(true), "{n}");
        }
        let before = policy.clone();
        let at = MADE + 9 * hour;
        assert_eq!(policy.set(at, timed(9), Creator), Err(Refused::TooOften));
        assert_eq!(seat(&mut policy, at, ALICE, EVERY_RIGHT), Err(Refused::TooOften));
        assert_eq!(policy, before);
        assert_eq!(policy.set(at, timed(8), Creator), Ok(false));
        assert_eq!(seat(&mut policy, at, OWNER, EVERY_RIGHT), Ok(false));
        assert_eq!((policy.set_every(5000), policy.log.len()), (Ok(true), 8));
        // The first of the eight was made an hour after the room. 24 hours after it, to the millisecond,
        // one place is free, and one only.
        let free = MADE + hour + POLICY_DAY_MS;
        assert_eq!(policy.set(free - 1, timed(9), Creator), Err(Refused::TooOften));
        assert_eq!(policy.set(free, timed(9), Creator), Ok(true));
        assert_eq!(policy.set(free, timed(10), Creator), Err(Refused::TooOften));
    }

    /// HALF THE PLACES ARE THE CREATOR'S ALONE. An administrator that is
    /// not the creator takes a place only where fewer than four were
    /// taken in the 24 hours before; the creator where fewer than eight.
    /// So an administrator that changes the room as often as it is let
    /// leaves the creator places for its own changes of the settings
    /// and its seatings. (With one count for all, it could take every
    /// place of every day by its own changes. Its seat it keeps either
    /// way only as long as the creator lets it: the creator's taking is
    /// never refused, whatever was taken.)
    #[test]
    fn an_administrator_that_is_not_the_creator_leaves_the_creator_its_places() {
        let mut policy = Policy::new(MADE, OWNER);
        assert_eq!(seat(&mut policy, MADE, ALICE, EVERY_RIGHT), Ok(true));
        let timed = |n: u32| settings(false, 0, n, 0);
        // Alice changes the settings as often as she is let: the three places that are left of the four.
        let took: Vec<Result<bool, Refused>> = (1..=8u32)
            .map(|n| policy.set(MADE + n as u64 * S, timed(n), Admin))
            .collect();
        assert_eq!(took[..3], [Ok(true); 3]);
        assert_eq!(took[3..], [Err(Refused::TooOften); 5]);
        // Her seats changes are refused the same.
        let more = seated(100..101);
        assert_eq!(policy.set_seats(MADE + 9 * S, &more, Admin), Err(Refused::TooOften));
        // THE CREATOR takes her seat away all the same, and has three places left after that.
        assert_eq!(seat(&mut policy, MADE + 10 * S, ALICE, 0), Ok(true));
        assert_eq!(policy.at(ALICE, MADE + 10 * S), stood(timed(3), 0));
        let took: Vec<Result<bool, Refused>> = (11..=14u32)
            .map(|n| policy.set(MADE + n as u64 * S, timed(n), Creator))
            .collect();
        assert_eq!(took, [Ok(true), Ok(true), Ok(true), Err(Refused::TooOften)]);
    }

    /// AN ADMINISTRATOR THAT WAS REFUSED HAS A PLACE AGAIN WHEN FEWER THAN
    /// FOUR WERE TAKEN IN THE 24 HOURS BEFORE ITS CALL: 24 hours after
    /// the fourth newest change, to the millisecond, and one place only.
    /// AND WHOEVER ASKS AS THE CREATOR has what is left of the eight,
    /// whoever took the others, and who asks as another administrator
    /// is refused beside it. (This rule hands no room over and knows no
    /// creator: it is told who asks, [`By`]. That the service asks as
    /// the creator for the account that is the room's creator NOW, also
    /// after a room was handed over, is the service's to hold, in its
    /// own tests.)
    #[test]
    fn an_administrator_has_a_place_again_at_24_hours_and_who_asks_as_the_creator_has_what_is_left_of_the_eight() {
        let mut policy = Policy::new(MADE, OWNER);
        let timed = |n: u32| settings(false, 0, n, 0);
        let hour = 3600 * S;
        // Four places an hour apart: the creator seats alice, and she turns the timer three times.
        assert_eq!(seat(&mut policy, MADE + hour, ALICE, EVERY_RIGHT), Ok(true));
        for n in 2..=4u32 {
            assert_eq!(policy.set(MADE + n as u64 * hour, timed(n), Admin), Ok(true), "{n}");
        }
        // She is refused until the first of the four is 24 hours old, and then has one place.
        let free = MADE + hour + POLICY_DAY_MS;
        assert_eq!(policy.set(free - 1, timed(5), Admin), Err(Refused::TooOften));
        assert_eq!(policy.set(free, timed(5), Admin), Ok(true));
        assert_eq!(policy.set(free, timed(6), Admin), Err(Refused::TooOften));
        assert_eq!(policy.set(free + hour - 1, timed(6), Admin), Err(Refused::TooOften));
        // ASKED AS THE CREATOR (as the service asks for her once the room is handed over to her). Four places
        // were taken in these 24 hours, all of them hers: as the creator she has the four that are left, and
        // no more.
        let took: Vec<Result<bool, Refused>> = (7..=11u32)
            .map(|n| policy.set(free + u64::from(n), timed(n), Creator))
            .collect();
        assert_eq!(took, [Ok(true), Ok(true), Ok(true), Ok(true), Err(Refused::TooOften)]);
        // Who asks as any other administrator is refused beside that (as who was the creator is, then).
        assert_eq!(policy.set(free + 20, timed(20), Admin), Err(Refused::TooOften));
        assert_eq!(policy.log.len(), 9);
    }

    /// AN ADMINISTRATOR'S OWN LEAVING IS NEVER REFUSED BY THE DAY'S COUNT.
    /// Its seat ends whatever was taken in the 24 hours before; the
    /// entry counts among the places taken for what is asked after it;
    /// and an account with no seat leaves none.
    #[test]
    fn an_administrators_own_leaving_ends_its_seat_whatever_was_taken_that_day() {
        const BOB: Account = 3;
        let mut policy = Policy::new(MADE, OWNER);
        let timed = |n: u32| settings(false, 0, n, 0);
        // The creator seats alice and bob (one place) and turns the timer seven times: eight places.
        assert_eq!(policy.set_seats(MADE + S, &seated(ALICE..BOB + 1), Creator), Ok(true));
        for n in 2..=8u32 {
            assert_eq!(policy.set(MADE + u64::from(n) * S, timed(n), Creator), Ok(true), "{n}");
        }
        let at = MADE + 9 * S;
        // No counted change is made now, by anybody: not of the settings, not a seating, and not another
        // administrator's that takes alice's seat away.
        assert_eq!(policy.set(at, timed(9), Creator), Err(Refused::TooOften));
        assert_eq!(policy.set(at, timed(9), Admin), Err(Refused::TooOften));
        assert_eq!(seat(&mut policy, at, 99, EVERY_RIGHT), Err(Refused::TooOften));
        assert_eq!(policy.set_seats(at, &seated(BOB..BOB + 1), Admin), Err(Refused::TooOften));
        // ALICE LEAVES all the same: her seat ends at that time, bob's and the creator's stand.
        assert!(policy.leave(at, ALICE));
        let rights = |policy: &Policy, account: Account, at_ms: u64| match policy.at(account, at_ms) {
            Read::Stood(stood) => stood.rights,
            Read::BeyondReach => panic!("the log reaches that"),
        };
        assert_eq!(
            [rights(&policy, ALICE, at - 1), rights(&policy, ALICE, at), rights(&policy, BOB, at)],
            [EVERY_RIGHT, 0, EVERY_RIGHT]
        );
        assert_eq!((policy.log.len(), policy.changed_ms(), policy.now().1), (9, at, seated(BOB..BOB + 1)));
        // An account that holds no seat leaves none: nothing changes, and no place is taken.
        let before = policy.clone();
        assert!(!policy.leave(at + S, ALICE) && !policy.leave(at + S, 99));
        assert_eq!(policy, before);
        // BOB LEAVES TOO, though nine places were taken in these 24 hours.
        assert!(policy.leave(at + S, BOB));
        assert_eq!((policy.log.len(), policy.now().1), (10, seated(0..0)));
        // THE LEAVINGS COUNT AMONG THE PLACES TAKEN: the creator has a place again only when fewer than
        // eight changes and leavings lie in the 24 hours before, which is a day after the third of the ten.
        let free = MADE + 3 * S + POLICY_DAY_MS;
        assert_eq!(policy.set(free - 1, timed(9), Creator), Err(Refused::TooOften));
        assert_eq!(policy.set(free, timed(9), Creator), Ok(true));
    }

    /// THE CREATOR CAN ALWAYS TAKE A SEAT AWAY. One administrator seats
    /// seven with one change and the seven leave: eight entries in a
    /// day, none of them the creator's. The creator's change of the
    /// settings and its seatings are refused then; its change that takes
    /// that administrator's seat away passes at once. The entry of the
    /// taking counts like a leaving's for what is asked after it.
    #[test]
    fn the_creator_takes_a_seat_away_though_others_took_every_place_of_the_day() {
        let mut policy = Policy::new(MADE, OWNER);
        let timed = |n: u32| settings(false, 0, n, 0);
        // Alice was seated two days before.
        assert_eq!(seat(&mut policy, MADE + S, ALICE, EVERY_RIGHT), Ok(true));
        // SHE SEATS SEVEN WITH ONE CHANGE, AND THE SEVEN LEAVE, a second apart: eight entries.
        let day = MADE + 2 * POLICY_DAY_MS;
        assert_eq!(policy.set_seats(day, &seated(ALICE..10), Admin), Ok(true));
        for (n, account) in (3..10).enumerate() {
            assert!(policy.leave(day + (n as u64 + 1) * S, account), "{account}");
        }
        assert_eq!((policy.log.len(), policy.now().1), (9, seated(ALICE..ALICE + 1)));
        let at = day + 8 * S;
        // THE CREATOR'S COUNTED CHANGES ARE REFUSED: of the settings, a seating, and a change that takes
        // alice's seat and gives it to another.
        let before = policy.clone();
        assert_eq!(policy.set(at, timed(1), Creator), Err(Refused::TooOften));
        assert_eq!(seat(&mut policy, at, 20, EVERY_RIGHT), Err(Refused::TooOften));
        assert_eq!(policy.set_seats(at, &seated(20..21), Creator), Err(Refused::TooOften));
        assert_eq!(policy, before);
        // (Left so, they pass when the oldest of the eight is a day old, to the millisecond.)
        let mut waits = policy.clone();
        assert_eq!(waits.set(day + POLICY_DAY_MS - 1, timed(1), Creator), Err(Refused::TooOften));
        assert_eq!(waits.set(day + POLICY_DAY_MS, timed(1), Creator), Ok(true));
        // ITS CHANGE THAT TAKES ALICE'S SEAT AWAY PASSES AT ONCE: her seat ends at that time.
        assert_eq!(policy.set_seats(at, &seated(0..0), Creator), Ok(true));
        assert_eq!((policy.log.len(), policy.changed_ms(), policy.now().1), (10, at, seated(0..0)));
        assert_eq!(
            [policy.at(ALICE, at - 1), policy.at(ALICE, at)],
            [stood(Settings::default(), EVERY_RIGHT), stood(Settings::default(), 0)]
        );
        // THE TAKING IS AN ENTRY AND COUNTS: nine lie in these 24 hours now, so the settings are refused
        // still, and pass when fewer than eight do: when the second of the nine is a day old.
        assert_eq!(policy.set(at, timed(1), Creator), Err(Refused::TooOften));
        assert_eq!(policy.set(day + POLICY_DAY_MS, timed(1), Creator), Err(Refused::TooOften));
        let free = day + S + POLICY_DAY_MS;
        assert_eq!(policy.set(free - 1, timed(1), Creator), Err(Refused::TooOften));
        assert_eq!(policy.set(free, timed(1), Creator), Ok(true));
    }

    /// ONLY WHAT ONLY TAKES SEATS AWAY IS NEVER REFUSED, and only the
    /// creator's. A change that takes one seat and gives another, one
    /// that takes a seat and adds a right to another, one that ends no
    /// seat, and another administrator's that takes a seat away are
    /// counted like any change: refused where eight places were taken,
    /// and a place where one is free.
    #[test]
    fn a_change_that_takes_a_seat_and_gives_another_is_counted_like_any_change() {
        const BOB: Account = 3;
        const CAROL: Account = 4;
        let seats = |alice: u32, other: Account, rights: u32| {
            let seat = |account: Account, rights: u32| Seat { account, rights };
            [seat(OWNER, EVERY_RIGHT), seat(ALICE, alice), seat(other, rights)]
        };
        let mut policy = Policy::new(MADE, OWNER);
        let timed = |n: u32| settings(false, 0, n, 0);
        // The creator seats alice with two rights and bob with every right (one place) and turns the
        // timer seven times: eight places.
        assert_eq!(policy.set_seats(MADE + S, &seats(3, BOB, EVERY_RIGHT), Creator), Ok(true));
        for n in 2..=8u32 {
            assert_eq!(policy.set(MADE + u64::from(n) * S, timed(n), Creator), Ok(true), "{n}");
        }
        let at = MADE + 9 * S;
        let before = policy.clone();
        // TAKES BOB'S SEAT AND GIVES CAROL ONE: counted, and refused.
        assert_eq!(policy.set_seats(at, &seats(3, CAROL, EVERY_RIGHT), Creator), Err(Refused::TooOften));
        // TAKES BOB'S SEAT AND ADDS A RIGHT TO ALICE'S: counted. (The right is one she did not hold,
        // though she holds fewer after it.)
        assert_eq!(policy.set_seats(at, &seats(4, BOB, 0), Creator), Err(Refused::TooOften));
        // ENDS NO SEAT, and takes a right of alice's: counted.
        assert_eq!(policy.set_seats(at, &seats(1, BOB, EVERY_RIGHT), Creator), Err(Refused::TooOften));
        // TAKES BOB'S SEAT AWAY AND NOTHING ELSE, but another administrator asks: counted.
        assert_eq!(policy.set_seats(at, &seats(3, BOB, 0), Admin), Err(Refused::TooOften));
        assert_eq!(policy, before);
        // THE CREATOR'S THAT ONLY TAKES AWAY passes: bob's seat ends, and alice keeps one right of her two.
        let mut taken = policy.clone();
        assert_eq!(taken.set_seats(at, &seats(1, BOB, 0), Creator), Ok(true));
        assert_eq!(taken.now().1, seats(1, BOB, 0)[..2]);
        // WHERE A PLACE IS FREE THE COUNTED CHANGE IS MADE AND TAKES IT: a day after the first of the
        // eight one is, and after the change none.
        let free = MADE + S + POLICY_DAY_MS;
        assert_eq!(policy.set_seats(free, &seats(3, CAROL, EVERY_RIGHT), Creator), Ok(true));
        assert_eq!(policy.set(free, timed(9), Creator), Err(Refused::TooOften));
    }

    /// THE MOST ENTRIES OF A DAY, AND THE LEAST THE LOG REACHES. Eight
    /// changes of which the last seats fifteen, and then the fifteen
    /// seats end, by their holders' leaving and by the creator's taking:
    /// 23 entries, and no 24th by anybody in those 24 hours. Three such
    /// days fill the log and fold five entries: it reaches back two
    /// days, and no further. (The one entry more that this rule alone
    /// takes, and the service does not, is tried on a copy.)
    #[test]
    fn a_day_holds_23_entries_at_the_most_and_three_such_days_leave_a_log_of_two_days() {
        assert_eq!(POLICY_PLACES_A_DAY + MAX_ADMINS - 1, 23);
        let others = || OWNER + 1..OWNER + MAX_ADMINS as Account;
        let mut policy = Policy::new(MADE, OWNER);
        let mut n = 0u32;
        for day in 1..=3u64 {
            // (Every entry of a day at one time, as the calls of one block are.)
            let at = MADE + day * POLICY_DAY_MS;
            // SEVEN CHANGES OF THE SETTINGS, AND AN EIGHTH THAT SEATS FIFTEEN.
            for _ in 0..7 {
                n += 1;
                assert_eq!(policy.set(at, settings(false, 0, n, 0), Creator), Ok(true), "{day} {n}");
            }
            assert_eq!(policy.set_seats(at, &seated(others()), Creator), Ok(true), "{day}");
            // FIFTEEN ENDS OF SEATS: every second one leaves, and the creator takes the others away one by one.
            for account in others() {
                match account % 2 {
                    0 => assert!(policy.leave(at, account), "{day} {account}"),
                    _ => assert_eq!(seat(&mut policy, at, account, 0), Ok(true), "{day} {account}"),
                }
            }
            let entries = policy.log.iter().filter(|entry| entry.at_ms == at).count();
            assert_eq!((entries, policy.now().1), (23, seated(0..0)), "{day}");
            // NO 24TH ENTRY BY ANYBODY, to the last millisecond of those 24 hours. No counted change is
            // made; no seat is left to end but the creator's, which the service ends by no call; and a change
            // that ends no seat is counted, though it only takes a right.
            let before = policy.clone();
            n += 1;
            let next = settings(false, 0, n, 0);
            for late in [at, at + POLICY_DAY_MS - 1] {
                assert_eq!(policy.set(late, next, Creator), Err(Refused::TooOften), "{day}");
                assert_eq!(policy.set(late, next, Admin), Err(Refused::TooOften), "{day}");
                assert_eq!(policy.set_seats(late, &seated(others()), Creator), Err(Refused::TooOften));
                assert_eq!(seat(&mut policy, late, ALICE, EVERY_RIGHT), Err(Refused::TooOften));
                assert_eq!(seat(&mut policy, late, OWNER, 1), Err(Refused::TooOften));
                assert!(others().all(|account| !policy.leave(late, account)), "{day}");
                assert_eq!(policy.set_seats(late, &seated(0..0), Creator), Ok(false), "{day}");
            }
            assert_eq!(policy, before, "{day}");
            // THIS RULE ALONE TAKES A 24TH: it does not know which seat is the creator's, so a change by the
            // creator that ends that seat too only takes a seat away, and is never refused. (The service
            // refuses a list without the creator.) After it no seat is left to end, and nothing is counted.
            let mut one_more = policy.clone();
            assert_eq!(one_more.set_seats(at, &[], Creator), Ok(true), "{day}");
            let entries = one_more.log.iter().filter(|entry| entry.at_ms == at).count();
            assert_eq!((entries, one_more.now().1), (24, vec![]), "{day}");
            assert_eq!(one_more.set(at, next, Creator), Err(Refused::TooOften), "{day}");
            assert_eq!(one_more.set_seats(at, &[], Creator), Ok(false), "{day}");
        }
        // THREE SUCH DAYS ARE 69 ENTRIES. The log holds the newest 64 and reaches back to the fifth of the
        // first day: two days before its newest change, where eight days were held while no seat ended.
        assert_eq!(policy.log.len(), POLICY_LOG);
        assert_eq!(policy.since_ms, MADE + POLICY_DAY_MS);
        assert_eq!(policy.changed_ms() - policy.since_ms, 2 * POLICY_DAY_MS);
    }

    /// WHERE NO SEAT ENDS, THE LOG REACHES BACK AT LEAST EIGHT DAYS
    /// BEFORE ITS NEWEST CHANGE, however fast the room's settings are
    /// changed: for forty days its creator and another administrator
    /// each try a change every ten minutes. (No seat ends here, by a
    /// leaving or by the creator's taking. Where seats end it is two
    /// days: the case of the 23 entries.)
    #[test]
    fn where_no_seat_ends_the_log_reaches_back_eight_days_however_fast_the_settings_are_changed() {
        let mut policy = Policy::new(MADE, OWNER);
        let mut n = 0u32;
        let (mut made, mut refused) = (0, 0);
        for step in 0..40 * 24 * 6u64 {
            let at = MADE + step * 600 * S;
            for by in [Admin, Creator] {
                n += 1;
                match policy.set(at, settings(false, 0, n, 0), by) {
                    Ok(true) => made += 1,
                    Err(Refused::TooOften) => refused += 1,
                    other => panic!("{other:?}"),
                }
            }
            let newest = policy.log.last().map_or(MADE, |entry| entry.at_ms);
            let reach = newest - policy.since_ms;
            assert!(policy.since_ms == MADE || reach >= 8 * POLICY_DAY_MS, "{step}: {reach}");
            let day = |entry: &&Entry| entry.at_ms + POLICY_DAY_MS > at;
            assert!(policy.log.iter().filter(day).count() <= POLICY_PLACES_A_DAY, "{step}");
        }
        // (Eight a day were made, and the log filled and folded: the bound was tried.)
        assert_eq!((made, policy.log.len()), (40 * POLICY_PLACES_A_DAY, POLICY_LOG));
        assert!(refused > made && policy.since_ms > MADE);
    }

    /// The log is bounded, and what it no longer reaches could not be
    /// checked: never "unknown means held".
    #[test]
    fn what_is_dated_before_the_log_reaches_could_not_be_checked() {
        let mut policy = Policy::new(MADE, OWNER);
        // Alice holds a seat for a while, in a room where only administrators write.
        let closed = settings(true, 0, 0, 0);
        policy.set(MADE + S, closed, Creator).unwrap();
        seat(&mut policy, MADE + 2 * S, ALICE, EVERY_RIGHT).unwrap();
        seat(&mut policy, MADE + 3 * S, ALICE, 0).unwrap();
        // While the log reaches her time, a note of hers dated into it is read with her rights, and so is a
        // line where only administrators write.
        assert_eq!(policy.at(ALICE, MADE + 2 * S), stood(closed, EVERY_RIGHT));
        // 64 MORE CHANGES, from a day later on and three hours apart: the timer, turned up a second each.
        for n in 1..=POLICY_LOG as u64 {
            let next = Settings { timer_s: n as u32, ..closed };
            assert_eq!(policy.set(MADE + POLICY_DAY_MS + n * H3, next, Creator), Ok(true));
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
            // (Three hours apart or more: never too often.)
            at += H3 + next(3) * 3600 * S;
            let before = policy.log.last().cloned();
            let changed = if next(2) == 0 {
                let settings = settings(next(2) == 0, next(3) as u32, next(3) as u32, next(2) as u32);
                policy.set(at, settings, Creator)
            } else {
                seat(&mut policy, at, 10 + next(20), [0, 2, EVERY_RIGHT][next(3) as usize])
            };
            if changed == Ok(true) {
                whole.push(policy.log.last().unwrap().clone());
            } else {
                assert_eq!(policy.log.last().cloned(), before);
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
        for at_ms in (MADE..=at + S).step_by(1_800_000) {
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

    /// THE RECORD IS TYPED where the chain keeps it: its text names its
    /// members, each with its value, and the record comes back from that
    /// text. (Once the row held the packed record as a run of bytes: a
    /// query showed numbers or hex, and no schema held the record.)
    #[test]
    fn the_policy_reads_as_its_members_in_text_and_comes_back_from_it() {
        let mut policy = Policy::new(MADE, OWNER);
        policy.set(MADE + S, settings(true, 30, 3600, 0), Creator).unwrap();
        seat(&mut policy, MADE + 2 * S, ALICE, EVERY_RIGHT).unwrap();
        policy.set_every(5000).unwrap();
        let text = psio::to_json(&policy);
        // (A change is written as its kind's number and what it holds: 0 the settings, 1 the seats.)
        let expected = concat!(
            r#"{"since_ms":1700000000000,"#,
            r#""base":{"admins_only":false,"wait_s":0,"timer_s":0,"effort":0},"#,
            r#""seats":[{"account":1,"rights":4294967295}],"#,
            r#""log":[{"at_ms":1700000001000,"#,
            r#""what":[0,{"admins_only":true,"wait_s":30,"timer_s":3600,"effort":0}]},"#,
            r#"{"at_ms":1700000002000,"what":[1,{"seats":["#,
            r#"{"account":1,"rights":4294967295},{"account":2,"rights":4294967295}]}]}],"#,
            r#""every_ms":5000}"#,
        );
        assert_eq!(text, expected);
        assert_eq!(psio::from_json::<Policy>(&text).ok(), Some(policy));
    }

    /// The largest policy there is: sixteen seats, and a full log of
    /// changes that each hold sixteen seats.
    #[test]
    fn a_full_policy_packs_within_its_bound_and_bytes_that_are_none_are_refused() {
        let all = |rights: u32| -> Vec<Seat> {
            (100..116).map(|account| Seat { account, rights }).collect()
        };
        let mut policy = Policy::new(MADE, 100);
        for n in 0..2 * POLICY_LOG as u64 {
            let seats = all(u32::MAX - (n % 2) as u32);
            policy.set_seats(u64::MAX / 2 + n * H3, &seats, Creator).unwrap();
        }
        policy.set_every(MAX_EVERY_MS).unwrap();
        policy.base = settings(true, MAX_WAIT_S, u32::MAX, MAX_EFFORT);
        assert_eq!((policy.seats.len(), policy.log.len()), (MAX_ADMINS, POLICY_LOG));
        let packed = policy.pack();
        // (The size is said exactly, so that a change of the record's form shows here.)
        assert_eq!(packed.len(), 15_554);
        assert!(packed.len() <= MAX_POLICY);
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

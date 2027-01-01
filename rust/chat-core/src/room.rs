//! A PUBLIC ROOM, AS A DEVICE THAT RECEIVES JUDGES IT. A room's lines and
//! the notes on them are never on chain: they go from device to device,
//! clear and signed. What the chain keeps is the room's government (who is
//! a member, who was removed, who holds which right, the room's settings).
//! So every device decides for itself, by the same rule, what it shows and
//! passes on, and what it drops.
//!
//! The rule is here as pure functions. Everything they need is handed in:
//! the writer's key and its standing as the caller read them from the
//! chain, the receiver's time, whether the id was seen, the writer's rate.
//! Nothing here reads a chain, a clock or a store.
//!
//! - [`judge_line`] and [`judge_note`]: accept, or drop with a reason. What
//!   is dropped is not shown and not passed on, so what a removed writer
//!   sends ends at the first honest device. Of what is accepted ONLY WHAT
//!   CAME LIVE IS PASSED ON ([`Judged::passed_on`]): history is taken
//!   ([`Judged::accepted`]) and never handed to a neighbour. They are the
//!   one door: nothing else says that a line or a note is good.
//! - [`Pinned`]: of the pin notes a device believed, which one holds.
//! - [`missing`] and [`earlier`]: the messages that held lines name and the
//!   device does not hold, and what the page draws before the oldest
//!   message it shows.
//!
//! EARLIER MESSAGES ARE ASKED FOR, device to device: `RoomAsk` and
//! `RoomAnswer` (`crate::wire`). Neither is signed and neither is judged
//! here: what an answer brings is lines and notes, each judged as history
//! like any other, and what it says beyond them is one peer's word.
//!
//! NO RULE ABOUT THE LINES A LINE NAMES. They tell a device what it is
//! missing ([`missing`]) and nothing else: no line is dropped for what it
//! names, and the order of a room never reads them. (That a writer names
//! only lines not later than its own clock is the writer's rule,
//! `crate::held`, and never a refusal.)
//!
//! LIVE AND HISTORY. A line that arrives as it is written ([`Arrival::Live`])
//! is held to the receiver's clock (`ROOM_LIVE_WINDOW_MS` either way) and to
//! the writer's rate, by the milliseconds of its time. One that arrives later, from a device that kept it
//! ([`Arrival::History`]), is held to neither: it is old, and it comes as
//! fast as it is fetched. It is held to everything else, and to ONE side of
//! the clock: a line dated later than the receiver's time and the window is
//! dropped however it arrives. History is the past; a note dated next year
//! would otherwise be the newest for a year.
//!
//! WHAT THE CALLER HANDS IN, AND FOR WHICH TIME. MEMBERSHIP AS IT IS NOW:
//! whether the writer is a member and whether it is banned are read at
//! the time of judging, so nothing more of a writer that left or was
//! banned is taken from then on. (What a device holds of such a writer
//! already is not judged again: it is dropped by a call of its own,
//! `crate::held::HeldRoom::wipe`.) A RIGHT AND THE ROOM'S SETTINGS AS
//! THEY WERE AT THE RECORD'S OWN DATE: `Standing::rights` are the rights
//! the account held at the time the line or the note is dated, and
//! admins-only, the wait and the timer are those in force then, all read
//! from the chain's bounded log of the room's changes.
//! WHERE THAT LOG DOES NOT REACH A RECORD'S DATE the caller refuses the
//! record as history itself ("could not be checked") and hands nothing
//! in: never a guess, and never "unknown means held". ONLY THE INTERVAL
//! OF THE RATE IS READ AS IT IS NOW, for a record of whatever date: the
//! chain keeps no log of it. The judge holds no history to it. The held
//! room does, by the records' own dates (`crate::held`): a device that
//! comes later takes of a writer's earlier lines what the interval in
//! force NOW allows, whatever it was when they were written.
//!
//! A NOTE BY A RIGHT STANDS BY THE SEAT AT ITS DATE, whatever became of
//! its author's membership since. A delete by the right to delete and a
//! pin are not asked whether their author is a member now, nor when it
//! joined: an administrator that left the room, that left and joined
//! again, or whose seat was taken away keeps its deletes and its pins
//! for every device that comes later. UNLESS ITS AUTHOR IS BANNED FROM
//! THE ROOM NOW: a ban voids every note of its author for every device
//! that comes later, the true ones with the others, and is a room's
//! answer to an administrator whose notes it does not want. A member's
//! lines, and the notes it writes as any member may (a delete of a line
//! of its own with no right to delete), are its author's as a member
//! now.
//!
//! THE KEY ROW IS THE ONE OF THE VERSION THE RECORD NAMES. The chain
//! keeps an account's earlier chat keys beside the ones in force, and
//! says when each was replaced; the caller hands in the keys of the
//! version a line or a note names, and that time if they are in force
//! no longer ([`Reception::replaced_ms`]). So what an account signed
//! before it set new keys is checked by a device that comes later as it
//! was by those that were there. UNDER KEYS THAT WERE REPLACED NOTHING
//! NEW IS TAKEN ([`Dropped::KeyReplaced`]): nothing that comes live, and
//! nothing dated at or after the replacement. A key that was replaced
//! because it leaked writes nothing from then on; whoever holds it can
//! still sign what is dated before, which is held to all that history
//! is held to. AND NOTHING IS TAKEN THAT IS DATED BEFORE ITS KEYS WERE
//! ([`Dropped::BeforeKey`]): the caller hands in when the version was
//! set ([`Reception::set_ms`]), and a record is of that version only
//! where its date is no earlier than that, less the window by which a
//! writer's clock may be behind the chain's (`ROOM_LIVE_WINDOW_MS`,
//! the same that a live record's date has against the receiver's
//! clock). So a version signs what is dated from its setting to its
//! replacement, and nothing else. A version the chain keeps no longer
//! is not handed in at all: the caller refuses the record itself.
//!
//! TWO LIMITS OF THAT, which this crate does not mend. The chain keeps
//! the newest eight versions: an account that set new keys eight times
//! has made every record it signed before unreadable to a device that
//! comes later, the deletes and the pins it made by a right among
//! them (the lines those took back show again there). And whoever
//! holds the private half of a REPLACED version can sign notes dated
//! into that version's time: where the account held a right then, they
//! are deletes and pins that a device that comes later believes, and as
//! history a note by a right is held to no rate.
//!
//! THE ID IS COMPUTED. No line and no note carries an id: it is the first
//! 16 bytes of a digest of its author and of what its author signed
//! (`crate::clear::room_line_id`, `room_note_id`). `seen`, `reply_to`,
//! `parents`, the line a note takes back or pins, and the pin that holds
//! all mean that id. A copy of a line that another member signs is another
//! line with another id, and shadows nothing.
//!
//! A LINE ENDS. A room may have a timer, and a line may ask for an end of
//! its own (`RoomLineSigned::expire`). [`line_end`] is the one place that
//! says when a line ends: the judge drops a line at or past its end, live
//! and as history, and whatever keeps a line or passes it on asks the same
//! function. A note has no end.
//!
//! WORK. A room may ask for work of every line (`crate::work`): a number
//! that is dear to find, found for that line and from the id of a block
//! of the chain. The effort is a setting, read for the line's own date as
//! the others are; the block is the one the line names, read by the
//! caller ([`WorkAsked`]). It is asked LAST, live and of history alike:
//! it is the dearest check, and a line that is dropped for anything else
//! costs the device no try. A note carries no work.
//!
//! A DELETE ACTS ON LINES ONLY. A line's id and a note's are made under
//! two labels, so the 32 bytes of a note show nobody to be the writer of
//! a line. A holder of the right to delete may name any id; a delete that
//! names a note's id changes nothing.

use crate::clear::{
    room_line_id_of, room_line_work_of, room_note_id, verify_room_line, verify_room_note,
    ClearError,
};
use crate::keys::PinnedKey;
use crate::wire::{
    RoomDelete, RoomLine, RoomLineSigned, RoomName, RoomNote, RoomNoteWhat,
    MAX_ROOM_RATE_EVERY_MS, ROOM_LIVE_WINDOW_MS, ROOM_RATE_BURST, ROOM_RATE_EVERY_MS,
    ROOM_WORK_WINDOW_MS,
};
use crate::work::Work;
use crate::Id;
use std::collections::BTreeSet;

/// The right to take back anybody's message: a bit of
/// [`Standing::rights`]. (The chain keeps a room's administrators and no
/// separate rights: whoever reads it hands in every right for an
/// administrator and for the owner, and none for anybody else.)
pub const RIGHT_DELETE: u32 = 2;
/// The right to say which message is the pinned one.
pub const RIGHT_PIN: u32 = 16;

/// A writer's standing in a room, as the caller read it from the chain.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Standing {
    /// Whether it is a member now, and when it joined, in milliseconds.
    /// Neither is asked of a note by a right its author held at the
    /// note's date (the module).
    pub member: bool,
    pub joined_ms: u64,
    /// Banned from the room now: nothing of it is taken, whatever else
    /// is so.
    pub removed: bool,
    /// Its rights as an administrator of the room AT THE DATE OF THE
    /// RECORD THAT IS JUDGED; 0: it was none then. The room's owner is
    /// handed in with every right.
    pub rights: u32,
}

/// A block of the chain as the caller read it: the one a line names as
/// what its work starts from (`RoomWork::block`).
///
/// THE CALLER HANDS IN ONLY A BLOCK THAT IS FINAL. One that can still be
/// undone would be another block on another device, and the two would
/// judge one line two ways.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Start {
    /// Its number.
    pub block: u32,
    /// Its id: a value nobody had before the block was made.
    pub id: [u8; 32],
    /// When it was made, in milliseconds.
    pub made_ms: u64,
}

/// The work a room asks of a line. The default: none.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WorkAsked {
    /// The effort, in leading zero bits of the work's digest
    /// (`crate::work::meets`), AS IN FORCE AT THE LINE'S OWN DATE. 0: the
    /// room asked for none then, and nothing of the line's work is read.
    pub effort: u32,
    /// The block the line names; none: the chain has no final block of
    /// that number. (A caller whose node has not come that far reads
    /// again before it has the line judged.) Not read where the effort
    /// is 0.
    pub start: Option<Start>,
}

/// The room, and the settings of it a line is judged by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Room<'a> {
    /// Its name: a line or a note that names another room is not of it.
    pub name: &'a RoomName,
    /// Only administrators write lines.
    pub admins_only: bool,
    /// How long after joining an account writes nothing, in milliseconds.
    pub wait_ms: u64,
    /// The room's timer in seconds; 0: off. As the caller read it for the
    /// line's time: which time's setting a line is judged by is the
    /// caller's, as the standing is.
    pub timer: u32,
    /// The interval of a writer's rate, in milliseconds
    /// ([`Rate`]); 0: the room says none, and `ROOM_RATE_EVERY_MS` holds.
    /// One over `MAX_ROOM_RATE_EVERY_MS` is held to that.
    pub every_ms: u64,
    /// The work asked of a line, read for the line's date as the timer is.
    pub work: WorkAsked,
}

/// How a line reached this device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arrival {
    /// As it was written.
    Live,
    /// Later, from a device that kept it.
    History,
}

/// A writer's rate in a room, kept by the receiver for each writer: how
/// many of its lines are on account, and the time that is counted from.
/// `ROOM_RATE_BURST` at once, then one each interval. The default: it
/// wrote nothing.
///
/// A COUNT, NOT A TIME, so that it reads alike at any interval: one on
/// account clears each interval OF THE INTERVAL IN FORCE WHEN IT IS READ,
/// counted from `since_ms`. So what is kept is never more than a burst of
/// the interval in force now, whatever the interval was when it was
/// counted: when a room's interval is made shorter its writers go on at
/// the shorter one, and when it is made longer nobody has a fresh burst
/// (what is on account clears at the longer one).
///
/// THE JUDGE CHARGES NOTHING. It answers what the rate would be after the
/// line; whoever holds the rate keeps that for what it took and passes on,
/// and for nothing else.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Rate {
    /// How many were on account at `since_ms`.
    pub count: u32,
    /// When the oldest of them began to clear.
    pub since_ms: u64,
}

impl Rate {
    /// How many are on account at `now_ms` where one clears each
    /// `every_ms`, and the time the oldest of them began to clear.
    /// WHATEVER IS KEPT, it is read as no more than a burst, counted from
    /// no later than `now_ms`.
    fn read(&self, now_ms: u64, every_ms: u64) -> (u64, u64) {
        let every = every_ms.max(1);
        let since = self.since_ms.min(now_ms);
        let count = u64::from(self.count).min(ROOM_RATE_BURST);
        let cleared = (now_ms - since) / every;
        if cleared >= count {
            (0, now_ms)
        } else {
            (count - cleared, since + cleared * every)
        }
    }

    /// How many are on account at `now_ms` where one clears each
    /// `every_ms`: 0, and the writer has a burst at once.
    pub fn on_account(&self, now_ms: u64, every_ms: u64) -> u64 {
        self.read(now_ms, every_ms).0
    }

    /// The rate after one more at `now_ms`; none: a burst is on account.
    fn one_more(&self, now_ms: u64, every_ms: u64) -> Option<Rate> {
        let (on, since_ms) = self.read(now_ms, every_ms);
        (on < ROOM_RATE_BURST).then_some(Rate {
            count: on as u32 + 1,
            since_ms,
        })
    }
}

/// What a device knows when a line or a note of a room reaches it.
#[derive(Debug, Clone, Copy)]
pub struct Reception<'a> {
    pub room: Room<'a>,
    /// The writer's key row, read from the chain, at the version the line
    /// names.
    pub key: &'a PinnedKey,
    /// When those keys were replaced by the next version, in
    /// milliseconds (the time of the block that set it); none: they are
    /// the keys in force. See the module.
    pub replaced_ms: Option<u64>,
    /// When those keys were set, in milliseconds (the time of the block
    /// that set them). See the module.
    pub set_ms: u64,
    pub standing: Standing,
    pub arrival: Arrival,
    /// The receiver's time.
    pub now_ms: u64,
    /// Whether this device accepted a line or a note with this id before
    /// (its computed id: `crate::clear::room_line_id`, `room_note_id`).
    pub seen: bool,
    /// The writer's rate, for its lines and for the notes it writes as
    /// any member may (a delete of a line of its own).
    pub rate: Rate,
    /// Its rate for the notes it writes BY A RIGHT IT HOLDS (a delete by
    /// the right to delete, a pin): a count of its own, at the constant
    /// second, whatever the room's interval.
    pub by_right: Rate,
}

/// Why a line or a note was dropped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dropped {
    /// Its id was accepted before.
    Seen,
    /// Not its author's: malformed, another account's, another version of
    /// the key row than the one handed in, or the signature.
    Unsigned(ClearError),
    /// Signed under keys that its author has replaced, and not history
    /// from before that: it came live, or is dated at or after the time
    /// the next version was set.
    KeyReplaced,
    /// Signed under keys that were not yet: it is dated earlier than the
    /// time its version was set, by more than the window of the clocks.
    BeforeKey,
    /// Signed for another room than the one it came in.
    OtherRoom,
    /// Its author is banned from the room.
    Removed,
    /// Its author is no member of the room (and it is no note by a right
    /// its author held at the note's date).
    NotMember,
    /// Written sooner after its author joined than the room's wait (the
    /// same).
    Waiting,
    /// Only administrators write here, and its author is none.
    AdminsOnly,
    /// A note whose author may not say what it says.
    NoRight,
    /// Dated later than the receiver's time and the window; or, live,
    /// earlier.
    OutOfTime,
    /// A line at or past its end ([`line_end`]).
    Ended,
    /// Live, and faster than its writer's rate: the room's for a line and
    /// for a note any member may write, the constant second's for a note
    /// by a right.
    TooFast,
    /// The room asks for work and the line has none: the chain has no
    /// such block as it names; or that block was made longer before the
    /// line's own time than `ROOM_WORK_WINDOW_MS`, or later than that time
    /// and the window of the clocks; or the number the line carries is no
    /// work of the room's effort for this line from that block.
    NoWork,
}

/// What the judge says of a line or a note it accepted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Accepted {
    /// How it arrived: only what came live is passed on.
    pub arrival: Arrival,
    /// The writer's two rates after it, for the caller to keep for the
    /// writer's next. History moves neither; a line and a member's own
    /// delete move `rate`; a note by a right moves `by_right`.
    pub rate: Rate,
    pub by_right: Rate,
}

/// What became of a line or a note.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Judged {
    /// Taken: shown, and kept by whoever keeps the room.
    Accepted(Accepted),
    Dropped(Dropped),
}

impl Judged {
    /// Whether it was taken.
    pub fn accepted(&self) -> bool {
        matches!(self, Judged::Accepted(_))
    }

    /// Whether the device hands it to its neighbours: what it accepted
    /// LIVE, and nothing else. HISTORY IS NEVER PASSED ON (whoever lacks
    /// it asks for it), and nothing that was dropped is.
    pub fn passed_on(&self) -> bool {
        matches!(self, Judged::Accepted(taken) if taken.arrival == Arrival::Live)
    }
}

/// A line's end, in milliseconds: its own time, and then the smallest
/// non-zero of the room's timer and the line's own `expire`, which are
/// seconds. Neither is non-zero: the line does not end. A line that asks
/// for longer than the room allows is not refused: it lives the room's
/// time.
///
/// THE ONE PLACE THAT SAYS A LINE'S END. `timer`: the room's, as the
/// caller read it for the line's time. A line is over AT its end: at that
/// millisecond and after it.
pub fn line_end(line: &RoomLineSigned, timer: u32) -> Option<u64> {
    let life = match (timer, line.expire) {
        (0, 0) => return None,
        (0, own) => own,
        (rooms, 0) => rooms,
        (rooms, own) => rooms.min(own),
    };
    Some(line.at_ms.saturating_add(1000 * u64::from(life)))
}

/// What every line and every note is held to, whoever wrote it and whatever
/// it says. `end`: a line's end; a note has none. `right`: what is asked of
/// a note's author beyond that, and whether the note is written by a right
/// its author holds (and not as any member may). `work`: what is asked of
/// a line's work; of a note nothing.
#[allow(clippy::too_many_arguments)]
fn judged(
    at: &Reception,
    room: &RoomName,
    at_ms: u64,
    signed: impl FnOnce() -> Result<(), ClearError>,
    line: bool,
    end: Option<u64>,
    right: impl FnOnce() -> Result<bool, Dropped>,
    work: impl FnOnce() -> Result<(), Dropped>,
) -> Result<Accepted, Dropped> {
    if at.seen {
        return Err(Dropped::Seen);
    }
    signed().map_err(Dropped::Unsigned)?;
    let live = at.arrival == Arrival::Live;
    // UNDER KEYS THAT WERE REPLACED nothing new is taken: nothing live,
    // and nothing dated from the replacement on.
    if at.replaced_ms.is_some_and(|replaced| live || at_ms >= replaced) {
        return Err(Dropped::KeyReplaced);
    }
    // AND NOTHING FROM BEFORE THEY WERE SET, less the window by which a
    // writer's clock may be behind the chain's: however it arrives.
    if at_ms.saturating_add(ROOM_LIVE_WINDOW_MS) < at.set_ms {
        return Err(Dropped::BeforeKey);
    }
    if room != at.room.name {
        return Err(Dropped::OtherRoom);
    }
    if at.standing.removed {
        return Err(Dropped::Removed);
    }
    // A NOTE BY A RIGHT stands by the seat at its date, whatever became
    // of its author's membership since: only the ban, above, voids it.
    // Everything else is its author's as a member now.
    let by_right = right();
    if by_right != Ok(true) {
        if !at.standing.member {
            return Err(Dropped::NotMember);
        }
        // (By the line's own time, so that every device answers alike.)
        if at_ms < at.standing.joined_ms.saturating_add(at.room.wait_ms) {
            return Err(Dropped::Waiting);
        }
    }
    if line && at.room.admins_only && at.standing.rights == 0 {
        return Err(Dropped::AdminsOnly);
    }
    let by_right = by_right?;
    if at_ms > at.now_ms.saturating_add(ROOM_LIVE_WINDOW_MS)
        || (live && at_ms.saturating_add(ROOM_LIVE_WINDOW_MS) < at.now_ms)
    {
        return Err(Dropped::OutOfTime);
    }
    // (However it arrives; and before the rate: an ended line costs its
    // writer nothing.)
    if end.is_some_and(|end| at.now_ms >= end) {
        return Err(Dropped::Ended);
    }
    let mut taken = Accepted {
        arrival: at.arrival,
        rate: at.rate,
        by_right: at.by_right,
    };
    // NOBODY WRITES WITHOUT A BOUND. A note by a right counts at the
    // constant second, in a count of its own: the room's interval, which
    // may be an hour, does not hold an administrator's hand, and its
    // notes do not use up what it may write as a member.
    if live && by_right {
        let next = at.by_right.one_more(at.now_ms, ROOM_RATE_EVERY_MS);
        taken.by_right = next.ok_or(Dropped::TooFast)?;
    } else if live {
        let every = rate_interval(at.room.every_ms);
        taken.rate = at.rate.one_more(at.now_ms, every).ok_or(Dropped::TooFast)?;
    }
    // LAST, live and of history alike: the dearest check.
    work()?;
    Ok(taken)
}

/// What a room that asks for work asks of a line. The block the line
/// names is one the chain has; it was made no longer before the line's
/// own time than the work's window (so the work was not done ahead) and
/// no later than that time and the window of the clocks (a line names a
/// block that was there when it was written; a device's clock may be
/// that much behind the chain's); and the number the line carries is
/// work of the effort, for this line, from that block's id.
fn worked(line: &RoomLineSigned, asked: &WorkAsked) -> Result<(), Dropped> {
    if asked.effort == 0 {
        return Ok(());
    }
    let named = |start: &Start| start.block == line.work.block;
    let start = asked.start.filter(named).ok_or(Dropped::NoWork)?;
    if start.made_ms.saturating_add(ROOM_WORK_WINDOW_MS) < line.at_ms
        || start.made_ms > line.at_ms.saturating_add(ROOM_LIVE_WINDOW_MS)
    {
        return Err(Dropped::NoWork);
    }
    let of = room_line_work_of(line).map_err(|_| Dropped::NoWork)?;
    match Work::new(&start.id).holds(&of, line.work.nonce, asked.effort) {
        true => Ok(()),
        false => Err(Dropped::NoWork),
    }
}

/// The interval a room's setting comes to ([`Room::every_ms`]): none is the
/// second, and one over the longest is the longest.
pub fn rate_interval(every_ms: u64) -> u64 {
    match every_ms {
        0 => ROOM_RATE_EVERY_MS,
        every => every.min(MAX_ROOM_RATE_EVERY_MS),
    }
}

fn said<T>(judged: Result<T, Dropped>, taken: impl FnOnce(&T) -> Accepted) -> Judged {
    match judged {
        Ok(what) => Judged::Accepted(taken(&what)),
        Err(why) => Judged::Dropped(why),
    }
}

/// Judges a line of a public room that reached this device.
///
/// Accepted: its id was not seen; it is its author's, by the key handed in;
/// that key is in force, or the line is history from before it was
/// replaced; it is signed for this room; its author is a member, is not banned,
/// joined at least the room's wait before it wrote, and is an administrator
/// where only they write; it is not dated later than the receiver's time
/// and the window; live, it is not dated earlier; it is not at or past its
/// end ([`line_end`], by the room's timer handed in); live, it is within
/// its writer's rate; and where the room asks for work it carries it
/// ([`WorkAsked`], [`Dropped::NoWork`]).
pub fn judge_line(line: &RoomLine, at: &Reception) -> Judged {
    let result = check_line(line, at, || verify_room_line(line, at.key));
    said(result, |taken| *taken)
}

/// Prepare a room line for an external SHA-256 ECDSA verifier. The returned
/// bytes have passed the other room rules, but are NOT authenticated. They
/// must be verified under at.key.sign with line.sig before any state change.
pub fn prepare_line_verification(line: &RoomLine, at: &Reception) -> Result<Vec<u8>, Dropped> {
    let message = crate::clear::room_line_verification_input(line, at.key)
        .map_err(Dropped::Unsigned)?;
    check_line(line, at, || Ok(()))?;
    Ok(message)
}

fn check_line(
    line: &RoomLine,
    at: &Reception,
    signature: impl FnOnce() -> Result<(), ClearError>,
) -> Result<Accepted, Dropped> {
    judged(
        at,
        &line.line.room,
        line.line.at_ms,
        signature,
        true,
        line_end(&line.line, at.room.timer),
        || Ok(false),
        || worked(&line.line, &at.room.work),
    )
}

/// A note that the judge accepted, as much of it as whoever acts on it
/// needs. ONLY [`believe_note`] MAKES ONE: what is handed a `Believed`
/// is handed nothing that the judge did not take.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Believed {
    id: Id,
    at_ms: u64,
    tick: u16,
    pin: Option<Option<Id>>,
    taken: Accepted,
}

impl Believed {
    /// The note's computed id.
    pub fn id(&self) -> Id {
        self.id
    }

    /// What the judge said as it took it.
    pub fn taken(&self) -> Accepted {
        self.taken
    }
}

/// Judges a note on a message of a public room that reached this device.
///
/// A note is held to all a line is held to but three things: where only
/// administrators write, a member still takes back a line of its own; a
/// note has no end, whatever the room's timer; and A NOTE BY A RIGHT its
/// author held at the note's date is not asked whether its author is a
/// member now, nor when it joined (the module: only a ban voids it). And
/// its author must have the right to say what it says. PINNED, or no
/// longer: by a holder of the right to pin. TAKEN BACK: by a holder of the
/// right to delete; or by the line's own author, who shows that it is so.
///
/// AN OWN DELETE SHOWS ITS AUTHOR, and the device needs to hold nothing of
/// the line: the note hands on what the line's signature was over
/// (`RoomDelete::signed`), and the id of the line that the NOTE'S author
/// signed as those 32 bytes is the id the note names. Another account's
/// 32 bytes give another id; so do those of another line. A device that
/// came after the line was taken back believes the note all the same, and
/// nothing waits for a line that no device has to give.
///
/// THE RATE. A note by a right its author holds (a pin; a delete by the
/// right to delete, of its own line too) counts at the constant second
/// in a count of its own ([`Reception::by_right`]). A delete that a
/// member writes of its own line with no such right counts in that
/// member's rate with its lines.
pub fn judge_note(note: &RoomNote, at: &Reception) -> Judged {
    said(believe_note(note, at), Believed::taken)
}

/// [`judge_note`], and what was accepted as a [`Believed`]: for whoever
/// acts on the note ([`Pinned::take`]).
pub fn believe_note(note: &RoomNote, at: &Reception) -> Result<Believed, Dropped> {
    let said_by = note.note.author;
    let rights = at.standing.rights;
    let taken = judged(
        at,
        &note.note.room,
        note.note.at_ms,
        || verify_room_note(note, at.key),
        false,
        None,
        || match &note.note.what {
            RoomNoteWhat::Delete(_) if rights & RIGHT_DELETE != 0 => Ok(true),
            RoomNoteWhat::Delete(RoomDelete {
                id,
                signed: Some(signed),
            }) if room_line_id_of(said_by, signed) == *id => Ok(false),
            RoomNoteWhat::Delete(_) => Err(Dropped::NoRight),
            RoomNoteWhat::Pin(_) if rights & RIGHT_PIN != 0 => Ok(true),
            RoomNoteWhat::Pin(_) => Err(Dropped::NoRight),
        },
        || Ok(()),
    )?;
    // (What was verified has a room's name, and so an id.)
    let id = room_note_id(&note.note).map_err(Dropped::Unsigned)?;
    let pin = match note.note.what {
        RoomNoteWhat::Pin(message) => Some(message),
        RoomNoteWhat::Delete(_) => None,
    };
    Ok(Believed {
        id,
        at_ms: note.note.at_ms,
        tick: note.note.tick,
        pin,
        taken,
    })
}

/// The room's pin as a device holds it: what the NEWEST pin note it
/// believed says. The default: none was believed.
///
/// NEWEST is the later time (the milliseconds, then the counter), and of
/// two of one time the larger id of the note: the time is inside what the
/// note signs and the id is computed from it, so every device that believed
/// the same notes holds the same pin, in whatever order they came.
///
/// WHY A FORGER CANNOT MOVE IT. Only a note that the judge accepted can be
/// handed here ([`Believed`]): one signed by an account that held the right
/// to pin, by the chain's own word, when the note is dated. Its time and its id cannot be changed by anybody else
/// (the signature), an accepted note is not taken twice (its id), and a
/// note dated later than the receiver's time and the window is dropped
/// however it arrives, so not even a holder of the right dates one so far
/// ahead that no later pin is newer. An old pin sent again is older than
/// the one held, and changes nothing.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Pinned {
    /// The time and the id of the note that holds.
    pub at_ms: u64,
    pub tick: u16,
    pub note: Id,
    /// The pinned message; none: nothing is pinned.
    pub message: Option<Id>,
}

impl Pinned {
    /// Takes a note that was accepted. Whether it holds now: it says which
    /// message is pinned, or that none is, and it is newer than the one
    /// held.
    pub fn take(&mut self, note: &Believed) -> bool {
        let Some(message) = note.pin else {
            return false;
        };
        if (note.at_ms, note.tick, note.id) <= (self.at_ms, self.tick, self.note) {
            return false;
        }
        *self = Pinned {
            at_ms: note.at_ms,
            tick: note.tick,
            note: note.id,
            message,
        };
        true
    }
}

// ------------------------------------------------------- earlier messages

/// The messages that held lines NAME and this device does not hold: each
/// once, in the order of their ids. `held`: every line the device holds, as
/// its id (`crate::clear::room_line_id`) and the ids it names
/// (`RoomLineSigned::parents`); a line the device knows was taken back is
/// handed in too, naming nothing.
pub fn missing<'a>(held: impl IntoIterator<Item = (&'a Id, &'a [Id])>) -> Vec<Id> {
    let mut have = BTreeSet::new();
    let mut named = BTreeSet::new();
    for (id, parents) in held {
        have.insert(*id);
        named.extend(parents.iter().copied());
    }
    named.difference(&have).copied().collect()
}

/// A request for the messages before the oldest held, and what came of it
/// so far.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Asked {
    /// When it was made, by the clock `earlier` is asked with.
    pub at_ms: u64,
    /// How many peers were asked.
    pub peers: u32,
    /// Of them: how many gave messages,
    pub gave: u32,
    /// how many gave none: they have none to give, or say that nothing
    /// is earlier (one peer's word, which is taken for no more than
    /// that it gave nothing),
    pub empty: u32,
    /// and how many gave only what could not be checked: the lowest
    /// message of what each gave is dated before the chain's log of the
    /// room reaches, and so is everything under it.
    pub unchecked: u32,
}

/// What a device knows of what lies before the oldest message it holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Before {
    /// A held line names a message that is not held ([`missing`] is not
    /// empty).
    pub missing: bool,
    /// This device made the room.
    pub made_here: bool,
    /// The peers there are to ask.
    pub peers: u32,
    /// The last request, unless the caller forgot it: it does when what the
    /// device holds changes, or a peer comes that was not asked.
    pub asked: Option<Asked>,
    /// This device dropped messages of the room to stay within what it
    /// keeps, and takes nothing as old as them again.
    pub not_kept: bool,
    /// EVERY PEER THERE IS TO ASK IS SHUT FOR NOW (`crate::held`: as
    /// many asks were made of it in a window as are made of one peer,
    /// or it said that it answers no more): the earliest time of the
    /// caller's clock at which one of them may be asked again. None: a
    /// peer may be asked now, or there is none.
    pub again_ms: Option<u64>,
}

/// What the page draws before the oldest message it shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Earlier {
    /// There is more to ask for, or there may be: nothing was asked yet, or
    /// what was asked brought messages.
    More,
    /// NOT NOW: EVERY PEER THERE IS TO ASK IS SHUT, so nothing earlier
    /// can be asked for. `again_ms`: THE EARLIEST TIME OF THIS DEVICE'S
    /// CLOCK AT WHICH ONE OF THEM MAY BE ASKED AGAIN. Said in the place
    /// of MORE and of NONE, neither of which is known while nobody can
    /// be asked: a peer's word that it answers no more for now is not a
    /// word that it has nothing. NOTHING ASKS BY ITSELF AT THAT TIME:
    /// the caller asks at its next event after it. AFTER THIS DEVICE'S
    /// CLOCK WENT BACK THE TIME TOLD IS NOT KEPT: it moves with each
    /// reading until the caller next asks what is due, so a peer may
    /// be asked later than was first told (and no earlier, while the
    /// clock runs on from that reading). `crate::held`.
    NotNow { again_ms: u64 },
    /// A request is open.
    Arriving,
    /// NOTHING EARLIER WAS TAKEN: no peer asked gave a message that this
    /// device took (each had none, or gave only what the judge refused,
    /// or said that it answers no more for now, or the wait ran out),
    /// or there is no peer to ask. (Where EVERY peer there is to ask is
    /// shut, the word is NOT NOW.) A PEER THAT SAYS
    /// THE ROOM STARTS HERE is one that gave nothing: any peer can say
    /// that of any room, and a page is told no more for it than this.
    None,
    /// The room starts here: THIS DEVICE MADE THE ROOM. Never on a
    /// peer's word, and never while a named message is missing.
    Start,
    /// This device keeps no more: it dropped what was here to stay within
    /// what it keeps, and no peer is asked for it.
    NotKept,
    /// WHAT LIES BELOW WAS GIVEN AND COULD NOT BE CHECKED: it is dated
    /// before the chain's log of the room reaches, so no device that
    /// comes now takes it, from whatever peer. No peer asked gave a
    /// message that was taken, and at least one gave such.
    Unchecked,
}

/// The state of what lies before the oldest held message. `now_ms` and
/// `wait_ms`: the caller's clock, and how long a request stays open with no
/// answer.
///
/// In this order. The device dropped what was here to stay within what it
/// keeps: NOT KEPT, whatever else is so (nothing as old is taken again, so
/// nothing is asked and nothing can arrive). The device made the room and
/// misses nothing a line names: START. Nothing was asked (a request to no peer is none): NONE
/// where there is no peer, else MORE. A request is open until every peer
/// asked answered or the wait passed since it was made: ARRIVING. It is
/// over: a peer gave messages, MORE (more may lie behind them); else a
/// peer gave what could not be checked, UNCHECKED; else NONE.
///
/// WHERE THAT COMES TO MORE OR TO NONE AND EVERY PEER THERE IS TO ASK IS
/// SHUT (`Before::again_ms`): NOT NOW, with the earliest time at which
/// one of them may be asked again, while that time lies ahead of
/// `now_ms`; from that time on MORE, for a peer may be asked. (So a
/// request that ended because every peer said that it answers no more
/// is not read as "nothing earlier", and a device with nobody it may
/// ask is not told that there is more to ask for.)
///
/// START IS SAID ON NO PEER'S WORD. A peer's answer that nothing is
/// earlier cannot be checked by anything the device holds, and one peer
/// can say it of any room: it is counted as an answer that gave nothing.
/// And A NAMED MESSAGE THAT IS MISSING never lets START be said, of the
/// device that made the room either: the line that names it is signed.
/// Whether it can be had is found by asking, so by itself it is MORE and
/// after a request that brought nothing NONE, as for any other.
///
/// NONE is not for ever: the caller forgets the request when what the
/// device holds changes or a peer comes that was not asked, and the state
/// is MORE again.
pub fn earlier(known: &Before, now_ms: u64, wait_ms: u64) -> Earlier {
    if known.not_kept {
        return Earlier::NotKept;
    }
    if known.made_here && !known.missing {
        return Earlier::Start;
    }
    let came_to = match known.asked.filter(|asked| asked.peers > 0) {
        None if known.peers == 0 => return Earlier::None,
        None => Earlier::More,
        Some(asked) => {
            let answered = asked
                .gave
                .saturating_add(asked.empty)
                .saturating_add(asked.unchecked);
            if answered < asked.peers && now_ms.saturating_sub(asked.at_ms) < wait_ms {
                return Earlier::Arriving;
            }
            match (asked.gave, asked.unchecked) {
                (0, 0) => Earlier::None,
                (0, _) => return Earlier::Unchecked,
                _ => Earlier::More,
            }
        }
    };
    // (MORE or NONE is what the asking came to. Neither is said while
    // nobody can be asked.)
    match known.again_ms {
        Some(again_ms) if again_ms > now_ms => Earlier::NotNow { again_ms },
        Some(_) => Earlier::More,
        None => came_to,
    }
}

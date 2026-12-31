//! THE ROOM A DEVICE KEEPS: everything one device holds of ONE public room,
//! and the only way anything gets into it or out of it ([`HeldRoom`]).
//!
//! Pure, like the judge (`crate::room`), which it uses as it is: it reads
//! no chain, no clock and no store and draws no random bytes. The time,
//! the writer's key and standing and the room's settings are handed in
//! with each call ([`Writer`]), and every call that changes the value
//! answers WHAT TO WRITE ([`Writes`]): the caller keeps the rows, and the
//! value is made again from them ([`HeldRoom::from_rows`]).
//!
//! TAKING IN ([`HeldRoom::take_line`], [`HeldRoom::take_note`]). The value
//! computes the id, knows whether it was seen, and asks the judge. What
//! the judge dropped is dropped. What it accepted is kept, unless the
//! holder has a reason of its own ([`Why`]). PASSED ON is only what
//! arrived live, was accepted, and was kept or changed something: nothing
//! dropped, nothing that arrived as history, and no note that says
//! nothing new. A writer's rate is charged for what is passed on and for
//! nothing else.
//!
//! WHAT IS KEPT. SLOTS, in one order, by ([`RoomKey`]) the line's time
//! (its milliseconds, then its counter) and then its id; at most `keep` of them (handed in at making, at least 2).
//! A slot is a LINE; or GONE, a line that was taken back: its text is not
//! in the value from that call on, the slot keeps its place and holds the
//! delete note; or ENDED, a line whose end has come: its place and its id
//! and nothing else. Over `keep`, the oldest slot leaves, whatever it is.
//! THE EDGE is the newest place the bound ever dropped. Nothing at or
//! under it is taken again, and it never moves back: so a line that was
//! held and taken back NEVER RETURNS, since its Gone slot leaves only as
//! the oldest, and then the edge is at or above it.
//!
//! MARKS are what is known of deletes of lines the value never held: the
//! delete note, by the note's time and then the line's id; at most `keep`
//! of them, the oldest leaves first, and one at or under the edge is
//! dropped. A mark shows a page nothing and takes no slot: a member that
//! sends deletes of ids nobody holds, for as long as it likes, pushes out
//! no line. While its mark is kept, the line is not taken if it comes.
//! THAT IS A LIMIT: a line the value never held can return when its mark
//! has left as the oldest of `keep`.
//!
//! A DELETE TAKES BACK A LINE DATED AT OR BEFORE THE NOTE, and one dated
//! before its line does nothing, in whichever order the two come: a note
//! that comes first gives the value no time for the line but its own. Of
//! two delete notes of one line the newer holds (the later time, and of
//! two of one time the larger id of the note), as of two pin notes.
//!
//! THE PIN. The holding pin note is kept, to be given on. The pinned line
//! is never the slot that leaves for the bound; it ends and is taken back
//! like any other. When the pin moves away from a slot at or under the
//! edge, that slot stood there for the pin alone and leaves at once. A
//! LIMIT: a line at or under the edge is not taken for being pinned (it
//! may be one that was taken back, and nothing is known of what the bound
//! dropped): of a pin that names one, a page reads the id and no line.
//!
//! THE END. Every call that changes the value is handed the time and
//! first turns the lines whose end has come ([`crate::room::line_end`],
//! as said when the line was taken) into Ended slots; nothing runs by
//! itself. What a page reads is asked with a time too and never shows an
//! ended line. An ended id that a held line names is known, not missing.
//! A LIMIT: a device that never held the ended line has no such slot; the
//! line is dropped by the judge if it comes, and its id stays missing
//! there.
//!
//! THE FLOOR is the lowest place the value was filled down to IN ORDER:
//! by a line handed in by itself, or by the lines that an answer gave in
//! their turn for what lies below the floor. What lies below it is asked
//! for from there down, so nothing between is passed by. A line that came
//! to stand below the floor otherwise (asked for by its id, or the pinned
//! line of a first answer, which goes before its turn) stands APART:
//! nothing is asked for its sake, a page is told that something is
//! missing above it, and the floor comes down past it in its time. The
//! floor is written (in the head), and never moves up.
//!
//! ASKED DOWN TO. The peer that answers judged a line when it took it;
//! the asker judges it now. A line whose author has since left the
//! room, was banned or was removed is given by every device that was
//! there and refused by every one that comes later. Such lines can fill
//! a whole answer, and then nothing of it is held and the floor stays.
//! So an answer to an ask for what lies below, whose lowest line in its
//! turn is not held, says the next ask FOR THE PEER THAT GAVE IT
//! ([`AnswerTook::more`]): what lies below that line. That peer is
//! followed down by itself from there, answer after answer, for as long
//! as it gives lines in their turn; the place it was asked down to is
//! its own, and no other peer is asked from it. THE FLOOR DOES NOT MOVE
//! FOR IT: what such an ask brings stands apart, and a page is still
//! told that something is missing above it, which is true. So a peer
//! that gives lines nobody holds at a low place hides nothing that
//! another peer has: the others are asked from the floor. With the edge
//! set, or of a peer that is spent, nothing is asked so.
//!
//! WIPED ([`HeldRoom::wipe`]). When the chain says that an account is
//! banned from the room, has left it or was removed, the caller says so
//! once and every line the value holds of that account leaves: it is
//! shown to nobody and given to nobody, and its slot is free. The
//! marks of that account's own deletes stay, as marks of nothing. The
//! edge does not move: the judge keeps the lines out from then on, and
//! takes them again if the account is a member again.
//!
//! ASKING ([`HeldRoom::ask`]). WANTED: the ids that lines name and the
//! value does not know, what the newest lines name first; and before
//! them the pinned message's, while the value does not know it. With a
//! RANGE: the NEWEST GAP, from the slot below the lowest of the lines in
//! a row that name unknown messages, up to that line. A gap that an
//! answer left as it was is passed over, and the next is asked. With no
//! gap left: everything below the floor (of a value that took nothing in
//! order: everything, a FIRST ASK), once; that is the request
//! `crate::room::earlier` reads, and only an answer to that ask is
//! counted for it, once for each peer asked. With the edge set nothing
//! below the floor is asked, and what the lowest lines name is what the
//! bound dropped. What is remembered of asking counts only while the
//! floor and the ids missed are what they were, and until a peer comes
//! that was not asked ([`HeldRoom::peer_came`]).
//!
//! ANSWERING ([`HeldRoom::answer`]). Only what a page of the answerer
//! reads: a line that is held and has not ended. To a first ask the pin
//! note and the pinned line, before anything else. Then the wanted: the
//! line; of one that was taken back, the delete note. Then the range's
//! lines, from its newest end; and the notes DATED inside the range: the
//! pin note, the delete notes of lines this device held, those of lines
//! it never held, each kind the newest first. No line after one that did
//! not go in (for `most`, the counts or the frame), and no note after
//! one that did not. WHOLE: nothing was left out. START: whole, of a
//! range with no `after`, by a device whose own state is Start.
//!
//! TAKING AN ANSWER ([`HeldRoom::take_answer`]). The caller hands the ask
//! back with it. Taken, as history, the notes before the lines: a line
//! whose id was wanted or whose place is inside the range; a note that
//! names a wanted id or is dated inside the range (a first ask's range
//! is everything). Nothing else ([`Why::NotAsked`]); and nothing of a
//! writer the caller knows nothing of ([`Why::UnknownWriter`]): it reads
//! of the writer and hands the answer in again, and only then is the
//! answer counted and does the floor come down. An answer taken twice
//! changes nothing the second time. IN THEIR TURN are the lines inside
//! a range that does not begin under the floor (an answer gives a range
//! from its newest end) that were not asked for by their ids, and of a
//! first answer not the line its pin note names: the floor comes down to
//! the lowest of them that is held. A line OUTSIDE what was asked brings
//! no floor down, though the value holds it: any peer could else answer
//! a gap's ask with a line that stands apart, and what lies between it
//! and the floor, which nobody asked for, would be read as filled.
//! A LIMIT: lines in a gap that an answer filled from its newest end are
//! asked on only while the lowest that came names another.
//!
//! THE CEILING, AND THE NOTES MADE SINCE ([`HeldRoom::ask_notes`]). A
//! note is dated when it is MADE, not where its line stands: a delete
//! made today of last week's line is dated today, where no gap is and
//! nothing below the floor reaches. A device that was there took it as
//! it was written. One that was away asks for it, of whoever kept it:
//! a note is its author's by its signature and its right is the chain's
//! word, so it is believed from any peer, and its author need not be
//! there.
//! THE CEILING is a time, written in the head: the notes dated up to it
//! were asked for and given. A ROUND of asking begins once after the
//! value is made or made again, and once after each
//! [`HeldRoom::peer_came`]: an ask for the NOTES ALONE (`RoomAsk::most`
//! 0) from the ceiling's time on; with no ceiling yet, from the
//! beginning. It is asked when a peer comes, never by a clock: the value
//! is handed no time for it.
//! ANSWERED ([`HeldRoom::answer`]) with the notes inside the stretch
//! (`RoomRange::noted`), the pin note, the delete notes of lines held
//! and those of lines never held alike: THE NEWEST FIRST, WHATEVER THEY
//! ARE, and no line. (To an ask that asks for lines too the notes go by
//! their kind, as said above. That order cannot be given on: an answer
//! cut among the deletes of held lines would be followed from there
//! down, and every mark dated above the cut would be passed by. So what
//! is given on is in ONE order, by the notes' places, and the cut is a
//! place.)
//! TAKEN ([`HeldRoom::take_answer`]) as history, each note judged like
//! any other. No line of such an answer is taken for its stretch, and
//! none is in its turn. EACH PEER IS FOLLOWED BY ITSELF: an answer of
//! `MAX_ANSWER_NOTES` notes may have more under it, and what became of
//! it says the next ask FOR THAT PEER ([`AnswerTook::more`]): the same
//! stretch, up to the place of the lowest note it gave. An answer of
//! fewer: that peer is DONE. A peer is asked at most `ROOM_NOTE_PAGES`
//! times in a round, which is every note an honest peer can hold; one
//! that still gives a full answer then is left. A peer that was not
//! asked is not followed and not counted.
//! THE CEILING RISES only when a peer is done: to the time of the newest
//! note that peer gave in the round which the judge believed (now, or
//! when the device first took it), less the judge's own window
//! (`ROOM_LIVE_WINDOW_MS`: a note dated that much before another may
//! still be on its way as it is written). IT IS CAPPED BY THE DEVICE'S
//! OWN TIME: a note dated later than the time the answer is taken at
//! counts as dated then, so a writer whose clock runs ahead puts no
//! ceiling above that time less the window, where a note may still be
//! on its way. A note outside what was asked is not judged and raises
//! nothing, whatever its date. A note dated later than the time handed
//! in and the window is refused by the judge, as history too
//! (`crate::room`): it raises nothing, and no ceiling stands above the
//! time an answer was taken at, less the window. NEVER ON A WORD THAT
//! NOTHING IS NEW: two devices that come back together and ask each
//! other first leave each other's ceiling where it was, and the peer
//! that has the notes is asked from there. It never moves back.
//! LIMITS. IF EVERY PEER ASKED IN ONE COMING-BACK LEAVES A NOTE OUT AND
//! ONE OF THEM GIVES A NEWER TRUE NOTE, LATER PEERS ARE NOT ASKED FOR
//! IT. A device learns only of the notes that a peer it asks kept: the
//! pin note that holds, and the deletes that its slots and its marks
//! hold. Of a peer that keeps more than a device of `ROOM_KEEP` can, the
//! oldest are not asked for. And the notes dated within the window under
//! the ceiling's note, or under the time it was taken at if that is
//! earlier, are given again in every round.
//!
//! THE LINES WRITTEN SINCE ([`HeldRoom::ask_newer`]). A line names the
//! lines before it, so a device learns that lines are missing as soon as
//! ONE newer line comes. If nobody writes after, none comes: no gap is
//! known, and nothing below the floor reaches above the newest slot. So
//! once after the value is made or made again, and once after each
//! [`HeldRoom::peer_came`], it asks for WHAT STANDS ABOVE ITS NEWEST
//! SLOT: an ask like any other, with a stretch and no ids, answered and
//! taken as any other is. The answer gives the stretch from its newest
//! end. Where more was written than an answer holds, the lowest line
//! that came names one the device does not hold: that is a gap, and
//! [`HeldRoom::ask`] asks it down as it does every gap. A value with no
//! slot asks nothing here: its first ask is for everything. It is asked
//! when a peer comes, never by a clock.
//! LIMITS. A peer can leave lines out, as in any answer; the next peer
//! that comes is asked again. A line dated under the newest slot (one
//! writer's clock may be ahead of another's by the judge's window) is
//! not in the stretch: it comes when a line that came names it. And a
//! gap is known only by what lines name: under a line that names
//! nothing, nothing is asked.
//!
//! WRITING ([`HeldRoom::to_write`]). What a line written on this device
//! at a time carries: THE TIME is the device's own clock, and where a
//! held line stands at that millisecond or the device wrote there before,
//! the next counter after it; so a line stands after every line its
//! writer held that is not dated later than the writer's clock, its own
//! earlier lines among them. A line dated later than the device's clock
//! moves nothing: one writer's fast clock does not pull another's
//! forward. IT NAMES the newest lines that a page reads and no held line
//! names, at most `MAX_ROOM_PARENTS`, and of them only lines not dated
//! later than the device's clock. That is the writer's rule: no line is
//! refused for what it names (`crate::room`).
//!
//! EVERY BOUND, and what holds it:
//! - slots (lines, Gone, Ended together): `keep`, by the oldest leaving;
//! - marks: `keep`, by the oldest leaving;
//! - the edge and the floor: one place each; the ceiling: one time;
//!   the place each peer was asked down to: one a peer, of at most
//!   `ROOM_ASK_PEERS`;
//! - the round of asking for notes: of each of at most `ROOM_ASK_PEERS`
//!   peers, three numbers; whether the lines written since were asked
//!   for: one bit;
//! - the delete note of a Gone slot or a mark: one each; the pin note: one;
//! - which lines are whose, for the rate by their dates: one place a
//!   Line slot; the lines taken from each peer: one number a peer, of at
//!   most `ROOM_ASK_PEERS`;
//! - the writers' rates: `ROOM_RATES`. A writer with nothing on account
//!   is let go, and NO WRITER THAT HAS ANYTHING ON ACCOUNT IS PUT OUT for
//!   another: a live line or note of one more writer is not taken
//!   ([`Why::Busy`]). So a writer has a burst again only when the rule
//!   itself gives it one. (An interval of an hour keeps a writer on
//!   account for up to ten hours: a device hears at most `ROOM_RATES`
//!   writers live in that time.) The counts of the notes written by a
//!   right are kept apart, as many again; they clear within ten seconds,
//!   so what members write never keeps an administrator's note out;
//! - what is remembered of asking: one request, and the ids missed when
//!   it was noted, at most `keep` times `MAX_ROOM_PARENTS`; the ids that
//!   held lines name and the lines no held line names: as many again;
//! - seen: nothing of its own. A line is seen while its slot is a Line or
//!   Ended; a note while it is the holding pin note or the note of a Gone
//!   slot or a mark. What could come again otherwise is stopped by a rule:
//!   the edge, [`Why::TakenBack`], [`Why::Older`].
//!
//! Each thing a writer has believed live costs its rate once and takes at
//! most one slot or one mark, so a member writing as fast as its rate
//! allows moves the bounds by nothing.
//!
//! HISTORY IS HELD TO ITS WRITER'S RATE BY THE LINES' OWN DATES. What
//! comes live costs its writer its rate as it arrives (`crate::room`).
//! What comes in an answer arrives when its giver likes, so it is held
//! by what the value holds and by no clock: of one writer no more than
//! `ROOM_RATE_BURST` lines, and then one for each interval, may stand in
//! any stretch of time; a line that would make it more is left
//! ([`Why::PastRate`]). The interval is the one in force now. So nobody
//! puts more of its lines into a stretch of a room, through whatever
//! peer, than it could have written there live. Said plainly: after the
//! interval is made longer, a device that comes later is given of each
//! writer's earlier lines only as many as the new interval allows.
//! LIMITS: a line that was taken back or has ended is counted no more.
//! And a writer whose own device was made again has its burst forgiven
//! there (below): lines of a second burst stand on the devices that
//! heard them live, and are left by those that come later.
//! AND NO MORE LINES ARE TAKEN FROM ONE PEER, between two of its comings
//! ([`HeldRoom::peer_came`]), than the value keeps: a line it gives
//! after that, which would else be taken, is left ([`Why::Enough`]),
//! and it need be asked no more ([`HeldRoom::spent`]). A peer has a number under `ROOM_ASK_PEERS`,
//! which is the caller's for it from its coming on.
//!
//! ROWS. Row 0 is the head; every slot and every mark is one row, at the
//! lowest free number from 1; the head says the highest in use, so one
//! room is read alone by its numbers. A call that takes a line or a note
//! puts at most 2 rows and drops at most 2, and beyond those: one put for
//! each line that ended by the time handed in, and one drop for each mark
//! that a risen edge passed. An answer taken writes what its notes and
//! its lines write one by one, as one answer. NOT WRITTEN: the writers'
//! rates, what is remembered of asking, the round of asking for notes,
//! whether the lines written since were asked for, how many lines
//! each peer gave, and where each was asked down to. A value made
//! again has every writer with nothing on account (a burst is forgiven),
//! and has asked nothing: its round is to begin, and it asks for the
//! lines written since.
//!
//! TWO VALUES THAT TOOK THE SAME accepted lines and notes show a page the
//! same, in whatever order they came, WHILE NEITHER HAS DROPPED FOR ITS
//! BOUND. At the bound the order tells: a line taken back after it was
//! held keeps a slot, one taken back before it came keeps none.

use crate::clear::{room_line_id, room_note_id};
use crate::keys::PinnedKey;
use crate::room::{
    believe_note, earlier, judge_line, line_end, rate_interval, Accepted, Arrival, Asked, Before,
    Dropped, Earlier, Judged, Pinned, Rate, Reception, Room, Standing, WorkAsked,
};
use crate::wire::{
    pack, Account, RoomAnswer, RoomAsk, RoomDelete, RoomGone, RoomHead, RoomImage, RoomKept,
    RoomKey, RoomLine, RoomLineSigned, RoomName, RoomNote, RoomNoteWhat, RoomRange, RoomRow,
    RoomRowWhat,
    MAX_ANSWER_NOTES, MAX_ROOM_PARENTS, MAX_ROOM_WANTED, ROOM_ASK_PEERS, ROOM_LIVE_WINDOW_MS,
    ROOM_NOTE_PAGES, ROOM_RATES, ROOM_RATE_BURST, ROOM_RATE_EVERY_MS,
};
use crate::Id;
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

/// What the caller read of a writer, for the line or the note handed in
/// with it: the key row, the standing, and the room's settings
/// (`crate::room::Room`; which of them is read for the record's own date
/// and which now: `crate::room`).
///
/// THE KEY ROW IS THE CHAIN'S CURRENT ONE. For a line that comes live the
/// caller hands in the row the chain has now, never one it kept from
/// before: a key that was replaced because it leaked then signs nothing
/// that is taken (the judge refuses a line that names another version
/// than the row's). HISTORY the same: the chain keeps one row an account,
/// so a line signed under an earlier version cannot be checked by a
/// device that comes after the key was replaced, and is not taken there
/// ([`Why::UnknownWriter`] or the judge's "another version"). Devices
/// that took it before keep it. Said plainly: replacing a chat key cuts
/// newcomers off from that account's earlier lines.
///
/// ONE RECORD AT A TIME. A writer's rates are read, judged by and written
/// inside one call of [`HeldRoom::take_line`] or [`HeldRoom::take_note`],
/// and an answer is taken record by record through the same door: two
/// lines of one writer are never judged against one reading.
#[derive(Debug, Clone, Copy)]
pub struct Writer {
    pub key: PinnedKey,
    pub standing: Standing,
    pub admins_only: bool,
    pub wait_ms: u64,
    pub timer: u32,
    pub every_ms: u64,
    /// The work asked of a line: the effort in force at the line's date,
    /// and the block the line names as the chain has it
    /// (`crate::room::WorkAsked`). For a note: the default.
    pub work: WorkAsked,
}

/// What a line written on this device carries ([`HeldRoom::to_write`]):
/// its time, and the lines it names, in the order of their ids.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Writing {
    pub at_ms: u64,
    pub tick: u16,
    pub parents: Vec<Id>,
}

/// A reason of the holder's own not to take what the judge accepted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// A line that the value knows was taken back.
    TakenBack,
    /// At or under the edge, or older than everything a full value holds.
    BeyondKept,
    /// Live, and `ROOM_RATES` other writers are on account.
    Busy,
    /// In an answer: with it, more lines of its writer would stand in a
    /// stretch of time than the writer's rate allows there.
    PastRate,
    /// In an answer of a peer that gave, since it came, as many lines as
    /// the value keeps: it would else have been taken.
    Enough,
    /// A note that is not newer than the one that holds.
    Older,
    /// A delete dated before the line it names.
    BeforeItsLine,
    /// A delete that names a note the value holds.
    NotALine,
    /// A delete of a line whose end has come.
    LineEnded,
    /// In an answer, and not what the ask it answers asked for.
    NotAsked,
    /// In an answer, by a writer of whom the caller knows nothing yet.
    UnknownWriter,
    /// In an answer, and dated before the chain's log of the room's
    /// changes reaches: it could not be checked, and is refused as
    /// history ([`Reads::BeyondReach`]).
    Unchecked,
}

/// What the caller read of a writer FOR A RECORD'S OWN DATE, for a record
/// of an answer.
#[derive(Debug, Clone, Copy)]
pub enum Reads {
    /// What the chain says of it for that date.
    Writer(Writer),
    /// Nothing yet: the caller reads the chain and hands the answer in
    /// again. Until then the answer is counted for nothing.
    NotYet,
    /// The chain's log of the room's changes does not reach that date:
    /// which settings were in force and which rights the writer held
    /// could not be checked. The record is refused as history, for good:
    /// never a guess, and never "unknown means held".
    BeyondReach,
}

impl From<Option<Writer>> for Reads {
    fn from(read: Option<Writer>) -> Reads {
        read.map_or(Reads::NotYet, Reads::Writer)
    }
}

impl From<Writer> for Reads {
    fn from(read: Writer) -> Reads {
        Reads::Writer(read)
    }
}

/// What became of a line or a note that was handed in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// Accepted, and kept: a line has its slot; a note holds.
    Kept,
    /// The judge dropped it.
    Dropped(Dropped),
    /// The judge accepted it, and the holder did not take it.
    Left(Why),
}

/// What the caller's store is to do after a call: the rows to put, and
/// the numbers of the rows to drop. No number is in both, and none is
/// there twice.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Writes {
    pub put: Vec<RoomRow>,
    pub drop: Vec<u32>,
}

impl Writes {
    fn put(&mut self, row: RoomRow) {
        self.drop.retain(|n| *n != row.n);
        self.put.retain(|put| put.n != row.n);
        self.put.push(row);
    }

    fn dropped(&mut self, n: u32) {
        self.put.retain(|put| put.n != n);
        self.drop.push(n);
    }
}

/// The answer to a line or a note handed in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Took {
    pub what: Outcome,
    /// Whether the device hands it to its neighbours.
    pub pass_on: bool,
    pub writes: Writes,
}

/// What became of an answer handed in: of each of its notes and of each
/// of its lines, in their order there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnswerTook {
    pub notes: Vec<Outcome>,
    pub lines: Vec<Outcome>,
    pub writes: Writes,
    /// The next ask FOR THE PEER THAT GAVE THIS ANSWER, and for no other.
    /// It answered an ask for notes alone with as many as an answer
    /// holds, and may hold more under the last; or it answered an ask
    /// for what lies below with lines of which the lowest is not held,
    /// and is asked for what lies below that one. The caller sends it
    /// to that peer, and hands it back with the peer's answer.
    pub more: Option<RoomAsk>,
}

/// A round of asking for the notes made since. In memory only.
#[derive(Debug, Clone)]
struct Round {
    /// Where its asks begin: the ceiling's time when the round began.
    after: RoomKey,
    /// How many peers were asked: at most `ROOM_ASK_PEERS`.
    peers: u32,
    /// What each of them gave, by its number.
    gave: BTreeMap<u32, Gave>,
}

/// What one peer gave in a round.
#[derive(Debug, Clone, Copy, Default)]
struct Gave {
    /// Its answers that were counted, and where the lowest of them ended
    /// (the `before` of its ask): an answer to an ask that does not end
    /// lower was counted before.
    pages: u32,
    before: Option<RoomKey>,
    /// The time of the newest believed note among them.
    newest: Option<u64>,
}

/// Whether the judge accepted a note that was asked for, of a writer the
/// caller knows: now, or when the device first took it. (What the holder
/// left for a reason of its own, the judge had accepted.)
fn believed(what: &Outcome) -> bool {
    match what {
        Outcome::Kept | Outcome::Left(_) | Outcome::Dropped(Dropped::Seen) => true,
        Outcome::Dropped(_) => false,
    }
}

/// What the value remembers of its asking. In memory only.
#[derive(Debug, Clone, Default)]
struct Asking {
    /// What the value held when this was noted: its floor, and the ids
    /// it missed. While it holds otherwise, none of this counts.
    floor: Option<RoomKey>,
    missing: Vec<Id>,
    /// The request for what lies below the floor; and the peers
    /// asked whose answers were counted, a bit each by its number.
    request: Option<(Asked, u64)>,
    /// No gap at or above this place is asked for: an answer left the
    /// newest of them as it was.
    passed: Option<RoomKey>,
    /// The pinned message was asked for by this id.
    pin: Option<Id>,
}

/// A line as a page reads it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shown<'a> {
    pub id: Id,
    pub author: Account,
    /// Its time: the milliseconds, and the counter beside them.
    pub at_ms: u64,
    pub tick: u16,
    /// 0: a line of text. Else the reaction it is to the line `reply_to`
    /// names (`RoomLineSigned::reaction`).
    pub reaction: u8,
    pub text: &'a str,
    pub reply_to: Option<Id>,
    /// The image it names.
    pub image: Option<&'a RoomImage>,
    /// Something before this line is missing: it names a message the
    /// value does not know, and it is the lowest of the lines in a row
    /// that do. Never said of the lowest slot of all: what lies before
    /// that is [`HeldRoom::earlier`]'s to say.
    pub gap: bool,
}

#[derive(Debug, Clone)]
enum Slot {
    /// The line, and its end as said when it was taken.
    Line(RoomLine, Option<u64>),
    /// The delete note that holds, and its id.
    Gone(Id, RoomNote),
    Ended,
}

/// Everything a device holds of one public room. See the module.
#[derive(Debug, Clone)]
pub struct HeldRoom {
    name: RoomName,
    keep: u32,
    made_here: bool,
    /// Each with its row's number.
    slots: BTreeMap<RoomKey, (u32, Slot)>,
    /// By the note's time and the line's id: the row's number, the note's
    /// id, the note.
    marks: BTreeMap<RoomKey, (u32, Id, RoomNote)>,
    edge: Option<RoomKey>,
    floor: Option<RoomKey>,
    ceiling: Option<u64>,
    pin: Option<RoomNote>,
    // Made from those.
    pinned: Pinned,
    /// A slot's place by its line's id; a mark's by its line's id.
    ids: BTreeMap<Id, RoomKey>,
    marked: BTreeMap<Id, RoomKey>,
    /// The ids of the delete notes held.
    notes: BTreeSet<Id>,
    /// The Line slots that end, by their end.
    ends: BTreeSet<(u64, RoomKey)>,
    /// The ids that Line slots name, each with how many name it; and the
    /// Line slots that none names.
    named: BTreeMap<Id, u32>,
    tips: BTreeSet<RoomKey>,
    /// The Line slots by their writers.
    wrote: BTreeSet<(Account, RoomKey)>,
    /// The highest row number in use, and the free ones under it.
    top: u32,
    free: BTreeSet<u32>,
    // In memory only.
    rates: BTreeMap<Account, Rate>,
    /// The counts of the notes written by a right, by writer
    /// (`Reception::by_right`).
    rights: BTreeMap<Account, Rate>,
    asking: Asking,
    /// None: the round of asking for notes is to begin.
    round: Option<Round>,
    /// The lines written since were asked for, since a peer last came.
    newer: bool,
    /// How many lines were taken from each peer since it came, by its
    /// number.
    taken: BTreeMap<u32, u32>,
    /// The place each peer was asked down to, below the floor: where its
    /// own ask for what lies below ends.
    down: BTreeMap<u32, RoomKey>,
}

/// Under every line's place.
const FIRST: RoomKey = RoomKey {
    at_ms: 0,
    tick: 0,
    id: [0; 16],
};

impl HeldRoom {
    /// A room of which nothing is held yet, and its first row. `keep`: the
    /// most slots, and the most marks; at least 2 (`ROOM_KEEP` is the
    /// caller's default). `made_here`: this device made the room.
    pub fn new(name: RoomName, keep: u32, made_here: bool) -> (HeldRoom, Writes) {
        let room = HeldRoom {
            name,
            keep: keep.max(2),
            made_here,
            slots: BTreeMap::new(),
            marks: BTreeMap::new(),
            edge: None,
            floor: None,
            ceiling: None,
            pin: None,
            pinned: Pinned::default(),
            ids: BTreeMap::new(),
            marked: BTreeMap::new(),
            notes: BTreeSet::new(),
            ends: BTreeSet::new(),
            named: BTreeMap::new(),
            tips: BTreeSet::new(),
            wrote: BTreeSet::new(),
            top: 0,
            free: BTreeSet::new(),
            rates: BTreeMap::new(),
            rights: BTreeMap::new(),
            asking: Asking::default(),
            round: None,
            newer: false,
            taken: BTreeMap::new(),
            down: BTreeMap::new(),
        };
        let writes = Writes {
            put: vec![room.head()],
            drop: vec![],
        };
        (room, writes)
    }

    /// The value again, from the rows written for the room `name`; rows of
    /// other rooms are passed over. None: the room has no head among them.
    pub fn from_rows(name: &RoomName, rows: impl IntoIterator<Item = RoomRow>) -> Option<HeldRoom> {
        let rows: Vec<RoomRow> = rows.into_iter().filter(|row| row.room == *name).collect();
        let head = rows.iter().find_map(|row| match &row.what {
            RoomRowWhat::Head(head) => Some(head.clone()),
            _ => None,
        })?;
        let (mut room, _) = HeldRoom::new(name.clone(), head.keep, head.made_here);
        room.edge = head.edge;
        room.floor = head.floor;
        room.ceiling = head.ceiling;
        room.top = head.top;
        room.free = (1..=head.top).collect();
        if let Some(note) = head.pin {
            // (A row holds what the judge accepted before it was written:
            // the pin is as the note says, and a head with a pin note
            // that says no pin, or has no id, is no head of this value.)
            let RoomNoteWhat::Pin(message) = note.note.what else {
                return None;
            };
            room.pinned = Pinned {
                at_ms: note.note.at_ms,
                tick: note.note.tick,
                note: room_note_id(&note.note).ok()?,
                message,
            };
            room.pin = Some(note);
        }
        for row in rows {
            room.free.remove(&row.n);
            match row.what {
                RoomRowWhat::Head(_) => {}
                RoomRowWhat::Line(kept) => {
                    room.ends.extend(kept.end.map(|end| (end, kept.key)));
                    room.ids.insert(kept.key.id, kept.key);
                    room.line_stands(kept.key, &kept.line.line);
                    room.slots
                        .insert(kept.key, (row.n, Slot::Line(kept.line, kept.end)));
                }
                RoomRowWhat::Gone(gone) => {
                    room.ids.insert(gone.key.id, gone.key);
                    room.notes.insert(gone.note_id);
                    room.slots
                        .insert(gone.key, (row.n, Slot::Gone(gone.note_id, gone.note)));
                }
                RoomRowWhat::Ended(key) => {
                    room.ids.insert(key.id, key);
                    room.slots.insert(key, (row.n, Slot::Ended));
                }
                RoomRowWhat::Mark(mark) => {
                    room.marked.insert(mark.key.id, mark.key);
                    room.notes.insert(mark.note_id);
                    room.marks
                        .insert(mark.key, (row.n, mark.note_id, mark.note));
                }
            }
        }
        Some(room)
    }

    /// Every row of the value, by its number: what a store holds that took
    /// every [`Writes`] the value answered.
    pub fn rows(&self) -> Vec<RoomRow> {
        let mut rows = vec![self.head()];
        rows.extend(
            self.slots
                .iter()
                .map(|(key, (n, slot))| self.slot_row(key, *n, slot)),
        );
        rows.extend(
            self.marks
                .iter()
                .map(|(key, (n, note_id, note))| self.mark_row(key, *n, note_id, note)),
        );
        rows.sort_by_key(|row| row.n);
        rows
    }

    // -------------------------------------------------------------- rows

    fn row(&self, n: u32, what: RoomRowWhat) -> RoomRow {
        RoomRow {
            room: self.name.clone(),
            n,
            what,
        }
    }

    fn head(&self) -> RoomRow {
        self.row(
            0,
            RoomRowWhat::Head(RoomHead {
                keep: self.keep,
                made_here: self.made_here,
                edge: self.edge,
                pin: self.pin.clone(),
                top: self.top,
                floor: self.floor,
                ceiling: self.ceiling,
            }),
        )
    }

    fn slot_row(&self, key: &RoomKey, n: u32, slot: &Slot) -> RoomRow {
        let what = match slot {
            Slot::Line(line, end) => RoomRowWhat::Line(RoomKept {
                key: *key,
                line: line.clone(),
                end: *end,
            }),
            Slot::Gone(note_id, note) => RoomRowWhat::Gone(RoomGone {
                key: *key,
                note_id: *note_id,
                note: note.clone(),
            }),
            Slot::Ended => RoomRowWhat::Ended(*key),
        };
        self.row(n, what)
    }

    fn mark_row(&self, key: &RoomKey, n: u32, note_id: &Id, note: &RoomNote) -> RoomRow {
        self.row(
            n,
            RoomRowWhat::Mark(RoomGone {
                key: *key,
                note_id: *note_id,
                note: note.clone(),
            }),
        )
    }

    /// The lowest free row number.
    fn number(&mut self) -> u32 {
        match self.free.pop_first() {
            Some(n) => n,
            None => {
                self.top += 1;
                self.top
            }
        }
    }

    /// A row is dropped and its number is free.
    fn release(&mut self, n: u32, writes: &mut Writes) {
        writes.dropped(n);
        if n < self.top {
            self.free.insert(n);
            return;
        }
        self.top -= 1;
        while self.free.remove(&self.top) {
            self.top -= 1;
        }
    }

    /// The head is written when it is not what it was before the call.
    fn close(&self, head: RoomRow, mut writes: Writes) -> Writes {
        let now = self.head();
        if now != head {
            writes.put(now);
        }
        writes
    }

    // ------------------------------------------------- slots and marks

    /// A slot stands at `key`, as row `n`: new, or in the place of what
    /// stood there.
    fn put_slot(&mut self, key: RoomKey, n: u32, slot: Slot, writes: &mut Writes) {
        writes.put(self.slot_row(&key, n, &slot));
        self.slots.insert(key, (n, slot));
    }

    /// A slot leaves, whatever it is: nothing of it stays.
    fn remove_slot(&mut self, key: &RoomKey, writes: &mut Writes) {
        let Some((n, slot)) = self.slots.remove(key) else {
            return;
        };
        self.ids.remove(&key.id);
        match slot {
            Slot::Line(line, end) => {
                self.ends.extend_remove(end, key);
                self.line_left(*key, &line.line);
            }
            Slot::Gone(note_id, _) => {
                self.notes.remove(&note_id);
            }
            Slot::Ended => {}
        }
        self.release(n, writes);
    }

    /// A Line slot stands at `key`: it is its writer's, what it names is
    /// named once more, and it is a line that none names unless a held
    /// line names it.
    fn line_stands(&mut self, key: RoomKey, line: &RoomLineSigned) {
        self.wrote.insert((line.author, key));
        if !self.named.contains_key(&key.id) {
            self.tips.insert(key);
        }
        for parent in &line.parents {
            *self.named.entry(*parent).or_default() += 1;
            if let Some(at) = self.ids.get(parent) {
                self.tips.remove(at);
            }
        }
    }

    /// The Line slot at `key` is a line no longer (it left, was taken
    /// back, or ended): its writer has one less, what it named is named
    /// once less, and a held line that none names now is one of those
    /// again.
    fn line_left(&mut self, key: RoomKey, line: &RoomLineSigned) {
        self.wrote.remove(&(line.author, key));
        self.tips.remove(&key);
        for parent in &line.parents {
            let Some(count) = self.named.get_mut(parent) else {
                continue;
            };
            *count -= 1;
            if *count > 0 {
                continue;
            }
            self.named.remove(parent);
            let at = self.ids.get(parent).copied();
            if let Some(at) = at.filter(|at| matches!(self.slots.get(at), Some((_, Slot::Line(..))))) {
                self.tips.insert(at);
            }
        }
    }

    fn remove_mark(&mut self, key: &RoomKey, writes: &mut Writes) {
        if let Some((n, note_id, _)) = self.marks.remove(key) {
            self.marked.remove(&key.id);
            self.notes.remove(&note_id);
            self.release(n, writes);
        }
    }

    /// Whether a mark may stand at `key`: above the edge, and not older
    /// than every one of a full set (it would leave as it comes).
    fn mark_fits(&self, key: &RoomKey) -> bool {
        let full = self.marks.len() >= self.keep as usize;
        !self.edge.is_some_and(|edge| *key <= edge)
            && !(full && self.marks.keys().next().is_some_and(|oldest| key < oldest))
    }

    /// A mark stands at `key`; of a full set the oldest leaves for it.
    fn put_mark(&mut self, key: RoomKey, note_id: Id, note: RoomNote, writes: &mut Writes) {
        if self.marks.len() >= self.keep as usize {
            if let Some(oldest) = self.marks.keys().next().copied() {
                self.remove_mark(&oldest, writes);
            }
        }
        let n = self.number();
        writes.put(self.mark_row(&key, n, &note_id, &note));
        self.marked.insert(key.id, key);
        self.notes.insert(note_id);
        self.marks.insert(key, (n, note_id, note));
    }

    /// The edge rises to `key`, and the marks it passes leave. (It never
    /// moves back: what calls this hands in a place above the edge. Every
    /// slot the bound may drop stands above it, and so does a line that is
    /// older than the oldest of a full value and not under the edge.)
    fn raise_edge(&mut self, key: RoomKey, writes: &mut Writes) {
        self.edge = Some(key);
        while let Some(mark) = self
            .marks
            .keys()
            .next()
            .copied()
            .filter(|mark| *mark <= key)
        {
            self.remove_mark(&mark, writes);
        }
    }

    /// The oldest slot that the bound may drop: never the pinned line's.
    fn oldest_unpinned(&self) -> Option<RoomKey> {
        self.slots
            .keys()
            .find(|key| Some(key.id) != self.pinned.message)
            .copied()
    }

    /// The lines whose end has come are lines no longer: their slots stay,
    /// bare.
    fn end_lines(&mut self, now_ms: u64, writes: &mut Writes) {
        while let Some((end, key)) = self.ends.first().copied().filter(|(end, _)| *end <= now_ms) {
            self.ends.remove(&(end, key));
            let Some((n, was)) = self.slots.remove(&key) else {
                continue;
            };
            if let Slot::Line(line, _) = was {
                self.line_left(key, &line.line);
            }
            self.put_slot(key, n, Slot::Ended, writes);
        }
    }

    /// The line that was pinned is pinned no longer. A slot at or under
    /// the edge stood there for the pin alone: it leaves now, whatever it
    /// is, and the edge holds it out from then on.
    fn unpinned(&mut self, was: Id, writes: &mut Writes) {
        let under = |key: &RoomKey| self.edge.is_some_and(|edge| *key <= edge);
        if let Some(key) = self.ids.get(&was).copied().filter(under) {
            self.remove_slot(&key, writes);
        }
    }

    // ---------------------------------------------------------- taking in

    fn judged<R>(
        &self,
        by: &Writer,
        arrival: Arrival,
        now_ms: u64,
        seen: bool,
        author: Account,
        judge: impl FnOnce(&Reception) -> R,
    ) -> R {
        judge(&Reception {
            room: Room {
                name: &self.name,
                admins_only: by.admins_only,
                wait_ms: by.wait_ms,
                timer: by.timer,
                every_ms: by.every_ms,
                work: by.work,
            },
            key: &by.key,
            standing: by.standing,
            arrival,
            now_ms,
            seen,
            rate: self.rates.get(&author).copied().unwrap_or_default(),
            by_right: self.rights.get(&author).copied().unwrap_or_default(),
        })
    }

    /// Whether what a live line or note would count in can be kept: its
    /// writer is on account there, or a place is free once the writers
    /// with nothing on account are let go. `taken`: the judge's word, and
    /// `was`: the writer's two rates before it.
    fn has_rate(&mut self, writer: Account, by: &Writer, taken: &Accepted, now_ms: u64) -> bool {
        if taken.arrival != Arrival::Live {
            return true;
        }
        // (Which of the two counts moved; a note by a right moves its own.)
        let by_right = self.rights.get(&writer).copied().unwrap_or_default() != taken.by_right;
        let (kept, every) = match by_right {
            true => (&mut self.rights, ROOM_RATE_EVERY_MS),
            false => (&mut self.rates, rate_interval(by.every_ms)),
        };
        if kept.contains_key(&writer) || kept.len() < ROOM_RATES {
            return true;
        }
        kept.retain(|_, rate| rate.on_account(now_ms, every) > 0);
        kept.len() < ROOM_RATES
    }

    /// Whether one more line of `writer` dated `at_ms` leaves the lines
    /// that stand of it WITHIN ITS RATE BY THEIR OWN DATES: in no stretch
    /// of time more than `ROOM_RATE_BURST` and one for each interval of
    /// the stretch. No clock is read.
    ///
    /// (With its lines in order, the k-th dated t(k), the rule is that no
    /// t(i) - i * interval is more than a burst less one, times the
    /// interval, over that of a later line. Only a pair with the new line
    /// between its two, or as one of them, can be new.)
    fn within_rate(&self, writer: Account, at_ms: u64, every_ms: u64) -> bool {
        let every = i128::from(rate_interval(every_ms).max(1));
        let stands = self.wrote.range((writer, FIRST)..=(writer, RoomKey::LAST));
        let mut dates: Vec<u64> = stands.map(|(_, key)| key.at_ms).collect();
        let place = dates.partition_point(|date| *date <= at_ms);
        dates.insert(place, at_ms);
        let level = |k: usize| i128::from(dates[k]) - k as i128 * every;
        let high = (0..=place).map(level).max();
        let low = (place..dates.len()).map(level).min();
        let burst = i128::from(ROOM_RATE_BURST) - 1;
        !high
            .zip(low)
            .is_some_and(|(high, low)| high - low > burst * every)
    }

    /// Kept: and what came live costs its writer its rate (`taken`: as the
    /// judge said its rates are after this one). History costs nothing and
    /// takes no place on account.
    fn charged(&mut self, writer: Account, taken: &Accepted) -> Outcome {
        if taken.arrival == Arrival::Live {
            if taken.rate != Rate::default() {
                self.rates.insert(writer, taken.rate);
            }
            if taken.by_right != Rate::default() {
                self.rights.insert(writer, taken.by_right);
            }
        }
        Outcome::Kept
    }

    /// How many writers are on account just now: at most `ROOM_RATES`.
    pub fn on_account(&self) -> usize {
        self.rates.len()
    }

    /// The time is `now_ms`: the lines whose end has come are removed.
    /// (Every taking call does this first.)
    pub fn at(&mut self, now_ms: u64) -> Writes {
        let head = self.head();
        let mut writes = Writes::default();
        self.end_lines(now_ms, &mut writes);
        self.close(head, writes)
    }

    /// WHAT THE VALUE HOLDS OF ONE WRITER IS DROPPED: the chain says that
    /// `author` is banned from the room, has left it or was removed.
    /// Every line of that account leaves, whatever it is to the room (the
    /// pinned line too: a page reads the pin's id and no line), and its
    /// slot is free. Its own deletes stay as they are held. See the
    /// module.
    pub fn wipe(&mut self, author: Account) -> Writes {
        let head = self.head();
        let mut writes = Writes::default();
        let its = self.wrote.range((author, FIRST)..=(author, RoomKey::LAST));
        let lines: Vec<RoomKey> = its.map(|(_, key)| *key).collect();
        for key in lines {
            self.remove_slot(&key, &mut writes);
        }
        self.close(head, writes)
    }

    /// A line of the room reached this device. `by`: what the caller read
    /// of its author for its time.
    pub fn take_line(
        &mut self,
        line: &RoomLine,
        by: &Writer,
        arrival: Arrival,
        now_ms: u64,
    ) -> Took {
        let head = self.head();
        let mut writes = Writes::default();
        self.end_lines(now_ms, &mut writes);
        let what = self.line_in(line, by, arrival, None, now_ms, &mut writes);
        // (A line handed in by itself is in its order, by the caller's word.)
        if let Some(id) = room_line_id(&line.line)
            .ok()
            .filter(|_| what == Outcome::Kept)
        {
            self.reached(RoomKey::of(&line.line, id));
        }
        Took {
            what,
            pass_on: arrival == Arrival::Live && what == Outcome::Kept,
            writes: self.close(head, writes),
        }
    }

    /// A note on a message of the room reached this device.
    pub fn take_note(
        &mut self,
        note: &RoomNote,
        by: &Writer,
        arrival: Arrival,
        now_ms: u64,
    ) -> Took {
        let head = self.head();
        let mut writes = Writes::default();
        self.end_lines(now_ms, &mut writes);
        let what = self.note_in(note, by, arrival, now_ms, &mut writes);
        Took {
            what,
            pass_on: arrival == Arrival::Live && what == Outcome::Kept,
            writes: self.close(head, writes),
        }
    }

    /// `from`: the peer in whose answer the line came; none: it came by
    /// itself.
    fn line_in(
        &mut self,
        line: &RoomLine,
        by: &Writer,
        arrival: Arrival,
        from: Option<u32>,
        now_ms: u64,
        writes: &mut Writes,
    ) -> Outcome {
        let author = line.line.author;
        let id = room_line_id(&line.line);
        let held = id
            .as_ref()
            .ok()
            .and_then(|id| self.ids.get(id))
            .and_then(|key| self.slots.get(key))
            .map(|(_, slot)| slot);
        let seen = matches!(held, Some(Slot::Line(..) | Slot::Ended));
        let taken_back = matches!(held, Some(Slot::Gone(..)));
        let judged = self.judged(by, arrival, now_ms, seen, author, |at| judge_line(line, at));
        let (taken, id) = match (judged, id) {
            (Judged::Dropped(why), _) => return Outcome::Dropped(why),
            // (An accepted line has an id.)
            (Judged::Accepted(_), Err(why)) => return Outcome::Dropped(Dropped::Unsigned(why)),
            (Judged::Accepted(taken), Ok(id)) => (taken, id),
        };
        let key = RoomKey::of(&line.line, id);
        let mark = self.marked.get(&id).copied();
        if taken_back || mark.is_some_and(|mark| mark.time() >= key.time()) {
            return Outcome::Left(Why::TakenBack);
        }
        if self.edge.is_some_and(|edge| key <= edge) {
            return Outcome::Left(Why::BeyondKept);
        }
        // History is held to its writer's rate by the lines' own dates.
        let history = taken.arrival == Arrival::History;
        if history && !self.within_rate(author, key.at_ms, by.every_ms) {
            return Outcome::Left(Why::PastRate);
        }
        // The slot that leaves for this one, where the value is full: the
        // oldest but the pinned line's, and never the pinned line itself.
        let full = self.slots.len() >= self.keep as usize;
        let oldest = self.oldest_unpinned().filter(|_| full);
        let pinned = self.pinned.message == Some(id);
        if !pinned && oldest.is_some_and(|oldest| key < oldest) {
            // (It would be the one to leave: the bound drops it as it comes.)
            self.raise_edge(key, writes);
            return Outcome::Left(Why::BeyondKept);
        }
        if !self.has_rate(author, by, &taken, now_ms) {
            return Outcome::Left(Why::Busy);
        }
        // Of one peer no more lines are taken than the value keeps.
        if let Some(from) = from {
            if self.spent(from) {
                return Outcome::Left(Why::Enough);
            }
            *self.taken.entry(from).or_default() += 1;
        }
        if let Some(oldest) = oldest {
            self.remove_slot(&oldest, writes);
            self.raise_edge(oldest, writes);
        }
        // (A delete dated before its line took back nothing: its mark goes.)
        if let Some(mark) = mark {
            self.remove_mark(&mark, writes);
        }
        let end = line_end(&line.line, by.timer);
        self.ends.extend(end.map(|end| (end, key)));
        self.ids.insert(id, key);
        self.line_stands(key, &line.line);
        let n = self.number();
        self.put_slot(key, n, Slot::Line(line.clone(), end), writes);
        self.charged(author, &taken)
    }

    fn note_in(
        &mut self,
        note: &RoomNote,
        by: &Writer,
        arrival: Arrival,
        now_ms: u64,
        writes: &mut Writes,
    ) -> Outcome {
        let author = note.note.author;
        let id = room_note_id(&note.note);
        let is_pin = |id: &Id| self.pin.is_some() && self.pinned.note == *id;
        let seen = id
            .as_ref()
            .is_ok_and(|id| self.notes.contains(id) || is_pin(id));
        let believed = self.judged(by, arrival, now_ms, seen, author, |at| believe_note(note, at));
        let believed = match believed {
            Ok(believed) => believed,
            Err(why) => return Outcome::Dropped(why),
        };
        let (taken, id) = (believed.taken(), believed.id());
        // NEWER: the later time, and of two of one time the larger id.
        let (at_ms, tick) = (note.note.at_ms, note.note.tick);
        let newer = |held: &RoomNote, held_id: &Id| {
            (at_ms, tick, id) > (held.note.at_ms, held.note.tick, *held_id)
        };
        // What the note changes, if it changes anything.
        enum Change {
            Pin(Pinned),
            /// The slot of the line it takes back.
            Slot(RoomKey),
            /// The mark it makes, and the one it takes the place of.
            Mark(RoomKey, Option<RoomKey>),
        }
        let change = match &note.note.what {
            RoomNoteWhat::Pin(_) => {
                let mut next = self.pinned;
                if !next.take(&believed) {
                    return Outcome::Left(Why::Older);
                }
                Change::Pin(next)
            }
            RoomNoteWhat::Delete(RoomDelete { id: line, .. }) => {
                if self.notes.contains(line) || is_pin(line) {
                    return Outcome::Left(Why::NotALine);
                }
                let slot = self
                    .ids
                    .get(line)
                    .and_then(|key| Some((*key, &self.slots.get(key)?.1)));
                match slot {
                    Some((_, Slot::Ended)) => return Outcome::Left(Why::LineEnded),
                    Some((key, Slot::Line(..))) if (at_ms, tick) < key.time() => {
                        return Outcome::Left(Why::BeforeItsLine)
                    }
                    Some((_, Slot::Gone(held, of))) if !newer(of, held) => {
                        return Outcome::Left(Why::Older)
                    }
                    // A SLOT has the line: it turns to Gone in place.
                    Some((key, _)) => Change::Slot(key),
                    // NO SLOT has it: what is known of the delete is a mark.
                    None => {
                        let key = RoomKey {
                            at_ms,
                            tick,
                            id: *line,
                        };
                        let held = self.marked.get(line).copied();
                        let holds = held.and_then(|held| self.marks.get(&held));
                        if holds.is_some_and(|(_, held, of)| !newer(of, held)) {
                            return Outcome::Left(Why::Older);
                        }
                        if held.is_none() && !self.mark_fits(&key) {
                            return Outcome::Left(Why::BeyondKept);
                        }
                        Change::Mark(key, held)
                    }
                }
            }
        };
        if !self.has_rate(author, by, &taken, now_ms) {
            return Outcome::Left(Why::Busy);
        }
        match change {
            Change::Pin(next) => {
                let was = std::mem::replace(&mut self.pinned, next).message;
                self.pin = Some(note.clone());
                if let Some(was) = was.filter(|was| Some(*was) != next.message) {
                    self.unpinned(was, writes);
                }
            }
            Change::Slot(key) => {
                if let Some((n, was)) = self.slots.remove(&key) {
                    match was {
                        Slot::Line(line, end) => {
                            self.ends.extend_remove(end, &key);
                            self.line_left(key, &line.line);
                        }
                        Slot::Gone(held, _) => {
                            self.notes.remove(&held);
                        }
                        Slot::Ended => {}
                    }
                    self.notes.insert(id);
                    self.put_slot(key, n, Slot::Gone(id, note.clone()), writes);
                }
            }
            Change::Mark(key, held) => {
                if let Some(held) = held {
                    self.remove_mark(&held, writes);
                }
                self.put_mark(key, id, note.clone(), writes);
            }
        }
        self.charged(author, &taken)
    }

    // ------------------------------------------------------------ writing

    /// What a line written on this device at `now_ms` carries: its time
    /// and the lines it names. See the module. (The caller hands the time
    /// in first, [`HeldRoom::at`], and takes the line it made like any
    /// other, [`HeldRoom::take_line`].)
    pub fn to_write(&self, now_ms: u64) -> Writing {
        // Everything not dated later than this device's clock.
        let upto = RoomKey {
            at_ms: now_ms,
            ..RoomKey::LAST
        };
        // The time: the clock's; after the newest slot of this very
        // millisecond, if one stands there.
        let newest = self.slots.range(..=upto).next_back().map(|(key, _)| *key);
        let (at_ms, tick) = match newest.filter(|newest| newest.at_ms == now_ms) {
            None => (now_ms, 0),
            Some(newest) if newest.tick < u16::MAX => (now_ms, newest.tick + 1),
            // (65536 lines of one millisecond: the next millisecond.)
            Some(_) => (now_ms.saturating_add(1), 0),
        };
        // The lines no held line names, the newest first: those a page
        // reads now.
        let reads = |key: &&RoomKey| match self.slots.get(*key) {
            Some((_, Slot::Line(_, end))) => !end.is_some_and(|end| end <= now_ms),
            _ => false,
        };
        let tips = self.tips.range(..=upto).rev().filter(reads);
        let mut parents: Vec<Id> = tips.take(MAX_ROOM_PARENTS).map(|key| key.id).collect();
        parents.sort_unstable();
        Writing {
            at_ms,
            tick,
            parents,
        }
    }

    // ---------------------------------------------------------- the floor

    /// A line at `key` was taken in its order: the floor is there, or
    /// below.
    fn reached(&mut self, key: RoomKey) {
        if !self.floor.is_some_and(|floor| floor <= key) {
            self.floor = Some(key);
        }
    }

    /// Whether a slot at `key` stands apart: below the floor.
    fn apart(&self, key: &RoomKey) -> bool {
        !self.floor.is_some_and(|floor| floor <= *key)
    }

    /// The slots that do not stand apart, as [`HeldRoom::walk`] gives
    /// them.
    fn in_order(&self, now_ms: u64) -> impl Iterator<Item = (&RoomKey, Option<&RoomLine>, bool)> {
        self.walk(now_ms)
            .filter(move |(key, _, _)| !self.apart(key))
    }

    // ------------------------------------------------- what a page reads

    fn known(&self, id: &Id) -> bool {
        self.ids.contains_key(id) || self.marked.contains_key(id)
    }

    /// Every slot, the oldest first: its place; its line, if it is one
    /// that has not ended at `now_ms`; and whether that line NAMES A
    /// MESSAGE THE VALUE DOES NOT KNOW (no slot and no mark has it).
    ///
    /// With the edge set, the lowest slots up to the first line that
    /// names only known messages name nothing by this: what they name and
    /// the value does not know is what its own bound dropped.
    fn walk(&self, now_ms: u64) -> impl Iterator<Item = (&RoomKey, Option<&RoomLine>, bool)> {
        let mut dropped_below = self.edge.is_some();
        self.slots.iter().map(move |(key, (_, slot))| {
            let line = match slot {
                Slot::Line(line, end) if !end.is_some_and(|end| end <= now_ms) => Some(line),
                _ => None,
            };
            let names = line.is_some_and(|line| line.line.parents.iter().any(|id| !self.known(id)));
            dropped_below &= line.is_none() || names;
            (key, line, names && !dropped_below)
        })
    }

    /// The room's lines at `now_ms`, in order. A line that was taken back
    /// or has ended is not there. SOMETHING IS MISSING before a line (its
    /// `gap`) that is the lowest of a row of lines that name unknown
    /// messages, and before the first line above what stands apart.
    pub fn lines(&self, now_ms: u64) -> Vec<Shown<'_>> {
        // Whether a slot stands below, and whether it is a line that names
        // an unknown message too.
        let mut below = None;
        // Slots stand apart below, and no line said so yet.
        let mut over_apart = false;
        let mut shown = vec![];
        for (key, line, names) in self.walk(now_ms) {
            let apart = self.apart(key);
            if let Some(line) = line {
                shown.push(Shown {
                    id: key.id,
                    author: line.line.author,
                    at_ms: key.at_ms,
                    tick: key.tick,
                    reaction: line.line.reaction,
                    text: &line.line.text,
                    reply_to: line.line.reply_to,
                    image: line.line.image.as_ref(),
                    gap: (names && below == Some(false)) || (over_apart && !apart),
                });
                over_apart &= apart;
            }
            over_apart |= apart;
            below = Some(names);
        }
        shown
    }

    /// The pinned message's id, and its line if the value holds it at
    /// `now_ms`; none: nothing is pinned.
    pub fn pin(&self, now_ms: u64) -> Option<(Id, Option<Shown<'_>>)> {
        let id = self.pinned.message?;
        let line = self.lines(now_ms).into_iter().find(|line| line.id == id);
        Some((id, line))
    }

    /// What lies below the floor (`crate::room::earlier`).
    /// `peers`: the peers there are to ask.
    pub fn earlier(&self, peers: u32, now_ms: u64, wait_ms: u64) -> Earlier {
        let missing = self.missing(now_ms);
        let noted = self.asking(&missing);
        let known = Before {
            missing: !missing.is_empty(),
            made_here: self.made_here,
            peers,
            asked: noted.and_then(|noted| Some(noted.request?.0)),
            not_kept: self.edge.is_some(),
        };
        earlier(&known, now_ms, wait_ms)
    }

    // ---------------------------------------------------------- asking

    /// The ids that lines name and the value does not know (as `walk`
    /// says), each once, in the order of the ids. Not what a line that
    /// stands apart names.
    fn missing(&self, now_ms: u64) -> Vec<Id> {
        let mut ids: BTreeSet<Id> = BTreeSet::new();
        for (_, line, names) in self.in_order(now_ms) {
            if let Some(line) = line.filter(|_| names) {
                ids.extend(line.line.parents.iter().filter(|id| !self.known(id)));
            }
        }
        ids.into_iter().collect()
    }

    /// What is remembered of asking, while the value holds what it held
    /// when that was noted.
    fn asking(&self, missing: &[Id]) -> Option<&Asking> {
        let noted = &self.asking;
        let stands = noted.floor == self.floor && noted.missing == missing;
        stands.then_some(noted)
    }

    /// The same, to note something in. What was noted while the value
    /// held otherwise is forgotten first.
    fn noting(&mut self, missing: Vec<Id>) -> &mut Asking {
        if self.asking(&missing).is_none() {
            self.asking = Asking {
                floor: self.floor,
                missing,
                ..Asking::default()
            };
        }
        &mut self.asking
    }

    /// The newest gap under `passed` (none: of all): from the slot below
    /// the lowest of the lines in a row that name unknown messages, up to
    /// that line. None among what stands apart, nor between that and the
    /// floor.
    fn gap(&self, now_ms: u64, passed: Option<RoomKey>) -> Option<RoomRange> {
        let mut below: Option<(RoomKey, bool)> = None;
        let mut newest = None;
        for (key, _, names) in self.in_order(now_ms) {
            if passed.is_some_and(|passed| *key >= passed) {
                break;
            }
            if let Some((after, false)) = below.filter(|_| names) {
                newest = Some(RoomRange {
                    after: Some(after),
                    before: *key,
                });
            }
            below = Some((*key, names));
        }
        newest
    }

    /// What to ask of the `peers` peers there are, at `now_ms`, for at
    /// most `most` lines: the caller sends it to each of them, and hands
    /// it back with each answer ([`HeldRoom::take_answer`]). None: there
    /// is nothing to ask now. See the module.
    pub fn ask(&mut self, peers: u32, now_ms: u64, most: u32) -> Option<RoomAsk> {
        if peers == 0 {
            return None;
        }
        let missing = self.missing(now_ms);
        let noted = self.asking(&missing);
        let passed = noted.and_then(|noted| noted.passed);
        let request = noted.and_then(|noted| noted.request);
        let pin_asked = noted.and_then(|noted| noted.pin);
        // THE RANGE: the newest gap; with none left, below the floor, unless
        // that was asked and no peer gave.
        let mut range = self.gap(now_ms, passed);
        let asked_below = request.is_some_and(|(asked, _)| asked.gave == 0);
        let below = range.is_none() && self.edge.is_none() && !asked_below;
        if below {
            range = Some(RoomRange {
                after: None,
                before: self.floor.unwrap_or(RoomKey::LAST),
            });
        }
        // THE WANTED: the pinned message; and with a range, what the lines
        // under `passed` name, the newest line's first.
        let pinned = self.pinned.message;
        let mut wanted: Vec<Id> = pinned
            .filter(|id| !self.known(id) && pin_asked != Some(*id))
            .into_iter()
            .collect();
        if range.is_some() {
            let lines: Vec<_> = self.in_order(now_ms).collect();
            for (key, line, names) in lines.into_iter().rev() {
                if passed.is_some_and(|passed| *key >= passed) {
                    continue;
                }
                let Some(line) = line.filter(|_| names) else {
                    continue;
                };
                for id in line.line.parents.iter().filter(|id| !self.known(id)) {
                    if wanted.len() < MAX_ROOM_WANTED && !wanted.contains(id) {
                        wanted.push(*id);
                    }
                }
            }
        }
        if range.is_none() && wanted.is_empty() {
            return None;
        }
        if below {
            let asked = Asked {
                at_ms: now_ms,
                peers: peers.min(ROOM_ASK_PEERS),
                gave: 0,
                empty: 0,
                start: 0,
            };
            self.noting(missing).request = Some((asked, 0));
        }
        Some(RoomAsk {
            room: self.name.clone(),
            wanted,
            range,
            most,
        })
    }

    /// A peer came that was not asked, and the caller numbers it `from`:
    /// what was asked in vain may be asked again, a round of asking for
    /// notes is to begin, and the lines written since are to be asked
    /// for. Of that peer, lines are taken again, as many as the value
    /// keeps.
    pub fn peer_came(&mut self, from: u32) {
        self.asking = Asking::default();
        self.round = None;
        self.newer = false;
        self.taken.remove(&from);
        self.down.clear();
    }

    /// Whether peer `from` gave, since it came, as many lines as the value
    /// keeps, or has no number that is asked: no line of an answer of
    /// its is taken until it comes again, and it need not be asked.
    pub fn spent(&self, from: u32) -> bool {
        from >= ROOM_ASK_PEERS || self.taken.get(&from).is_some_and(|gave| *gave >= self.keep)
    }

    // ---------------------------------------------- the lines written since

    /// WHAT WAS WRITTEN WHILE THIS DEVICE WAS AWAY: what to ask of the
    /// `peers` peers there are for the lines that stand above its newest
    /// slot, at most `most` of them. Once after the value is made or made
    /// again, and once after each [`HeldRoom::peer_came`]. None: it was
    /// asked; or there is nobody to ask, or no line is asked for (`most`
    /// 0), and then it is not asked; or the value has no slot, and
    /// [`HeldRoom::ask`] asks for everything. The caller sends it to each
    /// peer and hands it back with each answer
    /// ([`HeldRoom::take_answer`]); what an answer leaves missing below
    /// its lowest line, [`HeldRoom::ask`] asks. It is handed no time. See
    /// the module.
    pub fn ask_newer(&mut self, peers: u32, most: u32) -> Option<RoomAsk> {
        if peers == 0 || most == 0 || self.newer {
            return None;
        }
        let newest = *self.slots.keys().next_back()?;
        self.newer = true;
        Some(RoomAsk {
            room: self.name.clone(),
            wanted: vec![],
            range: Some(RoomRange {
                after: Some(newest),
                before: RoomKey::LAST,
            }),
            most,
        })
    }

    // ------------------------------------------------ the notes made since

    /// The ask for the notes alone that stand from `after` up to the
    /// place `before`.
    fn notes_ask(&self, after: RoomKey, before: RoomKey) -> RoomAsk {
        RoomAsk {
            room: self.name.clone(),
            wanted: vec![],
            range: Some(RoomRange {
                after: Some(after),
                before,
            }),
            most: 0,
        }
    }

    /// A ROUND BEGINS: what to ask of the `peers` peers there are for the
    /// notes made since this device was last given them. Once after the
    /// value is made or made again, and once after each
    /// [`HeldRoom::peer_came`]. None: the round was begun, or there is
    /// nobody to ask (and then none is begun). The caller sends it to
    /// each peer and hands it back with each answer
    /// ([`HeldRoom::take_answer`]), and sends what an answer's
    /// [`AnswerTook::more`] says to the peer that gave that answer. It is
    /// handed no time: nothing here goes by a clock. See the module.
    pub fn ask_notes(&mut self, peers: u32) -> Option<RoomAsk> {
        if peers == 0 || self.round.is_some() {
            return None;
        }
        let after = RoomKey {
            at_ms: self.ceiling.unwrap_or(0),
            ..FIRST
        };
        self.round = Some(Round {
            after,
            peers: peers.min(ROOM_ASK_PEERS),
            gave: BTreeMap::new(),
        });
        Some(self.notes_ask(after, RoomKey::LAST))
    }

    /// An answer was taken at `now_ms`, and nothing of it is by a writer
    /// the caller does not know: what it is to the round. `took`: what
    /// became of its notes. If it answers an ask of the round, by a peer
    /// asked, it is counted for that peer; the ceiling rises if the peer
    /// is done; and what is answered here is the next ask for that peer,
    /// if it may hold more.
    fn round_took(
        &mut self,
        ask: &RoomAsk,
        answer: &RoomAnswer,
        from: u32,
        took: &[Outcome],
        now_ms: u64,
    ) -> Option<RoomAsk> {
        let range = ask.range?;
        let round = self.round.as_mut()?;
        let of_round = ask.most == 0 && range.after == Some(round.after) && from < round.peers;
        if !of_round {
            return None;
        }
        // Of the notes it gave that stand inside what was asked: the
        // lowest place, and the time of the newest that is believed. (No
        // other note was judged, and no other counts for anything.)
        let mut lowest: Option<RoomKey> = None;
        let mut newest: Option<u64> = None;
        for (note, what) in answer.notes.iter().zip(took) {
            let Some(at) = note_place(note).filter(|at| range.noted(at)) else {
                continue;
            };
            lowest = Some(lowest.map_or(at, |lowest| lowest.min(at)));
            if believed(what) {
                newest = newest.max(Some(at.at_ms));
            }
        }
        let after = round.after;
        let gave = round.gave.entry(from).or_default();
        if !gave.before.is_some_and(|counted| counted <= range.before) {
            gave.pages += 1;
            gave.before = Some(range.before);
        }
        gave.newest = gave.newest.max(newest);
        let gave = *gave;
        if answer.notes.len() < MAX_ANSWER_NOTES {
            // THE PEER IS DONE: the ceiling rises to the newest believed
            // note it gave, or to the time this answer is taken at if
            // that is earlier, less the judge's window. (A note that had
            // not reached the peer when it answered is dated, by an honest
            // clock, no earlier than this device's time less the window:
            // above that, a note still on its way would be passed by.) It
            // never moves back.
            let to = gave.newest?.min(now_ms).saturating_sub(ROOM_LIVE_WINDOW_MS);
            if !self.ceiling.is_some_and(|ceiling| ceiling >= to) {
                self.ceiling = Some(to);
            }
            return None;
        }
        // A FULL ANSWER: the peer is asked on under the lowest note it
        // gave that was asked for (which stands under where this ask
        // ended), unless it was asked as often as a round asks one peer.
        let lowest = lowest?;
        if gave.pages >= ROOM_NOTE_PAGES {
            return None;
        }
        Some(self.notes_ask(after, lowest))
    }

    // ------------------------------------------------------- answering

    /// The answer to a peer's ask, from what a page of this device reads
    /// at `now_ms`. None: the ask is for another room. `peers` and
    /// `wait_ms` as for [`HeldRoom::earlier`], which `start` goes by. See
    /// the module.
    pub fn answer(
        &self,
        ask: &RoomAsk,
        peers: u32,
        now_ms: u64,
        wait_ms: u64,
    ) -> Option<RoomAnswer> {
        if ask.room != self.name {
            return None;
        }
        let mut giving = Giving {
            answer: RoomAnswer {
                room: self.name.clone(),
                notes: vec![],
                lines: vec![],
                whole: true,
                start: false,
            },
            most: ask.most as usize,
            given: BTreeSet::new(),
            no_lines: false,
            no_notes: false,
        };
        // A line as a page reads it: held, and not ended.
        let shown = |key: &RoomKey| match self.slots.get(key) {
            Some((_, Slot::Line(line, end))) if !end.is_some_and(|end| end <= now_ms) => Some(line),
            _ => None,
        };
        // To a first ask: the pin note and the pinned line.
        if ask.range == Some(RoomRange::ALL) {
            if let Some(note) = &self.pin {
                giving.note(self.pinned.note, note);
            }
            let pinned = self.pinned.message.and_then(|id| self.ids.get(&id));
            if let Some((key, line)) = pinned.and_then(|key| Some((key, shown(key)?))) {
                giving.line(key.id, line);
            }
        }
        // The wanted.
        for id in &ask.wanted {
            let slot = self
                .ids
                .get(id)
                .and_then(|key| Some((key, &self.slots.get(key)?.1)));
            match slot {
                Some((key, Slot::Line(..))) => {
                    if let Some(line) = shown(key) {
                        giving.line(*id, line);
                    }
                }
                Some((_, Slot::Gone(note_id, note))) => giving.note(*note_id, note),
                Some((_, Slot::Ended)) => {}
                None => {
                    let mark = self.marked.get(id).and_then(|key| self.marks.get(key));
                    if let Some((_, note_id, note)) = mark {
                        giving.note(*note_id, note);
                    }
                }
            }
        }
        if let Some(range) = ask.range {
            let notes_alone = ask.most == 0;
            // The range's lines, from its newest end. An ask for notes
            // alone asks for none.
            if !notes_alone {
                let above = |key: &RoomKey| !range.after.is_some_and(|after| *key <= after);
                let inside = self.slots.range(..range.before).rev();
                for (key, _) in inside.take_while(|(key, _)| above(key)) {
                    if let Some(line) = shown(key) {
                        giving.line(key.id, line);
                    }
                }
            }
            // The notes, by their kind: the pin note, the delete notes of
            // lines this device held, those of lines it never held, each
            // kind the newest first.
            let placed = |id: Id, note| (note_at(id, note), note);
            let pin = self.pin.as_ref();
            let pin = pin.map(|note| placed(self.pinned.note, note));
            let of_gone = self.slots.values().filter_map(|(_, slot)| match slot {
                Slot::Gone(id, note) => Some(placed(*id, note)),
                _ => None,
            });
            let mut gone: Vec<(RoomKey, &RoomNote)> = of_gone.collect();
            gone.sort_by_key(|(at, _)| Reverse(*at));
            let marks = self.marks.values().rev();
            let marks = marks.map(|(_, id, note)| placed(*id, note));
            let by_kind = pin.into_iter().chain(gone).chain(marks);
            if notes_alone {
                // Those inside the stretch by their places, in the one
                // order of those places: the newest first, whatever they
                // are. (An answer that is cut is followed from its last
                // note down, which is right in that order alone.)
                let inside = by_kind.filter(|(at, _)| range.noted(at));
                let mut notes: Vec<(RoomKey, &RoomNote)> = inside.collect();
                notes.sort_by_key(|(at, _)| Reverse(*at));
                for (at, note) in notes {
                    giving.note(at.id, note);
                }
            } else {
                // Those dated inside it.
                for (at, note) in by_kind {
                    if range.dated(at.at_ms) {
                        giving.note(at.id, note);
                    }
                }
            }
        }
        let mut answer = giving.answer;
        answer.start = answer.whole
            && ask.range.is_some_and(|range| range.after.is_none())
            && self.earlier(peers, now_ms, wait_ms) == Earlier::Start;
        Some(answer)
    }

    // ------------------------------------------------ an answer taken

    /// The answer of peer number `from` (of the peers the ask went to) to
    /// an ask this value made: the caller hands the ask back with it.
    /// `writer`: what the caller read of an author, by its account and
    /// key version, for a record's date, and of the block a line names
    /// as what its work starts from (the last number; 0 for a note)
    /// ([`Reads`]; none: it knows nothing of it yet). Of an
    /// answer to an ask for notes alone, what became of it says the next
    /// ask for that same peer ([`AnswerTook::more`]). See the module.
    pub fn take_answer<W: Into<Reads>>(
        &mut self,
        ask: &RoomAsk,
        answer: &RoomAnswer,
        from: u32,
        now_ms: u64,
        writer: impl Fn(Account, u32, u64, u32) -> W,
    ) -> AnswerTook {
        let head = self.head();
        let mut writes = Writes::default();
        self.end_lines(now_ms, &mut writes);
        let ours = ask.room == self.name && answer.room == self.name;
        let wanted = |id: &Id| ours && ask.wanted.contains(id);
        let range = ask.range.filter(|_| ours);
        // An ask for notes alone: its stretch is of the notes, by their
        // places, and no line is asked for by it.
        let notes_alone = ask.most == 0;
        // Whether it answers the request that stands: the ask below the
        // floor, by a peer asked that was not counted yet.
        let missing = self.missing(now_ms);
        let below = RoomRange {
            after: None,
            before: self.floor.unwrap_or(RoomKey::LAST),
        };
        // Whether its range begins at the floor or above it: what it gives
        // from its newest end then comes down to the floor in order.
        let down = |range: &RoomRange| !self.floor.is_some_and(|floor| range.before < floor);
        // Whether it answers this peer's own ask for what lies below the
        // place it was asked down to: nothing of it is in the floor's
        // order. And whether it is an ask for what lies below at all.
        let lower = range.filter(|range| range.after.is_none() && !notes_alone);
        let own = lower.is_some_and(|range| {
            range != below && self.down.get(&from) == Some(&range.before)
        });
        let lower = lower.filter(|range| own || *range == below);
        let from_floor = range.filter(down).filter(|_| !notes_alone && !own);
        let request = self.asking(&missing).and_then(|noted| noted.request);
        let counts = range == Some(below)
            && request
                .is_some_and(|(asked, counted)| from < asked.peers && counted & (1 << from) == 0);
        let mut unknown = false;
        let mut notes = vec![];
        for note in &answer.notes {
            let signed = &note.note;
            let named =
                matches!(&signed.what, RoomNoteWhat::Delete(RoomDelete { id, .. }) if wanted(id));
            let inside = |range: RoomRange| {
                if notes_alone {
                    note_place(note).is_some_and(|at| range.noted(&at))
                } else {
                    range.dated(signed.at_ms)
                }
            };
            let asked = named || range.is_some_and(inside);
            notes.push(if !asked {
                Outcome::Left(Why::NotAsked)
            } else {
                match writer(signed.author, signed.author_version, signed.at_ms, 0).into() {
                    Reads::Writer(by) => {
                        self.note_in(note, &by, Arrival::History, now_ms, &mut writes)
                    }
                    Reads::NotYet => {
                        unknown = true;
                        Outcome::Left(Why::UnknownWriter)
                    }
                    Reads::BeyondReach => Outcome::Left(Why::Unchecked),
                }
            });
        }
        let mut lines = vec![];
        for line in &answer.lines {
            let signed = &line.line;
            let stretch = range.filter(|_| !notes_alone);
            let asked = room_line_id(signed).is_ok_and(|id| {
                wanted(&id) || stretch.is_some_and(|range| range.holds(&RoomKey::of(signed, id)))
            });
            lines.push(if !asked {
                Outcome::Left(Why::NotAsked)
            } else {
                let block = signed.work.block;
                match writer(signed.author, signed.author_version, signed.at_ms, block).into() {
                    Reads::Writer(by) => {
                        let history = Arrival::History;
                        self.line_in(line, &by, history, Some(from), now_ms, &mut writes)
                    }
                    Reads::NotYet => {
                        unknown = true;
                        Outcome::Left(Why::UnknownWriter)
                    }
                    Reads::BeyondReach => Outcome::Left(Why::Unchecked),
                }
            });
        }
        // Counted: as one that gave, or said where the room starts, or
        // had nothing.
        let kept = notes
            .iter()
            .chain(&lines)
            .any(|what| *what == Outcome::Kept);
        if let Some((asked, counted)) = self.asking.request.as_mut().filter(|_| counts && !unknown)
        {
            *counted |= 1 << from;
            if kept {
                asked.gave += 1;
            } else if answer.start {
                asked.start += 1;
            } else {
                asked.empty += 1;
            }
        }
        // IN THEIR TURN: the lines inside such a range that were not asked
        // for by their ids, and of a first answer not the one its pin note
        // names. The floor comes down to the lowest of them that is held.
        // A line outside the range was not asked for and brings no floor
        // down, though the value holds it: one that stands apart, given
        // for a gap's ask, would else be read as filled in order.
        let in_turn = |range: RoomRange| {
            let first = range == RoomRange::ALL;
            let pinned = |id: &Id| {
                let names = |note: &RoomNote| note.note.what == RoomNoteWhat::Pin(Some(*id));
                first && answer.notes.iter().any(names)
            };
            let placed = answer.lines.iter().filter_map(|line| {
                let id = room_line_id(&line.line).ok()?;
                Some(RoomKey::of(&line.line, id))
            });
            let its_turn =
                move |key: &RoomKey| range.holds(key) && !wanted(&key.id) && !pinned(&key.id);
            placed.filter(its_turn).collect::<Vec<RoomKey>>()
        };
        if let Some(range) = from_floor.filter(|_| !unknown) {
            for key in in_turn(range) {
                if self.ids.get(&key.id) == Some(&key) {
                    self.reached(key);
                }
            }
        }
        // ASKED DOWN TO: the lowest line that an answer to an ask for what
        // lies below gave in its turn is not held (the floor did not reach
        // it), or the ask was this peer's own. What lies below that line
        // is asked of this peer, and of no other.
        let mut lower_ask = None;
        if let Some(range) = lower.filter(|_| !unknown) {
            let lowest = in_turn(range).into_iter().min();
            let on = lowest.filter(|lowest| {
                let held = self.ids.get(&lowest.id) == Some(lowest);
                let further = !self.down.get(&from).is_some_and(|asked| asked <= lowest);
                (own || !held) && further && self.edge.is_none() && !self.spent(from)
            });
            match on {
                Some(lowest) => {
                    self.down.insert(from, lowest);
                    lower_ask = Some(RoomAsk {
                        room: self.name.clone(),
                        wanted: vec![],
                        range: Some(RoomRange {
                            after: None,
                            before: lowest,
                        }),
                        most: ask.most,
                    });
                }
                // (This peer's own ask brought nothing more: it is over.)
                None if own => {
                    self.down.remove(&from);
                }
                None => {}
            }
        }
        // A gap's ask that left the newest gap as it was: it is passed
        // over. And the pinned message was asked for by its id.
        let missing = self.missing(now_ms);
        let passed = self.asking(&missing).and_then(|noted| noted.passed);
        if let Some(asked) = range.filter(|_| !unknown) {
            if self.gap(now_ms, passed) == Some(asked) {
                self.noting(missing.clone()).passed = Some(asked.before);
            }
        }
        if let Some(id) = self.pinned.message.filter(|id| wanted(id) && !unknown) {
            self.noting(missing).pin = Some(id);
        }
        // The round of asking for notes: counted, like everything above,
        // only once the caller knows of every writer in the answer.
        let more = if ours && !unknown {
            self.round_took(ask, answer, from, &notes, now_ms)
        } else {
            None
        };
        let more = more.or(lower_ask);
        AnswerTook {
            notes,
            lines,
            writes: self.close(head, writes),
            more,
        }
    }
}

/// A note's place among the notes: its time, and then the id handed in
/// (the note's own).
fn note_at(id: Id, note: &RoomNote) -> RoomKey {
    RoomKey {
        at_ms: note.note.at_ms,
        tick: note.note.tick,
        id,
    }
}

/// The same, with the id computed; none: it is no note.
fn note_place(note: &RoomNote) -> Option<RoomKey> {
    room_note_id(&note.note).ok().map(|id| note_at(id, note))
}

/// The Line slots that end, by their end.
trait Ends {
    fn extend_remove(&mut self, end: Option<u64>, key: &RoomKey);
}

impl Ends for BTreeSet<(u64, RoomKey)> {
    /// A Line slot is one no longer: it ends at no time.
    fn extend_remove(&mut self, end: Option<u64>, key: &RoomKey) {
        if let Some(end) = end {
            self.remove(&(end, *key));
        }
    }
}

/// An answer as it is filled, held to its bounds: each thing goes in
/// once, and only while the answer still packs with it.
struct Giving {
    answer: RoomAnswer,
    /// The most lines.
    most: usize,
    /// The ids of the lines and the notes that went in, or were tried.
    given: BTreeSet<Id>,
    /// A line did not go in: no line after it does. And so for the notes.
    no_lines: bool,
    no_notes: bool,
}

impl Giving {
    fn line(&mut self, id: Id, line: &RoomLine) {
        if self.no_lines || !self.given.insert(id) {
            return;
        }
        if self.answer.lines.len() < self.most {
            self.answer.lines.push(line.clone());
            if pack(&self.answer).is_ok() {
                return;
            }
            self.answer.lines.pop();
        }
        self.no_lines = true;
        self.answer.whole = false;
    }

    fn note(&mut self, id: Id, note: &RoomNote) {
        if self.no_notes || !self.given.insert(id) {
            return;
        }
        self.answer.notes.push(note.clone());
        if pack(&self.answer).is_ok() {
            return;
        }
        self.answer.notes.pop();
        self.no_notes = true;
        self.answer.whole = false;
    }
}

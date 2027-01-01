//! THE RECORDS OF A PUBLIC ROOM: its line and its note (clear, signed by
//! their authors), where a message stands in its room, the ask for earlier
//! messages and its answer, and the rows a device keeps a room in. They
//! are a part of `crate::wire` (every name here is that module's) in a
//! file of their own.

use super::{Account, Id, MAX_FRAME};
use psio::pssz::BoundedString;
use psio::{JsonText, PsszPack, PsszUnpack, ToPsszSchema};

// ------------------------------------------------------------------ bounds

/// Bytes (UTF-8) of a room's name: 3 to 32.
pub const MIN_ROOM_NAME: usize = 3;
pub const MAX_ROOM_NAME: usize = 32;
/// Bytes (UTF-8) of a line in a public room.
pub const MAX_ROOM_TEXT: usize = 2000;
/// Earlier lines a line of a public room names (`RoomLineSigned::parents`).
pub const MAX_ROOM_PARENTS: usize = 2;
/// The most bytes of the image a line names, and of the image's type.
pub const MAX_ROOM_IMAGE: u32 = 256 * 1024;
pub const MAX_ROOM_MIME: usize = 16;
/// What the image a line names may be.
pub const ROOM_IMAGE_MIMES: [&str; 3] = ["image/png", "image/jpeg", "image/webp"];
/// The reactions a line may be: 1 to this many, and the same with
/// `ROOM_REACTION_OFF` set, which takes one back.
pub const ROOM_REACTIONS: u8 = 6;
pub const ROOM_REACTION_OFF: u8 = 0x80;
/// A line or a note of a public room that arrives as it is written is taken
/// within this of the receiver's clock, either way; and however it arrives,
/// not if it is dated later than the clock by more (`crate::room`).
pub const ROOM_LIVE_WINDOW_MS: u64 = 120_000;
/// What one writer says in a room, as it is written: this many at once,
/// then one each interval. The interval is a setting of the room
/// (`crate::room::Room::every_ms`); this one holds where the room says none.
pub const ROOM_RATE_BURST: u64 = 10;
pub const ROOM_RATE_EVERY_MS: u64 = 1000;
/// The longest interval a room may set: an hour.
pub const MAX_ROOM_RATE_EVERY_MS: u64 = 3_600_000;
/// Where a room asks for work: the block a line's work starts from was
/// made no longer than this before the line's own time (ten minutes). So
/// the work of a line is done within this of its date, and not ahead.
pub const ROOM_WORK_WINDOW_MS: u64 = 600_000;
/// The ids an ask for a room's earlier messages names (`RoomAsk::wanted`).
pub const MAX_ROOM_WANTED: usize = 64;
/// The lines and the notes of one answer to such an ask, and the most
/// bytes of it packed: an answer goes whole in one frame of the room's
/// carrier, the envelope around it. (A line with a long text is larger
/// than a 64th of that: an answer then holds fewer lines and says that it
/// is not whole.)
pub const MAX_ANSWER_LINES: usize = 64;
pub const MAX_ANSWER_NOTES: usize = 65;
pub const MAX_ROOM_ANSWER: usize = MAX_FRAME - 64;
/// The slots a device keeps of a room, and as many marks of each of
/// their two sets, unless its caller says a smaller number: NO ROOM IS
/// KEPT LARGER (`crate::held`, which holds what it is handed to this).
pub const ROOM_KEEP: u32 = 2000;
/// The highest number a row of a kept room can have: a row a slot, a
/// row a mark of each of the two sets, and the two that a call puts
/// before it drops others.
pub const ROOM_ROWS: u32 = 3 * ROOM_KEEP + 2;
/// The writers of a room a device keeps a rate for at once.
pub const ROOM_RATES: usize = 4096;
/// The peers whose answers a held room counts for one asking
/// (`crate::held`): for one request for what lies below its floor, and
/// for one round of asking for the notes made since. 64: who was counted
/// is a bit each of one number; and a device has few neighbours in a
/// room's mesh, so the bound holds no honest device back.
pub const ROOM_ASK_PEERS: u32 = 64;
/// THE NOTES A DEVICE THAT KEEPS `keep` CAN HOLD AT ONCE: the delete
/// note of each slot whose line was taken back, a mark of each of the
/// two sets a slot, and the one pin note. (With the head these are the
/// rows that `ROOM_ROWS` counts, less the two a call puts before it
/// drops others.)
pub const fn room_notes(keep: u32) -> u32 {
    3 * keep + 1
}
/// The answers ONE peer is asked for in one round of asking for the notes
/// made since (`crate::held`): as many as give every note that a device
/// keeping `ROOM_KEEP` can hold ([`room_notes`]: 6,001), and no more. An
/// answer gives `MAX_ANSWER_NOTES` of them, and the last one is not full,
/// by which the asker knows that the peer is done: 93 answers. A peer
/// that still gives a full answer after those is making work, and is
/// asked no more.
pub const ROOM_NOTE_PAGES: u32 = room_notes(ROOM_KEEP) / MAX_ANSWER_NOTES as u32 + 1;
/// WHAT AN ANSWER TAKES OF ITS FRAME, at most: its head (the room's name
/// and what the answer says of itself); and for each line and each note
/// the record's own bytes and its place in the answer's list. (A test
/// packs answers of the largest records and holds these three to them.)
pub const ROOM_ANSWER_HEAD: usize = MAX_ROOM_NAME + 18;
pub const MAX_LINE_IN_ANSWER: usize = MAX_ROOM_LINE + 4;
pub const MAX_NOTE_IN_ANSWER: usize = MAX_ROOM_NOTE + 2;
/// The fewest lines a full answer holds: lines of the largest size. 7,
/// where an answer of short lines holds `MAX_ANSWER_LINES`.
pub const MIN_ANSWER_LINES: u32 =
    ((MAX_ROOM_ANSWER - ROOM_ANSWER_HEAD) / MAX_LINE_IN_ANSWER) as u32;
/// AN ANSWER THAT LEFT A LINE OUT FOR ITS SIZE HOLDS MORE THAN THIS, in
/// bytes of what was asked for (what the ask named by id, and the lines
/// in their turn): all of the frame but the head and what the largest
/// line takes.
pub const MIN_CUT_ANSWER: usize = MAX_ROOM_ANSWER - ROOM_ANSWER_HEAD - MAX_LINE_IN_ANSWER;

/// THE ANSWERS THAT GIVE A PEER, ONCE, EVERYTHING A DEVICE THAT KEEPS
/// `keep` HOLDS (`crate::held`), where every line it holds is of the
/// largest size and it holds every note it can. Counted from what an
/// answer takes:
/// - THE LINES. An answer that leaves a line out for its size holds
///   more than `MIN_CUT_ANSWER` bytes of what was asked for, so such
///   answers are no more than all that is asked for, in bytes, divided
///   by that: each slot's line once in its turn; the pinned line once
///   more, which goes before its turn; and each note once for an id
///   that a line names. (An ask names what the lines at the asker's
///   floor name, and the answer puts those in before the lines of the
///   range: so an answer can hold fewer of them than
///   `MIN_ANSWER_LINES`, down to one.) And two more: the answer that
///   ends the lines, and the one that brings nothing. (An answer that
///   is cut at `MAX_ANSWER_LINES` lines holds many times the lines that
///   one of the largest lines does.)
/// - THE NOTES: as many answers as give every note it can hold, the
///   last of them not full.
/// - And the one ask for what was written since, which a peer makes
///   when it comes.
///
/// 498 for a device that keeps `ROOM_KEEP`, 6 for one that keeps 8. For
/// an asker that asks for `MAX_ANSWER_LINES` lines an answer: one that
/// asks for fewer is given fewer for each ask. NOT COUNTED: a line that
/// an ask names by its id and that stands far below the asker's floor
/// is given twice, by its id and in its turn. A room in which every
/// line names such lines takes up to twice the lines' part; the count
/// of a window ([`room_window_answers`]) has room for that.
pub const fn room_answers(keep: u32) -> u32 {
    let lines = (keep as usize + 1) * MAX_LINE_IN_ANSWER;
    let named = room_notes(keep) as usize * MAX_NOTE_IN_ANSWER;
    let cut = (lines + named).div_ceil(MIN_CUT_ANSWER) as u32;
    let pages = room_notes(keep) / MAX_ANSWER_NOTES as u32 + 1;
    cut + 2 + pages + 1
}
/// THE WINDOW OF THE COUNT OF ANSWERS: an hour of the device's own clock
/// (`crate::held`). The device that answers counts what it gives each
/// peer over it, and the device that asks counts what it asks of each
/// peer over it, each by its own clock.
pub const ROOM_ANSWER_WINDOW_MS: u64 = 3_600_000;
/// THE ASKS A PEER'S COMING TAKES, at most (`crate::held`): for the
/// notes made since, for the lines written since, the ask for a gap and
/// the request that take it in, and its own for what was asked in vain.
pub const ROOM_COMING_ASKS: u32 = 5;
/// THE FLOOR OF A WINDOW'S ANSWERS, in comings: however little a device
/// keeps, it answers one peer in one window as many asks as EIGHT
/// comings take at most. (By what it keeps alone, a device that keeps 8
/// gives 12 answers an hour, and one that keeps 2 gives 10. A coming
/// takes its asks whatever is kept, and no coming gives anything back:
/// four comings of an honest peer take 12 answers where it takes whole
/// pages, and more where its page takes fewer lines an answer. So a
/// peer whose link dropped three times in an hour would be refused
/// by a device that keeps 2; one that keeps 8 would give it exactly
/// what it took with whole pages, and refuse it at one ask more or
/// where its page takes fewer lines. Refused, it would ask that
/// device nothing for an hour of its own clock.)
pub const ROOM_WINDOW_COMINGS: u32 = 8;
/// THE ANSWERS ONE PEER IS GIVEN IN ONE WINDOW by a device that keeps
/// `keep`: EVERYTHING THE DEVICE KEEPS, TWICE AN HOUR, AND NEVER FEWER
/// THAN EIGHT COMINGS TAKE (`ROOM_WINDOW_COMINGS` times
/// `ROOM_COMING_ASKS`: 40, which is what a device that keeps 64 or
/// fewer gives). A peer that asks on after those is making work, and
/// is refused until the window has passed.
pub const fn room_window_answers(keep: u32) -> u32 {
    let twice = 2 * room_answers(keep);
    let floor = ROOM_WINDOW_COMINGS * ROOM_COMING_ASKS;
    if twice > floor {
        twice
    } else {
        floor
    }
}

// ----------------------------------------------------------------- records

/// A ROOM'S NAME, and the one type for it. Every record that names a room,
/// the judge, the makers and what a device keeps of a room hold the name
/// as this type and as nothing else, so that what names a room can change
/// in this one place. Today it is the room's key on the chain as text, 3
/// to 32 bytes, and it packs as that text does.
///
/// A VALUE OF THIS TYPE IS NOT THEREBY A NAME. What comes off the wire is
/// held to 32 bytes by its packing and to nothing more.
/// [`RoomName::new`] makes only a name; [`RoomName::is_name`] asks, and a
/// line or a note whose room is none is malformed (`crate::clear`).
#[derive(
    Debug,
    Clone,
    Default,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    PsszPack,
    PsszUnpack,
    ToPsszSchema,
    JsonText,
)]
#[psio(transparent)]
pub struct RoomName(pub BoundedString<MAX_ROOM_NAME>);

impl RoomName {
    /// The room's name `text`; none: it may not be one.
    pub fn new(text: &str) -> Option<RoomName> {
        Some(RoomName(BoundedString(text.to_string()))).filter(RoomName::is_name)
    }

    /// Whether it may be a room's name: 3 to 32 bytes.
    pub fn is_name(&self) -> bool {
        (MIN_ROOM_NAME..=MAX_ROOM_NAME).contains(&self.0.len())
    }

    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }
}

/// The image a line names: one block, by its content id (version 1, raw,
/// sha2-256), with its size and its type. Only this reference is inside
/// what the line signs; the bytes travel apart and are held to it.
#[derive(Debug, Clone, PartialEq, Eq, PsszPack, PsszUnpack, ToPsszSchema, JsonText)]
pub struct RoomImage {
    pub cid: [u8; 36],
    pub size: u32,
    #[psio(max = 16)]
    pub mime: String,
}

/// The work a line carries where its room asks for work: the block it
/// began from and the number found (`crate::work`; what the judge asks of
/// them: `crate::room`). Where the room asks for none nobody reads them,
/// and nothing asks that they be zero.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PsszPack, PsszUnpack, ToPsszSchema, JsonText,
)]
pub struct RoomWork {
    /// The number of the block whose id the work starts from: a value
    /// nobody has before that block is made.
    pub block: u32,
    /// What was found. THE WORK IS DONE WITH THIS FIELD ZERO, over all
    /// the rest of what the line signs; then the line is signed with the
    /// number in it. So the work is for this line and no other, and the
    /// line's id covers the work.
    pub nonce: u64,
}

/// What a `RoomLine` signs: all of it but the signature. It carries no id:
/// a line's id is computed from this record and its author
/// (`crate::clear::room_line_id`).
#[derive(Debug, Clone, Default, PartialEq, Eq, PsszPack, PsszUnpack, ToPsszSchema, JsonText)]
pub struct RoomLineSigned {
    pub room: RoomName,
    /// 16 random bytes of the writer, drawn afresh for each line. They
    /// name nothing and nothing compares them, and they are not the
    /// work's number. With them inside what is signed, nobody who holds
    /// the id of a line that was taken back can try guesses of its text
    /// against the id. A writer that does not draw them afresh gives away
    /// only its own taken-back lines.
    pub nonce: [u8; 16],
    pub author: Account,
    /// The version of `author`'s key row that signed.
    pub author_version: u32,
    /// THE LINE'S TIME: milliseconds, and a counter that tells the lines
    /// of one millisecond apart. A writer dates a line by its own clock,
    /// and later than every line it names (`parents`), so a line stands
    /// after what it names. The order of a room is this time and then the
    /// line's id ([`RoomKey`]).
    pub at_ms: u64,
    pub tick: u16,
    /// The seconds after `at_ms` at which the line ends by its writer's
    /// own wish; 0: none of its own. The room's timer may end it sooner,
    /// and never later (`crate::room::line_end`).
    pub expire: u32,
    /// 0: a line of text. 1 to `ROOM_REACTIONS`: a reaction to the line
    /// `reply_to` names; with `ROOM_REACTION_OFF` set, it is taken back.
    pub reaction: u8,
    /// The newest lines of the room that the writer's device held when it
    /// wrote this one and that no line it held named, at most
    /// `MAX_ROOM_PARENTS`, in the order of their ids; none: it held none.
    /// A device that holds this line and not a line it names knows that
    /// one is missing (`crate::room::missing`). They say nothing else:
    /// no line is refused for what it names.
    #[psio(max = 2)]
    pub parents: Vec<Id>,
    pub work: RoomWork,
    #[psio(max = 2000)]
    pub text: String,
    /// The line this one answers, or reacts to: by its id.
    pub reply_to: Option<Id>,
    pub image: Option<RoomImage>,
}

/// A line of a PUBLIC room: clear (anybody reads a public room), signed by
/// its author's chat signing key.
#[derive(Debug, Clone, PartialEq, Eq, PsszPack, PsszUnpack, ToPsszSchema, JsonText)]
pub struct RoomLine {
    pub line: RoomLineSigned,
    pub sig: [u8; 64],
}

/// The line a `RoomNote` takes back.
#[derive(Debug, Clone, Default, PartialEq, Eq, PsszPack, PsszUnpack, ToPsszSchema, JsonText)]
pub struct RoomDelete {
    /// The line's id.
    pub id: Id,
    /// What the line's signature is over
    /// (`crate::clear::room_line_signed`), handed on by the line's own
    /// author when it takes the line back. With it anybody sees, holding
    /// nothing of the line, that the note's author wrote the line named:
    /// the id computed from that author and these bytes is `id`. They
    /// give away nothing of the line's text: they are a digest of the
    /// whole signed record, the writer's 16 random bytes in it. None:
    /// the note shows no such thing (a holder of the right to delete
    /// needs none).
    pub signed: Option<[u8; 32]>,
}

/// What a `RoomNote` says of a message of its room.
#[derive(Debug, Clone, PartialEq, Eq, PsszPack, PsszUnpack, ToPsszSchema, JsonText)]
pub enum RoomNoteWhat {
    /// "This line is taken back."
    Delete(RoomDelete),
    /// "This message is the room's pinned one"; with none: "nothing is
    /// pinned".
    Pin(Option<Id>),
}

/// What a `RoomNote` signs: all of it but the signature. It carries no id:
/// a note's is computed as a line's is (`crate::clear::room_note_id`), and
/// a device takes a note once and passes it on once by it. It has no
/// random bytes: what a note says is no secret, and a note is never taken
/// back. (So two notes of one author that say the same at the same time
/// are one note.)
#[derive(Debug, Clone, PartialEq, Eq, PsszPack, PsszUnpack, ToPsszSchema, JsonText)]
pub struct RoomNoteSigned {
    pub room: RoomName,
    pub author: Account,
    /// The version of `author`'s key row that signed.
    pub author_version: u32,
    /// The note's time, in a line's form.
    pub at_ms: u64,
    pub tick: u16,
    pub what: RoomNoteWhat,
}

/// A note on a message of a PUBLIC room: that it is taken back, or that it
/// is the pinned one. Clear and signed by its author's chat signing key, as
/// a line is, and like a line never on chain. The signature says who wrote
/// the note, not that they may: that is `crate::room::judge_note`.
#[derive(Debug, Clone, PartialEq, Eq, PsszPack, PsszUnpack, ToPsszSchema, JsonText)]
pub struct RoomNote {
    pub note: RoomNoteSigned,
    pub sig: [u8; 64],
}

/// WHERE A MESSAGE STANDS IN ITS ROOM: by its time (milliseconds, then the
/// counter), and of two of one time by its id. The order a room's lines
/// are read in, and what an ask for earlier messages names a stretch of
/// the room by. A note's time is of the same form.
#[derive(
    Debug,
    Clone,
    Copy,
    Default,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    PsszPack,
    PsszUnpack,
    ToPsszSchema,
    JsonText,
)]
pub struct RoomKey {
    pub at_ms: u64,
    pub tick: u16,
    pub id: Id,
}

impl RoomKey {
    /// Above every line's place.
    pub const LAST: RoomKey = RoomKey {
        at_ms: u64::MAX,
        tick: u16::MAX,
        id: [0xff; 16],
    };

    /// The place of a line.
    pub fn of(line: &RoomLineSigned, id: Id) -> RoomKey {
        RoomKey {
            at_ms: line.at_ms,
            tick: line.tick,
            id,
        }
    }

    /// Its time: the milliseconds and the counter.
    pub fn time(&self) -> (u64, u16) {
        (self.at_ms, self.tick)
    }
}

/// A stretch of a room: what stands after `after` and before `before`,
/// neither of the two with it.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PsszPack, PsszUnpack, ToPsszSchema, JsonText,
)]
pub struct RoomRange {
    /// None: from the room's first message.
    pub after: Option<RoomKey>,
    pub before: RoomKey,
}

impl RoomRange {
    /// Every place: what a device asks that holds nothing of the room, a
    /// FIRST ASK.
    pub const ALL: RoomRange = RoomRange {
        after: None,
        before: RoomKey::LAST,
    };

    /// Whether a line at `key` stands inside.
    pub fn holds(&self, key: &RoomKey) -> bool {
        !self.after.is_some_and(|after| *key <= after) && *key < self.before
    }

    /// Whether a note dated `at_ms` is inside. A note has no place among
    /// the lines and goes by its milliseconds alone; the milliseconds of
    /// the two ends are inside.
    pub fn dated(&self, at_ms: u64) -> bool {
        !self.after.is_some_and(|after| at_ms < after.at_ms) && at_ms <= self.before.at_ms
    }

    /// Whether a note is inside, for AN ASK FOR NOTES ALONE
    /// (`RoomAsk::most` 0). Such an ask is given on, answer after answer,
    /// so its notes have a place of their own: a note's time, and of two
    /// of one time its id (`crate::clear::room_note_id`). Inside is from
    /// the milliseconds of `after` on, and under `before` by that place.
    /// So the ask that follows a full answer begins exactly under the
    /// last note that answer gave: no note is given twice, and of notes
    /// of one time none is passed by.
    pub fn noted(&self, at: &RoomKey) -> bool {
        !self.after.is_some_and(|after| at.at_ms < after.at_ms) && *at < self.before
    }
}

/// AN ASK FOR EARLIER MESSAGES OF A ROOM, from one device to another.
/// Clear and unsigned: nothing it says is believed, and what comes of it
/// is held to the same rule as everything else (see [`RoomAnswer`]).
#[derive(Debug, Clone, Default, PartialEq, Eq, PsszPack, PsszUnpack, ToPsszSchema, JsonText)]
pub struct RoomAsk {
    pub room: RoomName,
    /// Messages wanted by their ids: those that lines the asker holds
    /// name and it does not hold. At most `MAX_ROOM_WANTED`.
    #[psio(max = 64)]
    pub wanted: Vec<Id>,
    /// And what stands in this stretch of the room; none: only the
    /// wanted.
    pub range: Option<RoomRange>,
    /// The most lines to give. 0, with a stretch: AN ASK FOR NOTES ALONE,
    /// by which a device that was away asks for the notes made since
    /// (`crate::held`). No line is asked for by the stretch, and the
    /// stretch is of the notes ([`RoomRange::noted`]).
    pub most: u32,
}

/// THE ANSWER TO A [`RoomAsk`]. Clear and unsigned, and nothing is
/// believed for the answer's sake: every line and every note in it is
/// signed by its own author and is judged by the asker as history
/// (`crate::room`), and the asker takes from it only what it asked for.
/// What it says beyond them is one peer's word and no more: a peer can
/// leave lines out, and can say `start` falsely.
#[derive(Debug, Clone, Default, PartialEq, Eq, PsszPack, PsszUnpack, ToPsszSchema, JsonText)]
pub struct RoomAnswer {
    pub room: RoomName,
    /// Notes: the note that says which message is pinned; that a message
    /// asked for by its id was taken back, in the line's place; and the
    /// delete notes dated inside the stretch. At most `MAX_ANSWER_NOTES`.
    /// To an ask for notes alone: the notes inside its stretch, the
    /// newest first whatever they say; with `MAX_ANSWER_NOTES` of them
    /// the answerer may hold more under the last.
    #[psio(max = 65)]
    pub notes: Vec<RoomNote>,
    /// Lines: the pinned one, those asked for by their ids, then the
    /// stretch's, the newest first. At most `MAX_ANSWER_LINES`.
    #[psio(max = 64)]
    pub lines: Vec<RoomLine>,
    /// The answerer left out nothing it holds of what was asked.
    pub whole: bool,
    /// Nothing is earlier than what it gave: the room starts there. Said
    /// only of a stretch with no `after`, by a device that made the room.
    /// One peer's word: the asker takes it for nothing
    /// (`crate::room::Earlier`).
    pub start: bool,
}

/// Why a device gives a peer no answer, as the peer is told: one word,
/// which is one byte. A byte that is no word here is no record.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PsszPack, PsszUnpack, ToPsszSchema, JsonText,
)]
#[repr(u8)]
pub enum RoomRefusal {
    /// The peer was given as many answers as the device gives one peer
    /// in one window of its clock (`room_window_answers`).
    #[default]
    Enough = 1,
}

/// A DEVICE'S WORD THAT IT ANSWERS A PEER'S ASKS FOR A ROOM NO MORE FOR
/// NOW, sent in the place of an answer. It names no ask and carries no
/// number. Clear and unsigned: it is the word of the device at the other
/// end of the link it comes over, about its own answers, and it moves
/// nothing but that the asker asks THAT device nothing more for the
/// room until one window of the asker's own clock has passed
/// (`crate::held`). So a device that says it falsely keeps its own
/// answers from the asker, and nobody else's.
#[derive(Debug, Clone, Default, PartialEq, Eq, PsszPack, PsszUnpack, ToPsszSchema, JsonText)]
pub struct RoomRefused {
    pub room: RoomName,
    pub why: RoomRefusal,
}

// ------------------------------------------------- what a device keeps

/// One row of what a device keeps of a public room (`crate::held`): row
/// `n` of the room. Row 0 is the room's head; every other is one slot or
/// one mark.
#[derive(Debug, Clone, PartialEq, Eq, PsszPack, PsszUnpack, ToPsszSchema)]
pub struct RoomRow {
    pub room: RoomName,
    pub n: u32,
    pub what: RoomRowWhat,
}

#[derive(Debug, Clone, PartialEq, Eq, PsszPack, PsszUnpack, ToPsszSchema)]
pub enum RoomRowWhat {
    Head(RoomHead),
    /// A line that is held.
    Line(RoomKept),
    /// A line that was held and taken back: its place, and the delete
    /// note that holds.
    Gone(RoomGone),
    /// A line that was held and has ended: its place.
    Ended(RoomKey),
    /// A delete of a line that was never held: by the note's time and
    /// the line's id, with the note.
    Mark(RoomGone),
}

/// What a device keeps of a room beside its slots and marks.
#[derive(Debug, Clone, Default, PartialEq, Eq, PsszPack, PsszUnpack, ToPsszSchema)]
pub struct RoomHead {
    /// The most slots, and the most marks.
    pub keep: u32,
    /// This device made the room.
    pub made_here: bool,
    /// THE TIME THE ROOM WAS MADE, as the chain says it, in milliseconds.
    /// A room's name is all that its records carry of it, and a name is
    /// free again when its room is closed: a room of this name made at
    /// another time is another room, and nothing held of this one is of
    /// it (`crate::held`).
    pub made_ms: u64,
    /// The newest place the bound ever dropped; none: it dropped none.
    pub edge: Option<RoomKey>,
    /// The pin note that holds.
    pub pin: Option<RoomNote>,
    /// The highest row number in use.
    pub top: u32,
    /// The floor: the lowest place the device was filled down to in order
    /// (`crate::held`); none: it took nothing in order yet.
    pub floor: Option<RoomKey>,
    /// The ceiling: the notes dated up to this time were asked for and
    /// given (`crate::held`); none: no peer has given it a note it asked
    /// for yet.
    pub ceiling: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, PsszPack, PsszUnpack, ToPsszSchema)]
pub struct RoomKept {
    pub key: RoomKey,
    pub line: RoomLine,
    /// The line's end, as said when it was taken.
    pub end: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, PsszPack, PsszUnpack, ToPsszSchema)]
pub struct RoomGone {
    pub key: RoomKey,
    /// The delete note's id.
    pub note_id: Id,
    pub note: RoomNote,
}

/// THE MOST BYTES of a room's records, packed. Each is the size of the
/// largest record of its kind that packs: a test packs that record and
/// holds the number to it (`checks/line.rs`), so a record that grows is
/// seen here.
pub const MAX_ROOM_LINE_SIGNED: usize =
    MAX_ROOM_NAME + MAX_ROOM_TEXT + 16 * MAX_ROOM_PARENTS + MAX_ROOM_MIME + 128;
pub const MAX_ROOM_LINE: usize = MAX_ROOM_LINE_SIGNED + 68;
pub const MAX_ROOM_NOTE_SIGNED: usize = MAX_ROOM_NAME + 76;
pub const MAX_ROOM_NOTE: usize = MAX_ROOM_NOTE_SIGNED + 66;
pub const MAX_ROOM_ASK: usize = MAX_ROOM_NAME + 16 * MAX_ROOM_WANTED + 69;
pub const MAX_ROOM_REFUSED: usize = MAX_ROOM_NAME + 3;
pub const MAX_ROOM_ROW: usize = MAX_ROOM_NAME + MAX_ROOM_LINE + 54;

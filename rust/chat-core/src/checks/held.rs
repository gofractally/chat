//! The room a device keeps (`chat_core::held`): what is taken and what is
//! passed on, the bound and the edge, lines taken back and deletes that
//! come before their lines, the pin, the end, what a page reads, and that
//! the value made again from its rows is the value; then asking for a
//! room's earlier messages, answering, and an answer taken; the ceiling,
//! with the round of asking for the notes made since; and asking for the
//! lines written since.

use super::common;
use chat_core::clear::{
    make_room_line, make_room_note, room_line_id, room_line_id_of, room_line_signed, room_note_id,
    sign_room_line, sign_room_note, ClearError,
};
use chat_core::held::{
    HeldRoom, Noting, Outcome, Reads, Refused, Shown, Why, Writer, Writes, Writing,
};
use chat_core::room::{
    missing, Arrival, Dropped, Earlier, Standing, Start, WorkAsked, RIGHT_DELETE, RIGHT_PIN,
};
use chat_core::work::Work;
use chat_core::schema::{self, Carrier, ChatWire, Messages};
use chat_core::wire::*;
use chat_core::Id;
use common::*;
use std::collections::BTreeMap;
use Arrival::{History, Live};

/// The time of these tests, a second of it, an hour before it (what is
/// dated then comes as history), and how long a request waits.
const NOW: u64 = 1_700_000_000_000;
const S: u64 = 1000;
const THEN: u64 = NOW - 3600 * S;
const WAIT: u64 = 15 * S;
const KEPT: Outcome = Outcome::Kept;

fn left(why: Why) -> (Outcome, bool) {
    (Outcome::Left(why), false)
}

fn dropped(why: Dropped) -> (Outcome, bool) {
    (Outcome::Dropped(why), false)
}

fn lobby() -> &'static RoomName {
    named("lobby")
}

/// What the caller read of a writer: a member since long with these
/// rights, in a room with no timer. READ FOR THE LOBBY; the date it is
/// for is put in for each record by the checks' own helpers
/// ([`read_for`], [`told`]), which read once and say so each time, and
/// a device of these checks says its own room with it
/// (`Device::read_for`). (The held room refuses what was read for
/// another date or room: a check that hands a reading in by itself says
/// both.)
fn reads(who: &Who, rights: u32) -> Writer {
    Writer {
        room: lobby().clone(),
        at_ms: 0,
        made_ms: 0,
        key: who.pin(),
        replaced_ms: None,
        set_ms: 0,
        standing: Standing {
            member: true,
            joined_ms: 0,
            removed: false,
            rights,
        },
        admins_only: false,
        wait_ms: 0,
        timer: 0,
        every_ms: ROOM_RATE_EVERY_MS,
        work: Default::default(),
    }
}

/// The checks' own: what was read of a writer, as read for a record
/// dated `at_ms`.
fn read_for(by: &Writer, at_ms: u64) -> Writer {
    Writer {
        at_ms,
        ..by.clone()
    }
}

/// The checks' own: what a reader of these tests answers, as the held
/// room's word for a record dated `at_ms`. (The held room takes one of
/// the four words of `Reads` and nothing else; these turn a reading, or
/// none, into one of them.)
trait Told {
    fn told(self, at_ms: u64) -> Reads;
}

impl Told for Writer {
    fn told(self, at_ms: u64) -> Reads {
        Reads::Writer(read_for(&self, at_ms))
    }
}

impl Told for Option<Writer> {
    fn told(self, at_ms: u64) -> Reads {
        self.map_or(Reads::NotYet, |by| by.told(at_ms))
    }
}

impl Told for Reads {
    fn told(self, at_ms: u64) -> Reads {
        match self {
            Reads::Writer(by) => by.told(at_ms),
            other => other,
        }
    }
}

/// A reader of these tests, as the held room is handed one.
fn told<W: Told>(
    reader: impl Fn(Account, u32, u64, u32) -> W,
) -> impl Fn(Account, u32, u64, u32) -> Reads {
    move |author, version, at_ms, block| reader(author, version, at_ms, block).told(at_ms)
}

/// A line of `who` in the lobby. `n` tells its lines apart and is its text.
fn lined(
    who: &Who,
    n: u16,
    at_ms: u64,
    expire: u32,
    reply_to: Option<Id>,
    after: &[Id],
) -> RoomLine {
    let mut salt = [0; 16];
    salt[..2].copy_from_slice(&n.to_le_bytes());
    make_room_line(
        &who.id,
        lobby(),
        salt,
        who.account,
        who.version,
        at_ms,
        expire,
        &n.to_string(),
        reply_to,
        after,
    )
    .unwrap()
}

fn line(who: &Who, n: u16, at_ms: u64, after: &[Id]) -> RoomLine {
    lined(who, n, at_ms, 0, None, after)
}

fn id(line: &RoomLine) -> Id {
    room_line_id(&line.line).unwrap()
}

fn key(line: &RoomLine) -> RoomKey {
    RoomKey::of(&line.line, id(line))
}

fn note(who: &Who, at_ms: u64, what: RoomNoteWhat) -> RoomNote {
    make_room_note(&who.id, lobby(), who.account, who.version, at_ms, what).unwrap()
}

fn note_id(note: &RoomNote) -> Id {
    room_note_id(&note.note).unwrap()
}

/// The line's own author takes it back.
fn own_delete(who: &Who, at_ms: u64, of: &RoomLine) -> RoomNote {
    let what = RoomDelete {
        id: id(of),
        signed: Some(room_line_signed(&of.line).unwrap()),
    };
    note(who, at_ms, RoomNoteWhat::Delete(what))
}

/// A holder of the right takes back whatever has this id.
fn delete(who: &Who, at_ms: u64, id: Id) -> RoomNote {
    note(
        who,
        at_ms,
        RoomNoteWhat::Delete(RoomDelete { id, signed: None }),
    )
}

fn pin(who: &Who, at_ms: u64, message: Option<Id>) -> RoomNote {
    note(who, at_ms, RoomNoteWhat::Pin(message))
}

/// A device: the value, and a store that does what each call says to write.
struct Device {
    room: HeldRoom,
    store: BTreeMap<u32, RoomRow>,
}

impl Device {
    fn new(keep: u32, made_here: bool) -> Device {
        Device::of(lobby(), keep, made_here)
    }

    fn of(room: &RoomName, keep: u32, made_here: bool) -> Device {
        let (room, writes) = HeldRoom::new(room.clone(), keep, made_here, 0);
        let mut device = Device {
            room,
            store: BTreeMap::new(),
        };
        device.write(writes);
        device
    }

    fn write(&mut self, writes: Writes) {
        // No row's number is said twice in one answer, to put or to drop.
        let mut numbers: Vec<u32> = writes.put.iter().map(|row| row.n).collect();
        numbers.extend(&writes.drop);
        numbers.sort();
        assert!(numbers.windows(2).all(|two| two[0] != two[1]), "{writes:?}");
        for n in writes.drop {
            self.store.remove(&n);
        }
        for row in writes.put {
            self.store.insert(row.n, row);
        }
    }

    /// What was read of a writer, as read for this device's room and for
    /// a record dated `at_ms`.
    fn read_for(&self, by: &Writer, at_ms: u64) -> Writer {
        Writer {
            room: self.room.name().clone(),
            ..read_for(by, at_ms)
        }
    }

    /// A line comes by itself: live, as it was written; or (`History`) the device is to hold it as one it
    /// took before, which only these checks can say (`HeldRoom::take_line_as`).
    fn line(&mut self, line: &RoomLine, by: &Writer, how: Arrival, now: u64) -> (Outcome, bool) {
        let by = &self.read_for(by, line.line.at_ms);
        let took = match how {
            Live => self.room.take_line(line, by, now),
            History => self.room.take_line_as(line, by, how, now),
        };
        self.write(took.writes);
        (took.what, took.pass_on)
    }

    fn note(&mut self, note: &RoomNote, by: &Writer, how: Arrival, now: u64) -> (Outcome, bool) {
        let by = &self.read_for(by, note.note.at_ms);
        let took = match how {
            Live => self.room.take_note(note, by, now),
            History => self.room.take_note_as(note, by, how, now),
        };
        self.write(took.writes);
        (took.what, took.pass_on)
    }

    /// The lines a page reads, as the numbers that are their texts.
    fn shown(&self, now: u64) -> Vec<u16> {
        self.room
            .lines(now)
            .iter()
            .map(|line| line.text.parse().unwrap())
            .collect()
    }

    /// The pinned id, and the pinned line's number if a page reads it.
    fn pinned(&self, now: u64) -> Option<(Id, Option<u16>)> {
        let (id, line) = self.room.pin(now)?;
        Some((id, line.map(|line| line.text.parse().unwrap())))
    }

    fn stored(&self) -> Vec<RoomRow> {
        self.store.values().cloned().collect()
    }

    fn head(&self) -> RoomHead {
        match &self.store[&0].what {
            RoomRowWhat::Head(head) => head.clone(),
            other => panic!("row 0 is {other:?}"),
        }
    }

    /// The kinds of the rows in the store, by their numbers.
    fn kinds(&self) -> String {
        let kinds: Vec<&str> = self
            .store
            .values()
            .map(|row| match row.what {
                RoomRowWhat::Head(_) => "head",
                RoomRowWhat::Line(_) => "line",
                RoomRowWhat::Gone(_) => "gone",
                RoomRowWhat::Ended(_) => "ended",
                RoomRowWhat::Mark(_) => "mark",
            })
            .collect();
        kinds.join(" ")
    }

    fn count(&self, kind: &str) -> usize {
        self.kinds().split(' ').filter(|of| *of == kind).count()
    }

    /// The marks in the store: how many say who signed the line they
    /// name (a member's own, as these tests write them), and how many do
    /// not (by a right).
    fn marks(&self) -> (usize, usize) {
        let signed = |row: &RoomRow| match &row.what {
            RoomRowWhat::Mark(mark) => match &mark.note.note.what {
                RoomNoteWhat::Delete(delete) => Some(delete.signed.is_some()),
                _ => None,
            },
            _ => None,
        };
        let own = self.store.values().filter_map(signed);
        let own = own.filter(|own| *own).count();
        (self.count("mark") - own, own)
    }
}

/// The tests' own generator: the same numbers every run.
struct Draw(u64);

impl Draw {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

#[test]
fn a_line_is_kept_and_read_in_its_order_and_only_what_came_live_is_passed_on() {
    let (alice, bob) = (who(1), who(2));
    let (by_alice, by_bob) = (reads(&alice, 0), reads(&bob, 0));
    let mut device = Device::new(8, false);
    let a = line(&alice, 1, NOW - 30 * S, &[]);
    let b = lined(&bob, 2, NOW - 20 * S, 0, Some(id(&a)), &[id(&a)]);
    let c = line(&alice, 3, NOW - 10 * S, &[id(&b)]);
    // In another order than their own; the oldest as history.
    assert_eq!(
        [
            device.line(&c, &by_alice, Live, NOW),
            device.line(&a, &by_alice, History, NOW),
            device.line(&b, &by_bob, Live, NOW)
        ],
        [(KEPT, true), (KEPT, false), (KEPT, true)]
    );
    let read = |of: &RoomLine, text: &'static str| Shown {
        id: id(of),
        author: of.line.author,
        at_ms: of.line.at_ms,
        tick: 0,
        reaction: 0,
        text,
        reply_to: of.line.reply_to,
        image: None,
        gap: false,
    };
    assert_eq!(
        device.room.lines(NOW),
        [read(&a, "1"), read(&b, "2"), read(&c, "3")]
    );
    // Again, forged, and a stranger's: what the judge drops is not passed on, however it came.
    let mut forged = line(&alice, 4, NOW, &[]);
    forged.line.text.push('!');
    let mut stranger = by_bob;
    stranger.standing.member = false;
    assert_eq!(
        [
            device.line(&c, &by_alice, Live, NOW),
            device.line(&forged, &by_alice, Live, NOW),
            device.line(&line(&bob, 5, NOW, &[]), &stranger, Live, NOW)
        ],
        [
            dropped(Dropped::Seen),
            dropped(Dropped::Unsigned(ClearError::BadSignature)),
            dropped(Dropped::NotMember)
        ]
    );
}

#[test]
fn over_its_bound_the_oldest_slot_leaves_and_nothing_as_old_is_taken_again() {
    let alice = who(1);
    let by = reads(&alice, 0);
    let mut device = Device::new(3, false);
    let l = |n: u16| line(&alice, n, THEN + n as u64 * S, &[]);
    // Not yet over: nothing left, and more may lie before.
    for n in [20, 40, 30] {
        device.line(&l(n), &by, History, NOW);
    }
    assert_eq!(
        (
            device.shown(NOW),
            device.head().edge,
            device.room.earlier(3, NOW, WAIT)
        ),
        (vec![20, 30, 40], None, Earlier::More)
    );
    // One more: the oldest leaves, the edge is where it stood, and this device keeps no more.
    assert_eq!(device.line(&l(50), &by, History, NOW), (KEPT, false));
    assert_eq!(
        (
            device.shown(NOW),
            device.head().edge,
            device.room.earlier(3, NOW, WAIT)
        ),
        (vec![30, 40, 50], Some(key(&l(20))), Earlier::NotKept)
    );
    // Under the edge, and above it but older than all a full value holds: not taken.
    assert_eq!(
        [
            device.line(&l(10), &by, History, NOW),
            device.line(&l(25), &by, History, NOW)
        ],
        [left(Why::BeyondKept); 2]
    );
    // The second was dropped for the bound as it came: the edge is where it would have stood.
    assert_eq!(
        (device.shown(NOW), device.head().edge),
        (vec![30, 40, 50], Some(key(&l(25))))
    );
}

#[test]
fn a_line_taken_back_loses_its_text_at_once_and_keeps_its_slot_until_it_is_the_oldest() {
    let (alice, bob) = (who(1), who(2));
    let by = reads(&alice, 0);
    let mut device = Device::new(4, false);
    let l = |n: u16| line(&alice, n, THEN + n as u64 * S, &[]);
    for n in [10, 20, 30] {
        device.line(&l(n), &by, History, NOW);
    }
    // Bob may not take back alice's line; she may, and the note that came live is passed on.
    let gone = own_delete(&alice, NOW, &l(20));
    assert_eq!(
        [
            device.note(&own_delete(&bob, NOW, &l(20)), &reads(&bob, 0), Live, NOW),
            device.note(&gone, &by, Live, NOW)
        ],
        [dropped(Dropped::NoRight), (KEPT, true)]
    );
    // The text is in the value and in its rows no more: the slot holds the note in the line's place.
    assert_eq!(
        (
            device.shown(NOW),
            device.kinds().as_str(),
            device.store[&2].what.clone()
        ),
        (
            vec![10, 30],
            "head line gone line",
            RoomRowWhat::Gone(RoomGone {
                key: key(&l(20)),
                note_id: note_id(&gone),
                note: gone.clone()
            })
        )
    );
    // The line comes again: not taken. The note again: seen.
    assert_eq!(
        [
            device.line(&l(20), &by, History, NOW),
            device.note(&gone, &by, Live, NOW)
        ],
        [left(Why::TakenBack), dropped(Dropped::Seen)]
    );
    // ITS SLOT IS ONE OF THE FOUR: two more lines, and line 10 leaves; a third, and the slot leaves, as the oldest.
    for n in [40, 50, 60] {
        device.line(&l(n), &by, History, NOW);
    }
    assert_eq!(
        (device.shown(NOW), device.head().edge),
        (vec![30, 40, 50, 60], Some(key(&l(20))))
    );
}

#[test]
fn a_delete_that_comes_before_its_line_holds_it_out_and_one_dated_before_its_line_does_nothing() {
    let alice = who(1);
    let by = reads(&alice, 0);
    let mut device = Device::new(4, false);
    let x = line(&alice, 1, NOW - 20 * S, &[]);
    let y = line(&alice, 2, NOW - 10 * S, &[]);
    // x: its delete is dated after it and comes first, live. It is believed and passed on, the line is not taken
    // when it comes, and a page reads nothing of either.
    let of_x = own_delete(&alice, NOW - 15 * S, &x);
    assert_eq!(
        [
            device.note(&of_x, &by, Live, NOW),
            device.line(&x, &by, Live, NOW),
            device.note(&of_x, &by, Live, NOW)
        ],
        [(KEPT, true), left(Why::TakenBack), dropped(Dropped::Seen)]
    );
    assert_eq!(
        (device.shown(NOW), device.kinds().as_str()),
        (vec![], "head mark")
    );
    // y: its delete is dated BEFORE it. It comes first and is believed, as nobody can know better yet. Then the
    // line comes and is kept, and the mark goes. The note again: it is before its line.
    let of_y = own_delete(&alice, NOW - 15 * S, &y);
    assert_eq!(
        [
            device.note(&of_y, &by, Live, NOW).0,
            device.line(&y, &by, Live, NOW).0,
            device.note(&of_y, &by, Live, NOW).0
        ],
        [KEPT, KEPT, Outcome::Left(Why::BeforeItsLine)]
    );
    assert_eq!(
        (device.shown(NOW), device.kinds().as_str()),
        (vec![2], "head mark line")
    );
}

#[test]
fn of_two_deletes_of_one_line_the_newer_note_holds_in_whatever_order_they_came() {
    let (alice, carol, dave) = (who(1), who(3), who(4));
    let l = line(&alice, 1, THEN, &[]);
    let early = delete(&carol, THEN + 10 * S, id(&l));
    let late = delete(&carol, THEN + 20 * S, id(&l));
    // Two of one time: the larger id of the note is the newer.
    let one = delete(&carol, THEN + 30 * S, id(&l));
    let other = delete(&dave, THEN + 30 * S, id(&l));
    let (smaller, larger) = if note_id(&one) < note_id(&other) {
        (one, other)
    } else {
        (other, one)
    };
    // What became of two notes, and the note a device holds after them: with the line held (a Gone slot), and
    // never held (a mark).
    let holds = |held: bool, notes: [&RoomNote; 2]| {
        let mut device = Device::new(4, false);
        if held {
            device.line(&l, &reads(&alice, 0), History, NOW);
        }
        let took = notes.map(|note| {
            let by = if note.note.author == carol.account {
                &carol
            } else {
                &dave
            };
            device.note(note, &reads(by, RIGHT_DELETE), History, NOW).0
        });
        let holding = device.stored().into_iter().find_map(|row| match row.what {
            RoomRowWhat::Gone(gone) | RoomRowWhat::Mark(gone) => Some(gone.note_id),
            _ => None,
        });
        (took, holding)
    };
    let older = Outcome::Left(Why::Older);
    for held in [true, false] {
        assert_eq!(
            [holds(held, [&early, &late]), holds(held, [&late, &early])],
            [
                ([KEPT, KEPT], Some(note_id(&late))),
                ([KEPT, older], Some(note_id(&late)))
            ],
            "the line was held: {held}"
        );
        assert_eq!(
            [
                holds(held, [&smaller, &larger]),
                holds(held, [&larger, &smaller])
            ],
            [
                ([KEPT, KEPT], Some(note_id(&larger))),
                ([KEPT, older], Some(note_id(&larger)))
            ],
            "the line was held: {held}"
        );
    }
}

#[test]
fn a_delete_that_names_a_note_takes_back_nothing() {
    let (alice, carol) = (who(1), who(3));
    let admin = reads(&carol, RIGHT_DELETE | RIGHT_PIN);
    let mut device = Device::new(4, false);
    let l = |n: u16| line(&alice, n, THEN + n as u64 * S, &[]);
    for n in [10, 20] {
        device.line(&l(n), &reads(&alice, 0), History, NOW);
    }
    // The three kinds of note a value holds: the pin note, the note of a Gone slot, the note of a mark.
    let held = [
        pin(&carol, THEN + 30 * S, Some(id(&l(10)))),
        delete(&carol, THEN + 30 * S, id(&l(20))),
        delete(&carol, THEN + 30 * S, [7; 16]),
    ];
    for note in &held {
        device.note(note, &admin, History, NOW);
    }
    assert_eq!(
        [&held[0], &held[1], &held[2]].map(|note| device.note(
            &delete(&carol, NOW, note_id(note)),
            &admin,
            Live,
            NOW
        )),
        [left(Why::NotALine); 3]
    );
}

#[test]
fn a_member_at_full_rate_sending_only_deletes_of_ids_nobody_holds_pushes_out_no_line() {
    let (alice, mallory) = (who(1), who(5));
    let mut device = Device::new(4, true);
    for n in [10, 20, 30, 40] {
        let l = line(&alice, n, THEN + n as u64 * S, &[]);
        device.line(&l, &reads(&alice, 0), History, NOW);
    }
    let before = (device.shown(NOW), device.room.earlier(3, NOW, WAIT));
    // One a second for 300 seconds, which is its rate, each of a line that the member "wrote": 32 bytes of
    // its choosing give an id. Every one is taken and passed on.
    let mut now = NOW;
    for n in 0..300u32 {
        now += S;
        let mut signed = [0; 32];
        signed[..4].copy_from_slice(&n.to_le_bytes());
        let what = RoomDelete {
            id: room_line_id_of(mallory.account, &signed),
            signed: Some(signed),
        };
        let delete = note(&mallory, now, RoomNoteWhat::Delete(what));
        assert_eq!(device.note(&delete, &reads(&mallory, 0), Live, now), (KEPT, true), "{n}");
    }
    // A page reads what it read; and of all those deletes the value keeps as many as its set of members' own
    // marks holds: each put out the one before the last four.
    assert_eq!(
        (device.shown(now), device.room.earlier(3, now, WAIT)),
        before
    );
    assert_eq!((device.count("mark"), device.count("line")), (4, 4));
}

#[test]
fn the_pinned_line_is_never_the_slot_that_leaves_and_leaves_when_the_pin_moves_on() {
    let (alice, carol) = (who(1), who(3));
    let by = reads(&alice, 0);
    let admin = reads(&carol, RIGHT_PIN);
    let mut device = Device::new(3, false);
    let l = |n: u16| line(&alice, n, THEN + n as u64 * S, &[]);
    let pin_at = |at: u64, n: Option<u16>| pin(&carol, THEN + at * S, n.map(|n| id(&l(n))));
    for n in [10, 20, 30] {
        device.line(&l(n), &by, History, NOW);
    }
    // Nothing is pinned; then line 10 is.
    assert_eq!(
        (
            device.pinned(NOW),
            device.note(&pin_at(100, Some(10)), &admin, History, NOW),
            device.pinned(NOW)
        ),
        (None, (KEPT, false), Some((id(&l(10)), Some(10))))
    );
    // Two more lines: 20 and 30 leave for the bound, the pinned line stays.
    for n in [40, 50] {
        device.line(&l(n), &by, History, NOW);
    }
    assert_eq!(
        (device.shown(NOW), device.head().edge),
        (vec![10, 40, 50], Some(key(&l(30))))
    );
    // An older pin note changes nothing, and the one that holds is seen.
    assert_eq!(
        [
            device.note(&pin_at(99, Some(40)), &admin, History, NOW),
            device.note(&pin_at(100, Some(10)), &admin, History, NOW)
        ],
        [left(Why::Older), dropped(Dropped::Seen)]
    );
    // THE PIN MOVES ON: line 10 stood under the edge for the pin alone, and leaves at once.
    device.note(&pin_at(110, Some(50)), &admin, History, NOW);
    assert_eq!(
        (device.shown(NOW), device.pinned(NOW)),
        (vec![40, 50], Some((id(&l(50)), Some(50))))
    );
    // There is room now, and still nothing at or under the edge is taken: line 30 stood AT it. Not for a pin
    // either: of a pin that names line 20 a page reads the id and no line.
    device.note(&pin_at(120, Some(20)), &admin, History, NOW);
    assert_eq!(
        (
            [30, 10, 20].map(|n| device.line(&l(n), &by, History, NOW)),
            device.pinned(NOW)
        ),
        ([left(Why::BeyondKept); 3], Some((id(&l(20)), None)))
    );
    // A pinned line above the edge is taken though it is older than all a full value holds, and another leaves.
    device.line(&l(60), &by, History, NOW);
    device.note(&pin_at(130, Some(35)), &admin, History, NOW);
    assert_eq!(
        (device.line(&l(35), &by, History, NOW), device.shown(NOW)),
        ((KEPT, false), vec![35, 50, 60])
    );
    device.line(&l(70), &by, History, NOW);
    let before = device.shown(NOW);
    // NOTHING IS PINNED, says a newer note: line 35 is under the edge by now, and leaves.
    device.note(&pin_at(140, None), &admin, History, NOW);
    assert_eq!(
        (before, device.pinned(NOW), device.shown(NOW)),
        (vec![35, 60, 70], None, vec![60, 70])
    );
}

#[test]
fn a_row_that_one_call_changes_and_then_drops_is_only_dropped() {
    let (alice, carol) = (who(1), who(3));
    let by = reads(&alice, 0);
    let admin = reads(&carol, RIGHT_PIN);
    let mut device = Device::new(2, false);
    // Line 1 is over five seconds from NOW. It is pinned, so it stays when newer lines fill the value: under
    // the edge, in row 1.
    let first = lined(&alice, 1, NOW, 5, None, &[]);
    device.line(&first, &by, History, NOW);
    device.note(&pin(&carol, NOW, Some(id(&first))), &admin, History, NOW);
    for n in [2, 3] {
        let at = NOW + n as u64 * S;
        device.line(&line(&alice, n, at, &[]), &by, History, at);
    }
    // Its end has come when a note says that nothing is pinned: the call makes the slot bare, and then the slot
    // leaves, for it stood there for the pin alone. Of that row the store is told one thing: drop it.
    let nothing = pin(&carol, NOW + 4 * S, None);
    let took = device
        .room
        .take_note_as(&nothing, &read_for(&admin, NOW + 4 * S), History, NOW + 5 * S);
    let put: Vec<u32> = took.writes.put.iter().map(|row| row.n).collect();
    assert_eq!((took.what, put, took.writes.drop), (KEPT, vec![0], vec![1]));
}

#[test]
fn a_line_whose_end_has_come_is_read_no_more_and_its_slot_stays_bare() {
    let (alice, carol) = (who(1), who(3));
    let by = reads(&alice, 0);
    let admin = reads(&carol, RIGHT_DELETE | RIGHT_PIN);
    let mut device = Device::new(4, true);
    // x ends 5 seconds after it was written, by its writer's wish. y names it. x is the pinned line.
    let x = lined(&alice, 1, NOW, 5, None, &[]);
    let y = line(&alice, 2, NOW + S, &[id(&x)]);
    let end = NOW + 5 * S;
    device.line(&x, &by, Live, NOW);
    device.line(&y, &by, Live, NOW + S);
    device.note(&pin(&carol, NOW + S, Some(id(&x))), &admin, Live, NOW + S);
    // Read a millisecond before its end, and at it: no call changed the value between the two.
    let read = |device: &Device, now: u64| (device.shown(now), device.pinned(now));
    assert_eq!(
        [read(&device, end - 1), read(&device, end)],
        [
            (vec![1, 2], Some((id(&x), Some(1)))),
            (vec![2], Some((id(&x), None)))
        ]
    );
    // The next call that hands in a time turns the slot: one row, with the line's place and nothing of its text.
    let writes = device.room.at(end);
    assert_eq!(
        writes,
        Writes {
            put: vec![RoomRow {
                room: lobby().clone(),
                n: 1,
                what: RoomRowWhat::Ended(key(&x))
            }],
            drop: vec![]
        }
    );
    device.write(writes);
    // ITS ID STAYS KNOWN. The line is not taken again; y, which names it, misses nothing (this device made the
    // room, so the room starts here); and a delete of it changes nothing.
    assert_eq!(
        (
            device.line(&x, &by, History, end),
            device.room.earlier(0, end, WAIT),
            device.note(&delete(&carol, end, id(&x)), &admin, Live, end)
        ),
        (dropped(Dropped::Seen), Earlier::Start, left(Why::LineEnded))
    );
    // A DEVICE THAT NEVER HELD IT (a limit): the judge drops the ended line there, and its id stays missing.
    let mut late = Device::new(4, true);
    assert_eq!(
        (
            late.line(&y, &by, History, end),
            late.line(&x, &by, History, end),
            late.room.earlier(0, end, WAIT)
        ),
        ((KEPT, false), dropped(Dropped::Ended), Earlier::None)
    );
    // The room's timer ends a line as its writer's wish does: as the caller read it when the line was taken.
    let z = line(&alice, 3, NOW + 2 * S, &[]);
    let timed = Writer {
        timer: 5,
        ..by.clone()
    };
    late.line(&z, &timed, History, end);
    assert_eq!(
        [late.shown(NOW + 7 * S - 1), late.shown(NOW + 7 * S)],
        [vec![2, 3], vec![2]]
    );
}

#[test]
fn a_line_says_that_something_before_it_is_missing_where_the_gap_is() {
    let (alice, carol) = (who(1), who(3));
    let by = reads(&alice, 0);
    // The lines of this test by their numbers; each names the lines given, as they are made here.
    let mut made: BTreeMap<u16, RoomLine> = BTreeMap::new();
    for (n, after) in [
        (10, vec![]),
        (20, vec![]),
        (30, vec![20]),
        (40, vec![20, 30]),
        (110, vec![]),
        (120, vec![]),
        (130, vec![]),
        (140, vec![]),
        (150, vec![140, 130]),
        (160, vec![150, 140]),
        (165, vec![]),
        (170, vec![160, 165]),
    ] {
        let named: Vec<Id> = after.iter().map(|n: &u16| id(&made[n])).collect();
        made.insert(n, line(&alice, n, THEN + n as u64 * S, &named));
    }
    // What a page reads after these lines came and then a delete of the line `gone` (held or not): the lines
    // with their mark, and what lies before the oldest on a device that made the room.
    let read = |keep: u32, lines: &[u16], gone: Option<u16>| {
        let mut device = Device::new(keep, true);
        for n in lines {
            device.line(&made[n], &by, History, NOW);
        }
        if let Some(n) = gone {
            let note = delete(&carol, NOW, id(&made[&n]));
            device.note(&note, &reads(&carol, RIGHT_DELETE), History, NOW);
        }
        let gaps: Vec<(u16, bool)> = device
            .room
            .lines(NOW)
            .iter()
            .map(|line| (line.text.parse().unwrap(), line.gap))
            .collect();
        (gaps, device.room.earlier(0, NOW, WAIT))
    };
    // 30 and 40 name 20, which is not held: the gap is before 30, the lower of the two.
    assert_eq!(
        read(8, &[10, 30, 40], None),
        (vec![(10, false), (30, true), (40, false)], Earlier::None)
    );
    // 20 came, or is known as taken back (a mark): nothing is missing, and the room starts at its first line.
    assert_eq!(
        [
            read(8, &[10, 20, 30, 40], None),
            read(8, &[10, 30, 40], Some(20))
        ],
        [
            (
                vec![(10, false), (20, false), (30, false), (40, false)],
                Earlier::Start
            ),
            (vec![(10, false), (30, false), (40, false)], Earlier::Start)
        ]
    );
    // No slot is below 30: what lies before the lowest slot is not a gap among the lines. It is what `earlier`
    // says, and that is never Start while a named message is missing.
    assert_eq!(
        read(8, &[30, 40], None),
        (vec![(30, false), (40, false)], Earlier::None)
    );
    // THE BOUND DROPPED 110, 120 AND 130 (keep is 4), and 140 was taken back. 150 names 130, which the value
    // knows no more: no gap is said for it, nor for any line up to the first that names only what is known
    // (160). Above that a gap is a gap: 170 names 165.
    assert_eq!(
        read(4, &[110, 120, 130, 140, 150, 160, 170], Some(140)),
        (
            vec![(150, false), (160, false), (170, true)],
            Earlier::NotKept
        )
    );
}

#[test]
fn marks_are_bounded_as_slots_are_and_none_stands_at_or_under_the_edge() {
    let (alice, carol) = (who(1), who(3));
    let admin = reads(&carol, RIGHT_DELETE);
    let mut device = Device::new(2, false);
    // A delete of a line that is not held, dated `at` seconds in: the line's id is its date.
    let gone = |at: u8| delete(&carol, THEN + at as u64 * S, [at; 16]);
    let marks = |device: &Device| -> Vec<Id> {
        let of = |row: RoomRow| match row.what {
            RoomRowWhat::Mark(mark) => Some(mark.key.id),
            _ => None,
        };
        device.stored().into_iter().filter_map(of).collect()
    };
    for at in [10, 20] {
        device.note(&gone(at), &admin, History, NOW);
    }
    // The set is full. One older than both is not kept; one between them is, and the oldest leaves for it.
    assert_eq!(
        (
            device.note(&gone(5), &admin, History, NOW),
            device.note(&gone(15), &admin, History, NOW),
            marks(&device)
        ),
        (
            left(Why::BeyondKept),
            (KEPT, false),
            vec![[15; 16], [20; 16]]
        )
    );
    // THE EDGE RISES past them (three lines into two slots): they leave.
    for n in [30, 40, 50] {
        let l = line(&alice, n, THEN + n as u64 * S, &[]);
        device.line(&l, &reads(&alice, 0), History, NOW);
    }
    assert_eq!(
        (device.head().edge.map(|edge| edge.at_ms), marks(&device)),
        (Some(THEN + 30 * S), vec![])
    );
    // And a delete dated under the edge leaves no mark; one dated above it does.
    assert_eq!(
        (
            device.note(&gone(25), &admin, History, NOW),
            device.note(&gone(35), &admin, History, NOW),
            marks(&device)
        ),
        (left(Why::BeyondKept), (KEPT, false), vec![[35; 16]])
    );
}

#[test]
fn two_values_that_took_the_same_lines_and_notes_in_any_order_show_a_page_the_same() {
    let (alice, bob, carol) = (who(1), who(2), who(3));
    let at = |n: u64| THEN + n * S;
    let a: Vec<RoomLine> = [10, 20, 30, 40]
        .map(|n| line(&alice, n, at(n as u64), &[]))
        .to_vec();
    let b = [
        line(&bob, 15, at(15), &[id(&a[0])]),
        line(&bob, 25, at(25), &[id(&a[1]), id(&a[0])]),
        line(&bob, 35, at(35), &[[9; 16]]),
    ];
    enum Item {
        Line(RoomLine),
        Note(RoomNote),
    }
    let mut items: Vec<Item> = a.iter().chain(&b).cloned().map(Item::Line).collect();
    items.extend(
        [
            // Alice takes back 20, by a note dated after it; and 30, by a note dated BEFORE it, which does nothing.
            own_delete(&alice, at(50), &a[1]),
            own_delete(&alice, at(29), &a[2]),
            // Carol takes back 15 twice, and an id that nobody holds.
            delete(&carol, at(60), id(&b[0])),
            delete(&carol, at(70), id(&b[0])),
            delete(&carol, at(60), [8; 16]),
            // Three pin notes: the newest names 25.
            pin(&carol, at(80), Some(id(&a[0]))),
            pin(&carol, at(90), Some(id(&b[1]))),
            pin(&carol, at(85), Some(id(&a[3]))),
        ]
        .map(Item::Note),
    );
    let page = |order: &[usize]| {
        let mut device = Device::new(64, false);
        for at in order {
            match &items[*at] {
                Item::Line(line) => {
                    let by = if line.line.author == alice.account {
                        &alice
                    } else {
                        &bob
                    };
                    device.line(line, &reads(by, 0), History, NOW)
                }
                Item::Note(note) => {
                    let by = if note.note.author == alice.account {
                        reads(&alice, 0)
                    } else {
                        reads(&carol, RIGHT_DELETE | RIGHT_PIN)
                    };
                    device.note(note, &by, History, NOW)
                }
            };
        }
        let lines: Vec<(u16, bool)> = device
            .room
            .lines(NOW)
            .iter()
            .map(|line| (line.text.parse().unwrap(), line.gap))
            .collect();
        (lines, device.pinned(NOW))
    };
    // As they are listed: the lines before the notes on them.
    let mut order: Vec<usize> = (0..items.len()).collect();
    let listed = page(&order);
    assert_eq!(
        listed,
        (
            vec![
                (10, false),
                (25, false),
                (30, false),
                (35, true),
                (40, false)
            ],
            Some((id(&b[1]), Some(25)))
        )
    );
    // And in fifty other orders.
    let mut draw = Draw(0x9e37_79b9_7f4a_7c15);
    for _ in 0..50 {
        for at in (1..order.len()).rev() {
            order.swap(at, draw.below(at + 1));
        }
        assert_eq!(page(&order), listed, "{order:?}");
    }
}

#[test]
fn a_line_that_was_held_and_taken_back_never_returns_whatever_comes_after() {
    let (alice, carol) = (who(1), who(3));
    let by = reads(&alice, 0);
    let admin = reads(&carol, RIGHT_DELETE | RIGHT_PIN);
    // (Each line is signed once and handed out again: the same line comes many times here.)
    let signed = std::cell::RefCell::new(BTreeMap::new());
    let l = |n: u16| -> RoomLine {
        let anew = || line(&alice, n, THEN + n as u64 * S, &[]);
        signed.borrow_mut().entry(n).or_insert_with(anew).clone()
    };
    let gone = own_delete(&alice, THEN + 500 * S, &l(100));
    for seed in 1..=40u64 {
        let mut draw = Draw(seed);
        let mut device = Device::new(3, false);
        // Line 100 is held. Then, in a drawn order: its delete; the line again; newer lines, which push the oldest
        // out; older lines; pin notes that name it, another line, or nothing.
        device.line(&l(100), &by, History, NOW);
        let (mut taken_back, mut newest, mut pins) = (false, 100, 0);
        for step in 0..80 {
            match draw.below(8) {
                0 => {
                    device.note(&gone, &by, History, NOW);
                    taken_back = true;
                }
                1 | 2 => {
                    device.line(&l(100), &by, History, NOW);
                }
                3 => {
                    newest += 1;
                    device.line(&l(newest), &by, History, NOW);
                }
                4 => {
                    let older = 50 + draw.below(60) as u16;
                    device.line(&l(older), &by, History, NOW);
                }
                at => {
                    pins += 1;
                    let named = [Some(l(100)), Some(l(newest)), None][at - 5..][0]
                        .as_ref()
                        .map(id);
                    let note = pin(&carol, THEN + (600 + pins) * S, named);
                    device.note(&note, &admin, History, NOW);
                }
            }
            assert!(
                !(taken_back && device.shown(NOW).contains(&100)),
                "seed {seed}, step {step}"
            );
        }
    }
}

/// `keep` IS HELD TO A CONSTANT, whatever the caller says: every bound of
/// the value is a number of it. And ROWS THAT THE VALUE DID NOT WRITE make
/// no room: what is read of a store is held to the value's own bounds,
/// and no count is taken on a row's word.
#[test]
fn the_most_a_room_keeps_is_a_constant_and_rows_the_value_did_not_write_make_no_room() {
    let kept = |keep: u32| match &HeldRoom::new(lobby().clone(), keep, false, 0).0.rows()[0].what {
        RoomRowWhat::Head(head) => head.keep,
        other => panic!("{other:?}"),
    };
    assert_eq!(
        [kept(0), kept(2), kept(512), kept(ROOM_KEEP), kept(ROOM_KEEP + 1), kept(u32::MAX)],
        [2, 2, 512, ROOM_KEEP, ROOM_KEEP, ROOM_KEEP]
    );
    // THE HIGHEST NUMBER A ROW CAN HAVE is 6,002, by the number. A head that keeps the most a room keeps
    // and says a top that high makes a room; one that says a top one higher makes none.
    let topped = |top: u32| {
        let mut rows = HeldRoom::new(lobby().clone(), ROOM_KEEP, false, 0).0.rows();
        match &mut rows[0].what {
            RoomRowWhat::Head(head) => head.top = top,
            other => panic!("{other:?}"),
        }
        HeldRoom::from_rows(lobby(), rows).is_some()
    };
    assert_eq!((ROOM_ROWS, topped(ROOM_ROWS), topped(ROOM_ROWS + 1)), (6002, true, false));
    // A DEVICE THAT KEEPS FOUR SLOTS, full: four lines, a mark by a right and a member's own mark.
    let (alice, carol) = (who(1), who(3));
    let mut device = Device::new(4, false);
    let lines: Vec<RoomLine> = (1..=4).map(|n| line(&alice, n, THEN + n as u64 * S, &[])).collect();
    for line in &lines {
        device.line(line, &reads(&alice, 0), History, NOW);
    }
    let never = line(&alice, 9, THEN + 9 * S, &[]);
    device.note(&delete(&carol, NOW, [7; 16]), &reads(&carol, RIGHT_DELETE), Live, NOW);
    device.note(&own_delete(&alice, NOW, &never), &reads(&alice, 0), Live, NOW);
    assert_eq!((device.kinds(), device.marks()), ("head line line line line mark mark".into(), (1, 1)));
    let rows = device.stored();
    let made = |rows: &[RoomRow]| HeldRoom::from_rows(lobby(), rows.to_vec()).map(|room| room.rows());
    assert_eq!(made(&rows), Some(rows.clone()));
    // What each row is, to write rows that are not the value's.
    let head = |change: &dyn Fn(&mut RoomHead)| {
        let mut rows = rows.clone();
        match &mut rows[0].what {
            RoomRowWhat::Head(head) => change(head),
            other => panic!("{other:?}"),
        }
        rows
    };
    let with = |n: u32, row: &RoomRow| {
        let mut rows = rows.clone();
        rows.push(RoomRow { n, ..row.clone() });
        rows
    };
    let top = device.head().top;
    assert_eq!(top, 6);
    // A fifth line, of a place of its own, as a row; and a mark of each set more than the room keeps.
    let fifth = line(&alice, 5, THEN + 5 * S, &[]);
    let slot = RoomRow {
        room: lobby().clone(),
        n: top + 1,
        what: RoomRowWhat::Line(RoomKept {
            key: key(&fifth),
            line: fifth.clone(),
            end: None,
        }),
    };
    let mark = |n: u32, note: RoomNote, of: Id| RoomRow {
        room: lobby().clone(),
        n,
        what: RoomRowWhat::Mark(RoomGone {
            key: RoomKey {
                at_ms: note.note.at_ms,
                tick: note.note.tick,
                id: of,
            },
            note_id: note_id(&note),
            note,
        }),
    };
    let more_marks = |own: bool| {
        let mut rows = head(&|head| head.top = 12);
        for n in 1..=4u8 {
            let other = line(&alice, 20 + n as u16, THEN + (20 + n as u64) * S, &[]);
            let note = match own {
                true => own_delete(&alice, NOW + n as u64, &other),
                false => delete(&carol, NOW + n as u64, id(&other)),
            };
            rows.push(mark(top + n as u32, note, id(&other)));
        }
        rows
    };
    for (what, rows) in [
        // THE HEAD SAYS MORE THAN A ROOM KEEPS OR USES, or less than two.
        ("keeps more than the most", head(&|head| head.keep = ROOM_KEEP + 1)),
        ("keeps one", head(&|head| head.keep = 1)),
        ("a top above what its keep can use", head(&|head| head.top = 3 * 4 + 3)),
        ("a top as of the largest number", head(&|head| head.top = u32::MAX)),
        // A `top` UNDER A ROW'S NUMBER: the head says 5, and a row is numbered 6.
        ("a top under a row's number", head(&|head| head.top = top - 1)),
        // TWO ROWS OF ONE NUMBER.
        ("two rows of one number", with(2, &rows[3])),
        // THE HEAD IS ROW 0, AND NO OTHER ROW IS A HEAD. In each of these every number is said once and
        // none is above the top its head says: nothing but that rule refuses them. A second head, under
        // a number of its own; and the head and a line with their numbers exchanged.
        ("a second head", {
            let mut rows = head(&|head| head.top = top + 1);
            rows.push(RoomRow { n: top + 1, ..rows[0].clone() });
            rows
        }),
        ("a line as row 0 and the head as row 1", {
            let mut rows = rows.clone();
            (rows[0].n, rows[1].n) = (rows[1].n, rows[0].n);
            rows
        }),
        // MORE SLOTS THAN IT KEEPS, and more marks of either set.
        ("five slots of four", {
            let mut rows = head(&|head| head.top = top + 1);
            rows.push(slot.clone());
            rows
        }),
        ("five marks by a right", more_marks(false)),
        ("five marks of members' own", more_marks(true)),
        // TWO ROWS OF ONE PLACE: the same line twice, under two numbers; and so a mark.
        ("one line as two rows", {
            let mut rows = head(&|head| head.top = top + 1);
            rows.push(RoomRow { n: top + 1, ..rows[1].clone() });
            rows
        }),
        ("one mark as two rows", {
            let mut rows = head(&|head| head.top = top + 1);
            rows.push(RoomRow { n: top + 1, ..rows[5].clone() });
            rows
        }),
    ] {
        assert_eq!(made(&rows), None, "{what}");
    }
    // (What the rows say within those bounds is taken: a head that says a top above the rows in use, as
    // the value's own head does after rows were dropped under it.)
    let roomy = head(&|head| head.top = 3 * 4 + 2);
    assert!(made(&roomy).is_some());
}

/// A ROOM IS ITS NAME AND THE TIME IT WAS MADE. A name is free again when
/// its room is closed on chain, and a room made later by that name is
/// another room: nothing a device held of the first is of it. The head
/// keeps the making; the value of the room made at another time takes
/// the place of this one, and every row of this one is dropped; and what
/// was read of a writer for a room of another making judges nothing.
#[test]
fn a_room_of_the_same_name_made_at_another_time_is_not_this_one() {
    const FIRST: u64 = THEN - 3600 * S;
    const SECOND: u64 = THEN + 60 * S;
    let (alice, carol) = (who(1), who(3));
    let made = |made_ms: u64| {
        let (room, writes) = HeldRoom::new(lobby().clone(), 8, false, made_ms);
        let mut device = Device {
            room,
            store: BTreeMap::new(),
        };
        device.write(writes);
        device
    };
    // What was read of a writer for the room as it was made at `made_ms`.
    let of = |by: &Writer, made_ms: u64| Writer {
        made_ms,
        ..by.clone()
    };
    let mut device = made(FIRST);
    assert_eq!((device.room.made_ms(), device.head().made_ms), (FIRST, FIRST));
    let lines: Vec<RoomLine> = (1..=3).map(|n| line(&alice, n, THEN + n as u64 * S, &[])).collect();
    let by = of(&reads(&alice, 0), FIRST);
    for line in &lines {
        assert_eq!(device.line(line, &by, History, NOW), (KEPT, false));
    }
    let gone = delete(&carol, THEN + 9 * S, [7; 16]);
    device.note(&gone, &of(&reads(&carol, RIGHT_DELETE), FIRST), History, NOW);
    assert_eq!(device.kinds(), "head line line line mark");
    // The value made again from its rows is of the same making.
    let again = HeldRoom::from_rows(lobby(), device.stored()).unwrap();
    assert_eq!(again.made_ms(), FIRST);
    // WHAT WAS READ FOR A ROOM OF ANOTHER MAKING JUDGES NOTHING: a line that is written into the room made
    // later is not taken by a device that still keeps the first.
    let new = line(&alice, 4, SECOND + S, &[]);
    assert_eq!(
        device.line(&new, &of(&reads(&alice, 0), SECOND), Live, SECOND + S),
        left(Why::ReadForAnother)
    );
    // THE ROOM MADE AT ANOTHER TIME takes the place of this one: its head is written, and every other row
    // of this one is dropped.
    let (room, writes) = device.room.another(8, false, SECOND);
    assert_eq!(writes.put.len(), 1);
    assert_eq!(sorted_numbers(&writes.drop), [1, 2, 3, 4]);
    device.write(writes);
    device.room = room;
    assert_eq!((device.kinds(), device.head().made_ms), ("head".into(), SECOND));
    assert_eq!(device.stored(), device.room.rows());
    assert!(device.shown(NOW).is_empty());
    // It takes what is read for it, and nothing that is read for the first.
    let now = SECOND + S;
    assert_eq!(device.line(&new, &of(&reads(&alice, 0), FIRST), Live, now), left(Why::ReadForAnother));
    assert_eq!(device.line(&new, &of(&reads(&alice, 0), SECOND), Live, now), (KEPT, true));
    assert_eq!(device.shown(now), [4]);
}

fn sorted_numbers(numbers: &[u32]) -> Vec<u32> {
    let mut numbers = numbers.to_vec();
    numbers.sort_unstable();
    numbers
}

#[test]
fn the_value_made_again_from_the_rows_written_is_the_value() {
    let people = [who(1), who(2), who(3)];
    let writers = [
        reads(&people[0], 0),
        reads(&people[1], 0),
        reads(&people[2], RIGHT_DELETE | RIGHT_PIN),
    ];
    // Rows of another room in the same store.
    let mut other = Device::of(named("other"), 4, false);
    let elsewhere = make_room_line(
        &people[0].id,
        named("other"),
        [1; 16],
        people[0].account,
        1,
        THEN,
        0,
        "elsewhere",
        None,
        &[],
    )
    .unwrap();
    other.line(&elsewhere, &writers[0], History, NOW);
    assert_eq!(other.kinds(), "head line");
    assert!(HeldRoom::from_rows(lobby(), other.stored()).is_none());
    let keep = 4;
    for seed in 1..=12u64 {
        let mut draw = Draw(seed);
        let mut device = Device::new(keep, seed % 2 == 0);
        let mut now = NOW;
        let mut lines: Vec<(usize, RoomLine)> = vec![];
        let mut notes: Vec<(usize, RoomNote)> = vec![];
        for step in 0..150u16 {
            now += 400 * draw.below(4) as u64;
            let who = draw.below(3);
            let how = [Live, History][draw.below(2)];
            match draw.below(10) {
                // A new line: dated now or a little before, some with an end of their own, naming lines made before.
                0..=3 => {
                    let after: Vec<Id> = lines
                        .iter()
                        .rev()
                        .take(draw.below(3))
                        .map(|(_, line)| id(line))
                        .collect();
                    let expire = [0, 0, 0, 2][draw.below(4)];
                    let at_ms = now - S * draw.below(3) as u64;
                    let line = lined(&people[who], 1000 + step, at_ms, expire, None, &after);
                    device.line(&line, &writers[who], how, now);
                    lines.push((who, line));
                }
                // A line again.
                4 if !lines.is_empty() => {
                    let (who, line) = &lines[draw.below(lines.len())];
                    device.line(line, &writers[*who], History, now);
                }
                // Its own author takes a line back: by a note dated now, or dated before the line.
                5 if !lines.is_empty() => {
                    let (who, line) = &lines[draw.below(lines.len())];
                    let at_ms = [now, line.line.at_ms - 1][draw.below(2)];
                    let note = own_delete(&people[*who], at_ms, line);
                    device.note(&note, &writers[*who], how, now);
                    notes.push((*who, note));
                }
                // The administrator takes back a line, or an id nobody holds.
                6 => {
                    let named = match draw.below(3) {
                        0 => [step as u8; 16],
                        _ if lines.is_empty() => [0; 16],
                        _ => id(&lines[draw.below(lines.len())].1),
                    };
                    let note = delete(&people[2], now, named);
                    device.note(&note, &writers[2], how, now);
                    notes.push((2, note));
                }
                // A pin: a line, or nothing.
                7 => {
                    let named = match draw.below(4) {
                        0 => None,
                        _ if lines.is_empty() => None,
                        _ => Some(id(&lines[draw.below(lines.len())].1)),
                    };
                    let note = pin(&people[2], now, named);
                    device.note(&note, &writers[2], how, now);
                    notes.push((2, note));
                }
                // A note again.
                8 if !notes.is_empty() => {
                    let (who, note) = &notes[draw.below(notes.len())];
                    device.note(note, &writers[*who], History, now);
                }
                // Only the time.
                _ => {
                    let writes = device.room.at(now);
                    device.write(writes);
                }
            }
            // WHAT WAS WRITTEN is every row of the value, call after call.
            assert_eq!(
                device.stored(),
                device.room.rows(),
                "seed {seed}, step {step}"
            );
            // EVERY BOUND HOLDS, whatever came: slots, the marks of each
            // set, and the numbers the rows have.
            let slots = device.count("line") + device.count("gone") + device.count("ended");
            let highest = *device.store.keys().last().unwrap();
            let (by_right, own) = device.marks();
            assert!(
                slots <= keep as usize
                    && by_right <= keep as usize
                    && own <= keep as usize
                    && highest <= 3 * keep,
                "seed {seed}, step {step}: {}",
                device.kinds()
            );
            // The head says the highest number in use: a room is read alone by its numbers.
            assert_eq!(device.head().top, highest, "seed {seed}, step {step}");
            if step % 10 != 9 {
                continue;
            }
            // THE VALUE FROM ITS ROWS, read out of a store that holds another room's rows too.
            let rows = device.stored().into_iter().chain(other.stored());
            let again = HeldRoom::from_rows(lobby(), rows).unwrap();
            assert_eq!(again.rows(), device.room.rows(), "seed {seed}, step {step}");
            // IT READS THE SAME, and it takes what comes next the same: every line and every note there was,
            // again; a new line; and the time ten seconds on.
            let read = |room: &HeldRoom| {
                let pinned = room.pin(now).map(|(id, line)| (id, line.is_some()));
                let lines: Vec<(Id, bool)> =
                    room.lines(now).iter().map(|l| (l.id, l.gap)).collect();
                (lines, pinned, room.earlier(2, now, WAIT))
            };
            let next = |room: &HeldRoom| {
                let fresh = line(&people[0], 5000 + step, now - 1, &[]);
                let by = |who: usize, at_ms: u64| read_for(&writers[who], at_ms);
                let mut took =
                    vec![room.clone().take_line_as(&fresh, &by(0, now - 1), History, now)];
                for (who, line) in &lines {
                    let by = by(*who, line.line.at_ms);
                    took.push(room.clone().take_line_as(line, &by, History, now));
                }
                for (who, note) in &notes {
                    let by = by(*who, note.note.at_ms);
                    took.push(room.clone().take_note_as(note, &by, History, now));
                }
                (took, room.clone().at(now + 10 * S))
            };
            assert_eq!(read(&again), read(&device.room), "seed {seed}, step {step}");
            assert_eq!(next(&again), next(&device.room), "seed {seed}, step {step}");
        }
    }
}

#[test]
fn a_rate_is_kept_for_4096_writers_at_once_and_history_takes_no_place_there() {
    let by_seed = |n: u16| {
        let mut seed = [0xa5; 32];
        seed[..2].copy_from_slice(&n.to_le_bytes());
        Who {
            account: 100_000 + n as u64,
            version: 1,
            id: identity(&seed),
        }
    };
    // (The room keeps as many slots as any room does, which is fewer than the writers here. Every record of
    // this test is dated a millisecond after the one before it: each is the newest when it comes, so none is
    // left for the bound, and the oldest slots leave, which is nothing to a writer's rate.)
    let many: u16 = 4096;
    let mut device = Device::new(ROOM_KEEP, false);
    let mut records = 0u64;
    let mut after = |from: u64| {
        records += 1;
        from + records
    };
    // HISTORY HAS NO RATE and takes no place: a line each of 4096 writers, and one more writes live.
    let mut took = vec![];
    for n in 1..=many {
        let who = by_seed(n);
        let old = line(&who, n, after(NOW - 60 * S), &[]);
        took.push(device.line(&old, &reads(&who, 0), History, NOW));
    }
    let places = device.room.on_account();
    let last = by_seed(many + 1);
    took.push(device.line(&line(&last, 1, after(NOW), &[]), &reads(&last, 0), Live, NOW));
    assert!(
        took.iter().rev().skip(1).all(|took| *took == (KEPT, false))
            && took[many as usize] == (KEPT, true),
        "{:?}",
        took.iter().position(|took| took.0 != KEPT)
    );
    assert_eq!((places, device.room.on_account()), (0, 1));
    // LIVE: 4095 more writers are on account with that one, and the next finds no place: its line and its note
    // are not taken and not passed on. As history its line is taken.
    for n in 1..many {
        let who = by_seed(n);
        let live = line(&who, 9000, after(NOW), &[]);
        assert_eq!(device.line(&live, &reads(&who, 0), Live, NOW), (KEPT, true), "{n}");
    }
    let late = by_seed(many);
    let by = reads(&late, 0);
    // (`y` is dated after every record of this test: it comes last.)
    let (x, y) = (line(&late, 9001, after(NOW), &[]), line(&late, 9002, NOW + 30 * S, &[]));
    let full = [
        device.line(&x, &by, Live, NOW),
        device.note(&own_delete(&late, after(NOW), &y), &by, Live, NOW),
        device.line(&x, &by, History, NOW),
    ];
    // THE BOUND: 4096 writers are on account, and the history line took no place there.
    let places = device.room.on_account();
    // NO WRITER ON ACCOUNT IS PUT OUT FOR ANOTHER, so none has a burst again but by the rule. `last` is held to
    // its rate and to nothing more while the table is full and `late` knocks: nine more lines, and its
    // eleventh is too fast.
    let mut more = vec![];
    for n in 2..=11 {
        more.push(device.line(&line(&last, n, after(NOW), &[]), &reads(&last, 0), Live, NOW));
        more.push(device.line(&line(&late, 9100 + n, after(NOW), &[]), &by, Live, NOW));
    }
    let as_said: Vec<(Outcome, bool)> = (2..=11)
        .flat_map(|n| {
            let own = if n < 11 { (KEPT, true) } else { dropped(Dropped::TooFast) };
            [own, left(Why::Busy)]
        })
        .collect();
    assert_eq!(more, as_said);
    // WHAT MEMBERS WRITE KEEPS NO ADMINISTRATOR'S NOTE OUT: the counts of the notes written by a right are
    // kept apart. Every place of the members' counts is taken, as `late` was told just now; an administrator
    // that is on no account takes a line back, live, and is heard. The members' counts are as they were.
    let carol = who(3);
    let gone = delete(&carol, after(NOW), id(&x));
    assert_eq!(device.note(&gone, &reads(&carol, RIGHT_DELETE), Live, NOW), (KEPT, true));
    assert_eq!(device.room.on_account(), 4096);
    assert_eq!(
        (
            full,
            places,
            device.room.on_account(),
            // A second later the others' time has come, and there is a place.
            device.line(&y, &by, Live, NOW + S)
        ),
        (
            [left(Why::Busy), left(Why::Busy), (KEPT, false)],
            4096,
            4096,
            (KEPT, true)
        )
    );
}

#[test]
fn a_writer_is_charged_only_for_what_is_passed_on() {
    // Alice has a burst of ten. Nine lines; then five times a line that an administrator took back before it
    // came, which is not taken and costs her nothing; so a tenth line goes, and an eleventh does not.
    let (alice, carol) = (who(1), who(3));
    let by = reads(&alice, 0);
    let mut device = Device::new(16, false);
    let back = line(&alice, 100, NOW, &[]);
    device.note(
        &delete(&carol, NOW, id(&back)),
        &reads(&carol, RIGHT_DELETE),
        History,
        NOW,
    );
    let mut took = vec![];
    for n in 1..=9 {
        took.push(device.line(&line(&alice, n, NOW, &[]), &by, Live, NOW));
    }
    for _ in 0..5 {
        took.push(device.line(&back, &by, Live, NOW));
    }
    for n in 10..=11 {
        took.push(device.line(&line(&alice, n, NOW, &[]), &by, Live, NOW));
    }
    let mut expected = vec![(KEPT, true); 9];
    expected.extend([left(Why::TakenBack); 5]);
    expected.extend([(KEPT, true), dropped(Dropped::TooFast)]);
    assert_eq!(took, expected);
}

#[test]
fn a_value_keeps_as_many_slots_as_it_was_made_for_and_never_fewer_than_two() {
    let alice = who(1);
    let by = reads(&alice, 0);
    let held = |keep: u32, lines: u16| {
        let mut device = Device::new(keep, false);
        for n in 1..=lines {
            device.line(&line(&alice, n, THEN + n as u64 * S, &[]), &by, History, NOW);
        }
        device.shown(NOW).len()
    };
    assert_eq!(
        [held(ROOM_KEEP, 2001), held(1, 3), held(0, 3)],
        [2000, 2, 2]
    );
    // The largest line there is, as the row it is kept in.
    let room = named(&"r".repeat(MAX_ROOM_NAME));
    let largest = make_room_line(
        &alice.id,
        room,
        [0xff; 16],
        alice.account,
        alice.version,
        THEN,
        u32::MAX,
        &"x".repeat(MAX_ROOM_TEXT),
        Some([9; 16]),
        &[[8; 16]; MAX_ROOM_PARENTS],
    )
    .unwrap();
    let mut device = Device::of(room, 2, false);
    assert_eq!(device.line(&largest, &by, History, NOW), (KEPT, false));
    let row = &device.store[&1];
    assert_eq!(unpack::<RoomRow>(&pack(row).unwrap()).as_ref(), Ok(row));
    println!(
        "SIZE the largest row of a held room: {} bytes",
        pack(row).unwrap().len()
    );
}

// ------------------------------- asking, answering, and an answer taken

/// What the caller reads of the people of these tests, whenever it is asked: who(3) administers.
fn everyone(author: Account, _version: u32, _at_ms: u64, _block: u32) -> Option<Writer> {
    let n = (author - 1000) as u8;
    let rights = if n == 3 { RIGHT_DELETE | RIGHT_PIN } else { 0 };
    Some(reads(&who(n), rights))
}

/// An answer with nothing in it.
fn nothing(start: bool) -> RoomAnswer {
    RoomAnswer {
        room: lobby().clone(),
        notes: vec![],
        lines: vec![],
        whole: true,
        start,
    }
}

fn asks(wanted: &[Id], range: Option<(Option<RoomKey>, RoomKey)>, most: u32) -> RoomAsk {
    RoomAsk {
        room: lobby().clone(),
        wanted: wanted.to_vec(),
        range: range.map(|(after, before)| RoomRange { after, before }),
        most,
    }
}

/// The range that is everything, as it is on the wire.
const ALL: (Option<RoomKey>, RoomKey) = (
    None,
    RoomKey::LAST,
);

/// The lines 1 to `n` of alice, a second apart, each naming the one before it; and `also`: (a line, one more
/// line it names).
fn chain(n: u16, also: &[(u16, u16)]) -> BTreeMap<u16, RoomLine> {
    let alice = who(1);
    let mut made: BTreeMap<u16, RoomLine> = BTreeMap::new();
    for k in 1..=n {
        let mut after: Vec<Id> = made.get(&(k - 1)).map(id).into_iter().collect();
        let more = also.iter().filter(|(line, _)| *line == k);
        after.extend(more.map(|(_, named)| id(&made[named])));
        made.insert(k, line(&alice, k, THEN + k as u64 * S, &after));
    }
    made
}

/// A line of `who` in the lobby with this text.
fn texted(who: &Who, n: u16, at_ms: u64, expire: u32, text: &str) -> RoomLine {
    let mut salt = [0; 16];
    salt[..2].copy_from_slice(&n.to_le_bytes());
    make_room_line(
        &who.id,
        lobby(),
        salt,
        who.account,
        who.version,
        at_ms,
        expire,
        text,
        None,
        &[],
    )
    .unwrap()
}

impl Device {
    /// A device that took these lines of `made` as history.
    fn holding(keep: u32, made_here: bool, made: &BTreeMap<u16, RoomLine>, held: &[u16]) -> Device {
        let mut device = Device::new(keep, made_here);
        for n in held {
            device.line(&made[n], &reads(&who(1), 0), History, NOW);
        }
        device
    }

    /// What it asks of `peers` peers now, for ten lines.
    fn ask(&mut self, peers: u32) -> Option<RoomAsk> {
        self.room.ask(peers, NOW, 10)
    }

    /// The device is to have made this ask of one peer, whatever it holds: an ask that a check writes out
    /// to try one rule of taking by itself (`HeldRoom::ask_as`, which only the checks can call).
    fn asked(&mut self, ask: &RoomAsk) {
        self.room.ask_as(ask, 1, NOW);
    }

    /// Takes the answer of peer `from`: what became of its notes, and of its lines.
    fn answer(
        &mut self,
        ask: &RoomAsk,
        answer: &RoomAnswer,
        from: u32,
    ) -> (Vec<Outcome>, Vec<Outcome>) {
        self.answer_read(ask, answer, from, everyone)
    }

    /// The same, the caller knowing of the writers what `writer` says.
    fn answer_read<W: Told>(
        &mut self,
        ask: &RoomAsk,
        answer: &RoomAnswer,
        from: u32,
        writer: impl Fn(Account, u32, u64, u32) -> W,
    ) -> (Vec<Outcome>, Vec<Outcome>) {
        let took = self.room.take_answer(ask, answer, from, NOW, told(writer));
        self.write(took.writes);
        (took.notes, took.lines)
    }
}

#[test]
fn the_newest_gap_is_asked_first_and_one_that_every_peer_asked_left_as_it_was_is_passed_over() {
    // Nine lines, each naming the one before it, and line 9 naming line 7 too. The device holds 1, 2, 5, 6, 8
    // and 9: it misses 4 (named by 5), 7 (named by 8 and by 9), and 3, which nothing it holds names.
    let made = chain(9, &[(9, 7)]);
    let (i, k) = (|n: u16| id(&made[&n]), |n: u16| key(&made[&n]));
    let mut device = Device::holding(16, false, &made, &[1, 2, 5, 6, 8, 9]);
    // Nobody to ask: nothing is asked.
    assert_eq!(device.ask(0), None);
    // THE NEWEST GAP: from the slot below the lowest of the lines in a row that name a message it does not know
    // (8 and 9), up to that line. WANTED: what the newest lines name first, each id once.
    let first = asks(&[i(7), i(4)], Some((Some(k(6)), k(8))), 10);
    assert_eq!(device.ask(3), Some(first.clone()));
    // WHAT IS ASKED AND OPEN IS NOT SAID AGAIN.
    assert_eq!(device.ask(3), None);
    // ONE PEER LEAVES THE GAP AS IT WAS, and says so twice (its second answer is not taken). That is one
    // peer's word, and the other two have not answered: the gap is not passed over, and nothing new is asked.
    let not_asked = Outcome::Left(Why::NotAsked);
    let strange = RoomAnswer {
        notes: vec![delete(&who(3), THEN + 3 * S, [3; 16])],
        ..nothing(false)
    };
    assert_eq!(device.answer(&first, &strange, 0), (vec![not_asked], vec![]));
    assert_eq!(device.answer(&first, &strange, 0), (vec![not_asked], vec![]));
    assert_eq!(device.ask(3), None);
    // The second peer leaves it as it was, and the third leaves without an answer. EVERY PEER ASKED LEFT THE
    // GAP AS IT WAS: it is passed over, the ids that did not come are asked for no more, and the next gap
    // down is asked.
    device.answer(&first, &nothing(false), 1);
    assert_eq!(device.ask(3), None);
    device.room.peer_left(2, NOW);
    let second = asks(&[], Some((Some(k(2)), k(5))), 10);
    assert_eq!(device.ask(3), Some(second.clone()));
    // An answer with a note by a writer the caller knows nothing of is not counted: the peer has not answered
    // until the caller has read of the writer and handed the answer in again. (Two of the three answer so.)
    let inside = RoomAnswer {
        notes: vec![delete(&who(3), THEN + 3 * S, [3; 16])],
        ..nothing(false)
    };
    for from in 1..3 {
        let took = device.answer_read(&second, &inside, from, |_, _, _, _| None);
        assert_eq!(took, (vec![Outcome::Left(Why::UnknownWriter)], vec![]));
    }
    assert_eq!(device.ask(3), None);
    // The third gives line 3, which stands in the gap, and not line 4. The gap that was asked is a gap no more:
    // the one that is left is asked at once, and the ask before it is open no longer.
    let some = RoomAnswer {
        lines: vec![made[&3].clone()],
        ..nothing(false)
    };
    assert_eq!(device.answer(&second, &some, 0), (vec![], vec![KEPT]));
    let third = asks(&[], Some((Some(k(3)), k(5))), 10);
    assert_eq!(device.ask(3), Some(third.clone()));
    assert_eq!(device.answer(&second, &some, 1), (vec![], vec![not_asked]));
    // Nothing comes for it, from any of the three. No gap is left to ask, so what lies below the floor is
    // asked, of the one peer there is now: that is the request `earlier` reads.
    for from in 0..3 {
        device.answer(&third, &nothing(false), from);
    }
    let below = asks(&[], Some((None, k(1))), 10);
    assert_eq!(
        (device.ask(1), device.room.earlier(1, NOW, WAIT)),
        (Some(below.clone()), Earlier::Arriving)
    );
    // While that request stands nothing is asked again; and an answer to a gap's ask is not counted for it.
    device.answer(&third, &nothing(false), 0);
    assert_eq!(
        (device.ask(1), device.room.earlier(1, NOW, WAIT)),
        (None, Earlier::Arriving)
    );
    // A LINE COMES that names a message nobody knows. WHAT WAS PASSED OVER STAYS PASSED: lines 8, 9 and 11
    // name into the first gap, in a row, and its two ends are what they were. The one new id is asked for, by
    // itself; the ids that were asked for in vain are not, and no gap is asked again.
    let eleven = line(&who(1), 11, THEN + 11 * S, &[i(9), [9; 16]]);
    device.line(&eleven, &reads(&who(1), 0), History, NOW);
    assert_eq!(device.ask(3), Some(asks(&[[9; 16]], None, 10)));
    // A PEER THAT COMES IS ASKED BY ITSELF, and nobody else is: with the others, the ask that is open and the
    // request that stands; and of its own, the ids that were asked for in vain and the newest gap that every
    // peer left as it was.
    let came = device.room.peer_came(0, NOW, 10);
    let in_vain = asks(&[i(7), i(4)], Some((Some(k(6)), k(8))), 10);
    assert_eq!(came[2..], [asks(&[[9; 16]], None, 10), below, in_vain.clone()]);
    assert_eq!(device.ask(3), None);
    // Its own ask is its own: another peer's answer to it is an answer to nothing, and its own is taken once.
    let seven = RoomAnswer {
        lines: vec![made[&7].clone()],
        ..nothing(false)
    };
    assert_eq!(device.answer(&in_vain, &seven, 1), (vec![], vec![not_asked]));
    assert_eq!(device.answer(&in_vain, &seven, 0), (vec![], vec![KEPT]));
    assert_eq!(device.answer(&in_vain, &seven, 0), (vec![], vec![not_asked]));
    // WITH THE EDGE SET (three slots, and line 1 left for the bound): a gap above it is asked like any other;
    // what the lowest line names is what the bound dropped; and nothing below the floor is ever asked.
    let mut small = Device::holding(3, false, &made, &[1, 2, 3, 5]);
    let gap = asks(&[i(4)], Some((Some(k(3)), k(5))), 10);
    assert_eq!(small.ask(1), Some(gap.clone()));
    small.answer(&gap, &nothing(false), 0);
    assert_eq!(small.ask(1), None);
}

#[test]
fn what_lies_below_the_floor_is_asked_once_and_each_peer_asked_is_counted_once() {
    let alice = who(1);
    let by = reads(&alice, 0);
    let lone = line(&alice, 50, THEN + 50 * S, &[]);
    let below = asks(&[], Some((None, key(&lone))), 10);
    // A device that holds one line, which names nothing.
    let holding = || {
        let mut device = Device::new(8, false);
        device.line(&lone, &by, History, NOW);
        device
    };
    let state = |device: &Device, peers: u32| device.room.earlier(peers, NOW, WAIT);
    // THREE PEERS. Before it asks, more may lie there; asked, it is arriving.
    let mut device = holding();
    assert_eq!(
        (state(&device, 3), device.ask(3), state(&device, 3)),
        (Earlier::More, Some(below.clone()), Earlier::Arriving)
    );
    // Peer 0 has nothing, and says so twice; peer 1 has nothing: two of the three have answered.
    for from in [0, 0, 1] {
        device.answer(&below, &nothing(false), from);
    }
    assert_eq!(state(&device, 3), Earlier::Arriving);
    // A peer that was not asked is not counted, whatever it says.
    device.answer(&below, &nothing(true), 5);
    assert_eq!(state(&device, 3), Earlier::Arriving);
    // Peer 2 says that nothing is earlier: THE ROOM STARTS HERE, BY ITS WORD. Every peer asked has answered
    // and none gave anything: that is what the page is told, and no more. One peer can say so of any room.
    device.answer(&below, &nothing(true), 2);
    assert_eq!(state(&device, 3), Earlier::None);
    // And so where a named message is missing: a device whose only line names a message it does not hold
    // asks for it by its id with what lies below, and is told the same.
    let naming = line(&alice, 51, THEN + 51 * S, &[[9; 16]]);
    let mut missing = Device::new(8, false);
    missing.line(&naming, &by, History, NOW);
    let wanting = asks(&[[9; 16]], Some((None, key(&naming))), 10);
    assert_eq!(missing.ask(1), Some(wanting.clone()));
    missing.answer(&wanting, &nothing(true), 0);
    assert_eq!((state(&missing, 1), missing.ask(1)), (Earlier::None, None));
    // THE WAIT PASSES and no peer has answered: none.
    let mut waiting = holding();
    waiting.ask(3);
    assert_eq!(waiting.room.earlier(3, NOW + WAIT, WAIT), Earlier::None);
    // A PEER GAVE A NOTE AND NO LINE: a delete of a message nobody here holds, dated where the ask reaches. It
    // is kept. No line came in its turn, so the floor is where it was: the peer is counted as one that had
    // nothing below, and what lies below is not asked again for a note. (Once it was asked again for anything
    // that was kept: one made-up note an answer kept a device asking for as long as its giver liked.)
    let gave = RoomAnswer {
        notes: vec![delete(&who(3), THEN, [7; 16])],
        ..nothing(false)
    };
    let mut given = holding();
    given.ask(1);
    assert_eq!(
        (given.answer(&below, &gave, 0), state(&given, 1), given.ask(1)),
        ((vec![KEPT], vec![]), Earlier::None, None)
    );
    // A REQUEST THAT BROUGHT NOTHING (both peers had none: the state is None) IS NOT FOR EVER. A line comes that
    // is older than the oldest: the request was made of another state. Or a peer comes: it is taken into the
    // request as it stands, and its answer is waited for.
    let over = || {
        let mut device = holding();
        device.ask(2);
        for from in 0..2 {
            device.answer(&below, &nothing(false), from);
        }
        device
    };
    let (mut changed, mut joined) = (over(), over());
    changed.line(&line(&alice, 40, THEN + 40 * S, &[]), &by, History, NOW);
    let came = joined.room.peer_came(0, NOW, 10);
    assert_eq!(came.last(), Some(&below));
    assert_eq!([state(&changed, 2), state(&joined, 2)], [Earlier::More, Earlier::Arriving]);
    // It has nothing either: nothing was given, and nobody else was asked again.
    joined.answer(&below, &nothing(false), 0);
    assert_eq!((state(&joined, 2), joined.ask(2)), (Earlier::None, None));
    // MORE PEERS THAN 64 are asked as 64: when 64 have answered, the request is over.
    let mut many = holding();
    many.ask(100);
    for from in 0..64 {
        many.answer(&below, &nothing(false), from);
    }
    assert_eq!(state(&many, 100), Earlier::None);
    // A DEVICE THAT HOLDS NOTHING asks for everything, and its one peer says that the room starts here:
    // nothing was given. ONLY THE DEVICE THAT MADE THE ROOM reads its start, and by no answer.
    let mut empty = Device::new(8, false);
    let first = empty.ask(1).unwrap();
    empty.answer(&first, &nothing(true), 0);
    assert_eq!(
        (first, state(&empty, 1)),
        (asks(&[], Some(ALL), 10), Earlier::None)
    );
    assert_eq!(state(&Device::new(8, true), 1), Earlier::Start);
}

#[test]
fn an_answer_gives_the_wanted_and_the_range_from_its_newest_end_and_only_what_its_page_reads() {
    let (alice, carol) = (who(1), who(3));
    let by = reads(&alice, 0);
    let admin = reads(&carol, RIGHT_DELETE | RIGHT_PIN);
    let made = chain(9, &[]);
    let (i, k) = (|n: u16| id(&made[&n]), |n: u16| key(&made[&n]));
    // The answerer holds the nine lines and a tenth, which ends a second after NOW. Lines 4 and 8 were taken
    // back; a delete of a message it never held is a mark; line 2 is pinned. It is asked a second after NOW.
    let ended = lined(&alice, 10, NOW - S, 2, None, &[]);
    let at = |halves: u64| THEN + 100 * S + halves * S / 2;
    let gone4 = delete(&carol, at(0), i(4));
    let gone8 = delete(&carol, at(1), i(8));
    let mark = delete(&carol, at(2), [7; 16]);
    let pinning = pin(&carol, at(4), Some(i(2)));
    let answerer = |made_here: bool| {
        let mut device = Device::new(32, made_here);
        device.line(&ended, &by, Live, NOW - S);
        for n in 1..=9 {
            device.line(&made[&n], &by, History, NOW);
        }
        for note in [&gone4, &gone8, &mark, &pinning] {
            device.note(note, &admin, History, NOW);
        }
        device
    };
    // One made the room: what lies before its oldest line is the start. The other does not know.
    let (device, other) = (answerer(true), answerer(false));
    let give = |device: &Device, ask: &RoomAsk| device.room.answer(ask, 0, NOW + S, WAIT);
    let answer = |notes: &[&RoomNote], lines: &[u16], whole: bool, start: bool| {
        Some(RoomAnswer {
            room: lobby().clone(),
            notes: notes.iter().map(|note| (*note).clone()).collect(),
            lines: lines.iter().map(|n| made[n].clone()).collect(),
            whole,
            start,
        })
    };
    // BY THEIR IDS: a line; of a line that was taken back, the delete note; of a marked one, the note; of one
    // that has ended and of one unknown, nothing.
    let wanted = asks(&[i(3), i(4), [7; 16], id(&ended), [9; 16]], None, 10);
    assert_eq!(
        give(&device, &wanted),
        answer(&[&gone4, &mark], &[3], true, false)
    );
    // A RANGE: the lines that stand inside it, the newest first, neither end with them. A line that is wanted
    // too is given once.
    let range = Some((Some(k(5)), k(9)));
    assert_eq!(
        [
            give(&device, &asks(&[], range, 10)),
            give(&device, &asks(&[i(6)], range, 10))
        ],
        [
            answer(&[], &[7, 6], true, false),
            answer(&[], &[6, 7], true, false)
        ]
    );
    // AS MANY LINES AS ASKED FOR: then it is not whole, and does not say where the room starts.
    let two = asks(&[], Some((None, k(6))), 2);
    assert_eq!(give(&device, &two), answer(&[], &[5, 3], false, false));
    // WHOLE, down from line 3, by the device that made the room: the room starts there. Another device does not
    // say so.
    let low = asks(&[], Some((None, k(3))), 10);
    assert_eq!(
        [give(&device, &low), give(&other, &low)],
        [
            answer(&[], &[2, 1], true, true),
            answer(&[], &[2, 1], true, false)
        ]
    );
    // THE NOTES DATED INSIDE THE RANGE, the times of its two ends with them: the pin note; the delete notes of
    // lines this device held, the newest first; then those of lines it never held.
    let dated = |from: u64, to: u64| {
        let place = |halves: u64| RoomKey {
            at_ms: at(halves),
            tick: 0,
            id: [0; 16],
        };
        give(
            &device,
            &asks(&[], Some((Some(place(from)), place(to))), 10),
        )
    };
    assert_eq!(
        [dated(0, 1), dated(1, 2), dated(2, 4), dated(3, 3)],
        [
            answer(&[&gone8, &gone4], &[], true, false),
            answer(&[&gone8, &mark], &[], true, false),
            answer(&[&pinning, &mark], &[], true, false),
            answer(&[], &[], true, false)
        ]
    );
    // A FIRST ASK (its range is everything): the pin note and the pinned line before anything else.
    let first = asks(&[], Some(ALL), 3);
    assert_eq!(
        give(&device, &first),
        answer(&[&pinning, &gone8, &gone4, &mark], &[2, 9, 7], false, false)
    );
    // An ask for another room is not answered.
    let elsewhere = RoomAsk {
        room: named("other").clone(),
        ..first
    };
    assert_eq!(give(&device, &elsewhere), None);
}

#[test]
fn an_answer_is_held_to_one_frame_and_says_that_it_is_not_whole() {
    let (alice, carol) = (who(1), who(3));
    let by = reads(&alice, 0);
    let admin = reads(&carol, RIGHT_DELETE | RIGHT_PIN);
    // A line of alice dated `n` seconds in, with a text of `len` bytes; one as long as a line can be.
    let long = |n: u16, len: usize| texted(&alice, n, THEN + n as u64 * S, 0, &"x".repeat(len));
    let full = |n: u16| long(n, MAX_ROOM_TEXT);
    let answer = |notes: Vec<RoomNote>, lines: Vec<RoomLine>| RoomAnswer {
        room: lobby().clone(),
        notes,
        lines,
        whole: false,
        start: false,
    };
    let packed = |answer: RoomAnswer| psio::to_pssz(&answer).len();
    // THE PIN NOTE AND THE PINNED LINE GO IN FIRST. Line 1 (pinned) and lines 5 to 10 are as long as a line can
    // be, and line 4 is cut so that those and it fill an answer to the byte WITHOUT the note. So with the note
    // line 4 does not go in; and no line after one that did not, short as lines 3 and 2 are.
    let one = full(1);
    let pinning = pin(&carol, THEN + 20 * S, Some(id(&one)));
    let mut lines = vec![one];
    lines.extend((5..=10).rev().map(full));
    let over = packed(answer(vec![], [lines.clone(), vec![full(4)]].concat())) - MAX_ROOM_ANSWER;
    let four = long(4, MAX_ROOM_TEXT - over);
    let mut device = Device::new(32, false);
    for line in lines.iter().chain([&four, &long(3, 1), &long(2, 1)]) {
        device.line(line, &by, History, NOW);
    }
    device.note(&pinning, &admin, History, NOW);
    let all = asks(&[], Some(ALL), 64);
    assert_eq!(
        device.room.answer(&all, 0, NOW, WAIT),
        Some(answer(vec![pinning], lines))
    );
    // AT MOST 65 NOTES: of seventy deletes of messages nobody holds, a second apart, the newest.
    let mut marked = Device::new(128, false);
    let deletes: Vec<RoomNote> = (1..=70u8)
        .map(|n| delete(&carol, THEN + n as u64 * S, [n; 16]))
        .collect();
    for note in &deletes {
        marked.note(note, &admin, History, NOW);
    }
    let newest: Vec<RoomNote> = deletes
        .iter()
        .rev()
        .take(MAX_ANSWER_NOTES)
        .cloned()
        .collect();
    assert_eq!(
        marked.room.answer(&all, 0, NOW, WAIT),
        Some(answer(newest, vec![]))
    );
    // AND NO NOTE AFTER ONE THAT DID NOT GO IN. Eight lines and the SHORTER of two delete notes fill an answer
    // to the byte. The longer one is tried first (it is of a line this device held), and does not go in.
    let short = delete(&carol, THEN + 30 * S, [7; 16]);
    let held = long(20, 1);
    let longer = own_delete(&alice, THEN + 40 * S, &held);
    let lines: Vec<RoomLine> = (12..=18).rev().map(full).collect();
    let filled = answer(
        vec![short.clone()],
        [lines.clone(), vec![full(11)]].concat(),
    );
    let cut = long(11, MAX_ROOM_TEXT - (packed(filled) - MAX_ROOM_ANSWER));
    let mut device = Device::new(32, false);
    for line in lines.iter().chain([&cut, &held]) {
        device.line(line, &by, History, NOW);
    }
    device.note(&short, &admin, History, NOW);
    device.note(&longer, &by, History, NOW);
    let before = RoomKey {
        at_ms: THEN + 50 * S,
        tick: 0,
        id: [0; 16],
    };
    assert_eq!(
        device
            .room
            .answer(&asks(&[], Some((None, before)), 64), 0, NOW, WAIT),
        Some(answer(vec![], [lines, vec![cut]].concat()))
    );
}

/// AN ANSWER HOLDS AT MOST 64 LINES, however short they are and however
/// many its asker asks for: the count is a bound of its own, beside the
/// frame. (Eighty lines of a few bytes fit one frame.)
#[test]
fn an_answer_holds_at_most_64_lines_however_short_and_however_many_are_asked_for() {
    let alice = who(1);
    let lines: Vec<RoomLine> = (1..=80u16).map(|n| line(&alice, n, THEN + n as u64 * S, &[])).collect();
    let holding = |count: usize| {
        let mut device = Device::new(128, false);
        for line in &lines[..count] {
            assert_eq!(device.line(line, &reads(&alice, 0), History, NOW), (KEPT, false));
        }
        device
    };
    // The newest `count` of the first `of` lines, the newest first: as an answer gives them.
    let newest = |of: usize, count: usize| -> Vec<RoomLine> {
        lines[..of].iter().rev().take(count).cloned().collect()
    };
    let device = holding(80);
    for most in [64, 65, 1000, u32::MAX] {
        let answer = device.room.answer(&asks(&[], Some(ALL), most), 0, NOW, WAIT).unwrap();
        assert_eq!((answer.lines.len(), answer.whole), (MAX_ANSWER_LINES, false), "{most}");
        assert_eq!(answer.lines, newest(80, 64), "{most}");
        // The frame did not cut it: all eighty would go in one.
        let each = psio::to_pssz(&answer).len() / MAX_ANSWER_LINES + 1;
        assert!(each * 80 <= MAX_ROOM_ANSWER, "{each}");
    }
    // Fewer are asked for: fewer are given.
    let few = device.room.answer(&asks(&[], Some(ALL), 5), 0, NOW, WAIT).unwrap();
    assert_eq!((few.lines, few.whole), (newest(80, 5), false));
    // And 64 lines that are all a device holds are an answer that is whole.
    let all = holding(64).room.answer(&asks(&[], Some(ALL), 1000), 0, NOW, WAIT).unwrap();
    assert_eq!((all.lines, all.whole), (newest(64, 64), true));
}

#[test]
fn from_an_answer_only_what_was_asked_is_taken() {
    let (alice, carol) = (who(1), who(3));
    let made = chain(9, &[]);
    let (i, k) = (|n: u16| id(&made[&n]), |n: u16| key(&made[&n]));
    let at = |seconds: u64| THEN + seconds * S;
    let not_asked = Outcome::Left(Why::NotAsked);
    // The device holds 1, 2, 5, 6 and 9. It asks for 8 and 4 by their ids, and for the newest gap: between 6
    // and 9.
    let mut device = Device::holding(16, false, &made, &[1, 2, 5, 6, 9]);
    let ask = device.ask(1).unwrap();
    let answer = RoomAnswer {
        notes: vec![
            // It names a wanted id, though it is dated outside the range: taken.
            delete(&carol, at(200), i(8)),
            // Dated inside the range: taken.
            delete(&carol, at(6), [6; 16]),
            // Neither, and a pin note dated outside: not asked for.
            delete(&carol, at(2), [2; 16]),
            pin(&carol, at(300), Some(i(1))),
        ],
        // Wanted by its id, though it stands outside the range; inside the range, though not wanted; neither.
        lines: vec![made[&4].clone(), made[&7].clone(), made[&3].clone()],
        ..nothing(false)
    };
    assert_eq!(
        device.answer(&ask, &answer, 0),
        (
            vec![KEPT, KEPT, not_asked, not_asked],
            vec![KEPT, KEPT, not_asked]
        )
    );
    // THE TWO ENDS of a range are not inside it. A note dated at the time of either is.
    let ends = asks(&[], Some((Some(k(3)), k(6))), 10);
    let answer = RoomAnswer {
        notes: vec![
            delete(&carol, at(3), [3; 16]),
            delete(&carol, at(6), [6; 16]),
        ],
        lines: vec![made[&3].clone(), made[&4].clone(), made[&6].clone()],
        ..nothing(false)
    };
    let mut fresh = Device::new(16, false);
    fresh.asked(&ends);
    assert_eq!(
        fresh.answer(&ends, &answer, 0),
        (vec![KEPT, KEPT], vec![not_asked, KEPT, not_asked])
    );
    // ANOTHER ROOM'S: nothing is taken of an answer that names another room, nor of one handed in with another
    // room's ask.
    let elsewhere = named("other").clone();
    let theirs = RoomAnswer {
        room: elsewhere.clone(),
        ..answer.clone()
    };
    let other_ask = RoomAsk {
        room: elsewhere,
        ..ends.clone()
    };
    let none = (vec![not_asked; 2], vec![not_asked; 3]);
    let mut fresh = Device::new(16, false);
    fresh.asked(&ends);
    assert_eq!(
        [
            fresh.answer(&ends, &theirs, 0),
            fresh.answer(&other_ask, &answer, 0)
        ],
        [none.clone(), none]
    );
    // THE TIME IS HANDED IN WITH AN ANSWER TOO: a line whose end has come by then is ended before anything is
    // taken, so a delete of it changes nothing. And the head is written when an answer changes it (the pin).
    let mut device = Device::new(16, false);
    let short = lined(&alice, 20, NOW, 5, None, &[]);
    device.line(&short, &reads(&alice, 0), Live, NOW);
    let answer = RoomAnswer {
        notes: vec![
            delete(&carol, NOW + S, id(&short)),
            pin(&carol, NOW + S, Some(id(&short))),
        ],
        ..nothing(false)
    };
    let all = asks(&[], Some(ALL), 10);
    device.asked(&all);
    let took = device.room.take_answer(&all, &answer, 0, NOW + 5 * S, told(everyone));
    device.write(took.writes);
    assert_eq!(
        (took.notes, device.stored()),
        (
            vec![Outcome::Left(Why::LineEnded), KEPT],
            device.room.rows()
        )
    );
}

#[test]
fn two_notes_of_one_answer_that_change_one_row_have_it_written_once() {
    let (alice, carol) = (who(1), who(3));
    let lone = line(&alice, 50, THEN + 50 * S, &[]);
    let mut device = Device::new(8, false);
    device.line(&lone, &reads(&alice, 0), History, NOW);
    // An answer holds two deletes of the line: an administrator's, and a newer one of its author. Both are
    // taken, the second in the place of the first; and the store is told of the line's row, row 1, once.
    let answer = RoomAnswer {
        notes: vec![
            delete(&carol, THEN + 60 * S, id(&lone)),
            own_delete(&alice, THEN + 70 * S, &lone),
        ],
        ..nothing(false)
    };
    let first = asks(&[], Some(ALL), 10);
    device.asked(&first);
    let took = device.room.take_answer(&first, &answer, 0, NOW, told(everyone));
    let put: Vec<u32> = took.writes.put.iter().map(|row| row.n).collect();
    assert_eq!((took.notes, put), (vec![KEPT, KEPT], vec![1]));
}

#[test]
fn nothing_is_taken_of_a_writer_the_caller_knows_nothing_of_until_it_does() {
    let (alice, carol) = (who(1), who(3));
    let lone = line(&alice, 50, THEN + 50 * S, &[]);
    let mut device = Device::new(8, false);
    device.line(&lone, &reads(&alice, 0), History, NOW);
    let ask = device.ask(1).unwrap();
    // The one peer's answer holds a delete by carol, of whom the caller knows nothing yet: it is not taken, and
    // the answer is not counted. The request stays open for it.
    let answer = RoomAnswer {
        notes: vec![delete(&carol, THEN, [7; 16])],
        ..nothing(false)
    };
    let only_alice = |author: Account, version: u32, at_ms: u64, block: u32| {
        everyone(author, version, at_ms, block).filter(|_| author == alice.account)
    };
    assert_eq!(
        (
            device.answer_read(&ask, &answer, 0, only_alice),
            device.room.earlier(1, NOW, WAIT)
        ),
        (
            (vec![Outcome::Left(Why::UnknownWriter)], vec![]),
            Earlier::Arriving
        )
    );
    // The caller has read of carol. The same answer again: taken, and counted (as one that had no line
    // below: the one peer asked has answered).
    assert_eq!(
        (
            device.answer(&ask, &answer, 0),
            device.room.earlier(1, NOW, WAIT)
        ),
        ((vec![KEPT], vec![]), Earlier::None)
    );
    // And once it is counted, the same answer a third time is not taken.
    assert_eq!(device.answer(&ask, &answer, 0), (vec![Outcome::Left(Why::NotAsked)], vec![]));
}

/// ONE ANSWER AN ASK, ALSO WHILE IT WAITS. An answer that holds a record
/// of a writer the caller has not read waits, and its ask stays open
/// for its peer. Until that answer is handed in again and counted,
/// nothing of another answer of that peer to that ask is judged: the
/// caller is asked of no writer for it, and nothing is written.
#[test]
fn while_an_answer_waits_for_a_writer_no_other_answer_of_its_peer_to_that_ask_is_judged() {
    let (alice, bob, carol) = (who(1), who(2), who(3));
    let not_asked = Outcome::Left(Why::NotAsked);
    let unknown = Outcome::Left(Why::UnknownWriter);
    let lone = line(&alice, 50, THEN + 50 * S, &[]);
    // What the caller has read: of bob only where the check says so. And how often it was asked of a writer.
    let read = std::cell::Cell::new(0u32);
    let bob_is = bob.account;
    let knows = |bob_too: bool| {
        let read = &read;
        move |author: Account, version: u32, at_ms: u64, block: u32| {
            read.set(read.get() + 1);
            everyone(author, version, at_ms, block).filter(|_| bob_too || author != bob_is)
        }
    };
    let mut device = Device::new(8, false);
    device.line(&lone, &reads(&alice, 0), History, NOW);
    let ask = device.ask(2).unwrap();
    // THE FIRST ANSWER of peer 0 holds a line of bob, of whom the caller knows nothing yet: it waits, and the
    // ask waits for both peers still.
    let first = RoomAnswer {
        lines: vec![line(&bob, 40, THEN + 40 * S, &[])],
        ..nothing(false)
    };
    assert_eq!(device.answer_read(&ask, &first, 0, knows(false)), (vec![], vec![unknown]));
    assert_eq!((read.get(), device.room.goes_to(&ask)), (1, 0b11));
    // ANOTHER ANSWER of that peer to that ask, every record of which the device would take: nothing of it is
    // judged, whatever the caller has read by now. It is asked of no writer, and nothing is written.
    let second = RoomAnswer {
        notes: vec![delete(&carol, THEN + 45 * S, [7; 16])],
        lines: vec![line(&alice, 41, THEN + 41 * S, &[])],
        ..nothing(false)
    };
    let stored = device.stored();
    for bob_too in [false, true] {
        let took = device.answer_read(&ask, &second, 0, knows(bob_too));
        assert_eq!(took, (vec![not_asked], vec![not_asked]));
    }
    assert_eq!((read.get(), device.room.goes_to(&ask)), (1, 0b11));
    assert!(device.stored() == stored && device.shown(NOW) == [50]);
    // THE OTHER PEER IS HELD BY NONE OF THAT: the same answer is its one answer to the ask, and is taken.
    assert_eq!(device.answer_read(&ask, &second, 1, knows(false)), (vec![KEPT], vec![KEPT]));
    assert_eq!((read.get(), device.shown(NOW)), (3, vec![41, 50]));
    // THE FIRST ANSWER, HANDED IN AGAIN once the caller has read of bob: taken, and counted.
    assert_eq!(device.answer_read(&ask, &first, 0, knows(true)), (vec![], vec![KEPT]));
    assert_eq!((device.shown(NOW), device.room.goes_to(&ask)), (vec![40, 41, 50], 0));
    // (Once it is counted the ask is open for that peer no longer, as before.)
    let took = device.answer_read(&ask, &second, 0, knows(true));
    assert_eq!(took, (vec![not_asked], vec![not_asked]));

    // A PEER THAT CAME AGAIN ANSWERS ANEW, whether its leaving was seen before or not (a link made anew
    // before its end was noticed): what waited of it is forgotten. The request that stands takes it in, and
    // its answer to that, another than the one that waited, is taken.
    for left in [true, false] {
        let mut device = Device::new(8, false);
        device.line(&lone, &reads(&alice, 0), History, NOW);
        let ask = device.ask(1).unwrap();
        assert_eq!(device.answer_read(&ask, &first, 0, knows(false)), (vec![], vec![unknown]));
        if left {
            device.peer_left(0);
        }
        assert!(device.room.peer_came(0, NOW, 10).contains(&ask), "{left}");
        let took = device.answer_read(&ask, &second, 0, knows(false));
        assert_eq!((took, device.shown(NOW)), ((vec![KEPT], vec![KEPT]), vec![41, 50]), "{left}");
    }
}

#[test]
fn the_pinned_message_is_asked_for_by_its_id_until_an_answer_did_not_bring_it() {
    let (bob, carol) = (who(2), who(3));
    let made = chain(3, &[]);
    let mut device = Device::holding(8, false, &made, &[1, 2, 3]);
    // What lies below was asked of the one peer, which had nothing: there is nothing to ask.
    let below = device.ask(1).unwrap();
    device.answer(&below, &nothing(false), 0);
    assert_eq!(device.ask(1), None);
    // A pin note comes that names a line of bob this device does not hold: it is asked for by its id.
    let far = line(&bob, 77, THEN + 2 * S + S / 2, &[]);
    let pinning = pin(&carol, NOW, Some(id(&far)));
    device.note(&pinning, &reads(&carol, RIGHT_PIN), Live, NOW);
    let wanted = asks(&[id(&far)], None, 10);
    assert_eq!(device.ask(1), Some(wanted.clone()));
    // The ask is open, and is not said again. An answer to an ask that did not name it changes nothing of that.
    device.answer(&below, &nothing(false), 0);
    assert_eq!(device.ask(1), None);
    // An answer brings it, and the caller knows nothing of bob yet: it is not taken, and the ask stays open
    // for the answer to be handed in again.
    let brings = RoomAnswer {
        lines: vec![far.clone()],
        ..nothing(false)
    };
    let not_bob = |author: Account, version: u32, at_ms: u64, block: u32| {
        everyone(author, version, at_ms, block).filter(|_| author != bob.account)
    };
    assert_eq!(
        device.answer_read(&wanted, &brings, 0, not_bob),
        (vec![], vec![Outcome::Left(Why::UnknownWriter)])
    );
    // (While that answer waits, another answer of the peer to the ask is none: the ask still waits for it.)
    assert_eq!(device.answer(&wanted, &nothing(false), 0), (vec![], vec![]));
    assert_eq!(device.room.goes_to(&wanted), 1);
    // The caller reads that the chain has no keys of bob, and hands the answer in again: the line is refused
    // and the answer is counted. It did not bring the pinned message: that is asked for no more,
    let no_bob = |author: Account, version: u32, at_ms: u64, block: u32| match author == bob.account {
        true => Reads::NoKey,
        false => everyone(author, version, at_ms, block).told(at_ms),
    };
    assert_eq!(
        device.answer_read(&wanted, &brings, 0, no_bob),
        (vec![], vec![Outcome::Left(Why::NoKey)])
    );
    assert_eq!((device.room.goes_to(&wanted), device.ask(1)), (0, None));
    // until a peer comes: that peer is asked, by itself, for what lies below (the request that stands takes it
    // in) and for the id that was asked for in vain.
    let came = device.room.peer_came(0, NOW, 10);
    let again = wanted.clone();
    assert_eq!(came[2..], [below.clone(), again.clone()]);
    assert_eq!(device.ask(1), None);
    // IT COMES, by its id: a page reads the pinned line, and it is asked for no more. The peer brought
    // nothing from below the oldest line held, so that is asked no more either.
    assert_eq!(device.answer(&again, &brings, 0), (vec![], vec![KEPT]));
    assert_eq!(device.answer(&below, &nothing(false), 0), (vec![], vec![]));
    assert_eq!(
        (device.pinned(NOW), device.ask(1), device.room.earlier(1, NOW, WAIT)),
        (Some((id(&far), Some(77))), None, Earlier::None)
    );
}

#[test]
fn a_device_that_asks_until_nothing_is_left_to_ask_reads_what_its_peer_reads() {
    let people = [who(1), who(2), who(3)];
    let admin = reads(&people[2], RIGHT_DELETE | RIGHT_PIN);
    for seed in 1..=8u64 {
        let mut draw = Draw(seed);
        // THE PEER made the room. Its history, drawn: lines of alice and of bob, a second apart, each naming the
        // one or the two before it; lines taken back by their authors; deletes of messages nobody holds; pins.
        let mut peer = Device::new(512, true);
        let mut lines: Vec<(usize, RoomLine)> = vec![];
        for step in 1..=90u16 {
            let at_ms = THEN + step as u64 * S;
            match draw.below(8) {
                5 if !lines.is_empty() => {
                    let (who, line) = &lines[draw.below(lines.len())];
                    let note = own_delete(&people[*who], at_ms, line);
                    peer.note(&note, &reads(&people[*who], 0), History, NOW);
                }
                6 => {
                    let note = delete(&people[2], at_ms, [step as u8; 16]);
                    peer.note(&note, &admin, History, NOW);
                }
                7 if !lines.is_empty() => {
                    let named = id(&lines[draw.below(lines.len())].1);
                    let named = Some(named).filter(|_| draw.below(4) > 0);
                    peer.note(&pin(&people[2], at_ms, named), &admin, History, NOW);
                }
                _ => {
                    let who = draw.below(2);
                    let after: Vec<Id> = lines
                        .iter()
                        .rev()
                        .take(1 + draw.below(2))
                        .map(|(_, line)| id(line))
                        .collect();
                    let line = line(&people[who], step, at_ms, &after);
                    peer.line(&line, &reads(&people[who], 0), History, NOW);
                    lines.push((who, line));
                }
            }
        }
        // THE ASKER holds nothing, and asks for a few lines at a time until there is nothing to ask.
        let most = 3 + (seed % 5) as u32;
        let mut asker = Device::new(512, false);
        let mut rounds = 0;
        while let Some(ask) = asker.room.ask(1, NOW, most) {
            let answer = peer.room.answer(&ask, 0, NOW, WAIT).unwrap();
            asker.answer(&ask, &answer, 0);
            rounds += 1;
            assert!(rounds < 400, "seed {seed}: {ask:?}");
        }
        // It reads the lines and the pin its peer reads; of what lies before them, that nothing was given.
        assert_eq!(
            (
                asker.shown(NOW),
                asker.pinned(NOW),
                asker.room.earlier(1, NOW, WAIT)
            ),
            (peer.shown(NOW), peer.pinned(NOW), Earlier::None),
            "seed {seed}"
        );
    }
}

#[test]
fn an_answer_never_holds_a_line_its_holder_would_not_show_and_goes_whole_in_one_frame() {
    let (alice, carol) = (who(1), who(3));
    let by = reads(&alice, 0);
    for seed in 1..=6u64 {
        let mut draw = Draw(seed);
        let mut device = Device::new(64, seed % 2 == 0);
        // Forty lines, a second apart, the last a second before NOW, each taken at its time: texts of up to the
        // most bytes; one in four ends two seconds after it was written, the last among them; some are taken
        // back; one is pinned.
        let mut ids: Vec<Id> = vec![[9; 16]];
        let mut keys = vec![];
        for n in 1..=40u16 {
            let at_ms = NOW - (41 - n as u64) * S;
            let text = "x".repeat([1, 40, 700, MAX_ROOM_TEXT][draw.below(4)]);
            let expire = if n == 40 {
                2
            } else {
                [0, 0, 0, 2][draw.below(4)]
            };
            let line = texted(&alice, n, at_ms, expire, &text);
            device.line(&line, &by, History, at_ms);
            ids.push(id(&line));
            keys.push(key(&line));
            if draw.below(6) == 0 {
                device.note(&own_delete(&alice, at_ms, &line), &by, History, at_ms);
            }
        }
        let pinned = ids[1 + draw.below(40)];
        let pinning = pin(&carol, NOW - 2 * S, Some(pinned));
        device.note(&pinning, &reads(&carol, RIGHT_PIN), History, NOW - S);
        // It is asked ten seconds after NOW: what ended meanwhile is in the value still, and is not read.
        let now = NOW + 10 * S;
        let shown: Vec<Id> = device.room.lines(now).iter().map(|line| line.id).collect();
        for round in 0..60u64 {
            // An ask as a peer may send it: ids of every kind; a range between any two places, the wrong way
            // round too; any number of lines.
            let wanted: Vec<Id> = (0..draw.below(9))
                .map(|_| ids[draw.below(ids.len())])
                .collect();
            let mut place = || [keys[draw.below(keys.len())], ALL.1][draw.below(8) / 7];
            let range = match (round % 4, place(), place()) {
                (0, _, _) => None,
                (1, _, before) => Some((None, before)),
                (_, after, before) => Some((Some(after), before)),
            };
            let ask = asks(&wanted, range, (round * 7 % 80) as u32);
            let answer = device.room.answer(&ask, 0, now, WAIT).unwrap();
            assert!(
                answer.lines.iter().all(|line| shown.contains(&id(line))),
                "seed {seed}: {ask:?}"
            );
            let frame = ChatWire::RoomAnswer(answer.clone()).pack_call(round);
            assert!(
                frame.is_ok_and(|frame| schema::open(Carrier::Room, &frame)
                    == Ok((ChatWire::RoomAnswer(answer), Some(round)))),
                "seed {seed}: {ask:?}"
            );
        }
    }
}

#[test]
fn at_most_64_ids_are_asked_for_at_once_those_the_newest_lines_name() {
    let alice = who(1);
    // Forty lines, each naming two messages that nobody holds (as many as a line names): eighty ids are missed.
    assert_eq!(MAX_ROOM_PARENTS, 2);
    let named = |n: u16| [1, 2].map(|k| [n as u8 * 4 + k; 16]);
    let mut device = Device::new(64, false);
    for n in 1..=40 {
        let line = line(&alice, n, THEN + n as u64 * S, &named(n));
        device.line(&line, &reads(&alice, 0), History, NOW);
    }
    let newest: Vec<Id> = (1..=40).rev().flat_map(named).take(64).collect();
    let ask = device.ask(1).unwrap();
    assert_eq!(
        (ask.wanted.clone(), unpack::<RoomAsk>(&pack(&ask).unwrap())),
        (newest, Ok(ask))
    );
}

#[test]
fn what_a_value_asks_for_by_id_is_what_the_judge_says_is_missing() {
    let made = chain(40, &[(9, 3), (17, 2), (30, 11), (31, 11)]);
    let admin = reads(&who(3), RIGHT_DELETE);
    for seed in 1..=20u64 {
        let mut draw = Draw(seed);
        // Two of every three lines are held, and one line that is not held is known as taken back.
        let held: Vec<u16> = (1..=40).filter(|_| draw.below(3) > 0).collect();
        let mut device = Device::holding(64, false, &made, &held);
        let mut known: Vec<(Id, Vec<Id>)> = held
            .iter()
            .map(|n| (id(&made[n]), made[n].line.parents.to_vec()))
            .collect();
        let gone = 1 + draw.below(40) as u16;
        if !held.contains(&gone) {
            let note = delete(&who(3), NOW, id(&made[&gone]));
            device.note(&note, &admin, History, NOW);
            known.push((id(&made[&gone]), vec![]));
        }
        let mut wanted = device.ask(1).map(|ask| ask.wanted).unwrap_or_default();
        wanted.sort();
        assert_eq!(
            wanted,
            missing(known.iter().map(|(id, after)| (id, after.as_slice()))),
            "seed {seed}"
        );
    }
}

// ------------------------------------------------------------ the floor

impl Device {
    /// The numbers of the lines before which a page is told that something is missing.
    fn gaps(&self, now: u64) -> Vec<u16> {
        let lines = self.room.lines(now);
        let gaps = lines.iter().filter(|line| line.gap);
        gaps.map(|line| line.text.parse().unwrap()).collect()
    }
}

#[test]
fn what_lies_below_the_floor_is_asked_in_order_and_a_line_that_came_before_its_turn_stands_apart() {
    let (alice, carol) = (who(1), who(3));
    let admin = reads(&carol, RIGHT_DELETE | RIGHT_PIN);
    let seen = Outcome::Dropped(Dropped::Seen);
    // THE PEER made the room and holds nine lines, each naming the one before it, and line 8 naming line 3 too.
    // Line 7 was taken back, and line 1 is pinned (by a note dated between lines 1 and 2).
    let made = chain(9, &[(8, 3)]);
    let (i, k) = (|n: u16| id(&made[&n]), |n: u16| key(&made[&n]));
    let mut peer = Device::holding(16, true, &made, &[1, 2, 3, 4, 5, 6, 7, 8, 9]);
    let gone = own_delete(&alice, THEN + 20 * S, &made[&7]);
    peer.note(&gone, &reads(&alice, 0), History, NOW);
    peer.note(
        &pin(&carol, THEN + S + S / 2, Some(i(1))),
        &admin,
        History,
        NOW,
    );
    // THE ASKER holds nothing, and asks for three lines at a time: what it asks, and what became of the lines
    // of the answer.
    let mut asker = Device::new(16, false);
    let round = |asker: &mut Device| {
        let ask = asker.room.ask(1, NOW, 3)?;
        let answer = peer.room.answer(&ask, 0, NOW, WAIT).unwrap();
        let took = asker.answer(&ask, &answer, 0);
        Some((ask, took.1))
    };
    // A FIRST ASK. The pinned line comes before its turn, then the two newest lines: the floor is at line 8,
    // and line 1 stands apart.
    assert_eq!(
        (round(&mut asker), asker.shown(NOW)),
        (
            Some((asks(&[], Some(ALL), 3), vec![KEPT; 3])),
            vec![1, 8, 9]
        )
    );
    // BELOW THE FLOOR is what it asks next, not below line 1; and line 3 by its id, which line 8 names. The
    // floor is written: the value made again from its rows asks the same.
    let second = asks(&[i(3)], Some((None, k(8))), 3);
    let mut again = HeldRoom::from_rows(lobby(), asker.stored()).unwrap();
    assert_eq!(again.ask(1, NOW, 3), Some(second.clone()));
    // Line 3 comes for its id, before its turn, and lines 6 and 5 in theirs: the floor is at line 5. A page is
    // told that something is missing before line 3, which names a message nobody here knows, and before line 5:
    // lines stand apart below it.
    assert_eq!(
        (round(&mut asker), asker.shown(NOW), asker.gaps(NOW)),
        (
            Some((second, vec![KEPT; 3])),
            vec![1, 3, 5, 6, 8, 9],
            vec![3, 5]
        )
    );
    // Line 4 for its id; then line 3, which is held, and line 2, in their turn: the floor comes down past the
    // one to the other. Line 1 stands apart still.
    assert_eq!(
        (round(&mut asker), asker.gaps(NOW)),
        (
            Some((asks(&[i(4)], Some((None, k(5))), 3), vec![KEPT, seen, KEPT])),
            vec![2]
        )
    );
    // Line 1 comes in its turn now, with the pin note, which is dated inside what was asked: the floor is
    // there, nothing stands apart, and what lies below it is to be asked.
    assert_eq!(
        (
            round(&mut asker),
            asker.gaps(NOW),
            asker.room.earlier(1, NOW, WAIT)
        ),
        (
            Some((asks(&[], Some((None, k(2))), 3), vec![seen])),
            vec![],
            Earlier::More
        )
    );
    // Nothing lies below it: nothing more is given, and the asker reads what its peer reads.
    assert_eq!(
        (
            round(&mut asker),
            round(&mut asker),
            asker.shown(NOW),
            asker.room.earlier(1, NOW, WAIT)
        ),
        (
            Some((asks(&[], Some((None, k(1))), 3), vec![])),
            None,
            peer.shown(NOW),
            Earlier::None
        )
    );
}

#[test]
fn the_floor_comes_down_only_to_a_line_that_is_held_and_came_in_its_turn() {
    let (alice, bob, carol) = (who(1), who(2), who(3));
    let by = reads(&alice, 0);
    let l = |who: &Who, n: u16| line(who, n, THEN + n as u64 * S, &[]);
    let place = |n: u16| key(&l(&alice, n));
    let below = |n: u16| Some(asks(&[], Some((None, place(n))), 10));
    let lines = |lines: &[&RoomLine]| RoomAnswer {
        lines: lines.iter().map(|line| (*line).clone()).collect(),
        ..nothing(false)
    };
    // A device that holds line 50: its floor is there. And where its floor is after a call: what a peer that
    // comes is asked for what lies below (the request it is taken into, or the one that is due).
    // (It has asked its one peer for what lies below.)
    let holding = || {
        let mut device = Device::new(8, false);
        device.line(&l(&alice, 50), &by, History, NOW);
        assert_eq!(device.ask(1), below(50));
        device
    };
    let floor = |device: &mut Device| {
        let came = device.room.peer_came(0, NOW, 10);
        let below = |ask: &RoomAsk| ask.range.is_some_and(|range| range.after.is_none());
        device.ask(1).or(came.into_iter().find(below))
    };
    let (forty, thirty) = (l(&alice, 40), l(&alice, 30));
    let ask = below(50).unwrap();
    // IN THEIR TURN, AND HELD: lines 40 and 30 answer the ask for what lies below the floor.
    let mut plain = holding();
    plain.answer(&ask, &lines(&[&forty, &thirty]), 0);
    // A WRITER THE CALLER KNOWS NOTHING OF: line 40 is bob's. The floor stays, until the answer is taken whole.
    let mut unknown = holding();
    let theirs = lines(&[&l(&bob, 40), &thirty]);
    let not_bob = |author: Account, version: u32, at_ms: u64, block: u32| {
        everyone(author, version, at_ms, block).filter(|_| author != bob.account)
    };
    unknown.answer_read(&ask, &theirs, 0, not_bob);
    let stays = floor(&mut unknown);
    unknown.answer(&ask, &theirs, 0);
    // NOT HELD: line 30 was taken back before it came. The floor comes down to line 40; and a line handed in by
    // itself that is not kept does not move it either.
    let mark = delete(&carol, NOW, id(&thirty));
    let marked = || {
        let mut device = holding();
        device.note(&mark, &reads(&carol, RIGHT_DELETE), History, NOW);
        device
    };
    let (mut refused, mut alone) = (marked(), marked());
    refused.answer(&ask, &lines(&[&forty, &thirty]), 0);
    alone.line(&thirty, &by, History, NOW);
    // NOT FROM THE FLOOR DOWN: an ask for a range above a place, and one for what lies below a place under the
    // floor. Line 30 is taken, and stands apart.
    let (mut inside, mut under) = (holding(), holding());
    let ranges = [Some(place(20)), None].map(|after| asks(&[], Some((after, place(45))), 10));
    inside.asked(&ranges[0]);
    under.asked(&ranges[1]);
    let took = [
        inside.answer(&ranges[0], &lines(&[&thirty]), 0),
        under.answer(&ranges[1], &lines(&[&thirty]), 0),
    ];
    assert_eq!(
        (
            [
                floor(&mut plain),
                stays,
                floor(&mut unknown),
                floor(&mut refused),
                floor(&mut alone),
                floor(&mut inside),
                floor(&mut under)
            ],
            took
        ),
        (
            [
                below(30),
                below(50),
                below(30),
                below(40),
                below(50),
                below(50),
                below(50)
            ],
            [(vec![], vec![KEPT]), (vec![], vec![KEPT])]
        )
    );
}

#[test]
fn a_line_outside_what_was_asked_brings_no_floor_down_and_the_page_still_says_what_is_missing() {
    let alice = who(1);
    let by = reads(&alice, 0);
    let l = |n: u16, after: &[Id]| line(&alice, n, THEN + n as u64 * S, after);
    let (thirty, fifty, unheld) = (l(30, &[]), l(50, &[]), l(55, &[]));
    let sixty = l(60, &[id(&unheld)]);
    // The device holds line 50, where its floor is, and line 60, which names a line it does not hold: a gap.
    // Line 30 came for its id and stands apart below the floor: nothing between it and line 50 was asked for.
    let mut device = Device::new(8, false);
    device.line(&fifty, &by, History, NOW);
    device.line(&sixty, &by, History, NOW);
    let apart = RoomAnswer {
        lines: vec![thirty.clone()],
        ..nothing(false)
    };
    let by_id = asks(&[id(&thirty)], None, 10);
    device.asked(&by_id);
    assert_eq!(device.answer(&by_id, &apart, 0), (vec![], vec![KEPT]));
    // THE GAP'S ASK, and a peer that answers it with line 30, which stands outside what was asked. The line is
    // not taken again, and the floor stays at line 50: a page is still told that something is missing before it.
    let gap = asks(&[id(&unheld)], Some((Some(key(&fifty)), key(&sixty))), 10);
    assert_eq!(
        (
            device.ask(1),
            device.answer(&gap, &apart, 0),
            device.head().floor,
            device.gaps(NOW)
        ),
        (
            Some(gap.clone()),
            (vec![], vec![Outcome::Left(Why::NotAsked)]),
            Some(key(&fifty)),
            vec![50, 60]
        )
    );
}

// --------------------------------- the ceiling, and the notes made since

/// Above every place: where a round's first ask ends.
const LAST: RoomKey = ALL.1;

/// The ask for the notes alone that stand from the time `after_ms` on, under the place `before`.
fn notes_ask(after_ms: u64, before: RoomKey) -> RoomAsk {
    let after = RoomKey {
        at_ms: after_ms,
        tick: 0,
        id: [0; 16],
    };
    asks(&[], Some((Some(after), before)), 0)
}

/// A note's place among the notes: its time, and then its id.
fn place(note: &RoomNote) -> RoomKey {
    RoomKey {
        at_ms: note.note.at_ms,
        tick: note.note.tick,
        id: note_id(note),
    }
}

/// A delete, by its own author, of a line that nobody ever wrote (`n` tells two of one time apart): any member
/// can sign as many as it likes, and each is believed. `signed`: by its author; else by nobody.
fn made_up(who: &Who, at_ms: u64, n: u8, signed: bool) -> RoomNote {
    let mut bytes = [n; 32];
    bytes[..8].copy_from_slice(&at_ms.to_le_bytes());
    let what = RoomNoteWhat::Delete(RoomDelete {
        id: room_line_id_of(who.account, &bytes),
        signed: Some(bytes),
    });
    if signed {
        return note(who, at_ms, what);
    }
    RoomNote {
        note: RoomNoteSigned {
            room: lobby().clone(),
            author: who.account,
            author_version: who.version,
            at_ms,
            tick: 0,
            what,
        },
        sig: [0; 64],
    }
}

/// A device that was away, and the peer that was there. Both hold five lines of alice. Then carol took line 2
/// back and pinned line 4, and of the two only the peer was there to take her notes. Carol is nobody's peer.
struct Away {
    device: Device,
    peer: Device,
    made: BTreeMap<u16, RoomLine>,
    gone: RoomNote,
    pinning: RoomNote,
}

fn away() -> Away {
    let carol = who(3);
    let admin = reads(&carol, RIGHT_DELETE | RIGHT_PIN);
    let made = chain(5, &[]);
    let device = Device::holding(16, false, &made, &[1, 2, 3, 4, 5]);
    let mut peer = Device::holding(16, false, &made, &[1, 2, 3, 4, 5]);
    let gone = delete(&carol, NOW - 20 * S, id(&made[&2]));
    let pinning = pin(&carol, NOW - 10 * S, Some(id(&made[&4])));
    for note in [&gone, &pinning] {
        peer.note(note, &admin, Live, note.note.at_ms);
    }
    Away {
        device,
        peer,
        made,
        gone,
        pinning,
    }
}

/// The answer that holds these notes and nothing else.
fn noting(notes: &[&RoomNote]) -> RoomAnswer {
    RoomAnswer {
        notes: notes.iter().map(|note| (*note).clone()).collect(),
        ..nothing(false)
    }
}

impl Device {
    /// Peer `from` left: the device writes what that says to write.
    fn peer_left(&mut self, from: u32) {
        let writes = self.room.peer_left(from, NOW);
        self.write(writes);
    }

    /// Takes the answer of peer `from` to an ask for notes: what became of its notes, and what is asked of that
    /// peer next.
    fn noted(
        &mut self,
        ask: &RoomAsk,
        answer: &RoomAnswer,
        from: u32,
    ) -> (Vec<Outcome>, Option<RoomAsk>) {
        let took = self.room.take_answer(ask, answer, from, NOW, told(everyone));
        self.write(took.writes);
        (took.notes, took.more)
    }

    /// Asks `peer`, whose number is `from`, this, and then whatever each of its answers says to ask it next:
    /// the asks, in their order. (No more than 200: asking without an end shows as that number.)
    fn notes_of(&mut self, peer: &Device, ask: RoomAsk, from: u32) -> Vec<RoomAsk> {
        let mut asked = vec![];
        let mut next = Some(ask);
        while let Some(ask) = next.take().filter(|_| asked.len() < 200) {
            let answer = peer.room.answer(&ask, 0, NOW, WAIT).unwrap();
            next = self.noted(&ask, &answer, from).1;
            asked.push(ask);
        }
        asked
    }
}

#[test]
fn a_round_asks_once_for_the_notes_alone_and_none_begins_with_nobody_to_ask() {
    let mut device = away().device;
    // With nobody to ask, nothing is asked and no round begins. Then, once: the notes alone (it asks for no
    // line), from the beginning, since this device has no ceiling yet. The round that was begun asks no more.
    assert_eq!(
        [
            device.room.ask_notes(0),
            device.room.ask_notes(2),
            device.room.ask_notes(2)
        ],
        [None, Some(notes_ask(0, LAST)), None]
    );
}

#[test]
fn a_peer_that_kept_the_notes_made_since_gives_them_the_newest_first_and_no_line() {
    let Away {
        peer,
        gone,
        pinning,
        ..
    } = away();
    // Five lines of the peer stand where the ask reaches: it asks for none, and none is given. The two notes are
    // all the peer has there, and it says so.
    assert_eq!(
        peer.room.answer(&notes_ask(0, LAST), 0, NOW, WAIT),
        Some(noting(&[&pinning, &gone]))
    );
}

#[test]
fn a_delete_and_a_pin_made_while_a_device_was_away_are_taken_from_a_peer_that_is_not_the_author() {
    let Away {
        mut device,
        made,
        gone,
        pinning,
        ..
    } = away();
    let ask = device.room.ask_notes(1).unwrap();
    // The answer is the peer's. The notes are carol's, and are judged as hers, by her key and her rights as the
    // caller read them from the chain: line 2 is read no more, and line 4 is the pinned one. Fewer notes than
    // an answer holds: nothing more is asked of this peer.
    assert_eq!(
        (
            device.noted(&ask, &noting(&[&pinning, &gone]), 0),
            device.shown(NOW),
            device.pinned(NOW)
        ),
        (
            (vec![KEPT, KEPT], None),
            vec![1, 3, 4, 5],
            Some((id(&made[&4]), Some(4)))
        )
    );
}

#[test]
fn the_ceiling_is_written_when_the_round_is_over_by_the_newest_note_its_peer_gave_less_the_judges_window() {
    let Away {
        mut device,
        gone,
        pinning,
        ..
    } = away();
    let ask = device.room.ask_notes(1).unwrap();
    device.noted(&ask, &noting(&[&pinning, &gone]), 0);
    // The pin note is the newer of the two. The one peer that was asked is done: the round is over, and the
    // ceiling is written in the head. A peer that comes is asked FROM
    // WHERE THE DEVICE CAME BACK, which is the beginning here, and not from that ceiling.
    let ceiling = pinning.note.at_ms - ROOM_LIVE_WINDOW_MS;
    let came = device.room.peer_came(0, NOW, 0);
    assert_eq!(
        (device.head().ceiling, came),
        (Some(ceiling), vec![notes_ask(0, LAST)])
    );
}

#[test]
fn the_value_made_again_from_its_rows_has_the_ceiling_and_begins_a_round_from_it() {
    let Away {
        mut device,
        gone,
        pinning,
        ..
    } = away();
    let ask = device.room.ask_notes(1).unwrap();
    device.noted(&ask, &noting(&[&pinning, &gone]), 0);
    let written = device
        .head()
        .ceiling
        .map(|ceiling| notes_ask(ceiling, LAST));
    // THE CEILING IS WRITTEN, the round is not: the value made again from the rows is the value, has asked
    // nothing, and asks from the ceiling. The value that began its round asks no more.
    let mut again = HeldRoom::from_rows(lobby(), device.stored()).unwrap();
    assert_eq!(
        (
            written.is_some(),
            again.rows() == device.room.rows(),
            again.ask_notes(1),
            device.room.ask_notes(1)
        ),
        (true, true, written, None)
    );
}

#[test]
fn the_ceiling_does_not_rise_on_a_word_that_nothing_is_new_nor_for_a_note_that_is_not_believed() {
    let Away {
        mut device, gone, ..
    } = away();
    let ask = device.room.ask_notes(2).unwrap();
    // Peer 0 came back when this device did and has nothing to give: it is done, and gave nothing. Peer 1 gives
    // the delete under a signature that is not carol's: it is done too, and what it gave is not believed.
    let forged = RoomNote {
        sig: [7; 64],
        ..gone
    };
    let took = [
        device.noted(&ask, &nothing(false), 0),
        device.noted(&ask, &noting(&[&forged]), 1),
    ];
    let unsigned = Outcome::Dropped(Dropped::Unsigned(ClearError::BadSignature));
    // The ceiling is where it was: the peer that has the notes, when it comes, is asked from the beginning.
    let came = device.room.peer_came(0, NOW, 0);
    assert_eq!(
        (took, device.head().ceiling, came),
        (
            [(vec![], None), (vec![unsigned], None)],
            None,
            vec![notes_ask(0, LAST)]
        )
    );
}

#[test]
fn more_notes_than_an_answer_holds_are_asked_on_of_the_peer_that_gave_them_until_all_have_come() {
    let carol = who(3);
    let admin = reads(&carol, RIGHT_DELETE);
    // The device and its peer hold 200 lines. While the device is away an administrator takes back every one.
    let made = chain(200, &[]);
    let all: Vec<u16> = (1..=200).collect();
    let mut device = Device::holding(256, false, &made, &all);
    let mut peer = Device::holding(256, false, &made, &all);
    for n in 1..=200 {
        let gone = delete(&carol, NOW - 300 * S + n as u64 * S, id(&made[&n]));
        peer.note(&gone, &admin, History, NOW);
    }
    // Answers of 65, 65, 65 and 5 notes: after each full one the same peer is asked on, and after the last no
    // more. The device reads none of the 200 lines. The ceiling rises when the peer is done, by the newest note
    // of all it gave, which came in the first of its four answers.
    let first = device.room.ask_notes(1).unwrap();
    let asked = device.notes_of(&peer, first, 0);
    let newest = NOW - 100 * S;
    assert_eq!(
        (asked.len(), device.shown(NOW), device.head().ceiling),
        (4, vec![], Some(newest - ROOM_LIVE_WINDOW_MS))
    );
}

/// What an administrator took back stays out for a device that comes
/// later, whatever became of the administrator's membership since, and
/// after it set new chat keys; and when the administrator is banned,
/// its notes are void there.
#[test]
fn what_an_administrator_took_back_stays_out_for_a_newcomer_unless_the_administrator_is_banned_now() {
    let carol = who(3);
    let admin = reads(&carol, RIGHT_DELETE);
    // Two peers hold five lines of alice. An administrator took back the second and the fourth: one peer took
    // the two deletes, the other never heard of them and gives all five lines.
    let made = chain(5, &[]);
    let all = [1, 2, 3, 4, 5];
    let mut peer = Device::holding(16, false, &made, &all);
    let keeper = Device::holding(16, false, &made, &all);
    for n in [2u16, 4] {
        let gone = delete(&carol, THEN + n as u64 * S + 1, id(&made[&n]));
        assert_eq!(peer.note(&gone, &admin, History, NOW).0, Outcome::Kept);
    }
    // A NEWCOMER asks the first peer for the notes and then the other for the lines. Of the administrator it
    // is told its seat at each note's date, and of its membership and its keys what the chain says NOW.
    let came = |now: fn(Writer) -> Writer| {
        let mut device = Device::new(16, false);
        let read = move |author: Account, version: u32, at_ms: u64, block: u32| {
            let by = everyone(author, version, at_ms, block)?;
            let its = author == who(3).account;
            Some(if its { now(by) } else { by })
        };
        let ask = device.room.ask_notes(1).unwrap();
        let answer = peer.room.answer(&ask, 0, NOW, WAIT).unwrap();
        let notes = device.answer_read(&ask, &answer, 0, read).0;
        let ask = asks(&[], Some(ALL), 10);
        device.asked(&ask);
        let answer = keeper.room.answer(&ask, 0, NOW, WAIT).unwrap();
        device.answer_read(&ask, &answer, 0, read);
        (notes, device.shown(NOW))
    };
    let stands = (vec![Outcome::Kept; 2], vec![1, 3, 5]);
    // IT LEFT the room.
    let left = |by: Writer| Writer {
        standing: Standing {
            member: false,
            ..by.standing
        },
        ..by
    };
    assert_eq!(came(left), stands);
    // It left, and joined again after it wrote them, in a room with a wait.
    let back = |by: Writer| Writer {
        standing: Standing {
            joined_ms: NOW,
            ..by.standing
        },
        wait_ms: 60_000,
        ..by
    };
    assert_eq!(came(back), stands);
    // IT SET NEW CHAT KEYS after it wrote them: the chain keeps the version they name, and says when it was
    // replaced.
    let new_keys = |by: Writer| Writer {
        replaced_ms: Some(THEN + 10 * S),
        ..by
    };
    assert_eq!(came(new_keys), stands);
    // (Replaced between the two: the delete dated after the replacement was not written by the keys' owner as
    // far as anybody can tell, and the fourth line is a line there. The newest note is the answer's first.)
    let between = |by: Writer| Writer {
        replaced_ms: Some(THEN + 3 * S),
        ..by
    };
    let one = vec![Outcome::Dropped(Dropped::KeyReplaced), Outcome::Kept];
    assert_eq!(came(between), (one, vec![1, 3, 4, 5]));
    // IT IS BANNED NOW: its notes are void for the newcomer, and the lines it took back are lines again there.
    let banned = |by: Writer| Writer {
        standing: Standing {
            member: false,
            removed: true,
            ..by.standing
        },
        ..by
    };
    let void = vec![Outcome::Dropped(Dropped::Removed); 2];
    assert_eq!(came(banned), (void, vec![1, 2, 3, 4, 5]));
}

/// A LINE IN AN ANSWER IS TAKEN BY WHEN THE KEYS IT NAMES WERE SET AND
/// WHEN THEY WERE REPLACED, as the caller read both: a device that comes
/// later takes of one version what is dated from its setting (less the
/// window of the clocks) to its replacement, and nothing else.
#[test]
fn a_line_in_an_answer_is_taken_only_from_the_setting_of_its_keys_to_their_replacement() {
    let at = |n: u64| THEN + n * S;
    let made: Vec<RoomLine> = (1..=4).map(|n| line(&who(1), n as u16, at(n), &[])).collect();
    // What becomes of the four lines on a device that comes later, where the chain says this of the keys
    // they name; and what a page of it reads then.
    let came = |set_ms: u64, replaced_ms: Option<u64>| {
        let mut device = Device::new(8, false);
        let ask = device.ask(1).unwrap();
        let answer = RoomAnswer {
            lines: made.clone(),
            ..nothing(false)
        };
        let read = move |_: Account, _: u32, _: u64, _: u32| {
            Some(Writer {
                set_ms,
                replaced_ms,
                ..reads(&who(1), 0)
            })
        };
        (device.answer_read(&ask, &answer, 0, read).1, device.shown(NOW))
    };
    let replaced = Outcome::Dropped(Dropped::KeyReplaced);
    let before = Outcome::Dropped(Dropped::BeforeKey);
    // IN FORCE SINCE LONG: all four.
    assert_eq!(came(0, None), (vec![KEPT; 4], vec![1, 2, 3, 4]));
    // REPLACED AT THE THIRD LINE'S DATE: the lines dated before it stand, and the two from it on are no
    // lines of the account as far as anybody can tell.
    assert_eq!(came(0, Some(at(3))), (vec![KEPT, KEPT, replaced, replaced], vec![1, 2]));
    // SET THE WINDOW AFTER THE SECOND LINE'S DATE: the second is as early as a line under those keys can be
    // dated, and the first is dated before the keys were.
    let set = at(2) + ROOM_LIVE_WINDOW_MS;
    assert_eq!(came(set, None), (vec![before, KEPT, KEPT, KEPT], vec![2, 3, 4]));
    assert_eq!(came(set + 1, None), (vec![before, before, KEPT, KEPT], vec![3, 4]));
    // A VERSION BETWEEN TWO OTHERS has both ends.
    assert_eq!(came(set, Some(at(4))), (vec![before, KEPT, KEPT, replaced], vec![2, 3]));
}

#[test]
fn an_answer_that_is_cut_passes_by_no_delete_of_a_line_that_its_giver_never_held() {
    let carol = who(3);
    let admin = reads(&carol, RIGHT_DELETE);
    // The device holds 75 lines; its peer held 70 of them. All 75 were taken back while the device was away: the
    // peer has 70 delete notes with its slots and, of the lines it never held, the 5 newest as marks.
    let made = chain(75, &[]);
    let (all, most): (Vec<u16>, Vec<u16>) = ((1..=75).collect(), (1..=70).collect());
    let mut device = Device::holding(128, false, &made, &all);
    let mut peer = Device::holding(128, false, &made, &most);
    for n in 1..=75 {
        let gone = delete(&carol, NOW - 300 * S + n as u64 * S, id(&made[&n]));
        peer.note(&gone, &admin, History, NOW);
    }
    // The peer's first answer is cut: 65 notes of 75. Were they in it by their kind, the cut would fall among
    // the deletes of held lines, the next ask would begin under it, and the 5 marks, dated above it, would never
    // come. By their places the marks are its first five, and the device reads none of the 75 lines.
    let first = device.room.ask_notes(1).unwrap();
    let asked = device.notes_of(&peer, first, 0);
    assert_eq!(
        (peer.count("mark"), asked.len(), device.shown(NOW)),
        (5, 2, vec![])
    );
}

#[test]
fn a_peer_that_gives_a_full_answer_every_time_is_asked_93_times_in_a_round_and_then_left() {
    let mallory = who(2);
    let mut device = Device::new(8, false);
    // MADE-UP WORK. The peer answers every ask with 65 deletes of lines nobody wrote, a millisecond apart, the
    // newest just under where the ask ends. Its first two answers are signed (any member can sign such notes:
    // they are believed, and fill the marks to their bound and no further); the others are signed by nobody.
    let mut next = device.room.ask_notes(1);
    let mut answers = 0;
    while let Some(ask) = next.take().filter(|_| answers < 200) {
        let before = ask.range.unwrap().before.at_ms.min(NOW);
        let notes = (1..=MAX_ANSWER_NOTES as u64)
            .map(|n| made_up(&mallory, before - n, 0, answers < 2))
            .collect();
        let answer = RoomAnswer {
            notes,
            whole: false,
            ..nothing(false)
        };
        // The first three answers are handed in twice: an answer counts once, and the second time nothing of
        // it is taken, since the ask it answers is open no more.
        next = device.noted(&ask, &answer, 0).1;
        if answers < 3 {
            let none = vec![Outcome::Left(Why::NotAsked); MAX_ANSWER_NOTES];
            assert_eq!(device.noted(&ask, &answer, 0), (none, None));
        }
        answers += 1;
    }
    // THE BOUND: 93 answers, and after them the peer is left. (That 93 give every note a device can hold, and
    // one fewer do not, is the next check.)
    assert_eq!(
        (answers, ROOM_NOTE_PAGES, device.count("mark")),
        (93, 93, 8)
    );
}

/// THE BOUND OF A ROUND IS WHAT A DEVICE CAN HOLD. A peer that keeps as
/// much as any device keeps holds the most notes there can be: the
/// delete note of each of its 2,000 slots, 2,000 marks of each of the
/// two sets, and the pin note: 6,001. A device that comes is given them
/// ALL IN ONE ROUND, in 93 answers, the last of them not full: the peer
/// is done, and THE CEILING RISES. (Once a round asked one peer 62
/// times, which is one set of marks: of this peer 1,971 notes were not
/// asked for, the round counted for nothing, the ceiling stayed, and
/// every later round asked the same 62 pages.)
#[test]
fn a_peer_that_holds_the_most_notes_a_device_can_hold_gives_them_all_in_one_round() {
    let (alice, mallory, carol) = (who(1), who(2), who(3));
    let admin = reads(&carol, RIGHT_DELETE | RIGHT_PIN);
    assert_eq!((room_notes(ROOM_KEEP), ROOM_ROWS), (6001, 6002));
    let mut peer = Device::new(ROOM_KEEP, false);
    let slots = ROOM_KEEP as u64;
    // (A member's lines and its own deletes are a second apart, as its rate asks of what comes as history. A
    // note by a right is held to no rate: those are a millisecond apart.)
    let first = NOW - 3500 * S;
    for n in 1..=slots {
        // A SLOT A DELETE NOTE: a line of alice, taken back by the administrator.
        let line = line(&alice, n as u16, first + n * S, &[]);
        assert_eq!(peer.line(&line, &reads(&alice, 0), History, NOW), (KEPT, false));
        let gone = delete(&carol, NOW - 1400 * S + n, id(&line));
        assert_eq!(peer.note(&gone, &admin, History, NOW), (KEPT, false));
        // A MARK OF EACH SET: a member's own delete, and one by the right, of lines the peer never held.
        let own = made_up(&mallory, first + n * S, 0, true);
        assert_eq!(peer.note(&own, &reads(&mallory, 0), History, NOW), (KEPT, false));
        let mut never = [0xee; 16];
        never[..8].copy_from_slice(&n.to_le_bytes());
        let by_right = delete(&carol, NOW - 1300 * S + n, never);
        assert_eq!(peer.note(&by_right, &admin, History, NOW), (KEPT, false));
    }
    // THE PIN NOTE, the newest of them all.
    let pinning = pin(&carol, NOW - S, Some([0xdd; 16]));
    assert_eq!(peer.note(&pinning, &admin, History, NOW), (KEPT, false));
    assert_eq!((peer.count("gone"), peer.marks(), peer.count("line")), (2000, (2000, 2000), 0));
    // A DEVICE THAT COMES asks that peer for the notes alone, and on for as long as its answers are full.
    let mut device = Device::new(8, false);
    let mut next = device.room.ask_notes(1);
    let (mut answers, mut notes, mut last) = (0, 0, 0);
    let mut given = std::collections::BTreeSet::new();
    while let Some(ask) = next.take().filter(|_| answers < 200) {
        let answer = peer.room.answer(&ask, 1, NOW, WAIT).unwrap();
        assert!(answer.lines.is_empty());
        (notes, last) = (notes + answer.notes.len(), answer.notes.len());
        given.extend(answer.notes.iter().map(note_id));
        next = device.noted(&ask, &answer, 0).1;
        answers += 1;
    }
    // EVERY NOTE WAS GIVEN, ONCE, IN ONE ROUND: 92 full answers and one of 21; 6,001 notes, and as many
    // ids among them.
    assert_eq!((answers, notes, last), (ROOM_NOTE_PAGES, 6001, 21));
    assert_eq!(given.len(), 6001);
    // The peer was done, so the round counts: the ceiling is the pin note's time, less the judge's window.
    assert_eq!(device.head().ceiling, Some(NOW - S - ROOM_LIVE_WINDOW_MS));
}

#[test]
fn a_peer_that_is_cut_off_after_a_full_answer_leaves_the_ceiling_where_it_was() {
    let mallory = who(2);
    let mut device = Device::new(8, false);
    let ask = device.room.ask_notes(1).unwrap();
    // A full answer of notes that are believed. More may lie under them: the peer is asked on, from where the
    // round began and under the place of the lowest note it gave. It never answers that. It was not done, so
    // the ceiling has not risen for what it gave.
    let notes: Vec<RoomNote> = (1..=MAX_ANSWER_NOTES as u64)
        .map(|n| made_up(&mallory, NOW - n, 0, true))
        .collect();
    let lowest = place(&notes[MAX_ANSWER_NOTES - 1]);
    let answer = RoomAnswer {
        notes,
        whole: false,
        ..nothing(false)
    };
    assert_eq!(
        (device.noted(&ask, &answer, 0).1, device.head().ceiling),
        (Some(notes_ask(0, lowest)), None)
    );
}

#[test]
fn nothing_is_taken_of_an_answer_by_a_peer_that_was_not_asked() {
    let Away {
        mut device,
        gone,
        pinning,
        ..
    } = away();
    // Two peers were asked: their numbers are 0 and 1. An answer comes as peer 5's. Nothing of it is taken,
    // and the ceiling does not rise for it.
    let ask = device.room.ask_notes(2).unwrap();
    assert_eq!(
        (
            device.noted(&ask, &noting(&[&pinning, &gone]), 5),
            device.head().ceiling
        ),
        ((vec![Outcome::Left(Why::NotAsked); 2], None), None)
    );
}

#[test]
fn a_round_counts_the_answers_of_at_most_64_peers() {
    let Away {
        mut device, gone, ..
    } = away();
    // A hundred peers are there. Those a round asks have the numbers 0 to 63: nothing of the answer of peer
    // 64 is taken, and the round is over, and the ceiling written, when peers 0 to 63 have answered.
    let ask = device.room.ask_notes(100).unwrap();
    let mut after = |from: u32| {
        let took = device.noted(&ask, &noting(&[&gone]), from).0;
        (took[0] == Outcome::Left(Why::NotAsked), device.head().ceiling)
    };
    let outside = after(64);
    let inside: Vec<(bool, Option<u64>)> = (0..64).map(&mut after).collect();
    assert_eq!(
        (ROOM_ASK_PEERS, outside, inside[62], inside[63]),
        (
            64,
            (true, None),
            (false, None),
            (false, Some(gone.note.at_ms - ROOM_LIVE_WINDOW_MS))
        )
    );
}

#[test]
fn the_ceiling_rises_for_a_note_that_was_believed_and_changed_nothing() {
    let Away {
        mut device,
        made,
        gone,
        ..
    } = away();
    let carol = who(3);
    // The device has a newer delete of line 2 already. A peer gives the older one. It is carol's and she may:
    // the judge believes it. It changes nothing, since the newer note holds, and the ceiling rises by it.
    let newer = delete(&carol, NOW - 5 * S, id(&made[&2]));
    device.note(&newer, &reads(&carol, RIGHT_DELETE), History, NOW);
    let ask = device.room.ask_notes(1).unwrap();
    assert_eq!(
        (
            device.noted(&ask, &noting(&[&gone]), 0).0,
            device.head().ceiling
        ),
        (
            vec![Outcome::Left(Why::Older)],
            Some(gone.note.at_ms - ROOM_LIVE_WINDOW_MS)
        )
    );
}

#[test]
fn nothing_is_taken_of_an_answer_to_an_ask_that_is_not_of_the_round() {
    let Away {
        mut device,
        gone,
        pinning,
        ..
    } = away();
    // AN ASK THAT THE ROUND DID NOT MAKE: one that ends under a place, as the asks do that follow a full
    // answer. The peer was asked the round's first ask and no other. Its answer to this one, with a note that
    // stands inside it, is not taken and counts for nothing; its answer to the ask it was asked is.
    let first = device.room.ask_notes(1).unwrap();
    let follow = notes_ask(0, place(&pinning));
    let unasked = (
        device.noted(&follow, &noting(&[&gone]), 0),
        device.head().ceiling,
    );
    let asked = (
        device.noted(&first, &noting(&[&gone]), 0).0,
        device.head().ceiling,
    );
    // AN ASK FOR LINES over the very stretch of a round's ask is no ask of the round either.
    let mut other = away().device;
    let round = other.room.ask_notes(1).unwrap();
    let for_lines = RoomAsk { most: 10, ..round };
    let lines = (
        other.noted(&for_lines, &noting(&[&pinning, &gone]), 0),
        other.head().ceiling,
    );
    let rose = gone.note.at_ms - ROOM_LIVE_WINDOW_MS;
    let not_asked = Outcome::Left(Why::NotAsked);
    assert_eq!(
        (unasked, asked, lines),
        (
            ((vec![not_asked], None), None),
            (vec![KEPT], Some(rose)),
            ((vec![not_asked, not_asked], None), None)
        )
    );
}

#[test]
fn an_answer_is_not_counted_for_the_round_until_the_caller_knows_of_every_writer_in_it() {
    let Away {
        mut device, gone, ..
    } = away();
    let (mallory, carol) = (who(2), who(3));
    // The answer holds carol's delete and an older note of mallory, of whom the caller knows nothing yet. Were
    // the ceiling to rise by carol's note now, and the caller never to hand the answer in again, mallory's note
    // would lie under the ceiling and would not be asked for again.
    let older = made_up(&mallory, gone.note.at_ms - 600 * S, 0, true);
    let answer = noting(&[&gone, &older]);
    let ask = device.room.ask_notes(1).unwrap();
    let knows_carol = |author: Account, version: u32, at_ms: u64, block: u32| {
        everyone(author, version, at_ms, block).filter(|_| author == carol.account)
    };
    let before = (
        device.answer_read(&ask, &answer, 0, knows_carol).0,
        device.head().ceiling,
    );
    // The caller reads of mallory and hands the answer in again: now it counts.
    let after = (device.noted(&ask, &answer, 0).0, device.head().ceiling);
    let unknown = Outcome::Left(Why::UnknownWriter);
    let seen = Outcome::Dropped(Dropped::Seen);
    assert_eq!(
        (before, after),
        (
            (vec![KEPT, unknown], None),
            (
                vec![seen, KEPT],
                Some(gone.note.at_ms - ROOM_LIVE_WINDOW_MS)
            )
        )
    );
}

#[test]
fn a_note_outside_what_was_asked_is_not_judged_and_raises_no_ceiling() {
    let mallory = who(2);
    let mut device = Device::new(8, false);
    let ask = device.room.ask_notes(1).unwrap();
    // A full answer, and so the peer is asked on under the lowest note it gave. It answers that with one note
    // dated a year from now, far above where the ask ends. The note was not asked for: nobody judges it, and the
    // ceiling rises by the newest note of the first answer, as if the second had been empty.
    let notes: Vec<RoomNote> = (1..=MAX_ANSWER_NOTES as u64)
        .map(|n| made_up(&mallory, NOW - n, 0, true))
        .collect();
    let full = RoomAnswer {
        notes,
        whole: false,
        ..nothing(false)
    };
    let more = device.noted(&ask, &full, 0).1.unwrap();
    let far = made_up(&mallory, NOW + 365 * 24 * 3600 * S, 0, true);
    assert_eq!(
        (
            device.noted(&more, &noting(&[&far]), 0),
            device.head().ceiling
        ),
        (
            (vec![Outcome::Left(Why::NotAsked)], None),
            Some(NOW - 1 - ROOM_LIVE_WINDOW_MS)
        )
    );
}

#[test]
fn a_note_dated_past_the_judges_window_ahead_is_refused_as_history_and_raises_no_ceiling() {
    type Became = ((Vec<Outcome>, Option<RoomAsk>), Option<u64>, Vec<u16>);
    let carol = who(3);
    let made = chain(5, &[]);
    // Carol may take lines back. A peer gives, in answer to a round's first ask (every time from the beginning
    // on is inside it), her delete of line 2 DATED AHEAD of the time the answer is handed in at. What became of
    // the note, where the ceiling is after (the peer is done), and what a page reads.
    let dated = |ahead: u64| -> Became {
        let mut device = Device::holding(16, false, &made, &[1, 2, 3, 4, 5]);
        let ask = device.room.ask_notes(1).unwrap();
        let gone = delete(&carol, NOW + ahead, id(&made[&2]));
        let took = device.noted(&ask, &noting(&[&gone]), 0);
        (took, device.head().ceiling, device.shown(NOW))
    };
    let refused: Became = (
        (vec![Outcome::Dropped(Dropped::OutOfTime)], None),
        None,
        vec![1, 2, 3, 4, 5],
    );
    // A YEAR AHEAD, and a millisecond past the judge's window: the judge refuses the note, as history too. It is
    // not believed, line 2 is read still, and no ceiling rises. AT THE WINDOW it is believed, and the ceiling is
    // the time handed in less the window, for it is capped by that time. So no ceiling stands above the time an
    // answer is taken at less the window.
    let capped = Some(NOW - ROOM_LIVE_WINDOW_MS);
    assert_eq!(
        [
            dated(365 * 24 * 3600 * S),
            dated(ROOM_LIVE_WINDOW_MS + 1),
            dated(ROOM_LIVE_WINDOW_MS)
        ],
        [
            refused.clone(),
            refused,
            ((vec![KEPT], None), capped, vec![1, 3, 4, 5])
        ]
    );
}

#[test]
fn the_ceiling_rises_no_higher_than_the_time_an_answer_is_taken_at_less_the_judges_window() {
    let carol = who(3);
    let made = chain(5, &[]);
    // Carol takes line 2 back, and a peer gives her note in answer to a round's first ask, taken at the time of
    // these tests; the peer is done. What became of the note, and where the ceiling is after, by the note's date.
    let ceiling = |at_ms: u64| {
        let mut device = Device::holding(16, false, &made, &[1, 2, 3, 4, 5]);
        let ask = device.room.ask_notes(1).unwrap();
        let gone = delete(&carol, at_ms, id(&made[&2]));
        let took = device.noted(&ask, &noting(&[&gone]), 0).0;
        (took, device.head().ceiling)
    };
    // DATED AHEAD, by the judge's window (the latest the judge believes) or by a millisecond: the note is
    // believed, and counts as dated at the time the answer is taken at. The ceiling is that time less the window,
    // under which a note of an honest writer may still be on its way: a clock that runs ahead puts it no higher.
    // Dated at that time, the same. DATED BEFORE IT, the ceiling is the note's time less the window.
    let capped = Some(NOW - ROOM_LIVE_WINDOW_MS);
    assert_eq!(
        [
            ceiling(NOW + ROOM_LIVE_WINDOW_MS),
            ceiling(NOW + 1),
            ceiling(NOW),
            ceiling(NOW - 1)
        ],
        [
            (vec![KEPT], capped),
            (vec![KEPT], capped),
            (vec![KEPT], capped),
            (vec![KEPT], Some(NOW - 1 - ROOM_LIVE_WINDOW_MS))
        ]
    );
}

#[test]
fn a_note_still_on_its_way_when_a_peer_answered_is_inside_what_the_next_round_asks() {
    let (alice, carol) = (who(1), who(3));
    let admin = reads(&carol, RIGHT_DELETE);
    let made = chain(5, &[]);
    let holding = || Device::holding(16, false, &made, &[1, 2, 3, 4, 5]);
    // Carol's clock runs ahead by the judge's window: her delete of line 2 is dated that much after the time of
    // these tests. Half a minute before that time alice took her own line 4 back. The first peer has carol's
    // note and not yet alice's, which is still on its way to it; the second peer has both.
    let ahead = delete(&carol, NOW + ROOM_LIVE_WINDOW_MS, id(&made[&2]));
    let late = own_delete(&alice, NOW - 30 * S, &made[&4]);
    let (mut first, mut second) = (holding(), holding());
    first.note(&ahead, &admin, History, NOW);
    second.note(&ahead, &admin, History, NOW);
    second.note(&late, &reads(&alice, 0), History, NOW);
    // The device that was away asks the first peer, and is done with it after one answer: carol's note is the
    // newest it gave. The device is closed and comes back, with the ceiling that was written; the second peer
    // is there, and a round begins from that ceiling.
    let mut device = holding();
    let ask = device.room.ask_notes(1).unwrap();
    let asked = device.notes_of(&first, ask, 0).len();
    device.room = HeldRoom::from_rows(lobby(), device.stored()).unwrap();
    let next = device.room.ask_notes(1).unwrap();
    let answer = second.room.answer(&next, 0, NOW, WAIT).unwrap();
    let took = device.noted(&next, &answer, 0);
    // THE CEILING IS THE DEVICE'S TIME LESS THE WINDOW, not the time of carol's note less the window: alice's
    // note is inside what is asked. The second peer gives it, after carol's, which the device has seen, and line
    // 4 is read no more.
    let seen = Outcome::Dropped(Dropped::Seen);
    assert_eq!(
        (asked, next, took, device.shown(NOW)),
        (
            1,
            notes_ask(NOW - ROOM_LIVE_WINDOW_MS, LAST),
            (vec![seen, KEPT], None),
            vec![1, 3, 5]
        )
    );
}

#[test]
fn the_ceiling_is_by_the_lowest_that_a_peer_brought_and_never_under_the_one_the_device_came_back_with() {
    let Away {
        mut device,
        gone,
        pinning,
        ..
    } = away();
    // Two peers are asked. Peer 0 gives the pin note, the newer of the two, and is done: nothing is written, for
    // the round is not over. Peer 1 gives only the delete, which is older, and is done too. THE CEILING IS BY
    // THE LOWER of what the two brought: what one peer left out, the other is not taken to have given.
    let ask = device.room.ask_notes(2).unwrap();
    let first = (
        device.noted(&ask, &noting(&[&pinning]), 0).0,
        device.head().ceiling,
    );
    let second = (
        device.noted(&ask, &noting(&[&gone]), 1).0,
        device.head().ceiling,
    );
    let lower = Some(gone.note.at_ms - ROOM_LIVE_WINDOW_MS);
    assert_eq!(
        (first, second),
        ((vec![KEPT], None), (vec![KEPT], lower))
    );
    // THE VALUE MADE AGAIN comes back with that ceiling. Its one peer brings a true note dated at the ceiling's
    // own time, and no newer one: by it the ceiling would stand a window lower. It never stands under the one
    // the device came back with.
    let mut again = Device {
        room: HeldRoom::from_rows(lobby(), device.stored()).unwrap(),
        store: device.store.clone(),
    };
    let ask = again.room.ask_notes(1).unwrap();
    let old = delete(&who(3), gone.note.at_ms - ROOM_LIVE_WINDOW_MS, [9; 16]);
    assert_eq!(
        (again.noted(&ask, &noting(&[&old]), 0).0, again.head().ceiling),
        (vec![KEPT], lower)
    );
}

/// ONE PEER DOES NOT SPEAK FOR ALL. A device was away while an
/// administrator took back forty lines it holds. It comes back, and the
/// first peer that is there answers its round with ONE note dated now: a
/// delete of its own, of a line that never was. Then a peer comes that
/// kept the forty deletes. It is asked from the ceiling the device came
/// back with, as the first was: the forty are given and taken. And the
/// ceiling that is written when that round ends is by the lower of what
/// the two brought. (Once the first peer's one note raised the ceiling
/// to two minutes ago, the second peer was asked from there, and the
/// forty lines stayed on the page for good.)
#[test]
fn a_peer_that_answers_with_one_made_up_note_hides_no_delete_that_another_peer_kept() {
    let (mallory, carol) = (who(2), who(3));
    let admin = reads(&carol, RIGHT_DELETE);
    let made = chain(40, &[]);
    let all: Vec<u16> = (1..=40).collect();
    let mut device = Device::holding(128, false, &made, &all);
    let mut honest = Device::holding(128, false, &made, &all);
    // The forty deletes, made half an hour ago, a second apart.
    let newest = NOW - 1800 * S + 40 * S;
    for n in 1..=40u16 {
        let gone = delete(&carol, NOW - 1800 * S + n as u64 * S, id(&made[&n]));
        assert_eq!(honest.note(&gone, &admin, History, NOW), (KEPT, false));
    }
    // THE FIRST PEER: one made-up note dated now. It is believed (a member takes back a line of its own, and
    // nobody can say that the line never was), and the peer is done. It was the one peer asked: the round is
    // over, and the ceiling is written by what it brought.
    let first = device.room.ask_notes(1).unwrap();
    let invented = made_up(&mallory, NOW, 0, true);
    assert_eq!(
        (first.clone(), device.noted(&first, &noting(&[&invented]), 0), device.head().ceiling),
        (notes_ask(0, LAST), (vec![KEPT], None), Some(NOW - ROOM_LIVE_WINDOW_MS))
    );
    // THE SECOND PEER COMES. It is asked FROM WHERE THE DEVICE CAME BACK, the beginning, and not from two
    // minutes ago: the forty deletes are inside it, and are given and taken.
    let second = device.room.peer_came(1, NOW, 0).remove(0);
    assert_eq!(second, first);
    let asked = device.notes_of(&honest, second.clone(), 1);
    assert_eq!((asked.len(), device.shown(NOW)), (1, vec![]));
    // THE FIRST PEER IS NOT ASKED AGAIN, and its part of the round stands: no ask of the round is open once the
    // second is done. THE CEILING IS BY THE LOWER of what the two
    // brought: the newest of the forty deletes, not the made-up note. So it stands lower than the first
    // peer put it: one peer's word is taken back when another brings less.
    assert_eq!(device.head().ceiling, Some(newest - ROOM_LIVE_WINDOW_MS));
    // (What the first peer gives for that ask now is an answer to no open ask.)
    let not_asked = Outcome::Left(Why::NotAsked);
    assert_eq!(device.noted(&second, &noting(&[&invented]), 0), (vec![not_asked], None));
    assert_eq!(device.head().ceiling, Some(newest - ROOM_LIVE_WINDOW_MS));
    // The value made again from the rows comes back with that ceiling, and asks from it.
    let mut again = HeldRoom::from_rows(lobby(), device.stored()).unwrap();
    assert_eq!(
        again.ask_notes(1),
        Some(notes_ask(newest - ROOM_LIVE_WINDOW_MS, LAST))
    );
}

/// THE CEILING IS WRITTEN ONLY WHEN A ROUND ENDS: every peer it asked is
/// done, or left. Until then nothing is written, whatever the peers that
/// answered brought.
#[test]
fn the_ceiling_is_written_only_when_the_round_ends_and_a_peer_that_left_ends_it() {
    let Away {
        mut device,
        gone,
        pinning,
        ..
    } = away();
    let ask = device.room.ask_notes(3).unwrap();
    // Peer 0 gives both notes and peer 1 the older of the two; both are done. Peer 2 has not answered.
    device.noted(&ask, &noting(&[&pinning, &gone]), 0);
    device.noted(&ask, &noting(&[&gone]), 1);
    assert_eq!(device.head().ceiling, None);
    // Peer 2 leaves: the round is over, and the ceiling is by the lower of what the two brought. (A peer that
    // left brought nothing, and holds nothing down.)
    device.peer_left(2);
    assert_eq!(
        device.head().ceiling,
        Some(gone.note.at_ms - ROOM_LIVE_WINDOW_MS)
    );
}

/// A NOTE THAT NO JUDGE SAW RAISES NO CEILING. The caller says of a note
/// that the chain's log does not reach its date, or that the chain has
/// no such writer, or it hands in what it read for another date than
/// the note's: the note is refused, and nobody read its signature. The
/// peer that gave it is done and brought nothing. (Once a note that
/// could not be checked counted as believed.)
#[test]
fn a_note_that_could_not_be_checked_raises_no_ceiling() {
    type Reader = Box<dyn Fn(Account, u32, u64, u32) -> Reads>;
    // (A caller that read what holds now, whatever date it was asked for.)
    let for_now = |author: Account, version: u32, _: u64, block: u32| {
        everyone(author, version, NOW, block).told(NOW)
    };
    let readers: [(Reader, Why); 3] = [
        (Box::new(|_, _, _, _| Reads::BeyondReach), Why::Unchecked),
        (Box::new(|_, _, _, _| Reads::NoKey), Why::NoKey),
        (Box::new(for_now), Why::ReadForAnother),
    ];
    for (reader, why) in readers {
        let Away {
            mut device, gone, ..
        } = away();
        let ask = device.room.ask_notes(1).unwrap();
        let took = device.room.take_answer(&ask, &noting(&[&gone]), 0, NOW, reader);
        device.write(took.writes.clone());
        assert_eq!(
            (took.notes, took.more, device.head().ceiling, device.shown(NOW)),
            (vec![Outcome::Left(why)], None, None, vec![1, 2, 3, 4, 5])
        );
        // The same note read as the chain says of its date, when the peer comes again: believed, and the
        // ceiling is by it.
        let ask = device.room.peer_came(0, NOW, 0).remove(0);
        assert_eq!(
            (device.noted(&ask, &noting(&[&gone]), 0).0, device.head().ceiling),
            (vec![KEPT], Some(gone.note.at_ms - ROOM_LIVE_WINDOW_MS))
        );
    }
}

#[test]
fn an_old_pin_given_again_changes_nothing_once_a_newer_one_is_held() {
    let carol = who(3);
    let admin = reads(&carol, RIGHT_PIN);
    let made = chain(3, &[]);
    let i = |n: u16| id(&made[&n]);
    let old = pin(&carol, NOW - 30 * S, Some(i(1)));
    let newer = pin(&carol, NOW - 20 * S, Some(i(2)));
    // A DEVICE THAT HOLDS THE NEWER PIN. A peer gives it the old one, which was true once: nothing changes.
    let mut holds = Device::holding(8, false, &made, &[1, 2, 3]);
    holds.note(&newer, &admin, History, NOW);
    let ask = holds.room.ask_notes(1).unwrap();
    let held = (holds.noted(&ask, &noting(&[&old]), 0).0, holds.pinned(NOW));
    // A DEVICE THAT WAS AWAY OVER BOTH. Of a peer that gives the old one alone it takes that. The newer one,
    // from any other peer asked, holds from then on; and the old one given again changes nothing.
    let mut back = Device::holding(8, false, &made, &[1, 2, 3]);
    let ask = back.room.ask_notes(3).unwrap();
    let mut gave = |note: &RoomNote, from: u32| {
        let took = back.noted(&ask, &noting(&[note]), from).0;
        (took, back.pinned(NOW))
    };
    let came = [gave(&old, 0), gave(&newer, 1), gave(&old, 2)];
    let (one, two) = (Some((i(1), Some(1))), Some((i(2), Some(2))));
    let older = vec![Outcome::Left(Why::Older)];
    assert_eq!(
        (held, came),
        (
            (older.clone(), two),
            [(vec![KEPT], one), (vec![KEPT], two), (older, two)]
        )
    );
}

#[test]
fn no_line_is_taken_for_the_stretch_of_an_ask_for_notes_alone_and_none_is_in_its_turn() {
    let (alice, carol) = (who(1), who(3));
    let by = reads(&alice, 0);
    let l = |n: u16| line(&alice, n, THEN + n as u64 * S, &[]);
    // A device whose floor is at line 9. Line 3 is pinned and came for its id: it stands apart, below the floor.
    let mut device = Device::new(8, false);
    device.line(&l(9), &by, History, NOW);
    let pinning = pin(&carol, NOW, Some(id(&l(3))));
    device.note(&pinning, &reads(&carol, RIGHT_PIN), Live, NOW);
    let wanted = device.ask(1).unwrap();
    let brings = RoomAnswer {
        lines: vec![l(3)],
        ..nothing(false)
    };
    device.answer(&wanted, &brings, 0);
    // A peer answers the ask for notes alone with two lines that stand where it reaches: line 3, which is held,
    // and line 5, which is not. Neither was asked for: line 5 is not taken, and the floor does not come down
    // to line 3.
    let ask = device.room.ask_notes(1).unwrap();
    let lines = RoomAnswer {
        lines: vec![l(3), l(5)],
        ..nothing(false)
    };
    let took = device.room.take_answer(&ask, &lines, 0, NOW, told(everyone));
    device.write(took.writes);
    assert_eq!(
        (took.lines, device.shown(NOW), device.head().floor),
        (
            vec![Outcome::Left(Why::NotAsked); 2],
            vec![3, 9],
            Some(key(&l(9)))
        )
    );
}

#[test]
fn of_an_answer_to_an_ask_for_notes_alone_only_the_notes_inside_its_stretch_are_taken() {
    let mallory = who(2);
    let at = THEN + 50 * S;
    // Three notes of one millisecond, in the order of their ids; one dated a second before, one a second after.
    let mut same: Vec<RoomNote> = (0..3).map(|n| made_up(&mallory, at, n, true)).collect();
    same.sort_by_key(place);
    let (before, after) = (
        made_up(&mallory, at - S, 0, true),
        made_up(&mallory, at + S, 0, true),
    );
    // THE STRETCH: from the time a second before on, and under the place of the middle one of the three. Dated
    // above it, and of its millisecond at its end or above: not asked for. Of that millisecond under its end,
    // and dated at the time it begins: taken.
    let ask = notes_ask(at - S, place(&same[1]));
    let answer = noting(&[&after, &same[2], &same[1], &same[0], &before]);
    let not_asked = Outcome::Left(Why::NotAsked);
    let mut device = Device::new(8, false);
    device.asked(&ask);
    assert_eq!(
        device.noted(&ask, &answer, 0).0,
        vec![not_asked, not_asked, not_asked, KEPT, KEPT]
    );
}

/// A peer that holds four lines and six delete notes, and the notes in the order of their places, the lowest
/// first: of lines 1 and 2, which it held, dated 0 and 2 seconds in; and of lines nobody wrote (marks), dated
/// 1 and 3 seconds in, and two of one millisecond, 4 seconds in.
fn kept_notes() -> (Device, Vec<RoomNote>) {
    let (mallory, carol) = (who(2), who(3));
    let made = chain(4, &[]);
    let mut peer = Device::holding(16, false, &made, &[1, 2, 3, 4]);
    let at = |seconds: u64| NOW - 60 * S + seconds * S;
    let mut pair = vec![
        made_up(&mallory, at(4), 0, true),
        made_up(&mallory, at(4), 1, true),
    ];
    pair.sort_by_key(place);
    let mut notes = vec![
        delete(&carol, at(0), id(&made[&1])),
        made_up(&mallory, at(1), 0, true),
        delete(&carol, at(2), id(&made[&2])),
        made_up(&mallory, at(3), 0, true),
    ];
    notes.extend(pair);
    for note in &notes {
        let by = everyone(note.note.author, note.note.author_version, note.note.at_ms, 0).unwrap();
        peer.note(note, &by, History, NOW);
    }
    (peer, notes)
}

#[test]
fn an_ask_for_notes_alone_is_answered_newest_first_whatever_the_notes_are() {
    let (peer, notes) = kept_notes();
    // By their kind the two deletes of held lines would come before the four marks. They come by their places:
    // the newest first, and of the two of one millisecond the one with the larger id first.
    let newest_first: Vec<RoomNote> = notes.iter().rev().cloned().collect();
    let answer = peer.room.answer(&notes_ask(0, LAST), 0, NOW, WAIT);
    assert_eq!(
        (
            peer.count("gone"),
            peer.count("mark"),
            answer.map(|answer| answer.notes)
        ),
        (2, 4, Some(newest_first))
    );
}

#[test]
fn the_stretch_of_an_ask_for_notes_alone_is_from_a_time_on_and_under_a_place() {
    let (peer, notes) = kept_notes();
    let given = |after_ms: u64, before: &RoomNote| {
        let ask = notes_ask(after_ms, place(before));
        peer.room.answer(&ask, 0, NOW, WAIT).unwrap().notes
    };
    // UNDER A PLACE: under the larger of the two notes of one millisecond stand the smaller and all below it.
    // FROM A TIME ON: the note dated at that time is inside, and under the note next above it that is all.
    let under: Vec<RoomNote> = notes[..5].iter().rev().cloned().collect();
    assert_eq!(
        [given(0, &notes[5]), given(notes[2].note.at_ms, &notes[3])],
        [under, vec![notes[2].clone()]]
    );
}

// ------------------------------------------------ the lines written since

/// The ask for at most `most` of the lines that stand above this one.
fn above(newest: &RoomLine, most: u32) -> RoomAsk {
    asks(&[], Some((Some(key(newest)), LAST)), most)
}

impl Device {
    /// Asks `peer` for the lines written since, and then for whatever is left to ask, at most `most` lines an
    /// answer: how many lines a page reads after each answer. (No more than 50 answers.)
    fn catches_up(&mut self, peer: &Device, most: u32) -> Vec<usize> {
        let mut read = vec![];
        let mut next = self.room.ask_newer(1, most);
        while let Some(ask) = next.take().filter(|_| read.len() < 50) {
            let answer = peer.room.answer(&ask, 0, NOW, WAIT).unwrap();
            self.answer(&ask, &answer, 0);
            read.push(self.shown(NOW).len());
            next = self.room.ask(1, NOW, most);
        }
        read
    }
}

#[test]
fn a_device_that_was_away_over_three_lines_asks_once_for_what_stands_above_its_newest() {
    // Eight lines were written. The device was there for five of them, and nobody writes after the eighth.
    let made = chain(8, &[]);
    let all: Vec<u16> = (1..=8).collect();
    let peer = Device::holding(16, true, &made, &all);
    let mut device = Device::holding(16, false, &made, &all[..5]);
    // It asks ONCE, for what stands above line 5, its newest. The peer gives lines 8, 7 and 6: a page reads all
    // eight, and nothing is missing before any of them.
    let ask = above(&made[&5], 10);
    let asked = [device.room.ask_newer(1, 10), device.room.ask_newer(1, 10)];
    let answer = peer.room.answer(&ask, 0, NOW, WAIT).unwrap();
    let took = device.answer(&ask, &answer, 0);
    assert_eq!(
        (asked, took.1, device.shown(NOW), device.gaps(NOW)),
        ([Some(ask), None], vec![KEPT; 3], all, vec![])
    );
}

#[test]
fn a_device_that_was_away_over_300_lines_is_filled_down_to_what_it_held_gap_by_gap() {
    // 305 lines were written, each naming the one before it. The device was there for five of them, and nobody
    // writes after the last.
    let made = chain(305, &[]);
    let all: Vec<u16> = (1..=305).collect();
    let peer = Device::holding(512, true, &made, &all);
    let mut device = Device::holding(512, false, &made, &all[..5]);
    // The first answer gives the 64 newest. The lowest of them names a line the device does not hold: a gap,
    // which is asked down, 64 lines an answer, until line 6 has come. The last ask is for what lies below the
    // floor, and brings nothing. A page reads all 305, and nothing is missing before any of them.
    let read = device.catches_up(&peer, 64);
    assert_eq!(
        (read, device.shown(NOW), device.gaps(NOW)),
        (vec![69, 133, 197, 261, 305, 305], all, vec![])
    );
}

#[test]
fn when_a_peer_gives_none_of_the_lines_written_since_the_next_peer_that_comes_is_asked() {
    let made = chain(5, &[]);
    let mut device = Device::holding(16, false, &made, &[1, 2, 3, 4, 5]);
    let ask = above(&made[&5], 10);
    // The one peer there is asked when it comes. It has nothing above line 5, or keeps it to itself: its
    // answer is empty. The device reads what it read, and the ask is over: what the peer gives for it later
    // is an answer to nothing. A peer that comes is asked again, that peer alone.
    let first = device.room.peer_came(0, NOW, 10).remove(1);
    let took = device.answer(&ask, &nothing(false), 0);
    let late = RoomAnswer {
        lines: vec![line(&who(1), 6, THEN + 6 * S, &[])],
        ..nothing(false)
    };
    let again = device.answer(&ask, &late, 0);
    let then = device.room.peer_came(1, NOW, 10).remove(1);
    assert_eq!(
        (first, took, device.shown(NOW), again, then),
        (
            ask.clone(),
            (vec![], vec![]),
            vec![1, 2, 3, 4, 5],
            (vec![], vec![Outcome::Left(Why::NotAsked)]),
            ask.clone()
        )
    );
    // Peer 0 is not asked for it again because peer 1 came: its answer to that ask is still one to nothing.
    assert_eq!(device.answer(&ask, &late, 0), (vec![], vec![Outcome::Left(Why::NotAsked)]));
    assert_eq!(device.answer(&ask, &late, 1), (vec![], vec![KEPT]));
}

#[test]
fn the_value_made_again_from_its_rows_asks_for_the_lines_written_since() {
    let made = chain(8, &[]);
    let all: Vec<u16> = (1..=8).collect();
    let peer = Device::holding(16, true, &made, &all);
    let mut device = Device::holding(16, false, &made, &all[..5]);
    // The device asked, and was closed before an answer came. That it asked is not written: the value made
    // again from its rows asks again, above the same line, and with the answer a page reads all eight.
    let ask = above(&made[&5], 10);
    let asked = device.room.ask_newer(1, 10);
    let mut again = Device {
        room: HeldRoom::from_rows(lobby(), device.stored()).unwrap(),
        store: device.store.clone(),
    };
    let asked_again = again.room.ask_newer(1, 10);
    let answer = peer.room.answer(&ask, 0, NOW, WAIT).unwrap();
    again.answer(&ask, &answer, 0);
    assert_eq!(
        (asked, asked_again, again.shown(NOW)),
        (Some(ask.clone()), Some(ask), all)
    );
}

#[test]
fn the_lines_written_since_are_not_asked_for_of_nobody_nor_by_a_value_that_holds_nothing() {
    let made = chain(5, &[]);
    let mut holds = Device::holding(16, false, &made, &[1, 2, 3, 4, 5]);
    let mut empty = Device::new(16, false);
    // A value that holds nothing has no newest slot: what it asks is everything, a first ask. With nobody to
    // ask, and for no lines (which would be an ask for notes alone), nothing is asked; and neither of the two
    // counts as having asked.
    let none = [
        empty.room.ask_newer(1, 10),
        holds.room.ask_newer(0, 10),
        holds.room.ask_newer(1, 0),
    ];
    assert_eq!(
        (none, empty.ask(1), holds.room.ask_newer(1, 10)),
        (
            [None, None, None],
            Some(asks(&[], Some(ALL), 10)),
            Some(above(&made[&5], 10))
        )
    );
}

// ------------------------------------------------------------- writing

/// A line of `who` in the lobby as its writer's device says to write it,
/// with this in the fields a maker does not set.
fn written(who: &Who, n: u16, write: &Writing, more: RoomLineSigned) -> RoomLine {
    let mut nonce = [0; 16];
    nonce[..2].copy_from_slice(&n.to_le_bytes());
    sign_room_line(
        &who.id,
        RoomLineSigned {
            room: lobby().clone(),
            nonce,
            author: who.account,
            author_version: who.version,
            at_ms: write.at_ms,
            tick: write.tick,
            parents: write.parents.clone(),
            text: n.to_string(),
            ..more
        },
    )
    .unwrap()
}

impl Device {
    /// `who` writes line `n` on this device at `now`: dated and naming as
    /// the value says, and taken as it is written.
    fn writes(&mut self, who: &Who, n: u16, now: u64) -> RoomLine {
        let write = self.room.to_write(now);
        let line = written(who, n, &write, RoomLineSigned::default());
        assert_eq!(self.line(&line, &reads(who, 0), Live, now), (KEPT, true));
        line
    }

    /// The ids of the lines a page reads, in its order.
    fn page(&self, now: u64) -> Vec<Id> {
        self.room.lines(now).iter().map(|line| line.id).collect()
    }

    /// Asks `peer` until there is nothing left to ask, `most` lines an
    /// answer: how many answers it took.
    /// (The peer comes, and is asked as one that came; the ask for the
    /// notes alone is left out of this.)
    fn asks_out(&mut self, peer: &Device, most: u32) -> usize {
        let mut answers = 0;
        let came = self.room.peer_came(0, NOW, most);
        let mut next: Vec<RoomAsk> = came.into_iter().filter(|ask| ask.most != 0).collect();
        next.extend(self.room.ask(1, NOW, most));
        while let Some(ask) = next.pop() {
            let answer = peer.room.answer(&ask, 0, NOW, WAIT).unwrap();
            self.answer(&ask, &answer, 0);
            answers += 1;
            assert!(answers < 1000, "{ask:?}");
            next.extend(self.room.ask(1, NOW, most));
        }
        answers
    }
}

fn sorted(mut ids: Vec<Id>) -> Vec<Id> {
    ids.sort();
    ids
}

#[test]
fn a_line_is_dated_by_its_writers_clock_after_what_stands_there_and_names_the_newest_unnamed() {
    let (alice, bob) = (who(1), who(2));
    let mut device = Device::new(64, true);
    // Nothing held: the clock's time, the counter zero, nothing named.
    let nothing = Writing {
        at_ms: NOW,
        tick: 0,
        parents: vec![],
    };
    assert_eq!(device.room.to_write(NOW), nothing);
    // Three lines in one millisecond: each stands after the one before, and names it.
    let a = device.writes(&alice, 1, NOW);
    let b = device.writes(&alice, 2, NOW);
    let c = device.writes(&alice, 3, NOW);
    assert_eq!(
        [&a, &b, &c].map(|line| (line.line.at_ms, line.line.tick, line.line.parents.clone())),
        [
            (NOW, 0, vec![]),
            (NOW, 1, vec![id(&a)]),
            (NOW, 2, vec![id(&b)])
        ]
    );
    assert_eq!(device.shown(NOW), [1, 2, 3]);
    // A millisecond on, the counter is zero again.
    assert_eq!(
        device.room.to_write(NOW + 1),
        Writing {
            at_ms: NOW + 1,
            tick: 0,
            parents: vec![id(&c)]
        }
    );
    // TWO LINES THAT NO LINE NAMES (bob wrote 4 holding only line 1): both are named, in the order of their ids.
    let d = line(&bob, 4, NOW + 2, &[id(&a)]);
    assert_eq!(device.line(&d, &reads(&bob, 0), Live, NOW + 2), (KEPT, true));
    let both = device.room.to_write(NOW + 3);
    assert_eq!(both.parents, sorted(vec![id(&c), id(&d)]));
    // And of three, the newest two.
    let e = line(&bob, 5, NOW + 3, &[id(&a)]);
    assert_eq!(device.line(&e, &reads(&bob, 0), Live, NOW + 3), (KEPT, true));
    assert_eq!(
        device.room.to_write(NOW + 4).parents,
        sorted(vec![id(&d), id(&e)])
    );
    // A LINE DATED LATER THAN THIS DEVICE'S CLOCK (its writer's runs a minute fast, inside the judge's window) is
    // held and read, and moves nothing here: this device's line is dated by its own clock and does not name it.
    let fast = line(&bob, 6, NOW + 60 * S, &[id(&d), id(&e)]);
    assert_eq!(device.line(&fast, &reads(&bob, 0), Live, NOW + 4), (KEPT, true));
    assert_eq!(
        device.room.to_write(NOW + 5),
        Writing {
            at_ms: NOW + 5,
            tick: 0,
            parents: vec![id(&c)]
        }
    );
    // When the clock has come to it, it is named like any other.
    assert_eq!(
        device.room.to_write(NOW + 60 * S).parents,
        sorted(vec![id(&c), id(&fast)])
    );
    assert_eq!(
        device.room.to_write(NOW + 60 * S).tick,
        1,
        "after the line that stands at that millisecond"
    );
    // THE VALUE MADE AGAIN from its rows says the same.
    let again = HeldRoom::from_rows(lobby(), device.stored()).unwrap();
    for now in [NOW, NOW + 3, NOW + 5, NOW + 60 * S] {
        assert_eq!(again.to_write(now), device.room.to_write(now), "{now}");
    }
}

#[test]
fn a_line_taken_back_or_ended_is_named_no_more_and_what_it_named_is_named_again() {
    let (alice, admin) = (who(1), who(3));
    let mut device = Device::new(64, true);
    let a = device.writes(&alice, 1, NOW);
    let b = device.writes(&alice, 2, NOW + S);
    assert_eq!(device.room.to_write(NOW + 2 * S).parents, [id(&b)]);
    // b is taken back: a page reads a alone, and a line written now names a.
    let note = delete(&admin, NOW + 2 * S, id(&b));
    assert_eq!(
        device.note(&note, &reads(&admin, RIGHT_DELETE), Live, NOW + 2 * S),
        (KEPT, true)
    );
    assert_eq!(device.room.to_write(NOW + 3 * S).parents, [id(&a)]);
    // c names a and ends five seconds on. While it is read it is the one named; once it has ended, a is again,
    // whether the value was told the time or not.
    let write = device.room.to_write(NOW + 3 * S);
    let c = written(
        &alice,
        3,
        &write,
        RoomLineSigned {
            expire: 5,
            ..RoomLineSigned::default()
        },
    );
    assert_eq!(
        device.line(&c, &reads(&alice, 0), Live, NOW + 3 * S),
        (KEPT, true)
    );
    assert_eq!(device.room.to_write(NOW + 4 * S).parents, [id(&c)]);
    // (Until the value is handed the time, the ended line is not named and what it named is not yet again.)
    assert_eq!(device.room.to_write(NOW + 8 * S).parents, Vec::<Id>::new());
    let writes = device.room.at(NOW + 8 * S);
    device.write(writes);
    assert_eq!(device.room.to_write(NOW + 8 * S).parents, [id(&a)]);
    let again = HeldRoom::from_rows(lobby(), device.stored()).unwrap();
    assert_eq!(again.to_write(NOW + 8 * S), device.room.to_write(NOW + 8 * S));
}

// ------------------------------------------------- one order after a split

#[test]
fn two_sides_of_a_split_end_with_one_order_and_a_newcomer_reads_it_page_by_page() {
    let (alice, bob) = (who(1), who(2));
    // More lines a side than two answers hold.
    const SIDE: u16 = 150;
    assert!(SIDE as usize > 2 * MAX_ANSWER_LINES);
    let (mut left, mut right) = (Device::new(512, true), Device::new(512, false));
    // Before the split both hold the room's first line.
    let first = left.writes(&alice, 1, THEN);
    assert_eq!(right.line(&first, &reads(&alice, 0), Live, THEN), (KEPT, true));
    // THE SPLIT: each side writes, a line a second, and neither hears the other. Their times lie between each
    // other's.
    let mut made = vec![first.clone()];
    for k in 1..=SIDE {
        let at = THEN + k as u64 * S;
        made.push(left.writes(&alice, 1000 + k, at));
        made.push(right.writes(&bob, 2000 + k, at + S / 2));
    }
    let (last_left, last_right) = (&made[made.len() - 2], &made[made.len() - 1]);
    assert_eq!(left.shown(NOW).len(), 1 + SIDE as usize);
    assert_eq!(right.shown(NOW).len(), 1 + SIDE as usize);
    // THEY MEET. The left asks the right for what was written since and then for whatever lines name that it
    // does not hold, until nothing is left to ask: it reads both sides.
    let answers = left.asks_out(&right, MAX_ANSWER_LINES as u32);
    assert!(answers > 2, "{answers}");
    assert_eq!(left.shown(NOW).len(), 1 + 2 * SIDE as usize);
    // The right holds nothing above its newest line and no line of its own names the left's: it learns of the
    // left's lines when one comes that names them.
    assert_eq!(right.asks_out(&left, MAX_ANSWER_LINES as u32), 2);
    assert_eq!(right.shown(NOW).len(), 1 + SIDE as usize);
    // THE LINE THAT JOINS THEM: written on the left, it names the newest line of each side, and stands after
    // both.
    let write = left.room.to_write(NOW);
    assert_eq!(write.parents, sorted(vec![id(last_left), id(last_right)]));
    let join = left.writes(&alice, 3000, NOW);
    assert!(key(&join).time() > key(last_left).time() && key(&join).time() > key(last_right).time());
    assert_eq!(right.line(&join, &reads(&alice, 0), Live, NOW), (KEPT, true));
    let answers = right.asks_out(&left, MAX_ANSWER_LINES as u32);
    assert!(answers > 2, "{answers}");
    // ONE ORDER on both sides: every line of both, the first line and the join.
    let all = left.page(NOW);
    assert_eq!(all.len(), 2 + 2 * SIDE as usize);
    assert_eq!(right.page(NOW), all);
    assert_eq!((all.first(), all.last()), (Some(&id(&first)), Some(&id(&join))));
    // A NEWCOMER that holds nothing asks one side, a page at a time, and reads the same order.
    for (peer, most) in [(&left, 64), (&right, 40), (&left, 7)] {
        let mut carol = Device::new(512, false);
        let answers = carol.asks_out(peer, most);
        assert!(answers >= all.len() / most as usize, "{answers}");
        assert_eq!(carol.page(NOW), all, "{most}");
        assert_eq!(carol.room.earlier(1, NOW, WAIT), Earlier::None);
        // What it would write next names the join alone, as on both sides.
        assert_eq!(carol.room.to_write(NOW + S).parents, [id(&join)]);
    }
    assert_eq!(left.room.to_write(NOW + S), right.room.to_write(NOW + S));
    // And in that order every line stands after the lines it names.
    made.push(join);
    let place: BTreeMap<Id, usize> = all.iter().enumerate().map(|(at, id)| (*id, at)).collect();
    for line in &made {
        for parent in &line.line.parents {
            assert!(place[parent] < place[&id(line)]);
        }
    }
}

// ------------------------------------------------- what the port mended

/// However many lines a device is missing, a true line is taken. (A
/// waiting list of 128 lines that named lines not held once refused every
/// true line that came after it was full.)
#[test]
fn a_line_is_never_refused_for_how_many_named_lines_are_missing() {
    let alice = who(1);
    let mut device = Device::new(512, false);
    // 300 lines, a second apart, each naming two lines that nobody holds: 600 ids are missing.
    for n in 1..=300u16 {
        let named = [1u8, 2].map(|k| {
            let mut id = [k; 16];
            id[..2].copy_from_slice(&n.to_le_bytes());
            id
        });
        let at = NOW + n as u64 * S;
        let line = line(&alice, n, at, &named);
        assert_eq!(device.line(&line, &reads(&alice, 0), Live, at), (KEPT, true), "{n}");
    }
    let end = NOW + 301 * S;
    assert_eq!(device.shown(end), (1..=300).collect::<Vec<u16>>());
    // And a line that names nothing, after them.
    let plain = line(&alice, 301, end, &[]);
    assert_eq!(device.line(&plain, &reads(&alice, 0), Live, end), (KEPT, true));
    // What is missing is asked for, the newest lines' first, and nothing is kept waiting.
    let ask = device.room.ask(1, end, 10).unwrap();
    assert_eq!(ask.wanted.len(), MAX_ROOM_WANTED);
    assert_eq!(device.count("line"), 301);
}

/// A line with this text that carries this work, by `who` at `at_ms`.
fn worked(who: &Who, text: &str, at_ms: u64, work: RoomWork) -> RoomLine {
    sign_room_line(
        &who.id,
        RoomLineSigned {
            room: lobby().clone(),
            nonce: [7; 16],
            author: who.account,
            author_version: who.version,
            at_ms,
            work,
            text: text.into(),
            ..RoomLineSigned::default()
        },
    )
    .unwrap()
}

/// Two lines of one writer that carry the same work are two lines: each
/// has its own id, both are kept and read, in whichever order they come.
/// (Once the one with the smaller id took the other's place on every
/// device: a writer put another text in a line's place at no cost.)
#[test]
fn two_lines_of_one_writer_with_the_same_work_both_stand() {
    let alice = who(1);
    let work = RoomWork {
        block: 40,
        nonce: 9,
    };
    let one = worked(&alice, "1", THEN, work);
    let two = worked(&alice, "2", THEN, work);
    assert_ne!(id(&one), id(&two));
    for order in [[&one, &two], [&two, &one]] {
        let mut device = Device::new(64, false);
        for line in order {
            assert_eq!(
                device.line(line, &reads(&alice, 0), History, NOW),
                (KEPT, false)
            );
        }
        assert_eq!(sorted(device.page(NOW)), sorted(vec![id(&one), id(&two)]));
        assert_eq!(device.count("line"), 2);
        // Each again: seen, and nothing changes.
        for line in order {
            assert_eq!(
                device.line(line, &reads(&alice, 0), History, NOW),
                dropped(Dropped::Seen)
            );
        }
        assert_eq!(device.count("line"), 2);
    }
}

/// A line of `who` that names an image of `size` bytes.
fn pictured(who: &Who, n: u16, at_ms: u64, size: u32) -> RoomLine {
    let mut cid = [n as u8; 36];
    cid[..4].copy_from_slice(&[1, 0x55, 0x12, 0x20]);
    let write = Writing {
        at_ms,
        tick: 0,
        parents: vec![],
    };
    let image = Some(RoomImage {
        cid,
        size,
        mime: "image/png".into(),
    });
    written(
        who,
        n,
        &write,
        RoomLineSigned {
            image,
            ..RoomLineSigned::default()
        },
    )
}

/// A line takes one slot, whatever image it says it has: the size a line
/// claims for its image pushes nothing out. (Once a line was charged the
/// size it claimed against one budget of 16 MiB for everything a device
/// kept: 64 lines that each claimed 256 KiB, with no image behind them,
/// emptied the store.)
#[test]
fn a_line_that_claims_a_large_image_takes_one_slot_and_pushes_out_nothing_more() {
    let (alice, mallory) = (who(1), who(2));
    let mut device = Device::new(200, false);
    for n in 1..=100u16 {
        let line = line(&alice, n, THEN + n as u64 * S, &[]);
        assert_eq!(device.line(&line, &reads(&alice, 0), History, NOW), (KEPT, false));
    }
    // 90 lines that each claim the largest image there is: over 22 MiB claimed.
    for n in 101..=190u16 {
        let line = pictured(&mallory, n, THEN + n as u64 * S, MAX_ROOM_IMAGE);
        assert_eq!(device.line(&line, &reads(&mallory, 0), History, NOW), (KEPT, false));
    }
    assert!(90 * MAX_ROOM_IMAGE as u64 > 16 * 1024 * 1024);
    assert_eq!(device.shown(NOW), (1..=190).collect::<Vec<u16>>());
    assert_eq!((device.count("line"), device.head().edge), (190, None));
    // Up to the bound nothing leaves; over it one slot leaves for each line that comes, the oldest.
    for n in 191..=203u16 {
        let line = pictured(&mallory, n, THEN + n as u64 * S, MAX_ROOM_IMAGE);
        assert_eq!(device.line(&line, &reads(&mallory, 0), History, NOW), (KEPT, false));
    }
    assert_eq!(device.shown(NOW), (4..=203).collect::<Vec<u16>>());
}

/// What a device took before is not handed on when it comes again:
/// neither a line it holds, nor one its bound dropped, nor anything that
/// comes as history; and so after the value was made again from its rows.
/// (Once a device announced a line it already held to its neighbours
/// again each time the line came.)
#[test]
fn a_line_that_comes_again_is_not_passed_on_again() {
    let alice = who(1);
    let by = reads(&alice, 0);
    let mut device = Device::new(3, false);
    let lines: Vec<RoomLine> = (1..=4u16)
        .map(|n| line(&alice, n, NOW + n as u64, &[]))
        .collect();
    // As it is written: kept and passed on, once.
    assert_eq!(device.line(&lines[0], &by, Live, NOW), (KEPT, true));
    for _ in 0..3 {
        assert_eq!(device.line(&lines[0], &by, Live, NOW), dropped(Dropped::Seen));
        assert_eq!(device.line(&lines[0], &by, History, NOW), dropped(Dropped::Seen));
    }
    // The value made again from its rows: the same.
    device.room = HeldRoom::from_rows(lobby(), device.stored()).unwrap();
    assert_eq!(device.line(&lines[0], &by, Live, NOW), dropped(Dropped::Seen));
    // Over the bound the oldest leaves; when it comes again it is not taken and not passed on.
    for line in &lines[1..] {
        assert_eq!(device.line(line, &by, Live, NOW), (KEPT, true));
    }
    assert_eq!(device.shown(NOW), [2, 3, 4]);
    for how in [Live, History] {
        assert_eq!(device.line(&lines[0], &by, how, NOW), left(Why::BeyondKept));
    }
    // What comes as history is kept and never passed on.
    let mut other = Device::new(3, false);
    assert_eq!(other.line(&lines[0], &by, History, NOW), (KEPT, false));
    // And a writer is charged for none of it: after all that came again, alice has her ten at once less the three
    // lines passed on since the value was made again.
    let more: Vec<RoomLine> = (5..=12u16)
        .map(|n| line(&alice, n, NOW + n as u64, &[]))
        .collect();
    let taken: Vec<bool> = more
        .iter()
        .map(|line| device.line(line, &by, Live, NOW).1)
        .collect();
    assert_eq!(taken, [true, true, true, true, true, true, true, false]);
}

// --------------------------------------------- what bounds a writer's hand

/// An administrator's notes at the holder: counted at the second, apart
/// from what anybody writes as a member, whatever the room's interval.
#[test]
fn an_administrators_notes_are_counted_at_the_second_and_apart_from_the_writers_rate() {
    let carol = who(3);
    // A room whose interval is five minutes.
    let slow = |who: &Who, rights: u32| Writer {
        every_ms: 300_000,
        ..reads(who, rights)
    };
    let admin = slow(&carol, RIGHT_DELETE);
    let mut device = Device::new(64, false);
    // (Thirty lines of thirty writers: as history, one writer has no more in a stretch than its rate.)
    let writers: Vec<Who> = (1..=30).map(|n| who(40 + n)).collect();
    let lines: Vec<RoomLine> = (1..=30).map(|n| line(&writers[n - 1], n as u16, NOW - S, &[])).collect();
    for (line, writer) in lines.iter().zip(&writers) {
        assert_eq!(device.line(line, &slow(writer, 0), History, NOW), (KEPT, false));
    }
    // THIRTY DELETES by the administrator: eleven in one instant (ten are taken and passed on, one is too
    // fast), and the rest one each second. Twenty seconds after the first nothing of the thirty is read.
    let mut took = vec![];
    for n in 0..11 {
        let note = delete(&carol, NOW, id(&lines[n.min(9)]));
        took.push(device.note(&note, &admin, Live, NOW));
    }
    // (The eleventh named the tenth's line again with the same date: the same note, seen.)
    assert_eq!(took[..10], vec![(KEPT, true); 10][..]);
    assert_eq!(took[10], dropped(Dropped::Seen));
    let eleventh = delete(&carol, NOW, id(&lines[10]));
    assert_eq!(device.note(&eleventh, &admin, Live, NOW), dropped(Dropped::TooFast));
    for n in 10..30 {
        let now = NOW + (n as u64 - 9) * S;
        let note = delete(&carol, now, id(&lines[n]));
        assert_eq!(device.note(&note, &admin, Live, now), (KEPT, true), "{n}");
    }
    assert_eq!(device.shown(NOW + 20 * S), Vec::<u16>::new());
    // HER OWN LINES are judged by the writers' rate, which her notes did not touch: ten at once, and the
    // eleventh is too fast at the room's five minutes.
    let now = NOW + 20 * S;
    let own: Vec<(Outcome, bool)> = (100..111)
        .map(|n| device.line(&line(&carol, n, now, &[]), &admin, Live, now))
        .collect();
    assert_eq!(own, [vec![(KEPT, true); 10], vec![dropped(Dropped::TooFast)]].concat());
    // And her lines did not touch her notes' count: ten are on account there since the thirtieth, so one more
    // delete in the same instant is too fast, and a second later it goes.
    let last = delete(&carol, now, id(&line(&carol, 100, now, &[])));
    assert_eq!(device.note(&last, &admin, Live, now), dropped(Dropped::TooFast));
    let last = delete(&carol, now + S, id(&line(&carol, 100, now, &[])));
    assert_eq!(device.note(&last, &admin, Live, now + S), (KEPT, true));
}

/// LINES THAT NAME WHAT NEVER WAS do not hold the places of an ask
/// against a line that is truly missing. The ids a line names are any 16
/// bytes its writer likes and an ask names 64, so a writer can fill
/// every place of ONE ask. But an id that the peers asked did not bring
/// is asked for no more until a peer comes, so the next ask names the
/// ids under those. HERE THE LYING LINES STAND IN ONE ROW with the line
/// above the missing one: that is no gap at all, and the missing line
/// comes by the range of the ask for what lies below the floor. (The
/// two tests after this one put it under lying lines that are gaps of
/// their own.)
#[test]
fn lines_that_name_what_never_was_do_not_keep_a_missing_line_from_being_asked_for() {
    let (alice, mallory) = (who(1), who(2));
    let first = line(&alice, 1, THEN + S, &[]);
    let second = line(&alice, 2, THEN + 2 * S, &[id(&first)]);
    // Forty lines of mallory above them, each naming two ids that never were: 80 names.
    let lies: Vec<RoomLine> = (0..40u16)
        .map(|n| {
            let never = |tag: u8| {
                let mut id = [tag; 16];
                id[..2].copy_from_slice(&n.to_le_bytes());
                id
            };
            line(&mallory, 100 + n, THEN + (3 + n as u64) * S, &[never(0xee), never(0xef)])
        })
        .collect();
    let by = |line: &RoomLine| everyone(line.line.author, 1, 0, 0).unwrap();
    let mut peer = Device::new(512, true);
    let mut asker = Device::new(512, false);
    for line in [&first, &second].into_iter().chain(&lies) {
        assert_eq!(peer.line(line, &by(line), History, NOW), (KEPT, false));
    }
    // The asker took everything but alice's first line.
    for line in std::iter::once(&second).chain(&lies) {
        assert_eq!(asker.line(line, &by(line), History, NOW), (KEPT, false));
    }
    // Its first ask has every place taken by what never was.
    let ask = asker.room.ask(1, NOW, 10).unwrap();
    assert_eq!(ask.wanted.len(), MAX_ROOM_WANTED);
    assert!(!ask.wanted.contains(&id(&first)));
    // It asks on, and the line that is truly missing comes: within one ask a lying line and a few more.
    let mut next = Some(ask);
    let mut asks = 0;
    while let Some(ask) = next {
        let answer = peer.room.answer(&ask, 0, NOW, WAIT).unwrap();
        asker.answer(&ask, &answer, 0);
        asks += 1;
        assert!(asks <= 50, "{ask:?}");
        next = asker.room.ask(1, NOW, 10);
    }
    assert_eq!(asker.shown(NOW), peer.shown(NOW));
    assert_eq!(asker.shown(NOW)[..2], [1, 2]);
    // The line that was missing; nothing below it; and the 16 ids that the first two asks had no place for.
    assert_eq!(asks, 3);
}

/// A line of `who` that names two ids that never were.
fn lie(who: &Who, n: u16, at_ms: u64) -> RoomLine {
    let never = |tag: u8| {
        let mut id = [tag; 16];
        id[..2].copy_from_slice(&n.to_le_bytes());
        id
    };
    line(who, n, at_ms, &[never(0xee), never(0xef)])
}

/// A ROOM UNDER LYING LINES: six lines of alice, each naming the one
/// before it, and above them `lies` lines of mallory that each name two
/// ids that never were, with a plain line of alice under each, so that
/// each is a gap of its own. The peer made the room and holds all of it.
/// The device holds all of it but alice's line 3: an honest line is
/// missing UNDER the lying ones. (The device, the peer.)
fn under_lying_lines(lies: u16) -> (Device, Device) {
    let (alice, mallory) = (who(1), who(2));
    let made = chain(6, &[]);
    let mut peer = Device::holding(1024, true, &made, &[1, 2, 3, 4, 5, 6]);
    let mut device = Device::holding(1024, false, &made, &[1, 2, 4, 5, 6]);
    for n in 0..lies {
        let at_ms = THEN + (10 + 2 * n as u64) * S;
        let plain = line(&alice, 1000 + n, at_ms, &[]);
        let lying = lie(&mallory, 2000 + n, at_ms + S);
        for holder in [&mut peer, &mut device] {
            assert_eq!(holder.line(&plain, &reads(&alice, 0), History, NOW), (KEPT, false));
            assert_eq!(holder.line(&lying, &reads(&mallory, 0), History, NOW), (KEPT, false));
        }
    }
    (device, peer)
}

/// The ranges that were asked, each once; and the ids, each once.
fn asked_once(asked: &[RoomAsk]) -> (usize, usize) {
    let mut ranges: Vec<_> = asked
        .iter()
        .filter_map(|ask| ask.range.map(|range| (range.before, range.after)))
        .collect();
    let mut ids: Vec<Id> = asked.iter().flat_map(|ask| ask.wanted.clone()).collect();
    let (all_ranges, all_ids) = (ranges.len(), ids.len());
    ranges.sort();
    ranges.dedup();
    ids.sort();
    ids.dedup();
    assert_eq!((ranges.len(), ids.len()), (all_ranges, all_ids), "asked twice");
    (all_ranges, all_ids)
}

/// AN HONEST LINE THAT IS MISSING UNDER LYING LINES THAT ARE GAPS OF THEIR
/// OWN is asked for after as many asks as it takes to name every lying
/// id once: an id that did not come is asked for no more, so each ask
/// names the 64 under those of the ask before. A hundred such lines name
/// 200 ids: three asks name 192 of them, and the fourth names the rest
/// and the honest one. (Once every ask named the ids of the newest
/// lines again, and the honest id had a place only when its own gap had
/// its turn: after a hundred asks.) Each gap is asked once, by its
/// range, and then what lies below the floor: as many asks a coming as
/// there are such gaps and one, and no more.
#[test]
fn a_line_missing_under_lying_lines_that_are_gaps_of_their_own_is_asked_for_within_four_asks() {
    let (mut device, peer) = under_lying_lines(100);
    assert_eq!(device.gaps(NOW).len(), 101);
    let mut asked: Vec<RoomAsk> = vec![];
    let mut came = None;
    while let Some(ask) = device.ask(1) {
        let answer = peer.room.answer(&ask, 0, NOW, WAIT).unwrap();
        device.answer(&ask, &answer, 0);
        asked.push(ask);
        if came.is_none() && device.shown(NOW).contains(&3) {
            came = Some(asked.len());
        }
        assert!(asked.len() <= 200);
    }
    assert_eq!(came, Some(4));
    assert_eq!(device.shown(NOW), peer.shown(NOW));
    // A hundred gaps and what lies below the floor; the 200 ids that never were and the honest one.
    assert_eq!(asked_once(&asked), (101, 201));
}

/// AND WHILE NEW LYING LINES KEEP COMING. A member writes one more line
/// that names what never was between every two asks, each a gap of its
/// own (another member's line stands under it). What was passed over
/// stays passed, and what was asked for in vain is not asked again: each
/// new line costs one ask, and the honest line comes as soon as it does
/// without them. (Once each line that named a new id made the device
/// forget everything it had asked: it began again at the newest gap,
/// and the honest line was never asked for while the member wrote.)
#[test]
fn new_lying_lines_between_the_asks_do_not_make_a_device_ask_again_what_it_asked() {
    let (alice, mallory) = (who(1), who(2));
    let (mut device, mut peer) = under_lying_lines(100);
    let mut asked: Vec<RoomAsk> = vec![];
    let mut came = None;
    for n in 0..20u16 {
        // The two lines come live, to both devices.
        let now = NOW + 2 * n as u64 * S;
        let plain = line(&alice, 3000 + n, now, &[]);
        let lying = lie(&mallory, 4000 + n, now + S);
        for holder in [&mut peer, &mut device] {
            assert_eq!(holder.line(&plain, &reads(&alice, 0), Live, now), (KEPT, true));
            assert_eq!(holder.line(&lying, &reads(&mallory, 0), Live, now + S), (KEPT, true));
        }
        // One ask and its answer.
        let ask = device.ask(1).unwrap();
        let answer = peer.room.answer(&ask, 0, NOW, WAIT).unwrap();
        device.answer(&ask, &answer, 0);
        asked.push(ask);
        if came.is_none() && device.shown(NOW).contains(&3) {
            came = Some(asked.len());
        }
    }
    assert_eq!(came, Some(4));
    // Twenty asks, each for the gap of the line that had just come; with them the 240 ids that never were
    // and the honest one, each once.
    assert_eq!(asked_once(&asked), (20, 241));
    // The member stops. The hundred gaps that were there from the start are asked now, each once, and then
    // what lies below the floor: nothing that was asked while the lines came is asked again.
    while let Some(ask) = device.ask(1) {
        let answer = peer.room.answer(&ask, 0, NOW, WAIT).unwrap();
        device.answer(&ask, &answer, 0);
        asked.push(ask);
        assert!(asked.len() <= 200);
    }
    assert_eq!(asked_once(&asked), (121, 241));
    assert_eq!(device.shown(NOW), peer.shown(NOW));
}

/// ONLY AN ANSWER TO AN ASK THAT IS OPEN IS TAKEN, ONCE OF EACH PEER THE
/// ASK WENT TO. The value remembers the asks it made. An answer to an ask
/// that a peer wrote for itself brings nothing in; nor a second answer
/// to one ask; nor an answer of a peer the ask did not go to, or of one
/// that left. And a line dated in the past that comes by itself, with no
/// ask at all, is out of its time. (Once the value believed the ask that
/// was handed back with an answer: a peer that sent ten answers to one
/// ask had all ten taken, and one that chose the range "everything" for
/// itself filled the room.)
#[test]
fn only_an_answer_to_an_ask_that_is_open_is_taken_and_once_of_each_peer() {
    let made = chain(9, &[]);
    let (i, k) = (|n: u16| id(&made[&n]), |n: u16| key(&made[&n]));
    let not_asked = Outcome::Left(Why::NotAsked);
    let gives = |lines: &[u16]| RoomAnswer {
        lines: lines.iter().map(|n| made[n].clone()).collect(),
        ..nothing(false)
    };
    // The device holds 1, 2 and 6 to 9: it misses 3, 4 and 5, and line 6 names line 5.
    let mut device = Device::holding(16, false, &made, &[1, 2, 6, 7, 8, 9]);
    // AN ASK IT DID NOT MAKE. A peer answers "everything", an ask of its own writing, with lines the device
    // would take; and it answers the very ask the device is about to make, before it is made.
    let everything = asks(&[], Some(ALL), 10);
    let gap = asks(&[i(5)], Some((Some(k(2)), k(6))), 10);
    assert_eq!(
        device.answer(&everything, &gives(&[5, 4, 3]), 0),
        (vec![], vec![not_asked; 3])
    );
    assert_eq!(device.answer(&gap, &gives(&[5]), 0), (vec![], vec![not_asked]));
    assert_eq!(device.shown(NOW), [1, 2, 6, 7, 8, 9]);
    // IT ASKS, of two peers. The first answers with line 5: taken.
    assert_eq!(device.ask(2), Some(gap.clone()));
    assert_eq!(device.answer(&gap, &gives(&[5]), 0), (vec![], vec![KEPT]));
    // A SECOND ANSWER of that peer to the same ask, with lines inside its range that would be taken.
    assert_eq!(device.answer(&gap, &gives(&[4, 3]), 0), (vec![], vec![not_asked; 2]));
    // A PEER THE ASK DID NOT GO TO.
    assert_eq!(device.answer(&gap, &gives(&[4, 3]), 2), (vec![], vec![not_asked; 2]));
    // The other peer it went to answers it, once.
    assert_eq!(device.answer(&gap, &gives(&[4]), 1), (vec![], vec![KEPT]));
    assert_eq!(device.answer(&gap, &gives(&[3]), 1), (vec![], vec![not_asked]));
    assert_eq!(device.shown(NOW), [1, 2, 4, 5, 6, 7, 8, 9]);
    // THE LINES WRITTEN SINCE: one answer to that ask too.
    let since = device.room.ask_newer(1, 10).unwrap();
    let ten = line(&who(1), 10, THEN + 10 * S, &[i(9)]);
    let eleven = line(&who(1), 11, THEN + 11 * S, &[id(&ten)]);
    let one = |line: &RoomLine| RoomAnswer {
        lines: vec![line.clone()],
        ..nothing(false)
    };
    assert_eq!(device.answer(&since, &one(&ten), 0), (vec![], vec![KEPT]));
    assert_eq!(device.answer(&since, &one(&eleven), 0), (vec![], vec![not_asked]));
    // THE NOTES MADE SINCE: one answer a peer to each ask of the round.
    let notes = device.room.ask_notes(1).unwrap();
    let (first, second) = (
        delete(&who(3), THEN + 20 * S, [7; 16]),
        delete(&who(3), THEN + 21 * S, [8; 16]),
    );
    assert_eq!(device.answer(&notes, &noting(&[&first]), 0), (vec![KEPT], vec![]));
    assert_eq!(device.answer(&notes, &noting(&[&second]), 0), (vec![not_asked], vec![]));
    // A PEER THAT LEFT: no answer of its to an ask made before is taken.
    let next = asks(&[i(3)], Some((Some(k(2)), k(4))), 10);
    assert_eq!(device.ask(2), Some(next.clone()));
    device.room.peer_left(1, NOW);
    assert_eq!(device.answer(&next, &gives(&[3]), 1), (vec![], vec![not_asked]));
    // A LINE DATED IN THE PAST THAT COMES BY ITSELF, with no ask: out of its time. Nothing is kept of it, and
    // the floor is where it was.
    let floor = device.head().floor;
    assert_eq!(
        device.line(&made[&3], &reads(&who(1), 0), Live, NOW),
        dropped(Dropped::OutOfTime)
    );
    assert_eq!((device.head().floor, device.shown(NOW).contains(&3)), (floor, false));
    // The peer that stayed gives it, in its answer to the ask.
    assert_eq!(device.answer(&next, &gives(&[3]), 0), (vec![], vec![KEPT]));
    assert_eq!(device.shown(NOW), [1, 2, 3, 4, 5, 6, 7, 8, 9, 10]);
}

/// THERE ARE TWO SETS OF MARKS. A delete of a line that the device does
/// not hold is kept as a mark, so that the line stays out if it comes. A
/// member's own delete is believed for any 32 bytes, so a member makes
/// marks of lines that never were, one a note. They push out no line and
/// no slot, AND NO MARK MADE BY A RIGHT: those are a set of their own.
/// Of the members' set a writer's note puts out THAT WRITER'S oldest;
/// only a writer with none there puts out the oldest of all. (Once there
/// was one set, and the oldest mark of all left for any newer one.)
///
/// KNOWN LIMIT, said plainly: a mark made by a right leaves for as many
/// newer notes BY A RIGHT as the room keeps, and its line is then taken
/// again IF A PEER STILL GIVES IT AS A LINE (one that never took the
/// delete). A device that held the line when it was taken back keeps a
/// slot for it, not a mark, and never gives the line again.
#[test]
fn no_members_note_puts_out_a_mark_made_by_a_right_and_a_member_puts_out_its_own() {
    let (alice, mallory, carol, dave) = (who(1), who(2), who(3), who(4));
    let (a, m, c, d) = (alice.account, mallory.account, carol.account, dave.account);
    let admin = reads(&carol, RIGHT_DELETE);
    let mut device = Device::new(4, false);
    // Two lines are held, and a line of alice's that is not held was taken back by an administrator.
    for n in [1, 2] {
        device.line(&line(&alice, n, THEN + n as u64 * S, &[]), &reads(&alice, 0), History, NOW);
    }
    let gone = line(&alice, 3, THEN + 3 * S, &[]);
    let taken_back = delete(&carol, THEN + 4 * S, id(&gone));
    assert_eq!(device.note(&taken_back, &admin, History, NOW), (KEPT, false));
    // The marks a device holds: the second each note is dated at, and its author.
    let marks = |device: &Device| -> Vec<(u64, Account)> {
        let of = |row: RoomRow| match row.what {
            RoomRowWhat::Mark(mark) => Some(((mark.key.at_ms - THEN) / S, mark.note.note.author)),
            _ => None,
        };
        let mut marks: Vec<(u64, Account)> = device.stored().into_iter().filter_map(of).collect();
        marks.sort();
        marks
    };
    // A member's delete of a line of its own that never was, dated `at` seconds in.
    let never = |who: &Who, at: u64| own_delete(who, THEN + at * S, &line(who, 900 + at as u16, THEN, &[]));
    let own = |device: &mut Device, who: &Who, at: u64| {
        device.note(&never(who, at), &reads(who, 0), History, NOW)
    };
    // One of dave's and three of mallory's: the members' set of four is full.
    assert_eq!(own(&mut device, &dave, 10), (KEPT, false));
    for at in 11..=13 {
        assert_eq!(own(&mut device, &mallory, at), (KEPT, false));
    }
    assert_eq!(marks(&device), [(4, c), (10, d), (11, m), (12, m), (13, m)]);
    // FORTY MORE of mallory's, each newer than the last: each puts out mallory's own oldest. The
    // administrator's mark stands, and so does dave's, though it is the oldest of the members' set.
    for at in 14..=53 {
        assert_eq!(own(&mut device, &mallory, at), (KEPT, false));
    }
    assert_eq!(marks(&device), [(4, c), (10, d), (51, m), (52, m), (53, m)]);
    // The line that was taken back stays out, and no line left for a mark.
    assert_eq!(device.line(&gone, &reads(&alice, 0), History, NOW), left(Why::TakenBack));
    assert_eq!(device.shown(NOW), [1, 2]);
    // A WRITER WITH NO MARK THERE puts out the oldest of the members' set: alice's note, dave's mark.
    assert_eq!(own(&mut device, &alice, 60), (KEPT, false));
    assert_eq!(marks(&device), [(4, c), (51, m), (52, m), (53, m), (60, a)]);
    // One of mallory's that is older than its own oldest would leave as it comes: it is not kept.
    assert_eq!(own(&mut device, &mallory, 20), left(Why::BeyondKept));
    // EACH SET KEEPS ITS OWN NOTE OF A LINE. mallory wrote a line and took it back, and an administrator took
    // it back too: one mark in each set. mallory's later notes put out its own mark of that line and never
    // the administrator's, so the line stays out.
    let hers = line(&mallory, 70, THEN + 70 * S, &[]);
    let (by_right, her_own) = (
        delete(&carol, THEN + 71 * S, id(&hers)),
        own_delete(&mallory, THEN + 72 * S, &hers),
    );
    assert_eq!(device.note(&her_own, &reads(&mallory, 0), History, NOW), (KEPT, false));
    assert_eq!(device.note(&by_right, &admin, History, NOW), (KEPT, false));
    assert_eq!(
        marks(&device),
        [(4, c), (52, m), (53, m), (60, a), (71, c), (72, m)]
    );
    for at in 73..=76 {
        assert_eq!(own(&mut device, &mallory, at), (KEPT, false));
    }
    assert_eq!(
        marks(&device),
        [(4, c), (60, a), (71, c), (74, m), (75, m), (76, m)]
    );
    assert_eq!(device.line(&hers, &reads(&mallory, 0), History, NOW), left(Why::TakenBack));
    // THE LIMIT: a mark made by a right leaves for as many newer notes BY A RIGHT as the room keeps. Then its
    // line is taken again from a peer that still gives it; and the delete, given again, takes it back again.
    for at in 80..=83u64 {
        let other = delete(&carol, THEN + at * S, [at as u8; 16]);
        assert_eq!(device.note(&other, &admin, History, NOW), (KEPT, false));
    }
    assert_eq!(
        marks(&device),
        [(60, a), (74, m), (75, m), (76, m), (80, c), (81, c), (82, c), (83, c)]
    );
    assert_eq!(device.line(&gone, &reads(&alice, 0), History, NOW), (KEPT, false));
    assert_eq!(device.shown(NOW), [1, 2, 3]);
    assert_eq!(device.note(&taken_back, &admin, History, NOW), (KEPT, false));
    assert_eq!(device.shown(NOW), [1, 2]);
}

/// THE CASE THAT WAS FOUND. An administrator took back thirty lines, and
/// a device that came later holds those deletes as marks. A member that
/// is asked in a round answers every ask with 65 deletes of its own, of
/// lines that never were, for as long as the round asks it: 93 answers,
/// 6,045 notes. The first 64 fill the members' set; every one after
/// them is older than all that set holds and is left: NONE PUTS ANOTHER
/// OUT, and none an administrator's mark. Every mark of the
/// administrator stands, and each line it took back is still refused. (Once the marks were one set, and such answers put
/// every other mark out: the lines came back from any peer that still
/// gave them.)
#[test]
fn a_member_that_answers_a_round_with_made_up_deletes_puts_out_no_administrators_mark() {
    let (alice, mallory, carol) = (who(1), who(2), who(3));
    let admin = reads(&carol, RIGHT_DELETE);
    let mut device = Device::new(64, false);
    let removed: Vec<RoomLine> = (1..=30u16)
        .map(|n| line(&alice, n, THEN + n as u64 * S, &[]))
        .collect();
    for (n, line) in removed.iter().enumerate() {
        let gone = delete(&carol, THEN + (100 + n as u64) * S, id(line));
        assert_eq!(device.note(&gone, &admin, History, NOW), (KEPT, false));
    }
    // The notes of an answer are a second apart, as fast as their writer's rate allows by their dates, the
    // newest just under where the ask ends.
    let mut next = device.room.ask_notes(1);
    let mut answers = 0;
    while let Some(ask) = next.take().filter(|_| answers < 200) {
        let before = ask.range.unwrap().before.at_ms.min(NOW);
        let notes = (1..=MAX_ANSWER_NOTES as u64)
            .map(|n| made_up(&mallory, before - n * S, 0, true))
            .collect();
        let answer = RoomAnswer {
            notes,
            whole: false,
            ..nothing(false)
        };
        next = device.noted(&ask, &answer, 0).1;
        answers += 1;
    }
    assert_eq!((answers, device.count("mark")), (93, 64 + 30));
    for line in &removed {
        assert_eq!(device.line(line, &reads(&alice, 0), History, NOW), left(Why::TakenBack));
    }
}

/// A MEMBER'S OWN DELETES THAT COME IN AN ANSWER ARE HELD TO ITS RATE BY
/// THEIR OWN DATES, as its lines are and counted with them. Live each
/// costs its writer its rate as it arrives; in an answer they arrive
/// when their giver likes, freshly signed, and no clock holds them. So
/// of one writer no more stand in a stretch of time than it could have
/// written there.
#[test]
fn a_members_own_deletes_in_an_answer_are_held_to_its_rate_by_their_dates() {
    let (mallory, carol) = (who(2), who(3));
    let count = |took: &[Outcome], what: Outcome| took.iter().filter(|became| **became == what).count();
    let answered = |notes: Vec<RoomNote>| {
        let mut device = Device::new(128, false);
        let ask = device.room.ask_notes(1).unwrap();
        let full = RoomAnswer {
            notes,
            whole: false,
            ..nothing(false)
        };
        let took = device.noted(&ask, &full, 0).0;
        (device, took)
    };
    let each = |note: &dyn Fn(u64) -> RoomNote| (1..=MAX_ANSWER_NOTES as u64).map(note).collect::<Vec<RoomNote>>();
    // AN ANSWER'S WORTH, a millisecond apart: ten are a burst, and no more stand in that stretch.
    let (mut device, took) = answered(each(&|n| made_up(&mallory, NOW - n, 0, true)));
    assert_eq!(
        (
            count(&took, KEPT),
            count(&took, Outcome::Left(Why::PastRate)),
            device.count("mark")
        ),
        (10, 55, 10)
    );
    // A LINE of that writer dated in the same stretch counts with them: it is past the rate too.
    let dense = line(&mallory, 1, NOW - 30, &[]);
    assert_eq!(
        device.line(&dense, &reads(&mallory, 0), History, NOW),
        left(Why::PastRate)
    );
    // A SECOND APART, as its rate allows, all 65 are taken.
    let (_, took) = answered(each(&|n| made_up(&mallory, NOW - n * S, 0, true)));
    assert_eq!(count(&took, KEPT), MAX_ANSWER_NOTES);
    // NOTES BY A RIGHT are not counted so: 65 of an administrator's, a millisecond apart, are all kept.
    let (_, took) = answered(each(&|n| delete(&carol, NOW - n, [n as u8; 16])));
    assert_eq!(count(&took, KEPT), MAX_ANSWER_NOTES);
}

/// The note that `who` signs of what the value says a note written here
/// carries.
fn noted(who: &Who, noting: &Noting) -> RoomNote {
    let note = RoomNoteSigned {
        room: lobby().clone(),
        author: who.account,
        author_version: who.version,
        at_ms: noting.at_ms,
        tick: noting.tick,
        what: noting.what.clone(),
    };
    sign_room_note(&who.id, note).unwrap()
}

/// A NOTE WRITTEN ON THIS DEVICE is dated by its clock, AND A DELETE
/// NEVER BEFORE THE LINE IT NAMES: a line may be dated ahead of an honest
/// clock by the judge's window, and a delete dated before its line takes
/// back nothing, on any device, with no word to its writer. A PIN stands
/// after the pin that holds. And a delete of the writer's own line shows
/// it to be the writer's.
#[test]
fn a_delete_written_here_is_dated_no_earlier_than_its_line_and_a_pin_after_the_pin_that_holds() {
    let (alice, carol) = (who(1), who(3));
    let admin = reads(&carol, RIGHT_DELETE | RIGHT_PIN);
    let mut device = Device::new(8, false);
    // Three lines of alice: one written a minute ago; one dated a minute and a half AHEAD of this device's
    // clock (her clock runs ahead), and one more of that millisecond with a counter.
    let old = line(&alice, 1, NOW - 60 * S, &[]);
    let ahead = line(&alice, 2, NOW + 90 * S, &[]);
    let counted = RoomLineSigned {
        tick: 3,
        ..line(&alice, 3, NOW + 90 * S, &[]).line
    };
    let counted = sign_room_line(&alice.id, counted).unwrap();
    assert_eq!(device.line(&old, &reads(&alice, 0), History, NOW), (KEPT, false));
    for line in [&ahead, &counted] {
        assert_eq!(device.line(line, &reads(&alice, 0), Live, NOW), (KEPT, true));
    }
    let by_right = |id: Id| RoomNoteWhat::Delete(RoomDelete { id, signed: None });
    let carries = |now: u64, who: &Who, line: Id| {
        let noting = device.room.to_delete(now, who.account, line);
        ((noting.at_ms, noting.tick), noting.what)
    };
    // BY THE CLOCK, of a line dated before it; of a line that is not held; and when the clock has passed the
    // line that was ahead.
    assert_eq!(carries(NOW, &carol, id(&old)), ((NOW, 0), by_right(id(&old))));
    assert_eq!(carries(NOW, &carol, [7; 16]), ((NOW, 0), by_right([7; 16])));
    assert_eq!(carries(NOW + 91 * S, &carol, id(&ahead)), ((NOW + 91 * S, 0), by_right(id(&ahead))));
    // THE LINE'S OWN TIME, of a line dated after the clock: its millisecond, and its counter.
    assert_eq!(carries(NOW, &carol, id(&ahead)), ((NOW + 90 * S, 0), by_right(id(&ahead))));
    assert_eq!(carries(NOW, &carol, id(&counted)), ((NOW + 90 * S, 3), by_right(id(&counted))));
    // THE WRITER'S OWN LINE: the note says who signed it. Of another's line it says nothing of that.
    let own = RoomNoteWhat::Delete(RoomDelete {
        id: id(&old),
        signed: Some(room_line_signed(&old.line).unwrap()),
    });
    assert_eq!(carries(NOW, &alice, id(&old)), ((NOW, 0), own));
    // THROUGH THE DOOR. Dated by the clock, a delete of the line that is ahead does nothing; as the value
    // says to date it, it takes the line back.
    let by_clock = delete(&carol, NOW, id(&ahead));
    assert_eq!(device.note(&by_clock, &admin, Live, NOW), left(Why::BeforeItsLine));
    for line in [&ahead, &counted] {
        let note = noted(&carol, &device.room.to_delete(NOW, carol.account, id(line)));
        assert_eq!(device.note(&note, &admin, Live, NOW), (KEPT, true));
    }
    assert_eq!(device.shown(NOW + 100 * S), [1]);
    let own = noted(&alice, &device.room.to_delete(NOW, alice.account, id(&old)));
    assert_eq!(device.note(&own, &reads(&alice, 0), Live, NOW), (KEPT, true));
    assert!(device.shown(NOW).is_empty());

    // THE PIN. With no pin held: the clock's time.
    let says = |device: &Device, now: u64, message: Id| {
        let noting = device.room.to_pin(now, Some(message));
        ((noting.at_ms, noting.tick), noting.what)
    };
    let (x, y) = ([1; 16], [2; 16]);
    assert_eq!(says(&device, NOW, x), ((NOW, 0), RoomNoteWhat::Pin(Some(x))));
    // A pin note is held that is dated a minute ahead of this device's clock. Dated by the clock, a pin
    // written here is older than it and does nothing; as the value says to date it, it holds.
    let held = pin(&carol, NOW + 60 * S, Some(x));
    assert_eq!(device.note(&held, &admin, Live, NOW), (KEPT, true));
    assert_eq!(device.note(&pin(&carol, NOW, Some(y)), &admin, Live, NOW), left(Why::Older));
    assert_eq!(says(&device, NOW, y), ((NOW + 60 * S, 1), RoomNoteWhat::Pin(Some(y))));
    let newer = noted(&carol, &device.room.to_pin(NOW, Some(y)));
    assert_eq!(device.note(&newer, &admin, Live, NOW), (KEPT, true));
    assert_eq!(device.pinned(NOW).map(|(id, _)| id), Some(y));
    // At the very time of the pin that holds: after it too. When the clock has passed it: the clock's time.
    assert_eq!(says(&device, NOW + 60 * S, x).0, (NOW + 60 * S, 2));
    assert_eq!(says(&device, NOW + 61 * S, x), ((NOW + 61 * S, 0), RoomNoteWhat::Pin(Some(x))));
}

// ----------------------------------- what the chain's log does not reach

/// The chain keeps a bounded log of a room's changes, and a record is
/// judged by what stood at its own date. A record dated before the log
/// reaches could not be checked: it is refused as history, for good,
/// and never by a guess. And since a note is never dated before the
/// line it speaks of, a delete that could not be checked never leaves
/// its line showing: the line could not be checked either.
#[test]
fn what_is_dated_before_the_chains_log_reaches_is_refused_as_history() {
    let (alice, carol) = (who(1), who(3));
    let lines: Vec<RoomLine> = (1..=3).map(|n| line(&alice, n, THEN + n as u64 * S, &[])).collect();
    // An administrator took the second line back half a second after it was written.
    let taken_back = delete(&carol, THEN + 2 * S + 500, id(&lines[1]));
    // One peer took the delete; another never did, and still gives the line.
    let mut peer = Device::new(64, true);
    let mut stale = Device::new(64, true);
    for line in &lines {
        peer.line(line, &reads(&alice, 0), History, NOW);
        stale.line(line, &reads(&alice, 0), History, NOW);
    }
    peer.note(&taken_back, &reads(&carol, RIGHT_DELETE), History, NOW);
    assert_eq!((peer.shown(NOW), stale.shown(NOW)), (vec![1, 3], vec![1, 2, 3]));
    // What the asker's caller read of the chain: the log reaches back to `reach`.
    let known = |author: Account| match author == carol.account {
        true => reads(&carol, RIGHT_DELETE),
        false => reads(&alice, 0),
    };
    let comes = |reach: u64, beyond: fn() -> Reads| {
        let mut asker = Device::new(64, false);
        let ask = asker.room.ask(2, NOW, 10).unwrap();
        let mut became: Vec<(u64, Outcome)> = vec![];
        for (from, peer) in [&peer, &stale].into_iter().enumerate() {
            let answer = peer.room.answer(&ask, 1, NOW, WAIT).unwrap();
            let read = |author: Account, _version: u32, at_ms: u64, _block: u32| match at_ms < reach {
                true => beyond(),
                false => Reads::Writer(known(author)),
            };
            let took = asker.room.take_answer(&ask, &answer, from as u32, NOW, told(read));
            became.extend(answer.notes.iter().map(|note| note.note.at_ms).zip(took.notes.clone()));
            became.extend(answer.lines.iter().map(|line| line.line.at_ms).zip(took.lines.clone()));
            asker.write(took.writes);
        }
        (asker.shown(NOW), asker.room.earlier(2, NOW, WAIT), became, reach)
    };
    // Everything dated before the reach, and nothing else, could not be checked.
    let unchecked = |(_, _, became, reach): &(Vec<u16>, Earlier, Vec<(u64, Outcome)>, u64)| {
        became
            .iter()
            .all(|(at_ms, what)| (*at_ms < *reach) == (*what == Outcome::Left(Why::Unchecked)))
    };
    // THE LOG REACHES BACK TO A TIME AFTER THE DELETE: the delete could not be checked, and its line, dated
    // no later, could not be either. The second line does not show, though a peer gave it.
    let after = comes(THEN + 2 * S + 700, || Reads::BeyondReach);
    assert!(unchecked(&after), "{after:?}");
    // (The answers are counted, as answers that are done with: one gave a line, so there may be more.)
    assert_eq!((&after.0, after.1), (&vec![3], Earlier::More));
    // THE LOG REACHES BACK TO A TIME BETWEEN THE LINE AND ITS DELETE: the delete is believed, the line could
    // not be checked. It does not show.
    let between = comes(THEN + 2 * S + 200, || Reads::BeyondReach);
    assert!(unchecked(&between), "{between:?}");
    assert_eq!(between.0, [3]);
    // THE LOG REACHES ALL OF IT: the line is taken from the peer that gives it, and the delete takes it back.
    let all = comes(0, || Reads::BeyondReach);
    assert_eq!((&all.0, unchecked(&all)), (&vec![1, 3], true));
    // NOT "NOTHING IS KNOWN YET": of a writer the caller has yet to read of, the answers wait and the
    // request stays open; what could not be checked is refused and done with.
    let waiting = comes(THEN + 2 * S + 700, || Reads::NotYet);
    assert_eq!((&waiting.0, waiting.1), (&vec![3], Earlier::Arriving));
}

/// WHAT LIES BELOW AND COULD NOT BE CHECKED. The floor comes down to the
/// lowest line that was taken; under it a peer gives lines dated before
/// the chain's log of the room reaches. The page is told so in a word of
/// its own, nothing is kept for them, and that peer is asked no lower:
/// what lies under a line that could not be checked could not be checked
/// either.
#[test]
fn where_what_lies_below_could_not_be_checked_the_page_is_told_so_and_the_peer_is_asked_no_lower() {
    let (alice, mallory) = (who(1), who(4));
    let at = |n: u16| THEN + n as u64 * S;
    // The log reaches back to a time between the third line and the fourth.
    let reach = at(3) + 500;
    let gone = Writer {
        standing: Standing {
            member: false,
            ..reads(&mallory, 0).standing
        },
        ..reads(&mallory, 0)
    };
    let read = |author: Account, _version: u32, at_ms: u64, _block: u32| match at_ms < reach {
        true => Reads::BeyondReach,
        false if author == mallory.account => Reads::Writer(gone.clone()),
        false => Reads::Writer(reads(&alice, 0)),
    };
    let unchecked = Outcome::Left(Why::Unchecked);
    let k = |made: &[RoomLine], n: usize| key(&made[n - 1]);
    // SIX LINES OF ONE MEMBER, a second apart. The peer made the room and holds them all.
    let made: Vec<RoomLine> = (1..=6).map(|n| line(&alice, n, at(n), &[])).collect();
    let mut peer = Device::new(64, true);
    for line in &made {
        peer.line(line, &reads(&alice, 0), History, NOW);
    }
    assert_eq!(peer.room.earlier(0, NOW, WAIT), Earlier::Start);
    let mut asker = Device::new(64, false);
    let first = asker.room.ask(1, NOW, 10).unwrap();
    let answer = peer.room.answer(&first, 0, NOW, WAIT).unwrap();
    // (The peer says that the room starts with what it gave, which is true of it.)
    assert!(answer.start && answer.lines.len() == 6);
    let took = asker.room.take_answer(&first, &answer, 0, NOW, told(read));
    asker.write(took.writes);
    // Lines 6, 5 and 4 are taken, and the floor is at line 4. The three under them could not be checked,
    // and THE PEER IS ASKED NO LOWER, though the lowest line it gave is not held.
    assert_eq!(took.lines, [vec![KEPT; 3], vec![unchecked; 3]].concat());
    assert_eq!((took.more, asker.head().floor), (None, Some(k(&made, 4))));
    // The floor came down, so what lies below it is asked once more, of every peer.
    assert_eq!(asker.room.earlier(1, NOW, WAIT), Earlier::More);
    let below = asker.room.ask(1, NOW, 10).unwrap();
    assert_eq!(below, asks(&[], Some((None, k(&made, 4))), 10));
    let answer = peer.room.answer(&below, 0, NOW, WAIT).unwrap();
    let rows = asker.stored();
    let took = asker.room.take_answer(&below, &answer, 0, NOW, told(read));
    assert_eq!((&took.lines, &took.more), (&vec![unchecked; 3], &None));
    asker.write(took.writes);
    // NOTHING IS KEPT OF IT, the floor stands, and THE PAGE IS TOLD IN A WORD OF ITS OWN: not that the room
    // starts here (its peer said so), and not that nothing was given.
    assert_eq!((asker.stored(), asker.shown(NOW)), (rows, vec![4, 5, 6]));
    assert_eq!(asker.room.earlier(1, NOW, WAIT), Earlier::Unchecked);
    assert_eq!(asker.room.ask(1, NOW, 10), None);
    // A PEER THAT COMES is asked once, like any other, and it alone: it may have what can be checked.
    let came = asker.room.peer_came(1, NOW, 10);
    assert_eq!(came.last(), Some(&below));
    assert_eq!(asker.room.earlier(2, NOW, WAIT), Earlier::Arriving);
    assert_eq!(asker.room.ask(2, NOW, 10), None);

    // FOLLOWED DOWN TO IT. Lines 4 and 5 are of a writer that has left the room since: the judge drops
    // them, and the peer that gave them is asked for what lies under them, by itself. What it gives there
    // could not be checked: it is asked no lower, and the page is told the same word.
    let mut made = made;
    for n in [4, 5] {
        made[n - 1] = line(&mallory, n as u16, at(n as u16), &[]);
    }
    let mut peer = Device::new(64, true);
    for line in &made {
        let by = if line.line.author == mallory.account { &mallory } else { &alice };
        peer.line(line, &reads(by, 0), History, NOW);
    }
    let mut asker = Device::new(64, false);
    let round = |asker: &mut Device, ask: &RoomAsk| {
        let answer = peer.room.answer(ask, 0, NOW, WAIT).unwrap();
        let took = asker.room.take_answer(ask, &answer, 0, NOW, told(read));
        asker.write(took.writes);
        (took.lines, took.more)
    };
    let not_member = Outcome::Dropped(Dropped::NotMember);
    // Two lines an answer. The first: line 6 is taken and line 5 dropped; the peer is asked under line 5.
    let first = asker.room.ask(1, NOW, 2).unwrap();
    let under = |n: usize| Some(asks(&[], Some((None, k(&made, n))), 2));
    assert_eq!(round(&mut asker, &first), (vec![KEPT, not_member], under(5)));
    // It is followed down by itself, and is not sent the request for what lies below the floor beside: that
    // waits for it, and nothing else is asked.
    assert_eq!(asker.room.ask(1, NOW, 2), None);
    assert_eq!(asker.room.earlier(1, NOW, WAIT), Earlier::Arriving);
    // Under line 5: line 4, dropped, and line 3, which could not be checked. It is asked no lower, and is
    // now counted for the request as a peer that gave what could not be checked.
    assert_eq!(round(&mut asker, &under(5).unwrap()), (vec![not_member, unchecked], None));
    assert_eq!(asker.room.earlier(1, NOW, WAIT), Earlier::Unchecked);
    assert_eq!((asker.shown(NOW), asker.head().floor), (vec![6], Some(k(&made, 6))));
    assert_eq!(asker.room.ask(1, NOW, 2), None);
}

// --------------------------------------------------------------- the work

/// A room that asks for work: the holder hands the judge the work that
/// the caller read for the line, and an answer's line is read BY THE
/// BLOCK THAT LINE NAMES. A line without the work is dropped: it is not
/// held, and it is not shown.
#[test]
fn a_room_that_asks_for_work_holds_no_line_without_it_and_reads_each_line_by_its_own_block() {
    const EFFORT: u32 = 4;
    let alice = who(1);
    let block = |n: u32| Start {
        block: n,
        id: [n as u8; 32],
        made_ms: THEN - 2 * S,
    };
    let found = |text: &str, at_ms: u64, start: Start| {
        let named = RoomWork {
            block: start.block,
            nonce: 0,
        };
        let mut line = worked(&alice, text, at_ms, named).line;
        let of = chat_core::clear::room_line_work_of(&line).unwrap();
        line.work.nonce = Work::new(&start.id).find(&of, EFFORT, 0, 4096).unwrap();
        sign_room_line(&alice.id, line).unwrap()
    };
    // Two lines worked from two blocks, and one with no work.
    let lines = [
        found("one", THEN + S, block(40)),
        found("two", THEN + 2 * S, block(41)),
        worked(&alice, "none", THEN + 3 * S, RoomWork::default()),
    ];
    // What the caller reads where the room asks for work: of a line, the
    // block it names, if the chain has it.
    let asks = |named: u32| Writer {
        work: WorkAsked {
            effort: EFFORT,
            start: [40, 41].contains(&named).then(|| block(named)),
        },
        ..reads(&alice, 0)
    };
    let mut device = Device::new(64, false);
    assert_eq!(device.line(&lines[0], &asks(40), History, NOW), (KEPT, false));
    // Handed another block than the line names: no work. Handed its own: kept.
    assert_eq!(device.line(&lines[1], &asks(40), History, NOW), dropped(Dropped::NoWork));
    assert_eq!(device.line(&lines[1], &asks(41), History, NOW), (KEPT, false));
    assert_eq!(device.line(&lines[2], &asks(0), History, NOW), dropped(Dropped::NoWork));
    assert_eq!(device.count("line"), 2);
    // AN ANSWER. A peer that took all three when the room asked for none
    // gives them; each is read by the block it names.
    let mut peer = Device::new(64, true);
    for line in &lines {
        assert_eq!(peer.line(line, &reads(&alice, 0), History, NOW), (KEPT, false));
    }
    let mut asker = Device::new(64, false);
    let ask = asker.room.ask(1, NOW, 10).unwrap();
    let answer = peer.room.answer(&ask, 1, NOW, WAIT).unwrap();
    let read = |_: Account, _: u32, _: u64, named: u32| Some(asks(named));
    let took = asker.room.take_answer(&ask, &answer, 0, NOW, told(read));
    let mut became: Vec<(String, Outcome)> = answer
        .lines
        .iter()
        .map(|line| line.line.text.to_string())
        .zip(took.lines.clone())
        .collect();
    became.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(
        became,
        [
            ("none".to_string(), Outcome::Dropped(Dropped::NoWork)),
            ("one".to_string(), KEPT),
            ("two".to_string(), KEPT),
        ]
    );
}

// ------------------------------------------ history and its writer's rate

/// A PEER THAT FILLS A GAP WITH ONE MEMBER'S LINES. A device holds a full
/// room. A member writes one live line that names an id that never was,
/// which makes a gap under it, and a peer answers every ask for that gap
/// with 64 lines the member signed a moment ago, dated inside it. (Once
/// each such line was taken, at no rate, and put out the device's oldest:
/// 32 answers, and nothing was left of the room.) History is held to its
/// writer's rate by the lines' own dates: of the member's lines only as
/// many stand in the gap as it could have written there live.
#[test]
fn a_peer_that_fills_a_gap_with_one_members_lines_puts_out_no_more_than_its_rate_allows() {
    const KEEP: u16 = 2000;
    let mallory = who(2);
    let writers = [who(1), who(4), who(5), who(6)];
    let mut device = Device::new(KEEP as u32, false);
    // L1 to L2000, a second apart, the last a second ago: heard live, as they were written.
    for n in 1..=KEEP {
        let at = NOW - (KEEP + 1 - n) as u64 * S;
        let by = &writers[n as usize % writers.len()];
        assert_eq!(device.line(&line(by, n, at, &[]), &reads(by, 0), Live, at), (KEPT, true));
    }
    // X: one live line that names what never was. (The device was full: L1 left for it.)
    let x = line(&mallory, 9000, NOW, &[[9; 16]]);
    assert_eq!(device.line(&x, &reads(&mallory, 0), Live, NOW), (KEPT, true));
    // THE ANSWERS: to each ask 64 lines signed for the occasion, dated inside the stretch asked, for as long
    // as the device asks, up to 32 times.
    let (mut n, mut answers, mut kept) = (10_000u16, 0, 0);
    let mut next = device.room.ask(1, NOW, 64);
    while let Some(ask) = next.take().filter(|_| answers < 32) {
        let from = ask.range.unwrap().after.unwrap().at_ms;
        let lines: Vec<RoomLine> = (1..=64)
            .map(|k| {
                n += 1;
                line(&mallory, n, from + k, &[])
            })
            .collect();
        let answer = RoomAnswer {
            lines,
            whole: false,
            ..nothing(false)
        };
        let (_, took) = device.answer(&ask, &answer, 0);
        assert!(took.iter().all(|what| [KEPT, Outcome::Left(Why::PastRate)].contains(what)), "{took:?}");
        kept += took.iter().filter(|what| **what == KEPT).count();
        answers += 1;
        next = device.room.ask(1, NOW, 64);
    }
    // In the second before X the member could have written nine lines beside X: nine were taken, the first
    // nine of the first answer, and nine of the room's lines left for them. Everything else stands. And the
    // second answer brought nothing, so the gap was passed over: nothing more was asked.
    assert_eq!((kept, answers), (9, 2));
    let stands: Vec<u16> = (11..=KEEP).chain(10_001..=10_009).chain([9000]).collect();
    assert_eq!(device.shown(NOW), stands);
}

/// AN HONEST MEMBER LOSES NOTHING BY IT. A burst and then a line each
/// interval, written at the rate's very edge, are all taken as history
/// by a device that comes later, in whatever order they are given. AFTER
/// THE INTERVAL IS MADE LONGER a device that comes later is given of
/// those lines only as many as the new interval allows.
#[test]
fn an_honest_members_burst_and_steady_lines_are_all_taken_as_history() {
    let alice = who(1);
    let mut there = Device::new(256, true);
    // Ten in one instant; an eleventh in that instant is too fast; then one each second for a minute.
    let mut made: Vec<RoomLine> = (1..=10).map(|n| there.writes(&alice, n, THEN)).collect();
    let over = written(&alice, 999, &there.room.to_write(THEN), RoomLineSigned::default());
    assert_eq!(there.line(&over, &reads(&alice, 0), Live, THEN), dropped(Dropped::TooFast));
    for k in 1..=60u16 {
        made.push(there.writes(&alice, 10 + k, THEN + k as u64 * S));
    }
    let all = there.page(NOW);
    assert_eq!(all.len(), 70);
    // A newcomer asks page by page, and is given the newest first: it reads them all.
    for most in [64, 7] {
        let mut newcomer = Device::new(256, false);
        newcomer.asks_out(&there, most);
        assert_eq!(newcomer.page(NOW), all, "{most}");
    }
    // Handed in one by one, the oldest first, and every second one first: all are taken.
    let evens = made.iter().step_by(2).chain(made.iter().skip(1).step_by(2));
    for order in [made.iter().collect::<Vec<_>>(), evens.collect()] {
        let mut device = Device::new(256, false);
        for line in order {
            assert_eq!(device.line(line, &reads(&alice, 0), History, NOW), (KEPT, false));
        }
        assert_eq!(device.page(NOW), all);
    }
    // THE INTERVAL IS A MINUTE NOW. Of 70 lines written within a minute, a burst and one more stand.
    let slowly = |_: Account, _: u32, _: u64, _: u32| {
        Some(Writer {
            every_ms: 60 * S,
            ..reads(&who(1), 0)
        })
    };
    let mut late = Device::new(256, false);
    let mut next: Vec<RoomAsk> = late.room.ask(1, NOW, 64).into_iter().collect();
    let (mut left, mut named, mut answers) = (0, 0, 0);
    while let Some(ask) = next.pop() {
        let answer = there.room.answer(&ask, 0, NOW, WAIT).unwrap();
        let took = late.room.take_answer(&ask, &answer, 0, NOW, told(slowly));
        let past = took.lines.iter().filter(|what| **what == Outcome::Left(Why::PastRate)).count();
        match ask.range {
            Some(_) => left += past,
            None => named += past,
        }
        late.write(took.writes);
        answers += 1;
        assert!(answers < 100, "{ask:?}");
        next.extend(late.room.ask(1, NOW, 64));
        next.extend(took.more);
    }
    // EACH OF THE OTHER 59 WAS LEFT ONCE IN ITS TURN, and two of them once more, asked for by their ids: the
    // lines that were taken name them. Four answers: the first of 64 lines, of which eleven are taken; the six
    // lines under those 64, to the peer's own ask from under the lowest line it gave; nothing under them; and
    // the two by their ids.
    assert_eq!(late.page(NOW).len(), 11);
    assert_eq!((left, named, answers), (59, 2, 4));
}

/// THE SECOND GUARD: of one peer no more lines are taken, between two of
/// its comings, than the device keeps. What it gives after that is left,
/// whoever wrote it; another peer's lines are taken; and when the peer
/// comes again, its lines are. THE COUNT IS EACH PEER'S OWN: one peer's
/// coming gives no other peer its lines back.
#[test]
fn no_more_lines_are_taken_from_one_peer_between_two_of_its_comings_than_the_device_keeps() {
    let alice = who(1);
    let made: BTreeMap<u16, RoomLine> = (11..=36u16)
        .map(|n| (n, line(&alice, n, THEN + n as u64 * S, &[])))
        .collect();
    let gives = |lines: &[u16]| RoomAnswer {
        lines: lines.iter().map(|n| made[n].clone()).collect(),
        ..nothing(false)
    };
    let mut device = Device::new(8, false);
    let first = device.ask(2).unwrap();
    assert!(!device.room.spent(0));
    // Peer 0 answers the first ask with ten lines, the newest first: eight are taken, which is what the
    // device keeps, and the last two are older than all it holds now.
    let ten: Vec<u16> = (11..=20).rev().collect();
    let enough = Outcome::Left(Why::Enough);
    assert_eq!(
        device.answer(&first, &gives(&ten), 0).1,
        [vec![KEPT; 8], vec![Outcome::Left(Why::BeyondKept); 2]].concat()
    );
    assert_eq!(device.shown(NOW), (13..=20).collect::<Vec<u16>>());
    assert_eq!((device.room.spent(0), device.room.spent(1)), (true, false));
    // Both are asked for what was written since. Nothing of peer 0 is taken; peer 1's lines are, eight of
    // them, which is as many as the device keeps: now it has given its count too.
    let since = device.room.ask_newer(2, 10).unwrap();
    assert_eq!(device.answer(&since, &gives(&[21]), 0).1, [enough]);
    let eight: Vec<u16> = (21..=28).rev().collect();
    assert_eq!(device.answer(&since, &gives(&eight), 1).1, vec![KEPT; 8]);
    assert_eq!(device.shown(NOW), (21..=28).collect::<Vec<u16>>());
    assert_eq!((device.room.spent(0), device.room.spent(1)), (true, true));
    // A peer with no number that is asked is spent from the first, and nothing of an answer of its is taken.
    assert!(device.room.spent(ROOM_ASK_PEERS));
    let not_asked = Outcome::Left(Why::NotAsked);
    assert_eq!(device.answer(&since, &gives(&[29]), ROOM_ASK_PEERS).1, [not_asked]);
    // PEER 0 COMES AGAIN: its lines are taken again, as many as the device keeps. PEER 1 DID NOT COME: it
    // has given its count as before.
    let since = device.room.peer_came(0, NOW, 10).remove(1);
    assert_eq!((device.room.spent(0), device.room.spent(1)), (false, true));
    let eight: Vec<u16> = (29..=36).rev().collect();
    assert_eq!(device.answer(&since, &gives(&eight), 0).1, vec![KEPT; 8]);
    assert_eq!(device.shown(NOW), (29..=36).collect::<Vec<u16>>());
    assert_eq!((device.room.spent(0), device.room.spent(1)), (true, true));
}

// --------------------------------- lines the judge refuses for good

/// What the caller reads once who(2) is a member no longer.
fn after_leaving(author: Account, _version: u32, _at_ms: u64, _block: u32) -> Option<Writer> {
    let n = (author - 1000) as u8;
    let mut by = reads(&who(n), 0);
    by.standing.member = n != 2;
    Some(by)
}

impl Device {
    /// Asks peer 0 of `peers`, a device, until nothing is left to ask, and follows what each answer says to ask
    /// that peer next. `writer`: what the caller reads. How many answers it took.
    fn asks_down(
        &mut self,
        peer: &Device,
        peers: u32,
        writer: fn(Account, u32, u64, u32) -> Option<Writer>,
    ) -> usize {
        let mut answers = 0;
        let mut asks: Vec<RoomAsk> = self.room.ask(peers, NOW, 64).into_iter().collect();
        while let Some(ask) = asks.pop() {
            let answer = peer.room.answer(&ask, peers, NOW, WAIT).unwrap();
            let took = self.room.take_answer(&ask, &answer, 0, NOW, told(writer));
            self.write(took.writes);
            answers += 1;
            assert!(answers < 200, "{ask:?}");
            asks.extend(self.room.ask(peers, NOW, 64));
            asks.extend(took.more);
        }
        answers
    }
}

/// A device that was there: lines 1 to 20 of alice, then TEN LONG LINES
/// of who(2), written at once while it was a member, then lines 31 to
/// 43 of alice. One answer holds seven such lines and nothing else.
fn behind_a_wall() -> Device {
    walled(1..=20, &[])
}

/// Line `n` of the wall, 21 to 30: its counter tells it apart.
fn of_the_wall(n: u16) -> RoomLine {
    let mallory = who(2);
    let mut wall = texted(&mallory, n, THEN + 21 * S, 0, &"w".repeat(MAX_ROOM_TEXT)).line;
    wall.tick = n;
    sign_room_line(&mallory.id, wall).unwrap()
}

/// Line `n` of those under the wall, of which `last` is the newest: a
/// second apart, the newest a second before the wall.
fn under_the_wall(n: u16, last: u16) -> RoomLine {
    line(&who(1), n, THEN + 20 * S - (last - n) as u64 * S, &[])
}

/// The same with the lines numbered `under` below the wall, and with
/// line 31, the first above it, naming `names`.
fn walled(under: std::ops::RangeInclusive<u16>, names: &[Id]) -> Device {
    let (alice, mallory) = (who(1), who(2));
    let mut there = Device::new(256, true);
    let mut hears = |line: &RoomLine, by: &Who| {
        let at = line.line.at_ms;
        assert_eq!(there.line(line, &reads(by, 0), Live, at), (KEPT, true));
    };
    let last = *under.end();
    for n in under {
        hears(&under_the_wall(n, last), &alice);
    }
    for n in 21..=30u16 {
        hears(&of_the_wall(n), &mallory);
    }
    hears(&line(&alice, 31, THEN + 31 * S, names), &alice);
    for n in 32..=43u16 {
        hears(&line(&alice, n, THEN + n as u64 * S, &[]), &alice);
    }
    drop(hears);
    there
}

/// HISTORY DOES NOT STOP AT A RUN OF LINES THE JUDGE REFUSES. A member
/// writes ten long lines and leaves the room. Devices that were there
/// keep them and give them; a device that comes later refuses each. Seven
/// fill an answer. (Once the newcomer kept nothing of such an answer, its
/// floor stayed, and it asked no further: everything older could not be
/// read by anybody who came later.) The peer that gave them is asked for
/// what lies below the lowest it gave, and so on down; what comes stands
/// apart, and the page still says that something is missing there.
#[test]
fn a_newcomer_reads_what_lies_below_a_run_of_lines_whose_author_has_left() {
    let there = behind_a_wall();
    // One answer to an ask from the top of the wall holds seven of the ten and nothing else.
    let top = line(&who(1), 31, THEN + 31 * S, &[]);
    let wall = there.room.answer(&asks(&[], Some((None, key(&top))), 64), 1, NOW, WAIT).unwrap();
    assert_eq!((wall.lines.len(), wall.whole), (7, false));
    assert!(wall.lines.iter().all(|line| line.line.author == who(2).account));
    // THE NEWCOMER asks until nothing is left to ask.
    let mut nick = Device::new(256, false);
    let answers = nick.asks_down(&there, 1, after_leaving);
    // THREE ANSWERS, and no more: lines 43 to 31 with six of the wall; the wall's other four with lines 20 to
    // 1; and nothing under line 1. (That each line is given once is checked further down, with what a peer is
    // asked.)
    assert_eq!(answers, 3);
    // It reads everything but the ten lines, those below them too.
    let read: Vec<u16> = (1..=20).chain(31..=43).collect();
    assert_eq!(nick.shown(NOW), read);
    // The floor is where the lines came in their order, above the wall; what lies below stands apart, and the
    // page says that something is missing before line 31 and nowhere else.
    assert_eq!(nick.head().floor, Some(key(&top)));
    let gaps: Vec<u16> = nick
        .room
        .lines(NOW)
        .iter()
        .filter(|line| line.gap)
        .map(|line| line.text.parse().unwrap())
        .collect();
    assert_eq!(gaps, [31]);
    // The value made again from its rows shows the same.
    let again = HeldRoom::from_rows(lobby(), nick.stored()).unwrap();
    assert_eq!(again.lines(NOW), nick.room.lines(NOW));
}

/// ONE PEER THAT GIVES LINES NOBODY HOLDS AT A LOW PLACE HIDES NOTHING
/// THAT ANOTHER PEER HAS: it is followed down by itself, and the others
/// are asked from the floor.
#[test]
fn a_peer_that_answers_with_refused_lines_from_a_low_place_hides_nothing_another_peer_has() {
    let (alice, mallory) = (who(1), who(2));
    let mut there = Device::new(256, true);
    for n in 1..=40u16 {
        let at = THEN + n as u64 * S;
        assert_eq!(there.line(&line(&alice, n, at, &[]), &reads(&alice, 0), Live, at), (KEPT, true));
    }
    let mut nick = Device::new(256, false);
    let first = nick.room.ask(2, NOW, 10).unwrap();
    // Peer 0 answers the first ask with one line of an account that is no member, dated before everything.
    let junk = RoomAnswer {
        lines: vec![line(&mallory, 900, THEN - 3600 * S, &[])],
        ..nothing(false)
    };
    let took = nick.room.take_answer(&first, &junk, 0, NOW, told(after_leaving));
    assert_eq!(took.lines, [Outcome::Dropped(Dropped::NotMember)]);
    // It is asked for what lies below that line: an ask of its own.
    let lower = asks(&[], Some((None, key(&junk.lines[0]))), 10);
    assert_eq!(took.more, Some(lower.clone()));
    // Nothing moved: no floor, and the first ask is what everybody else is still asked.
    assert_eq!(nick.head().floor, None);
    // To its own ask it gives a true line, dated lower still. The line is taken, and it is asked on below
    // it. THE FLOOR DOES NOT MOVE FOR IT, though none stands yet: what lies above was asked of nobody.
    let low = line(&alice, 0, THEN - 3601 * S, &[]);
    let gave = RoomAnswer {
        lines: vec![low.clone()],
        ..nothing(false)
    };
    let took = nick.room.take_answer(&lower, &gave, 0, NOW, told(after_leaving));
    let lower = asks(&[], Some((None, key(&low))), 10);
    assert_eq!((took.lines, took.more), (vec![KEPT], Some(lower.clone())));
    nick.write(took.writes);
    assert_eq!(nick.head().floor, None);
    // Peer 1 answers the same first ask honestly, and is asked on from the floor: the newcomer reads all 40.
    let answer = there.room.answer(&first, 2, NOW, WAIT).unwrap();
    assert_eq!(nick.answer(&first, &answer, 1).1, vec![KEPT; 10]);
    let mut asked = 1;
    while let Some(ask) = nick.room.ask(2, NOW, 10) {
        let answer = there.room.answer(&ask, 2, NOW, WAIT).unwrap();
        nick.answer(&ask, &answer, 1);
        asked += 1;
        assert!(asked < 20);
    }
    assert_eq!(nick.shown(NOW), (0..=40).collect::<Vec<u16>>());
    // PEER 0'S OWN ASK IS OPEN STILL, and the page is told that something may yet come. It ends when
    // the peer gives nothing more for it: then the page is told that nothing earlier was given.
    assert_eq!(nick.room.earlier(2, NOW, WAIT), Earlier::Arriving);
    let took = nick.room.take_answer(&lower, &nothing(false), 0, NOW, told(after_leaving));
    assert_eq!((took.more, nick.room.earlier(2, NOW, WAIT)), (None, Earlier::None));
    // WITH THE EDGE SET NO PEER IS ASKED DOWN SO. A device that keeps four slots asks both peers. The
    // honest one answers first: ten lines, of which the device keeps four and drops the rest for its
    // bound. Then peer 0 gives its line from the low place to the same ask, which is open for it still:
    // the line is judged, and the peer is asked nothing below it, since nothing that old is taken.
    let mut small = Device::new(4, false);
    let first = small.room.ask(2, NOW, 10).unwrap();
    let answer = there.room.answer(&first, 2, NOW, WAIT).unwrap();
    small.answer(&first, &answer, 1);
    assert!(small.head().edge.is_some());
    let took = small.room.take_answer(&first, &junk, 0, NOW, told(after_leaving));
    assert_eq!((took.lines, took.more), (vec![Outcome::Dropped(Dropped::NotMember)], None));
    assert_eq!(small.room.ask(2, NOW, 10), None);
}

/// ONE ANSWER AN ASK, FOR A PEER'S OWN ASK FOR WHAT LIES LOWER TOO. While
/// its answer to such an ask waits for a writer the caller has not read,
/// nothing of another answer of that peer to it is judged; and once the
/// ask is over (an answer brought nothing to ask on from), nothing of
/// any answer to it is judged.
#[test]
fn a_peers_own_ask_for_what_lies_lower_takes_one_answer_while_it_waits_and_none_once_it_is_over() {
    let (alice, mallory, carol) = (who(1), who(2), who(3));
    let not_asked = Outcome::Left(Why::NotAsked);
    // What the caller has read: mallory is no member; of carol it has read only where the check says so.
    let carol_is = carol.account;
    let knows = |carol_too: bool| {
        told(move |author: Account, version: u32, at_ms: u64, block: u32| {
            after_leaving(author, version, at_ms, block).filter(|_| carol_too || author != carol_is)
        })
    };
    let one = |line: &RoomLine| RoomAnswer {
        lines: vec![line.clone()],
        ..nothing(false)
    };
    let mut nick = Device::new(256, false);
    let first = nick.room.ask(1, NOW, 10).unwrap();
    // THE DEVICE FOLLOWS PEER 0 DOWN ONE STEP. The peer answers the request with a line of an account that is
    // no member, dated two hours back: dropped, and the peer is asked for what lies below it, an ask of its own.
    let junk = line(&mallory, 900, THEN - 3600 * S, &[]);
    let took = nick.room.take_answer(&first, &one(&junk), 0, NOW, knows(false));
    let lower = asks(&[], Some((None, key(&junk))), 10);
    assert_eq!(
        (took.lines, took.more),
        (vec![Outcome::Dropped(Dropped::NotMember)], Some(lower.clone()))
    );
    nick.write(took.writes);
    // ANSWER A to that ask holds a line of carol, of whom the caller knows nothing yet: it waits.
    let a = one(&line(&carol, 30, THEN - 3601 * S, &[]));
    let took = nick.room.take_answer(&lower, &a, 0, NOW, knows(false));
    assert_eq!((took.lines, took.more), (vec![Outcome::Left(Why::UnknownWriter)], None));
    nick.write(took.writes);
    // ANSWER B, another of that peer to that ask, every line of which the device would take: nothing of it is
    // judged, whatever the caller has read by now, and nothing is written.
    let b = RoomAnswer {
        lines: vec![line(&alice, 21, THEN - 3602 * S, &[]), line(&alice, 20, THEN - 3603 * S, &[])],
        ..nothing(false)
    };
    let stored = nick.stored();
    for carol_too in [false, true] {
        let took = nick.room.take_answer(&lower, &b, 0, NOW, knows(carol_too));
        assert_eq!((took.lines, took.more), (vec![not_asked; 2], None), "{carol_too}");
        nick.write(took.writes);
    }
    assert!(nick.stored() == stored && nick.shown(NOW).is_empty());
    // A AGAIN, once the caller has read of carol: taken, and the peer is asked on below it.
    let took = nick.room.take_answer(&lower, &a, 0, NOW, knows(true));
    let lowest = asks(&[], Some((None, key(&a.lines[0]))), 10);
    assert_eq!((took.lines, took.more), (vec![KEPT], Some(lowest.clone())));
    nick.write(took.writes);
    assert_eq!(nick.shown(NOW), [30]);
    // THAT ASK IS ANSWERED WITH NOTHING: it brought nothing to ask on from, and is over.
    let took = nick.room.take_answer(&lowest, &nothing(false), 0, NOW, knows(true));
    assert_eq!((took.more, nick.room.earlier(1, NOW, WAIT)), (None, Earlier::None));
    nick.write(took.writes);
    // AN ANSWER TO IT ONCE IT IS OVER, every line of which the device would take: nothing of it is judged and
    // nothing is written. (Nor of an answer to the ask before it, which was counted.)
    let stored = nick.stored();
    for over in [&lowest, &lower] {
        let took = nick.room.take_answer(over, &b, 0, NOW, knows(true));
        assert_eq!((took.lines, took.more), (vec![not_asked; 2], None));
        nick.write(took.writes);
    }
    assert!(nick.stored() == stored && nick.shown(NOW) == [30]);
}

/// ONE ANSWER AN ASK WHILE IT WAITS, FOR EACH OTHER ASK THAT IS A PEER'S
/// OWN: for the lines written since, for the notes of a round, and for
/// what the peers before it were asked in vain. (For the request, the
/// case of that name; for an ask by ids, the case of the pinned
/// message; for a peer's own ask for what lies lower, the case before
/// this.)
#[test]
fn while_an_answer_waits_no_other_is_judged_for_the_lines_since_the_notes_and_what_was_asked_in_vain() {
    let (alice, carol) = (who(1), who(3));
    let not_asked = Outcome::Left(Why::NotAsked);
    let unknown = Outcome::Left(Why::UnknownWriter);
    let made = chain(9, &[]);
    // What the caller has read: of carol only where the check says so.
    let carol_is = carol.account;
    let knows = |carol_too: bool| {
        move |author: Account, version: u32, at_ms: u64, block: u32| {
            everyone(author, version, at_ms, block).filter(|_| carol_too || author != carol_is)
        }
    };
    let lines = |lines: &[&RoomLine]| RoomAnswer {
        lines: lines.iter().map(|line| (*line).clone()).collect(),
        ..nothing(false)
    };
    // ONE ASK, TRIED. Answer `a` holds one record, of carol, of whom the caller knows nothing yet: it waits.
    // Of `b`, another answer of that peer to that ask, every record of which the device would take, nothing
    // is judged, whatever the caller has read by now, and nothing is written. `a` again, with carol read, is
    // taken.
    let tried = |device: &mut Device, ask: &RoomAsk, from: u32, a: &RoomAnswer, b: &RoomAnswer, what: &str| {
        let all = |of: &RoomAnswer, outcome: &Outcome| {
            (vec![outcome.clone(); of.notes.len()], vec![outcome.clone(); of.lines.len()])
        };
        assert_eq!(a.notes.len() + a.lines.len(), 1, "{what}");
        assert_eq!(device.answer_read(ask, a, from, knows(false)), all(a, &unknown), "{what}");
        let stored = device.stored();
        for carol_too in [false, true] {
            let took = device.answer_read(ask, b, from, knows(carol_too));
            assert_eq!(took, all(b, &not_asked), "{what} {carol_too}");
        }
        assert!(device.stored() == stored, "{what}");
        assert_eq!(device.answer_read(ask, a, from, knows(true)), all(a, &KEPT), "{what}");
    };
    let mut device = Device::holding(16, false, &made, &[1, 2, 3, 4, 5, 6, 7, 8, 9]);
    // THE LINES WRITTEN SINCE.
    let since = device.room.ask_newer(1, 10).unwrap();
    let ten = line(&carol, 10, THEN + 10 * S, &[]);
    let eleven = line(&alice, 11, THEN + 11 * S, &[]);
    tried(&mut device, &since, 0, &lines(&[&ten]), &lines(&[&eleven]), "the lines since");
    assert_eq!(device.shown(NOW), [1, 2, 3, 4, 5, 6, 7, 8, 9, 10]);
    // THE NOTES OF A ROUND. (Alice takes back her own line 9: a note the device would take.)
    let notes = device.room.ask_notes(1).unwrap();
    let first = delete(&carol, THEN + 20 * S, [7; 16]);
    let second = own_delete(&alice, THEN + 21 * S, &made[&9]);
    tried(&mut device, &notes, 0, &noting(&[&first]), &noting(&[&second]), "the notes");
    assert_eq!(device.shown(NOW), [1, 2, 3, 4, 5, 6, 7, 8, 9, 10]);
    // WHAT THE PEERS BEFORE IT WERE ASKED IN VAIN. A line names one of carol's that the device does not hold;
    // the one peer there is asked for it and brings nothing; then peer 1 comes, and is asked for it by an ask
    // of its own. Its other answer holds that very line and one more that stands in the place asked.
    let lost = line(&carol, 50, THEN + 9 * S + 300, &[]);
    let beside = line(&alice, 51, THEN + 11 * S, &[]);
    let names = line(&alice, 12, THEN + 12 * S, &[id(&ten), id(&lost)]);
    let mut device = Device::holding(16, false, &made, &[1, 2, 3, 4, 5, 6, 7, 8, 9]);
    device.line(&ten, &reads(&carol, 0), History, NOW);
    device.line(&names, &reads(&alice, 0), History, NOW);
    let gap = asks(&[id(&lost)], Some((Some(key(&ten)), key(&names))), 10);
    assert_eq!(device.ask(1), Some(gap.clone()));
    assert_eq!(device.answer(&gap, &nothing(false), 0), (vec![], vec![]));
    let came = device.room.peer_came(1, NOW, 10);
    assert_eq!(came.last(), Some(&gap));
    tried(&mut device, &gap, 1, &lines(&[&lost]), &lines(&[&lost, &beside]), "asked in vain");
    assert_eq!(device.shown(NOW), [1, 2, 3, 4, 5, 6, 7, 8, 9, 50, 10, 12]);
}

/// A REMOVAL WIPES, BY A NAMED CALL. The caller says that an account is
/// a member no longer: every line the device holds of it leaves, is
/// shown to nobody and given to nobody, and the slots are free. Its own
/// deletes stay as they are held.
#[test]
fn what_a_device_holds_of_one_author_is_dropped_when_the_caller_says_so() {
    let (alice, mallory, carol) = (who(1), who(2), who(3));
    let (by_alice, by_mallory) = (reads(&alice, 0), reads(&mallory, 0));
    let mut device = Device::new(8, false);
    // Four lines of each, in turns; line 5 of alice names one of mallory's, and mallory's line 4 is pinned.
    let mut made: BTreeMap<u16, RoomLine> = BTreeMap::new();
    for n in 1..=8u16 {
        let (by, reads) = if n % 2 == 0 { (&mallory, &by_mallory) } else { (&alice, &by_alice) };
        let after: Vec<Id> = made.get(&(n - 1)).filter(|_| n == 5).map(id).into_iter().collect();
        let line = line(by, n, THEN + n as u64 * S, &after);
        assert_eq!(device.line(&line, reads, History, NOW), (KEPT, false));
        made.insert(n, line);
    }
    let pinned = pin(&carol, THEN + 9 * S, Some(id(&made[&4])));
    assert_eq!(device.note(&pinned, &reads(&carol, RIGHT_PIN), History, NOW), (KEPT, false));
    // Mallory took back its line 2 itself, and a line that this device never held: a Gone slot and a mark.
    let never = line(&mallory, 77, THEN + 10 * S, &[]);
    for note in [own_delete(&mallory, THEN + 11 * S, &made[&2]), own_delete(&mallory, THEN + 12 * S, &never)] {
        assert_eq!(device.note(&note, &by_mallory, History, NOW), (KEPT, false));
    }
    assert_eq!(device.shown(NOW), [1, 3, 4, 5, 6, 7, 8]);
    assert_eq!((device.count("line"), device.count("gone"), device.count("mark")), (7, 1, 1));
    // THE WIPE.
    let writes = device.room.wipe(mallory.account);
    assert_eq!(writes.drop.len(), 3);
    device.write(writes);
    assert_eq!(device.shown(NOW), [1, 3, 5, 7]);
    assert_eq!((device.count("line"), device.count("gone"), device.count("mark")), (4, 1, 1));
    // The pin still names the id; a page reads no line for it.
    assert_eq!(device.pinned(NOW), Some((id(&made[&4]), None)));
    // Nobody is given those lines: not for the stretch, not by their ids.
    let wanted: Vec<Id> = [4, 6, 8].iter().map(|n| id(&made[n])).collect();
    let answer = device.room.answer(&asks(&wanted, Some(ALL), 64), 1, NOW, WAIT).unwrap();
    let given: Vec<u64> = answer.lines.iter().map(|line| line.line.author).collect();
    assert_eq!(given, vec![alice.account; 4]);
    // What a line of alice named of them is missing now, and the page says so.
    assert_eq!(device.room.lines(NOW).iter().filter(|line| line.gap).count(), 1);
    // THE SLOTS ARE FREE: three more lines are taken and nothing leaves for them.
    for n in 11..=13u16 {
        let line = line(&alice, n, THEN + 20 * S + n as u64 * S, &[]);
        assert_eq!(device.line(&line, &by_alice, History, NOW), (KEPT, false));
    }
    assert_eq!(device.shown(NOW), [1, 3, 5, 7, 11, 12, 13]);
    assert_eq!(device.head().edge, None);
    // The rows are what the value is.
    let again = HeldRoom::from_rows(lobby(), device.stored()).unwrap();
    assert_eq!(again.rows(), device.room.rows());
    // Wiping an account of which nothing is held writes nothing.
    assert_eq!(device.room.wipe(mallory.account), Writes::default());
}

// ------------------------- the room and the date a reading was made for

/// A LINE OR A NOTE SIGNED FOR ANOTHER ROOM IS DROPPED WHERE IT IS HANDED
/// IN. The value is the lobby's, and what the caller read of the writers
/// it read for the lobby; the records were signed for the cellar. Live
/// and in an answer alike, and nothing is kept of them.
#[test]
fn what_was_signed_for_another_room_is_dropped_where_it_is_handed_in() {
    let (alice, carol) = (who(1), who(3));
    let cellar = named("cellar");
    let other = dropped(Dropped::OtherRoom);
    let below = make_room_line(
        &alice.id,
        cellar,
        [1; 16],
        alice.account,
        alice.version,
        NOW,
        0,
        "below",
        None,
        &[],
    )
    .unwrap();
    let unpin = RoomNoteWhat::Pin(None);
    let note = make_room_note(&carol.id, cellar, carol.account, carol.version, NOW, unpin).unwrap();
    let mut device = Device::new(64, false);
    assert_eq!(device.line(&below, &reads(&alice, 0), Live, NOW), other);
    assert_eq!(device.note(&note, &reads(&carol, RIGHT_PIN), Live, NOW), other);
    let ask = device.ask(1).unwrap();
    let answer = RoomAnswer {
        notes: vec![note.clone()],
        lines: vec![below.clone()],
        ..nothing(false)
    };
    assert_eq!(device.answer(&ask, &answer, 0), (vec![other.0], vec![other.0]));
    assert_eq!(device.kinds(), "head");
    // (The same two, signed for the lobby, are taken: nothing else was wrong with them.)
    let here = texted(&alice, 1, NOW, 0, "here");
    assert_eq!(device.line(&here, &reads(&alice, 0), Live, NOW), (KEPT, true));
    let note = pin(&carol, NOW, None);
    assert_eq!(device.note(&note, &reads(&carol, RIGHT_PIN), Live, NOW), (KEPT, true));
}

/// WHAT WAS READ OF A WRITER SAYS WHAT IT WAS READ FOR, AND JUDGES NOTHING
/// ELSE. A reading made for another date than the record's (a caller that
/// read what holds now and hands it in with a record dated then), or for
/// another room, is refused: nothing is judged by it, nothing is written
/// and nothing passed on. In an answer the same, record by record. (Once
/// a reading said neither, and "the settings at the record's own date"
/// was a rule that nothing checked.)
#[test]
fn what_was_read_for_another_room_or_another_date_judges_nothing() {
    let (alice, carol) = (who(1), who(3));
    let refused = Outcome::Left(Why::ReadForAnother);
    let mut device = Device::new(64, false);
    let fresh = line(&alice, 1, NOW, &[]);
    let gone = delete(&carol, NOW, [9; 16]);
    let (by, admin) = (reads(&alice, 0), reads(&carol, RIGHT_DELETE));
    let elsewhere = |by: &Writer| Writer {
        room: named("cellar").clone(),
        ..read_for(by, NOW)
    };
    for (by, admin) in [
        (read_for(&by, NOW - 1), read_for(&admin, NOW + 1)),
        (elsewhere(&by), elsewhere(&admin)),
    ] {
        let took = device.room.take_line(&fresh, &by, NOW);
        assert_eq!((took.what, took.pass_on, took.writes), (refused, false, Writes::default()));
        let took = device.room.take_note(&gone, &admin, NOW);
        assert_eq!((took.what, took.pass_on, took.writes), (refused, false, Writes::default()));
    }
    // IN AN ANSWER: a reader that answers what it read for now, whatever date it is asked for.
    let old = line(&alice, 2, THEN, &[]);
    let older = delete(&carol, THEN, [8; 16]);
    let for_now = |author: Account, version: u32, _: u64, block: u32| {
        everyone(author, version, NOW, block).told(NOW)
    };
    let ask = device.ask(1).unwrap();
    let answer = RoomAnswer {
        notes: vec![older.clone()],
        lines: vec![old.clone()],
        ..nothing(false)
    };
    let took = device.room.take_answer(&ask, &answer, 0, NOW, for_now);
    assert_eq!((took.notes, took.lines), (vec![refused], vec![refused]));
    device.write(took.writes);
    assert_eq!(device.kinds(), "head");
    // READ FOR THE RECORD'S OWN DATE IN THIS ROOM, each is taken.
    assert_eq!(device.line(&fresh, &by, Live, NOW), (KEPT, true));
    assert_eq!(device.note(&gone, &admin, Live, NOW), (KEPT, true));
    assert_eq!(device.kinds(), "head line mark");
}

/// A WRITER THE CHAIN DOES NOT HAVE: there is no key row of the version a
/// record names. The caller read, and has nothing to read again, so the
/// record is refused AND ITS ANSWER IS COUNTED: the peer has answered,
/// and what else it gave is taken. (Once the caller's only word for it
/// was "nothing yet", and one record by an account with no key row kept
/// a whole answer from ever being counted.)
#[test]
fn a_record_of_a_writer_the_chain_does_not_have_is_refused_and_its_answer_is_counted() {
    let (alice, carol) = (who(1), who(3));
    let lone = line(&alice, 50, THEN + 50 * S, &[]);
    let mut device = Device::new(8, false);
    device.line(&lone, &reads(&alice, 0), History, NOW);
    let ask = device.ask(1).unwrap();
    let answer = RoomAnswer {
        notes: vec![delete(&carol, THEN, [7; 16])],
        ..nothing(false)
    };
    // The chain has no key row of carol.
    let no_carol = |author: Account, version: u32, at_ms: u64, block: u32| match author {
        author if author == carol.account => Reads::NoKey,
        author => everyone(author, version, at_ms, block).told(at_ms),
    };
    assert_eq!(
        (
            device.answer_read(&ask, &answer, 0, no_carol),
            device.room.earlier(1, NOW, WAIT)
        ),
        ((vec![Outcome::Left(Why::NoKey)], vec![]), Earlier::None)
    );
    // It was counted: the same answer again is an answer to no open ask, whatever the caller now reads.
    assert_eq!(device.answer(&ask, &answer, 0), (vec![Outcome::Left(Why::NotAsked)], vec![]));
    assert_eq!(device.count("mark"), 0);
    // WHAT ELSE IT GAVE IS TAKEN. Another device asks the same, and the answer holds a line of alice
    // beside the note of carol: the note is refused as before, and the line is taken and read.
    let mut device = Device::new(8, false);
    device.line(&lone, &reads(&alice, 0), History, NOW);
    let ask = device.ask(1).unwrap();
    let with_a_line = RoomAnswer {
        lines: vec![line(&alice, 40, THEN + 40 * S, &[])],
        ..answer.clone()
    };
    assert_eq!(
        device.answer_read(&ask, &with_a_line, 0, no_carol),
        (vec![Outcome::Left(Why::NoKey)], vec![KEPT])
    );
    assert_eq!((device.shown(NOW), device.count("mark")), (vec![40, 50], 0));
}

// ------------------------------------------- how often a peer is answered

/// AN ANSWER COSTS ITS GIVER WORK, AND AN ASK COSTS ITS ASKER NONE. So a
/// peer is answered, in one window of the answering device's own clock,
/// no more often than gives it twice all that the device keeps (here a
/// device that keeps 65, the least for which that is more than the
/// floor of the case after this one); after
/// that it is refused in one word until the window has passed. THE LIMIT
/// ITSELF: the answer after the last is refused, and the first ask of
/// the next window is given. A COMING GIVES NOTHING BACK. The count is
/// each peer's own, by its number; an ask for another room is refused in
/// another word and counts for nothing; a peer that has no number is
/// refused at once; a clock that went back gives nothing back; and the
/// count is in no row.
#[test]
fn a_peer_is_answered_in_one_window_no_more_often_than_gives_it_twice_what_the_device_keeps() {
    let alice = who(1);
    let mut device = Device::new(65, false);
    for n in 1..=3u16 {
        let line = line(&alice, n, THEN + n as u64 * S, &[]);
        assert_eq!(device.line(&line, &reads(&alice, 0), History, NOW), (KEPT, false));
    }
    let all = asks(&[], Some(ALL), 64);
    let given = device.room.answer(&all, 1, NOW, WAIT).unwrap();
    assert_eq!(given.lines.len(), 3);
    let elsewhere = RoomAsk {
        room: named("elsewhere").clone(),
        ..all.clone()
    };
    // A device that keeps 65: 21 answers give all it can hold once, and 42 are given in a window of an hour.
    let most = room_window_answers(65);
    assert_eq!((room_answers(65), most, ROOM_ANSWER_WINDOW_MS), (21, 42, 3600 * S));
    // PEER 5 asks the same again and again, a minute apart: 42 answers.
    let minute = 60 * S;
    for n in 0..most as u64 {
        let at = NOW + n * minute;
        assert_eq!(device.room.answer_to(5, &all, 1, at, WAIT).as_ref(), Ok(&given), "{n}");
        // (An ask for another room is refused in another word, and counts for nothing.)
        assert_eq!(device.room.answer_to(5, &elsewhere, 1, at, WAIT), Err(Refused::OtherRoom));
    }
    // THE 43RD IS REFUSED, whatever it asks for: everything, the notes alone, a line by its id.
    let then = NOW + most as u64 * minute;
    let notes_alone = asks(&[], Some(ALL), 0);
    let by_id = asks(&[id(&given.lines[0])], None, 64);
    for ask in [&all, &notes_alone, &by_id, &all] {
        assert_eq!(device.room.answer_to(5, ask, 1, then, WAIT), Err(Refused::Enough));
    }
    // THE COUNT IS EACH PEER'S OWN: peer 6 is answered. A peer that has no number is not.
    assert_eq!(device.room.answer_to(6, &all, 1, then, WAIT).as_ref(), Ok(&given));
    assert_eq!(device.room.answer_to(ROOM_ASK_PEERS, &all, 1, then, WAIT), Err(Refused::Enough));
    // A COMING INSIDE THE WINDOW GIVES NOTHING BACK: another peer's, and its own.
    device.room.peer_came(6, then, 10);
    assert_eq!(device.room.answer_to(5, &all, 1, then, WAIT), Err(Refused::Enough));
    device.room.peer_came(5, then, 10);
    assert_eq!(device.room.answer_to(5, &all, 1, then, WAIT), Err(Refused::Enough));
    // THE WINDOW BEGAN WITH THE FIRST ANSWER COUNTED IN IT, and is an hour. A millisecond before its end the
    // peer is refused; AT ITS END A NEW ONE BEGINS, and the first ask of it is given.
    let end = NOW + ROOM_ANSWER_WINDOW_MS;
    assert_eq!(device.room.answer_to(5, &all, 1, end - 1, WAIT), Err(Refused::Enough));
    assert_eq!(device.room.answer_to(5, &all, 1, end, WAIT).as_ref(), Ok(&given));
    // The new window began with that answer: 41 more in it, and then none until an hour after it began.
    for n in 1..most as u64 {
        assert!(device.room.answer_to(5, &all, 1, end + n, WAIT).is_ok(), "{n}");
    }
    let next = end + ROOM_ANSWER_WINDOW_MS;
    assert_eq!(device.room.answer_to(5, &all, 1, next - 1, WAIT), Err(Refused::Enough));
    // A CLOCK THAT WENT BACK GIVES NOTHING BACK. An hour before that window began the peer is refused still;
    // the window then begins at the time the clock shows, and ends an hour after that.
    let back = end - ROOM_ANSWER_WINDOW_MS;
    assert_eq!(device.room.answer_to(5, &all, 1, back, WAIT), Err(Refused::Enough));
    assert_eq!(device.room.answer_to(5, &all, 1, end - 1, WAIT), Err(Refused::Enough));
    assert_eq!(device.room.answer_to(5, &all, 1, end, WAIT).as_ref(), Ok(&given));
    // WHAT THE PEER IS TOLD: of the one word, that word and the room; of an ask for another room, nothing.
    let word = RoomRefused {
        room: lobby().clone(),
        why: RoomRefusal::Enough,
    };
    assert_eq!(
        [Refused::Enough.word(lobby()), Refused::OtherRoom.word(lobby())],
        [Some(word), None]
    );
    // The count is in no row: the value made again from its rows has answered nobody.
    for n in 1..most as u64 {
        assert!(device.room.answer_to(5, &all, 1, end + n, WAIT).is_ok(), "{n}");
    }
    assert_eq!(device.room.answer_to(5, &all, 1, end + minute, WAIT), Err(Refused::Enough));
    let mut again = HeldRoom::from_rows(lobby(), device.stored()).unwrap();
    assert_eq!(again.answer_to(5, &all, 1, end + minute, WAIT).as_ref(), Ok(&given));
}

/// What four comings of an honest peer in one hour take of a device.
/// The device made the room and keeps `keep`, as the peer does; `first`
/// lines were written before the peer first came and three more before
/// each later coming, a quarter of an hour apart; the peer takes `most`
/// lines an answer, asks at each coming until nothing is left to ask,
/// and its link drops after each. NOT ONE ASK IS REFUSED, and after each
/// coming the peer reads what the device reads. The answers each coming
/// took.
fn four_comings(keep: u32, first: u64, most: u32) -> [u32; 4] {
    let alice = who(1);
    let (mut there, mut nick) = (Device::new(keep, true), Device::new(keep, false));
    let quarter = 900 * S;
    let (mut n, mut answers) = (0u16, [0u32; 4]);
    for coming in 0..4 {
        let now = NOW + coming as u64 * quarter;
        for before in (1..=if coming == 0 { first } else { 3 }).rev() {
            n += 1;
            there.writes(&alice, n, now - before * S);
        }
        // THE PEER COMES.
        let mut asks = std::collections::VecDeque::from(nick.room.peer_came(0, now, most));
        asks.extend(nick.room.ask(1, now, most));
        while let Some(ask) = asks.pop_front() {
            let answer = there.room.answer_to(0, &ask, 1, now, WAIT);
            let answer = answer.unwrap_or_else(|why| panic!("coming {coming}, after {answers:?}: {why:?}"));
            answers[coming] += 1;
            assert!(answers[coming] < 20, "{ask:?}");
            let took = nick.room.take_answer(&ask, &answer, 0, now, told(everyone));
            nick.write(took.writes);
            asks.extend(took.more);
            asks.extend(nick.room.ask(1, now, most));
        }
        assert_eq!(nick.page(now), there.page(now), "{coming}");
        // THE LINK DROPS.
        let writes = nick.room.peer_left(0, now);
        nick.write(writes);
    }
    answers
}

/// THE FLOOR OF A WINDOW. Twice what a device of 8 slots keeps is twelve
/// answers, and a coming takes its asks whatever is kept. So a peer is
/// given in one window NO FEWER ANSWERS THAN EIGHT COMINGS TAKE AT MOST,
/// however little the device keeps. AN HONEST PEER WHOSE LINK DROPS
/// THREE TIMES IN AN HOUR IS ANSWERED EVERY TIME ([`four_comings`]): by
/// a device that keeps 8, where its page takes four lines an answer and
/// that takes 13 answers; and by the device that keeps least, where
/// whole pages take 12 and twice what it keeps gives ten.
#[test]
fn a_device_that_keeps_eight_answers_an_honest_peer_whose_link_drops_three_times_in_an_hour() {
    // The floor: eight comings of five asks. It is what a device that keeps 64 or fewer gives; from 65 on,
    // twice what it keeps is more.
    assert_eq!((ROOM_WINDOW_COMINGS, ROOM_COMING_ASKS), (8, 5));
    assert_eq!([2, 8, 64, 65, ROOM_KEEP].map(room_answers), [5, 6, 20, 21, 498]);
    assert_eq!([2, 8, 64, 65, ROOM_KEEP].map(room_window_answers), [40, 40, 40, 42, 996]);
    // A DEVICE THAT KEEPS 8, eight lines in the room at first, and a peer whose page takes four lines an
    // answer: 13 answers, one more than twice what the device keeps gives.
    let took = four_comings(8, 8, 4);
    assert_eq!((took, took.iter().sum::<u32>()), ([4, 3, 3, 3], 13));
    assert!(13 > 2 * room_answers(8));
    // THE DEVICE THAT KEEPS LEAST, and a peer that takes whole pages. A coming takes three asks of it
    // whatever is kept (the notes since; the lines since, or all of them; what lies lower): twelve, where
    // twice what the device keeps gives ten.
    let took = four_comings(2, 3, 64);
    assert_eq!((took, took.iter().sum::<u32>()), ([3, 3, 3, 3], 12));
    assert!(12 > 2 * room_answers(2));
    // (And a peer that takes whole pages of a device that keeps 8 takes those twelve to the last.)
    assert_eq!(four_comings(8, 3, 64), [3, 3, 3, 3]);
}

/// A room with a name as long as a name can be, and what is read of the
/// people of these tests in it: who(3) administers.
fn long_named() -> &'static RoomName {
    named(&"r".repeat(MAX_ROOM_NAME))
}

fn in_long_named(author: Account, version: u32, at_ms: u64, block: u32) -> Option<Writer> {
    let by = everyone(author, version, at_ms, block)?;
    Some(Writer {
        room: long_named().clone(),
        ..by
    })
}

/// A LINE AS LONG AS A LINE THAT A ROOM TAKES CAN BE, of `who` in the
/// long-named room: a text of the most bytes, a reply, two lines named
/// (`names`), and an image of the longest type a room shows.
fn longest(who: &Who, n: u16, at_ms: u64, names: [Id; 2]) -> RoomLine {
    let mut nonce = [0xff; 16];
    nonce[..2].copy_from_slice(&n.to_le_bytes());
    let mut cid = [7u8; 36];
    cid[..4].copy_from_slice(&[1, 0x55, 0x12, 0x20]);
    let mut parents = names.to_vec();
    parents.sort_unstable();
    let signed = RoomLineSigned {
        room: long_named().clone(),
        nonce,
        author: who.account,
        author_version: who.version,
        at_ms,
        tick: 0,
        expire: 0,
        reaction: 0,
        parents,
        work: RoomWork::default(),
        text: "x".repeat(MAX_ROOM_TEXT),
        reply_to: Some([9; 16]),
        image: Some(RoomImage {
            cid,
            size: MAX_ROOM_IMAGE,
            mime: "image/jpeg".into(),
        }),
    };
    sign_room_line(&who.id, signed).unwrap()
}

/// WHAT AN ANSWER TAKES OF ITS FRAME IS WHAT THE COUNT GOES BY. An answer
/// with nothing in it is its head; each line of the largest size adds
/// what a line takes at most, and each note of the largest size what a
/// note takes. SEVEN OF THE LARGEST LINES GO INTO ONE ANSWER AND EIGHT DO
/// NOT, by the bytes and by a device that gives them.
#[test]
fn an_answer_holds_seven_of_the_largest_lines_and_takes_of_its_frame_what_the_count_goes_by() {
    let (alice, carol) = (who(1), who(3));
    let room = long_named();
    // The largest line that packs (its image's type as many bytes as the record takes, which no room
    // shows: six more than the longest a room takes), and the largest note.
    let mut line = longest(&alice, 1, THEN, [[1; 16], [2; 16]]);
    assert_eq!(pack(&line).unwrap().len(), MAX_ROOM_LINE - 6);
    line.line.image.as_mut().unwrap().mime = "x".repeat(MAX_ROOM_MIME).into();
    let delete = RoomNoteWhat::Delete(RoomDelete {
        id: [9; 16],
        signed: Some([8; 32]),
    });
    let note = make_room_note(&carol.id, room, carol.account, u32::MAX, u64::MAX, delete).unwrap();
    assert_eq!(
        (pack(&line).unwrap().len(), pack(&note).unwrap().len()),
        (MAX_ROOM_LINE, MAX_ROOM_NOTE)
    );
    let answer = |lines: usize, notes: usize| RoomAnswer {
        room: room.clone(),
        notes: vec![note.clone(); notes],
        lines: vec![line.clone(); lines],
        whole: false,
        start: false,
    };
    let packed = |lines: usize, notes: usize| pack(&answer(lines, notes)).map(|bytes| bytes.len());
    assert_eq!(packed(0, 0), Ok(ROOM_ANSWER_HEAD));
    assert_eq!(packed(1, 0), Ok(ROOM_ANSWER_HEAD + MAX_LINE_IN_ANSWER));
    assert_eq!(packed(7, 0), Ok(ROOM_ANSWER_HEAD + 7 * MAX_LINE_IN_ANSWER));
    assert_eq!(packed(0, 1), Ok(ROOM_ANSWER_HEAD + MAX_NOTE_IN_ANSWER));
    assert_eq!(
        packed(0, MAX_ANSWER_NOTES),
        Ok(ROOM_ANSWER_HEAD + MAX_ANSWER_NOTES * MAX_NOTE_IN_ANSWER)
    );
    assert_eq!(
        packed(7, 1),
        Ok(ROOM_ANSWER_HEAD + 7 * MAX_LINE_IN_ANSWER + MAX_NOTE_IN_ANSWER)
    );
    // SEVEN, AND NOT EIGHT: the eighth is over the frame.
    assert_eq!((MIN_ANSWER_LINES, packed(8, 0)), (7, Err(WireError::TooLarge)));
    // (The next line restates the constant's own definition. What the constant is FOR is held below, by
    // an answer that a device cut.)
    assert_eq!(MIN_CUT_ANSWER, MAX_ROOM_ANSWER - packed(1, 0).unwrap());
    // A DEVICE THAT HOLDS NINE OF THE LONGEST LINES A ROOM TAKES gives seven of them in one answer, the newest
    // first, and says that it left something out; the two others to the ask for what lies below the seventh.
    let mut peer = Device::of(room, 16, true);
    let mut held = vec![];
    for n in 1..=9u16 {
        let line = longest(&alice, n, THEN + n as u64 * S, [[1; 16], [2; 16]]);
        assert_eq!(peer.line(&line, &reads(&alice, 0), History, NOW), (KEPT, false));
        held.push(key(&line));
    }
    let everything = RoomAsk {
        room: room.clone(),
        ..asks(&[], Some(ALL), 64)
    };
    let first = peer.room.answer(&everything, 1, NOW, WAIT).unwrap();
    let keys = |answer: &RoomAnswer| answer.lines.iter().map(key).collect::<Vec<RoomKey>>();
    let newest: Vec<RoomKey> = held.iter().rev().take(7).copied().collect();
    assert_eq!((keys(&first), first.whole), (newest, false));
    // THAT ANSWER LEFT LINES OUT FOR THEIR SIZE, and holds more than `MIN_CUT_ANSWER` bytes of what was
    // asked for: the figure that the count of a room's answers divides by.
    let asked_for = pack(&first).unwrap().len() - ROOM_ANSWER_HEAD;
    assert!(asked_for > MIN_CUT_ANSWER, "{asked_for}");
    let below = RoomAsk {
        room: room.clone(),
        ..asks(&[], Some((None, held[2])), 64)
    };
    let second = peer.room.answer(&below, 1, NOW, WAIT).unwrap();
    assert_eq!((keys(&second), second.whole), (vec![held[1], held[0]], true));
}

/// ONE PASS BRINGS A NEWCOMER A FULL ROOM OF THE LONGEST LINES WITH EVERY
/// DELETE NOTE, IN FEWER ANSWERS THAN ONE PASS IS COUNTED AT. A device
/// keeps as much as a device may: 2,000 lines, each as long as a line
/// that a room takes can be; 2,000 marks of each of the two sets; and the
/// pin note, of a line it holds. EVERY LINE NAMES TWO MESSAGES THAT THE
/// DEVICE NEVER HELD AND HOLDS A MARK OF: so the asker names them in its
/// asks, their notes go into each answer before the lines of the range,
/// and an answer holds six lines where seven would go. The newcomer asks
/// for the lines first, to the bottom, and only then for the notes made
/// since, which gives every note once more: the costliest order. It is
/// asked through the door that counts, in one window.
#[test]
fn one_pass_brings_a_newcomer_a_full_room_of_the_longest_lines_with_every_delete_note() {
    let (alice, mallory, carol) = (who(1), who(2), who(3));
    let room = long_named();
    let admin = reads(&carol, RIGHT_DELETE | RIGHT_PIN);
    let in_room = |what: RoomNoteWhat, by: &Who, at_ms: u64| {
        make_room_note(&by.id, room, by.account, by.version, at_ms, what).unwrap()
    };
    let mut peer = Device::of(room, ROOM_KEEP, true);
    // (A member's lines and its own deletes are a second apart, as its rate asks of what comes as history.
    // A note by a right is held to no rate: those are a millisecond apart.)
    let first = NOW - 3500 * S;
    let mut pinned = None;
    for n in 1..=ROOM_KEEP as u64 {
        // A MARK OF EACH SET, of lines the peer never held: a member's own delete, and one by the right.
        let mut bytes = [0u8; 32];
        bytes[..8].copy_from_slice(&n.to_le_bytes());
        let own = RoomDelete {
            id: room_line_id_of(mallory.account, &bytes),
            signed: Some(bytes),
        };
        let mut never = [0xee; 16];
        never[..8].copy_from_slice(&n.to_le_bytes());
        let by_right = RoomDelete {
            id: never,
            signed: None,
        };
        // THE LINE, which names both.
        let line = longest(&alice, n as u16, first + n * S, [own.id, by_right.id]);
        assert_eq!(peer.line(&line, &reads(&alice, 0), History, NOW), (KEPT, false));
        let own = in_room(RoomNoteWhat::Delete(own), &mallory, first + n * S);
        assert_eq!(peer.note(&own, &reads(&mallory, 0), History, NOW), (KEPT, false));
        let by_right = in_room(RoomNoteWhat::Delete(by_right), &carol, NOW - 1300 * S + n);
        assert_eq!(peer.note(&by_right, &admin, History, NOW), (KEPT, false));
        if n == 1000 {
            pinned = Some(id(&line));
        }
    }
    let pinning = in_room(RoomNoteWhat::Pin(pinned), &carol, NOW - S);
    assert_eq!(peer.note(&pinning, &admin, History, NOW), (KEPT, false));
    assert_eq!((peer.count("line"), peer.marks(), peer.count("gone")), (2000, (2000, 2000), 0));
    // THE NEWCOMER. Its peer comes: it is asked for the notes made since (held back here until the lines are
    // through), and for everything.
    let mut asker = Device::of(room, ROOM_KEEP, false);
    let mut notes_since = asker.room.peer_came(0, NOW, 64);
    assert_eq!(notes_since.len(), 1);
    let (mut answers, mut fewest, mut most_lines) = (0u32, usize::MAX, 0);
    let mut gives = |asker: &mut Device, ask: &RoomAsk| {
        let answer = peer.room.answer_to(0, ask, 1, NOW, WAIT);
        let answer = answer.unwrap_or_else(|why| panic!("{why:?}"));
        let took = asker.room.take_answer(ask, &answer, 0, NOW, told(in_long_named));
        asker.write(took.writes);
        (answer, took.more)
    };
    // THE LINES, to the bottom.
    while let Some(ask) = asker.room.ask(1, NOW, 64) {
        let (answer, more) = gives(&mut asker, &ask);
        assert_eq!(more, None);
        answers += 1;
        if !answer.lines.is_empty() && !answer.whole {
            fewest = fewest.min(answer.lines.len());
            most_lines = most_lines.max(answer.lines.len());
        }
        assert!(answers < 2000);
    }
    let lines = answers;
    // It holds every line, and (by the ids the lines name) every mark already.
    assert_eq!((asker.count("line"), asker.marks()), (2000, (2000, 2000)));
    // THE NOTES MADE SINCE: every note once more, and the peer is done.
    let mut next = notes_since.pop();
    while let Some(ask) = next.take() {
        let (answer, more) = gives(&mut asker, &ask);
        assert!(answer.lines.is_empty());
        next = more;
        answers += 1;
        assert!(answers < 2000);
    }
    assert_eq!(asker.room.ask(1, NOW, 64), None);
    // IT READS WHAT ITS PEER READS: every line, the pin, and nothing of the peer's notes is missing.
    let read = |device: &Device| -> Vec<Id> { device.room.lines(NOW).iter().map(|line| line.id).collect() };
    assert_eq!((read(&asker).len(), read(&asker) == read(&peer)), (2000, true));
    assert_eq!(asker.room.pin(NOW).map(|(id, line)| (id, line.is_some())), pinned.map(|id| (id, true)));
    assert_eq!(asker.head().ceiling, Some(NOW - S - ROOM_LIVE_WINDOW_MS));
    // HOW MANY ANSWERS THAT TOOK: 335 for the lines and 62 for the notes, 397, where one pass is counted at
    // 498. An answer that was cut held six lines or seven: never fewer, for all that every ask named
    // messages.
    assert_eq!((lines, answers - lines, fewest, most_lines), (335, 62, 6, 7));
    assert_eq!(room_answers(ROOM_KEEP), 498);
    assert!(answers <= room_answers(ROOM_KEEP), "{answers}");
}

/// THAT MANY ANSWERS BRING AN HONEST ASKER THE WHOLE ROOM, WHERE ITS LINES
/// ARE LONG. An answer holds 64 short lines, and seven of a text as long
/// as a text can be. A device keeps 560 such lines. One that comes with
/// nothing asks it until there is nothing to ask, through the door that
/// counts, and holds what its peer holds. THAT TOOK 81 ANSWERS: eighty of
/// seven lines, and one that brought nothing. (560 lines at 64 an answer
/// come to nine: counted by the 64, the asker would be refused with a
/// part of the room.)
#[test]
fn the_answers_a_peer_is_given_bring_it_a_room_of_long_lines_whole() {
    const LINES: u16 = 560;
    let alice = who(1);
    let text = "x".repeat(MAX_ROOM_TEXT);
    let mut peer = Device::new(LINES as u32, true);
    for n in 1..=LINES {
        let line = texted(&alice, n, THEN + n as u64 * S, 0, &text);
        assert_eq!(peer.line(&line, &reads(&alice, 0), History, NOW), (KEPT, false));
    }
    let mut asker = Device::new(LINES as u32, false);
    let mut answers = 0;
    while let Some(ask) = asker.room.ask(1, NOW, 64) {
        let answer = peer.room.answer_to(0, &ask, 1, NOW, WAIT);
        let answer = answer.unwrap_or_else(|why| panic!("answer {answers}: {why:?}"));
        assert!(answer.lines.len() <= 7);
        asker.answer(&ask, &answer, 0);
        answers += 1;
    }
    let ids = |device: &Device| -> Vec<Id> { device.room.lines(NOW).iter().map(|line| line.id).collect() };
    assert_eq!(ids(&asker).len(), LINES as usize);
    assert_eq!(ids(&asker), ids(&peer));
    assert_eq!(answers, LINES as u32 / MIN_ANSWER_LINES + 1);
    assert!(answers <= room_answers(LINES as u32), "{answers}");
}

// --------------------------------------------- how often a peer is asked

/// One line that NOBODY SIGNED, in the name of who(2), `n` seconds
/// before everything: an answer that the judge drops whole. (A peer
/// needs no key to give such a line and to be asked on below it: it
/// costs its giver nothing. A signed line of an account that is no
/// member leads a device down the same way: the check of the low place,
/// above, gives one.)
fn junk(n: u32) -> RoomAnswer {
    let mut nonce = [0; 16];
    nonce[..4].copy_from_slice(&n.to_le_bytes());
    let line = RoomLineSigned {
        room: lobby().clone(),
        nonce,
        author: who(2).account,
        author_version: 1,
        at_ms: THEN - 3600 * S - n as u64 * S,
        tick: 0,
        expire: 0,
        reaction: 0,
        parents: vec![],
        work: RoomWork::default(),
        text: n.to_string(),
        reply_to: None,
        image: None,
    };
    RoomAnswer {
        lines: vec![RoomLine { line, sig: [0; 64] }],
        ..nothing(false)
    }
}

impl Device {
    /// Peer `from` answers the ask it is handed, and every ask that follows from its answers, with one
    /// line that the judge drops, each a second lower than the last, at `now`: how often it was asked on,
    /// and the last ask it was handed. Nothing of it is kept, and no row is written.
    fn led(&mut self, from: u32, first: &RoomAsk, start: u32, now: u64) -> (u32, RoomAsk) {
        let (mut ask, mut followed) = (first.clone(), 0u32);
        loop {
            let answer = junk(start + followed);
            let took = self.room.take_answer(&ask, &answer, from, now, told(after_leaving));
            let unsigned = Dropped::Unsigned(ClearError::BadSignature);
            assert_eq!(took.lines, [Outcome::Dropped(unsigned)], "{followed}");
            assert!(took.writes.put.is_empty() && took.writes.drop.is_empty(), "{followed}");
            let Some(lower) = took.more else {
                return (followed, ask);
            };
            assert_eq!(lower, asks(&[], Some((None, key(&answer.lines[0]))), first.most), "{followed}");
            ask = lower;
            followed += 1;
            assert!(followed <= 2 * PEER_ASKS, "it is followed without end");
        }
    }
}

/// The asks a device makes of one peer in one window of its clock.
const PEER_ASKS: u32 = room_window_answers(ROOM_KEEP);

/// NO PEER IS ASKED WITHOUT END. A line that the judge drops is counted
/// against nobody: not against its writer's rate, and not among the lines
/// taken of the peer that gave it. A peer that answers every ask with one
/// such line, each a little lower than the last, leads the asking down as
/// far as the asks of one window go: EVERY ASK THE DEVICE MAKES OF A PEER
/// IS COUNTED, and with as many as a peer answers in a window at most
/// the peer is shut. Another peer has its own count. NO COMING GIVES THE
/// COUNT BACK; when a window of the device's own clock has passed, the
/// peer is asked again, as one that came.
#[test]
fn a_peer_that_gives_a_refused_line_lower_in_every_answer_is_asked_as_often_as_one_window_allows() {
    assert_eq!((room_answers(ROOM_KEEP), PEER_ASKS), (498, 996));
    let mut nick = Device::new(256, false);
    // The first ask goes to both peers, and is counted for each.
    let first = nick.room.ask(2, NOW, 10).unwrap();
    assert_eq!(nick.room.goes_to(&first), 0b11);
    let (followed, last) = nick.led(0, &first, 1, NOW);
    assert_eq!(followed + 1, PEER_ASKS);
    assert_eq!(nick.shown(NOW), Vec::<u16>::new());
    // Its last ask is over: what it gives for it now is nothing to the device, as of any ask that is not open.
    let took = nick.room.take_answer(&last, &junk(900), 0, NOW, told(after_leaving));
    assert_eq!((took.lines, took.more), (vec![Outcome::Left(Why::NotAsked)], None));
    // ANOTHER PEER HAS ITS OWN COUNT: as often again.
    assert_eq!(nick.led(1, &first, 2000, NOW).0 + 1, PEER_ASKS);
    // NO COMING GIVES IT BACK. Inside the window the peer that comes again is asked nothing, and nothing
    // that is due goes to either: with both shut there is nobody to ask.
    let later = NOW + 60 * S;
    assert_eq!(nick.room.peer_came(0, later, 10), vec![]);
    assert_eq!(nick.room.ask(2, later, 10), None);
    let end = NOW + ROOM_ANSWER_WINDOW_MS;
    // WHAT A PAGE IS TOLD THEN: not that there is more to ask for, and not that nothing earlier was given,
    // but "not now", with the time at which a peer is asked again. (With a third peer, which is not shut,
    // somebody can be asked: the request to the two came to nothing.)
    let not_now = Earlier::NotNow { again_ms: end };
    assert_eq!((nick.room.earlier(2, later, WAIT), nick.room.earlier(2, end - 1, WAIT)), (not_now, not_now));
    assert_eq!((nick.room.earlier(3, later, WAIT), nick.room.earlier(2, end, WAIT)), (Earlier::None, Earlier::More));
    assert_eq!(nick.room.again(2, end - 1, 10), vec![]);
    // WHEN THE WINDOW HAS PASSED, by the device's own clock, each is asked as one that came: for the notes
    // made since, and by the request that stands. And each is led as far again, less those two asks.
    let came = vec![notes_ask(0, LAST), first.clone()];
    let back: Vec<(u32, RoomAsk)> = [0, 1].into_iter().flat_map(|from| came.iter().map(move |ask| (from, ask.clone()))).collect();
    assert_eq!(nick.room.again(2, end, 10), back);
    assert_eq!(nick.room.again(2, end, 10), vec![]);
    assert_eq!(nick.led(0, &first, 4000, end).0 + 2, PEER_ASKS);
    // A PEER THAT IS SHUT IS NOT ASKED ON IN A ROUND OF NOTES EITHER. Peer 0, shut again, answers the ask for
    // notes of its coming with a full answer, which is taken: no further page is asked of it. The same
    // answer of peer 1, which has asks left, is asked on from, and that ask is counted like any other.
    let page = (1..=MAX_ANSWER_NOTES as u64).map(|n| made_up(&who(2), end - n, 0, true));
    let full = RoomAnswer {
        notes: page.collect(),
        whole: false,
        ..nothing(false)
    };
    let took = nick.room.take_answer(&came[0], &full, 0, end, told(everyone));
    assert_eq!((took.notes.len(), &took.notes[0], &took.more), (MAX_ANSWER_NOTES, &KEPT, &None));
    nick.write(took.writes);
    let took = nick.room.take_answer(&came[0], &full, 1, end, told(everyone));
    assert!(took.more.is_some());
    nick.write(took.writes);
    assert_eq!(nick.led(1, &first, 6000, end).0 + 3, PEER_ASKS);
    // ONLY A PEER THAT IS THERE IS ASKED AGAIN: with one peer there is, number 0, peer 1 is not.
    let after = nick.room.again(1, end + ROOM_ANSWER_WINDOW_MS, 10);
    assert_eq!(after.iter().map(|(from, _)| *from).collect::<Vec<u32>>(), [0, 0]);
}

/// A SIGNED LINE THAT THE JUDGE DROPS IS NOT COUNTED AMONG THE LINES TAKEN
/// OF ITS GIVER. A device that keeps 8 is led down by one peer with
/// twenty lines of an account that is no member, EACH VALIDLY SIGNED by
/// that account, one an answer. Each is dropped for its writer's
/// standing, and each leads to the next ask. Were they counted as lines
/// taken of the peer, it would be spent with the eighth, as a peer is
/// that gave as many lines as the device keeps, and asked no further.
/// After the twenty it is not: the eight lines of a member that it
/// gives then are kept, and with those it is spent. (The walks above
/// give a line that nobody signed; this one walks the same road with
/// signatures that hold.)
#[test]
fn a_signed_line_that_the_judge_drops_is_not_counted_among_the_lines_taken_of_its_giver() {
    let (alice, mallory) = (who(1), who(2));
    let mut nick = Device::new(8, false);
    let mut ask = nick.room.ask(1, NOW, 10).unwrap();
    let low = |n: u16| THEN - 3600 * S - n as u64 * S;
    for n in 1..=20u16 {
        let dropped = line(&mallory, n, low(n), &[]);
        let answer = RoomAnswer {
            lines: vec![dropped.clone()],
            ..nothing(false)
        };
        let took = nick.room.take_answer(&ask, &answer, 0, NOW, told(after_leaving));
        assert_eq!(took.lines, [Outcome::Dropped(Dropped::NotMember)], "{n}");
        assert!(took.writes.put.is_empty() && took.writes.drop.is_empty(), "{n}");
        // IT IS ASKED ON, below the line that was dropped: the peer is not spent.
        assert_eq!(took.more, Some(asks(&[], Some((None, key(&dropped))), 10)), "{n}");
        assert!(!nick.room.spent(0), "{n}");
        ask = took.more.unwrap();
    }
    assert_eq!(nick.shown(NOW), Vec::<u16>::new());
    // EIGHT LINES OF A MEMBER, below those, the newest first: all eight are taken, and they are the lines
    // that are counted.
    let eight: Vec<RoomLine> = (21..=28u16).map(|n| line(&alice, n, low(n), &[])).collect();
    let answer = RoomAnswer {
        lines: eight,
        ..nothing(false)
    };
    assert_eq!(nick.answer_read(&ask, &answer, 0, after_leaving).1, vec![KEPT; 8]);
    assert_eq!(nick.shown(NOW), (21..=28).rev().collect::<Vec<u16>>());
    assert!(nick.room.spent(0));
}

/// A HOSTILE PEER THAT SPENT ITS COUNT TAKES NOTHING FROM AN HONEST ONE
/// BESIDE IT. Peer 0 leads the device down with lines the judge drops
/// until it is shut. Peer 1, which was there, is asked as before: its
/// answers are taken, the device reads the room it holds, and what is
/// due then goes to peer 1 alone.
#[test]
fn a_peer_that_spent_its_count_is_shut_and_the_honest_peer_beside_it_is_asked_and_gives() {
    let alice = who(1);
    let mut there = Device::new(64, true);
    for n in 1..=40u16 {
        let at = THEN + n as u64 * S;
        assert_eq!(there.line(&line(&alice, n, at, &[]), &reads(&alice, 0), Live, at), (KEPT, true));
    }
    let mut nick = Device::new(64, false);
    let notes: Vec<RoomAsk> = [0, 1].into_iter().flat_map(|from| nick.room.peer_came(from, NOW, 64)).collect();
    assert_eq!(notes, [notes_ask(0, LAST), notes_ask(0, LAST)]);
    let first = nick.room.ask(2, NOW, 64).unwrap();
    assert_eq!(nick.room.goes_to(&first), 0b11);
    // PEER 0 spends its count: the two asks it was made, and every ask its answers led to.
    assert_eq!(nick.led(0, &first, 1, NOW).0 + 2, PEER_ASKS);
    assert_eq!(nick.shown(NOW), Vec::<u16>::new());
    // PEER 1 answers what it was asked, from what it holds: all of it is taken.
    for ask in [&notes[1], &first] {
        let answer = there.room.answer_to(0, ask, 2, NOW, WAIT).unwrap();
        let took = nick.room.take_answer(ask, &answer, 1, NOW, told(after_leaving));
        assert!(took.lines.iter().all(|what| *what == KEPT), "{:?}", took.lines);
        assert_eq!(took.more, None);
        nick.write(took.writes);
    }
    assert_eq!(nick.shown(NOW), (1..=40).collect::<Vec<u16>>());
    // What is due now, for what lies below the floor, GOES TO PEER 1 ALONE; and with its answer, which
    // brings nothing, the page is told that nothing earlier was given.
    let below = nick.room.ask(2, NOW, 64).unwrap();
    assert_eq!(nick.room.goes_to(&below), 0b10);
    let answer = there.room.answer_to(0, &below, 2, NOW, WAIT).unwrap();
    assert_eq!(nick.answer(&below, &answer, 1), (vec![], vec![]));
    assert_eq!((nick.room.ask(2, NOW, 64), nick.room.earlier(2, NOW, WAIT)), (None, Earlier::None));
    // AND AN ASK BY IDS GOES TO PEER 1 ALONE. (That request would not have gone to peer 0 were it not
    // shut either: it was followed down by itself. What a line names is asked of such a peer too, so it
    // is this ask that holds a shut peer to be none of the peers there are to ask.)
    let never = line(&alice, 90, NOW - 2 * S, &[]);
    let names = line(&alice, 91, NOW - S, &[id(&never)]);
    assert_eq!(nick.line(&names, &reads(&alice, 0), Live, NOW), (KEPT, true));
    let by_id = nick.room.ask(2, NOW, 64).unwrap();
    assert_eq!((by_id.wanted.clone(), nick.room.goes_to(&by_id)), (vec![id(&never)], 0b10));
}

/// ON THE WORD THAT A PEER ANSWERS NO MORE FOR NOW, the device asks that
/// peer nothing more until one window of its own clock has passed: no
/// ask waits for it, what is due goes to the others, and at its coming
/// it is asked nothing. THE OTHER PEERS ARE ASKED AS BEFORE. After the
/// window, where the device asks what is due, the peer is asked as one
/// that came.
#[test]
fn on_the_word_a_peer_is_asked_nothing_for_a_window_and_then_as_one_that_came() {
    let alice = who(1);
    let mut there = Device::new(64, true);
    for n in 1..=40u16 {
        let at = THEN + n as u64 * S;
        assert_eq!(there.line(&line(&alice, n, at, &[]), &reads(&alice, 0), Live, at), (KEPT, true));
    }
    let mut nick = Device::new(64, false);
    for from in [0, 1] {
        assert_eq!(nick.room.peer_came(from, NOW, 64), [notes_ask(0, LAST)]);
    }
    let first = nick.room.ask(2, NOW, 64).unwrap();
    assert_eq!(nick.room.goes_to(&first), 0b11);
    // PEER 0 SAYS THE WORD, a second later. No ask waits for it: the ask is waited for of peer 1 alone, and
    // an answer of peer 0 to it, or to the ask of its coming, is an answer to nothing.
    let word = NOW + S;
    let writes = nick.room.refused(0, word);
    nick.write(writes);
    assert_eq!(nick.room.goes_to(&first), 0b10);
    let answer = there.room.answer(&first, 2, NOW, WAIT).unwrap();
    assert_eq!(answer.lines.len(), 40);
    assert_eq!(nick.answer(&first, &answer, 0), (vec![], vec![Outcome::Left(Why::NotAsked); 40]));
    // (A NOTE THAT WOULD BE TAKEN: an administrator's pin, dated inside what the ask of a coming asks for.
    // Of the peer that said the word it is a note to an ask that is open no more. A device that asked a
    // peer the same and heard no word takes that note of it.)
    let pinning = pin(&who(3), NOW, Some(id(&answer.lines[0])));
    let noted = noting(&[&pinning]);
    assert_eq!(nick.noted(&notes_ask(0, LAST), &noted, 0), (vec![Outcome::Left(Why::NotAsked)], None));
    let mut other = Device::new(64, false);
    assert_eq!(other.room.peer_came(0, NOW, 64), [notes_ask(0, LAST)]);
    assert_eq!(other.noted(&notes_ask(0, LAST), &noted, 0), (vec![KEPT], None));
    // PEER 1 IS ASKED AS BEFORE: its answer is taken, and what is due next goes to it alone.
    assert_eq!(nick.answer(&first, &answer, 1), (vec![], vec![KEPT; 40]));
    let below = nick.room.ask(2, word, 64).unwrap();
    assert_eq!(nick.room.goes_to(&below), 0b10);
    // ITS COMING INSIDE THE WINDOW: it is asked nothing. And a millisecond before the window's end, by this
    // device's clock from the word on, nothing still.
    assert_eq!(nick.room.peer_came(0, word + 60 * S, 64), vec![]);
    let end = word + ROOM_ANSWER_WINDOW_MS;
    assert_eq!(nick.room.again(2, end - 1, 64), vec![]);
    assert_eq!(nick.room.goes_to(&below), 0b10);
    // AT ITS END it is asked as one that came: for the notes made since, for the lines written since (those
    // above the newest the device holds), and by the request that stands, which waits for it too from now.
    let newest = key(&answer.lines[0]);
    let since = asks(&[], Some((Some(newest), LAST)), 64);
    assert_eq!(
        nick.room.again(2, end, 64),
        vec![(0, notes_ask(0, LAST)), (0, since), (0, below.clone())]
    );
    assert_eq!(nick.room.goes_to(&below), 0b11);
    // Once: it is shut no longer, and nothing more is said for it.
    assert_eq!(nick.room.again(2, end + S, 64), vec![]);
}

/// THE MARGIN OF A COMING. A peer that has fewer asks left in its
/// window than a coming takes at most is asked NOTHING at its coming,
/// and is shut from then on: no coming is begun that the window would
/// cut short. A device that holds nothing asks a peer that comes for
/// the notes alone, one ask a coming: 992 comings are asked, and at the
/// 993rd four asks are left where a coming takes up to five.
#[test]
fn a_peer_with_fewer_asks_left_than_a_coming_takes_is_asked_nothing_at_its_coming_and_is_shut() {
    assert_eq!((PEER_ASKS, ROOM_COMING_ASKS), (996, 5));
    let mut nick = Device::new(8, false);
    for coming in 0..=PEER_ASKS - ROOM_COMING_ASKS {
        assert_eq!(nick.room.peer_came(0, NOW, 64), [notes_ask(0, LAST)], "{coming}");
    }
    // THE NEXT COMING IS ASKED NOTHING, with four asks left of the window.
    assert_eq!(nick.room.peer_came(0, NOW, 64), vec![]);
    // AND THE PEER IS SHUT: nothing that is due goes to it, a page is told "not now", and when its window
    // has passed it is asked as one that came.
    let end = NOW + ROOM_ANSWER_WINDOW_MS;
    assert_eq!(nick.room.ask(1, NOW, 64), None);
    assert_eq!(nick.room.earlier(1, NOW, WAIT), Earlier::NotNow { again_ms: end });
    assert_eq!(nick.room.again(1, end - 1, 64), vec![]);
    assert_eq!(nick.room.again(1, end, 64)[0], (0, notes_ask(0, LAST)));
}

/// THE ASKER'S CLOCK WENT BACK. A peer is shut for one window of the
/// device's own clock. Where that clock shows an earlier time than the
/// window began at, the window is read as beginning at the time shown,
/// AT THE MOMENT THE DEVICE ASKS WHAT IS DUE, whoever is there then: so
/// the peer is shut for no longer than a window from that time, though
/// it was not there when the clock was seen to have gone back.
#[test]
fn a_clock_that_went_back_shuts_a_peer_for_no_longer_than_a_window_from_the_time_it_shows() {
    let mut nick = Device::new(8, false);
    assert_eq!(nick.room.peer_came(0, NOW, 64), [notes_ask(0, LAST)]);
    // PEER 0 SAYS THE WORD: it is shut for a window from now. Then it goes.
    let writes = nick.room.refused(0, NOW);
    nick.write(writes);
    nick.peer_left(0);
    let end = NOW + ROOM_ANSWER_WINDOW_MS;
    assert_eq!(nick.room.peer_came(0, end - 1, 64), vec![]);
    // THE CLOCK GOES BACK TWO HOURS, and the device asks what is due, with nobody there: nothing.
    let back = NOW - 2 * ROOM_ANSWER_WINDOW_MS;
    assert_eq!(nick.room.again(0, back, 64), vec![]);
    // A WINDOW FROM THE TIME SHOWN THEN, to the millisecond, the peer that comes is asked: an hour before
    // the time it was shut at.
    let then = back + ROOM_ANSWER_WINDOW_MS;
    assert_eq!(nick.room.peer_came(0, then - 1, 64), vec![]);
    assert_eq!(nick.room.peer_came(0, then, 64), [notes_ask(0, LAST)]);
}

/// WHILE EVERY PEER THERE IS TO ASK IS SHUT, WHAT LIES EARLIER IS "NOT
/// NOW", WITH THE TIME. In the two places where a page was told
/// something else: where no request was made, because nobody could be
/// asked (it read "more"); and where the request ended because every
/// peer said that it answers no more (it read "nothing earlier", of
/// peers that had said only "not now"). The time is the earliest at
/// which one of them is asked again, by this device's clock; from that
/// time on the word is "more", and where the device then asks what is
/// due, the peer is asked. Nothing asks by itself.
#[test]
fn while_every_peer_is_shut_what_lies_earlier_is_not_now_with_the_time_one_is_asked_again() {
    // NO REQUEST WAS MADE. The one peer said the word before anything was asked for what lies below.
    let mut nick = Device::new(64, false);
    assert_eq!(nick.room.earlier(1, NOW, WAIT), Earlier::More);
    let word = NOW + S;
    let writes = nick.room.refused(0, word);
    nick.write(writes);
    assert_eq!(nick.room.ask(1, word, 64), None);
    let end = word + ROOM_ANSWER_WINDOW_MS;
    let not_now = Earlier::NotNow { again_ms: end };
    assert_eq!(nick.room.earlier(1, word, WAIT), not_now);
    assert_eq!(nick.room.earlier(1, end - 1, WAIT), not_now);
    // (A clock that went back shuts no peer for longer than a window from the time it shows.)
    let back = word - 10 * S;
    assert_eq!(nick.room.earlier(1, back, WAIT), Earlier::NotNow { again_ms: back + ROOM_ANSWER_WINDOW_MS });
    // WITH A PEER THAT IS NOT SHUT there is somebody to ask, and there may be more.
    assert_eq!(nick.room.earlier(2, word, WAIT), Earlier::More);
    // AT THAT TIME the word is "more"; reading asks nothing. Where the device asks what is due, the peer
    // is asked as one that came, and then for everything: the request is open.
    assert_eq!(nick.room.earlier(1, end, WAIT), Earlier::More);
    assert_eq!(nick.room.again(1, end, 64), [(0, notes_ask(0, LAST))]);
    assert_eq!(nick.room.ask(1, end, 64), Some(asks(&[], Some(ALL), 64)));
    assert_eq!(nick.room.earlier(1, end, WAIT), Earlier::Arriving);

    // AFTER A CLOCK WENT BACK THE TIME FIRST TOLD IS NOT KEPT, and the peer is asked no earlier than it
    // while the clock runs on. The clock shows two hours before the word: a reading says a window from
    // then. Half an hour on the device asks what is due (nothing: the peer is shut), and that asking
    // writes where the window begins. At the time first told the word is "not now" still, with half an
    // hour to go, and nobody is asked; a window after that asking the peer is asked.
    let mut nick = Device::new(64, false);
    let writes = nick.room.refused(0, word);
    nick.write(writes);
    let (hour, back) = (ROOM_ANSWER_WINDOW_MS, word - 2 * ROOM_ANSWER_WINDOW_MS);
    assert_eq!(nick.room.earlier(1, back, WAIT), Earlier::NotNow { again_ms: back + hour });
    assert!(nick.room.again(1, back + hour / 2, 64).is_empty());
    let told = Earlier::NotNow { again_ms: back + hour / 2 + hour };
    assert_eq!(nick.room.earlier(1, back + hour, WAIT), told);
    assert!(nick.room.again(1, back + hour, 64).is_empty());
    assert_eq!(nick.room.again(1, back + hour / 2 + hour, 64), [(0, notes_ask(0, LAST))]);

    // THE REQUEST ENDED ON THE PEERS' WORD. Two peers are asked for everything; each says that it answers
    // no more, a second apart. While one of them is waited for, the request is open.
    let mut nick = Device::new(64, false);
    let request = nick.room.ask(2, NOW, 64).unwrap();
    assert_eq!((nick.room.goes_to(&request), nick.room.earlier(2, NOW, WAIT)), (0b11, Earlier::Arriving));
    let writes = nick.room.refused(0, NOW + S);
    nick.write(writes);
    assert_eq!(nick.room.earlier(2, NOW + S, WAIT), Earlier::Arriving);
    let writes = nick.room.refused(1, NOW + 2 * S);
    nick.write(writes);
    // It is over, and no peer gave anything: NOT "nothing earlier", for none of them said so. The time is
    // the first peer's, which said the word first.
    let end = NOW + S + ROOM_ANSWER_WINDOW_MS;
    let not_now = Earlier::NotNow { again_ms: end };
    assert_eq!(nick.room.earlier(2, NOW + 2 * S, WAIT), not_now);
    assert_eq!(nick.room.earlier(2, end - 1, WAIT), not_now);
    assert_eq!((nick.room.ask(2, end - 1, 64), nick.room.again(2, end - 1, 64)), (None, vec![]));
    // At that time: more. The first peer is asked again where the device asks what is due, the second a
    // second later; and with one of them asked the page reads what the asking comes to, not "not now".
    assert_eq!(nick.room.earlier(2, end, WAIT), Earlier::More);
    let again = nick.room.again(2, end, 64);
    assert!(!again.is_empty() && again.iter().all(|(from, _)| *from == 0), "{again:?}");
    assert!(!matches!(nick.room.earlier(2, end, WAIT), Earlier::NotNow { .. }));
}

// ------------------------------------- a peer's coming touches that peer alone

/// A DEVICE AMONG PEERS, for the checks of WHO IS ASKED WHAT. Every ask it
/// makes is counted for each peer it is sent to; peers 0 and 1 answer
/// from what one device that was there holds; and a number that has no
/// link is told to have left after every ask that goes to it, as the
/// caller of a held room must.
struct Among {
    nick: Device,
    /// How many asks were sent to each peer, by its number.
    sent: [usize; 3],
    /// The asks on their way, the oldest first, each with its peer.
    on_way: Vec<(u32, RoomAsk)>,
    /// The peers that are there, by their numbers.
    there: [bool; 3],
    /// A peer that is there and answers nothing.
    silent: Option<u32>,
    /// How often each line was given to the device in an answer, by its
    /// place.
    given: BTreeMap<RoomKey, usize>,
    writer: fn(Account, u32, u64, u32) -> Option<Writer>,
}

impl Among {
    fn new(nick: Device, writer: fn(Account, u32, u64, u32) -> Option<Writer>) -> Among {
        Among {
            nick,
            sent: [0; 3],
            on_way: vec![],
            there: [false; 3],
            silent: None,
            given: BTreeMap::new(),
            writer,
        }
    }

    /// The numbers the caller has given out: one more than the highest
    /// that is there.
    fn peers(&self) -> u32 {
        self.there.iter().rposition(|there| *there).map_or(0, |n| n as u32 + 1)
    }

    fn send(&mut self, to: u32, ask: RoomAsk) {
        self.sent[to as usize] += 1;
        self.on_way.push((to, ask));
    }

    /// What is due for every peer is asked, of each peer it goes to.
    fn due(&mut self) {
        let peers = self.peers();
        while let Some(ask) = self.nick.room.ask(peers, NOW, 64) {
            let to = self.nick.room.goes_to(&ask);
            for peer in (0..peers).filter(|peer| to & (1 << peer) != 0) {
                match self.there[peer as usize] {
                    true => self.send(peer, ask.clone()),
                    false => {
                        let writes = self.nick.room.peer_left(peer, NOW);
                        self.nick.write(writes);
                    }
                }
            }
        }
    }

    /// Peer `from` comes: it is asked what the device says to ask it.
    fn comes(&mut self, from: u32) {
        self.there[from as usize] = true;
        for ask in self.nick.room.peer_came(from, NOW, 64) {
            self.send(from, ask);
        }
        self.due();
    }

    /// Peer `from` goes: what was on its way to it is lost.
    fn goes(&mut self, from: u32) {
        self.there[from as usize] = false;
        self.on_way.retain(|(to, _)| *to != from);
        let writes = self.nick.room.peer_left(from, NOW);
        self.nick.write(writes);
        self.due();
    }

    /// The oldest ask on its way to a peer that answers is answered, from
    /// what `there` holds, and what follows from the answer is asked.
    /// False: none is on its way to such a peer.
    fn step(&mut self, there: &Device) -> bool {
        let answers = |(to, _): &(u32, RoomAsk)| Some(*to) != self.silent;
        let Some(next) = self.on_way.iter().position(answers) else {
            return false;
        };
        let (to, ask) = self.on_way.remove(next);
        let answer = there.room.answer(&ask, self.peers(), NOW, WAIT).unwrap();
        for line in &answer.lines {
            *self.given.entry(key(line)).or_default() += 1;
        }
        let took = self.nick.room.take_answer(&ask, &answer, to, NOW, told(self.writer));
        self.nick.write(took.writes);
        if let Some(more) = took.more {
            self.send(to, more);
        }
        self.due();
        true
    }
}

/// A PEER'S COMING TOUCHES THAT PEER ALONE. Two peers stay; a third
/// comes and goes fifty times, at every step of what the device asks the
/// two, and brings nothing. THE TWO ARE ASKED EXACTLY WHAT THEY ARE
/// ASKED WITHOUT THE THIRD: not one ask more. (Once every coming of any
/// peer made the device ask every peer everything again; and each such
/// ask was counted against the device by the peers that answered it.)
#[test]
fn two_peers_that_stay_are_asked_nothing_more_for_a_third_that_comes_and_goes_fifty_times() {
    let alice = who(1);
    let mut there = Device::new(64, true);
    for n in 1..=40u16 {
        let at = THEN + n as u64 * S;
        assert_eq!(there.line(&line(&alice, n, at, &[]), &reads(&alice, 0), Live, at), (KEPT, true));
    }
    // The device holds one line that names a message nobody has: an id that is asked for in vain, and a gap
    // that every peer leaves as it was.
    let comes_with = || {
        let mut nick = Device::new(64, false);
        let top = line(&alice, 50, THEN + 50 * S, &[[9; 16]]);
        assert_eq!(nick.line(&top, &reads(&alice, 0), History, NOW), (KEPT, false));
        Among::new(nick, everyone)
    };
    // WITHOUT THE THIRD: the two come, and each is asked until nothing is left to ask.
    let mut alone = comes_with();
    alone.comes(0);
    alone.comes(1);
    while alone.step(&there) {}
    // WITH THE THIRD, which comes and goes before each step, and on until it came fifty times.
    let mut with = comes_with();
    with.comes(0);
    with.comes(1);
    let mut comings = 0;
    let mut steps = 0;
    loop {
        if comings < 50 {
            with.comes(2);
            with.goes(2);
            comings += 1;
        }
        let stepped = with.step(&there);
        steps += usize::from(stepped);
        if !stepped && comings == 50 {
            break;
        }
    }
    // Both read the room whole, and the same.
    let read: Vec<u16> = (1..=40).chain([50]).collect();
    assert_eq!((alone.nick.shown(NOW), with.nick.shown(NOW)), (read.clone(), read));
    // (The third came at every step there was, and after.)
    assert!(steps < 50, "{steps}");
    // WHAT EACH PEER WAS ASKED, counted: the two the same with the third as without, and the third each time
    // it came (the notes, the lines written since, and what the others were asked in vain or are waited for).
    assert_eq!(alone.sent, [5, 5, 0]);
    assert_eq!(with.sent[..2], alone.sent[..2]);
    // (Three asks at each of its first eight comings, while an ask of the two was waited for; four from
    // then on, its own for what the two were asked in vain among them.)
    assert_eq!(with.sent[2], 8 * 3 + 42 * 4);
}

/// A WALK DOWNWARD WITH ONE PEER IS NOT BEGUN AGAIN BECAUSE ANOTHER CAME.
/// The peer that gave a run of refused lines is followed down by itself
/// (the wall of long lines of a member that has left). While it is
/// followed, another peer comes, and answers nothing. The first peer's
/// next answer is taken for the ask that was open for it, and it is asked
/// exactly as often as with nobody else there.
#[test]
fn a_walk_downward_with_one_peer_is_not_begun_again_by_another_peers_coming() {
    let there = behind_a_wall();
    let read: Vec<u16> = (1..=20).chain(31..=43).collect();
    // WITH NOBODY ELSE.
    let mut alone = Among::new(Device::new(256, false), after_leaving);
    alone.comes(0);
    while alone.step(&there) {}
    assert_eq!(alone.nick.shown(NOW), read);
    // ANOTHER PEER COMES when the walk has begun (after the first answer), stays, and answers nothing.
    let mut with = Among::new(Device::new(256, false), after_leaving);
    with.comes(0);
    // (The first answer is the one to the first ask for lines; the ask for the notes alone goes before it.)
    assert!(with.step(&there) && with.step(&there));
    // (Its own ask, for what lies below the lowest line of the wall that it gave, is the next on its way.)
    let own = with.on_way[0].1.clone();
    let floor = with.nick.head().floor.unwrap();
    assert!(own.range.is_some_and(|range| range.after.is_none() && range.before < floor));
    with.silent = Some(1);
    with.comes(1);
    // The ask that was open for peer 0 is open still, and its answer is taken: lines of the wall are judged.
    let wall = there.room.answer(&own, 2, NOW, WAIT).unwrap();
    let took = with.nick.room.clone().take_answer(&own, &wall, 0, NOW, told(after_leaving));
    assert!(!took.lines.is_empty());
    assert!(!took.lines.contains(&Outcome::Left(Why::NotAsked)), "{:?}", took.lines);
    while with.step(&there) {}
    with.goes(1);
    while with.step(&there) {}
    assert_eq!(with.nick.shown(NOW), read);
    // PEER 0 WAS ASKED EXACTLY AS OFTEN AS WITH NOBODY ELSE THERE.
    assert_eq!(alone.sent, [4, 0, 0]);
    assert_eq!(with.sent[0], alone.sent[0]);
}

// ------------------------------------------------------- no line is fetched twice

impl Among {
    /// The lines that were given to the device `times` times: how many
    /// that are not of the wall, and the wall's by their counters (21 to
    /// 30; every other line has counter 0).
    fn given(&self, times: usize) -> (usize, Vec<u16>) {
        let its = self.given.iter().filter(|(_, given)| **given == times);
        let ticks: Vec<u16> = its.map(|(key, _)| key.tick).collect();
        let wall: Vec<u16> = ticks.iter().copied().filter(|tick| *tick != 0).collect();
        (ticks.len() - wall.len(), wall)
    }

    /// Every ask on its way is answered, and what follows: peer 0 from
    /// what `first` holds, every other peer from what `other` holds.
    fn run(&mut self, first: &Device, other: &Device) {
        while let Some((to, _)) = self.on_way.first() {
            let there = if *to == 0 { first } else { other };
            assert!(self.step(there));
        }
    }
}

/// NO LINE IS FETCHED TWICE. One honest peer and nobody else, behind a
/// run of lines the judge refuses: EVERY LINE THE PEER HOLDS IS GIVEN
/// EXACTLY ONCE, the refused ones too, and the peer is asked exactly as
/// often as that takes. (Once the floor was asked again of the peer that
/// was followed down, and again when its own asks had reached the
/// bottom: the answer was the wall again, and the peer was followed down
/// a second time through lines the device held. Every line below the
/// wall was fetched twice.)
#[test]
fn below_a_wall_one_peer_gives_every_line_once_and_is_asked_no_oftener_than_that_takes() {
    let there = behind_a_wall();
    let read: Vec<u16> = (1..=20).chain(31..=43).collect();
    let mut nick = Among::new(Device::new(256, false), after_leaving);
    nick.comes(0);
    // The ask for the notes and the first ask are answered. The first answer ends in the wall (lines 43 to 31
    // and six of the ten): the peer is asked from under the lowest line it gave, by an ask of its own, AND IS
    // NOT SENT THE REQUEST for what lies below the new floor. That waits for it: the page is told that more is
    // on its way, and nothing else is asked.
    assert!(nick.step(&there) && nick.step(&there));
    assert_eq!(nick.nick.head().floor, Some(key(&line(&who(1), 31, THEN + 31 * S, &[]))));
    let own = asks(&[], Some((None, key(&of_the_wall(25)))), 64);
    assert_eq!(nick.on_way, [(0, own)]);
    assert_eq!(nick.nick.room.earlier(1, NOW, WAIT), Earlier::Arriving);
    assert_eq!(nick.nick.room.ask(1, NOW, 64), None);
    while nick.step(&there) {}
    assert_eq!(nick.nick.shown(NOW), read);
    // EVERY LINE WAS GIVEN ONCE: the 33 that are read and the ten of the wall.
    assert_eq!((nick.given.len(), nick.given(1)), (43, (33, (21..=30).collect())));
    // FOUR ASKS, counted: for the notes; the first; and two of the peer's own, which brought the other four
    // of the wall with lines 20 to 1, and nothing.
    assert_eq!(nick.sent, [4, 0, 0]);
    // Its own asking ended with nothing more: nothing lies before the oldest line the page shows, and nothing
    // is left to ask.
    assert_eq!(nick.nick.room.earlier(1, NOW, WAIT), Earlier::None);
    assert_eq!(nick.nick.room.ask(1, NOW, 64), None);
    assert!(nick.on_way.is_empty());
}

/// EACH PEER BY ITSELF, AND ONCE. A second peer that holds the same comes
/// when the first was followed down to the bottom. It is asked for all it
/// holds below the floor, like every peer: what the first gave is not
/// spared it (the device would have to believe the first that nothing
/// lies between the lines it gave). THE FIRST IS ASKED NOTHING MORE.
/// When the first comes again, what the device held about it is
/// forgotten, and it is followed down again.
#[test]
fn each_peer_is_followed_down_by_itself_and_the_one_that_was_is_asked_nothing_more() {
    let there = behind_a_wall();
    let mut nick = Among::new(Device::new(256, false), after_leaving);
    nick.comes(0);
    while nick.step(&there) {}
    assert_eq!(nick.sent, [4, 0, 0]);
    // THE SECOND PEER is asked: for the notes; for the lines written since; the request for what lies below
    // the floor, which stands and takes it in (seven of the wall come); and two of its own (the wall's other
    // three with lines 20 to 1; and nothing). Five, and the first peer nothing.
    nick.comes(1);
    while nick.step(&there) {}
    assert_eq!(nick.sent, [4, 5, 0]);
    // What it gave came a second time: the wall, and the twenty lines under it. Nothing above the floor.
    assert_eq!((nick.given(2), nick.given(1)), ((20, (21..=30).collect()), (13, vec![])));
    // THE FIRST PEER COMES AGAIN, and is asked as the second was: five.
    nick.goes(0);
    nick.comes(0);
    while nick.step(&there) {}
    assert_eq!(nick.sent, [9, 5, 0]);
    assert_eq!((nick.given(3), nick.given(1)), ((20, (21..=30).collect()), (13, vec![])));
    let read: Vec<u16> = (1..=20).chain(31..=43).collect();
    assert_eq!(nick.nick.shown(NOW), read);
}

/// A PEER THAT LEAVES WHILE IT IS FOLLOWED DOWN is waited for no longer,
/// and what its leaving cut is brought by the next peer.
#[test]
fn a_peer_that_leaves_while_it_is_followed_down_is_waited_for_no_longer() {
    let there = behind_a_wall();
    let mut nick = Among::new(Device::new(256, false), after_leaving);
    nick.comes(0);
    // The notes and the first answer: its own ask is on its way, and the request waits for it.
    assert!(nick.step(&there) && nick.step(&there));
    assert_eq!(nick.nick.room.earlier(1, NOW, WAIT), Earlier::Arriving);
    // It leaves: its ask is lost, and the request waits for nobody.
    nick.goes(0);
    assert!(nick.on_way.is_empty());
    assert_eq!(nick.nick.room.earlier(1, NOW, WAIT), Earlier::None);
    // The next peer: the notes, the lines written since, the request, and two of its own. (The first was
    // sent three: the notes, the first ask and its own, which was lost.)
    nick.comes(1);
    assert_eq!(nick.nick.room.earlier(2, NOW, WAIT), Earlier::Arriving);
    while nick.step(&there) {}
    assert_eq!(nick.sent, [3, 5, 0]);
    let read: Vec<u16> = (1..=20).chain(31..=43).collect();
    assert_eq!(nick.nick.shown(NOW), read);
    // Six of the wall were given by both; every other line once.
    assert_eq!((nick.given(2), nick.given(1)), ((0, (25..=30).collect()), (33, (21..=24).collect())));
}

/// A PEER THAT WAS FOLLOWED DOWN IS SENT NO REQUEST FOR A LOWER FLOOR.
/// A hundred lines lie below the wall. The first peer is followed down
/// through them. Then a peer comes that holds the room WITHOUT the
/// wall's lines: its answers come in their turn, and the floor comes
/// down, in three steps. The requests for the new floors go to that
/// peer alone: the first gave all it holds below, and gives no line of
/// it again.
#[test]
fn a_peer_that_was_followed_down_is_sent_no_request_when_the_floor_comes_down() {
    let there = walled(101..=200, &[]);
    // A device that came later holds what a newcomer reads there: everything but the wall.
    let mut later = Device::new(256, false);
    let lines = (101..=200).map(|n| under_the_wall(n, 200));
    for line in lines.chain((31..=43).map(|n| line(&who(1), n, THEN + n as u64 * S, &[]))) {
        assert_eq!(later.line(&line, &reads(&who(1), 0), History, NOW), (KEPT, false));
    }
    let mut nick = Among::new(Device::new(256, false), after_leaving);
    nick.comes(0);
    nick.run(&there, &later);
    // (The notes, the first, and three of its own: the last brought nothing.)
    assert_eq!(nick.sent, [5, 0, 0]);
    assert_eq!((nick.given.len(), nick.given(1)), (123, (113, (21..=30).collect())));
    let floor = |nick: &Among| nick.nick.head().floor;
    assert_eq!(floor(&nick), Some(key(&line(&who(1), 31, THEN + 31 * S, &[]))));
    // THE OTHER PEER COMES: the notes; the lines written since; the request, which it answers with lines 200
    // to 137; and two requests more, for what lies below line 137 (lines 136 to 101) and below line 101
    // (nothing). THE FIRST PEER IS SENT NONE OF THEM.
    nick.comes(1);
    nick.run(&there, &later);
    assert_eq!(floor(&nick), Some(key(&under_the_wall(101, 200))));
    assert_eq!(nick.sent, [5, 5, 0]);
    // The hundred lines came a second time, from the other peer; no line a third time.
    assert_eq!((nick.given(2), nick.given(1)), ((100, vec![]), (13, (21..=30).collect())));
    assert_eq!(nick.given.len(), 123);
    let read: Vec<u16> = (101..=200).chain(31..=43).collect();
    assert_eq!(nick.nick.shown(NOW), read);
}

/// WHAT THE LINES NAME IS ASKED OF EVERY PEER, of one that is followed
/// down too. The line above the wall names the wall's newest line, as a
/// line written after it does. The request that the peer is not sent
/// asks for nothing by id; the id is asked by itself, of that peer too.
#[test]
fn what_a_line_names_is_asked_of_a_peer_that_is_followed_down_too() {
    let newest = id(&of_the_wall(30));
    let there = walled(1..=20, &[newest]);
    let mut nick = Among::new(Device::new(256, false), after_leaving);
    nick.comes(0);
    assert!(nick.step(&there) && nick.step(&there));
    // On their way to the peer: its own ask, from under the lowest line of the wall that it gave; and the ask
    // for the line that line 31 names. Not the request for what lies below the floor.
    let own = asks(&[], Some((None, key(&of_the_wall(25)))), 64);
    let named = asks(&[newest], None, 64);
    assert_eq!(nick.on_way, [(0, own), (0, named)]);
    while nick.step(&there) {}
    // Five asks. The wall's newest line was given twice (in its turn, and by its id: it is refused, so the
    // device does not know it); every other line once.
    assert_eq!(nick.sent, [5, 0, 0]);
    assert_eq!((nick.given(2), nick.given(1)), ((0, vec![30]), (33, (21..=29).collect())));
    let read: Vec<u16> = (1..=20).chain(31..=43).collect();
    assert_eq!(nick.nick.shown(NOW), read);
}

// ------------------------------------------- the wanted leave room for the range

/// Thirty lines as long as lines can be, of alice, a second apart: what a
/// device that was there holds of them, and their ids, the oldest first.
fn thirty_long() -> (Device, Vec<Id>) {
    let alice = who(1);
    let text = "x".repeat(MAX_ROOM_TEXT);
    let mut peer = Device::new(256, true);
    let mut ids = vec![];
    for n in 1..=30u16 {
        let line = texted(&alice, n, THEN + n as u64 * S, 0, &text);
        assert_eq!(peer.line(&line, &reads(&alice, 0), History, NOW), (KEPT, false));
        ids.push(id(&line));
    }
    (peer, ids)
}

/// THE WANTED LEAVE ROOM FOR THE RANGE. An ask names twenty long lines by
/// their ids. By ids alone, seven fill the answer. With a range of lines
/// too, the wanted go in only while a line of the largest size still goes
/// in after them, and one more by the count: the answer brings a line of
/// the range in its turn, whatever the ask names.
#[test]
fn an_answer_to_an_ask_with_a_range_keeps_room_for_a_line_of_it_whatever_the_ask_names() {
    let (peer, ids) = thirty_long();
    let gives = |wanted: &[Id], range: Option<(Option<RoomKey>, RoomKey)>, most: u32| {
        let answer = peer.room.answer(&asks(wanted, range, most), 1, NOW, WAIT).unwrap();
        let lines: Vec<usize> = answer.lines.iter().map(|line| ids.iter().position(|of| *of == id(line)).unwrap() + 1).collect();
        (lines, answer.whole)
    };
    // By ids alone: seven, and the answer says that it is not whole.
    assert_eq!(gives(&ids[..20], None, 64), ((1..=7).collect(), false));
    // WITH THE RANGE: six of the wanted, and line 30, the newest of the range, in its turn.
    let below = Some((None, RoomKey::LAST));
    assert_eq!(gives(&ids[..20], below, 64), (vec![1, 2, 3, 4, 5, 6, 30], false));
    // BY THE COUNT TOO: of at most three lines, two are of the wanted.
    assert_eq!(gives(&ids[..20], below, 3), (vec![1, 2, 30], false));
    // A wanted line that stands at the newest end of the range comes once, and the range goes on under it.
    assert_eq!(gives(&ids[29..], below, 64), (vec![30, 29, 28, 27, 26, 25, 24], false));
    // A WANTED LINE THAT STAYED OUT FOR THE RANGE IS NOT COUNTED AS GIVEN: the ask names the lines 24 to 30.
    // Six go in; line 30 stays out, and comes as the newest of the range. (Counted as given, it would be
    // passed by there and line 23 would come in its place: a line the asker's floor then stands under.)
    assert_eq!(gives(&ids[23..], below, 64), (vec![24, 25, 26, 27, 28, 29, 30], false));
}

/// A ROW OF LINES THAT NAME LONG LINES FAR BELOW DOES NOT HOLD A NEWCOMER'S
/// FLOOR. Seventy short lines stand above thirty long ones, and each names
/// one of the long ones. A newcomer's first answer ends among the seventy:
/// the lines at its floor name thirty lines it does not know, and it asks
/// for them with what lies below the floor. (Once seven of them filled the
/// answer and nothing came in its turn: the floor stayed, the request was
/// over, the other ids counted as asked in vain, and the newcomer read 71
/// of the 100 lines with nothing left to ask.) Each answer now brings the
/// floor down, and the newcomer reads the room whole.
#[test]
fn a_row_of_lines_that_name_long_lines_far_below_does_not_hold_a_newcomers_floor() {
    let alice = who(1);
    let (mut peer, ids) = thirty_long();
    for k in 1..=70u16 {
        let names = line(&alice, 40 + k, THEN + (40 + k) as u64 * S, &[ids[(k as usize - 1) % 30]]);
        assert_eq!(peer.line(&names, &reads(&alice, 0), History, NOW), (KEPT, false));
    }
    let mut asker = Device::new(256, false);
    let answers = asker.asks_down(&peer, 1, everyone);
    assert_eq!(asker.page(NOW).len(), 100);
    assert_eq!(asker.page(NOW), peer.page(NOW));
    assert_eq!(asker.head().floor.map(|floor| floor.id), Some(ids[0]));
    assert_eq!(asker.room.ask(1, NOW, 64), None);
    // THIRTEEN ANSWERS. (More than the hundred lines fill: a long line that came by its id is given again
    // when the floor comes down to it.)
    assert_eq!(answers, 13);
}

// ------------------------------------ the date the rate admits a line at

/// THE EARLIEST DATE THE RATE ADMITS ONE MORE LINE OF A WRITER AT
/// (`HeldRoom::admits`), held against the rule that a device which comes
/// later goes by (`within_rate`): at the date it says the line stands
/// within its writer's rate by the dates, and at no date tried from the
/// one asked from up to it does it. An own line dated so is taken by
/// every such device.
#[test]
fn the_date_the_rate_admits_one_more_line_at_is_the_earliest_that_stands_within_the_rate() {
    let alice = who(1);
    let every = ROOM_RATE_EVERY_MS;
    // A date ahead of the clock, as the date the chain asks for may be.
    let f = NOW + 20 * S;
    // A device that took lines of alice with these dates as they were written, one a second by its clock
    // (so that each is within her rate as it arrives, whatever its date).
    let holding = |dates: &[u64]| {
        let mut device = Device::new(64, false);
        for (n, at) in dates.iter().enumerate() {
            let now = NOW + n as u64 * every;
            let took = device.line(&line(&alice, n as u16, *at, &[]), &reads(&alice, 0), Live, now);
            assert_eq!(took, (KEPT, true), "{n}");
        }
        device
    };
    let stands = |device: &Device, at: u64| device.room.within_rate(alice.account, at, every);
    // What `admits` says from `from`, held to the rule: tried are `from`, each of her dates from there on,
    // every half interval, and the millisecond before the date it says.
    let earliest = |dates: &[u64], from: u64| {
        let device = holding(dates);
        let at = device.room.admits(alice.account, from, every);
        assert!(at >= from && stands(&device, at), "{dates:?} {from} {at}");
        let mut tried: Vec<u64> = dates.to_vec();
        tried.extend((from..at).step_by(every as usize / 2));
        tried.push(at.saturating_sub(1));
        let early: Vec<u64> = tried.into_iter().filter(|date| (from..at).contains(date)).collect();
        assert!(early.iter().all(|date| !stands(&device, *date)), "{dates:?} {from} {at}");
        at
    };
    // NOTHING OF HERS IS HELD: any date.
    assert_eq!(earliest(&[], f), f);
    // NINE LINES OF ONE DATE: a tenth stands at that date, and before it.
    assert_eq!((earliest(&[f; 9], f), earliest(&[f; 9], f - 5)), (f, f - 5));
    // TEN: the eleventh stands an interval after them, the twelfth two, and so on.
    let mut pile = vec![f; 10];
    for n in 1..=5 {
        let at = earliest(&pile, f);
        assert_eq!(at, f + n * every);
        pile.push(at);
    }
    // (Asked from before the ten: an interval before them a line stands; any nearer, only after them.)
    assert_eq!(
        (earliest(&[f; 10], f - every), earliest(&[f; 10], f - every + 1)),
        (f - every, f + every)
    );
    // BETWEEN HER OWN LINES, where the rate has room: three lines and one far later.
    let apart = [f, f, f, f + 90 * every];
    assert_eq!((earliest(&apart, f - 7), earliest(&apart, f + 7)), (f - 7, f + 7));
    // TWO TENS FAR APART: an eleventh line stands an interval after the first ten, between the two.
    let mut two: Vec<u64> = vec![f; 10];
    two.extend([f + 60 * every; 10]);
    assert_eq!(earliest(&two, f), f + every);
    // TWO TENS FIVE INTERVALS APART (taken as they arrived: by their dates they are more than the rate
    // already): no line stands between them, and one more stands only where the rate has caught up.
    let mut close: Vec<u64> = vec![f; 10];
    close.extend([f + 5 * every; 10]);
    assert_eq!(earliest(&close, f), f + 11 * every);
    // ANOTHER WRITER'S LINES do not count.
    let device = holding(&[f; 10]);
    let bob = who(2);
    assert_eq!(device.room.admits(bob.account, f, every), f);
    // AND A LONGER INTERVAL asks for as much more.
    assert_eq!(device.room.admits(alice.account, f, 5 * every), f + 5 * every);
    // THE DEVICE THAT COMES LATER: given the ten and the five that follow them at the dates the rate admits,
    // it takes all fifteen; given the fifteen at the one date, it leaves five.
    let comes = |dates: &[u64]| {
        let lines: Vec<RoomLine> = dates.iter().enumerate().map(|(n, at)| line(&alice, n as u16, *at, &[])).collect();
        let mut late = Device::new(64, false);
        let ask = late.room.ask(1, NOW + 3600 * S, 64).unwrap();
        let answer = RoomAnswer {
            lines,
            ..nothing(false)
        };
        let took = late.room.take_answer(&ask, &answer, 0, NOW + 3600 * S, told(everyone));
        took.lines.iter().filter(|what| **what == KEPT).count()
    };
    assert_eq!((comes(&pile), comes(&[f; 15])), (15, 10));
}

//! A public room beyond its lines: the signed note that a message is taken
//! back or is the pinned one (`chat_core::clear`), what a device that
//! receives a line or a note believes of it, and what it knows of the
//! messages before the oldest it holds (`chat_core::room`).

use super::common;
use chat_core::clear::{
    make_room_line, make_room_note, room_line_id, room_line_signed, room_line_work_of,
    room_note_id, sign_room_line, sign_room_note, ClearError,
};
use chat_core::keys::{verify_digest, PinnedKey};
use chat_core::room::{
    believe_note, earlier, judge_line, judge_note, line_end, missing, Accepted, Arrival, Asked,
    Before, Dropped, Earlier, Judged, Pinned, Rate, Reception, Room, Standing, Start, WorkAsked,
    RIGHT_DELETE, RIGHT_PIN,
};
use chat_core::schema::{self, Carrier, ChatWire};
use chat_core::wire::*;
use chat_core::work::Work;
use common::*;
use psibase_client_plugin::message::open_envelope;
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

/// SHA-256 of a label's text and then the bytes.
fn under(label: &str, bytes: &[u8]) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(label.as_bytes());
    h.update(bytes);
    h.finalize().into()
}

const SALT: [u8; 16] = [7; 16];
/// The id of a line that no device here holds.
const MESSAGE: [u8; 16] = [9; 16];

fn note(by: &Who, what: RoomNoteWhat) -> RoomNote {
    make_room_note(&by.id, named("lobby"), by.account, by.version, 1000, what).unwrap()
}

/// "The line with this id is taken back", with nothing to show who wrote
/// that line.
fn takes_back(id: [u8; 16]) -> RoomNoteWhat {
    RoomNoteWhat::Delete(RoomDelete { id, signed: None })
}

/// The same of this line, with the 32 bytes its author signed.
fn takes_back_own(line: &RoomLine) -> RoomNoteWhat {
    RoomNoteWhat::Delete(RoomDelete {
        id: room_line_id(&line.line).unwrap(),
        signed: Some(room_line_signed(&line.line).unwrap()),
    })
}

/// A note as its author's key signs it, whatever it says: made by hand,
/// past what `make_room_note` makes.
fn signed_by_hand(by: &Who, note: RoomNoteSigned) -> RoomNote {
    let sig = by
        .id
        .sign_digest(&under("psibase chat/1/room-note", &psio::to_pssz(&note)));
    RoomNote { note, sig }
}

#[test]
fn a_room_note_is_clear_and_signed_by_its_author_under_a_label_of_its_own() {
    let (alice, bob) = (who(1), who(2));
    let delete = note(&alice, takes_back(MESSAGE));
    assert_eq!(
        delete.note,
        RoomNoteSigned {
            room: named("lobby").clone(),
            author: alice.account,
            author_version: 1,
            at_ms: 1000,
            tick: 0,
            what: RoomNoteWhat::Delete(RoomDelete {
                id: MESSAGE,
                signed: None
            }),
        }
    );
    assert_eq!(note_believed(&delete, &alice.pin()), Ok(()));
    // THE LABEL, spelled here as it is published: what is signed is SHA-256 of it and then the packed note.
    assert!(verify_digest(
        &alice.pin().sign,
        &under("psibase chat/1/room-note", &pack(&delete.note).unwrap()),
        &delete.sig
    ));
    // Each thing a note says goes through the envelope, clear, as a room's log will carry it.
    let shown = RoomNoteWhat::Delete(RoomDelete {
        id: MESSAGE,
        signed: Some([5; 32]),
    });
    for what in [
        takes_back(MESSAGE),
        shown.clone(),
        RoomNoteWhat::Pin(Some(MESSAGE)),
        RoomNoteWhat::Pin(None),
    ] {
        let note = note(&alice, what.clone());
        assert_eq!(note_believed(&note, &alice.pin()), Ok(()), "{what:?}");
        let packed = schema::pack(&ChatWire::RoomNote(note.clone())).unwrap();
        assert!(!open_envelope(&packed).unwrap().sealed);
        assert_eq!(
            schema::open(Carrier::Room, &packed),
            Ok((ChatWire::RoomNote(note), None)),
            "{what:?}"
        );
    }
    // Anything changed: the room, its time, the line it names, what it says of it; the 32 bytes it hands on,
    // given, taken away, or others; and, of a note that pins, that it pins. And nothing changed, but another's
    // signature under the author's name.
    let forged = signed_by_hand(&bob, delete.note.clone());
    let own = note(&alice, shown);
    let pin = note(&alice, RoomNoteWhat::Pin(Some(MESSAGE)));
    let changed: Vec<_> = [
        (
            &delete,
            (|n| n.note.room = named("other").clone()) as fn(&mut RoomNote),
        ),
        (&delete, |n| n.note.at_ms += 1),
        (&delete, |n| n.note.what = takes_back([8; 16])),
        (&delete, |n| n.note.what = RoomNoteWhat::Pin(Some(MESSAGE))),
        (&delete, |n| {
            n.note.what = RoomNoteWhat::Delete(RoomDelete {
                id: MESSAGE,
                signed: Some([5; 32]),
            })
        }),
        (&own, |n| n.note.what = takes_back(MESSAGE)),
        (&own, |n| {
            n.note.what = RoomNoteWhat::Delete(RoomDelete {
                id: MESSAGE,
                signed: Some([6; 32]),
            })
        }),
        (&pin, |n| n.note.what = RoomNoteWhat::Pin(None)),
    ]
    .into_iter()
    .map(|(of, change)| {
        let mut changed = of.clone();
        change(&mut changed);
        changed
    })
    .chain([forged])
    .map(|note| note_believed(&note, &alice.pin()))
    .collect();
    assert_eq!(changed, [unsigned(ClearError::BadSignature); 9]);
    // Another account's key; another version of the author's key row.
    assert_eq!(
        note_believed(&delete, &bob.pin()),
        unsigned(ClearError::WrongSender)
    );
    let mut later = alice.pin();
    later.version = 2;
    assert_eq!(
        note_believed(&delete, &later),
        unsigned(ClearError::WrongKeyVersion)
    );
    // A room's name is 3 to 32 bytes. No note is made of another; and one its author signed by hand is none.
    let make = |room: &str| {
        make_room_note(
            &alice.id,
            named(room),
            alice.account,
            1,
            1000,
            RoomNoteWhat::Pin(None),
        )
        .map(|note| note.note.room)
    };
    assert_eq!(
        [
            make("ab"),
            make("abc"),
            make(&"r".repeat(MAX_ROOM_NAME)),
            make(&"r".repeat(MAX_ROOM_NAME + 1))
        ],
        [
            Err(ClearError::Malformed),
            Ok(named("abc").clone()),
            Ok(named(&"r".repeat(MAX_ROOM_NAME)).clone()),
            Err(ClearError::Malformed)
        ]
    );
    let by_hand: Vec<_> = ["ab".to_string(), "r".repeat(MAX_ROOM_NAME + 1)]
        .into_iter()
        .map(|room| {
            let note = signed_by_hand(
                &alice,
                RoomNoteSigned {
                    room: named(&room).clone(),
                    ..delete.note.clone()
                },
            );
            note_believed(&note, &alice.pin())
        })
        .collect();
    assert_eq!(by_hand, [unsigned(ClearError::Malformed); 2]);
    // The largest note there is (a line taken back by its own author, with the 32 bytes): signed, packed on
    // its own, and whole through the room's carrier.
    let largest = make_room_note(
        &alice.id,
        named(&"r".repeat(MAX_ROOM_NAME)),
        alice.account,
        u32::MAX,
        u64::MAX,
        RoomNoteWhat::Delete(RoomDelete {
            id: MESSAGE,
            signed: Some([5; 32]),
        }),
    )
    .unwrap();
    assert_eq!(
        unpack::<RoomNote>(&pack(&largest).unwrap()),
        Ok(largest.clone())
    );
    let packed = schema::pack(&ChatWire::RoomNote(largest.clone())).unwrap();
    assert_eq!(
        schema::open(Carrier::Room, &packed),
        Ok((ChatWire::RoomNote(largest), None))
    );
}

// ------------------------------------------------- what a device believes

const ROOM: &str = "lobby";
const NOW: u64 = 1_700_000_000_000;
/// A moderator's rights, as the chain keeps them: delete, ban, invite. Not
/// pin.
const MODERATOR: u32 = 2 | 4 | 8;

fn member() -> Standing {
    Standing {
        member: true,
        joined_ms: 0,
        removed: false,
        rights: 0,
    }
}

/// What a device knows when something of a member's reaches it live, now,
/// in a room where everybody writes at once: with `key`, the writer's.
fn reception(key: &PinnedKey) -> Reception<'_> {
    Reception {
        room: Room {
            name: named(ROOM),
            admins_only: false,
            wait_ms: 0,
            timer: 0,
            every_ms: ROOM_RATE_EVERY_MS,
            work: Default::default(),
        },
        key,
        replaced_ms: None,
        set_ms: 0,
        standing: member(),
        arrival: Arrival::Live,
        now_ms: NOW,
        seen: false,
        rate: Rate::default(),
        by_right: Rate::default(),
    }
}

/// The judge's word on what it took live, its writer's rate after it this.
fn live(rate: Rate) -> Judged {
    Judged::Accepted(Accepted {
        arrival: Arrival::Live,
        rate,
        by_right: Rate::default(),
    })
}

/// The same on what it took as history: the rate is the one handed in.
fn history(rate: Rate) -> Judged {
    Judged::Accepted(Accepted {
        arrival: Arrival::History,
        rate,
        by_right: Rate::default(),
    })
}

/// This many on account since `NOW`.
fn counted(count: u32) -> Rate {
    Rate {
        count,
        since_ms: NOW,
    }
}

fn line(by: &Who, at_ms: u64) -> RoomLine {
    make_room_line(
        &by.id,
        named(ROOM),
        SALT,
        by.account,
        by.version,
        at_ms,
        0,
        "hello",
        None,
        &[],
    )
    .unwrap()
}

fn note_at(by: &Who, at_ms: u64, what: RoomNoteWhat) -> RoomNote {
    make_room_note(&by.id, named(ROOM), by.account, by.version, at_ms, what).unwrap()
}

/// The rate of a writer after one line at `NOW` and none before.
fn once() -> Judged {
    live(counted(1))
}

/// The same of a note by a right its author holds, written at `NOW`: the
/// count of such notes moved, and the writer's rate did not.
fn once_by_right() -> Judged {
    Judged::Accepted(Accepted {
        arrival: Arrival::Live,
        rate: Rate::default(),
        by_right: counted(1),
    })
}

/// The same, for what comes later from a device that kept it.
fn as_history(at: Reception) -> Reception {
    Reception {
        arrival: Arrival::History,
        ..at
    }
}

/// What a verdict on a writer's first, written at `NOW`, is when it comes as
/// history: the same, but that no rate is counted.
fn kept(live: Judged) -> Judged {
    match live {
        Judged::Accepted(_) => history(Rate::default()),
        dropped => dropped,
    }
}

#[test]
fn a_line_is_accepted_from_a_member_and_dropped_for_each_thing_that_is_not_so() {
    let (alice, bob) = (who(1), who(2));
    let (key, other) = (alice.pin(), bob.pin());
    let mut later = alice.pin();
    later.version = 2;
    let at = reception(&key);
    let good = line(&alice, NOW);
    assert_eq!(judge_line(&good, &at), once());
    let mut changed = good.clone();
    changed.line.text.push('!');
    let gone = Standing {
        removed: true,
        ..member()
    };
    let stranger = Standing {
        member: false,
        ..member()
    };
    let elsewhere = Room {
        name: named("other"),
        ..at.room
    };
    for (what, line, at, why) in [
        (
            "its id was seen",
            &good,
            Reception { seen: true, ..at },
            Dropped::Seen,
        ),
        (
            "another account's key",
            &good,
            Reception { key: &other, ..at },
            Dropped::Unsigned(ClearError::WrongSender),
        ),
        (
            "another version of the key row",
            &good,
            Reception { key: &later, ..at },
            Dropped::Unsigned(ClearError::WrongKeyVersion),
        ),
        (
            "changed after it was signed",
            &changed,
            at,
            Dropped::Unsigned(ClearError::BadSignature),
        ),
        (
            "signed for another room",
            &good,
            Reception {
                room: elsewhere,
                ..at
            },
            Dropped::OtherRoom,
        ),
        (
            "its author was removed",
            &good,
            Reception {
                standing: gone,
                ..at
            },
            Dropped::Removed,
        ),
        (
            "its author is no member",
            &good,
            Reception {
                standing: stranger,
                ..at
            },
            Dropped::NotMember,
        ),
    ] {
        let judged = judge_line(line, &at);
        assert_eq!(judged, Judged::Dropped(why), "{what}");
        // History skips the clock's earlier side and the rate, and nothing else.
        let later = judge_line(line, &as_history(at));
        assert_eq!(later, Judged::Dropped(why), "{what}, as history");
    }
}

#[test]
fn only_what_was_accepted_live_is_passed_on() {
    assert!(once().passed_on() && once().accepted());
    // HISTORY IS TAKEN AND NEVER PASSED ON: the same line, judged as it comes from a device that kept it.
    let alice = who(1);
    let key = alice.pin();
    let old = judge_line(&line(&alice, NOW), &as_history(reception(&key)));
    assert_eq!(old, history(Rate::default()));
    assert_eq!((old.accepted(), old.passed_on()), (true, false));
    let own = line(&alice, NOW);
    let note = judge_note(
        &note_at(&alice, NOW, takes_back_own(&own)),
        &as_history(reception(&key)),
    );
    assert_eq!((note.accepted(), note.passed_on()), (true, false));
    assert!(!Judged::Dropped(Dropped::Seen).accepted());
    let passed: Vec<Dropped> = [
        Dropped::Seen,
        Dropped::Unsigned(ClearError::BadSignature),
        Dropped::OtherRoom,
        Dropped::Removed,
        Dropped::NotMember,
        Dropped::Waiting,
        Dropped::AdminsOnly,
        Dropped::NoRight,
        Dropped::OutOfTime,
        Dropped::Ended,
        Dropped::TooFast,
    ]
    .into_iter()
    .filter(|why| Judged::Dropped(*why).passed_on())
    .collect();
    assert_eq!(passed, Vec::<Dropped>::new());
}

#[test]
fn a_line_written_sooner_after_joining_than_the_rooms_wait_is_dropped_by_its_own_time() {
    let alice = who(1);
    let key = alice.pin();
    let wait = 600_000;
    let joined = NOW - wait;
    let at = Reception {
        room: Room {
            wait_ms: wait,
            ..reception(&key).room
        },
        standing: Standing {
            joined_ms: joined,
            ..member()
        },
        ..reception(&key)
    };
    // Live: at the wait's end, and one millisecond before it.
    assert_eq!(judge_line(&line(&alice, joined + wait), &at), once());
    assert_eq!(
        judge_line(&line(&alice, joined + wait - 1), &at),
        Judged::Dropped(Dropped::Waiting)
    );
    // As history, a day on: the same two lines, the same two answers. The line's time decides, not the reader's.
    let later = Reception {
        arrival: Arrival::History,
        now_ms: NOW + 86_400_000,
        ..at
    };
    assert_eq!(
        [
            judge_line(&line(&alice, joined + wait), &later),
            judge_line(&line(&alice, joined + wait - 1), &later)
        ],
        [
            history(Rate::default()),
            Judged::Dropped(Dropped::Waiting)
        ]
    );
}

#[test]
fn where_only_administrators_write_a_members_line_is_dropped() {
    let alice = who(1);
    let key = alice.pin();
    let good = line(&alice, NOW);
    let at = Reception {
        room: Room {
            admins_only: true,
            ..reception(&key).room
        },
        ..reception(&key)
    };
    // As it is written, and as history.
    assert_eq!(
        [judge_line(&good, &at), judge_line(&good, &as_history(at))],
        [Judged::Dropped(Dropped::AdminsOnly); 2]
    );
    // Any right makes an administrator.
    let judged = [RIGHT_PIN, RIGHT_DELETE, MODERATOR, 1, 1 << 31].map(|rights| {
        let admin = Reception {
            standing: Standing { rights, ..member() },
            ..at
        };
        judge_line(&good, &admin)
    });
    assert_eq!(judged, [once(); 5]);
}

#[test]
fn a_live_line_is_held_to_the_receivers_clock_and_history_to_its_later_side_only() {
    let alice = who(1);
    let key = alice.pin();
    let live = reception(&key);
    let window = ROOM_LIVE_WINDOW_MS;
    assert_eq!(window, 120_000);
    let judged = |at_ms: u64, at: &Reception| judge_line(&line(&alice, at_ms), at);
    assert_eq!(
        [
            judged(NOW - window - 1, &live),
            judged(NOW - window, &live),
            judged(NOW + window, &live),
            judged(NOW + window + 1, &live),
        ],
        [
            Judged::Dropped(Dropped::OutOfTime),
            once(),
            once(),
            Judged::Dropped(Dropped::OutOfTime),
        ]
    );
    // HISTORY: a year old is taken, and the writer's rate is as it was; dated ahead of the clock and the window
    // it is dropped all the same.
    let rate = counted(5);
    let history = Reception {
        arrival: Arrival::History,
        rate,
        ..live
    };
    assert_eq!(
        [
            judged(NOW - 365 * 86_400_000, &history),
            judged(NOW + window, &history),
            judged(NOW + window + 1, &history),
        ],
        [
            self::history(rate),
            self::history(rate),
            Judged::Dropped(Dropped::OutOfTime),
        ]
    );
}

/// What a writer's lines, one at each of `times` (the receiver's clock; the
/// line dated then), come to: for each, whether it was accepted. The rate
/// goes from one to the next as a device keeps it.
fn run(by: &Who, start: Rate, times: &[u64]) -> (Vec<bool>, Rate) {
    let key = by.pin();
    let mut rate = start;
    let taken = times
        .iter()
        .map(|&now_ms| {
            let at = Reception {
                now_ms,
                rate,
                ..reception(&key)
            };
            match judge_line(&line(by, now_ms), &at) {
                Judged::Accepted(next) => {
                    rate = next.rate;
                    true
                }
                Judged::Dropped(why) => {
                    assert_eq!(why, Dropped::TooFast);
                    false
                }
            }
        })
        .collect();
    (taken, rate)
}

#[test]
fn a_writer_has_ten_lines_at_once_and_then_one_a_second() {
    assert_eq!((ROOM_RATE_BURST, ROOM_RATE_EVERY_MS), (10, 1000));
    let alice = who(1);
    // Twelve at one moment: ten are taken. Then one each second, and not a
    // millisecond sooner; what was dropped cost nothing. Left alone for an
    // hour, it has ten at once again, and no more.
    let again = NOW + 3_600_000;
    let times = [
        vec![NOW; 12],
        vec![NOW + 999, NOW + 1000, NOW + 1000, NOW + 1999, NOW + 2000],
        vec![again; 11],
    ]
    .concat();
    let (taken, rate) = run(&alice, Rate::default(), &times);
    let as_said = [
        vec![true; 10],
        vec![false; 2],
        vec![false, true, false, false, true],
        vec![true; 10],
        vec![false],
    ]
    .concat();
    assert_eq!(taken, as_said);
    // A line that comes as history is taken whatever the rate, and does not count in it.
    let key = alice.pin();
    let history = Reception {
        arrival: Arrival::History,
        now_ms: again,
        rate,
        ..reception(&key)
    };
    assert_eq!(
        judge_line(&line(&alice, again), &history),
        self::history(rate)
    );
}

// ------------------------------------------------------------ a line's end

/// A line of `by` written at `at_ms` that asks to end `expire` seconds on.
fn ending(by: &Who, at_ms: u64, expire: u32) -> RoomLine {
    make_room_line(
        &by.id,
        named(ROOM),
        SALT,
        by.account,
        by.version,
        at_ms,
        expire,
        "hello",
        None,
        &[],
    )
    .unwrap()
}

#[test]
fn a_line_ends_by_the_smallest_non_zero_of_the_rooms_timer_and_its_own() {
    let alice = who(1);
    let end = |timer: u32, expire: u32| line_end(&ending(&alice, NOW, expire).line, timer);
    // Neither: it does not end. One of the two: that one. Both: the smaller, whichever of the two it is.
    assert_eq!(
        [
            end(0, 0),
            end(60, 0),
            end(0, 30),
            end(60, 30),
            end(30, 60),
            end(30, 30),
        ],
        [
            None,
            Some(NOW + 60_000),
            Some(NOW + 30_000),
            Some(NOW + 30_000),
            Some(NOW + 30_000),
            Some(NOW + 30_000),
        ]
    );
    // The longest life there is, in whole; and from the latest time there is it does not wrap.
    let late = ending(&alice, u64::MAX - 5, u32::MAX).line;
    assert_eq!(
        [end(0, u32::MAX), line_end(&late, 0)],
        [Some(NOW + 4_294_967_295_000), Some(u64::MAX)]
    );
}

#[test]
fn a_line_at_or_past_its_end_is_dropped_live_and_as_history() {
    let alice = who(1);
    let key = alice.pin();
    // A room whose lines live a minute.
    let at = Reception {
        room: Room {
            timer: 60,
            every_ms: ROOM_RATE_EVERY_MS,
            ..reception(&key).room
        },
        ..reception(&key)
    };
    let ended = Judged::Dropped(Dropped::Ended);
    // Written a minute less a millisecond ago: taken. Written a minute ago: it is at its end.
    let (last, over) = (line(&alice, NOW - 59_999), line(&alice, NOW - 60_000));
    assert_eq!(
        [judge_line(&last, &at), judge_line(&over, &at)],
        [once(), ended]
    );
    // As history the same two, and the same two answers.
    assert_eq!(
        [
            judge_line(&last, &as_history(at)),
            judge_line(&over, &as_history(at))
        ],
        [history(Rate::default()), ended]
    );
    // The line's own end, sooner than the room's. And one that asks for longer than the room allows is not
    // refused: it lives the room's time.
    assert_eq!(
        [
            judge_line(&ending(&alice, NOW - 4_999, 5), &at),
            judge_line(&ending(&alice, NOW - 5_000, 5), &at),
            judge_line(&ending(&alice, NOW - 59_999, 600), &at),
            judge_line(&ending(&alice, NOW - 60_000, 600), &at),
        ],
        [once(), ended, once(), ended]
    );
    // In a room with no timer the line's own end holds alone.
    let plain = reception(&key);
    assert_eq!(
        [
            judge_line(&ending(&alice, NOW - 4_999, 5), &plain),
            judge_line(&ending(&alice, NOW - 5_000, 5), &plain),
        ],
        [once(), ended]
    );
    // ITS PLACE AMONG THE REASONS: after the time, and before the rate. Live, older than the window and past
    // its end: out of time. At its end, from a writer whose rate is spent: ended, and it costs the writer
    // nothing.
    let old = line(&alice, NOW - ROOM_LIVE_WINDOW_MS - 1);
    let spent = counted(ROOM_RATE_BURST as u32);
    assert_eq!(
        [
            judge_line(&old, &at),
            judge_line(&over, &Reception { rate: spent, ..at })
        ],
        [Judged::Dropped(Dropped::OutOfTime), ended]
    );
    // A NOTE HAS NO END: a day old, in the room whose lines live a minute, it is taken as history.
    let delete = note_at(&alice, NOW - 86_400_000, takes_back_own(&last));
    assert_eq!(
        judge_note(&delete, &as_history(at)),
        history(Rate::default())
    );
}

#[test]
fn a_rooms_name_is_3_to_32_bytes_and_packs_as_its_text() {
    let long = "r".repeat(MAX_ROOM_NAME);
    let longer = "r".repeat(MAX_ROOM_NAME + 1);
    // Off the wire it may be any text of up to 32 bytes: it says of itself whether it is a name.
    assert_eq!(
        [&"ab"[..], "abc", &long, &longer].map(|text| named(text).is_name()),
        [false, true, true, false]
    );
    // Made: only of what may be a name.
    let made = |text: &str| RoomName::new(text).map(|name| name.as_str().to_string());
    assert_eq!(
        [made("ab"), made("abc"), made(&long), made(&longer)],
        [None, Some("abc".to_string()), Some(long.clone()), None]
    );
    // It packs as its text does: the bytes of a line did not change with the type.
    assert_eq!(
        psio::to_pssz(named("lobby")),
        psio::to_pssz(&"lobby".to_string())
    );
}

#[test]
fn a_note_is_believed_of_an_author_who_may_say_it() {
    // The rights, as the chain keeps an administrator's.
    assert_eq!((RIGHT_DELETE, RIGHT_PIN), (2, 16));
    let (alice, bob) = (who(1), who(2));
    let key = alice.pin();
    let at = reception(&key);
    let with = |rights: u32| Reception {
        standing: Standing { rights, ..member() },
        ..at
    };
    // A line of Alice's and one of Bob's. The device holds neither: all it is handed is in the note.
    let (mine, theirs) = (line(&alice, NOW - 5), line(&bob, NOW - 5));
    let named = |line: &RoomLine| room_line_id(&line.line).unwrap();
    let handed = |line: &RoomLine| Some(room_line_signed(&line.line).unwrap());
    // Alice takes back: her own line, showing it; her own, showing nothing; Bob's line, with the 32 bytes of a
    // line of her own; Bob's line with its own 32 bytes.
    let own = note_at(&alice, NOW, takes_back_own(&mine));
    let bare = note_at(&alice, NOW, takes_back(named(&mine)));
    let crossed = note_at(
        &alice,
        NOW,
        RoomNoteWhat::Delete(RoomDelete {
            id: named(&theirs),
            signed: handed(&mine),
        }),
    );
    let anothers = note_at(&alice, NOW, takes_back_own(&theirs));
    let pin = note_at(&alice, NOW, RoomNoteWhat::Pin(Some(MESSAGE)));
    let unpin = note_at(&alice, NOW, RoomNoteWhat::Pin(None));
    let no = Judged::Dropped(Dropped::NoRight);
    for (what, note, at, judged) in [
        ("its own line, shown by what it signed", &own, at, once()),
        ("its own line, nothing shown, no right", &bare, at, no),
        (
            "another's line, with the 32 bytes of a line of its own",
            &crossed,
            at,
            no,
        ),
        (
            "another's line, with that line's 32 bytes",
            &anothers,
            at,
            no,
        ),
        (
            "another's, with the right to pin only",
            &anothers,
            with(RIGHT_PIN),
            no,
        ),
        (
            "another's, with the right to delete",
            &anothers,
            with(RIGHT_DELETE),
            once_by_right(),
        ),
        (
            "nothing shown, with the right to delete",
            &bare,
            with(RIGHT_DELETE),
            once_by_right(),
        ),
        (
            "32 bytes of another line, with the right to delete",
            &crossed,
            with(RIGHT_DELETE),
            once_by_right(),
        ),
        ("a pin, with no right", &pin, at, no),
        ("a pin by a moderator", &pin, with(MODERATOR), no),
        (
            "a pin, with the right to pin",
            &pin,
            with(RIGHT_PIN),
            once_by_right(),
        ),
        ("no pin, by a moderator", &unpin, with(MODERATOR), no),
        (
            "no pin, with the right to pin",
            &unpin,
            with(RIGHT_PIN | MODERATOR),
            once_by_right(),
        ),
    ] {
        assert_eq!(judge_note(note, &at), judged, "{what}");
        // As history its author must have the same right.
        let later = judge_note(note, &as_history(at));
        assert_eq!(later, kept(judged), "{what}, as history");
    }
}

#[test]
fn a_delete_takes_back_a_line_and_never_a_note() {
    let alice = who(1);
    let key = alice.pin();
    let at = reception(&key);
    // A note of Alice's own; and her delete that names that note's id and hands on what the note signed.
    let pinned = note_at(&alice, NOW - 5, RoomNoteWhat::Pin(Some(MESSAGE)));
    let of_a_note = note_at(
        &alice,
        NOW,
        RoomNoteWhat::Delete(RoomDelete {
            id: room_note_id(&pinned.note).unwrap(),
            signed: Some(under(
                "psibase chat/1/room-note",
                &pack(&pinned.note).unwrap(),
            )),
        }),
    );
    // The 32 bytes of a note show nobody to be the writer of a line: it is not believed of the note's author.
    assert_eq!(
        judge_note(&of_a_note, &at),
        Judged::Dropped(Dropped::NoRight)
    );
    // A holder of the right to delete names any id. (That such a delete changes nothing is for the part that
    // keeps a room.)
    let moderator = Reception {
        standing: Standing {
            rights: RIGHT_DELETE,
            ..member()
        },
        ..at
    };
    assert_eq!(judge_note(&of_a_note, &moderator), once_by_right());
}

#[test]
fn a_note_is_held_to_what_a_line_is_but_takes_back_a_line_where_only_administrators_write() {
    let (alice, bob) = (who(1), who(2));
    let (key, other) = (alice.pin(), bob.pin());
    let at = reception(&key);
    let good = line(&alice, NOW - 5);
    let delete = note_at(&alice, NOW, takes_back_own(&good));
    // Where only administrators write, a member takes back a line of its own.
    let quiet = Reception {
        room: Room {
            admins_only: true,
            ..at.room
        },
        ..at
    };
    assert_eq!(judge_note(&delete, &quiet), once());
    // Everything else a line is held to. First, what holds however it arrives.
    let mut changed = delete.clone();
    changed.note.what = takes_back(MESSAGE);
    let early = note_at(&alice, NOW - 1, takes_back_own(&good));
    let old = note_at(&alice, NOW - ROOM_LIVE_WINDOW_MS - 1, takes_back_own(&good));
    let ahead = note_at(&alice, NOW + ROOM_LIVE_WINDOW_MS + 1, takes_back_own(&good));
    let spent = counted(ROOM_RATE_BURST as u32);
    for (what, note, at, why) in [
        (
            "its id was seen",
            &delete,
            Reception { seen: true, ..at },
            Dropped::Seen,
        ),
        (
            "another account's key",
            &delete,
            Reception { key: &other, ..at },
            Dropped::Unsigned(ClearError::WrongSender),
        ),
        (
            "changed after it was signed",
            &changed,
            at,
            Dropped::Unsigned(ClearError::BadSignature),
        ),
        (
            "signed for another room",
            &delete,
            Reception {
                room: Room {
                    name: named("other"),
                    ..at.room
                },
                ..at
            },
            Dropped::OtherRoom,
        ),
        (
            "its author was removed",
            &delete,
            Reception {
                standing: Standing {
                    removed: true,
                    ..member()
                },
                ..at
            },
            Dropped::Removed,
        ),
        (
            "its author is no member",
            &delete,
            Reception {
                standing: Standing {
                    member: false,
                    ..member()
                },
                ..at
            },
            Dropped::NotMember,
        ),
        (
            "written within the room's wait",
            &early,
            Reception {
                standing: Standing {
                    joined_ms: NOW - 1000,
                    ..member()
                },
                room: Room {
                    wait_ms: 1000,
                    ..at.room
                },
                ..at
            },
            Dropped::Waiting,
        ),
    ] {
        assert_eq!(judge_note(note, &at), Judged::Dropped(why), "{what}");
        let later = judge_note(note, &as_history(at));
        assert_eq!(later, Judged::Dropped(why), "{what}, as history");
    }
    // Then the clock and the rate, by the way it arrives.
    for (what, note, at, why) in [
        ("older than the window, live", &old, at, Dropped::OutOfTime),
        (
            "ahead of the window, as history",
            &ahead,
            as_history(at),
            Dropped::OutOfTime,
        ),
        (
            "faster than its writer's rate",
            &delete,
            Reception { rate: spent, ..at },
            Dropped::TooFast,
        ),
    ] {
        assert_eq!(judge_note(note, &at), Judged::Dropped(why), "{what}");
    }
    // A member's own delete counts in its writer's rate, as a line does; and as history it is taken whatever
    // the rate.
    assert_eq!(
        [
            judge_note(
                &delete,
                &Reception {
                    rate: counted(ROOM_RATE_BURST as u32 - 1),
                    ..at
                },
            ),
            judge_note(
                &old,
                &Reception {
                    arrival: Arrival::History,
                    rate: spent,
                    ..at
                },
            ),
        ],
        [live(spent), history(spent)]
    );
}

/// A VERSION OF KEYS SIGNS NOTHING THAT IS DATED BEFORE IT WAS SET, less
/// the window by which a writer's clock may be behind the chain's: on
/// both sides of that bound, for a line, a member's own delete and a
/// note by a right, as history and live, under keys in force and under
/// keys replaced since.
#[test]
fn under_a_version_of_keys_nothing_is_taken_that_is_dated_before_the_keys_were_set() {
    let alice = who(1);
    let key = alice.pin();
    let written = NOW - 3_600_000;
    let good = line(&alice, written);
    let delete = note_at(&alice, written, takes_back_own(&good));
    let pin = note_at(&alice, written, RoomNoteWhat::Pin(Some(MESSAGE)));
    let at = |set_ms: u64, replaced_ms: Option<u64>| Reception {
        set_ms,
        replaced_ms,
        arrival: Arrival::History,
        standing: Standing {
            rights: RIGHT_PIN,
            ..member()
        },
        ..reception(&key)
    };
    let all = |at: &Reception| {
        [
            judge_line(&good, at),
            judge_note(&delete, at),
            judge_note(&pin, at),
        ]
    };
    let before = [Judged::Dropped(Dropped::BeforeKey); 3];
    // SET BEFORE IT WAS WRITTEN, at that millisecond, or after it by no more than the window: taken.
    for set in [0, written - 1, written, written + 1, written + ROOM_LIVE_WINDOW_MS] {
        assert!(all(&at(set, None)).iter().all(Judged::accepted), "{set}");
        assert!(all(&at(set, Some(NOW))).iter().all(Judged::accepted), "{set}");
    }
    // SET LATER THAN THAT: those keys were not when the record says it was signed. It is refused in a word of
    // its own, whether the keys are in force or were replaced since.
    for set in [written + ROOM_LIVE_WINDOW_MS + 1, NOW, u64::MAX] {
        assert_eq!(all(&at(set, None)), before, "{set}");
        assert_eq!(all(&at(set, Some(u64::MAX))), before, "{set}");
    }
    // (Replaced before the record's date: that is said first.)
    let replaced = [Judged::Dropped(Dropped::KeyReplaced); 3];
    assert_eq!(all(&at(u64::MAX, Some(written))), replaced);
    // AS IT COMES LIVE, by the same bound.
    let fresh = line(&alice, NOW);
    let live = |set_ms: u64| {
        let at = Reception {
            set_ms,
            ..reception(&key)
        };
        judge_line(&fresh, &at)
    };
    assert!(live(NOW + ROOM_LIVE_WINDOW_MS).passed_on());
    assert_eq!(
        live(NOW + ROOM_LIVE_WINDOW_MS + 1),
        Judged::Dropped(Dropped::BeforeKey)
    );
}

#[test]
fn under_keys_that_were_replaced_only_history_dated_before_the_replacement_is_taken() {
    let alice = who(1);
    let key = alice.pin();
    // A line, a delete of it by its author and a pin, all signed under one version of alice's keys and dated
    // alike.
    let written = NOW - 5;
    let good = line(&alice, written);
    let delete = note_at(&alice, written, takes_back_own(&good));
    let pin = note_at(&alice, written, RoomNoteWhat::Pin(Some(MESSAGE)));
    let at = |replaced_ms: Option<u64>, arrival: Arrival| Reception {
        replaced_ms,
        arrival,
        standing: Standing {
            rights: RIGHT_PIN,
            ..member()
        },
        ..reception(&key)
    };
    let all = |at: &Reception| {
        [
            judge_line(&good, at),
            judge_note(&delete, at),
            judge_note(&pin, at),
        ]
    };
    let replaced = [Judged::Dropped(Dropped::KeyReplaced); 3];
    // THE KEYS IN FORCE: taken as it comes live, and as history.
    assert!(all(&at(None, Arrival::Live)).iter().all(Judged::passed_on));
    assert!(all(&at(None, Arrival::History)).iter().all(Judged::accepted));
    // REPLACED AFTER IT WAS WRITTEN: it is taken as history, by a device that comes later ...
    for when in [written + 1, NOW, NOW + 60_000] {
        assert!(all(&at(Some(when), Arrival::History)).iter().all(Judged::accepted));
        // ... and never as it comes live: under keys that were replaced nothing is written now.
        assert_eq!(all(&at(Some(when), Arrival::Live)), replaced);
    }
    // DATED AT OR AFTER THE REPLACEMENT: it is not taken, however it comes. (Whoever holds a key that was
    // replaced signs nothing new with it.)
    for when in [written, written - 1, 0] {
        assert_eq!(all(&at(Some(when), Arrival::History)), replaced);
        assert_eq!(all(&at(Some(when), Arrival::Live)), replaced);
    }
}

#[test]
fn a_note_by_a_right_stands_by_the_seat_at_its_date_unless_its_author_is_banned_now() {
    let alice = who(1);
    let key = alice.pin();
    let good = line(&alice, NOW - 10);
    // Three notes dated when alice held the rights: a delete by the right, a pin, and a delete of a line of
    // her own (which a holder of the right writes by the right too).
    let notes = [
        note_at(&alice, NOW - 5, takes_back(MESSAGE)),
        note_at(&alice, NOW - 5, RoomNoteWhat::Pin(Some(MESSAGE))),
        note_at(&alice, NOW - 5, takes_back_own(&good)),
    ];
    // What a device that comes later is handed: the rights AT THE NOTE'S DATE, the membership NOW, and the
    // room's wait.
    let later = |rights: u32, now: Standing, wait_ms: u64| {
        let at = as_history(reception(&key));
        Reception {
            standing: Standing { rights, ..now },
            room: Room { wait_ms, ..at.room },
            ..at
        }
    };
    let seat = RIGHT_DELETE | RIGHT_PIN;
    // SHE LEFT THE ROOM; and she left, and joined again after the notes were written, in a room with a wait.
    let left = Standing {
        member: false,
        ..member()
    };
    let back = Standing {
        joined_ms: NOW,
        ..member()
    };
    // SHE IS BANNED NOW (a ban takes the membership too; it voids by itself).
    let banned = [
        Standing {
            removed: true,
            ..left
        },
        Standing {
            removed: true,
            ..member()
        },
    ];
    for note in &notes {
        // By the seat at its date the note stands, whatever became of the membership since.
        assert!(judge_note(note, &later(seat, left, 0)).accepted());
        assert!(judge_note(note, &later(seat, back, 60_000)).accepted());
        // UNLESS ITS AUTHOR IS BANNED NOW: every note of hers is void, the true ones too.
        for now in banned {
            assert_eq!(
                judge_note(note, &later(seat, now, 0)),
                Judged::Dropped(Dropped::Removed)
            );
        }
        // With no seat at its date it is its author's as a member now, as before.
        assert_eq!(
            judge_note(note, &later(0, left, 0)),
            Judged::Dropped(Dropped::NotMember)
        );
        assert_eq!(
            judge_note(note, &later(0, back, 60_000)),
            Judged::Dropped(Dropped::Waiting)
        );
    }
    // As it comes live the same holds, and it counts as a note by a right does.
    let live = Reception {
        arrival: Arrival::Live,
        ..later(seat, left, 0)
    };
    assert_eq!(judge_note(&notes[0], &live), once_by_right());
    // A LINE is never by a right: the line of an administrator that left is a line of no member, and one
    // written within the wait after it joined again waits.
    assert_eq!(
        judge_line(&good, &later(seat, left, 0)),
        Judged::Dropped(Dropped::NotMember)
    );
    assert_eq!(
        judge_line(&good, &later(seat, back, 60_000)),
        Judged::Dropped(Dropped::Waiting)
    );
}

fn pin_note(at_ms: u64, what: RoomNoteWhat) -> RoomNoteSigned {
    RoomNoteSigned {
        room: named(ROOM).clone(),
        author: 1001,
        author_version: 1,
        at_ms,
        tick: 0,
        what,
    }
}

fn id_of(note: &RoomNoteSigned) -> [u8; 16] {
    room_note_id(note).unwrap()
}

/// The pin takes this note THROUGH THE JUDGE, as it does on a device: the
/// note is signed by its author, who holds every right, and what the judge
/// accepted is handed on. What the judge does not accept moves nothing.
fn take(pin: &mut Pinned, note: &RoomNoteSigned) -> bool {
    let by = who(1);
    let key = by.id.pinned(note.author, note.author_version);
    let Ok(signed) = sign_room_note(&by.id, note.clone()) else {
        return false;
    };
    let mut at = as_history(reception(&key));
    (at.standing.rights, at.now_ms) = (u32::MAX, note.at_ms);
    believe_note(&signed, &at).is_ok_and(|believed| pin.take(&believed))
}

#[test]
fn the_newest_believed_pin_holds_in_whatever_order_they_come() {
    let (a, b, c) = ([1; 16], [2; 16], [3; 16]);
    let first = pin_note(1000, RoomNoteWhat::Pin(Some(a)));
    let later = pin_note(2000, RoomNoteWhat::Pin(Some(b)));
    let unpin = pin_note(3000, RoomNoteWhat::Pin(None));
    let delete = pin_note(9000, takes_back(a));
    let held = |note: &RoomNoteSigned, message: Option<[u8; 16]>| Pinned {
        at_ms: note.at_ms,
        tick: note.tick,
        note: id_of(note),
        message,
    };
    let mut pin = Pinned::default();
    let mut step = |note: &RoomNoteSigned| (take(&mut pin, note), pin);
    assert_eq!(
        [
            step(&first),
            step(&first),
            step(&later),
            step(&first),
            step(&delete),
            step(&unpin),
            step(&later),
        ],
        [
            (true, held(&first, Some(a))),
            (false, held(&first, Some(a))),
            (true, held(&later, Some(b))),
            (false, held(&later, Some(b))),
            (false, held(&later, Some(b))),
            (true, held(&unpin, None)),
            (false, held(&unpin, None)),
        ]
    );
    // Two of one time: the one with the larger id holds. An id is computed, so which of the two has the larger
    // is found here.
    let twin = pin_note(2000, RoomNoteWhat::Pin(Some(c)));
    let (small, large, says) = if id_of(&later) < id_of(&twin) {
        (&later, &twin, c)
    } else {
        (&twin, &later, b)
    };
    // In every order of the three that pin, the same one holds at the end.
    let notes = [&first, small, large];
    for order in [
        [0, 1, 2],
        [0, 2, 1],
        [1, 0, 2],
        [1, 2, 0],
        [2, 0, 1],
        [2, 1, 0],
    ] {
        let mut pin = Pinned::default();
        for n in order {
            take(&mut pin, notes[n]);
        }
        assert_eq!(pin, held(large, Some(says)), "{order:?}");
    }
    // What has no room's name is no note and has no id (the judge accepts none such): it moves nothing, however
    // late its time.
    let nameless = RoomNoteSigned {
        room: named("ab").clone(),
        ..pin_note(9000, RoomNoteWhat::Pin(Some(c)))
    };
    let mut pin = Pinned::default();
    take(&mut pin, &first);
    assert_eq!((take(&mut pin, &nameless), pin), (false, held(&first, Some(a))));
}

// --------------------------------------------------------- the computed id

/// A line with something in every field.
fn full(by: &Who) -> RoomLineSigned {
    make_room_line(
        &by.id,
        named(ROOM),
        SALT,
        by.account,
        by.version,
        NOW,
        30,
        "hello",
        Some(MESSAGE),
        &[[1; 16], [2; 16]],
    )
    .unwrap()
    .line
}

#[test]
fn a_lines_id_is_another_when_any_one_thing_it_signs_is() {
    let alice = who(1);
    let line = full(&alice);
    // The line is what its maker was handed, the salt too.
    assert_eq!(
        line,
        RoomLineSigned {
            room: named(ROOM).clone(),
            nonce: SALT,
            author: alice.account,
            author_version: alice.version,
            at_ms: NOW,
            tick: 0,
            expire: 30,
            reaction: 0,
            parents: vec![[1; 16], [2; 16]],
            work: RoomWork::default(),
            text: "hello".into(),
            reply_to: Some(MESSAGE),
            image: None,
        }
    );
    let id = room_line_id(&line).unwrap();
    let with = |change: fn(&mut RoomLineSigned)| {
        let mut other = line.clone();
        change(&mut other);
        room_line_id(&other)
    };
    assert_ne!(
        with(|l| l.room = named("other").clone()),
        Ok(id),
        "the room"
    );
    assert_ne!(with(|l| l.nonce[15] ^= 1), Ok(id), "the salt");
    assert_ne!(with(|l| l.author += 1), Ok(id), "the author");
    assert_ne!(with(|l| l.author_version += 1), Ok(id), "the version");
    assert_ne!(with(|l| l.at_ms += 1), Ok(id), "the time");
    assert_ne!(with(|l| l.tick += 1), Ok(id), "the counter");
    assert_ne!(with(|l| l.expire += 1), Ok(id), "its own end");
    assert_ne!(with(|l| l.text.push('!')), Ok(id), "the text");
    assert_ne!(with(|l| l.reply_to = None), Ok(id), "what it answers");
    assert_ne!(with(|l| l.parents.truncate(1)), Ok(id), "the earlier");
    // What is no line has no id: a room's name of two bytes, no text, one earlier message too many.
    assert_eq!(
        [
            with(|l| l.room = named("ab").clone()),
            with(|l| l.text.clear()),
            with(|l| l.parents = vec![[1; 16]; MAX_ROOM_PARENTS + 1]),
        ],
        [Err(ClearError::Malformed); 3]
    );
}

#[test]
fn a_notes_id_is_another_when_any_one_thing_it_signs_is() {
    let note = note_at(&who(1), NOW, RoomNoteWhat::Pin(Some(MESSAGE))).note;
    let id = room_note_id(&note).unwrap();
    let with = |change: fn(&mut RoomNoteSigned)| {
        let mut other = note.clone();
        change(&mut other);
        room_note_id(&other)
    };
    assert_ne!(
        with(|n| n.room = named("other").clone()),
        Ok(id),
        "the room"
    );
    assert_ne!(with(|n| n.author += 1), Ok(id), "the author");
    assert_ne!(with(|n| n.author_version += 1), Ok(id), "the version");
    assert_ne!(with(|n| n.at_ms += 1), Ok(id), "the time");
    assert_ne!(with(|n| n.tick += 1), Ok(id), "the counter");
    assert_ne!(with(|n| n.what = RoomNoteWhat::Pin(None)), Ok(id), "what");
    // What has no room's name is no note and has no id.
    assert_eq!(
        with(|n| n.room = named("ab").clone()),
        Err(ClearError::Malformed)
    );
}

#[test]
fn a_copy_of_a_line_that_another_member_signs_is_another_line_and_shadows_nothing() {
    let (alice, mallory) = (who(1), who(3));
    let (key, hers) = (alice.pin(), mallory.pin());
    let good = line(&alice, NOW);
    // Mallory's copy: all of Alice's line, the salt too, under Mallory's name and key.
    let copy = make_room_line(
        &mallory.id,
        named(ROOM),
        good.line.nonce,
        mallory.account,
        mallory.version,
        NOW,
        good.line.expire,
        &good.line.text,
        good.line.reply_to,
        &good.line.parents,
    )
    .unwrap();
    // A device, and the ids of what it accepted. The copy reaches it first.
    let mut accepted = BTreeSet::new();
    let mut take = |line: &RoomLine, key: &PinnedKey| {
        let id = room_line_id(&line.line).unwrap();
        let judged = judge_line(
            line,
            &Reception {
                seen: accepted.contains(&id),
                ..reception(key)
            },
        );
        if judged.accepted() {
            accepted.insert(id);
        }
        judged
    };
    // The copy is a line of Mallory's, taken as hers. Alice's own comes after it and is not seen: it is taken
    // too. Each of the two a second time is seen.
    let seen = Judged::Dropped(Dropped::Seen);
    assert_eq!(
        [
            take(&copy, &hers),
            take(&good, &key),
            take(&good, &key),
            take(&copy, &hers),
        ],
        [once(), once(), seen, seen]
    );
}

// ------------------------------------------------------- earlier messages

#[test]
fn the_messages_held_lines_name_and_the_device_does_not_hold_are_missing() {
    type Id = [u8; 16];
    let [a, b, c, d, e, f, g, h]: [Id; 8] = [1, 2, 3, 4, 5, 6, 7, 8].map(|n| [n; 16]);
    let said =
        |held: &[(Id, Vec<Id>)]| missing(held.iter().map(|(id, after)| (id, after.as_slice())));
    // Nothing held; and one line that names nothing.
    assert_eq!(
        [said(&[]), said(&[(a, vec![])])],
        [Vec::<Id>::new(), vec![]]
    );
    // F names E, B and A; G names B, D and F; H names G, F and C. A, F and G are held: E, D and C, each named
    // at another place of a line, are missing, and B, which two lines name, once. In the order of their ids.
    let mut held = [
        (a, vec![]),
        (f, vec![e, b, a]),
        (g, vec![b, d, f]),
        (h, vec![g, f, c]),
    ];
    assert_eq!(said(&held), [b, c, d, e]);
    // In whatever order the lines are handed: a line named before it is met is held all the same.
    held.reverse();
    assert_eq!(said(&held), [b, c, d, e]);
}

#[test]
fn what_lies_before_the_oldest_held_message_is_one_of_seven_states() {
    let wait = 15_000;
    let known = Before {
        missing: false,
        made_here: false,
        peers: 3,
        asked: None,
        not_kept: false,
        again_ms: None,
    };
    let lacking = Before {
        missing: true,
        ..known
    };
    // A request to three peers, made now: how many gave messages, gave none, gave only what could not be
    // checked.
    let asked = |known: Before, gave: u32, empty: u32, unchecked: u32| Before {
        asked: Some(Asked {
            at_ms: NOW,
            peers: 3,
            gave,
            empty,
            unchecked,
        }),
        ..known
    };
    let nobody = Before { peers: 0, ..known };
    let maker = Before {
        made_here: true,
        ..known
    };
    // EVERY PEER THERE IS TO ASK IS SHUT, and the first of them is asked again a minute from now.
    let again_ms = NOW + 60_000;
    let not_now = Earlier::NotNow { again_ms };
    let shut = |known: Before| Before {
        again_ms: Some(again_ms),
        ..known
    };
    for (what, known, now_ms, state) in [
        // Nothing asked yet.
        ("peers there are", known, NOW, Earlier::More),
        ("no peer", nobody, NOW, Earlier::None),
        (
            "no peer, and a named message is missing",
            Before {
                peers: 0,
                ..lacking
            },
            NOW,
            Earlier::None,
        ),
        ("this device made the room", maker, NOW, Earlier::Start),
        (
            "it made the room and there is no peer",
            Before { peers: 0, ..maker },
            NOW,
            Earlier::Start,
        ),
        (
            "it made the room, but a named message is missing",
            Before {
                missing: true,
                ..maker
            },
            NOW,
            Earlier::More,
        ),
        (
            "a request to nobody is no request",
            Before {
                asked: Some(Asked {
                    at_ms: NOW,
                    peers: 0,
                    gave: 0,
                    empty: 0,
                    unchecked: 0,
                }),
                ..known
            },
            NOW,
            Earlier::More,
        ),
        // A request is open: until every peer asked answered, or the wait ran out.
        (
            "nobody answered yet",
            asked(known, 0, 0, 0),
            NOW,
            Earlier::Arriving,
        ),
        (
            "two of three answered, a millisecond before the wait's end",
            asked(known, 0, 1, 1),
            NOW + wait - 1,
            Earlier::Arriving,
        ),
        (
            "one gave messages, the others have not answered",
            asked(known, 1, 0, 0),
            NOW + 1,
            Earlier::Arriving,
        ),
        (
            "the clock went back since it was made",
            asked(known, 0, 0, 0),
            NOW - 2 * wait,
            Earlier::Arriving,
        ),
        // It is over.
        (
            "the wait ran out with no answer",
            asked(known, 0, 0, 0),
            NOW + wait,
            Earlier::None,
        ),
        (
            "every peer asked had none to give",
            asked(known, 0, 3, 0),
            NOW + 1,
            Earlier::None,
        ),
        (
            "more answers than peers were asked",
            asked(known, 0, 4, 0),
            NOW + 1,
            Earlier::None,
        ),
        (
            "all answered, and one gave messages",
            asked(known, 1, 2, 0),
            NOW + 1,
            Earlier::More,
        ),
        (
            "one gave messages, and the wait ran out",
            asked(lacking, 1, 0, 0),
            NOW + wait,
            Earlier::More,
        ),
        (
            "one gave messages, and what another gave could not be checked",
            asked(known, 1, 1, 1),
            NOW + 1,
            Earlier::More,
        ),
        // WHAT A PEER GAVE COULD NOT BE CHECKED, and none gave a message that was taken.
        (
            "what one gave could not be checked, the others had none",
            asked(known, 0, 2, 1),
            NOW + 1,
            Earlier::Unchecked,
        ),
        (
            "so of one, and the wait ran out on the others",
            asked(known, 0, 0, 1),
            NOW + wait,
            Earlier::Unchecked,
        ),
        (
            "the peers asked are gone, their answers stand",
            Before {
                peers: 0,
                ..asked(known, 0, 2, 1)
            },
            NOW + 1,
            Earlier::Unchecked,
        ),
        (
            "so of every one, and a named message is missing",
            asked(lacking, 0, 0, 3),
            NOW + 1,
            Earlier::Unchecked,
        ),
        // NOT NOW: every peer there is to ask is shut. In the place of MORE and of NONE, with the time.
        ("every peer is shut, and nothing was asked", shut(known), NOW, not_now),
        (
            "so, and a named message is missing",
            shut(lacking),
            NOW,
            not_now,
        ),
        (
            "it made the room, a named message is missing, and every peer is shut",
            shut(Before {
                missing: true,
                ..maker
            }),
            NOW,
            not_now,
        ),
        (
            "the request ended with nothing, and every peer is shut",
            shut(asked(known, 0, 3, 0)),
            NOW + 1,
            not_now,
        ),
        (
            "the wait ran out with no answer, and every peer is shut",
            shut(asked(known, 0, 0, 0)),
            NOW + wait,
            not_now,
        ),
        (
            "one gave messages, and every peer is shut since",
            shut(asked(known, 1, 2, 0)),
            NOW + 1,
            not_now,
        ),
        (
            "a millisecond before the time one is asked again",
            shut(asked(known, 0, 3, 0)),
            again_ms - 1,
            not_now,
        ),
        // AT THAT TIME a peer may be asked: more, whatever the request came to.
        (
            "at the time one is asked again, nothing asked",
            shut(known),
            again_ms,
            Earlier::More,
        ),
        (
            "at that time, after a request that ended with nothing",
            shut(asked(known, 0, 3, 0)),
            again_ms,
            Earlier::More,
        ),
        // The other words stand, though every peer is shut.
        (
            "every peer is shut, and the request is open",
            shut(asked(known, 0, 1, 0)),
            NOW + 1,
            Earlier::Arriving,
        ),
        (
            "every peer is shut, and what one gave could not be checked",
            shut(asked(known, 0, 2, 1)),
            NOW + 1,
            Earlier::Unchecked,
        ),
        (
            "every peer is shut, and this device made the room",
            shut(maker),
            NOW,
            Earlier::Start,
        ),
    ] {
        assert_eq!(earlier(&known, now_ms, wait), state, "{what}");
        // NOT KEPT comes before every one of them: what the device's own bound dropped, no peer is asked for.
        let dropped = Before {
            not_kept: true,
            ..known
        };
        assert_eq!(earlier(&dropped, now_ms, wait), Earlier::NotKept, "{what}");
    }
    // START IS SAID ON NO PEER'S WORD. Whatever a request came to, and whenever it is read: a device that did
    // not make the room never reads Start; the one that made it reads Start, and not while it misses a
    // message that a line names.
    let counts = (0..4u32).flat_map(|gave| (0..4u32).map(move |empty| (gave, empty)));
    for (gave, empty) in counts {
        for (unchecked, now_ms) in [(0, NOW), (0, NOW + wait), (3, NOW), (1, NOW + wait)] {
            let came_to = |known: Before| earlier(&asked(known, gave, empty, unchecked), now_ms, wait);
            let said = format!("{gave} {empty} {unchecked} {now_ms}");
            for other in [known, lacking, nobody] {
                assert_ne!(came_to(other), Earlier::Start, "{said}");
            }
            assert_eq!(came_to(maker), Earlier::Start, "{said}");
            let lacks = Before {
                missing: true,
                ..maker
            };
            assert_ne!(came_to(lacks), Earlier::Start, "{said}");
        }
    }
}

// --------------------------------------- the order of the reasons, and more

/// Everything wrong at once with a line that is its author's: its id seen,
/// under keys that were replaced, another room, a banned author who is no
/// member either, written before
/// the wait was over, only administrators write, dated too far back, past
/// the room's timer, faster than the rate, and without the work the room
/// asks for.
fn all_wrong(key: &PinnedKey) -> Reception<'_> {
    Reception {
        room: Room {
            name: named("other"),
            admins_only: true,
            wait_ms: 1,
            timer: 60,
            every_ms: ROOM_RATE_EVERY_MS,
            work: WorkAsked {
                effort: 1,
                start: None,
            },
        },
        key,
        replaced_ms: Some(0),
        set_ms: u64::MAX,
        standing: Standing {
            member: false,
            joined_ms: NOW,
            removed: true,
            rights: 0,
        },
        arrival: Arrival::Live,
        now_ms: NOW + ROOM_LIVE_WINDOW_MS + 1,
        seen: true,
        rate: Rate {
            count: u32::MAX,
            since_ms: u64::MAX,
        },
        by_right: Rate {
            count: u32::MAX,
            since_ms: u64::MAX,
        },
    }
}

#[test]
fn of_several_reasons_a_line_is_dropped_for_the_first_in_one_order() {
    let (alice, bob) = (who(1), who(2));
    let (key, other) = (alice.pin(), bob.pin());
    let good = line(&alice, NOW);
    // Each step mends the one thing the step before was dropped for, and nothing else.
    let mends: [(Dropped, fn(&mut Reception)); 12] = [
        (Dropped::Seen, |at| at.seen = false),
        (Dropped::KeyReplaced, |at| at.replaced_ms = None),
        (Dropped::BeforeKey, |at| at.set_ms = 0),
        (Dropped::OtherRoom, |at| at.room.name = named(ROOM)),
        (Dropped::Removed, |at| at.standing.removed = false),
        (Dropped::NotMember, |at| at.standing.member = true),
        (Dropped::Waiting, |at| at.room.wait_ms = 0),
        (Dropped::AdminsOnly, |at| at.standing.rights = RIGHT_PIN),
        (Dropped::OutOfTime, |at| at.now_ms = NOW + ROOM_LIVE_WINDOW_MS),
        (Dropped::Ended, |at| at.room.timer = 0),
        (Dropped::TooFast, |at| at.rate = Rate::default()),
        // THE WORK IS ASKED LAST: it is the dearest check.
        (Dropped::NoWork, |at| at.room.work = WorkAsked::default()),
    ];
    let mut at = all_wrong(&key);
    let mut said = vec![];
    for (why, mend) in mends {
        said.push(judge_line(&good, &at));
        assert_eq!(said.last(), Some(&Judged::Dropped(why)));
        mend(&mut at);
    }
    // THE SIGNATURE IS ASKED SECOND: after the id (a copy costs a hash), before everything the chain says.
    let forged = Reception {
        key: &other,
        seen: false,
        ..all_wrong(&key)
    };
    assert_eq!(
        judge_line(&good, &forged),
        Judged::Dropped(Dropped::Unsigned(ClearError::WrongSender))
    );
    assert_eq!(
        judge_line(&good, &Reception { seen: true, ..forged }),
        Judged::Dropped(Dropped::Seen)
    );
    // With nothing wrong it is taken.
    assert!(judge_line(&good, &at).passed_on());
    // A NOTE goes by the same order; what its author may not say stands where a line's "only administrators
    // write" stands: after the wait, before the clock.
    let pin = note_at(&alice, NOW, RoomNoteWhat::Pin(Some(MESSAGE)));
    let mut at = Reception {
        seen: false,
        ..all_wrong(&key)
    };
    assert_eq!(judge_note(&pin, &at), Judged::Dropped(Dropped::KeyReplaced));
    at.replaced_ms = None;
    assert_eq!(judge_note(&pin, &at), Judged::Dropped(Dropped::BeforeKey));
    at.set_ms = 0;
    at.room.name = named(ROOM);
    (at.standing.removed, at.standing.member) = (false, true);
    assert_eq!(judge_note(&pin, &at), Judged::Dropped(Dropped::Waiting));
    at.room.wait_ms = 0;
    assert_eq!(judge_note(&pin, &at), Judged::Dropped(Dropped::NoRight));
    at.standing.rights = RIGHT_PIN;
    assert_eq!(judge_note(&pin, &at), Judged::Dropped(Dropped::OutOfTime));
    at.now_ms = NOW;
    // (A note has no end: the room's timer is not asked of it.)
    assert_eq!(judge_note(&pin, &at), Judged::Dropped(Dropped::TooFast));
    // (A note by a right has a count of its own: the writer's other rate is not asked of it.)
    at.rate = Rate::default();
    assert_eq!(judge_note(&pin, &at), Judged::Dropped(Dropped::TooFast));
    at.by_right = Rate::default();
    assert!(judge_note(&pin, &at).passed_on());
}

#[test]
fn the_interval_of_a_writers_rate_is_the_rooms_setting() {
    let alice = who(1);
    let key = alice.pin();
    // Lines at these times after NOW, in a room with this interval: which are taken.
    let taken = |every_ms: u64, after: &[u64]| {
        let mut rate = Rate::default();
        after
            .iter()
            .map(|&ms| {
                let mut at = reception(&key);
                (at.room.every_ms, at.now_ms, at.rate) = (every_ms, NOW + ms, rate);
                match judge_line(&line(&alice, NOW + ms), &at) {
                    Judged::Accepted(next) => {
                        rate = next.rate;
                        true
                    }
                    Judged::Dropped(why) => {
                        assert_eq!(why, Dropped::TooFast);
                        false
                    }
                }
            })
            .collect::<Vec<bool>>()
    };
    let burst = vec![0; ROOM_RATE_BURST as usize];
    let ten = vec![true; ROOM_RATE_BURST as usize];
    // Five seconds: ten at once, then one each five seconds and not a millisecond sooner.
    assert_eq!(
        taken(5000, &[burst.clone(), vec![0, 1000, 4999, 5000, 5001, 9999, 10_000]].concat()),
        [ten.clone(), vec![false, false, false, true, false, false, true]].concat()
    );
    // A tenth of a second: the same ten, then one each tenth.
    assert_eq!(
        taken(100, &[burst.clone(), vec![0, 99, 100, 199, 200]].concat()),
        [ten.clone(), vec![false, false, true, false, true]].concat()
    );
    // A room that says none has the second every room had before the setting.
    assert_eq!(
        taken(0, &[burst.clone(), vec![999, 1000]].concat()),
        taken(ROOM_RATE_EVERY_MS, &[burst.clone(), vec![999, 1000]].concat())
    );
    assert_eq!(
        taken(0, &[burst.clone(), vec![999, 1000]].concat()),
        [ten.clone(), vec![false, true]].concat()
    );
    // The longest interval a room has is an hour: a setting over it is held to it, and nothing overflows.
    assert_eq!(MAX_ROOM_RATE_EVERY_MS, 3_600_000);
    let hours = [burst, vec![0, 3_599_999, 3_600_000, 7_199_999, 7_200_000]].concat();
    for every_ms in [MAX_ROOM_RATE_EVERY_MS, MAX_ROOM_RATE_EVERY_MS + 1, u64::MAX] {
        assert_eq!(
            taken(every_ms, &hours),
            [ten.clone(), vec![false, false, true, false, true]].concat(),
            "{every_ms}"
        );
    }
    // History is taken whatever the interval, and the rate is as it was.
    let spent = Rate {
        count: u32::MAX,
        since_ms: u64::MAX,
    };
    let mut at = as_history(reception(&key));
    (at.room.every_ms, at.rate) = (5000, spent);
    assert_eq!(judge_line(&line(&alice, NOW), &at), history(spent));
}

/// A COUNT KEPT UNDER ONE INTERVAL IS READ BY THE INTERVAL IN FORCE WHEN
/// THE NEXT LINE COMES. A writer that spent its burst waits as the
/// room's interval says NOW. Where the interval is MADE SHORTER its
/// lines are due as soon as the shorter one says, one for each of the
/// shorter intervals that passed; where it is made longer, as late as
/// the longer one says, and nobody has a burst anew. Nothing is kept of
/// the interval a count was made under. (THIS CASE PINS WHAT STOOD: the
/// judge read a count so before the case was written, and no line of it
/// changed with the case.)
#[test]
fn a_count_kept_under_one_interval_is_read_by_the_interval_in_force_when_the_next_line_comes() {
    const MINUTE: u64 = 60_000;
    let alice = who(1);
    let key = alice.pin();
    // Ten lines at once in a room with this interval, and an eleventh that is too fast.
    let spent = |every_ms: u64| {
        let mut device = Kept {
            key: &key,
            rights: 0,
            rate: Rate::default(),
            by_right: Rate::default(),
        };
        let burst: Vec<bool> = (0..=ROOM_RATE_BURST).map(|_| device.line(&alice, 0, every_ms)).collect();
        assert_eq!(burst, [vec![true; ROOM_RATE_BURST as usize], vec![false]].concat());
        device
    };
    // SHORTER. At a minute's interval nothing is due five seconds on. The interval is made a second: five
    // seconds on five lines are due, one for each second that passed, and the sixth is too fast.
    let mut device = spent(MINUTE);
    assert!(!device.line(&alice, 5000, MINUTE));
    let taken: Vec<bool> = (0..6).map(|_| device.line(&alice, 5000, ROOM_RATE_EVERY_MS)).collect();
    assert_eq!(taken, [true, true, true, true, true, false]);
    // LONGER. At a second's interval the burst would be clear ten seconds on. The interval is made a
    // minute: nothing is due then, nor a millisecond before the minute; at the minute one line is, and
    // one only.
    let mut device = spent(ROOM_RATE_EVERY_MS);
    let taken: Vec<bool> = [10_000, MINUTE - 1, MINUTE, MINUTE]
        .into_iter()
        .map(|ms| device.line(&alice, ms, MINUTE))
        .collect();
    assert_eq!(taken, [false, false, true, false]);
}

#[test]
fn of_two_pins_of_one_millisecond_the_later_counter_holds() {
    let at = |tick: u16, message: [u8; 16]| RoomNoteSigned {
        tick,
        ..pin_note(2000, RoomNoteWhat::Pin(Some(message)))
    };
    let (first, second, third) = (at(0, [1; 16]), at(1, [2; 16]), at(7, [3; 16]));
    let earlier_ms = RoomNoteSigned {
        tick: u16::MAX,
        ..pin_note(1999, RoomNoteWhat::Pin(Some([4; 16])))
    };
    let notes = [&first, &second, &third, &earlier_ms];
    for order in [[0, 1, 2, 3], [3, 2, 1, 0], [2, 3, 0, 1], [1, 0, 3, 2]] {
        let mut pin = Pinned::default();
        for n in order {
            take(&mut pin, notes[n]);
        }
        assert_eq!(
            pin,
            Pinned {
                at_ms: 2000,
                tick: 7,
                note: id_of(&third),
                message: Some([3; 16]),
            },
            "{order:?}"
        );
    }
}

// ------------------------------------------------- the two rates, mended

/// What one writer's records, each at its time after `NOW` (the
/// receiver's clock; the record dated then), come to on a device that
/// keeps the writer's two rates between them: for each, whether it was
/// taken. `every_ms`: the room's interval at each.
struct Kept<'a> {
    key: &'a PinnedKey,
    rights: u32,
    rate: Rate,
    by_right: Rate,
}

impl Kept<'_> {
    fn at(&self, ms: u64, every_ms: u64) -> Reception<'_> {
        let mut at = reception(self.key);
        (at.room.every_ms, at.now_ms) = (every_ms, NOW + ms);
        (at.standing.rights, at.rate, at.by_right) = (self.rights, self.rate, self.by_right);
        at
    }

    fn keep(&mut self, judged: Judged) -> bool {
        match judged {
            Judged::Accepted(taken) => {
                (self.rate, self.by_right) = (taken.rate, taken.by_right);
                true
            }
            Judged::Dropped(why) => {
                assert_eq!(why, Dropped::TooFast);
                false
            }
        }
    }

    fn line(&mut self, by: &Who, ms: u64, every_ms: u64) -> bool {
        let judged = judge_line(&line(by, NOW + ms), &self.at(ms, every_ms));
        self.keep(judged)
    }

    fn note(&mut self, by: &Who, ms: u64, every_ms: u64, what: RoomNoteWhat) -> bool {
        let judged = judge_note(&note_at(by, NOW + ms, what), &self.at(ms, every_ms));
        self.keep(judged)
    }
}

/// An administrator's notes are not held to the room's interval, which
/// may be an hour, and nobody writes without a bound: a note by a right
/// counts at the constant second in a count of its own. (Once every note
/// counted in the writers' one rate at the room's interval: of thirty
/// deletes in a room with a five-minute interval ten were taken, and the
/// other twenty never came live again.)
#[test]
fn a_note_by_a_right_counts_at_the_second_in_a_count_of_its_own() {
    const FIVE_MINUTES: u64 = 300_000;
    let carol = who(3);
    let key = carol.pin();
    let mut device = Kept {
        key: &key,
        rights: RIGHT_DELETE | RIGHT_PIN,
        rate: Rate::default(),
        by_right: Rate::default(),
    };
    let delete = |n: u8| takes_back([n; 16]);
    // THIRTY DELETES of others' lines, as fast as they are taken: ten at once, the eleventh in the same
    // instant is too fast, and then one each second. All thirty are in within twenty seconds.
    let mut taken_at = vec![];
    let mut refused = 0;
    let mut ms = 0;
    while taken_at.len() < 30 {
        if device.note(&carol, ms, FIVE_MINUTES, delete(taken_at.len() as u8)) {
            taken_at.push(ms);
        } else {
            refused += 1;
            ms += 250;
        }
        assert!(ms <= 60_000);
    }
    assert_eq!(taken_at[..11], [vec![0; 10], vec![1000]].concat()[..]);
    assert_eq!((taken_at[29], refused), (20_000, 80));
    // HER OWN LINES in between are judged by the writers' rate, which the notes did not touch: ten at once at
    // the room's five minutes, and the eleventh five minutes after the first.
    let lines: Vec<bool> = [[20_000; 11].as_slice(), &[FIVE_MINUTES + 19_999, FIVE_MINUTES + 20_000]]
        .concat()
        .into_iter()
        .map(|ms| device.line(&carol, ms, FIVE_MINUTES))
        .collect();
    assert_eq!(lines, [vec![true; 10], vec![false, false, true]].concat());
    // And the lines did not touch the notes' count: a pin goes at once, though her lines are spent.
    assert!(device.note(&carol, FIVE_MINUTES + 20_000, FIVE_MINUTES, RoomNoteWhat::Pin(None)));
    // A MEMBER'S OWN DELETE, by no right, stays in that member's writers' rate: ten at once, and the eleventh
    // is too fast for five minutes, as its lines are.
    let alice = who(1);
    let key = alice.pin();
    let mut device = Kept {
        key: &key,
        rights: 0,
        rate: Rate::default(),
        by_right: Rate::default(),
    };
    let own = |n: u64| takes_back_own(&line(&alice, NOW - n));
    let took: Vec<bool> = [[0u64; 11].as_slice(), &[10_000, FIVE_MINUTES - 1, FIVE_MINUTES]]
        .concat()
        .into_iter()
        .enumerate()
        .map(|(n, ms)| device.note(&alice, ms, FIVE_MINUTES, own(n as u64)))
        .collect();
    assert_eq!(took, [vec![true; 10], vec![false, false, false, true]].concat());
    assert_eq!(device.by_right, Rate::default());
    assert!(!device.line(&alice, FIVE_MINUTES, FIVE_MINUTES));
}

/// A writer's rate is a count, read at the interval in force now. (Once
/// it was a time, moved on by the interval in force when each line was
/// taken: ten lines at an hour's interval held their writer for ten
/// hours, whatever the interval was set to afterwards.)
#[test]
fn a_rate_is_read_at_the_interval_in_force_now() {
    const HOUR: u64 = 3_600_000;
    let alice = who(1);
    let key = alice.pin();
    let fresh = || Kept {
        key: &key,
        rights: 0,
        rate: Rate::default(),
        by_right: Rate::default(),
    };
    // THE INTERVAL IS MADE SHORTER. Ten lines at an hour's interval; an eleventh is too fast. The interval is
    // set to one second: the next line, a minute later, is taken, and so are nine more at once (sixty
    // intervals have passed: nothing is on account), and then one a second.
    let mut device = fresh();
    let ten: Vec<bool> = (0..11).map(|_| device.line(&alice, 0, HOUR)).collect();
    assert_eq!(ten, [vec![true; 10], vec![false]].concat());
    assert!(!device.line(&alice, 60_000, HOUR));
    let after: Vec<bool> = [[60_000; 11].as_slice(), &[60_999, 61_000]]
        .concat()
        .into_iter()
        .map(|ms| device.line(&alice, ms, 1000))
        .collect();
    assert_eq!(after, [vec![true; 10], vec![false, false, true]].concat());
    // Only three seconds after the ten: seven are still on account at the second, so three go.
    let mut device = fresh();
    assert!((0..10).all(|_| device.line(&alice, 0, HOUR)));
    let after: Vec<bool> = (0..4).map(|_| device.line(&alice, 3000, 1000)).collect();
    assert_eq!(after, [true, true, true, false]);
    // THE INTERVAL IS MADE LONGER. Ten lines at one second; five seconds later the interval is an hour.
    // Nobody has a fresh burst: all ten are on account at the hour, and the next line goes an hour after
    // the ten, not a millisecond sooner.
    let mut device = fresh();
    assert!((0..10).all(|_| device.line(&alice, 0, 1000)));
    let after: Vec<bool> = [5000, 10_000, HOUR - 1, HOUR, HOUR + 1, 2 * HOUR]
        .into_iter()
        .map(|ms| device.line(&alice, ms, HOUR))
        .collect();
    assert_eq!(after, [false, false, false, true, false, true]);
    // WHATEVER IS KEPT is read as no more than a burst: a count that no judge wrote holds a writer for ten
    // intervals and no longer.
    let mut device = fresh();
    let wild = Rate {
        count: u32::MAX,
        since_ms: u64::MAX,
    };
    assert_eq!(wild.on_account(NOW, 1000), ROOM_RATE_BURST);
    device.rate = Rate {
        count: u32::MAX,
        since_ms: NOW,
    };
    assert_eq!(
        [device.line(&alice, 0, 1000), device.line(&alice, 999, 1000), device.line(&alice, 1000, 1000)],
        [false, false, true]
    );
}

// ------------------------------------------------------------- the work

/// The block the lines of these tests name: made two seconds ago.
fn start() -> Start {
    Start {
        block: 40,
        id: [3; 32],
        made_ms: NOW - 2000,
    }
}

/// A line by `by` at `at_ms` that names `start` and carries work of
/// `effort` from it.
fn worked(by: &Who, at_ms: u64, text: &str, start: &Start, effort: u32) -> RoomLine {
    let mut line = RoomLineSigned {
        room: named(ROOM).clone(),
        nonce: SALT,
        author: by.account,
        author_version: by.version,
        at_ms,
        work: RoomWork {
            block: start.block,
            nonce: 0,
        },
        text: text.into(),
        ..RoomLineSigned::default()
    };
    let of = room_line_work_of(&line).unwrap();
    line.work.nonce = Work::new(&start.id).find(&of, effort, 0, 4096).unwrap();
    sign_room_line(&by.id, line).unwrap()
}

/// What a device knows when a member's line reaches it live in a room
/// that asks for work of `effort`, the block the line names read as `start`.
fn asking(key: &PinnedKey, effort: u32, start: Option<Start>) -> Reception<'_> {
    let mut at = reception(key);
    at.room.work = WorkAsked { effort, start };
    at
}

#[test]
fn where_a_room_asks_for_work_a_line_without_it_is_dropped_live_and_as_history() {
    const EFFORT: u32 = 5;
    let alice = who(1);
    let key = alice.pin();
    let block = start();
    let good = worked(&alice, NOW, "hello", &block, EFFORT);
    let asked = asking(&key, EFFORT, Some(block));
    let no_work = Judged::Dropped(Dropped::NoWork);
    assert!(judge_line(&good, &asked).passed_on());
    assert!(judge_line(&good, &as_history(asked)).accepted());
    // A line with no work is dropped, however it arrives...
    let plain = line(&alice, NOW);
    assert_eq!(judge_line(&plain, &asked), no_work);
    assert_eq!(judge_line(&plain, &as_history(asked)), no_work);
    // ...and a room that asks for none takes it, and reads no line's work.
    assert!(judge_line(&plain, &reception(&key)).passed_on());
    assert!(judge_line(&good, &reception(&key)).passed_on());
    assert!(judge_line(&good, &asking(&key, 0, None)).passed_on());
    // THE EFFORT is the room's: less than the work has is met, more is not.
    assert!(judge_line(&good, &asking(&key, 1, Some(block))).passed_on());
    assert_eq!(judge_line(&good, &asking(&key, 30, Some(block))), no_work);
    // A NOTE carries no work and is asked for none.
    let pin = note_at(&alice, NOW, RoomNoteWhat::Pin(Some(MESSAGE)));
    let mut at = asking(&key, EFFORT, None);
    at.standing.rights = RIGHT_PIN;
    assert!(judge_note(&pin, &at).passed_on());
}

/// The work is over everything the line signs. (Once it was over a
/// receipt that named nothing of the line: a writer put another text in
/// a line's place at no cost.)
#[test]
fn the_work_of_one_line_is_no_work_for_another_text_time_or_writer() {
    const EFFORT: u32 = 6;
    let alice = who(1);
    let key = alice.pin();
    let block = start();
    let good = worked(&alice, NOW, "hello", &block, EFFORT);
    let asked = asking(&key, EFFORT, Some(block));
    assert!(judge_line(&good, &asked).passed_on());
    let no_work = Judged::Dropped(Dropped::NoWork);
    let worked_of = room_line_work_of(&good.line).unwrap();
    let changes: [(&str, fn(&mut RoomLineSigned)); 5] = [
        ("text", |line| line.text = "HELLO".into()),
        ("time", |line| line.at_ms += 1),
        ("random bytes", |line| line.nonce[0] ^= 1),
        ("reply", |line| line.reply_to = Some([8; 16])),
        ("number", |line| line.work.nonce += 1),
    ];
    for (name, change) in changes {
        let mut other = good.line.clone();
        change(&mut other);
        // WHAT THE WORK IS OVER is another for another text, time, random
        // bytes or reply; and with another number, the same is tried
        // anew. Either way the number found for the first line is a try
        // like any other for this one: work for one line in 64, whichever
        // these bytes make it. THE JUDGE GOES BY THIS LINE'S OWN TRY,
        // signed anew by its writer as it is.
        let of = room_line_work_of(&other).unwrap();
        assert_eq!(of != worked_of, name != "number", "{name}");
        let own = Work::new(&block.id).holds(&of, other.work.nonce, EFFORT);
        let other = sign_room_line(&alice.id, other).unwrap();
        let judged = judge_line(&other, &asked);
        assert_eq!(judged.accepted(), own, "{name}");
        if !own {
            assert_eq!(judged, no_work, "{name}");
        }
    }
    // ANOTHER WRITER'S COPY of the line, signed as its own, is judged by
    // a try of its own: the first writer's number is work for it only as
    // any number is, one time in 64. (A copy whose own try is work is a
    // worked line of its own writer.)
    for n in 2..=5 {
        let other = who(n);
        let mut copy = good.line.clone();
        (copy.author, copy.author_version) = (other.account, other.version);
        let of = room_line_work_of(&copy).unwrap();
        let own = Work::new(&block.id).holds(&of, copy.work.nonce, EFFORT);
        let copy = sign_room_line(&other.id, copy).unwrap();
        let pin = other.pin();
        let judged = judge_line(&copy, &asking(&pin, EFFORT, Some(block)));
        assert_eq!(judged.accepted(), own, "{n}");
        if !own {
            assert_eq!(judged, no_work, "{n}");
        }
    }
}

/// The block is the chain's, the one the line names, and made within the
/// work's window before the line's own time: so nobody works ahead.
#[test]
fn work_starts_from_a_block_of_the_chain_made_shortly_before_the_line() {
    const EFFORT: u32 = 5;
    let alice = who(1);
    let key = alice.pin();
    let block = start();
    let good = worked(&alice, NOW, "hello", &block, EFFORT);
    let read = |start: Option<Start>| judge_line(&good, &asking(&key, EFFORT, start));
    let no_work = Judged::Dropped(Dropped::NoWork);
    assert!(read(Some(block)).passed_on());
    // The chain has no such block.
    assert_eq!(read(None), no_work);
    // The caller read another block than the line names.
    assert_eq!(read(Some(Start { block: 41, ..block })), no_work);
    // The block's id is another: the work started from something else.
    assert_eq!(read(Some(Start { id: [4; 32], ..block })), no_work);
    // MADE LONGER BEFORE THE LINE'S TIME THAN THE WINDOW: the work could
    // have been done ahead. At the window it is taken.
    let made = |made_ms: u64| read(Some(Start { made_ms, ..block }));
    assert!(made(NOW - ROOM_WORK_WINDOW_MS).passed_on());
    assert_eq!(made(NOW - ROOM_WORK_WINDOW_MS - 1), no_work);
    // MADE LATER THAN THE LINE'S TIME by more than clocks may differ: the
    // line names a block that was not there when it says it was written.
    assert!(made(NOW + ROOM_LIVE_WINDOW_MS).passed_on());
    assert_eq!(made(NOW + ROOM_LIVE_WINDOW_MS + 1), no_work);
    // AS HISTORY the same, by the line's own time and not the receiver's:
    // a line that was worked in its day is taken a year later.
    let year = 365 * 86_400_000;
    let mut later = as_history(asking(&key, EFFORT, Some(block)));
    later.now_ms = NOW + year;
    assert!(judge_line(&good, &later).accepted());
    later.room.work.start = Some(Start { made_ms: NOW - ROOM_WORK_WINDOW_MS - 1, ..block });
    assert_eq!(judge_line(&good, &later), no_work);
}

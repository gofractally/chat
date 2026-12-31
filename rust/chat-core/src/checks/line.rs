//! A public room's line and note as records (`chat_core::wire`,
//! `chat_core::clear`): what may be a line, what a line's id and its work
//! are over, a note, and the most bytes of each record.

use super::common;
use chat_core::clear::{
    make_room_note, room_line_id, room_line_id_of, room_line_signed,
    room_line_work_of, room_note_id, sign_room_line, sign_room_note, verify_room_line,
    verify_room_note, ClearError,
};
use chat_core::wire::*;
use common::*;

const NONCE: [u8; 16] = [5; 16];

fn image() -> RoomImage {
    let mut cid = [7u8; 36];
    cid[..4].copy_from_slice(&[1, 0x55, 0x12, 0x20]);
    RoomImage {
        cid,
        size: 1000,
        mime: "image/png".into(),
    }
}

/// A line of text by person 1, every field of it set.
fn full() -> RoomLineSigned {
    RoomLineSigned {
        room: named("lobby").clone(),
        nonce: NONCE,
        author: who(1).account,
        author_version: 1,
        at_ms: 1000,
        tick: 3,
        expire: 60,
        reaction: 0,
        parents: vec![[1; 16], [2; 16]],
        work: RoomWork {
            block: 77,
            nonce: 123_456,
        },
        text: "good morning".into(),
        reply_to: Some([9; 16]),
        image: Some(image()),
    }
}

/// Every way one line differs from another in ONE field.
fn each_field_changed() -> Vec<(&'static str, RoomLineSigned)> {
    let changes: Vec<(&'static str, fn(&mut RoomLineSigned))> = vec![
        ("room", |l| l.room = named("other").clone()),
        ("nonce", |l| l.nonce[15] ^= 1),
        ("author", |l| l.author += 1),
        ("author_version", |l| l.author_version += 1),
        ("at_ms", |l| l.at_ms += 1),
        ("tick", |l| l.tick += 1),
        ("expire", |l| l.expire += 1),
        ("parents", |l| l.parents[1][0] ^= 1),
        ("fewer parents", |l| l.parents.truncate(1)),
        ("work.block", |l| l.work.block += 1),
        ("text", |l| l.text.push('!')),
        ("reply_to", |l| l.reply_to = Some([8; 16])),
        ("no reply_to", |l| l.reply_to = None),
        ("image.cid", |l| l.image.as_mut().unwrap().cid[35] ^= 1),
        ("image.size", |l| l.image.as_mut().unwrap().size += 1),
        ("image.mime", |l| {
            l.image.as_mut().unwrap().mime = "image/webp".into()
        }),
        ("no image", |l| l.image = None),
    ];
    changes
        .into_iter()
        .map(|(name, change)| {
            let mut line = full();
            change(&mut line);
            (name, line)
        })
        .collect()
}

#[test]
fn a_line_is_a_text_or_a_reaction_and_nothing_between() {
    let alice = who(1);
    let signs = |line: &RoomLineSigned| sign_room_line(&alice.id, line.clone()).map(|_| ());
    let text = |text: &str, image: Option<RoomImage>| RoomLineSigned {
        text: text.into(),
        image,
        reply_to: None,
        ..full()
    };
    // A LINE OF TEXT: a text that is not blank, or an image, or both.
    assert_eq!(signs(&text("hello", None)), Ok(()));
    assert_eq!(signs(&text("", Some(image()))), Ok(()));
    assert_eq!(signs(&text("hello", Some(image()))), Ok(()));
    for blank in ["", " ", "\n\t "] {
        assert_eq!(
            signs(&text(blank, None)),
            Err(ClearError::Malformed),
            "{blank:?}"
        );
    }
    // A REACTION: one of the six, or one of them taken back; to a line; with no text and no image of its own.
    let reaction = |code: u8| RoomLineSigned {
        reaction: code,
        text: String::new(),
        image: None,
        ..full()
    };
    for code in 0..=u8::MAX {
        let may = (1..=ROOM_REACTIONS).contains(&(code & !ROOM_REACTION_OFF));
        assert_eq!(signs(&reaction(code)).is_ok(), may, "{code}");
    }
    assert_eq!((ROOM_REACTIONS, ROOM_REACTION_OFF), (6, 0x80));
    for wrong in [
        RoomLineSigned {
            reply_to: None,
            ..reaction(1)
        },
        RoomLineSigned {
            text: "x".into(),
            ..reaction(1)
        },
        RoomLineSigned {
            image: Some(image()),
            ..reaction(0x81)
        },
    ] {
        assert_eq!(signs(&wrong), Err(ClearError::Malformed));
        // And one made by hand and signed all the same is no line to a reader.
        let forged = RoomLine {
            sig: sign_room_line(&alice.id, reaction(1)).unwrap().sig,
            line: wrong,
        };
        assert_eq!(
            verify_room_line(&forged, &alice.pin()),
            Err(ClearError::Malformed)
        );
    }
    // The reaction is inside what is signed: another one, or a text line in its place, is not its author's.
    let signed = sign_room_line(&alice.id, reaction(2)).unwrap();
    for code in [3, 2 | ROOM_REACTION_OFF] {
        let mut changed = signed.clone();
        changed.line.reaction = code;
        assert_eq!(
            verify_room_line(&changed, &alice.pin()),
            Err(ClearError::BadSignature)
        );
    }
}

#[test]
fn an_image_is_one_raw_block_of_a_bounded_size_and_a_kind_a_room_shows() {
    let alice = who(1);
    let with = |change: fn(&mut RoomImage)| {
        let mut picture = image();
        change(&mut picture);
        sign_room_line(
            &alice.id,
            RoomLineSigned {
                image: Some(picture),
                ..full()
            },
        )
        .map(|_| ())
    };
    assert_eq!(with(|_| {}), Ok(()));
    assert_eq!(with(|i| i.size = 1), Ok(()));
    assert_eq!(with(|i| i.size = MAX_ROOM_IMAGE), Ok(()));
    for mime in ROOM_IMAGE_MIMES {
        let mut line = full();
        line.image.as_mut().unwrap().mime = mime.into();
        assert!(sign_room_line(&alice.id, line).is_ok(), "{mime}");
    }
    let wrong: [fn(&mut RoomImage); 8] = [
        |i| i.size = 0,
        |i| i.size = MAX_ROOM_IMAGE + 1,
        |i| i.size = u32::MAX,
        // Not version 1, not raw, not sha2-256, not 32 bytes of it.
        |i| i.cid[0] = 0,
        |i| i.cid[1] = 0x70,
        |i| i.cid[2] = 0x13,
        |i| i.cid[3] = 0x10,
        |i| i.mime = "image/svg+xml".into(),
    ];
    for (n, change) in wrong.into_iter().enumerate() {
        assert_eq!(with(change), Err(ClearError::Malformed), "{n}");
    }
    assert_eq!(MAX_ROOM_IMAGE, 256 * 1024);
    // A type longer than the bound does not pack at all.
    let mut long = full();
    long.image.as_mut().unwrap().mime = "x".repeat(MAX_ROOM_MIME + 1);
    assert!(psio::try_to_pssz(&long).is_err());
}

#[test]
fn a_lines_id_is_over_its_author_and_everything_the_author_signed() {
    let alice = who(1);
    let line = full();
    let id = room_line_id(&line).unwrap();
    // The same line: the same id, on any device, with no key at hand.
    assert_eq!(room_line_id(&full()), Ok(id));
    assert_eq!(
        room_line_id_of(alice.account, &room_line_signed(&line).unwrap()),
        id
    );
    // ANY FIELD that differs: another id. The work is one of them: nobody picks an id by working on.
    let mut ids = vec![id];
    let mut cases = each_field_changed();
    let mut worked = full();
    worked.work.nonce += 1;
    cases.push(("work.nonce", worked));
    let mut reacted = full();
    (reacted.reaction, reacted.text, reacted.image) = (1, String::new(), None);
    cases.push(("reaction", reacted.clone()));
    reacted.reaction = 1 | ROOM_REACTION_OFF;
    cases.push(("reaction taken back", reacted));
    for (name, changed) in cases {
        let other = room_line_id(&changed).unwrap();
        assert!(!ids.contains(&other), "{name}");
        ids.push(other);
    }
    // What is no line has no id.
    let mut blank = full();
    (blank.text, blank.image) = (" ".into(), None);
    assert_eq!(room_line_id(&blank), Err(ClearError::Malformed));
    assert_eq!(
        room_line_id(&RoomLineSigned::default()),
        Err(ClearError::Malformed)
    );
}

#[test]
fn a_lines_work_is_over_everything_it_signs_but_the_works_own_number() {
    let line = full();
    let over = room_line_work_of(&line).unwrap();
    // The number that was found is not inside what it was found for.
    for nonce in [0, 1, u64::MAX] {
        let mut worked = full();
        worked.work.nonce = nonce;
        assert_eq!(room_line_work_of(&worked), Ok(over), "{nonce}");
    }
    // EVERYTHING ELSE IS: the room, the writer, the time, the text, the image, what it names, the block the work
    // starts from. Work found for one line is work for no other.
    let mut seen = vec![over];
    for (name, changed) in each_field_changed() {
        let other = room_line_work_of(&changed).unwrap();
        assert!(!seen.contains(&other), "{name}");
        seen.push(other);
    }
    // And it is not what the line's signature is over: neither stands for the other.
    let mut unworked = full();
    unworked.work.nonce = 0;
    assert_ne!(room_line_signed(&unworked), Ok(over));
}

#[test]
fn a_note_is_signed_by_its_author_and_its_id_is_no_lines() {
    let (alice, bob) = (who(1), who(2));
    let delete = RoomNoteWhat::Delete(RoomDelete {
        id: [9; 16],
        signed: Some([8; 32]),
    });
    let note = make_room_note(
        &alice.id,
        named("lobby"),
        alice.account,
        1,
        1000,
        delete.clone(),
    )
    .unwrap();
    assert_eq!(verify_room_note(&note, &alice.pin()), Ok(()));
    assert_eq!(note.note.tick, 0);
    let id = room_note_id(&note.note).unwrap();
    // Anything changed: not its author's, and another note by its id.
    let changes: [fn(&mut RoomNoteSigned); 7] = [
        |n| n.room = named("other").clone(),
        |n| n.at_ms += 1,
        |n| n.tick += 1,
        |n| n.what = RoomNoteWhat::Pin(Some([9; 16])),
        |n| n.what = RoomNoteWhat::Pin(None),
        |n| {
            n.what = RoomNoteWhat::Delete(RoomDelete {
                id: [9; 16],
                signed: None,
            })
        },
        |n| {
            n.what = RoomNoteWhat::Delete(RoomDelete {
                id: [7; 16],
                signed: Some([8; 32]),
            })
        },
    ];
    let mut ids = vec![id];
    for (n, change) in changes.into_iter().enumerate() {
        let mut changed = note.clone();
        change(&mut changed.note);
        assert_eq!(
            verify_room_note(&changed, &alice.pin()),
            Err(ClearError::BadSignature),
            "{n}"
        );
        let other = room_note_id(&changed.note).unwrap();
        assert!(!ids.contains(&other), "{n}");
        ids.push(other);
    }
    assert_eq!(
        verify_room_note(&note, &bob.pin()),
        Err(ClearError::WrongSender)
    );
    let mut other = alice.pin();
    other.version = 2;
    assert_eq!(
        verify_room_note(&note, &other),
        Err(ClearError::WrongKeyVersion)
    );
    // A note with its counter set is signed as it is.
    let later = sign_room_note(
        &alice.id,
        RoomNoteSigned {
            tick: 9,
            ..note.note.clone()
        },
    )
    .unwrap();
    assert_eq!(verify_room_note(&later, &alice.pin()), Ok(()));
    // Without a room's name: no note, made or read.
    assert_eq!(
        make_room_note(&alice.id, named("ab"), alice.account, 1, 1000, delete).err(),
        Some(ClearError::Malformed)
    );
    let mut short = note.clone();
    short.note.room = named("ab").clone();
    assert_eq!(
        (
            verify_room_note(&short, &alice.pin()),
            room_note_id(&short.note)
        ),
        (Err(ClearError::Malformed), Err(ClearError::Malformed))
    );
}

#[test]
fn where_a_message_stands_is_its_time_then_its_counter_then_its_id() {
    let key = |at_ms: u64, tick: u16, n: u8| RoomKey {
        at_ms,
        tick,
        id: [n; 16],
    };
    let mut keys = [
        key(2, 0, 1),
        key(1, 9, 9),
        key(1, 9, 2),
        key(1, 0, 7),
        key(2, 1, 0),
    ];
    keys.sort();
    assert_eq!(
        keys,
        [
            key(1, 0, 7),
            key(1, 9, 2),
            key(1, 9, 9),
            key(2, 0, 1),
            key(2, 1, 0)
        ]
    );
    assert!(keys.iter().all(|k| *k < RoomKey::LAST));
    let line = full();
    assert_eq!(RoomKey::of(&line, [4; 16]), key(1000, 3, 4));
    assert_eq!(RoomKey::of(&line, [4; 16]).time(), (1000, 3));
    // A stretch holds what is after its lower end and before its upper, neither with it.
    let range = RoomRange {
        after: Some(key(1, 9, 2)),
        before: key(2, 0, 1),
    };
    assert_eq!(
        keys.map(|k| range.holds(&k)),
        [false, false, true, false, false]
    );
    assert!(keys.iter().all(|k| RoomRange::ALL.holds(k)));
    // A note goes by its milliseconds alone, the two ends' own inside; and in an ask for notes alone by its
    // place, under the upper end.
    assert_eq!(
        [0, 1, 2, 3].map(|at_ms| range.dated(at_ms)),
        [false, true, true, false]
    );
    assert_eq!(
        [key(0, 9, 9), key(1, 0, 0), key(2, 0, 0), key(2, 0, 1)].map(|at| range.noted(&at)),
        [false, true, true, false]
    );
}

#[test]
fn the_largest_record_of_each_kind_is_exactly_its_bound() {
    let alice = who(1);
    let room = named(&"r".repeat(MAX_ROOM_NAME));
    let key = RoomKey::LAST;
    // (The largest that PACKS: an image's type of as many bytes as the record takes, which no room shows.)
    let line = RoomLine {
        line: RoomLineSigned {
            room: room.clone(),
            author_version: u32::MAX,
            at_ms: u64::MAX,
            tick: u16::MAX,
            expire: u32::MAX,
            text: "x".repeat(MAX_ROOM_TEXT),
            image: Some(RoomImage {
                mime: "x".repeat(MAX_ROOM_MIME),
                ..image()
            }),
            ..full()
        },
        sig: [1; 64],
    };
    assert_eq!(line.line.parents.len(), MAX_ROOM_PARENTS);
    assert!(line.line.reply_to.is_some());
    let note = make_room_note(
        &alice.id,
        room,
        alice.account,
        u32::MAX,
        u64::MAX,
        RoomNoteWhat::Delete(RoomDelete {
            id: [9; 16],
            signed: Some([8; 32]),
        }),
    )
    .unwrap();
    let ask = RoomAsk {
        room: room.clone(),
        wanted: vec![[7; 16]; MAX_ROOM_WANTED],
        range: Some(RoomRange {
            after: Some(key),
            before: key,
        }),
        most: u32::MAX,
    };
    let row = RoomRow {
        room: room.clone(),
        n: u32::MAX,
        what: RoomRowWhat::Line(RoomKept {
            key,
            line: line.clone(),
            end: Some(u64::MAX),
        }),
    };
    assert_eq!(
        (
            pack(&line.line).unwrap().len(),
            pack(&line).unwrap().len(),
            pack(&note.note).unwrap().len(),
            pack(&note).unwrap().len(),
            pack(&ask).unwrap().len(),
            pack(&row).unwrap().len(),
        ),
        (
            MAX_ROOM_LINE_SIGNED,
            MAX_ROOM_LINE,
            MAX_ROOM_NOTE_SIGNED,
            MAX_ROOM_NOTE,
            MAX_ROOM_ASK,
            MAX_ROOM_ROW,
        )
    );
    // What a device keeps of a line goes round as it was written.
    assert_eq!(unpack::<RoomRow>(&pack(&row).unwrap()), Ok(row));
}

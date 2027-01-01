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
    // The codes there are, written out: six reactions, and each of them taken off again.
    const CODES: [u8; 12] = [1, 2, 3, 4, 5, 6, 0x81, 0x82, 0x83, 0x84, 0x85, 0x86];
    for code in 0..=u8::MAX {
        assert_eq!(signs(&reaction(code)).is_ok(), CODES.contains(&code), "{code}");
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
    let refused = RoomRefused {
        room: room.clone(),
        why: RoomRefusal::Enough,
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
            pack(&refused).unwrap().len(),
        ),
        (
            MAX_ROOM_LINE_SIGNED,
            MAX_ROOM_LINE,
            MAX_ROOM_NOTE_SIGNED,
            MAX_ROOM_NOTE,
            MAX_ROOM_ASK,
            MAX_ROOM_ROW,
            MAX_ROOM_REFUSED,
        )
    );
    // THE WORD THAT NO ANSWER IS GIVEN FOR NOW, as its bytes, for the room "lobby": two of the record's own
    // frame (the size of its fixed part, and where the name begins), THE WORD, and the name to the record's
    // end. One word, which is one byte, and no number. A byte that is no word is no record.
    let word = RoomRefused {
        room: named("lobby").clone(),
        why: RoomRefusal::Enough,
    };
    let bytes = pack(&word).unwrap();
    assert_eq!(bytes, [&[2u8, 2, 1][..], b"lobby"].concat());
    assert_eq!(unpack::<RoomRefused>(&bytes), Ok(word));
    for no_word in [0u8, 2, 255] {
        let other = [&[2u8, 2, no_word][..], b"lobby"].concat();
        assert_eq!(unpack::<RoomRefused>(&other), Err(WireError::Malformed), "{no_word}");
    }
    // What a device keeps of a line goes round as it was written.
    assert_eq!(unpack::<RoomRow>(&pack(&row).unwrap()), Ok(row));
}

// ------------------------------------------------------- fixed known answers

/// The hex of these bytes, read back.
fn unhex(text: &str) -> Vec<u8> {
    (0..text.len() / 2)
        .map(|at| u8::from_str_radix(&text[2 * at..2 * at + 2], 16).unwrap())
        .collect()
}

fn sha256(parts: &[&[u8]]) -> [u8; 32] {
    use sha2::{Digest, Sha256};
    let mut hash = Sha256::new();
    for part in parts {
        hash.update(part);
    }
    hash.finalize().into()
}

/// The identity of the fixed answers: this seed on this chain, as the
/// author 0x0102030405060708 at version 7 of its key row.
fn fixed() -> (chat_core::Identity, chat_core::keys::PinnedKey) {
    let seed: Vec<u8> = (0..32).collect();
    let identity = chat_core::Identity::from_seed(&seed.try_into().unwrap(), b"chat fixed answers");
    let key = identity.pinned(0x0102_0304_0506_0708, 7);
    (identity, key)
}

/// A line with every field set (but the reaction: a reaction has no text).
fn fixed_line() -> RoomLineSigned {
    let mut cid = [0xc1; 36];
    cid[..4].copy_from_slice(&[1, 0x55, 0x12, 0x20]);
    RoomLineSigned {
        room: named("lobby").clone(),
        nonce: [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16],
        author: 0x0102_0304_0506_0708,
        author_version: 7,
        at_ms: 1_700_000_000_123,
        tick: 0x0203,
        expire: 3600,
        reaction: 0,
        parents: vec![[0xa1; 16], [0xa2; 16]],
        work: RoomWork {
            block: 0x0102_0304,
            nonce: 0x1112_1314_1516_1718,
        },
        text: "hello, room".into(),
        reply_to: Some([0xb1; 16]),
        image: Some(RoomImage {
            cid,
            size: 1024,
            mime: "image/png".into(),
        }),
    }
}

/// A note with every field set: an own delete, with the 32 bytes shown.
fn fixed_note() -> RoomNoteSigned {
    RoomNoteSigned {
        room: named("lobby").clone(),
        author: 0x0102_0304_0506_0708,
        author_version: 7,
        at_ms: 1_700_000_000_456,
        tick: 0x0405,
        what: RoomNoteWhat::Delete(RoomDelete {
            id: [0xd1; 16],
            signed: Some([0xd2; 32]),
        }),
    }
}

/// THE BYTES OF A LINE AND OF A NOTE ARE FIXED: what is packed, the 32
/// bytes that are signed, the id and the signature, written out. A room's
/// ids and signatures are over the packed record, so a change of the
/// packing (the format's layout, or a bound that moves a record into
/// another width of offset) would give every line another id and make
/// every kept signature bad, with every other check green: each side of
/// every other comparison packs with the same code.
///
/// WHERE THESE ANSWERS ARE FROM. The packed bytes and the two signatures
/// were MADE BY THIS CODE on 2026-12-31. They are not derived from the
/// format's specification apart from the packer: they hold the bytes to
/// "unchanged". The packed bytes were then read by hand against the
/// format's rules, and read as below. The 32 signed bytes and the ids
/// are not this code's word: they were computed from the packed bytes
/// by another SHA-256 (Python's hashlib), with the labels spelled out.
///
/// THE LINE, 185 bytes. A record begins with the size of its fixed part
/// (here 2 bytes, 55); then the fixed part, each member in its order: a
/// number with its low byte first, bytes as they are, and for a member
/// of no fixed size the place of its bytes, counted from the start of
/// the fixed part (2 bytes each here):
///   3700                      the fixed part is 55 bytes
///   3700                      room: at 55
///   01..10                    nonce, 16 bytes
///   0807060504030201          author
///   07000000                  author_version 7
///   7b68e5cf8b010000          at_ms 1_700_000_000_123
///   0302                      tick 0x0203
///   100e0000                  expire 3600
///   00                        reaction
///   3c00 5c00 6900 7400 8400  parents at 60, work at 92, text at 105,
///                             reply_to at 116, image at 132
/// and then those bytes, with no lengths: "lobby"; the two ids named; the
/// work (0c: its fixed part is 12 bytes; block; nonce); "hello, room";
/// the 16 bytes replied to (an optional that is there is its bare
/// bytes); the image (29: its fixed part is 41 bytes; the cid's 36;
/// size 1024; 29: mime at 41; "image/png").
///
/// THE NOTE, 81 bytes, the same way with places of 1 byte: 18 (24);
/// room at 24; author; version; at_ms 1_700_000_000_456; tick 0x0405;
/// what at 29; "lobby"; 00: a delete; 11 (17); the id's 16; signed at
/// 17; the 32 bytes.
#[test]
fn the_bytes_of_a_line_and_of_a_note_are_fixed() {
    const LINE_PACKED: &str = concat!(
        "370037000102030405060708090a0b0c0d0e0f100807060504030201070000007b68e5cf8b0100000302100e0000003c",
        "005c006900740084006c6f626279a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a20c04",
        "030201181716151413121168656c6c6f2c20726f6f6db1b1b1b1b1b1b1b1b1b1b1b1b1b1b1b12901551220c1c1c1c1c1",
        "c1c1c1c1c1c1c1c1c1c1c1c1c1c1c1c1c1c1c1c1c1c1c1c1c1c1c10004000029696d6167652f706e67",
    );
    const LINE_SIGNED: &str = "21ccc8393451a12b113af6c567dcfb2b15249f72fcc38718bc11650cb540b746";
    const LINE_ID: &str = "9528636c8271d77ecd6357fb699c3d33";
    const LINE_SIG: &str = concat!(
        "f2b98a1ab2d472d27afeab037a1362aa833bc00ecb90fa83b95d080ed5ad505e79175722b016efd9767f6159f0d9a66b",
        "939111aadbe7688885d5dd5d01b82261",
    );
    const LINE_WORK_OF: &str = "d0421acc5b2eac2490dbfee74b064015307f5b52c3aada1655e9ea07ce07823c";
    const NOTE_PACKED: &str = concat!(
        "1818080706050403020107000000c869e5cf8b01000005041d6c6f6262790011d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1",
        "11d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2",
    );
    const NOTE_SIGNED: &str = "1b7df167ad483202e2c9dfd9d5df452758ed3f37bf7367d03c182718acfcc022";
    const NOTE_ID: &str = "3ca4df11215fcc4d7ed84d6456d5b6fa";
    const NOTE_SIG: &str = concat!(
        "03350d25795d95ab425d009711ce2a7929532807234d294bd01b57ba7cddcb8b53d62c431ab2b1f3e58f101164c6ee8d",
        "c3f7cd5acd6b6c28a007eaac0c414d30",
    );
    let (identity, key) = fixed();
    let author = 0x0102_0304_0506_0708u64.to_le_bytes();

    // THE LINE. What is packed; and the fixed bytes are the record again.
    let line = fixed_line();
    let packed = pack(&line).unwrap();
    assert_eq!(hex(&packed), LINE_PACKED);
    assert_eq!(unpack::<RoomLineSigned>(&unhex(LINE_PACKED)).unwrap(), line);
    // What is signed: SHA-256 of the line's label and the packed bytes. Here from the FIXED bytes.
    let signed = sha256(&[b"psibase chat/1/room-line", &unhex(LINE_PACKED)]);
    assert_eq!(hex(&signed), LINE_SIGNED);
    assert_eq!(room_line_signed(&line).unwrap(), signed);
    // The id: the first 16 bytes of SHA-256 of the id's label, the author's 8 bytes and those 32.
    let id = sha256(&[b"psibase chat/1/id-of-room-line", &author, &unhex(LINE_SIGNED)]);
    assert_eq!(hex(&id[..16]), LINE_ID);
    assert_eq!(hex(&room_line_id(&line).unwrap()), LINE_ID);
    // What the work is over: the same record with the work's number zero (its eight bytes, at 99 of the packed
    // bytes), under the work's own label and no other.
    let mut unworked = unhex(LINE_PACKED);
    assert_eq!(unworked[99..107], 0x1112_1314_1516_1718u64.to_le_bytes());
    unworked[99..107].fill(0);
    let work_of = sha256(&[b"psibase chat/1/work-of-room-line", &unworked]);
    assert_eq!(hex(&work_of), LINE_WORK_OF);
    assert_eq!(room_line_work_of(&line).unwrap(), work_of);
    // The signature (deterministic: one value for a key and 32 bytes), and the fixed one is believed.
    let made = sign_room_line(&identity, line.clone()).unwrap();
    assert_eq!(hex(&made.sig), LINE_SIG);
    let fixed = RoomLine {
        line,
        sig: unhex(LINE_SIG).try_into().unwrap(),
    };
    assert_eq!(line_believed(&fixed, &key), Ok(()));

    // THE NOTE, the same way, under the notes' two labels.
    let note = fixed_note();
    assert_eq!(hex(&pack(&note).unwrap()), NOTE_PACKED);
    assert_eq!(unpack::<RoomNoteSigned>(&unhex(NOTE_PACKED)).unwrap(), note);
    let signed = sha256(&[b"psibase chat/1/room-note", &unhex(NOTE_PACKED)]);
    assert_eq!(hex(&signed), NOTE_SIGNED);
    let id = sha256(&[b"psibase chat/1/id-of-room-note", &author, &unhex(NOTE_SIGNED)]);
    assert_eq!(hex(&id[..16]), NOTE_ID);
    assert_eq!(hex(&room_note_id(&note).unwrap()), NOTE_ID);
    let made = sign_room_note(&identity, note.clone()).unwrap();
    assert_eq!(hex(&made.sig), NOTE_SIG);
    let fixed = RoomNote {
        note,
        sig: unhex(NOTE_SIG).try_into().unwrap(),
    };
    assert_eq!(note_believed(&fixed, &key), Ok(()));
}

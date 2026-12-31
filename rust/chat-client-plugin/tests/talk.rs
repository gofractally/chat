//! What a device keeps of the messages of public rooms
//! (`chat_client_plugin::talk`): the rows it writes are sealed and are the
//! room again when the plugin starts again; one room's bound pushes
//! nothing out of another room; a device that comes asks one that holds
//! the room and reads the same page; and calls that change a room take
//! their turns.

mod common;
use chat_client_plugin::talk::{self, Answered, Read, Said};
use chat_core::clear::{make_room_line, room_line_id, sign_room_line};
use chat_core::held::{Outcome, Reads, Why, Writer};
use chat_core::room::{Dropped, Earlier, Standing, Start, WorkAsked, RIGHT_DELETE, RIGHT_PIN};
use chat_core::schema::{self, Carrier, ChatWire, Messages};
use chat_core::wire::*;
use chat_core::{Id, Identity};
use common::{account, seed, Peer, World, CHAIN_ID};

/// The time of the test hosts' clock, and how long a request waits.
const NOW: u64 = 1_700_000_000_000;
const WAIT: u64 = 15_000;

fn room(name: &str) -> RoomName {
    RoomName::new(name).unwrap()
}

/// The chat identity of `user` in these tests: what its device opens.
fn identity(user: &str) -> Identity {
    Identity::from_seed(
        &seed(user).try_into().unwrap(),
        &psio::hex::from_hex(CHAIN_ID).unwrap(),
    )
}

/// What the chain says of `user` as a writer: a member since long, in a
/// room with no timer.
fn reads(user: &str) -> Writer {
    Writer {
        key: identity(user).pinned(account(user), 1),
        standing: Standing {
            member: true,
            joined_ms: 0,
            removed: false,
            rights: 0,
        },
        admins_only: false,
        wait_ms: 0,
        timer: 0,
        every_ms: ROOM_RATE_EVERY_MS,
        work: Default::default(),
    }
}

/// What the chain says of any of the accounts of these tests.
fn anybody(author: Account, _version: u32, _at_ms: u64, _block: u32) -> Option<Writer> {
    ["alice", "bob", "carol"]
        .into_iter()
        .find(|user| account(user) == author)
        .map(reads)
}

/// Line `n` of `user` in `room`, a second after line `n - 1`, naming these.
fn line(user: &str, room: &RoomName, n: u16, parents: &[Id]) -> RoomLine {
    let mut nonce = [0; 16];
    nonce[..2].copy_from_slice(&n.to_le_bytes());
    make_room_line(
        &identity(user),
        room,
        nonce,
        account(user),
        1,
        NOW + n as u64 * 1000,
        0,
        &format!("line {n}"),
        None,
        parents,
    )
    .unwrap()
}

/// The same with an image of the largest size a line may name.
fn pictured(user: &str, room: &RoomName, n: u16) -> RoomLine {
    let mut cid = [n as u8; 36];
    cid[..4].copy_from_slice(&[1, 0x55, 0x12, 0x20]);
    let mut signed = line(user, room, n, &[]).line;
    signed.image = Some(RoomImage {
        cid,
        size: MAX_ROOM_IMAGE,
        mime: "image/png".into(),
    });
    sign_room_line(&identity(user), signed).unwrap()
}

fn id(line: &RoomLine) -> Id {
    room_line_id(&line.line).unwrap()
}

/// A device takes a line as it is written: at the line's own time.
fn takes(device: &Peer, line: &RoomLine) -> (Outcome, bool) {
    let (line, by) = (line.clone(), anybody(line.line.author, 1, 0, 0).unwrap());
    let now = line.line.at_ms;
    device
        .on(move |host| host.run(async move { talk::take_line(&line, &by, now).await }))
        .unwrap()
}

/// When pages are read and peers are asked in these tests: an hour after
/// the lines.
const LATER: u64 = NOW + 3_600_000;

fn opens(device: &Peer, name: &RoomName, keep: u32, made_here: bool) -> bool {
    let name = name.clone();
    device
        .on(move |host| host.run(async move { talk::open(&name, keep, made_here).await }))
        .unwrap()
}

fn page(device: &Peer, name: &RoomName, peers: u32) -> Read {
    let name = name.clone();
    device
        .on(move |host| host.run(async move { talk::page(&name, peers, LATER, WAIT).await }))
        .unwrap()
}

fn texts(read: &Read) -> Vec<String> {
    read.lines.iter().map(|line| line.text.clone()).collect()
}

/// The rows of the `Talk` table as the host keeps them: how many, and
/// whether these bytes stand anywhere in a key or a value.
fn kept(device: &Peer, needle: &'static [u8]) -> (usize, bool) {
    device.on(move |host| {
        let rows = host.store.tables.get("Talk").cloned().unwrap_or_default();
        let found = rows.iter().any(|(key, value)| {
            let has = |bytes: &[u8]| bytes.windows(needle.len()).any(|at| at == needle);
            has(key) || has(value)
        });
        (rows.len(), found)
    })
}

#[test]
fn what_a_device_keeps_of_a_room_is_sealed_and_is_the_room_again_when_the_plugin_starts_again() {
    let world = World::new();
    let alice = world.member("alice");
    let lobby = room("lobby");
    // Nothing is kept of a room that was not opened; a name that is none opens nothing.
    assert!(alice
        .on({
            let lobby = lobby.clone();
            move |host| host.run(async move { talk::page(&lobby, 0, NOW, WAIT).await })
        })
        .is_err());
    assert_eq!(kept(&alice, b"lobby"), (0, false));
    assert!(opens(&alice, &lobby, 8, true));
    assert!(!opens(&alice, &lobby, 99, false));
    assert_eq!(kept(&alice, b"lobby").0, 1);
    // Five lines of bob as they are written, each naming the one before; and one of the user's own.
    let mut made: Vec<RoomLine> = vec![];
    for n in 1..=5u16 {
        let parents: Vec<Id> = made.last().map(id).into_iter().collect();
        let next = line("bob", &lobby, n, &parents);
        let (taking, by) = (next.clone(), reads("bob"));
        let took = alice.on(move |host| {
            let now = NOW + n as u64 * 1000;
            host.run(async move { talk::take_line(&taking, &by, now).await })
        });
        assert_eq!(took, Ok((Outcome::Kept, true)), "{n}");
        made.push(next);
    }
    let said = Said {
        text: "mine".into(),
        reply_to: Some(id(&made[4])),
        ..Said::default()
    };
    let (name, by) = (lobby.clone(), reads("alice"));
    let (own, what, pass_on) = alice
        .on(move |host| {
            let author = account("alice");
            host.run(
                async move { talk::write_line(&name, author, 1, &by, NOW + 6000, said).await },
            )
        })
        .unwrap();
    // It is signed by the chat key this device opened (the judge took it), dated by the clock handed in, and
    // names the newest line.
    assert_eq!((what, pass_on), (Outcome::Kept, true));
    assert_eq!(
        (own.line.at_ms, own.line.tick, own.line.parents.clone()),
        (NOW + 6000, 0, vec![id(&made[4])])
    );
    assert_ne!(own.line.nonce, [0; 16]);
    let read = page(&alice, &lobby, 0);
    assert_eq!(
        texts(&read),
        ["line 1", "line 2", "line 3", "line 4", "line 5", "mine"]
    );
    assert_eq!((read.pinned, read.earlier), (None, Earlier::Start));
    assert_eq!(read.lines[5].id, id(&own));
    // THE HOST KEEPS a head and six lines, and reads nothing of them: not the room's name, not a text.
    assert_eq!(kept(&alice, b"lobby"), (7, false));
    assert_eq!(kept(&alice, b"line 3"), (7, false));
    assert_eq!(kept(&alice, b"mine"), (7, false));
    // THE PLUGIN STARTS AGAIN over what the host kept: the same page, from the rows.
    let alice = world.restart(alice);
    assert_eq!(page(&alice, &lobby, 0), read);
    // A line it holds is not taken again; and over the room's bound of eight the oldest leave.
    assert_eq!(
        takes(&alice, &made[0]),
        (Outcome::Dropped(Dropped::Seen), false)
    );
    for n in 7..=10u16 {
        assert_eq!(
            takes(&alice, &line("carol", &lobby, n, &[])),
            (Outcome::Kept, true)
        );
    }
    let read = page(&alice, &lobby, 0);
    assert_eq!(read.lines.len(), 8);
    assert_eq!(read.lines[0].text, "line 3");
    assert_eq!(read.earlier, Earlier::NotKept);
    assert_eq!(kept(&alice, b"lobby").0, 9);
    assert_eq!(
        takes(&alice, &made[0]),
        (Outcome::Left(Why::BeyondKept), false)
    );
    // And the same once more after another start: the edge is in the rows too.
    let alice = world.restart(alice);
    assert_eq!(page(&alice, &lobby, 0), read);
    assert_eq!(
        takes(&alice, &made[0]),
        (Outcome::Left(Why::BeyondKept), false)
    );
}

/// One room over its bound pushes out its own oldest lines and nothing of
/// another room, whatever its lines claim for their images. (Once every
/// room of a device shared one budget, and a line was charged the size it
/// claimed for an image: lines in one room emptied the others.)
#[test]
fn a_room_over_its_bound_pushes_nothing_out_of_another_room() {
    let world = World::new();
    let alice = world.member("alice");
    let (lobby, other) = (room("lobby"), room("other"));
    assert!(opens(&alice, &lobby, 4, false) && opens(&alice, &other, 4, false));
    for n in 1..=4u16 {
        assert_eq!(takes(&alice, &line("bob", &lobby, n, &[])), (Outcome::Kept, true));
    }
    let before = page(&alice, &lobby, 0);
    assert_eq!(before.lines.len(), 4);
    // Forty lines in the other room, each claiming the largest image: 10 MiB claimed against a bound of 4.
    for n in 1..=40u16 {
        assert_eq!(takes(&alice, &pictured("carol", &other, n)), (Outcome::Kept, true));
    }
    assert_eq!(
        texts(&page(&alice, &other, 0)),
        ["line 37", "line 38", "line 39", "line 40"]
    );
    assert_eq!(page(&alice, &lobby, 0), before);
    // Two heads and four rows a room.
    assert_eq!(kept(&alice, b"lobby").0, 10);
    let alice = world.restart(alice);
    assert_eq!(page(&alice, &lobby, 0), before);
}

/// An ask or an answer as it crosses from one device to another: through
/// the envelope of the room's carrier, as one half of a call.
fn carried(message: ChatWire) -> ChatWire {
    let frame = message.pack_call(7).unwrap();
    assert!(frame.len() <= MAX_FRAME);
    let (opened, call) = schema::open(Carrier::Room, &frame).unwrap();
    assert_eq!(call, Some(7));
    opened
}

#[test]
fn a_device_that_comes_asks_one_that_holds_the_room_and_reads_the_same_page() {
    let world = World::new();
    let (alice, bob) = (world.member("alice"), world.member("bob"));
    let lobby = room("lobby");
    // Alice made the room and holds 150 lines of carol, each naming the one before.
    assert!(opens(&alice, &lobby, 512, true));
    let mut last: Option<Id> = None;
    for n in 1..=150u16 {
        let parents: Vec<Id> = last.into_iter().collect();
        let next = line("carol", &lobby, n, &parents);
        last = Some(id(&next));
        assert_eq!(takes(&alice, &next), (Outcome::Kept, true));
    }
    // Bob comes with nothing. What his device asks goes to alice's, her answer comes back, and he asks on
    // until there is nothing to ask: no more than an answer's worth of lines at a time.
    assert!(opens(&bob, &lobby, 512, false));
    let name = lobby.clone();
    let mut asks: Vec<RoomAsk> = bob
        .on(move |host| host.run(async move { talk::peer_came(&name, 0, 1, LATER, 64).await }))
        .unwrap();
    let mut answers = 0;
    while let Some(ask) = asks.pop() {
        let ChatWire::RoomAsk(asked) = carried(ChatWire::RoomAsk(ask.clone())) else {
            panic!()
        };
        let answer = alice
            .on(move |host| host.run(async move { talk::answer(&asked, 0, LATER, WAIT).await }))
            .unwrap()
            .expect("alice keeps the room");
        assert!(answer.lines.len() <= MAX_ANSWER_LINES);
        let ChatWire::RoomAnswer(answer) = carried(ChatWire::RoomAnswer(answer)) else {
            panic!()
        };
        let name = lobby.clone();
        let (took, next): (Answered, Option<RoomAsk>) = bob
            .on(move |host| {
                host.run(async move {
                    let took = talk::take_answer(&ask, &answer, 0, LATER, anybody).await?;
                    let next = talk::next_ask(&name, 1, LATER, 64).await?;
                    Ok((took, next))
                })
            })
            .unwrap();
        assert!(took
            .lines
            .iter()
            .all(|what| matches!(what, Outcome::Kept | Outcome::Dropped(Dropped::Seen))));
        asks.extend(took.more);
        asks.extend(next);
        answers += 1;
        assert!(answers < 100);
    }
    assert!(answers > 3, "{answers}");
    let (hers, his) = (page(&alice, &lobby, 0), page(&bob, &lobby, 1));
    assert_eq!(his.lines.len(), 150);
    assert_eq!(his.lines, hers.lines);
    assert_eq!((hers.earlier, his.earlier), (Earlier::Start, Earlier::Start));
    // An ask for a room that a device keeps nothing of is answered with nothing.
    let stranger = RoomAsk {
        room: room("elsewhere"),
        wanted: vec![],
        range: Some(RoomRange::ALL),
        most: 10,
    };
    assert_eq!(
        alice.on(move |host| host.run(async move { talk::answer(&stranger, 0, LATER, WAIT).await })),
        Ok(None)
    );
    // Bob's device starts again: it reads from its rows what it took from the answers.
    let bob = world.restart(bob);
    assert_eq!(page(&bob, &lobby, 0).lines, hers.lines);
}

/// What was written before reaches a device in an answer to an ask the
/// device made, and by no other door. A line dated in the past that comes
/// by itself is out of its time; an answer to an ask the device did not
/// make brings nothing in; and the answer to its own ask is taken once.
#[test]
fn a_line_dated_in_the_past_comes_only_in_an_answer_to_an_ask_of_this_device() {
    let world = World::new();
    let bob = world.member("bob");
    let lobby = room("lobby");
    assert!(opens(&bob, &lobby, 16, false));
    let old = line("carol", &lobby, 1, &[]);
    // By itself, an hour after its date.
    let (taking, by) = (old.clone(), reads("carol"));
    let alone = bob.on(move |host| host.run(async move { talk::take_line(&taking, &by, LATER).await }));
    assert_eq!(alone, Ok((Outcome::Dropped(Dropped::OutOfTime), false)));
    // In an answer to an ask that the device did not make: a peer chose "everything" for itself.
    let everything = RoomAsk {
        room: lobby.clone(),
        wanted: vec![],
        range: Some(RoomRange::ALL),
        most: 64,
    };
    let answer = RoomAnswer {
        room: lobby.clone(),
        notes: vec![],
        lines: vec![old.clone()],
        whole: true,
        start: true,
    };
    let take = |ask: &RoomAsk| {
        let (ask, answer) = (ask.clone(), answer.clone());
        bob.on(move |host| {
            host.run(async move { Ok(talk::take_answer(&ask, &answer, 0, LATER, anybody).await?.lines) })
        })
    };
    assert_eq!(take(&everything), Ok(vec![Outcome::Left(Why::NotAsked)]));
    assert_eq!(page(&bob, &lobby, 1).lines.len(), 0);
    // A peer comes and the device asks: a device that holds nothing asks for everything. The answer to
    // that ask is taken, and a second answer to it is not.
    let name = lobby.clone();
    let asks = bob
        .on(move |host| host.run(async move { talk::peer_came(&name, 0, 1, LATER, 64).await }))
        .unwrap();
    assert!(asks.contains(&everything));
    assert_eq!(take(&everything), Ok(vec![Outcome::Kept]));
    assert_eq!(take(&everything), Ok(vec![Outcome::Left(Why::NotAsked)]));
    assert_eq!(texts(&page(&bob, &lobby, 1)), ["line 1"]);
}

/// The room is judged, changed and written by one call at a time, so a
/// writer's rate is read and written between any two of its lines: eleven
/// lines of one writer that reach a device at once are ten taken and one
/// too fast, as when they come one after the other. (Without the turns
/// every call would read the rows for itself, here just after a start,
/// and the last to write would leave one line of the eleven.)
#[test]
fn calls_that_change_a_room_take_their_turns() {
    let world = World::new();
    let alice = world.member("alice");
    let lobby = room("lobby");
    assert!(opens(&alice, &lobby, 16, false));
    // The plugin starts again, so nothing of the room is in memory when the lines come.
    let alice = world.restart(alice);
    let lines: Vec<RoomLine> = (1..=11u16).map(|n| line("bob", &lobby, n, &[])).collect();
    let now = NOW + 11_000;
    let last = alice.on({
        let lines = lines.clone();
        move |host| {
            for line in &lines[..10] {
                let (line, by) = (line.clone(), reads("bob"));
                psibase_client_plugin::spawn(async move {
                    let took = talk::take_line(&line, &by, now).await?;
                    assert_eq!(took, (Outcome::Kept, true));
                    Ok(())
                });
            }
            let (line, by) = (lines[10].clone(), reads("bob"));
            host.run(async move { talk::take_line(&line, &by, now).await })
        }
    });
    assert_eq!(last, Ok((Outcome::Dropped(Dropped::TooFast), false)));
    let read = page(&alice, &lobby, 0);
    assert_eq!(read.lines.len(), 10);
    assert_eq!((&*read.lines[0].text, &*read.lines[9].text), ("line 1", "line 10"));
    assert_eq!(kept(&alice, b"lobby").0, 11);
    let alice = world.restart(alice);
    assert_eq!(page(&alice, &lobby, 0), read);
}

/// What the judge is handed is made from the chain's rows in one place:
/// membership and the ban as they are now, the settings and the rights
/// as they stood at the record's own date, and nothing where the
/// policy's log does not reach.
#[test]
fn the_judge_is_handed_what_stood_at_a_records_own_date() {
    use chat_wire::policy::{Policy, Settings, EVERY_RIGHT, POLICY_LOG};
    let (owner, alice) = (account("carol"), account("alice"));
    let made = NOW - 3_600_000;
    let mut policy = Policy::new(made, owner);
    // A minute in: only admins write, a wait of 30 s, lines end after an hour. Two minutes in: alice has a
    // seat. Three minutes in: it is taken away. The interval is turned to five seconds.
    let closed = Settings {
        admins_only: true,
        wait_s: 30,
        timer_s: 3600,
        effort: 0,
    };
    policy.set(made + 60_000, closed).unwrap();
    policy.seat(made + 120_000, alice, EVERY_RIGHT).unwrap();
    policy.seat(made + 180_000, alice, 0).unwrap();
    policy.set_every(5000).unwrap();
    let chain = talk::Chain {
        policy: &policy,
        key: identity("alice").pinned(alice, 1),
        member: true,
        joined_s: 1_700_000_000,
        banned: false,
        start: None,
    };
    let at = |at_ms: u64| match talk::reads(&chain, alice, at_ms) {
        Reads::Writer(by) => Some((
            by.admins_only,
            by.wait_ms,
            by.timer,
            by.every_ms,
            by.standing.rights & (RIGHT_DELETE | RIGHT_PIN),
        )),
        _ => None,
    };
    let both = RIGHT_DELETE | RIGHT_PIN;
    assert_eq!(
        [
            at(made - 1),
            at(made),
            at(made + 60_000),
            at(made + 120_000),
            at(made + 179_999),
            at(made + 180_000),
            at(NOW),
        ],
        [
            None,
            Some((false, 0, 0, 5000, 0)),
            Some((true, 30_000, 3600, 5000, 0)),
            Some((true, 30_000, 3600, 5000, both)),
            Some((true, 30_000, 3600, 5000, both)),
            Some((true, 30_000, 3600, 5000, 0)),
            Some((true, 30_000, 3600, 5000, 0)),
        ]
    );
    // MEMBERSHIP IS READ NOW, whatever the record's date: a ban and a leaving hold at once.
    let now = |chain: &talk::Chain| match talk::reads(chain, alice, made + 120_000) {
        Reads::Writer(by) => Some((by.standing.member, by.standing.removed, by.standing.joined_ms)),
        _ => None,
    };
    assert_eq!(now(&chain), Some((true, false, 1_700_000_000_000)));
    let banned = talk::Chain { banned: true, member: false, ..chain };
    assert_eq!(now(&banned), Some((false, true, 1_700_000_000_000)));
    // THE HELD ROOM, handed that: alice's delete of another's line, dated into her time in the seat, is
    // taken by a device that comes after the seat was taken away; one dated after it is refused. (The
    // device comes and asks for the notes made since: the two are a peer's answer to that ask.)
    let world = World::new();
    let device = world.member("bob");
    let lobby = room("lobby");
    assert!(opens(&device, &lobby, 16, false));
    let (in_seat, after) = (made + 150_000, made + 200_000);
    let note = |at_ms: u64, of: u8| {
        chat_core::clear::make_room_note(
            &identity("alice"),
            &lobby,
            alice,
            1,
            at_ms,
            RoomNoteWhat::Delete(RoomDelete {
                id: [of; 16],
                signed: None,
            }),
        )
        .unwrap()
    };
    let (kept, refused) = (note(in_seat, 1), note(after, 2));
    let took = device.on({
        let (policy, name) = (policy.clone(), lobby.clone());
        move |host| {
            host.run(async move {
                let chain = talk::Chain {
                    policy: &policy,
                    key: identity("alice").pinned(alice, 1),
                    member: true,
                    joined_s: 0,
                    banned: false,
                    start: None,
                };
                let asks = talk::peer_came(&name, 0, 1, LATER, 64).await?;
                let since = asks.iter().find(|ask| ask.most == 0).expect("the notes are asked for");
                let answer = RoomAnswer {
                    room: name.clone(),
                    notes: vec![kept, refused],
                    lines: vec![],
                    whole: true,
                    start: false,
                };
                let read = |author, _version, at_ms, _block| talk::reads(&chain, author, at_ms);
                Ok(talk::take_answer(since, &answer, 0, LATER, read).await?.notes)
            })
        }
    });
    assert_eq!(took, Ok(vec![Outcome::Kept, Outcome::Dropped(Dropped::NoRight)]));
    // AFTER 64 MORE CHANGES the log reaches her time in the seat no longer: her delete could not be checked.
    let mut later = policy.clone();
    for n in 1..=POLICY_LOG as u32 {
        later.set(made + 180_000 + n as u64, Settings { timer_s: n, ..closed }).unwrap();
    }
    let chain = talk::Chain { policy: &later, ..chain };
    assert!(matches!(talk::reads(&chain, alice, in_seat), Reads::BeyondReach));
    assert!(matches!(talk::reads(&chain, alice, NOW), Reads::Writer(_)));
    // THE EFFORT OF THE WORK is read for the record's date as the other settings are, and the block the
    // caller read for the line is handed on as it is.
    let mut asks = policy.clone();
    asks.set(made + 240_000, Settings { effort: 9, ..closed }).unwrap();
    let block = Start {
        block: 7,
        id: [1; 32],
        made_ms: made,
    };
    let chain = talk::Chain { policy: &asks, start: Some(block), ..chain };
    let work = |at_ms: u64| match talk::reads(&chain, alice, at_ms) {
        Reads::Writer(by) => Some(by.work),
        _ => None,
    };
    let asked = |effort: u32| Some(WorkAsked { effort, start: Some(block) });
    assert_eq!([work(made + 239_999), work(made + 240_000), work(NOW)], [asked(0), asked(9), asked(9)]);
}

/// A room that asks for work: a line of the user's own is given its work
/// by the plugin, over the line as it is signed and from the block that
/// is handed in; another device takes it by that block, and takes no
/// line without the work.
#[test]
fn a_line_written_where_the_room_asks_for_work_carries_it() {
    let world = World::new();
    let (alice, bob) = (world.member("alice"), world.member("bob"));
    let lobby = room("lobby");
    assert!(opens(&alice, &lobby, 16, true));
    assert!(opens(&bob, &lobby, 16, false));
    let block = Start {
        block: 40,
        id: [3; 32],
        made_ms: NOW - 2000,
    };
    let asked = |start: Option<Start>| Writer {
        work: WorkAsked { effort: 5, start },
        ..reads("alice")
    };
    let write = |by: Writer| {
        let name = lobby.clone();
        alice.on(move |host| {
            let author = account("alice");
            let said = Said {
                text: "worked".into(),
                ..Said::default()
            };
            host.run(async move { talk::write_line(&name, author, 1, &by, NOW, said).await })
        })
    };
    // No block was read: nothing is written.
    assert!(write(asked(None)).is_err());
    assert_eq!(page(&alice, &lobby, 0).lines.len(), 0);
    let (own, what, pass_on) = write(asked(Some(block))).unwrap();
    assert_eq!((what, pass_on), (Outcome::Kept, true));
    assert_eq!(own.line.work.block, 40);
    // Another device: handed no block it takes nothing; handed the block the line names, it takes the line.
    let take = |line: &RoomLine, by: Writer| {
        let line = line.clone();
        bob.on(move |host| host.run(async move { talk::take_line(&line, &by, NOW).await }))
            .unwrap()
    };
    assert_eq!(take(&own, asked(None)), (Outcome::Dropped(Dropped::NoWork), false));
    assert_eq!(take(&own, asked(Some(block))), (Outcome::Kept, true));
    // A line that was written with no work is not taken where work is asked.
    let plain = line("alice", &lobby, 0, &[]);
    let named = Start { block: 0, ..block };
    assert_eq!(take(&plain, asked(Some(named))), (Outcome::Dropped(Dropped::NoWork), false));
    assert_eq!(texts(&page(&bob, &lobby, 0)), ["worked"]);
}

//! What a device keeps of the messages of public rooms
//! (`chat_client_plugin::talk`): the rows it writes are sealed and are the
//! room again when the plugin starts again; one room's bound pushes
//! nothing out of another room; a device that comes asks one that holds
//! the room and reads the same page; and calls that change a room take
//! their turns.

mod common;
use chat_client_plugin::talk::{self, Answered, NotYet, Noted, Read, Said};
use chat_core::clear::{make_room_line, make_room_note, room_line_id, sign_room_line};
use chat_core::held::{Outcome, Reads, Refused, Why, Writer};
use chat_core::room::{Dropped, Earlier, Start, WorkAsked, RIGHT_DELETE, RIGHT_PIN};
use chat_core::schema::{self, Carrier, ChatWire, Messages};
use chat_core::wire::*;
use chat_core::{Id, Identity};
use chat_wire::keys::KeyRow;
use chat_wire::policy::{By, Policy, Seat, Settings, POLICY_DAY_MS};
use common::{account, seed, Peer, World, Writing, CHAIN_ID};
use std::future::Future;
use std::task::{Context, Waker};

/// The time of the test hosts' clock, and how long a request waits.
const NOW: u64 = 1_700_000_000_000;
const WAIT: u64 = 15_000;

/// WHAT A USER IS TOLD where nothing of its own is written yet, one text
/// for each cause (`talk::NotYet`), WRITTEN OUT HERE. Taken from the
/// plugin's own `NotYet::text`, a test would hold which cause was chosen
/// and not the words: two texts that changed places would pass.
const NOT_YET_WAIT: &str = "this account writes nothing in that room yet: its wait there is not over";
const NOT_YET_CHANGED: &str =
    "nothing is written in that room yet: it was made or changed later than this device's clock reaches";
const NOT_YET_RATE: &str =
    "this account writes no line in that room yet: by the room's rate its next line is not due";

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

/// The policy of the rooms of these tests: made long ago by an account
/// that writes nothing here, and never changed.
fn policy() -> Policy {
    Policy::new(0, account("dave"))
}

/// The chat identity that signs under version `version` of `user`'s
/// keys. EACH VERSION HAS KEYS OF ITS OWN: version 1 is what the user's
/// device opens ([`identity`]); every other is made from the user's
/// seed and the version's number, and is another pair of keys.
fn version_of(user: &str, version: u32) -> Identity {
    if version == 1 {
        return identity(user);
    }
    let mut seed: [u8; 32] = seed(user).try_into().unwrap();
    seed[28..].copy_from_slice(&version.to_le_bytes());
    Identity::from_seed(&seed, &psio::hex::from_hex(CHAIN_ID).unwrap())
}

/// Version `version` of `user`'s chat keys as a key row says them, set
/// at `set_at`: the keys of that version, which are no other version's.
fn key_row(user: &str, version: u32, set_at: u32) -> KeyRow {
    let keys = version_of(user, version).pinned(account(user), version);
    KeyRow {
        version,
        enc_key: keys.enc.to_vec(),
        sign_key: keys.sign.to_vec(),
        set_at,
    }
}

/// What the chain keeps of `user`'s keys: version 1, in force since
/// long, and nothing before it.
fn keys(user: &str) -> talk::Keys<'static> {
    talk::Keys {
        in_force: Box::leak(Box::new(key_row(user, 1, 0))),
        earlier: &[],
    }
}

/// What the chain says of `room` and of `user` in it: a member since
/// long, with a key row of version 1.
fn chain<'a>(policy: &'a Policy, room: &'a RoomName, user: &str) -> talk::Chain<'a> {
    talk::Chain {
        room,
        policy,
        keys: Some(keys(user)),
        member: true,
        joined_s: 0,
        made_s: 0,
        banned: false,
        start: None,
    }
}

/// What the judge is handed for a record of `user` in `room` dated
/// `at_ms`, made where the plugin makes it.
fn reads(user: &str, room: &RoomName, at_ms: u64) -> Writer {
    match talk::reads(&chain(&policy(), room, user), account(user), 1, at_ms) {
        Reads::Writer(by) => by,
        other => panic!("{other:?}"),
    }
}

/// What the chain says in `room` of any of the accounts of these tests;
/// of another the caller knows nothing yet.
fn anybody(room: &RoomName) -> impl Fn(Account, u32, u64, u32) -> Reads {
    let room = room.clone();
    move |author, _version, at_ms, _block| {
        let mut users = ["alice", "bob", "carol"].into_iter();
        let known = users.find(|user| account(user) == author);
        known.map_or(Reads::NotYet, |user| Reads::Writer(reads(user, &room, at_ms)))
    }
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

/// Line `n` of `user` in `room`, dated `at_ms`, that names version
/// `names` of its author's keys and is signed with the keys of version
/// `signer`.
fn versioned(user: &str, room: &RoomName, n: u16, at_ms: u64, names: u32, signer: u32) -> RoomLine {
    let mut nonce = [0; 16];
    nonce[..2].copy_from_slice(&n.to_le_bytes());
    make_room_line(
        &version_of(user, signer),
        room,
        nonce,
        account(user),
        names,
        at_ms,
        0,
        &format!("line {n}"),
        None,
        &[],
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
    let (name, line) = (line.line.room.clone(), line.clone());
    let now = line.line.at_ms;
    let Reads::Writer(by) = anybody(&name)(line.line.author, 1, now, 0) else {
        panic!("a writer of these tests")
    };
    device
        .on(move |host| host.run(async move { talk::take_line(&name, &line, &by, now).await }))
        .unwrap()
}

/// When pages are read and peers are asked in these tests: an hour after
/// the lines.
const LATER: u64 = NOW + 3_600_000;

fn opens(device: &Peer, name: &RoomName, keep: u32, made_here: bool) -> bool {
    let name = name.clone();
    device
        .on(move |host| host.run(async move { talk::open(&name, keep, made_here, 0).await }))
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
        let (name, taking) = (lobby.clone(), next.clone());
        let by = reads("bob", &lobby, next.line.at_ms);
        let took = alice.on(move |host| {
            let now = NOW + n as u64 * 1000;
            host.run(async move { talk::take_line(&name, &taking, &by, now).await })
        });
        assert_eq!(took, Ok((Outcome::Kept, true)), "{n}");
        made.push(next);
    }
    let said = Said {
        text: "mine".into(),
        reply_to: Some(id(&made[4])),
        ..Said::default()
    };
    let name = lobby.clone();
    let (own, what, pass_on) = alice
        .on(move |host| {
            let author = account("alice");
            host.run(async move {
                let policy = policy();
                let chain = chain(&policy, &name, "alice");
                talk::write_line(&name, author, 1, &chain, NOW + 6000, said).await
            })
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
    let came = bob
        .on(move |host| host.run(async move { talk::peer_came(&name, 0, 1, LATER, 64).await }))
        .unwrap();
    // (Every ask goes to the one peer there is, number 0.)
    assert!(came.iter().all(|to| to.peers == 1));
    let mut asks: Vec<RoomAsk> = came.into_iter().map(|to| to.ask).collect();
    let mut answers = 0;
    while let Some(ask) = asks.pop() {
        let ChatWire::RoomAsk(asked) = carried(ChatWire::RoomAsk(ask.clone())) else {
            panic!()
        };
        let link = lobby.clone();
        let answer = alice
            .on(move |host| host.run(async move { talk::answer(&link, &asked, 0, 0, LATER, WAIT).await }))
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
                    let read = anybody(&ask.room);
                    let took = talk::take_answer(&ask, &answer, 0, LATER, read).await?;
                    let next = talk::next_ask(&name, 1, LATER, 64).await?;
                    assert!(next.len() <= 1 && next.iter().all(|to| to.peers == 1));
                    Ok((took, next.into_iter().next().map(|to| to.ask)))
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
    // She made the room, and reads where it starts. He is told that nothing earlier was given: that the
    // room starts there is his peer's word, and no page reads a peer's word as the room's.
    assert_eq!((hers.earlier, his.earlier), (Earlier::Start, Earlier::None));
    // An ask over the link of a room that a device keeps nothing of is refused in one word; and in another,
    // the ask of a peer that the device has no number for: the door that answers is the one that counts.
    let stranger = RoomAsk {
        room: room("elsewhere"),
        wanted: vec![],
        range: Some(RoomRange::ALL),
        most: 10,
    };
    let unnumbered = RoomAsk {
        room: lobby.clone(),
        ..stranger.clone()
    };
    let refused = alice.on(move |host| {
        host.run(async move {
            let elsewhere = talk::answer(&stranger.room, &stranger, 0, 0, LATER, WAIT).await?;
            let link = &unnumbered.room;
            let nobody = talk::answer(link, &unnumbered, ROOM_ASK_PEERS, 0, LATER, WAIT).await?;
            Ok((elsewhere, nobody))
        })
    });
    assert_eq!(refused, Ok((Err(Refused::OtherRoom), Err(Refused::Enough))));
    // Bob's device starts again: it reads from its rows what it took from the answers.
    let bob = world.restart(bob);
    assert_eq!(page(&bob, &lobby, 0).lines, hers.lines);
}

/// AN ASK IS ANSWERED FOR THE ROOM OF ITS LINK. The device keeps two
/// rooms. A peer linked for the lobby that asks for the side room is
/// refused in the word for another room, however often it asks, and is
/// counted nowhere: the peer that has its number in the side room is
/// given every answer of its window there, and so is the peer of that
/// number in the lobby. (Once the room was picked by the ask's own
/// name: the peer of one room was answered from the other, and its asks
/// spent the count of the peer that has its number there.)
#[test]
fn an_ask_that_names_another_room_than_its_links_is_refused_and_counted_nowhere() {
    let world = World::new();
    let alice = world.member("alice");
    let (lobby, side) = (room("lobby"), room("side"));
    assert!(opens(&alice, &lobby, 8, true) && opens(&alice, &side, 8, true));
    assert_eq!(takes(&alice, &line("carol", &side, 1, &[])), (Outcome::Kept, true));
    let everything = |room: &RoomName| RoomAsk {
        room: room.clone(),
        wanted: vec![],
        range: Some(RoomRange::ALL),
        most: 10,
    };
    let (for_lobby, for_side) = (everything(&lobby), everything(&side));
    // What a peer is given in one window by a device that keeps eight lines.
    let window = room_window_answers(8) as usize;
    let (strange, there, here) = alice
        .on(move |host| {
            host.run(async move {
                // How many lines each answer to this ask over this link holds, or the word it is refused in.
                async fn asked(link: &RoomName, ask: &RoomAsk, times: usize) -> Vec<Result<usize, Refused>> {
                    let mut answers = vec![];
                    for _ in 0..times {
                        let answer = talk::answer(link, ask, 0, 0, LATER, WAIT).await.unwrap();
                        answers.push(answer.map(|answer| answer.lines.len()));
                    }
                    answers
                }
                // THE PEER LINKED FOR THE LOBBY asks for the side room, twice as often as a window gives.
                let strange = asked(&lobby, &for_side, 2 * window).await;
                // THE PEER OF THAT NUMBER IN THE SIDE ROOM, and the one in the lobby, each ask for their own
                // room, once more often than a window gives.
                let there = asked(&side, &for_side, window + 1).await;
                let here = asked(&lobby, &for_lobby, window + 1).await;
                Ok((strange, there, here))
            })
        })
        .unwrap();
    assert_eq!(strange, vec![Err(Refused::OtherRoom); 2 * window]);
    let given = |lines: usize| {
        let mut given = vec![Ok(lines); window];
        given.push(Err(Refused::Enough));
        given
    };
    assert_eq!((there, here), (given(1), given(0)));
}

/// ON A PEER'S WORD THAT IT ANSWERS NO MORE FOR NOW the device asks that
/// peer nothing for a window of its own clock: not at its coming, and not
/// what is due. A word that names another room than the link's is no
/// word for this one. When the window has passed, the peer is asked as
/// one that came, where the device asks what is due.
#[test]
fn on_a_peers_word_that_it_answers_no_more_the_device_asks_it_nothing_for_a_window() {
    let world = World::new();
    let bob = world.member("bob");
    let lobby = room("lobby");
    assert!(opens(&bob, &lobby, 64, false));
    let everything = RoomAsk {
        room: lobby.clone(),
        wanted: vec![],
        range: Some(RoomRange::ALL),
        most: 64,
    };
    // Two peers come. Each is asked for the notes made since, and for everything: the first by the ask
    // that is due, the second by that ask as it stands.
    let name = lobby.clone();
    let (first, second, words) = bob
        .on(move |host| {
            host.run(async move {
                let first = talk::peer_came(&name, 0, 1, LATER, 64).await?;
                let second = talk::peer_came(&name, 1, 2, LATER, 64).await?;
                // PEER 0 SAYS THE WORD. One that names another room is no word for this room.
                let word = Refused::Enough.word(&name).unwrap();
                let other = RoomRefused {
                    room: room("elsewhere"),
                    ..word.clone()
                };
                let elsewhere = talk::refused(&name, &other, 0, LATER).await?;
                let taken = talk::refused(&name, &word, 0, LATER).await?;
                Ok((first, second, (elsewhere, taken)))
            })
        })
        .unwrap();
    let notes = first[0].ask.clone();
    assert_eq!((notes.most, notes.range.is_some()), (0, true));
    let to = |ask: &RoomAsk, peers: u64| talk::ToAsk {
        ask: ask.clone(),
        peers,
    };
    assert_eq!(first, [to(&notes, 0b01), to(&everything, 0b01)]);
    assert_eq!(second, [to(&notes, 0b10), to(&everything, 0b10)]);
    assert_eq!(words, (false, true));
    // ITS COMING INSIDE THE WINDOW: nothing is asked of it. A millisecond before the window's end, by this
    // device's clock from the word on: nothing. AT ITS END, where the device asks what is due: what a peer
    // that comes is asked, to that peer alone.
    let name = lobby.clone();
    let (inside, before, after) = bob
        .on(move |host| {
            host.run(async move {
                let inside = talk::peer_came(&name, 0, 2, LATER + 60_000, 64).await?;
                let end = LATER + ROOM_ANSWER_WINDOW_MS;
                let before = talk::next_ask(&name, 2, end - 1, 64).await?;
                let after = talk::next_ask(&name, 2, end, 64).await?;
                Ok((inside, before, after))
            })
        })
        .unwrap();
    assert_eq!((inside, before), (vec![], vec![]));
    assert_eq!(after, [to(&notes, 0b01), to(&everything, 0b01)]);
}

/// WHILE EVERY PEER ANSWERS NO MORE FOR NOW, A PAGE IS TOLD "NOT NOW" AND
/// THE TIME: not that there is more to ask for, and not that nothing
/// earlier was given. The time is the earliest at which a peer is asked
/// again, by this device's clock. A page that reads at that time is
/// told "more" and nothing is asked by its reading; where the device
/// asks what is due, the peer is asked, and the page reads that
/// something is arriving.
#[test]
fn while_every_peer_answers_no_more_a_page_is_told_not_now_and_the_time() {
    let world = World::new();
    let bob = world.member("bob");
    let lobby = room("lobby");
    assert!(opens(&bob, &lobby, 64, false));
    let read = |now_ms: u64| {
        let name = lobby.clone();
        let read = bob.on(move |host| host.run(async move { talk::page(&name, 1, now_ms, WAIT).await }));
        read.unwrap().earlier
    };
    // One peer comes and is asked for everything: it is arriving.
    let name = lobby.clone();
    let asked = bob.on(move |host| host.run(async move { talk::peer_came(&name, 0, 1, LATER, 64).await }));
    assert_eq!((asked.unwrap().len(), read(LATER)), (2, Earlier::Arriving));
    // THE PEER SAYS THAT IT ANSWERS NO MORE FOR NOW. The request is over, and the peer gave nothing; it
    // did not say that it has nothing.
    let name = lobby.clone();
    let taken = bob.on(move |host| {
        host.run(async move {
            let word = Refused::Enough.word(&name).unwrap();
            talk::refused(&name, &word, 0, LATER).await
        })
    });
    assert_eq!(taken, Ok(true));
    let again_ms = LATER + ROOM_ANSWER_WINDOW_MS;
    assert_eq!(read(LATER), Earlier::NotNow { again_ms });
    assert_eq!(read(again_ms - 1), Earlier::NotNow { again_ms });
    // AT THAT TIME: more. The reading asked nothing: what is due is asked where the device asks, and then
    // the page reads that it is arriving.
    assert_eq!(read(again_ms), Earlier::More);
    let name = lobby.clone();
    let due = bob.on(move |host| host.run(async move { talk::next_ask(&name, 1, again_ms, 64).await }));
    assert_eq!((due.unwrap().len(), read(again_ms)), (2, Earlier::Arriving));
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
    let (name, taking) = (lobby.clone(), old.clone());
    let by = reads("carol", &lobby, old.line.at_ms);
    let alone =
        bob.on(move |host| host.run(async move { talk::take_line(&name, &taking, &by, LATER).await }));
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
            host.run(async move {
                let read = anybody(&ask.room);
                Ok(talk::take_answer(&ask, &answer, 0, LATER, read).await?.lines)
            })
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
    assert!(asks.iter().any(|to| to.ask == everything && to.peers == 1));
    assert_eq!(take(&everything), Ok(vec![Outcome::Kept]));
    assert_eq!(take(&everything), Ok(vec![Outcome::Left(Why::NotAsked)]));
    assert_eq!(texts(&page(&bob, &lobby, 1)), ["line 1"]);
}

/// THE NETWORK'S OWN ROOM has no member rows on chain. Every account is a
/// member of it from the room's making, no wait applies there, and the
/// ban list is the only standing. That is said once, where what the
/// judge is handed is made, and by no caller.
#[test]
fn in_the_networks_own_room_every_account_is_a_member_from_its_making_and_only_a_ban_is_a_standing() {
    fn rows<'a>(room: &'a RoomName, policy: &'a Policy, member: Option<u32>, banned: bool) -> talk::Chain<'a> {
        talk::Chain {
            room,
            policy,
            keys: Some(keys("bob")),
            member: member.is_some(),
            joined_s: member.unwrap_or(0),
            made_s: MADE_S,
            banned,
            start: None,
        }
    }
    // The rooms were made a minute ago, and each asks whoever joins to wait ten minutes.
    const MADE_S: u32 = ((NOW - 60_000) / 1000) as u32;
    let made = u64::from(MADE_S) * 1000;
    let (everyone, lobby) = (room(chat_wire::DEFAULT_ROOM), room("lobby"));
    let mut policy = Policy::new(made, account("dave"));
    let waits = Settings {
        admins_only: false,
        wait_s: 600,
        timer_s: 0,
        effort: 0,
    };
    policy.set(made + 1000, waits, By::Creator).unwrap();
    let standing = |chain: talk::Chain| match talk::reads(&chain, account("bob"), 1, NOW) {
        Reads::Writer(by) => (by.standing.member, by.standing.joined_ms, by.standing.removed, by.wait_ms),
        other => panic!("{other:?}"),
    };
    // THE CHAIN HAS NO MEMBER ROW of bob. In the network's own room he is a member since its making, with no
    // wait; banned, he is that and banned.
    assert_eq!(standing(rows(&everyone, &policy, None, false)), (true, made, false, 0));
    assert_eq!(standing(rows(&everyone, &policy, None, true)), (true, made, true, 0));
    // The same rows of any other room: no member, and the room's wait. And as a member that joined with the
    // room's making: the room's wait.
    assert_eq!(standing(rows(&lobby, &policy, None, false)), (false, 0, false, 600_000));
    assert_eq!(standing(rows(&lobby, &policy, Some(MADE_S), false)), (true, made, false, 600_000));
    // THROUGH THE DOOR. A device that keeps both rooms is handed a line of bob as it is written, with what
    // is made of those rows.
    let world = World::new();
    let alice = world.member("alice");
    for name in [&everyone, &lobby] {
        let name = name.clone();
        let open = move |host: &mut common::Host| {
            host.run(async move { talk::open(&name, 8, false, MADE_S).await })
        };
        assert_eq!(alice.on(open), Ok(true));
    }
    let takes = |name: &RoomName, member: Option<u32>, banned: bool, n: u16| {
        let said = line("bob", name, n, &[]);
        let (name, policy) = (name.clone(), policy.clone());
        let took = alice.on(move |host| {
            host.run(async move {
                let chain = rows(&name, &policy, member, banned);
                let at_ms = said.line.at_ms;
                let Reads::Writer(by) = talk::reads(&chain, account("bob"), 1, at_ms) else {
                    panic!("a writer")
                };
                talk::take_line(&name, &said, &by, at_ms).await
            })
        });
        took.unwrap()
    };
    // In the network's own room it is kept, though he has no member row and the room's wait is not over.
    assert_eq!(takes(&everyone, None, false, 1), (Outcome::Kept, true));
    // In another room: no member; and a member that joined a minute ago waits.
    assert_eq!(takes(&lobby, None, false, 1), (Outcome::Dropped(Dropped::NotMember), false));
    assert_eq!(takes(&lobby, Some(MADE_S), false, 2), (Outcome::Dropped(Dropped::Waiting), false));
    // THE BAN is the one standing there: banned from the network's own room, nothing of his is taken.
    assert_eq!(takes(&everyone, None, true, 2), (Outcome::Dropped(Dropped::Removed), false));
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
        let (lines, name) = (lines.clone(), lobby.clone());
        move |host| {
            for line in &lines[..10] {
                let (line, name) = (line.clone(), name.clone());
                let by = reads("bob", &name, line.line.at_ms);
                psibase_client_plugin::spawn(async move {
                    let took = talk::take_line(&name, &line, &by, now).await?;
                    assert_eq!(took, (Outcome::Kept, true));
                    Ok(())
                });
            }
            let line = lines[10].clone();
            let by = reads("bob", &name, line.line.at_ms);
            host.run(async move { talk::take_line(&name, &line, &by, now).await })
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
    use chat_wire::policy::{EVERY_RIGHT, POLICY_LOG};
    let (owner, alice) = (account("carol"), account("alice"));
    let lobby = room("lobby");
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
    let seat = |account: Account| Seat {
        account,
        rights: EVERY_RIGHT,
    };
    policy.set(made + 60_000, closed, By::Creator).unwrap();
    policy.set_seats(made + 120_000, &[seat(owner), seat(alice)], By::Creator).unwrap();
    policy.set_seats(made + 180_000, &[seat(owner)], By::Creator).unwrap();
    policy.set_every(5000).unwrap();
    let chain = talk::Chain {
        room: &lobby,
        policy: &policy,
        keys: Some(keys("alice")),
        member: true,
        joined_s: 1_700_000_000,
        made_s: (made / 1000) as u32,
        banned: false,
        start: None,
    };
    // WHAT IS MADE SAYS WHAT IT IS FOR: the room of the rows, and the date asked for.
    let Reads::Writer(by) = talk::reads(&chain, alice, 1, made + 7) else {
        panic!("the log reaches that date")
    };
    assert_eq!((&by.room, by.at_ms), (&lobby, made + 7));
    // THE CHAIN HAS NO KEY ROW of the account: no such writer, whatever the date.
    let keyless = talk::Chain { keys: None, ..chain };
    assert!(matches!(talk::reads(&keyless, alice, 1, made + 7), Reads::NoKey));
    assert!(matches!(talk::reads(&keyless, alice, 1, made - 1), Reads::NoKey));
    let at = |at_ms: u64| match talk::reads(&chain, alice, 1, at_ms) {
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
    let now = |chain: &talk::Chain| match talk::reads(chain, alice, 1, made + 120_000) {
        Reads::Writer(by) => Some((by.standing.member, by.standing.removed, by.standing.joined_ms)),
        _ => None,
    };
    assert_eq!(now(&chain), Some((true, false, 1_700_000_000_000)));
    let banned = talk::Chain { banned: true, member: false, ..chain };
    assert_eq!(now(&banned), Some((false, true, 1_700_000_000_000)));
    // THE KEYS ARE THOSE OF THE VERSION A RECORD NAMES. alice set new keys twice since: the chain keeps
    // versions 1 and 2 beside version 3, which is in force. Each says when it was set, and an earlier one
    // when it was replaced (when the next was set); a version the chain does not keep is no key row.
    let made_s = (made / 1000) as u32;
    let earlier = [key_row("alice", 1, 0), key_row("alice", 2, made_s + 300)];
    let third = key_row("alice", 3, made_s + 900);
    let thrice = talk::Chain {
        keys: Some(talk::Keys {
            in_force: &third,
            earlier: &earlier,
        }),
        ..chain
    };
    let under = |version: u32| match talk::reads(&thrice, alice, version, made + 7) {
        Reads::Writer(by) => {
            assert_eq!(by.key, version_of("alice", version).pinned(alice, version));
            Some((by.set_ms, by.replaced_ms))
        }
        Reads::NoKey => None,
        other => panic!("{other:?}"),
    };
    assert_eq!(
        [under(3), under(2), under(1), under(0), under(4)],
        [
            Some((made + 900_000, None)),
            Some((made + 300_000, Some(made + 900_000))),
            Some((0, Some(made + 300_000))),
            None,
            None
        ]
    );
    // THE HELD ROOM, handed that: alice's delete of another's line, dated into her time in the seat, is
    // taken by a device that comes after the seat was taken away; one dated after it is refused. (The
    // device comes and asks for the notes made since: the two are a peer's answer to that ask.)
    let world = World::new();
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
    // A device of `user` comes, and the chain says of alice NOW what `now` makes of this: a member, with
    // the keys the two notes were signed under.
    let comes = |user: &str, now: for<'a> fn(talk::Chain<'a>) -> talk::Chain<'a>| {
        let device = world.member(user);
        assert!(opens(&device, &lobby, 16, false));
        let (policy, name) = (policy.clone(), lobby.clone());
        let notes = vec![kept.clone(), refused.clone()];
        device.on(move |host| {
            host.run(async move {
                let chain = now(talk::Chain {
                    room: &name,
                    policy: &policy,
                    keys: Some(keys("alice")),
                    member: true,
                    joined_s: 0,
                    made_s: 0,
                    banned: false,
                    start: None,
                });
                let asks = talk::peer_came(&name, 0, 1, LATER, 64).await?;
                let since = asks.iter().find(|to| to.ask.most == 0).expect("the notes are asked for");
                let since = &since.ask;
                let answer = RoomAnswer {
                    room: name.clone(),
                    notes,
                    lines: vec![],
                    whole: true,
                    start: false,
                };
                let read = |author, version, at_ms, _block| talk::reads(&chain, author, version, at_ms);
                Ok(talk::take_answer(since, &answer, 0, LATER, read).await?.notes)
            })
        })
    };
    let took = comes("bob", |chain| chain);
    assert_eq!(took, Ok(vec![Outcome::Kept, Outcome::Dropped(Dropped::NoRight)]));
    // A NOTE BY A RIGHT STANDS BY THE SEAT AT ITS DATE WHATEVER BECAME OF ITS AUTHOR SINCE. She left the
    // room: her delete from her time in the seat stands; the other is a note of no member.
    let took = comes("carol", |chain| talk::Chain { member: false, ..chain });
    assert_eq!(took, Ok(vec![Outcome::Kept, Outcome::Dropped(Dropped::NotMember)]));
    // She set new chat keys, after both notes: the chain keeps the version they name, whose keys are not
    // the ones in force now.
    assert_ne!(key_row("alice", 1, 0).sign_key, key_row("alice", 2, 0).sign_key);
    fn replaced(after_made_s: u32) -> talk::Keys<'static> {
        let made_s = ((NOW - 3_600_000) / 1000) as u32;
        talk::Keys {
            in_force: Box::leak(Box::new(key_row("alice", 2, made_s + after_made_s))),
            earlier: Box::leak(Box::new([key_row("alice", 1, 0)])),
        }
    }
    let took = comes("dave", |chain| talk::Chain { keys: Some(replaced(300)), ..chain });
    assert_eq!(took, Ok(vec![Outcome::Kept, Outcome::Dropped(Dropped::NoRight)]));
    // She set them between the two: what is dated after the replacement is not hers, as far as anybody
    // can tell.
    let took = comes("erin", |chain| talk::Chain { keys: Some(replaced(175)), ..chain });
    assert_eq!(took, Ok(vec![Outcome::Kept, Outcome::Dropped(Dropped::KeyReplaced)]));
    // The chain keeps the version they name no longer: neither can be checked, and both are done with.
    let took = comes("frank", |chain| talk::Chain {
        keys: Some(talk::Keys { earlier: &[], ..replaced(300) }),
        ..chain
    });
    assert_eq!(took, Ok(vec![Outcome::Left(Why::NoKey); 2]));
    // UNLESS SHE IS BANNED NOW: every note of hers is void for a device that comes later.
    let took = comes("grace", |chain| talk::Chain { banned: true, member: false, ..chain });
    assert_eq!(took, Ok(vec![Outcome::Dropped(Dropped::Removed); 2]));
    // AFTER 64 MORE CHANGES (three hours apart, from a day later on: a room is changed no faster) the log
    // reaches her time in the seat no longer: her delete could not be checked.
    let mut later = policy.clone();
    for n in 1..=POLICY_LOG as u32 {
        let at = made + POLICY_DAY_MS + u64::from(n) * 3 * 3_600_000;
        later.set(at, Settings { timer_s: n, ..closed }, By::Creator).unwrap();
    }
    let chain = talk::Chain { policy: &later, ..chain };
    assert!(matches!(talk::reads(&chain, alice, 1, in_seat), Reads::BeyondReach));
    assert!(matches!(talk::reads(&chain, alice, 1, NOW), Reads::Writer(_)));
    // THE EFFORT OF THE WORK is read for the record's date as the other settings are, and the block the
    // caller read for the line is handed on as it is.
    let mut asks = policy.clone();
    asks.set(made + 240_000, Settings { effort: 9, ..closed }, By::Creator).unwrap();
    let block = Start {
        block: 7,
        id: [1; 32],
        made_ms: made,
    };
    let chain = talk::Chain { policy: &asks, start: Some(block), ..chain };
    let work = |at_ms: u64| match talk::reads(&chain, alice, 1, at_ms) {
        Reads::Writer(by) => Some(by.work),
        _ => None,
    };
    let asked = |effort: u32| Some(WorkAsked { effort, start: Some(block) });
    assert_eq!([work(made + 239_999), work(made + 240_000), work(NOW)], [asked(0), asked(9), asked(9)]);
}

/// A LINE IS TAKEN UNDER THE KEYS IT NAMES, FROM THEIR SETTING TO THEIR
/// REPLACEMENT. An account set its keys three times, and each version
/// has keys of its own. A device that comes later is given lines under
/// each: it checks every line under the keys of the version the line
/// names (which are not the ones in force), and takes it only where it
/// is dated no earlier than that version was set, less the window of
/// the clocks, and before the next was set. A line that names one
/// version and is signed with another's keys is nobody's.
#[test]
fn a_line_is_taken_under_the_keys_it_names_only_from_their_setting_to_their_replacement() {
    let world = World::new();
    let bob = world.member("bob");
    let lobby = room("lobby");
    assert!(opens(&bob, &lobby, 16, false));
    // Version 1 since long, version 2 set ten minutes in, version 3 twenty minutes in.
    let (second, third) = (NOW + 600_000, NOW + 1_200_000);
    let set_s = |ms: u64| (ms / 1000) as u32;
    let rows = [
        key_row("alice", 1, 0),
        key_row("alice", 2, set_s(second)),
        key_row("alice", 3, set_s(third)),
    ];
    let signs = |n: usize| rows[n].sign_key.clone();
    assert!(signs(0) != signs(1) && signs(1) != signs(2) && signs(0) != signs(2));
    // What a peer gives: of each line the version it names, the version whose keys signed it, and its date.
    let window = ROOM_LIVE_WINDOW_MS;
    let given = [
        (1, 1, second - 1),
        (1, 1, second),
        (2, 2, second - window - 1),
        (2, 2, second - window),
        (2, 2, third - 1),
        (2, 2, third),
        (3, 3, third - window - 1),
        (3, 3, third - window),
        (2, 1, second + 1),
    ];
    let made = |n: usize| {
        let (names, signer, at_ms) = given[n];
        versioned("alice", &lobby, n as u16 + 1, at_ms, names, signer)
    };
    let lines: Vec<RoomLine> = (0..given.len()).map(made).collect();
    let name = lobby.clone();
    let (took, of_two) = bob
        .on(move |host| {
            host.run(async move {
                let policy = policy();
                let chain = talk::Chain {
                    room: &name,
                    policy: &policy,
                    keys: Some(talk::Keys {
                        in_force: &rows[2],
                        earlier: &rows[..2],
                    }),
                    member: true,
                    joined_s: 0,
                    made_s: 0,
                    banned: false,
                    start: None,
                };
                let asks = talk::peer_came(&name, 0, 1, LATER, 64).await?;
                let all = asks.iter().find(|to| to.ask.most != 0).expect("the lines are asked for");
                let answer = RoomAnswer {
                    room: name.clone(),
                    notes: vec![],
                    lines,
                    whole: true,
                    start: false,
                };
                let read = |author, version, at_ms, _block| talk::reads(&chain, author, version, at_ms);
                let took = talk::take_answer(&all.ask, &answer, 0, LATER, read).await?;
                // (What is handed in for version 2: when it was set, and when it was replaced.)
                let Reads::Writer(by) = talk::reads(&chain, account("alice"), 2, second) else {
                    panic!("the chain keeps version 2")
                };
                Ok((took.lines, (by.set_ms, by.replaced_ms)))
            })
        })
        .unwrap();
    assert_eq!(of_two, (second, Some(third)));
    let word = |n: usize| match n {
        1 | 5 => Outcome::Dropped(Dropped::KeyReplaced),
        2 | 6 => Outcome::Dropped(Dropped::BeforeKey),
        _ => Outcome::Kept,
    };
    let expected: Vec<Outcome> = (0..8).map(word).collect();
    assert_eq!(took[..8], expected[..]);
    assert!(matches!(took[8], Outcome::Dropped(Dropped::Unsigned(_))), "{:?}", took[8]);
    // A page reads the four that were taken, in the order of their dates.
    assert_eq!(texts(&page(&bob, &lobby, 1)), ["line 4", "line 1", "line 8", "line 5"]);
}

/// THE ROOM IS THE ONE A LINE CAME IN FOR, never the one it names. The
/// device keeps two rooms. A line that carol signed for the cellar comes
/// over the lobby's link, and the caller reads what the chain says of
/// carol in the lobby (where she may write; in the cellar she may be
/// banned): the line is handed in for the lobby, and is dropped as
/// signed for another room. (Once the store picked the room by the
/// line's own name: the line went into the cellar on a reading made for
/// the lobby.) And a reading made for one room judges nothing in
/// another, whatever name the caller says.
#[test]
fn a_line_signed_for_another_room_is_dropped_in_the_room_it_came_in_for() {
    let world = World::new();
    let bob = world.member("bob");
    let (lobby, cellar) = (room("lobby"), room("cellar"));
    assert!(opens(&bob, &lobby, 16, false));
    assert!(opens(&bob, &cellar, 16, false));
    let signed = line("carol", &cellar, 1, &[]);
    // `came_in_for`: the room the caller says; `read_in`: the room it read the chain for.
    let came = |came_in_for: &RoomName, read_in: &RoomName| {
        let (name, line) = (came_in_for.clone(), signed.clone());
        let now = signed.line.at_ms;
        let by = reads("carol", read_in, now);
        bob.on(move |host| host.run(async move { talk::take_line(&name, &line, &by, now).await }))
            .unwrap()
    };
    assert_eq!(came(&lobby, &lobby), (Outcome::Dropped(Dropped::OtherRoom), false));
    assert_eq!(came(&cellar, &lobby), (Outcome::Left(Why::ReadForAnother), false));
    let lines = |name: &RoomName| texts(&page(&bob, name, 0));
    assert_eq!((lines(&lobby).len(), lines(&cellar).len()), (0, 0));
    // Come in for the cellar, with what the chain says of carol there: it is a line of the cellar.
    assert_eq!(came(&cellar, &cellar), (Outcome::Kept, true));
    assert_eq!((lines(&lobby).len(), lines(&cellar)), (0, vec!["line 1".to_string()]));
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
    // The room has asked for work of an effort of 5 since long.
    let mut asking = policy();
    let effort = Settings {
        effort: 5,
        ..Settings::default()
    };
    asking.set(1, effort, By::Creator).unwrap();
    // What the chain says of alice there, with the block the caller read for the line.
    fn asked<'a>(policy: &'a Policy, name: &'a RoomName, start: Option<Start>) -> talk::Chain<'a> {
        talk::Chain {
            start,
            ..chain(policy, name, "alice")
        }
    }
    let write = |start: Option<Start>| {
        let (name, policy) = (lobby.clone(), asking.clone());
        alice.on(move |host| {
            let author = account("alice");
            let said = Said {
                text: "worked".into(),
                ..Said::default()
            };
            host.run(async move {
                let chain = asked(&policy, &name, start);
                talk::write_line(&name, author, 1, &chain, NOW, said).await
            })
        })
    };
    // No block was read: nothing is written.
    assert!(write(None).is_err());
    assert_eq!(page(&alice, &lobby, 0).lines.len(), 0);
    let (own, what, pass_on) = write(Some(block)).unwrap();
    assert_eq!((what, pass_on), (Outcome::Kept, true));
    assert_eq!(own.line.work.block, 40);
    // Another device: handed no block it takes nothing; handed the block the line names, it takes the line.
    let take = |line: &RoomLine, start: Option<Start>| {
        let (name, line, policy) = (lobby.clone(), line.clone(), asking.clone());
        let read = talk::reads(&asked(&policy, &name, start), account("alice"), 1, line.line.at_ms);
        let Reads::Writer(by) = read else {
            panic!("{read:?}")
        };
        bob.on(move |host| host.run(async move { talk::take_line(&name, &line, &by, NOW).await }))
            .unwrap()
    };
    assert_eq!(take(&own, None), (Outcome::Dropped(Dropped::NoWork), false));
    assert_eq!(take(&own, Some(block)), (Outcome::Kept, true));
    // A line that was written with no work is not taken where work is asked.
    let plain = line("alice", &lobby, 0, &[]);
    let named = Start { block: 0, ..block };
    assert_eq!(take(&plain, Some(named)), (Outcome::Dropped(Dropped::NoWork), false));
    assert_eq!(texts(&page(&bob, &lobby, 0)), ["worked"]);
}

// ------------------------------------------ a write that does not come back

/// What a device is handed with a line that comes as it is written.
#[derive(Clone)]
struct Coming {
    name: RoomName,
    line: RoomLine,
    by: Writer,
    now: u64,
}

fn coming(line: &RoomLine) -> Coming {
    let (name, now) = (line.line.room.clone(), line.line.at_ms);
    Coming {
        by: reads("bob", &name, now),
        line: line.clone(),
        name,
        now,
    }
}

impl Coming {
    /// The call that takes it, to be run on the device.
    async fn take(self) -> psibase_client_plugin::Result<(Outcome, bool)> {
        talk::take_line(&self.name, &self.line, &self.by, self.now).await
    }
}

/// Alice's device keeps the lobby and has taken the first two of four
/// lines of bob: they are in memory and in its rows.
fn two_kept(world: &World) -> (Peer, RoomName, Vec<RoomLine>) {
    let alice = world.member("alice");
    let lobby = room("lobby");
    assert!(opens(&alice, &lobby, 16, false));
    let lines: Vec<RoomLine> = (1..=4u16).map(|n| line("bob", &lobby, n, &[])).collect();
    for line in &lines[..2] {
        assert_eq!(takes(&alice, line), (Outcome::Kept, true));
    }
    (alice, lobby, lines)
}

/// A WRITE THAT FAILS. The host takes nothing of a call's write and says
/// so, as a failure or as its plain answer that nothing was written:
/// either way the call fails, and the room in memory, which was ahead
/// of its rows, is forgotten. The page reads what the rows say, and
/// reads the same after the plugin starts again; and the line, when it
/// comes again, is new to the device.
#[test]
fn after_a_write_that_fails_the_page_is_what_the_rows_say() {
    for writing in [Writing::Fails, Writing::NotWritten] {
        let world = World::new();
        let (alice, lobby, lines) = two_kept(&world);
        let third = coming(&lines[2]);
        let failed = alice.on({
            let third = third.clone();
            move |host| {
                host.writing = writing;
                let took = host.run(third.take());
                host.writing = Writing::Done;
                took
            }
        });
        assert!(failed.is_err(), "{writing:?}: {failed:?}");
        assert_eq!(texts(&page(&alice, &lobby, 0)), ["line 1", "line 2"], "{writing:?}");
        let alice = world.restart(alice);
        assert_eq!(texts(&page(&alice, &lobby, 0)), ["line 1", "line 2"], "{writing:?}");
        let again = alice.on(move |host| host.run(third.take()));
        assert_eq!(again, Ok((Outcome::Kept, true)), "{writing:?}");
        assert_eq!(texts(&page(&alice, &lobby, 0)), ["line 1", "line 2", "line 3"]);
    }
}

/// A CALL DROPPED IN ITS WRITE. The call changed the room in memory and
/// waits for its write; the request it served is withdrawn, and the
/// runtime drops the call where it waits. The host, which is going
/// away, applies nothing of the write. The room is forgotten from
/// memory with the call, so the page reads what the rows say, and reads
/// the same after the plugin starts again. (Once the room stayed in
/// memory with a change that no row had: the page showed a line that
/// was gone at the next start, and a delete so lost was "seen" when it
/// came again, and never written.)
#[test]
fn after_a_call_dropped_in_its_write_the_page_is_what_the_rows_say() {
    let world = World::new();
    let (alice, lobby, lines) = two_kept(&world);
    let third = coming(&lines[2]);
    let waited = alice.on({
        let third = third.clone();
        move |host| {
            host.writing = Writing::Lost;
            let mut call = Box::pin(third.take());
            let mut context = Context::from_waker(Waker::noop());
            let waits = call.as_mut().poll(&mut context).is_pending();
            drop(call);
            // (The host comes to the write, and loses it.)
            host.run(async { Ok(()) }).unwrap();
            host.writing = Writing::Done;
            waits
        }
    });
    assert!(waited);
    assert_eq!(texts(&page(&alice, &lobby, 0)), ["line 1", "line 2"]);
    let alice = world.restart(alice);
    assert_eq!(texts(&page(&alice, &lobby, 0)), ["line 1", "line 2"]);
    let again = alice.on(move |host| host.run(third.take()));
    assert_eq!(again, Ok((Outcome::Kept, true)));
    assert_eq!(texts(&page(&alice, &lobby, 0)), ["line 1", "line 2", "line 3"]);
}

/// A CALL DROPPED WHEN ITS WRITE WAS APPLIED. As before the call waits
/// for its write and is dropped there; but the host applies the write,
/// and nobody is left to be told. The rows have the line. The room is
/// forgotten from memory with the call all the same and read again from
/// its rows: the page reads the line, reads the same after the plugin
/// starts again, and the line, when it comes again, was seen.
#[test]
fn after_a_call_dropped_when_its_write_was_applied_the_page_is_what_the_rows_say() {
    let world = World::new();
    let (alice, lobby, lines) = two_kept(&world);
    let third = coming(&lines[2]);
    let waited = alice.on({
        let third = third.clone();
        move |host| {
            let mut call = Box::pin(third.take());
            let mut context = Context::from_waker(Waker::noop());
            let waits = call.as_mut().poll(&mut context).is_pending();
            drop(call);
            // (The host comes to the write, and applies it.)
            host.run(async { Ok(()) }).unwrap();
            waits
        }
    });
    assert!(waited);
    let three = ["line 1", "line 2", "line 3"];
    assert_eq!(texts(&page(&alice, &lobby, 0)), three);
    let alice = world.restart(alice);
    assert_eq!(texts(&page(&alice, &lobby, 0)), three);
    let again = alice.on(move |host| host.run(third.take()));
    assert_eq!(again, Ok((Outcome::Dropped(Dropped::Seen), false)));
    assert_eq!(texts(&page(&alice, &lobby, 0)), three);
}

/// A CALL DROPPED WHILE IT WAITS FOR ITS TURN HOLDS UP NO OTHER CALL. One
/// call has the turn and waits for its write, which the host holds. A
/// second waits for its turn and a third behind it; the second is
/// dropped there. When the first ends, the third takes its turn. (Once
/// the end of a turn woke the first call in the queue alone: the one
/// that was gone. The third then waited until some other call came.)
#[test]
fn a_call_dropped_while_it_waits_for_its_turn_holds_up_no_other_call() {
    let world = World::new();
    let (alice, lobby, lines) = two_kept(&world);
    let (third, fourth) = (coming(&lines[2]), coming(&lines[3]));
    let gone = coming(&line("bob", &lobby, 9, &[]));
    let ended = alice.on(move |host| {
        host.writing = Writing::Held;
        let first = host.begin_run(third.take());
        let mut second = Box::pin(gone.take());
        let mut context = Context::from_waker(Waker::noop());
        let waits = second.as_mut().poll(&mut context).is_pending();
        let last = host.begin_run(fourth.take());
        let none_ended = first.borrow().is_none() && last.borrow().is_none();
        drop(second);
        host.writing = Writing::Done;
        host.release_writes();
        let ended = (first.borrow_mut().take(), last.borrow_mut().take());
        (waits, none_ended, ended)
    });
    let kept = Some(Ok((Outcome::Kept, true)));
    assert_eq!(ended, (true, true, (kept.clone(), kept)));
    assert_eq!(
        texts(&page(&alice, &lobby, 0)),
        ["line 1", "line 2", "line 3", "line 4"]
    );
}

// ------------------------------------------------ whose room, whose call

/// A CALL THAT WAITED WHILE ANOTHER ACCOUNT SIGNED IN is no call of the
/// account that began it. One call of alice's has the turn and waits for
/// its write; a second waits for its turn. Bob signs in to the instance,
/// and what alice opened is dropped. When the turn comes to the second
/// call it asks whose it is, and finds no seed open: it fails, and reads
/// and writes nothing of alice's. Bob opens his seed and the room, which
/// is new to him and holds no line. (Once a call took its identity
/// before it waited: it read alice's rows after bob had signed in, took
/// its line in her name, and put her room back in memory, where bob's
/// calls found it.)
#[test]
fn a_call_that_waited_for_its_turn_while_another_account_signed_in_reads_nothing_of_the_first() {
    let world = World::new();
    let (alice, lobby, lines) = two_kept(&world);
    world.account("bob");
    let (third, fourth) = (coming(&lines[2]), coming(&lines[3]));
    let name = lobby.clone();
    let (ended, opened, his, hers) = alice.on(move |host| {
        let read = |host: &mut common::Host, name: &RoomName| {
            let name = name.clone();
            let page = host.run(async move { talk::page(&name, 0, LATER, WAIT).await });
            page.map(|read| texts(&read))
        };
        host.writing = Writing::Held;
        let first = host.begin_run(third.take());
        let second = host.begin_run(fourth.take());
        assert!(first.borrow().is_none() && second.borrow().is_none());
        // BOB SIGNS IN. The host then applies the write it held, and the first call ends.
        host.sign_in("bob");
        host.writing = Writing::Done;
        host.release_writes();
        let ended = (first.borrow_mut().take(), second.borrow_mut().take());
        // He opens his seed, and keeps the room from now on.
        host.raw("unlock", psio::to_pssz(&(seed("bob"),))).unwrap();
        let opened = host.run({
            let name = name.clone();
            async move { talk::open(&name, 16, false, 0).await }
        });
        let his = read(host, &name);
        // ALICE AGAIN, with her seed: her rows are what her calls wrote.
        host.sign_in("alice");
        host.raw("unlock", psio::to_pssz(&(seed("alice"),))).unwrap();
        let hers = read(host, &name);
        (ended, opened, his, hers)
    });
    // The first call's line is hers: its write was on its way. The second took nothing.
    assert_eq!(ended.0, Some(Ok((Outcome::Kept, true))));
    assert!(matches!(&ended.1, Some(Err(why)) if why.contains("locked")), "{:?}", ended.1);
    assert_eq!((opened, his), (Ok(true), Ok(vec![])));
    assert_eq!(hers.unwrap(), ["line 1", "line 2", "line 3"]);
}

/// A ROOM IN MEMORY IS ONE ACCOUNT'S. A call of alice's has its turn and
/// reads the room from her rows; while the host answers the first of
/// them, bob signs in. The call goes on to its end with the seed it began
/// with, and the room it read stands in memory as hers. Bob finds nothing
/// there: the room he opens is new, and holds no line. (Once a room stood
/// in memory by its name alone: he was told that the room is kept
/// already, no head was written for him, and he read her page.)
#[test]
fn a_room_read_for_one_account_is_no_room_of_the_account_that_signs_in() {
    let world = World::new();
    let (alice, lobby, _) = two_kept(&world);
    world.account("bob");
    // The plugin starts again: nothing of the room is in memory.
    let alice = world.restart(alice);
    let name = lobby.clone();
    let (hers, opened, his) = alice.on(move |host| {
        let read = |host: &mut common::Host, name: &RoomName| {
            let name = name.clone();
            let page = host.run(async move { talk::page(&name, 0, LATER, WAIT).await });
            page.map(|read| texts(&read))
        };
        host.sign_in_at_read = Some("bob".to_string());
        let hers = read(host, &name);
        assert!(host.sign_in_at_read.is_none());
        host.raw("unlock", psio::to_pssz(&(seed("bob"),))).unwrap();
        let opened = host.run({
            let name = name.clone();
            async move { talk::open(&name, 16, false, 0).await }
        });
        (hers, opened, read(host, &name))
    });
    assert_eq!(hers.unwrap(), ["line 1", "line 2"]);
    assert_eq!((opened, his), (Ok(true), Ok(vec![])));
}

// ------------------------------------------- a room made again by its name

/// A ROOM OF THE SAME NAME MADE AT ANOTHER TIME IS NOT THE ROOM A DEVICE
/// KEEPS. The room is closed on chain and one is made later by its name.
/// Opened with the time the chain says the room was made: a room that
/// is kept and was made then is kept as it is; one made at another time
/// is replaced, its rows dropped with the write of the new head. And a
/// line that is read for the room of one making is not taken into the
/// room of another.
#[test]
fn a_device_that_kept_a_room_drops_it_when_a_room_of_that_name_is_made_anew() {
    const FIRST: u32 = 1_600_000_000;
    const SECOND: u32 = ((NOW - 60_000) / 1000) as u32;
    let world = World::new();
    let alice = world.member("alice");
    let lobby = room("lobby");
    let opens = |made_s: u32| {
        let name = lobby.clone();
        alice.on(move |host| host.run(async move { talk::open(&name, 8, false, made_s).await }))
    };
    // A line of bob as it is written, with what is read for the room as it was made at `made_s`.
    let takes = |n: u16, made_s: u32| {
        let said = line("bob", &lobby, n, &[]);
        let name = lobby.clone();
        let took = alice.on(move |host| {
            host.run(async move {
                let policy = Policy::new(u64::from(made_s) * 1000, account("dave"));
                let rows = talk::Chain {
                    made_s,
                    ..chain(&policy, &name, "bob")
                };
                let at_ms = said.line.at_ms;
                let Reads::Writer(by) = talk::reads(&rows, account("bob"), 1, at_ms) else {
                    panic!("a writer")
                };
                talk::take_line(&name, &said, &by, at_ms).await
            })
        });
        took.unwrap()
    };
    assert_eq!(opens(FIRST), Ok(true));
    for n in 1..=3 {
        assert_eq!(takes(n, FIRST), (Outcome::Kept, true));
    }
    assert_eq!(kept(&alice, b"lobby").0, 4);
    // Opened again as the room it is: nothing changes.
    assert_eq!(opens(FIRST), Ok(false));
    assert_eq!(texts(&page(&alice, &lobby, 0)), ["line 1", "line 2", "line 3"]);
    // THE CHAIN SAYS THE ROOM WAS MADE AT ANOTHER TIME. A line read for that room is not taken into the one
    // this device keeps.
    assert_eq!(takes(4, SECOND), (Outcome::Left(Why::ReadForAnother), false));
    // Opened as that room: it is new here, and the rows of the first are gone with that one write.
    assert_eq!(opens(SECOND), Ok(true));
    assert_eq!(kept(&alice, b"lobby").0, 1);
    assert!(page(&alice, &lobby, 0).lines.is_empty());
    assert_eq!(takes(4, FIRST), (Outcome::Left(Why::ReadForAnother), false));
    assert_eq!(takes(4, SECOND), (Outcome::Kept, true));
    // The same when the plugin starts again.
    let alice = world.restart(alice);
    assert_eq!(texts(&page(&alice, &lobby, 0)), ["line 4"]);
    assert_eq!(kept(&alice, b"lobby").0, 2);
}

// ------------------------------------------------------- a room is closed

/// THE DEVICE STOPS KEEPING A ROOM: its rows are removed, every one, and
/// nothing of it stays in memory. Another room's rows stay. Opened again
/// the room is new here, and holds nothing.
#[test]
fn a_room_that_is_closed_leaves_no_row_and_another_rooms_rows_stay() {
    let world = World::new();
    let alice = world.member("alice");
    let (lobby, other) = (room("lobby"), room("other"));
    assert!(opens(&alice, &lobby, 8, true));
    assert!(opens(&alice, &other, 8, false));
    for n in 1..=3u16 {
        assert_eq!(takes(&alice, &line("bob", &lobby, n, &[])), (Outcome::Kept, true));
        assert_eq!(takes(&alice, &line("carol", &other, n, &[])), (Outcome::Kept, true));
    }
    // A head and three lines a room.
    assert_eq!(kept(&alice, b"lobby").0, 8);
    let before = page(&alice, &other, 0);
    let closes = |device: &Peer, name: &RoomName| {
        let name = name.clone();
        device.on(move |host| host.run(async move { talk::close(&name).await }))
    };
    let reads = |device: &Peer, name: &RoomName| {
        let name = name.clone();
        device.on(move |host| host.run(async move { talk::page(&name, 0, LATER, WAIT).await }))
    };
    assert_eq!(closes(&alice, &lobby), Ok(true));
    // Its four rows are gone, and nothing of it is read. Closed again: it was not kept.
    assert_eq!(kept(&alice, b"lobby").0, 4);
    assert!(reads(&alice, &lobby).is_err());
    assert_eq!(closes(&alice, &lobby), Ok(false));
    assert_eq!(page(&alice, &other, 0), before);
    // The same after the plugin starts again. Opened again, the room is new and holds nothing.
    let alice = world.restart(alice);
    assert!(reads(&alice, &lobby).is_err());
    assert_eq!(page(&alice, &other, 0), before);
    assert!(opens(&alice, &lobby, 8, false));
    assert!(page(&alice, &lobby, 0).lines.is_empty());
    assert_eq!(kept(&alice, b"lobby").0, 5);
}

/// A ROOM WHOSE HEAD DOES NOT OPEN IS CLOSED LIKE ANY OTHER. The row
/// that holds a room's head was changed on the device: it opens no more,
/// and nothing of the room is read. Closed, every row the room could
/// have is removed, whatever the head would have said; another room's
/// rows stay; and opened again the room is new here and holds nothing.
/// (Once a close read the head first and failed where the head did: a
/// room with one bad row could be neither read, nor closed, nor opened
/// again.)
#[test]
fn a_room_whose_head_does_not_open_is_closed_and_can_be_opened_anew() {
    let world = World::new();
    let alice = world.member("alice");
    let (lobby, other) = (room("lobby"), room("other"));
    let row_keys = |device: &Peer| -> std::collections::BTreeSet<Vec<u8>> {
        device.on(|host| host.store.tables.get("Talk").map(|rows| rows.keys().cloned().collect()).unwrap_or_default())
    };
    assert!(opens(&alice, &other, 8, false));
    let before = row_keys(&alice);
    assert!(opens(&alice, &lobby, 8, true));
    // (The one row that the opening wrote is the lobby's head.)
    let heads: Vec<Vec<u8>> = row_keys(&alice).difference(&before).cloned().collect();
    assert_eq!(heads.len(), 1);
    for n in 1..=3u16 {
        assert_eq!(takes(&alice, &line("bob", &lobby, n, &[])), (Outcome::Kept, true));
        assert_eq!(takes(&alice, &line("carol", &other, n, &[])), (Outcome::Kept, true));
    }
    assert_eq!(kept(&alice, b"lobby").0, 8);
    let others = page(&alice, &other, 0);
    // ONE BIT OF THE HEAD'S ROW IS CHANGED ON THE DEVICE, and the plugin starts again.
    let head = heads[0].clone();
    alice.on(move |host| {
        let row = host.store.tables.get_mut("Talk").unwrap().get_mut(&head).unwrap();
        let last = row.len() - 1;
        row[last] ^= 1;
    });
    let alice = world.restart(alice);
    let closes = |device: &Peer, name: &RoomName| {
        let name = name.clone();
        device.on(move |host| host.run(async move { talk::close(&name).await }))
    };
    let reads = |device: &Peer, name: &RoomName| {
        let name = name.clone();
        device.on(move |host| host.run(async move { talk::page(&name, 0, LATER, WAIT).await }))
    };
    assert!(reads(&alice, &lobby).is_err());
    // A refused sweep must leave the damaged head in place for a retry.
    alice.on(|host| host.writing = Writing::NotWritten);
    assert!(closes(&alice, &lobby).is_err());
    alice.on(|host| host.writing = Writing::Done);
    assert!(row_keys(&alice).contains(&heads[0]));
    // IT IS CLOSED: its four rows are gone, and the other room's four stay and read as before.
    assert_eq!(closes(&alice, &lobby), Ok(true));
    assert_eq!(kept(&alice, b"lobby").0, 4);
    assert_eq!(closes(&alice, &lobby), Ok(false));
    assert_eq!(page(&alice, &other, 0), others);
    // Opened again, the room is new and holds nothing.
    assert!(opens(&alice, &lobby, 8, false));
    assert!(page(&alice, &lobby, 0).lines.is_empty());
    assert_eq!(kept(&alice, b"lobby").0, 5);
}

// ------------------------------------- what is held of one author is wiped

/// WHAT A DEVICE HOLDS OF ONE AUTHOR LEAVES WHEN THE CALLER SAYS SO
/// (`talk::wipe`: the account was banned, left or was removed). Its
/// lines are read no more and their rows are gone with that one call;
/// another author's lines stay; the same is read when the plugin starts
/// again. Said again, or of an account of which nothing is held, it
/// changes nothing; and of a room the device does not keep it fails.
#[test]
fn what_a_device_holds_of_one_author_is_wiped_with_its_rows_and_anothers_lines_stay() {
    let world = World::new();
    let alice = world.member("alice");
    let lobby = room("lobby");
    assert!(opens(&alice, &lobby, 8, false));
    for n in 1..=3u16 {
        assert_eq!(takes(&alice, &line("bob", &lobby, n, &[])), (Outcome::Kept, true));
        assert_eq!(takes(&alice, &line("carol", &lobby, 10 + n, &[])), (Outcome::Kept, true));
    }
    // A head and six lines.
    assert_eq!(kept(&alice, b"lobby").0, 7);
    let wipes = |device: &Peer, name: &RoomName, user: &str| {
        let (name, author) = (name.clone(), account(user));
        device.on(move |host| host.run(async move { talk::wipe(&name, author).await }))
    };
    let carols = ["line 11", "line 12", "line 13"];
    assert_eq!(wipes(&alice, &lobby, "bob"), Ok(()));
    assert_eq!(texts(&page(&alice, &lobby, 0)), carols);
    assert_eq!(kept(&alice, b"lobby").0, 4);
    assert_eq!(wipes(&alice, &lobby, "bob"), Ok(()));
    assert_eq!(wipes(&alice, &lobby, "dave"), Ok(()));
    assert_eq!(kept(&alice, b"lobby").0, 4);
    assert!(wipes(&alice, &room("other"), "carol").is_err());
    let alice = world.restart(alice);
    assert_eq!(texts(&page(&alice, &lobby, 0)), carols);
    assert_eq!(kept(&alice, b"lobby").0, 4);
}

// ----------------------------------------------- how much of a room is kept

/// A DEVICE KEEPS AS MANY SLOTS OF A ROOM AS IT WAS OPENED FOR, AND NEVER
/// FEWER THAN TWO, whatever the caller says. Of five lines a room opened
/// for three keeps the newest three, and one opened for none or for one
/// keeps two. What a room was opened for is in its head: it reads the
/// same when the plugin starts again, and opening it again for more
/// changes nothing. (That no room keeps more than the most a room may
/// is held where the number is, in the core: here a room would have to
/// be given more than 2,000 lines to show it.)
#[test]
fn a_room_is_kept_as_large_as_it_was_opened_for_and_never_smaller_than_two_slots() {
    let world = World::new();
    let mut alice = world.member("alice");
    for (name, keep, newest) in [("none", 0, 2), ("one", 1, 2), ("three", 3, 3)] {
        let name = room(name);
        assert!(opens(&alice, &name, keep, false));
        for n in 1..=5u16 {
            assert_eq!(takes(&alice, &line("bob", &name, n, &[])), (Outcome::Kept, true), "{keep} {n}");
        }
        let shown: Vec<String> = (6 - newest..=5).map(|n| format!("line {n}")).collect();
        assert_eq!(texts(&page(&alice, &name, 0)), shown, "{keep}");
        alice = world.restart(alice);
        assert_eq!(texts(&page(&alice, &name, 0)), shown, "{keep}");
        // Opened again for more: it is kept already, and as it was.
        assert!(!opens(&alice, &name, 8, false));
        assert_eq!(takes(&alice, &line("bob", &name, 6, &[])), (Outcome::Kept, true), "{keep}");
        let shown: Vec<String> = (7 - newest..=6).map(|n| format!("line {n}")).collect();
        assert_eq!(texts(&page(&alice, &name, 0)), shown, "{keep}");
    }
}

// ------------------------------------------- the date of an own record

/// What the chain says of a room of these tests, and of whoever writes
/// in it: when the room was made, and when each of them joined.
#[derive(Clone)]
struct Rows {
    room: RoomName,
    policy: Policy,
    made_s: u32,
    joined_s: u32,
}

impl Rows {
    fn of(&self, user: &str) -> talk::Chain<'_> {
        talk::Chain {
            made_s: self.made_s,
            joined_s: self.joined_s,
            ..chain(&self.policy, &self.room, user)
        }
    }
}

/// Each of these devices keeps the room as the chain says it was made.
fn open_as_made(devices: [&Peer; 2], rows: &Rows) {
    for device in devices {
        let (name, made_s) = (rows.room.clone(), rows.made_s);
        let open = move |host: &mut common::Host| {
            host.run(async move { talk::open(&name, 16, false, made_s).await })
        };
        assert_eq!(device.on(open), Ok(true));
    }
}

/// `user` writes a line on its device, whose clock says `now`.
fn writes(
    device: &Peer,
    user: &'static str,
    rows: &Rows,
    now: u64,
) -> Result<(RoomLine, Outcome, bool), String> {
    let rows = rows.clone();
    device.on(move |host| {
        host.run(async move {
            let said = Said {
                text: "mine".into(),
                ..Said::default()
            };
            talk::write_line(&rows.room, account(user), 1, &rows.of(user), now, said).await
        })
    })
}

/// A device whose clock says `now` is handed a line of `user` as it is
/// written, with what the chain says for the line's own date.
fn judges(device: &Peer, rows: &Rows, line: &RoomLine, user: &'static str, now: u64) -> (Outcome, bool) {
    let (rows, line) = (rows.clone(), line.clone());
    let took = device.on(move |host| {
        host.run(async move {
            let read = talk::reads(&rows.of(user), account(user), 1, line.line.at_ms);
            let Reads::Writer(by) = read else {
                panic!("{read:?}")
            };
            talk::take_line(&rows.room, &line, &by, now).await
        })
    });
    took.unwrap()
}

/// A line of `user` dated `at_ms`, whatever any clock says: its text is
/// "by hand" and the number.
fn by_hand(user: &str, room: &RoomName, n: u8, at_ms: u64) -> RoomLine {
    let text = format!("by hand {n}");
    make_room_line(&identity(user), room, [n; 16], account(user), 1, at_ms, 0, &text, None, &[]).unwrap()
}

/// AN OWN LINE IS DATED NO EARLIER THAN THE CHAIN LETS IT STAND. A
/// device's clock may be behind the chain's, and the judge reads a line
/// by what stood at the line's own date: dated by a clock that is five
/// seconds slow, the first line of one who has just joined is the line of
/// one who had not joined, on every device and for good. So a line of
/// the user's own is dated no earlier than the writer's joining and the
/// room's wait, than the room's making, and than the newest change of
/// the room's policy. Where that lies further ahead than the judge's
/// window, nothing is written.
#[test]
fn an_own_line_is_dated_no_earlier_than_the_chain_lets_it_stand() {
    const MADE_S: u32 = ((NOW - 3_600_000) / 1000) as u32;
    const NOW_S: u32 = (NOW / 1000) as u32;
    let made = u64::from(MADE_S) * 1000;
    let world = World::new();
    let (alice, bob) = (world.member("alice"), world.member("bob"));
    let dropped = |why: Dropped| (Outcome::Dropped(why), false);

    // THE JOINING. She joined in the block of NOW, and her clock is five seconds behind the chain's.
    let joined = Rows {
        room: room("joined"),
        policy: Policy::new(made, account("dave")),
        made_s: MADE_S,
        joined_s: NOW_S,
    };
    open_as_made([&alice, &bob], &joined);
    let (own, what, pass_on) = writes(&alice, "alice", &joined, NOW - 5000).unwrap();
    assert_eq!((own.line.at_ms, own.line.tick, what, pass_on), (NOW, 0, Outcome::Kept, true));
    // Dated by her clock, the line is one of somebody who had not joined; as it was written, it is taken.
    let slow = by_hand("alice", &joined.room, 1, NOW - 5000);
    assert_eq!(judges(&bob, &joined, &slow, "alice", NOW + 100), dropped(Dropped::Waiting));
    assert_eq!(judges(&bob, &joined, &own, "alice", NOW + 100), (Outcome::Kept, true));
    // Her next line, a second later by her clock, stands after the first.
    let (next, what, _) = writes(&alice, "alice", &joined, NOW - 4000).unwrap();
    assert_eq!((next.line.at_ms, next.line.tick, what), (NOW, 1, Outcome::Kept));
    assert_eq!(next.line.parents, [id(&own)]);
    // And when her clock has passed her joining, a line is dated by her clock.
    let (later, ..) = writes(&alice, "alice", &joined, NOW + 7000).unwrap();
    assert_eq!((later.line.at_ms, later.line.tick), (NOW + 7000, 0));

    // THE WAIT. The room asks whoever joins to wait ten minutes, and she joined nine and a half minutes ago:
    // the wait ends in thirty seconds, which is within the judge's window.
    let mut asks = Policy::new(made, account("dave"));
    let ten_minutes = Settings {
        wait_s: 600,
        ..Settings::default()
    };
    asks.set(made + 1000, ten_minutes, By::Creator).unwrap();
    let waits = Rows {
        room: room("waits"),
        policy: asks,
        made_s: MADE_S,
        joined_s: NOW_S - 570,
    };
    open_as_made([&alice, &bob], &waits);
    let (own, what, _) = writes(&alice, "alice", &waits, NOW).unwrap();
    assert_eq!((own.line.at_ms, what), (NOW + 30_000, Outcome::Kept));
    let early = by_hand("alice", &waits.room, 2, NOW);
    assert_eq!(judges(&bob, &waits, &early, "alice", NOW), dropped(Dropped::Waiting));
    assert_eq!(judges(&bob, &waits, &own, "alice", NOW), (Outcome::Kept, true));
    // FURTHER AHEAD THAN THE JUDGE'S WINDOW, NOTHING IS WRITTEN. She joined five minutes ago: the wait ends
    // in five minutes. To the millisecond: two minutes before its end she writes, dated at its end.
    let far = Rows {
        room: room("far"),
        joined_s: NOW_S - 300,
        ..waits.clone()
    };
    open_as_made([&alice, &bob], &far);
    let ends = NOW + 300_000;
    let rows_before = kept(&alice, b"far").0;
    for clock in [NOW, ends - ROOM_LIVE_WINDOW_MS - 1] {
        assert!(writes(&alice, "alice", &far, clock).is_err());
    }
    assert!(page(&alice, &far.room, 0).lines.is_empty());
    assert_eq!(kept(&alice, b"far").0, rows_before);
    let (own, what, _) = writes(&alice, "alice", &far, ends - ROOM_LIVE_WINDOW_MS).unwrap();
    assert_eq!((own.line.at_ms, what), (ends, Outcome::Kept));

    // THE ROOM'S MAKING. The network's own room, where nobody joins, was made in the block of NOW, and her
    // clock is three seconds behind. Dated by her clock the line would be older than the room: nothing the
    // chain says reaches that date.
    let own_room = Rows {
        room: room(chat_wire::DEFAULT_ROOM),
        policy: Policy::new(NOW, account("dave")),
        made_s: NOW_S,
        joined_s: 0,
    };
    open_as_made([&alice, &bob], &own_room);
    let (own, what, _) = writes(&alice, "alice", &own_room, NOW - 3000).unwrap();
    assert_eq!((own.line.at_ms, what), (NOW, Outcome::Kept));
    assert_eq!(judges(&bob, &own_room, &own, "alice", NOW), (Outcome::Kept, true));
    let before = talk::reads(&own_room.of("alice"), account("alice"), 1, NOW - 3000);
    assert!(matches!(before, Reads::BeyondReach), "{before:?}");

    // THE MAKING, IN A ROOM WITH MEMBERS. An account joins a room at its making or after, so on a chain
    // that says so the joining holds the date wherever the making would. The date is held all the same
    // against rows that say a joining before the making: no earlier than the making, whatever the member's
    // row says; and the making further ahead than the judge's window is refused in the word for it.
    let fresh = Rows {
        room: room("fresh"),
        policy: Policy::new(NOW, account("dave")),
        made_s: NOW_S,
        joined_s: NOW_S - 60,
    };
    open_as_made([&alice, &bob], &fresh);
    let refused = writes(&alice, "alice", &fresh, NOW - ROOM_LIVE_WINDOW_MS - 1).unwrap_err();
    assert!(refused.contains(NOT_YET_CHANGED), "{refused}");
    let (own, what, _) = writes(&alice, "alice", &fresh, NOW - 3000).unwrap();
    assert_eq!((own.line.at_ms, what), (NOW, Outcome::Kept));
    assert_eq!(judges(&bob, &fresh, &own, "alice", NOW), (Outcome::Kept, true));
    let before = talk::reads(&fresh.of("alice"), account("alice"), 1, NOW - 3000);
    assert!(matches!(before, Reads::BeyondReach), "{before:?}");

    // THE NEWEST CHANGE OF THE POLICY. The room was for its administrators alone until the block of NOW; her
    // clock is two seconds behind. Dated by her clock, her line is one written while only they wrote.
    let mut lifted = Policy::new(made, account("dave"));
    let admins_only = Settings {
        admins_only: true,
        ..Settings::default()
    };
    lifted.set(made + 1000, admins_only, By::Creator).unwrap();
    lifted.set(NOW, Settings::default(), By::Creator).unwrap();
    let lifted = Rows {
        room: room("lifted"),
        policy: lifted,
        made_s: MADE_S,
        joined_s: MADE_S + 60,
    };
    open_as_made([&alice, &bob], &lifted);
    let (own, what, _) = writes(&alice, "alice", &lifted, NOW - 2000).unwrap();
    assert_eq!((own.line.at_ms, what), (NOW, Outcome::Kept));
    let slow = by_hand("alice", &lifted.room, 3, NOW - 2000);
    assert_eq!(judges(&bob, &lifted, &slow, "alice", NOW), dropped(Dropped::AdminsOnly));
    assert_eq!(judges(&bob, &lifted, &own, "alice", NOW), (Outcome::Kept, true));
}

/// AN OWN LINE IS DATED SO THAT A DEVICE THAT COMES LATER TAKES IT. While
/// the date the chain asks for is ahead of the writer's clock, every
/// line it writes would carry that one date: the devices that are there
/// take them as they arrive, and one that comes later goes by the dates
/// and would leave all but ten. So a line is dated no earlier than the
/// room's rate admits one more by the dates of the writer's own lines:
/// from the eleventh on, an interval after the one before. And where a
/// date lies further ahead of the clock than the judge's window, the
/// refusal says which of three causes it is.
#[test]
fn own_lines_written_while_the_floor_is_ahead_are_dated_by_the_rate_and_a_newcomer_takes_them_all() {
    const MADE_S: u32 = ((NOW - 3_600_000) / 1000) as u32;
    const NOW_S: u32 = (NOW / 1000) as u32;
    let made = u64::from(MADE_S) * 1000;
    let world = World::new();
    let (alice, bob) = (world.member("alice"), world.member("bob"));
    let window = ROOM_LIVE_WINDOW_MS;
    // THE WAIT ENDS THE WINDOW AHEAD OF HER CLOCK: the room asks whoever joins to wait ten minutes, and she
    // joined eight minutes ago.
    let mut asks = Policy::new(made, account("dave"));
    let ten_minutes = Settings {
        wait_s: 600,
        ..Settings::default()
    };
    asks.set(made + 1000, ten_minutes, By::Creator).unwrap();
    let waits = Rows {
        room: room("waits"),
        policy: asks,
        made_s: MADE_S,
        joined_s: NOW_S - 480,
    };
    open_as_made([&alice, &bob], &waits);
    let ends = NOW + window;
    // TEN LINES AT ONCE: each dated at the wait's end, one after another, and taken.
    let mut own = vec![];
    for tick in 0..10u16 {
        let (line, what, _) = writes(&alice, "alice", &waits, NOW).unwrap();
        assert_eq!((line.line.at_ms, line.line.tick, what), (ends, tick, Outcome::Kept));
        own.push(line);
    }
    // THE ELEVENTH, a millisecond before an interval has passed. By the dates of her own lines it is not due
    // until an interval after the ten, which lies further ahead of her clock than the window: nothing is
    // written, and the word is the rate's.
    let rows_before = kept(&alice, b"waits").0;
    let refused = writes(&alice, "alice", &waits, NOW + 999).unwrap_err();
    assert!(refused.contains(NOT_YET_RATE), "{refused}");
    assert_eq!(kept(&alice, b"waits").0, rows_before);
    // AN INTERVAL ON, and then one each second: each line is dated an interval after the one before, though
    // her clock is two minutes short of the wait's end all the while. (Dated by the floor alone, every one
    // of them would carry the date of the ten.)
    for n in 1..=5u64 {
        let (line, what, _) = writes(&alice, "alice", &waits, NOW + n * 1000).unwrap();
        assert_eq!((line.line.at_ms, line.line.tick, what), (ends + n * 1000, 0, Outcome::Kept));
        own.push(line);
    }
    // A DEVICE THAT COMES LATER is given all fifteen in one answer, and takes them all: none is past its
    // writer's rate there.
    let carol = world.member("carol");
    let (name, made_s) = (waits.room.clone(), waits.made_s);
    let opened = carol.on(move |host| host.run(async move { talk::open(&name, 16, false, made_s).await }));
    assert_eq!(opened, Ok(true));
    let (rows, lines) = (waits.clone(), own.clone());
    let took = carol
        .on(move |host| {
            host.run(async move {
                let asks = talk::peer_came(&rows.room, 0, 1, LATER, 64).await?;
                let all = asks.iter().find(|to| to.ask.most != 0).expect("the lines are asked for");
                let answer = RoomAnswer {
                    room: rows.room.clone(),
                    notes: vec![],
                    lines,
                    whole: true,
                    start: false,
                };
                let chain = rows.of("alice");
                let read = |author, version, at_ms, _block| talk::reads(&chain, author, version, at_ms);
                Ok(talk::take_answer(&all.ask, &answer, 0, LATER, read).await?.lines)
            })
        })
        .unwrap();
    assert_eq!(took, vec![Outcome::Kept; 15]);
    assert_eq!(page(&carol, &waits.room, 1).lines.len(), 15);

    // THE REFUSAL SAYS ITS CAUSE. THE WAIT: she joined five minutes ago, and the wait ends five minutes on.
    let far = Rows {
        room: room("far"),
        joined_s: NOW_S - 300,
        ..waits.clone()
    };
    open_as_made([&alice, &bob], &far);
    let refused = writes(&alice, "alice", &far, NOW).unwrap_err();
    assert!(refused.contains(NOT_YET_WAIT), "{refused}");
    // THE SETTINGS CHANGED A MOMENT AGO by the chain's clock, and hers is behind it by a second more than the
    // window: a line dated by her clock would be read by what stood before the change, and one dated at the
    // change is out of its time on every device. Nothing is written, and the word says that. A second
    // later the change is within the window, and her line is dated at it.
    let mut changed = Policy::new(made, account("dave"));
    let hour = Settings {
        timer_s: 3600,
        ..Settings::default()
    };
    let change_at = NOW + window + 1000;
    changed.set(change_at, hour, By::Creator).unwrap();
    let changed = Rows {
        room: room("changed"),
        policy: changed,
        made_s: MADE_S,
        joined_s: MADE_S + 60,
    };
    open_as_made([&alice, &bob], &changed);
    let refused = writes(&alice, "alice", &changed, NOW + 999).unwrap_err();
    assert!(refused.contains(NOT_YET_CHANGED), "{refused}");
    let (line, what, _) = writes(&alice, "alice", &changed, NOW + 1000).unwrap();
    assert_eq!((line.line.at_ms, what), (change_at, Outcome::Kept));
    // (Three words, each its cause's, and none is part of another.)
    let words = [NOT_YET_WAIT, NOT_YET_CHANGED, NOT_YET_RATE];
    assert_eq!([NotYet::Wait, NotYet::Changed, NotYet::Rate].map(NotYet::text), words);
    assert!(words.iter().all(|word| words.iter().filter(|other| other.contains(word)).count() == 1));
}

/// `user` writes a note on its device, whose clock says `now`.
fn notes(
    device: &Peer,
    user: &'static str,
    rows: &Rows,
    now: u64,
    said: Noted,
) -> Result<(RoomNote, Outcome, bool), String> {
    let rows = rows.clone();
    device.on(move |host| {
        host.run(async move {
            talk::write_note(&rows.room, account(user), 1, &rows.of(user), now, said).await
        })
    })
}

/// A device whose clock says `now` is handed a note of `user` as it is
/// written, with what the chain says for the note's own date.
fn judges_note(device: &Peer, rows: &Rows, note: &RoomNote, user: &'static str, now: u64) -> (Outcome, bool) {
    let (rows, note) = (rows.clone(), note.clone());
    let took = device.on(move |host| {
        host.run(async move {
            let read = talk::reads(&rows.of(user), account(user), 1, note.note.at_ms);
            let Reads::Writer(by) = read else {
                panic!("{read:?}")
            };
            talk::take_note(&rows.room, &note, &by, now).await
        })
    });
    took.unwrap()
}

/// A note of `user` dated `at_ms`, whatever any clock says.
fn note_by_hand(user: &str, room: &RoomName, at_ms: u64, what: RoomNoteWhat) -> RoomNote {
    make_room_note(&identity(user), room, account(user), 1, at_ms, what).unwrap()
}

/// A NOTE OF THE USER'S OWN IS WRITTEN BY ONE CALL, AND DATED SO THAT IT
/// DOES WHAT IT SAYS. By a clock that is four seconds slow, a delete by a
/// right that was given a moment ago is the note of one who held no
/// right; a delete of a line that is dated ahead is older than its line
/// and takes nothing back, with no word to its writer; a pin is older
/// than a pin that is dated ahead and changes nothing. So a note written
/// here is dated no earlier than the change that gave the right, a delete
/// no earlier than the line it names, and a pin after the pin that
/// holds. A member's delete of its own line shows the line to be its
/// own, and needs no right.
#[test]
fn an_own_note_is_dated_no_earlier_than_its_seat_and_its_line_and_after_the_pin_that_holds() {
    const MADE_S: u32 = ((NOW - 3_600_000) / 1000) as u32;
    /// How far alice's clock is behind the chain's, all along. bob's is right.
    const SLOW: u64 = 4000;
    let made = u64::from(MADE_S) * 1000;
    let world = World::new();
    let (alice, bob) = (world.member("alice"), world.member("bob"));
    // The room's creator gave alice the rights to delete and to pin in the block of NOW.
    let mut policy = Policy::new(made, account("dave"));
    let seats = [
        Seat {
            account: account("dave"),
            rights: u32::MAX,
        },
        Seat {
            account: account("alice"),
            rights: RIGHT_DELETE | RIGHT_PIN,
        },
    ];
    policy.set_seats(NOW, &seats, By::Creator).unwrap();
    let rows = Rows {
        room: room("lobby"),
        policy,
        made_s: MADE_S,
        joined_s: MADE_S,
    };
    open_as_made([&alice, &bob], &rows);
    let lobby = &rows.room;
    // Each device is handed a line as it is written, at the chain's time `at` by its own clock.
    let both_take = |line: &RoomLine, user: &'static str, at: u64| {
        assert_eq!(judges(&alice, &rows, line, user, at - SLOW), (Outcome::Kept, true));
        assert_eq!(judges(&bob, &rows, line, user, at), (Outcome::Kept, true));
    };
    let by_right = |id: Id| RoomNoteWhat::Delete(RoomDelete { id, signed: None });
    let left = |why: Why| (Outcome::Left(why), false);

    // THE SEAT. A line of bob written ten seconds before she was seated; seated, she takes it back at once.
    let old = by_hand("bob", lobby, 1, NOW - 10_000);
    both_take(&old, "bob", NOW - 10_000);
    let said = Noted::Delete(id(&old));
    let (gone, what, pass_on) = notes(&alice, "alice", &rows, NOW - SLOW, said).unwrap();
    assert_eq!((gone.note.at_ms, gone.note.tick, what, pass_on), (NOW, 0, Outcome::Kept, true));
    assert_eq!(gone.note.what, by_right(id(&old)));
    // Dated by her clock, the note is one of somebody who held no right; as it was written, it takes the
    // line back.
    let slow = note_by_hand("alice", lobby, NOW - SLOW, by_right(id(&old)));
    let no_right = (Outcome::Dropped(Dropped::NoRight), false);
    assert_eq!(judges_note(&bob, &rows, &slow, "alice", NOW), no_right);
    assert_eq!(texts(&page(&bob, lobby, 0)), ["by hand 1"]);
    assert_eq!(judges_note(&bob, &rows, &gone, "alice", NOW), (Outcome::Kept, true));
    assert!(page(&bob, lobby, 0).lines.is_empty());

    // THE LINE. A line of the creator dated a hundred seconds ahead of the chain's time (the judge's window
    // lets it be). She takes it back: the note carries the line's own time.
    let ahead = by_hand("dave", lobby, 2, NOW + 100_000);
    both_take(&ahead, "dave", NOW + 5000);
    let clock = NOW + 6000 - SLOW;
    let (gone, what, _) = notes(&alice, "alice", &rows, clock, Noted::Delete(id(&ahead))).unwrap();
    assert_eq!((gone.note.at_ms, gone.note.tick, what), (NOW + 100_000, 0, Outcome::Kept));
    // Dated by her clock the note is older than its line: it takes back nothing, on any device.
    let slow = note_by_hand("alice", lobby, clock, by_right(id(&ahead)));
    assert_eq!(judges_note(&bob, &rows, &slow, "alice", NOW + 6000), left(Why::BeforeItsLine));
    assert_eq!(judges_note(&bob, &rows, &gone, "alice", NOW + 6000), (Outcome::Kept, true));
    assert!(page(&bob, lobby, 0).lines.is_empty());

    // A MEMBER'S OWN LINE. bob holds no right. He writes a line and takes it back: the note shows the line
    // to be his, and needs no right.
    let (mine, what, _) = writes(&bob, "bob", &rows, NOW + 7000).unwrap();
    assert_eq!((mine.line.at_ms, what), (NOW + 7000, Outcome::Kept));
    assert_eq!(judges(&alice, &rows, &mine, "bob", NOW + 7000 - SLOW), (Outcome::Kept, true));
    let said = Noted::Delete(id(&mine));
    let (back, what, pass_on) = notes(&bob, "bob", &rows, NOW + 8000, said).unwrap();
    assert_eq!((back.note.at_ms, what, pass_on), (NOW + 8000, Outcome::Kept, true));
    let shows = matches!(&back.note.what, RoomNoteWhat::Delete(RoomDelete { signed: Some(_), .. }));
    assert!(shows, "{:?}", back.note.what);
    assert_eq!(judges_note(&alice, &rows, &back, "bob", NOW + 8000 - SLOW), (Outcome::Kept, true));
    assert!(page(&alice, lobby, 0).lines.is_empty());
    // Of another's line he takes nothing back: the note shows nothing, and his own device drops it.
    let theirs = by_hand("dave", lobby, 3, NOW + 9000);
    both_take(&theirs, "dave", NOW + 9000);
    let said = Noted::Delete(id(&theirs));
    let (note, what, pass_on) = notes(&bob, "bob", &rows, NOW + 10_000, said).unwrap();
    assert_eq!((note.note.what, what, pass_on), (by_right(id(&theirs)), no_right.0, false));
    assert_eq!(texts(&page(&bob, lobby, 0)), ["by hand 3"]);

    // THE PIN. She pins that line, and in the same millisecond of her clock says that nothing is pinned: the
    // second note stands after the first.
    let pins = |clock: u64, message: Option<Id>| {
        let (note, what, _) = notes(&alice, "alice", &rows, clock, Noted::Pin(message)).unwrap();
        assert_eq!(what, Outcome::Kept);
        ((note.note.at_ms, note.note.tick), note)
    };
    let clock = NOW + 11_000 - SLOW;
    assert_eq!(pins(clock, Some(id(&theirs))).0, (clock, 0));
    assert_eq!(page(&alice, lobby, 0).pinned, Some(id(&theirs)));
    assert_eq!(pins(clock, None).0, (clock, 1));
    assert_eq!(page(&alice, lobby, 0).pinned, None);
    // The creator pins the line, dated ninety seconds ahead of the chain's time; both devices hold that note.
    let ahead = note_by_hand("dave", lobby, NOW + 90_000, RoomNoteWhat::Pin(Some(id(&theirs))));
    assert_eq!(judges_note(&alice, &rows, &ahead, "dave", NOW + 12_000 - SLOW), (Outcome::Kept, true));
    assert_eq!(judges_note(&bob, &rows, &ahead, "dave", NOW + 12_000), (Outcome::Kept, true));
    assert_eq!(page(&bob, lobby, 0).pinned, Some(id(&theirs)));
    // Dated by her clock, a pin of hers is older than the one that holds and changes nothing; as it is
    // written here it stands after that one, and holds on every device.
    let clock = NOW + 13_000 - SLOW;
    let slow = note_by_hand("alice", lobby, clock, RoomNoteWhat::Pin(None));
    assert_eq!(judges_note(&bob, &rows, &slow, "alice", NOW + 13_000), left(Why::Older));
    let (at, unpin) = pins(clock, None);
    assert_eq!(at, (NOW + 90_000, 1));
    assert_eq!(judges_note(&bob, &rows, &unpin, "alice", NOW + 13_000), (Outcome::Kept, true));
    assert_eq!(page(&bob, lobby, 0).pinned, None);

    // BY A RIGHT, NEITHER MEMBERSHIP NOR THE WAIT IS ASKED, as the judge asks neither. Another room asks
    // whoever joins to wait ten minutes, and she joined it a minute ago; she holds the right to pin there
    // since long. Her pin is written and holds on every device. A line of hers is not written: her wait
    // is not over.
    let mut asks = Policy::new(made, account("dave"));
    asks.set_seats(made + 1000, &seats, By::Creator).unwrap();
    let ten_minutes = Settings {
        wait_s: 600,
        ..Settings::default()
    };
    asks.set(made + 2000, ten_minutes, By::Creator).unwrap();
    let waits = Rows {
        room: room("waits"),
        policy: asks,
        made_s: MADE_S,
        joined_s: ((NOW - 60_000) / 1000) as u32,
    };
    open_as_made([&alice, &bob], &waits);
    let said = Noted::Pin(Some([5; 16]));
    let (note, what, _) = notes(&alice, "alice", &waits, NOW, said).unwrap();
    assert_eq!((note.note.at_ms, what), (NOW, Outcome::Kept));
    assert_eq!(judges_note(&bob, &waits, &note, "alice", NOW), (Outcome::Kept, true));
    assert_eq!(page(&bob, &waits.room, 0).pinned, Some([5; 16]));
    assert!(writes(&alice, "alice", &waits, NOW).is_err());
}

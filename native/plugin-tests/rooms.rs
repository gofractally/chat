//! Drive the real plugin, with two independent hosts and a typed fixture for
//! the registry snapshot. The browser tests additionally run the real registry.
mod common;
use chat_client_api::{RoomImage, RoomPost};
use chat_client_plugin::room_pql::access;
use chat_core::{
    clear,
    schema::{self, ChatWire},
    Identity,
};
use common::*;

fn query(chain: &Chain, reader: &str, body: &[u8]) -> Vec<u8> {
    // The whole request has to be the generated binary operation with the two
    // actual parameters. Decode both variable-size values at their PQL offsets.
    let values = &body[8 + access::PQL.len()..];
    let value = |slot: usize| {
        let start =
            u16::from_le_bytes(values[2 + slot * 2..4 + slot * 2].try_into().unwrap()) as usize;
        let len = u16::from_le_bytes(values[start..start + 2].try_into().unwrap()) as usize;
        &values[start + 2..start + 2 + len]
    };
    let vars = access::Variables {
        name: psio::from_pssz(value(0)).unwrap(),
        accounts: psio::from_pssz(value(1)).unwrap(),
    };
    assert_eq!(body, vars.request().unwrap());
    assert!(vars.accounts.len() <= 32);
    if chain.room_excluded.contains(&account(reader)) {
        return [b"\x01".as_slice(), b"Join this room first"].concat();
    }
    let rows = vars
        .accounts
        .iter()
        .map(|who| {
            let a = account(who);
            let key = chain
                .keys
                .get(&a)
                .filter(|_| !chain.room_excluded.contains(&a));
            access::DataRoomAccess {
                eligible: key.is_some(),
                version: key.map_or(0, |k| k.0),
                signing: key.map_or_else(Vec::new, |k| k.2.clone()),
                created: 1,
                images: !chain.room_no_images,
                slow: chain.room_slow,
            }
        })
        .collect();
    let data = psio::to_pssz(&access::Data {
        room_access: Some(rows),
    });
    let mut answer = vec![0];
    answer.extend_from_slice(&(data.len() as u32).to_le_bytes());
    answer.extend(data);
    answer.extend(psio::to_pssz(&Vec::<u32>::new()));
    answer
}
fn world() -> World {
    let world = World::new();
    world.chain(|c| c.room_query = Some(query));
    world
}
fn room() -> String {
    "sandbox".into()
}
fn text(peer: &Peer, text: &str) -> Result<RoomPost, String> {
    peer.try_call(
        "room_post",
        (
            room(),
            text.as_bytes().to_vec(),
            None::<String>,
            None::<RoomImage>,
        ),
    )
}
fn receive(peer: &Peer, from: &str, bytes: &[u8]) -> Result<RoomPost, String> {
    peer.try_call("room_remember", (room(), from.to_owned(), bytes.to_vec()))
}
fn id(post: &RoomPost) -> Vec<u8> {
    psio::hex::from_hex(&post.id).unwrap()
}
fn get(peer: &Peer, post: &RoomPost) -> Option<RoomPost> {
    peer.call("room_get", (room(), id(post)))
}
fn usage(peer: &Peer) -> u32 {
    peer.call("room_usage", ())
}
fn range(peer: &Peer, ms: u64, id: Vec<u8>, n: u32) -> Vec<RoomPost> {
    peer.call("room_range", (room(), ms, id, n))
}
fn photo(bytes: &[u8]) -> RoomImage {
    RoomImage {
        cid: ipfs_client_api::apps::id_of(bytes).to_vec(),
        size: bytes.len() as u32,
        mime: "image/png".into(),
    }
}
fn image(peer: &Peer, bytes: &[u8]) -> Result<RoomPost, String> {
    peer.try_call(
        "room_post",
        (room(), Vec::<u8>::new(), None::<String>, Some(photo(bytes))),
    )
}

#[test]
fn relay_author_and_reader_need_current_membership_and_muted_posts_are_never_served() {
    let world = world();
    let a = world.member("alice");
    let b = world.member("bob");
    let _c = world.member("carol");
    let post = text(&a, "signed by alice").unwrap();
    let mut bad = post.bytes.clone();
    *bad.last_mut().unwrap() ^= 1;
    assert!(receive(&b, "alice", &bad).is_err());
    assert!(b
        .try_call::<_, RoomPost>(
            "room_remember",
            (
                "elsewhere".to_owned(),
                "alice".to_owned(),
                post.bytes.clone()
            )
        )
        .is_err());
    assert!(receive(&b, "stranger", &post.bytes).is_err());
    for who in ["alice", "bob", "carol"] {
        world.chain(|c| c.room_excluded.insert(account(who)));
        assert!(receive(&b, "carol", &post.bytes).is_err());
        world.chain(|c| c.room_excluded.clear());
    }
    assert_eq!(usage(&b), 0);
    assert_eq!(receive(&b, "carol", &post.bytes).unwrap(), post);
    let used = usage(&b);
    assert_eq!(receive(&b, "alice", &post.bytes).unwrap(), post);
    assert_eq!(usage(&b), used);
    assert_eq!(get(&b, &post), Some(post.clone()));
    b.done("room_mute", ("alice".to_owned(), true));
    assert_eq!(b.call::<_, Vec<String>>("room_mutes", ()), ["alice"]);
    assert!(get(&b, &post).is_none());
    assert!(range(&b, 0, vec![], 10).is_empty());
    assert!(receive(&b, "carol", &post.bytes).is_err());
    b.done("room_mute", ("alice".to_owned(), false));
    assert_eq!(range(&b, 0, vec![], 10), [post.clone()]);
    world.chain(|c| c.room_excluded.insert(account("alice")));
    assert!(get(&b, &post).is_none());
    world.chain(|c| {
        c.room_excluded.clear();
        c.keys.get_mut(&account("alice")).unwrap().0 += 1;
    });
    assert!(get(&b, &post).is_none());
    assert!(b.on(|h| h.published.iter().all(|w| !w.table.contains("Room"))));
}

#[test]
fn slow_mode_checks_both_sides_of_a_backfill_and_range_has_a_strict_tiebreak() {
    let world = world();
    let a = world.member("alice");
    let b = world.member("bob");
    let signer = Identity::from_seed(
        &seed("alice").try_into().unwrap(),
        &psio::hex::from_hex(CHAIN_ID).unwrap(),
    );
    let issue = |at, nonce| {
        let line = clear::make_room_line(
            &signer,
            &room(),
            [nonce; 16],
            account("alice"),
            1,
            at,
            "sample",
            None,
        )
        .unwrap();
        schema::pack(&ChatWire::RoomLine(line)).unwrap()
    };
    let t = a.clock();
    world.chain(|c| c.room_slow = 10);
    assert!(text(&a, "allowed").is_ok());
    assert!(text(&a, "too soon").is_err());
    let mid = receive(&b, "alice", &issue(t, 4)).unwrap();
    for offset in [t - 9999, t, t + 9999] {
        assert!(receive(&b, "alice", &issue(offset, 2)).is_err());
    }
    let first = receive(&b, "alice", &issue(t - 10000, 1)).unwrap();
    let newest = receive(&b, "alice", &issue(t + 10000, 9)).unwrap();
    world.chain(|c| c.room_slow = 0);
    let tied = receive(&b, "alice", &issue(t, 7)).unwrap();
    let (mid, tied) = if mid.id < tied.id {
        (mid, tied)
    } else {
        (tied, mid)
    };
    assert_eq!(range(&b, 0, vec![], 2), [newest, tied.clone()]);
    assert_eq!(range(&b, t, id(&tied), 2), [mid, first.clone()]);
    assert_eq!(range(&b, t, vec![], 10), [first.clone()]);
    // Reusing the signed nonce at another time must create a distinct
    // reference. It must never shadow the original during a sparse fetch.
    let other = receive(&b, "alice", &issue(t + 1, 1)).unwrap();
    assert_ne!(first.id, other.id);
    assert_eq!(get(&b, &first), Some(first));
}

#[test]
fn blocks_only_follow_retained_valid_posts_and_image_policy_applies_even_to_history() {
    let world = world();
    let a = world.member("alice");
    let b = world.member("bob");
    let bytes = b"\x89PNG\r\n\x1a\nopaque".to_vec();
    let post = image(&a, &bytes).unwrap();
    world.chain(|c| c.room_no_images = true);
    assert!(image(&a, &bytes).is_err());
    assert!(receive(&b, "alice", &post.bytes).is_err());
    assert!(get(&a, &post).is_none());
    world.chain(|c| c.room_no_images = false);
    assert!(b
        .try_done("room_image_put", (room(), id(&post), bytes.clone()))
        .is_err());
    receive(&b, "alice", &post.bytes).unwrap();
    assert!(b
        .try_done(
            "room_image_put",
            (room(), id(&post), vec![0u8; bytes.len()])
        )
        .is_err());
    let used = usage(&b);
    b.done("room_image_put", (room(), id(&post), bytes.clone()));
    assert_eq!(usage(&b), used);
    assert_eq!(
        b.call::<_, Option<Vec<u8>>>("room_image", (room(), id(&post))),
        Some(bytes)
    );
    world.chain(|c| c.room_no_images = true);
    assert!(b
        .call::<_, Option<Vec<u8>>>("room_image", (room(), id(&post)))
        .is_none());
}

#[test]
fn a_real_sixteen_mib_budget_includes_raw_blocks_and_evicts_oldest_first() {
    let world = world();
    let a = world.member("alice");
    let mut bytes = vec![0u8; 256 * 1024];
    bytes[..8].copy_from_slice(b"\x89PNG\r\n\x1a\n");
    let mut posts = Vec::new();
    for i in 0u8..66 {
        bytes[8] = i;
        let p = image(&a, &bytes).unwrap();
        a.done("room_image_put", (room(), id(&p), bytes.clone()));
        assert!(usage(&a) <= 16 * 1024 * 1024);
        posts.push(p);
    }
    assert!(usage(&a) > 15 * 1024 * 1024);
    assert!(get(&a, &posts[0]).is_none());
    assert!(a
        .call::<_, Option<Vec<u8>>>("room_image", (room(), id(&posts[0])))
        .is_none());
    assert_eq!(get(&a, posts.last().unwrap()), posts.last().cloned());
    assert_eq!(a.on(|h| h.store.len("local/v1/RoomBlock")), 63);
    let actual = a.on(|h| {
        h.store
            .tables
            .iter()
            .filter(|(n, _)| n.starts_with("local/v1/Room"))
            .flat_map(|(_, rows)| rows.iter())
            .map(|(k, v)| k.len() + v.len())
            .sum::<usize>()
    });
    assert!(actual <= usage(&a) as usize);
}

#[test]
fn an_account_name_and_its_hashed_spelling_share_one_mute() {
    let world = world();
    let alice = world.member("alice");
    let target = "alexandra-longname-4821";
    let canonical = name(account(target));
    assert_ne!(canonical, target);
    alice.done("room_mute", (target.to_owned(), true));
    assert_eq!(
        alice.call::<_, Vec<String>>("room_mutes", ()),
        [canonical.clone()]
    );
    assert!(!alice.call::<_, bool>("room_eligible", (room(), target.to_owned())));
    alice.done("room_mute", (canonical, false));
    assert!(alice.call::<_, Vec<String>>("room_mutes", ()).is_empty());
}

#[test]
fn one_snapshot_filters_route_candidates_and_fails_closed_for_an_excluded_reader() {
    let world = world();
    let alice = world.member("alice");
    let _bob = world.member("bob");
    let _carol = world.member("carol");
    let _dan = world.member("dan");
    let _erin = world.member("erin");
    alice.done("room_mute", ("dan".to_owned(), true));
    world.chain(|chain| chain.room_excluded.insert(account("carol")));
    let routes = |list: Vec<&str>| {
        alice.try_call::<_, Vec<String>>(
            "room_routes",
            (
                "everyone".to_owned(),
                list.into_iter().map(str::to_owned).collect::<Vec<_>>(),
            ),
        )
    };
    assert!(routes(vec![]).is_err());
    assert!(routes(vec!["bob"; 13]).is_err());
    assert_eq!(world.chain(|chain| chain.room_queries), 0);
    assert_eq!(
        routes(vec![
            "erin", "dan", "alice", "bob", "carol", "unknown", "bob"
        ])
        .unwrap(),
        ["erin", "bob"]
    );
    assert_eq!(world.chain(|chain| chain.room_queries), 1);
    assert_eq!(routes(vec!["bob"; 12]).unwrap(), ["bob"]);
    assert_eq!(world.chain(|chain| chain.room_queries), 2);
    world.chain(|chain| chain.room_excluded.insert(account("alice")));
    assert!(routes(vec!["bob"])
        .unwrap_err()
        .contains("Join this room first"));
    assert_eq!(world.chain(|chain| chain.room_queries), 3);
}

#[test]
fn a_local_reply_requires_a_retained_visible_parent_in_the_room_but_history_can_arrive_out_of_order(
) {
    let world = world();
    let alice = world.member("alice");
    let bob = world.member("bob");
    let carol = world.member("carol");
    let parent = text(&alice, "first").unwrap();
    let reply = |room: String, id: String| {
        bob.try_call::<_, RoomPost>(
            "room_post",
            (room, b"second".to_vec(), Some(id), None::<RoomImage>),
        )
    };
    assert!(reply(room(), parent.id.clone()).is_err());
    receive(&bob, "alice", &parent.bytes).unwrap();
    let initial = usage(&bob);
    assert!(reply("different".into(), parent.id.clone()).is_err());
    assert!(reply(room(), "x".into()).is_err());
    bob.done("room_mute", ("alice".to_owned(), true));
    assert!(reply(room(), parent.id.clone()).is_err());
    bob.done("room_mute", ("alice".to_owned(), false));
    world.chain(|chain| chain.room_excluded.insert(account("alice")));
    assert!(reply(room(), parent.id.clone()).is_err());
    world.chain(|chain| chain.room_excluded.clear());
    assert_eq!(usage(&bob), initial);
    let second = reply(room(), parent.id.clone()).unwrap();
    assert_eq!(second.reply_to.as_ref(), Some(&parent.id));
    assert!(get(&carol, &parent).is_none());
    assert_eq!(receive(&carol, "bob", &second.bytes).unwrap(), second);
    assert!(get(&carol, &parent).is_none());
    receive(&carol, "alice", &parent.bytes).unwrap();
    assert_eq!(get(&carol, &parent).as_ref(), Some(&parent));
}

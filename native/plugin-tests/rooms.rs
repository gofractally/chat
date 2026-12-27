//! Drive the real plugin, with two independent hosts and a typed fixture for
//! the registry snapshot. The browser tests additionally run the real registry.
mod common;
use chat_client_api::{RoomImage, RoomPost};
use chat_client_plugin::room_pql::{access, work};
use chat_core::{
    clear,
    schema::{self, ChatWire},
    Identity,
};
use common::*;

fn query(chain: &Chain, reader: &str, body: &[u8]) -> Vec<u8> {
    if body[8..].starts_with(work::PQL) {
        let quote = work::Variables {
            name: room(),
            revision: 1,
            account: "alice".into(),
            window: 0x8000000a,
        };
        assert_eq!(body, quote.request().unwrap());
        let data = psio::to_pssz(&work::Data {
            room_work: Some(work::DataRoomWork {
                target: 2,
                effort: 8,
                revision: 1,
                since: 4100,
                start: 4100,
                end: 0,
                now: chain.room_work_now,
                owner: account("alice"),
                chain: vec![0; 32],
                window: 10,
                difficulty: 18,
                seed: vec![7; 32],
                program: vec![],
                native: false,
            }),
        });
        return answer(data);
    }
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
                work_target: if chain.room_work_now > 0 { 2 } else { 0 },
                work_since: if chain.room_work_now > 0 { 4100 } else { 0 },
                work_revision: u32::from(chain.room_work_now > 0),
            }
        })
        .collect();
    let data = psio::to_pssz(&access::Data {
        room_access: Some(rows),
    });
    answer(data)
}
fn answer(data: Vec<u8>) -> Vec<u8> {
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
            None::<[u8; 16]>,
            None::<RoomImage>,
        ),
    )
}
fn receive(peer: &Peer, from: &str, bytes: &[u8]) -> Result<RoomPost, String> {
    peer.try_call("room_remember", (room(), from.to_owned(), bytes.to_vec()))
}
fn id(post: &RoomPost) -> Vec<u8> {
    post.id.to_vec()
}
fn get(peer: &Peer, post: &RoomPost) -> Option<RoomPost> {
    peer.call("room_get", (room(), id(post)))
}
fn usage(peer: &Peer) -> u32 {
    peer.call("room_usage", ())
}
fn range(peer: &Peer, ms: u64, id: Vec<u8>, n: u32) -> Vec<RoomPost> {
    peer.call("room_range", (room(), ms, 0u16, id, n))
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
        (
            room(),
            Vec::<u8>::new(),
            None::<[u8; 16]>,
            Some(photo(bytes)),
        ),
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
    assert_eq!(a.on(|h| h.store.len("local/v2/RoomBlock")), 63);
    let actual = a.on(|h| {
        h.store
            .tables
            .iter()
            .filter(|(n, _)| n.starts_with("local/v2/Room"))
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
    let reply = |room: String, id: [u8; 16]| {
        bob.try_call::<_, RoomPost>(
            "room_post",
            (room, b"second".to_vec(), Some(id), None::<RoomImage>),
        )
    };
    assert!(reply(room(), parent.id.clone()).is_err());
    receive(&bob, "alice", &parent.bytes).unwrap();
    let initial = usage(&bob);
    assert!(reply("different".into(), parent.id.clone()).is_err());
    // A one-byte reply id cannot pass the plugin's fixed-width argument decoder.
    assert!(bob
        .try_call::<_, RoomPost>(
            "room_post",
            (
                room(),
                b"second".to_vec(),
                Some([1u8; 1]),
                None::<RoomImage>
            ),
        )
        .is_err());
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
    let waiting = receive(&carol, "bob", &second.bytes).unwrap();
    assert!(waiting.pending);
    assert_eq!(waiting.id, second.id);
    assert!(get(&carol, &parent).is_none());
    receive(&carol, "alice", &parent.bytes).unwrap();
    assert_eq!(get(&carol, &parent).as_ref(), Some(&parent));
    assert_eq!(get(&carol, &second), Some(second));
}

fn tips(peer: &Peer) -> Vec<[u8; 16]> {
    peer.call("room_tips", (room(),))
}
fn missing(peer: &Peer) -> Vec<[u8; 16]> {
    peer.call("room_missing", (room(), 32u32))
}

#[test]
fn partitioned_bursts_join_with_a_two_parent_post_and_paginate_by_full_clock() {
    let world = world();
    let alice = world.member("alice");
    let bob = world.member("bob");
    let carol = world.member("carol");
    alice.wait(45_000);
    let left = (0..11)
        .map(|i| text(&alice, &format!("left {i}")).unwrap())
        .collect::<Vec<_>>();
    let right = (0..11)
        .map(|i| text(&bob, &format!("right {i}")).unwrap())
        .collect::<Vec<_>>();
    for line in left.iter().rev() {
        receive(&bob, "alice", &line.bytes).unwrap();
    }
    for line in &right {
        receive(&alice, "bob", &line.bytes).unwrap();
    }
    assert_eq!(tips(&alice), tips(&bob));
    assert_eq!(tips(&bob).len(), 2);
    let merge = text(&bob, "rejoined").unwrap();
    assert!(merge.observed_ms < merge.at_ms);
    assert_eq!(merge.at_ms, left.last().unwrap().at_ms);
    assert_eq!(merge.tick, left.last().unwrap().tick + 1);
    let mut parents = vec![
        left.last().unwrap().id.clone(),
        right.last().unwrap().id.clone(),
    ];
    parents.sort();
    assert_eq!(merge.parents, parents);
    assert_eq!(receive(&alice, "bob", &merge.bytes).unwrap(), merge);
    assert!(receive(&carol, "bob", &merge.bytes).unwrap().pending);
    assert_eq!(missing(&carol).len(), 2);
    for line in left.iter().rev().chain(right.iter().rev()) {
        receive(&carol, "bob", &line.bytes).unwrap();
    }
    assert!(missing(&carol).is_empty());
    assert_eq!(tips(&carol), vec![merge.id.clone()]);
    let all = range(&alice, 0, vec![], 32);
    assert_eq!(all.len(), 23);
    assert_eq!(all, range(&bob, 0, vec![], 32));
    assert_eq!(all, range(&carol, 0, vec![], 32));
    for (i, post) in all.iter().enumerate() {
        let page: Vec<RoomPost> = carol.call(
            "room_range",
            (room(), post.at_ms, post.tick, id(post), 3u32),
        );
        assert_eq!(page, all[i + 1..(i + 4).min(all.len())]);
        for parent in &post.parents {
            let earlier = all.iter().find(|p| p.id == *parent).unwrap();
            assert!((post.at_ms, post.tick) > (earlier.at_ms, earlier.tick));
        }
    }
}

#[test]
fn a_signed_clock_inversion_is_rejected_in_either_arrival_order() {
    let world = world();
    let a = world.member("alice");
    let b = world.member("bob");
    let c = world.member("carol");
    let parent = text(&a, "parent").unwrap();
    let signer = Identity::from_seed(
        &seed("alice").try_into().unwrap(),
        &psio::hex::from_hex(CHAIN_ID).unwrap(),
    );
    let mut line = clear::make_room_line(
        &signer,
        &room(),
        [19; 16],
        account("alice"),
        1,
        parent.at_ms,
        "child",
        None,
    )
    .unwrap()
    .line;
    line.parents.push(id(&parent).try_into().unwrap());
    let bytes = schema::pack(&ChatWire::RoomLine(
        clear::sign_room_line(&signer, line).unwrap(),
    ))
    .unwrap();
    receive(&b, "alice", &parent.bytes).unwrap();
    assert!(receive(&b, "alice", &bytes).is_err());
    let tentative = receive(&c, "alice", &bytes).unwrap();
    assert!(tentative.pending);
    assert_eq!(missing(&c), vec![parent.id.clone()]);
    receive(&c, "alice", &parent.bytes).unwrap();
    assert!(get(&c, &tentative).is_none());
    assert!(receive(&c, "alice", &bytes).is_err());
    assert!(missing(&c).is_empty());
    assert_eq!(tips(&c), tips(&b));
    assert_eq!(range(&b, 0, vec![], 10), range(&c, 0, vec![], 10));
}

// Match the browser worker's fixed PSSZ bytes. The worker tests exercise
// the Wasm proof. Here we drive the plugin policy and single-spend gate.
fn receipt(previous: &[u8], nonce: u64) -> Vec<u8> {
    let mut r = vec![40];
    for field in [1u32, 0x8000000a, 4200, 8] {
        r.extend(field.to_le_bytes())
    }
    r.extend(previous);
    r.extend(nonce.to_le_bytes());
    r
}
fn reserve(a: &Peer, receipt: Vec<u8>) -> Result<RoomPost, String> {
    a.try_call(
        "room_post_reserved",
        (
            room(),
            b"work".to_vec(),
            None::<[u8; 16]>,
            None::<RoomImage>,
            receipt,
        ),
    )
}
fn head(a: &Peer) -> Vec<u8> {
    a.call("room_work_head", (room().into_bytes(),))
}

#[test]
fn reservations_expire_at_ten_minutes_persist_the_head_and_verify_history_at_spend_time() {
    let world = world();
    let a = world.member("alice");
    let b = world.member("bob");
    world.chain(|c| c.room_work_now = 4799);
    assert!(text(&a, "no work").is_err());
    assert_eq!(head(&a), vec![0; 16]);
    let ticket = receipt(&head(&a), 1);
    let mut bad = ticket.clone();
    bad[13] = 1;
    assert!(reserve(&a, bad).is_err());
    let first = reserve(&a, ticket.clone()).unwrap();
    assert_eq!(first.spent_at, 4799);
    assert_eq!(head(&a), id(&first));
    assert!(reserve(&a, ticket).is_err());
    assert!(reserve(&a, receipt(&[0; 16], 88)).is_err());
    let second = reserve(&a, receipt(&head(&a), 2)).unwrap();
    assert_eq!(head(&a), id(&second));
    world.chain(|c| c.room_work_now = 4800);
    assert!(reserve(&a, receipt(&head(&a), 3)).is_err());
    assert_eq!(head(&a), id(&second));
    assert!(receive(&b, "alice", &second.bytes).unwrap().pending);
    receive(&b, "alice", &first.bytes).unwrap();
    assert_eq!(get(&b, &second), Some(second));
}

#[test]
fn two_author_devices_spending_the_same_position_converge_even_with_different_nonces() {
    let world = world();
    let a = world.member("alice");
    let b = world.member("bob");
    let c = world.member("carol");
    world.chain(|c| c.room_work_now = 4204);
    let one = reserve(&a, receipt(&[0; 16], 1)).unwrap();
    let signer = Identity::from_seed(
        &seed("alice").try_into().unwrap(),
        &psio::hex::from_hex(CHAIN_ID).unwrap(),
    );
    let mut body = clear::make_room_line(
        &signer,
        &room(),
        [55; 16],
        account("alice"),
        1,
        one.at_ms,
        "other device",
        None,
    )
    .unwrap()
    .line;
    body.spent_at = 4204;
    body.receipt = receipt(&[0; 16], 7);
    let other = schema::pack(&ChatWire::RoomLine(
        clear::sign_room_line(&signer, body).unwrap(),
    ))
    .unwrap();
    receive(&b, "alice", &one.bytes).unwrap();
    let two = receive(&c, "alice", &other).unwrap();
    let got_two = receive(&b, "alice", &other);
    let got_one = receive(&c, "alice", &one.bytes);
    assert_eq!(got_one.is_ok(), one.id < two.id);
    assert_eq!(got_two.is_ok(), two.id < one.id);
    let winner = if one.id < two.id { one } else { two };
    assert_eq!(range(&b, 0, vec![], 10), vec![winner.clone()]);
    assert_eq!(range(&c, 0, vec![], 10), vec![winner]);
    assert_eq!(tips(&b), tips(&c));
}

#[test]
fn a_concurrent_commit_while_signing_retries_with_the_new_parent_once() {
    let world = world();
    let alice = world.member("alice");
    let bob = world.member("bob");
    alice.wait(10000);
    let other = text(&alice, "concurrent").unwrap();
    let previous = bob.on(|h| h.store.clone());
    receive(&bob, "alice", &other.bytes).unwrap();
    bob.on(|h| h.commit_before_apply = Some(std::mem::replace(&mut h.store, previous)));
    let sent = text(&bob, "send").unwrap();
    assert_eq!(sent.parents, vec![other.id.clone()]);
    assert!((sent.at_ms, sent.tick) > (other.at_ms, other.tick));
    assert_eq!(range(&bob, 0, vec![], 10), vec![sent, other]);
}

fn react(peer: &Peer, post: &RoomPost, code: u8, receipt: Vec<u8>) -> Result<RoomPost, String> {
    peer.try_call("room_react", (room(), post.id.clone(), code, receipt))
}

#[test]
fn reactions_are_signed_causal_operations_with_policy_and_sparse_target_checks() {
    let world = world();
    let a = world.member("alice");
    let b = world.member("bob");
    let c = world.member("carol");
    let target = text(&a, "hello").unwrap();
    assert_eq!(target.reaction, 0);
    assert!(react(&b, &target, 1, vec![]).is_err());
    receive(&b, "alice", &target.bytes).unwrap();
    for invalid in [0, 7, 128, 135, 255] {
        assert!(react(&b, &target, invalid, vec![]).is_err());
    }
    let add = react(&b, &target, 6, vec![]).unwrap();
    assert!(add.text.is_empty() && add.image.is_none());
    assert_eq!(add.reaction, 6);
    assert_eq!(add.reply_to.as_ref(), Some(&target.id));
    assert!(add.parents.contains(&target.id));
    assert!(react(&b, &add, 1, vec![]).is_err());
    world.chain(|s| s.room_slow = 5);
    assert!(react(&b, &target, 134, vec![]).is_err());
    b.wait(5000);
    let undo = react(&b, &target, 134, vec![]).unwrap();
    assert_eq!(undo.reaction, 134);
    assert!(undo.parents.contains(&add.id));
    world.chain(|s| s.room_slow = 0);
    receive(&a, "bob", &add.bytes).unwrap();
    receive(&a, "bob", &undo.bytes).unwrap();
    assert_eq!(range(&a, 0, vec![], 9), range(&b, 0, vec![], 9));
    let signer = Identity::from_seed(
        &seed("alice").try_into().unwrap(),
        &psio::hex::from_hex(CHAIN_ID).unwrap(),
    );
    let mut body = clear::make_room_line(
        &signer,
        &room(),
        [42; 16],
        account("alice"),
        1,
        undo.at_ms + 1,
        "temporary",
        None,
    )
    .unwrap()
    .line;
    body.reaction = 1;
    body.text.clear();
    body.reply_to = Some(id(&add).try_into().unwrap());
    let mut forged = clear::sign_room_line(&signer, body).unwrap();
    let bytes = schema::pack(&ChatWire::RoomLine(forged.clone())).unwrap();
    assert!(receive(&b, "alice", &bytes).is_err());
    let tentative = receive(&c, "alice", &bytes).unwrap();
    assert!(tentative.pending);
    forged.line.reaction = 129;
    let tampered = schema::pack(&ChatWire::RoomLine(forged)).unwrap();
    assert!(receive(&c, "alice", &tampered).is_err());
    assert!(receive(&c, "bob", &add.bytes).unwrap().pending);
    assert!(get(&c, &tentative).is_none());
    receive(&c, "alice", &target.bytes).unwrap();
    assert_eq!(get(&c, &add), Some(add));
    assert!(missing(&c).is_empty());
}

#[test]
fn each_reaction_uses_a_new_reservation_when_work_is_enabled() {
    let world = world();
    let a = world.member("alice");
    world.chain(|s| s.room_work_now = 4250);
    let target = reserve(&a, receipt(&head(&a), 1)).unwrap();
    assert!(react(&a, &target, 1, vec![]).is_err());
    let next = receipt(&head(&a), 2);
    let add = react(&a, &target, 1, next.clone()).unwrap();
    assert_eq!(head(&a), id(&add));
    assert!(react(&a, &target, 129, next).is_err());
    let undo = react(&a, &target, 129, receipt(&head(&a), 3)).unwrap();
    assert_eq!(head(&a), id(&undo));
    assert!(undo.parents.contains(&add.id));
}

#[test]
fn binary_work_calls_preserve_quote_bytes_and_require_valid_utf8() {
    let world = world();
    let a = world.member("alice");
    world.chain(|c| c.room_work_now = 4200);
    let quote = |name: Vec<u8>| {
        a.try_call::<_, chat_client_api::RoomWork>(
            "room_work",
            (name, 1u32, "alice".to_owned(), 0x8000000au32),
        )
    };
    assert!(quote(vec![0xff]).is_err());
    assert!(a
        .try_call::<_, Vec<u8>>("room_work_head", (vec![0xffu8],))
        .is_err());
    let got = quote(room().into_bytes()).unwrap();
    assert_eq!(got.owner, account("alice"));
    assert_eq!(got.seed, vec![7; 32]);
    assert_eq!(got.chain, vec![0; 32]);
    assert_eq!(head(&a), vec![0; 16]);
}

fn live_post(b: &Peer, p: &RoomPost) -> Result<RoomPost, String> {
    b.try_call(
        "room_remember_live",
        (room(), p.author.clone(), p.bytes.clone()),
    )
}
fn unread(b: &Peer) -> u32 {
    b.call("room_unread", (room(),))
}
fn follows(b: &Peer) -> Vec<String> {
    b.call("room_follows", ())
}
fn badges(b: &Peer) -> Vec<chat_client_api::RoomBadge> {
    b.call("room_badges", ())
}

#[test]
fn signed_live_mentions_notify_once_skip_backfill_and_survive_restart() {
    let world = world();
    let a = world.member("alice");
    let b = world.member("bob");
    let c = world.member("carol");
    let first = text(&a, "@bob history").unwrap();
    assert!(receive(&b, "alice", &first.bytes).unwrap().mentioned);
    assert!(live_post(&b, &first).unwrap().mentioned);
    for noise in [
        "me@bob.example",
        "a@bob",
        "@bob-2",
        "@bob+7",
        "@bobby",
        "@bob_2",
        "@bob.dev",
        "@Bob",
        "@@bob",
    ] {
        let p = text(&a, noise).unwrap();
        assert!(!live_post(&b, &p).unwrap().mentioned, "{noise}");
    }
    assert_eq!(unread(&b), 0);
    assert!(!text(&b, "@bob self").unwrap().mentioned);
    assert!(follows(&b).is_empty());
    let mention = text(&a, "(@bob) twice @bob!").unwrap();
    assert!(live_post(&b, &mention).unwrap().mentioned);
    live_post(&b, &mention).unwrap();
    assert!(!live_post(&c, &mention).unwrap().mentioned);
    assert_eq!(unread(&c), 0);
    let events = b
        .take_events()
        .into_iter()
        .filter(|(n, _)| n == "room_mention")
        .collect::<Vec<_>>();
    assert_eq!(events.len(), 1);
    let body: (String, [u8; 16], String) = psio::from_pssz(&events[0].1).unwrap();
    assert_eq!(body, (room(), mention.id.clone(), "alice".into()));
    assert_eq!(
        badges(&b),
        [chat_client_api::RoomBadge {
            room: room(),
            count: 1
        }]
    );
    let b = world.restart(b);
    assert_eq!(unread(&b), 1);
    b.done("room_mute", ("alice".to_owned(), true));
    assert_eq!(unread(&b), 0);
    let hidden = text(&a, "@bob muted").unwrap();
    assert!(live_post(&b, &hidden).is_err());
    b.done("room_mute", ("alice".to_owned(), false));
    b.done("room_seen", (room(),));
    let b = world.restart(b);
    live_post(&b, &mention).unwrap();
    assert!(badges(&b).is_empty());
    assert_eq!(unread(&b), 0);
    assert!(!b.take_events().iter().any(|(n, _)| n == "room_mention"));
}

#[test]
fn follows_are_device_scoped_recheck_membership_and_clear_on_leave() {
    let world = world();
    let a = world.member("alice");
    let b = world.member("bob");
    b.done("room_follow", (room(), true));
    assert_eq!(follows(&b), [room()]);
    assert!(follows(&a).is_empty());
    let b = world.restart(b);
    assert_eq!(follows(&b), [room()]);
    world.chain(|c| c.room_excluded.insert(account("bob")));
    assert!(follows(&b).is_empty());
    assert!(b.try_done("room_follow", (room(), true)).is_err());
    world.chain(|c| c.room_excluded.clear());
    let post = text(&a, "hey @bob.").unwrap();
    live_post(&b, &post).unwrap();
    let reaction = react(&a, &post, 1, vec![]).unwrap();
    assert!(!live_post(&b, &reaction).unwrap().mentioned);
    assert_eq!(unread(&b), 1);
    b.done("room_leave", (room(),));
    world.chain(|c| c.room_excluded.clear());
    assert_eq!(unread(&b), 0);
    assert!(follows(&b).is_empty());
}

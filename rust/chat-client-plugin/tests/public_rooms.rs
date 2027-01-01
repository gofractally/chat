//! Exercise the real dispatcher and binary envelopes without opening Chat.
use chat_client_api::rooms::{Page, LIVE};
use chat_client_plugin::__dispatcher as plugin;
#[path = "common/vault.rs"]
mod vault;
use chat_client_api::statement;
use chat_wire::events::{index::APP_ROOM_CHANGED, AppRoomChanged};
use psibase_client_plugin::{
    envelope::{CANCEL, ERROR, NEXT, OK},
    host::{Action, Query, Update, PQL},
    live::Live,
    rt::{self, testing as broker},
    Envelope,
};
use psio::{from_pssz, to_pssz};

fn init() {
    broker::reset();
    broker::login(plugin, "alice", "chat", vault::CHAIN_ID);
    assert!(
        broker::sent().iter().all(|e| e.request == 0),
        "login must not open subscriptions"
    );
}
fn only(method: &str) -> Envelope {
    let mut sent = broker::sent();
    assert_eq!(
        sent.len(),
        1,
        "{:?}",
        sent.iter().map(|e| &e.method).collect::<Vec<_>>()
    );
    let item = sent.pop().unwrap();
    assert_eq!(item.method, method);
    item
}
fn num(name: &str) -> u64 {
    psibase::AccountNumber::from_exact(name).unwrap().value
}
fn sign_as_chat() {
    let key = only("signing_key");
    let (user, app): (String, String) = from_pssz(&key.body).unwrap();
    assert_eq!((user.as_str(), app.as_str()), ("alice", "chat"));
    broker::reply(plugin, key.request, OK, vault::directory(&key));
    let sign = only("app_sign");
    broker::reply(plugin, sign.request, OK, vault::app_sign("alice", &sign));
}

fn public_body(
    owner: &str,
    author: &str,
    via: &str,
    target: u64,
    nonce: [u8; 16],
    text: &str,
) -> Vec<u8> {
    to_pssz(&(
        num(owner),
        "lobby",
        num(author),
        num(via),
        target,
        nonce,
        text,
    ))
}

// External callers submit the proof made by their own app, never Chat's key.
fn courier_proof(text: &str) -> Vec<u8> {
    let nonce = [7u8; 16];
    let payload = public_body("oply", "alice", "courier", 0, nonce, text);
    let scope = vault::scope("alice", "courier");
    let mut proof = nonce.to_vec();
    proof.extend(vault::VERSION.to_le_bytes());
    proof.extend(vault::sign(
        &scope,
        statement::PUBLIC,
        &vault::digest(&payload),
    ));
    proof
}

fn verify_line(proof: &[u8], owner: &str, via: &str, target: u64, text: &str) {
    assert_eq!(proof.len(), 84);
    let key = vault::key(&vault::scope("alice", via));
    let nonce: [u8; 16] = proof[..16].try_into().unwrap();
    assert_eq!(proof[16..20], vault::VERSION.to_le_bytes());
    let check = |network: u8, owner: &str, author: &str, via: &str, target: u64, text: &str| {
        let body = public_body(owner, author, via, target, nonce, text);
        let mut scope = vault::scope(author, via);
        scope.chain_id = [network; 32];
        psibase_app_keys::verify_for(
            &key,
            &scope,
            statement::PUBLIC,
            &vault::digest(&body),
            &proof[20..],
        )
    };
    assert!(check(0xaa, owner, "alice", via, target, text));
    assert!(!check(0xbb, owner, "alice", via, target, text));
    assert!(!check(0xaa, "market", "alice", via, target, text));
    assert!(!check(0xaa, owner, "bob", via, target, text));
    assert!(!check(0xaa, owner, "alice", "mail", target, text));
    assert!(!check(0xaa, owner, "alice", via, target ^ 1, text));
    assert!(!check(0xaa, owner, "alice", via, target, "Changed"));
}
fn filter(owner: &str, slug: &str) -> Vec<u8> {
    let mut bytes = LIVE.to_vec();
    bytes.extend(to_pssz(&(owner.to_string(), slug.to_string())));
    to_pssz(&(bytes,))
}

#[test]
fn scoped_posts_and_foreign_confirmations() {
    init();
    let args = ("lobby".to_string(), "Hello".to_string());
    broker::request(plugin, "oply", 1, "prepare_room_post", to_pssz(&args));
    let check = only("moderate");
    assert_eq!(check.to, "civility");
    let (_, who, scope, _, outgoing): (String, String, String, String, bool) =
        from_pssz(&check.body).unwrap();
    assert_eq!(who, "alice");
    assert_eq!(scope, "rooms/oply/lobby");
    assert!(outgoing);
    let pass = to_pssz(&(0u8, 0u32, vec![0u8], 1u32, 1u32));
    broker::reply(plugin, check.request, OK, to_pssz(&pass));
    // Oply's own plugin signs. A moderation pass cannot obtain a signature
    // from Chat's app key or post directly through Chat's private view API.
    let prepared = only(OK);
    assert_eq!(prepared.in_reply_to, Some(1));
    assert!(prepared.body.is_empty());
    let post = to_pssz(&("exchange".to_string(), args.0.clone(), args.1.clone()));
    broker::request(plugin, "oply", 3, "post_to_room", post.clone());
    assert_eq!(only(ERROR).in_reply_to, Some(3));
    broker::request(plugin, "chat/view", 2, "post_to_room", post);
    let check = only("moderate");
    broker::reply(plugin, check.request, OK, to_pssz(&pass));
    // submit (no standing grant) sends a cross-app transaction to Home for review.
    sign_as_chat();
    let submit = only("submit");
    let (actions,): (Vec<Action>,) = from_pssz(&submit.body).unwrap();
    assert_eq!(actions.len(), 1);
    assert_eq!(actions[0].method, psibase_client_plugin::method!("postRoomAs"));
    let (owner, room, via, text, proof): (u64, String, u64, String, Vec<u8>) =
        from_pssz(&actions[0].data).unwrap();
    assert_eq!(
        (owner, room, via, text),
        (num("exchange"), args.0, num("chat"), args.1)
    );
    verify_line(&proof, "exchange", "chat", 0, "Hello");
    broker::reply(
        plugin,
        submit.request,
        ERROR,
        to_pssz(&"Declined".to_string()),
    );
    assert_eq!(only(ERROR).in_reply_to, Some(2));
}

#[test]
fn replies_sign_the_full_parent_id_and_displayed_text() {
    init();
    let id = (1u64 << 54) + 3;
    broker::request(
        plugin,
        "chat/view",
        41,
        "reply_to_room",
        to_pssz(&(
            "oply".to_owned(),
            "lobby".to_owned(),
            id,
            "  Café!  ".to_owned(),
        )),
    );
    let check = only("moderate");
    let pass = to_pssz(&(0u8, 0u32, vec![0u8], 1u32, 1u32));
    broker::reply(plugin, check.request, OK, to_pssz(&pass));
    sign_as_chat();
    let submit = only("submit");
    let (actions,): (Vec<Action>,) = from_pssz(&submit.body).unwrap();
    assert_eq!(actions.len(), 1);
    assert_eq!(actions[0].method, psibase_client_plugin::method!("replyRoom"));
    let (owner, room, target, text, proof): (u64, String, u64, String, Vec<u8>) =
        from_pssz(&actions[0].data).unwrap();
    assert_eq!(
        (owner, room.as_str(), target, text.as_str()),
        (num("oply"), "lobby", id, "Café!")
    );
    verify_line(&proof, "oply", "chat", id, "Café!");
    broker::reply(
        plugin,
        submit.request,
        ERROR,
        to_pssz(&"Declined".to_string()),
    );
    assert_eq!(only(ERROR).in_reply_to, Some(41));
}

#[test]
fn only_the_public_feed_and_cancellation() {
    init();
    broker::request(plugin, "oply", 4, "live", filter("oply", "lobby"));
    let sub = only("subscribe");
    let (q,): (Query,) = from_pssz(&sub.body).unwrap();
    assert_eq!(q.content_type, PQL);
    assert!(!q.body.is_empty());
    let answer = to_pssz(&((false, false, Vec::<(u64, u64, u64, u32, String)>::new()),));
    let mut bytes = vec![0];
    bytes.extend((answer.len() as u32).to_le_bytes());
    bytes.extend(answer);
    bytes.extend(to_pssz(&Vec::<u32>::new()));
    broker::reply(
        plugin,
        sub.request,
        NEXT,
        to_pssz(&Update {
            time: None,
            block: 1,
            answer: Some(bytes),
            events: vec![],
        }),
    );
    let item: Live = from_pssz(&only(NEXT).body).unwrap();
    let page: Page = from_pssz(&item.answer).unwrap();
    assert!(!page.exists && page.messages.is_empty());
    let event = |owner, slug: &str| {
        let data = to_pssz(&AppRoomChanged {
            owner,
            room: slug.to_string(),
        });
        let packed = event_wire::pack(&event_wire::Audience::Public, APP_ROOM_CHANGED, &data);
        let mut body = event_wire::unpack(&packed).unwrap().1.to_vec();
        body[2..10].copy_from_slice(&num("chat").to_le_bytes());
        body
    };
    let push = |e| {
        broker::reply(
            plugin,
            sub.request,
            NEXT,
            to_pssz(&Update {
                time: None,
                block: 2,
                answer: None,
                events: vec![e],
            }),
        )
    };
    push(event(num("exchange"), "lobby"));
    assert!(from_pssz::<Live>(&only(NEXT).body).unwrap().followed);
    push(event(num("oply"), "other"));
    assert!(broker::sent().is_empty());
    push(event(num("oply"), "lobby"));
    assert_eq!(
        from_pssz::<(Query,)>(&only("query").body).unwrap().0.body,
        q.body
    );
    assert!(rt::stop_serving(4));
    let cancels = broker::sent();
    assert!(cancels.iter().any(|e| e.method == CANCEL));
    assert_eq!(broker::waits(), 0);
}

#[test]
fn cannot_open_a_private_feed_or_write_through_an_intermediary() {
    init();
    broker::request(plugin, "oply", 1, "live", to_pssz(&(b"CN01bob".to_vec(),)));
    only(ERROR);
    rt::deliver(
        Envelope {
            instance: rt::instance(),
            from: "oply".into(),
            origin: Some("exchange".into()),
            request: 2,
            method: "prepare_room_post".into(),
            body: to_pssz(&("lobby".to_string(), "Hello".to_string())),
            ..Default::default()
        },
        plugin,
    );
    only(ERROR);
    assert_eq!(broker::waits(), 0);
}

// Drive the same callback and redelivery order as the Home broker.
fn forwarded(id: u64, text: &str) {
    under_transaction(id, text, Some(46));
}
fn under_transaction(id: u64, text: &str, transaction: Option<u64>) {
    broker::request(
        plugin,
        "courier",
        id,
        "request_room_post",
        to_pssz(&(
            "oply".to_string(),
            "lobby".to_string(),
            text.to_string(),
            courier_proof(text),
        )),
    );
    let lookup = only("tx_callers");
    from_pssz::<psibase_client_plugin::host::api::args::tx_callers>(&lookup.body).unwrap();
    broker::reply(plugin, lookup.request, OK, to_pssz(&transaction));
}
fn present_post() -> String {
    forwarded(30, "Hello");
    finish_review()
}
fn finish_review() -> String {
    let check = only("moderate");
    let pass = to_pssz(&(0u8, 0u32, vec![0u8], 1u32, 1u32));
    broker::reply(plugin, check.request, OK, to_pssz(&pass));
    let show = only("present");
    let (route, id): (String, String) = from_pssz(&show.body).unwrap();
    assert_eq!(route, "request");
    broker::reply(plugin, show.request, OK, vec![]);
    let refusal = only(ERROR);
    assert!(String::from_utf8_lossy(&refusal.body).contains("needs-user"));
    id
}
fn answer(id: &str, allow: bool) {
    broker::request(
        plugin,
        "chat/view",
        33,
        "decide_room_post",
        to_pssz(&(id.to_string(), allow)),
    );
    let closed = only("dismiss");
    assert_eq!(from_pssz::<(String,)>(&closed.body).unwrap().0, id);
    broker::reply(plugin, closed.request, OK, vec![]);
    only(OK);
}

#[test]
fn requesting_a_post_requires_an_open_transaction() {
    init();
    under_transaction(30, "Hello", None);
    only(ERROR);
    assert_eq!(broker::waits(), 0);
}

#[test]
fn the_same_app_cannot_apply_a_decision_to_another_transaction() {
    init();
    let id = present_post();
    answer(&id, true);
    under_transaction(31, "Hello", Some(47));
    // A different transaction starts a new review, even with the same proof.
    let other = finish_review();
    assert_ne!(id, other);
    answer(&other, false);
    under_transaction(31, "Hello", Some(47));
    only(ERROR);
    forwarded(30, "Hello");
    let add = only("tx_add_allowed");
    let (tx, _, _): (u64, Vec<Action>, u8) = from_pssz(&add.body).unwrap();
    assert_eq!(tx, 46);
    broker::reply(plugin, add.request, OK, vec![]);
    only(OK);
    assert_eq!(broker::waits(), 0);
}

#[test]
fn review_is_private_and_decline_adds_nothing() {
    init();
    let id = present_post();
    broker::request(
        plugin,
        "courier",
        31,
        "room_request",
        to_pssz(&(id.clone(),)),
    );
    only(ERROR);
    broker::request(
        plugin,
        "courier",
        32,
        "decide_room_post",
        to_pssz(&(id.clone(), true)),
    );
    only(ERROR);
    broker::request(
        plugin,
        "chat/view",
        34,
        "room_request",
        to_pssz(&(id.clone(),)),
    );
    let post = from_pssz::<chat_client_api::rooms::RoomRequest>(&only(OK).body).unwrap();
    assert_eq!(
        (
            post.user.as_str(),
            post.app.as_str(),
            post.owner.as_str(),
            post.room.as_str(),
            post.text.as_str()
        ),
        ("alice", "courier", "oply", "lobby", "Hello")
    );
    answer(&id, false);
    forwarded(30, "Hello");
    let refusal = only(ERROR);
    assert!(String::from_utf8_lossy(&refusal.body).contains("declined"));
    assert_eq!(broker::waits(), 0);
}

#[test]
fn a_single_approval_is_bound_to_the_exact_public_post() {
    init();
    let id = present_post();
    answer(&id, true);
    broker::request(
        plugin,
        "chat/view",
        36,
        "decide_room_post",
        to_pssz(&(id, true)),
    );
    only(ERROR);
    forwarded(37, "Other text");
    only(ERROR);
    forwarded(30, "Hello");
    let add = only("tx_add_allowed");
    let (tx, actions, how): (u64, Vec<Action>, u8) = from_pssz(&add.body).unwrap();
    assert_eq!(tx, 46);
    assert_eq!(how, psibase_client_plugin::host::Allowed::Once as u8);
    assert_eq!(actions.len(), 1);
    assert_eq!(actions[0].method, psibase_client_plugin::method!("postRoomAs"));
    let (owner, room, via, text, proof): (u64, String, u64, String, Vec<u8>) =
        from_pssz(&actions[0].data).unwrap();
    assert_eq!(
        (owner, room, via, text),
        (num("oply"), "lobby".into(), num("courier"), "Hello".into())
    );
    assert_eq!(proof, courier_proof("Hello"));
    verify_line(&proof, "oply", "courier", 0, "Hello");
    broker::reply(plugin, add.request, OK, vec![]);
    only(OK);
    let again = present_post();
    answer(&again, false);
    forwarded(30, "Hello");
    only(ERROR);
    assert_eq!(broker::waits(), 0);
}

#[test]
fn expired_or_switched_requests_cannot_be_decided() {
    init();
    broker::set_now(1);
    let id = present_post();
    broker::set_now(120_002);
    broker::request(
        plugin,
        "chat/view",
        38,
        "decide_room_post",
        to_pssz(&(id, true)),
    );
    only(ERROR);
    let other = present_post();
    broker::login(plugin, "bob", "chat", vault::CHAIN_ID);
    assert!(broker::sent().iter().all(|e| e.request == 0));
    broker::request(
        plugin,
        "chat/view",
        39,
        "decide_room_post",
        to_pssz(&(other, true)),
    );
    only(ERROR);
    assert_eq!(broker::waits(), 0);
}

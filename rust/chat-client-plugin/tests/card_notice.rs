mod common;
use chat_client_plugin::__dispatcher as plugin;
use common::{Peer, World, VIEW};
use psibase_client_plugin::{envelope::NEXT, live::Live, rt::testing as broker};
use psio::{from_pssz, to_pssz};
type Notice = (bool, String, String, String, u32, u64);
fn watch(me: &Peer) -> u64 {
    let id = me.on(|h| h.open("chat", VIEW, b"CN01bob".to_vec()));
    assert_eq!(item(me, id), Notice::default());
    id
}
fn item(me: &Peer, id: u64) -> Notice {
    me.on(move |h| {
        let out = h.items(id);
        assert_eq!(out.len(), 1, "ended {:?}", h.ended.get(&id));
        from_pssz(&out[0].answer).unwrap()
    })
}
fn push(me: &Peer, name: &'static str, permitted: bool, block: u32) {
    me.on(move |h| {
        let grant = if permitted {
            profiles_client_api::live::state::GRANTED
        } else {
            profiles_client_api::live::state::DECLINED
        };
        let row = (
            "bob".to_string(),
            name.to_string(),
            "Bio".to_string(),
            "/avatar/bob".to_string(),
            1u32,
        );
        let data = to_pssz(&(Some((grant.to_string(),)), Some(vec![Some(row)])));
        let mut answer = vec![0];
        answer.extend_from_slice(&(data.len() as u32).to_le_bytes());
        answer.extend_from_slice(&data);
        answer.extend_from_slice(&to_pssz(&Vec::<u32>::new()));
        assert_ne!(h.profile_watch, 0);
        broker::reply(
            plugin,
            h.profile_watch,
            NEXT,
            to_pssz(&Live {
                block,
                pending: false,
                followed: true,
                answer,
            }),
        );
    });
}
fn ack(me: &Peer, revision: u64, keep: bool) -> bool {
    let request = to_pssz(&("bob".to_string(), revision, keep));
    let answer: Vec<u8> = me.call("ack_card_change", (request,));
    from_pssz(&answer).unwrap()
}
#[test]
fn authorized_public_edits_and_persistent_ack() {
    let w = World::new();
    let me = w.member("alice");
    let _them = w.member("bob");
    me.on(|h| {
        let q = h.open("chat", VIEW, b"CN01bob".to_vec());
        assert!(h.ended.contains_key(&q));
        assert_eq!(h.profile_watch, 0);
    });
    me.open_dm("bob");
    me.on(|h| {
        let q = h.open("profiles", "profiles/view", b"CN01bob".to_vec());
        assert!(h.ended.contains_key(&q));
        assert_eq!(h.profile_watch, 0);
    });
    let tx = me.transactions();
    let id = watch(&me);
    push(&me, "Bob", true, 3);
    let first = item(&me, id);
    assert!(!first.0);
    assert_eq!(first.1, "Bob");
    assert_ne!(first.5, 0);
    push(&me, "Robert", true, 4);
    let pending = item(&me, id);
    assert!(pending.0);
    assert_eq!(pending.1, "Robert");
    assert_ne!(pending.5, first.5);
    assert!(!ack(&me, first.5, true));
    assert!(!ack(&me, pending.5, false));
    push(&me, "Robert", false, 5);
    assert_eq!(item(&me, id), Notice::default());
    push(&me, "Robert", true, 5);
    assert_eq!(item(&me, id), pending);
    assert!(ack(&me, pending.5, true));
    assert!(!item(&me, id).0);
    assert_eq!(tx, me.transactions());
    me.on(move |h| h.withdraw(id));
    let me = w.restart(me);
    let id = watch(&me);
    push(&me, "Robert", true, 6);
    let reopened = item(&me, id);
    assert!(!reopened.0);
    assert_eq!(reopened.5, pending.5);
    push(&me, "Bobby", true, 7);
    assert!(item(&me, id).0);
}

//! Cross-device replay through only the account's shared tables. The actual
//! Supervisor link is exercised separately in tests/devices.users.json.
mod common;

use chat_client_api::OutAttachment;
use chat_client_plugin::store::History;
use chat_core::schema::{self, Carrier, ChatWire};
use chat_core::store::{open_row, seal_row};
use chat_core::Identity;
use common::*;
use psibase_client_plugin::{store::Store, Row};
use psio::{PsszPack, PsszUnpack};

fn shared(source: &Peer) -> Store {
    source.on(|host| {
        let mut copy = host.store.clone();
        copy.tables.retain(|name, _| name.starts_with("shared/v1/"));
        copy
    })
}

#[test]
fn only_sealed_rows_cross_and_a_reopen_skips_old_attachments() {
    let world = World::new();
    let mac = world.member("alice");
    let notes = mac.open_dm("alice");
    let data = vec![0x47u8; 96 * 1024];
    let attachment = OutAttachment {
        name: "private.bin".into(),
        mime: "application/octet-stream".into(),
        bytes: data.clone(),
    };
    let id: [u8; 16] = mac.call(
        "send_text",
        (
            notes.clone(),
            "secret note".to_string(),
            None::<[u8; 16]>,
            vec![attachment],
        ),
    );
    let rows = shared(&mac);
    assert_eq!(rows.len(History::NAME), 1);
    for table in rows.tables.values() {
        for bytes in table.values() {
            for plain in [&b"secret note"[..], &b"private.bin"[..], &data[..64]] {
                assert!(!bytes.windows(plain.len()).any(|window| window == plain));
            }
        }
    }
    // Even a misrouted table is useless to a different identity.
    let stranger = Peer::start(&world.chain, "carol", rows.clone());
    stranger.unlock();
    assert!(stranger.convs().is_empty());

    let phone = Peer::start(&world.chain, "alice", rows);
    assert!(phone.unlock().published);
    assert_eq!(phone.texts(&notes), ["secret note"]);
    assert_eq!(
        phone.call::<_, Vec<u8>>("attachment", (notes.clone(), id, 0u32)),
        data
    );
    assert!(phone.on(|host| host.published.is_empty()));
    assert_eq!(phone.status().pending, 0);

    let phone = world.restart(phone);
    assert_eq!(phone.texts(&notes), ["secret note"]);
    assert!(phone.on(|host| host.reads.iter().all(|(table, _)| table != History::NAME)));
}

#[test]
fn a_missing_packet_never_hides_later_messages_or_advances_the_cursor_past_it() {
    let world = World::new();
    let mac = world.member("alice");
    let notes = mac.open_dm("alice");
    mac.send(&notes, "first");
    mac.send(&notes, "second");
    mac.send(&notes, "third");
    let mut rows = shared(&mac);
    let key = mac.on(|h| {
        h.published
            .iter()
            .find(|w| w.table == History::NAME)
            .unwrap()
            .key
            .clone()
    });
    let missing = rows
        .tables
        .get_mut(History::NAME)
        .unwrap()
        .remove(&key)
        .unwrap();
    let phone = Peer::start(&world.chain, "alice", rows);
    assert!(phone.unlock().published);
    assert_eq!(phone.texts(&notes), ["second", "third"]);
    let mut rows = phone.stop();
    rows.tables
        .get_mut(History::NAME)
        .unwrap()
        .insert(key, missing);
    let phone = Peer::start(&world.chain, "alice", rows);
    assert!(phone.unlock().published);
    assert_eq!(phone.texts(&notes), ["first", "second", "third"]);
    assert_eq!(
        phone.on(|h| h
            .reads
            .iter()
            .filter(|(table, _)| table == History::NAME)
            .count()),
        1
    );
}

#[derive(PsszPack, PsszUnpack)]
struct Packet {
    env: [u8; 24],
    #[psio(max = 262208)]
    bytes: Vec<u8>,
}

#[test]
fn the_storage_seal_cannot_substitute_for_bobs_signature() {
    let world = World::new();
    let mac = world.member("alice");
    let bob = world.member("bob");
    let conv = mac.open_dm("bob");
    bob.open_dm("alice");
    bob.send(&conv, "from Bob");
    world.settle(&[&bob, &mac]);
    assert_eq!(mac.texts(&conv), ["from Bob"]);
    assert!(world.chain(|c| c.inbox("alice").is_empty()));
    let mut rows = shared(&mac);
    let id = Identity::from_seed(
        &seed("alice").try_into().unwrap(),
        &psio::hex::from_hex(CHAIN_ID).unwrap(),
    );
    let stored = rows
        .tables
        .get_mut(History::NAME)
        .unwrap()
        .values_mut()
        .next()
        .unwrap();
    let mut row: History = psio::from_pssz(stored).unwrap();
    let plain = open_row(id.store_key(), History::NAME, &row.key, &row.value).unwrap();
    let mut packet: Packet = psio::from_pssz(&plain).unwrap();
    let (ChatWire::Mail(mut mail), _) = schema::open(Carrier::Parts, &packet.bytes).unwrap() else {
        panic!()
    };
    mail.sig[0] ^= 1;
    packet.bytes = schema::pack(&ChatWire::Mail(mail)).unwrap();
    row.value = seal_row(
        id.store_key(),
        History::NAME,
        &row.key,
        &psio::to_pssz(&packet),
        &[92; 12],
    )
    .unwrap();
    *stored = psio::to_pssz(&row);
    let phone = Peer::start(&world.chain, "alice", rows);
    assert!(phone.unlock().published);
    assert!(phone.convs().is_empty());
    assert_eq!(phone.status().pending, 0);
}

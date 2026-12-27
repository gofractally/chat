use super::common;
use chat_core::state::{compare, StateMap};
use chat_core::store::{open_row, seal_row, StoreError};
use chat_core::wire::{
    self, Entry, DraftText, MessageKey, Reacted, ReactionKey, ReceiptKey, StateKey, StateValue,
};
use common::*;
use std::cmp::Ordering;

fn entry(key: &StateKey, value: StateValue, lamport: u64, device: u8) -> Entry {
    Entry { key: key.clone(), value, lamport, device: [device; 16] }
}

fn draft(value: &str) -> StateValue {
    StateValue::Draft(DraftText { text: value.to_owned() })
}

fn key(id: u8) -> StateKey {
    StateKey::Draft([id; 16])
}

/// Entries that conflict in every way: the same key at different stamps,
/// the same lamport on two devices, a tombstone older and newer than a
/// value, and one stamp used twice with different content.
fn conflicting() -> Vec<Entry> {
    vec![
        entry(&key(1), draft("1"), 1, 1),
        entry(&key(1), draft("2"), 2, 2),
        entry(&key(1), draft("3"), 2, 1),
        entry(&key(2), draft("hello"), 3, 1),
        entry(&key(2), StateValue::Deleted, 4, 2),
        entry(&key(3), StateValue::Deleted, 5, 1),
        entry(&key(3), draft("x"), 6, 3),
        entry(&key(4), draft("p"), 7, 1),
        entry(&key(4), draft("q"), 7, 1),
        entry(&key(4), StateValue::Deleted, 7, 1),
    ]
}

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn shuffle<T>(&mut self, v: &mut [T]) {
        for i in (1..v.len()).rev() {
            v.swap(i, (self.next() % (i as u64 + 1)) as usize);
        }
    }
}

fn merged(lists: &[&[Entry]]) -> StateMap {
    let mut m = StateMap::new([9; 16]);
    for l in lists {
        m.merge(l);
    }
    m
}

#[test]
fn merge_gives_the_same_map_for_every_order_of_arrival() {
    let all = conflicting();
    let expected = merged(&[&all]);
    assert_eq!(
        expected.get(&key(1)),
        Some(&draft("2")),
        "lamport 2 on device 2 is the last writer"
    );
    assert_eq!(expected.get(&key(2)), None, "the later tombstone wins");
    assert_eq!(
        expected.get(&key(3)),
        Some(&draft("x")),
        "a later value wins over a tombstone"
    );
    assert_eq!(expected.len(), 4);
    let mut rng = Rng(0x9E3779B97F4A7C15);
    for _ in 0..500 {
        let mut order = all.clone();
        rng.shuffle(&mut order);
        // One at a time, and with some delivered twice.
        let mut m = StateMap::new([9; 16]);
        for e in &order {
            m.merge(std::slice::from_ref(e));
            if rng.next() % 3 == 0 {
                m.merge(std::slice::from_ref(
                    &order[(rng.next() % order.len() as u64) as usize],
                ));
            }
        }
        assert_eq!(m.snapshot(), expected.snapshot());
        assert_eq!(
            m.entries().collect::<Vec<_>>(),
            expected.entries().collect::<Vec<_>>()
        );
    }
}

#[test]
fn merge_is_commutative_associative_and_idempotent_over_maps() {
    let all = conflicting();
    let mut rng = Rng(42);
    for _ in 0..200 {
        // Three devices, each holding a random part of the entries.
        let mut pick = || -> Vec<Entry> {
            all.iter()
                .filter(|_| rng.next() % 2 == 0)
                .cloned()
                .collect()
        };
        let (a, b, c) = (pick(), pick(), pick());
        let snapshot = |m: &StateMap| m.entries().cloned().collect::<Vec<_>>();
        let (ma, mb, mc) = (
            snapshot(&merged(&[&a])),
            snapshot(&merged(&[&b])),
            snapshot(&merged(&[&c])),
        );
        // Commutative.
        assert_eq!(
            merged(&[&ma, &mb]).snapshot(),
            merged(&[&mb, &ma]).snapshot()
        );
        // Associative: (a + b) + c = a + (b + c).
        let ab = snapshot(&merged(&[&ma, &mb]));
        let bc = snapshot(&merged(&[&mb, &mc]));
        assert_eq!(
            merged(&[&ab, &mc]).snapshot(),
            merged(&[&ma, &bc]).snapshot()
        );
        // Idempotent: merging what is already there changes nothing.
        let mut m = merged(&[&ma, &mb]);
        let before = m.clone();
        assert!(m.merge(&ab).is_empty());
        assert!(m.merge(&ma).is_empty());
        assert_eq!(m, before);
    }
}

#[test]
fn set_and_delete_stamp_with_a_clock_that_passes_everything_seen() {
    let mut phone = StateMap::new([1; 16]);
    let mut laptop = StateMap::new([2; 16]);
    let e1 = phone.set(&key(1), draft("10")).unwrap();
    assert_eq!((e1.lamport, e1.device), (1, [1; 16]));
    assert_eq!(laptop.merge(&[e1.clone()]), vec![e1.clone()]);
    assert_eq!(laptop.clock(), 1);
    // The laptop writes after having seen it: its stamp is later, it wins everywhere.
    let e2 = laptop.set(&key(1), draft("20")).unwrap();
    assert_eq!(e2.lamport, 2);
    phone.merge(&[e2.clone()]);
    assert_eq!(phone.get(&key(1)), Some(&draft("20")));
    // An old entry arriving again changes nothing.
    assert!(phone.merge(&[e1.clone()]).is_empty());
    // Both write without seeing each other: the same lamport, the device decides, on both.
    let p = phone.set(&key(5), draft("from phone")).unwrap();
    let l = laptop.set(&key(5), draft("from laptop")).unwrap();
    assert_eq!(p.lamport, l.lamport);
    assert_eq!(compare(&p, &l), Ordering::Less);
    phone.merge(&[l.clone()]);
    laptop.merge(&[p.clone()]);
    assert_eq!(phone.get(&key(5)), Some(&draft("from laptop")));
    assert_eq!(phone.snapshot(), laptop.snapshot());
}

#[test]
fn a_delete_leaves_a_tombstone_that_wins_over_older_values_and_loses_to_newer() {
    let mut phone = StateMap::new([1; 16]);
    let mut laptop = StateMap::new([2; 16]);
    let set = phone.set(&key(6), draft("1")).unwrap();
    laptop.merge(&[set.clone()]);
    let del = laptop.delete(&key(6)).unwrap();
    assert_eq!(del.value, StateValue::Deleted);
    assert_eq!(laptop.get(&key(6)), None);
    assert_eq!(laptop.len(), 1, "the tombstone is kept");
    // The phone gets the delete, then the old value again (a third device was offline).
    phone.merge(&[del.clone()]);
    assert_eq!(phone.get(&key(6)), None);
    assert!(phone.merge(&[set.clone()]).is_empty());
    assert_eq!(phone.get(&key(6)), None);
    // A device that only ever saw the value, then the tombstone.
    let mut tablet = StateMap::new([3; 16]);
    tablet.merge(&[set]);
    tablet.merge(&[del.clone()]);
    assert_eq!(tablet.snapshot(), phone.snapshot());
    // Setting it again later brings it back.
    let again = phone.set(&key(6), draft("2")).unwrap();
    assert!(again.lamport > del.lamport);
    laptop.merge(&[again]);
    assert_eq!(laptop.get(&key(6)), Some(&draft("2")));
    // A malformed value cannot resurrect a tombstone.
    let mut odd = del.clone();
    odd.value = StateValue::Flag;
    assert!(tablet.merge(&[odd]).is_empty());
}

#[test]
fn entries_that_are_not_well_formed_are_skipped_and_digests_find_entries() {
    let mut m = StateMap::new([1; 16]);
    assert!(
        m.merge(&[entry(&key(7), draft("v"), 0, 1)]).is_empty(),
        "lamport 0"
    );
    assert!(
        m.merge(&[entry(&key(7), draft("v"), u64::MAX, 1)]).is_empty(),
        "a stamp that would stop the clock"
    );
    let oversized = StateKey::React(ReactionKey {
        emoji: "x".repeat(wire::MAX_EMOJI + 1),
        ..Default::default()
    });
    assert!(m.merge(&[entry(&oversized, StateValue::Deleted, 1, 1)]).is_empty());
    assert!(m.merge(&[entry(&key(1), draft(&"v".repeat(wire::MAX_TEXT + 1)), 1, 1)]).is_empty());
    assert!(m.merge(&[entry(&key(1), StateValue::Time(1), 800, 1)]).is_empty());
    assert!(m.is_empty());
    assert_eq!(m.delete(&oversized), None);
    assert_eq!(m.clock(), 0);

    let e = m.set(&key(8), draft("1")).unwrap();
    assert_eq!(m.entry_of(&key(8)), Some(&e));
    let e2 = m.set(&key(8), draft("2")).unwrap();
    assert_eq!(m.entry_of(&key(8)), Some(&e2));
    let stored = wire::pack(&e2).unwrap();
    assert_eq!(wire::unpack::<Entry>(&stored).unwrap(), e2);
}

#[test]
fn a_row_opens_only_under_its_table_its_key_and_its_store_key() {
    let alice = who(1);
    let key = alice.id.store_key();
    let row = seal_row(key, "messages", b"conv1/0", b"the chunk", &[7; 12]).unwrap();
    assert_eq!(
        open_row(key, "messages", b"conv1/0", &row),
        Ok(b"the chunk".to_vec())
    );
    assert_eq!(
        open_row(key, "state", b"conv1/0", &row),
        Err(StoreError::Tampered)
    );
    assert_eq!(
        open_row(key, "messages", b"conv1/1", &row),
        Err(StoreError::Tampered)
    );
    // The boundary between table and key is part of the place.
    assert_eq!(
        open_row(key, "messagesc", b"onv1/0", &row),
        Err(StoreError::Tampered)
    );
    assert_eq!(
        open_row(key, "message", b"sconv1/0", &row),
        Err(StoreError::Tampered)
    );
    assert_eq!(
        open_row(who(2).id.store_key(), "messages", b"conv1/0", &row),
        Err(StoreError::Tampered)
    );
    for i in 0..row.len() {
        let mut bad = row.clone();
        bad[i] ^= 1;
        assert!(
            open_row(key, "messages", b"conv1/0", &bad).is_err(),
            "byte {i}"
        );
    }
    assert_eq!(
        open_row(key, "messages", b"conv1/0", &[]),
        Err(StoreError::Tampered)
    );
    // The plaintext is not in the row; another nonce gives another row.
    assert!(!row.windows(9).any(|w| w == b"the chunk"));
    assert_ne!(
        seal_row(key, "messages", b"conv1/0", b"the chunk", &[8; 12]).unwrap(),
        row
    );
    // An empty value is a row too.
    let empty = seal_row(key, "t", b"", b"", &[1; 12]).unwrap();
    assert_eq!(open_row(key, "t", b"", &empty), Ok(vec![]));
    // Bounds.
    assert_eq!(
        seal_row(key, &"t".repeat(65), b"k", b"v", &[1; 12]),
        Err(StoreError::TooLarge)
    );
    assert_eq!(
        seal_row(key, "t", &[0; 1025], b"v", &[1; 12]),
        Err(StoreError::TooLarge)
    );
    assert_eq!(
        seal_row(key, "t", b"k", &vec![0; 1024 * 1024], &[1; 12]),
        Err(StoreError::TooLarge)
    );
}


const TARGET: MessageKey = MessageKey { conv: [0xab;16], message: [0xcd;16] };

#[test]
fn observations_keep_the_earliest_valid_time_in_every_arrival_order() {
    let receipt = ReceiptKey { target: TARGET, account: 27 };
    for key in [
        StateKey::Seen(TARGET), StateKey::Arrived(TARGET),
        StateKey::Got(receipt), StateKey::ReadBy(receipt)
    ] {
        let all = [
            entry(&key, StateValue::Time(5000), 3, 1),
            entry(&key, StateValue::Time(1000), 9, 2),
            entry(&key, StateValue::Time(400), 1, 3),
            entry(&key, StateValue::Deleted, 50, 1),
            entry(&key, draft("malformed"), 60, 1),
        ];
        let mut rng = Rng(7);
        for _ in 0..50 {
            let mut order = all.to_vec();
            rng.shuffle(&mut order);
            let map = merged(&[&order]);
            assert_eq!(map.time(&key), Some(400));
            assert_eq!(map.clock(), 50);
        }
        let mut map = merged(&[&all[..2]]);
        assert_eq!(map.set(&key, StateValue::Time(6000)).unwrap(), all[1]);
        map.set(&key, StateValue::Time(10)).unwrap();
        assert_eq!(map.time(&key), Some(10));
        // Shared devices can interleave state kinds without changing merge rules.
        let newer = entry(&StateKey::Draft(TARGET.conv), draft("two"), 2, 2);
        let older = entry(&StateKey::Draft(TARGET.conv), draft("one"), 1, 1);
        let left = merged(&[&all[..2], &[older.clone(),newer.clone()]]);
        let right = merged(&[&[newer,older], &all[..2]]);
        assert_eq!(left.snapshot(),right.snapshot());
        assert_eq!(left.time(&key), Some(1000));
        assert_eq!(left.get(&StateKey::Draft(TARGET.conv)), Some(&draft("two")));
    }
    let safety = StateKey::Safety(TARGET.conv);
    // A safety acknowledgement is an ordinary Lamport-ordered change.
    let map = merged(&[&[entry(&safety, StateValue::Time(1),1,1), entry(&safety, StateValue::Time(9),2,1)]]);
    assert_eq!(map.time(&safety), Some(9));
}

fn reaction(target: MessageKey, by: u64, emoji: &str) -> StateKey {
    StateKey::React(ReactionKey { target, by, emoji: emoji.to_string() })
}

fn said(at_ms: u64, on: bool) -> StateValue {
    StateValue::Reaction(Reacted { at_ms, on })
}

#[test]
fn the_latest_reaction_holds_across_devices_and_late_replays() {
    let key = reaction(TARGET, 5, "👍");
    let all = [
        entry(&key, said(1000, true), 50, 2),
        entry(&key, said(2000, false), 3, 1),
        entry(&key, StateValue::Deleted, 99, 3),
        entry(&key, StateValue::Flag, 98, 3),
        entry(&key, said(1000, true), 60, 4),
    ];
    let mut rng = Rng(11);
    for _ in 0..50 {
        let mut order = all.to_vec();
        rng.shuffle(&mut order);
        let mut map = merged(&[&order]);
        assert_eq!(map.said(&key), Some(Reacted { at_ms:2000, on:false }));
        assert_eq!(map.set(&key, said(1500,true)).unwrap(), all[1]);
        map.set(&key, said(2001,true)).unwrap();
        assert_eq!(map.said(&key), Some(Reacted { at_ms:2001, on:true }));
    }
    assert_eq!(merged(&[&all[..2], &all[2..]]).snapshot(), merged(&[&all[2..], &all[..2]]).snapshot());
}

#[test]
fn reaction_range_is_bounded_by_both_ids() {
    let mut map = StateMap::new([3;16]);
    for target in [TARGET, MessageKey { conv: [0;16], ..TARGET }, MessageKey { message: [0xff;16], ..TARGET }] {
        for by in [3,2] {
            map.set(&reaction(target,by,"👍"), said(1,true)).unwrap();
        }
    }
    let found = map.reactions(TARGET).map(|(k,_)| k.by).collect::<Vec<_>>();
    assert_eq!(found, [2,3]);
    assert_eq!(map.reactions(MessageKey::default()).count(), 0);
}

#[test]
fn binary_state_keys_are_unambiguous_and_fit_their_bounds() {
    let longest = reaction(TARGET, u64::MAX, &"e".repeat(wire::MAX_EMOJI));
    let keys = [
        StateKey::Draft(TARGET.conv), StateKey::Accept(TARGET.conv), StateKey::Block(TARGET.conv),
        StateKey::Seen(TARGET), StateKey::Delete(TARGET), StateKey::Arrived(TARGET), longest,
    ];
    let mut unique = std::collections::BTreeSet::new();
    for key in keys {
        let bytes = psio::to_pssz(&key);
        assert!(bytes.windows(16).any(|part| part == TARGET.conv));
        assert!(bytes.len() <= wire::MAX_STATE_KEY);
        assert_eq!(psio::from_pssz::<StateKey>(&bytes).unwrap(), key);
        assert!(unique.insert(bytes));
    }
    let largest = entry(&key(1), draft(&"d".repeat(wire::MAX_TEXT)), 1, 2);
    let packed = wire::pack(&largest).unwrap();
    assert_eq!(wire::unpack::<Entry>(&packed).unwrap(), largest);
}

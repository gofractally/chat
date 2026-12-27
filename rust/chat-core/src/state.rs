//! State replicated between devices. Ordinary fields use the largest
//! (Lamport counter, device id) stamp. Read, delivery and arrival times
//! use the earliest observation. A reaction uses its author's latest time.
//! Each rule is a total order, so merging is commutative, associative and
//! idempotent even under replays. A deletion retains its stamp.

use crate::keys::digest;
use crate::wire::{self, Entry, MessageKey, Reacted, ReactionKey, StateKey, StateValue};
use crate::Id;
use std::cmp::Ordering;
use std::collections::BTreeMap;

pub const DOMAIN_STATE: &[u8] = b"psibase chat/1/state";

/// The total order on the entries of one key: for a key of a class, what
/// its value says first (the earlier time, the later saying); then the
/// stamp (lamport, then device), then the content (which only matters if a
/// broken device uses a stamp twice).
pub fn compare(a: &Entry, b: &Entry) -> Ordering {
    (rank(a), a.lamport, &a.device, a.value == StateValue::Deleted)
        .cmp(&(rank(b), b.lamport, &b.device, b.value == StateValue::Deleted))
        .then_with(|| if a.value == b.value {
            Ordering::Equal
        } else {
            // Only conflicting reuse of a writer stamp needs a content tie-break.
            match (&a.value, &b.value) {
                (StateValue::Draft(a), StateValue::Draft(b)) => a.text.cmp(&b.text),
                _ => psio::to_pssz(&a.value).cmp(&psio::to_pssz(&b.value)),
            }
        })
}

fn rank(entry: &Entry) -> u64 {
    match (&entry.key, &entry.value) {
        (key, StateValue::Time(at)) if is_earliest(key) => u64::MAX - (*at).min(u64::MAX - 1),
        (StateKey::React(_), StateValue::Reaction(said)) => said.at_ms.saturating_add(1),
        _ => 0,
    }
}

pub fn is_earliest(key: &StateKey) -> bool {
    matches!(key, StateKey::Seen(_) | StateKey::Got(_) | StateKey::ReadBy(_) | StateKey::Arrived(_))
}

pub fn is_latest(key: &StateKey) -> bool {
    matches!(key, StateKey::React(_))
}

pub fn time_of(entry: &Entry) -> Option<u64> {
    match entry.value { StateValue::Time(at) => Some(at), _ => None }
}

pub fn reacted(entry: &Entry) -> Option<Reacted> {
    match entry.value { StateValue::Reaction(said) => Some(said), _ => None }
}

/// Validate both incoming and locally generated entries before they reach
/// the merge clock. A malformed value must never suppress a valid one.
pub fn check(entry: &Entry) -> Option<Entry> {
    use StateKey::*;
    if entry.lamport == 0 || entry.lamport == u64::MAX { return None; }
    if let React(key) = &entry.key {
        if key.emoji.is_empty() || key.emoji.len() > wire::MAX_EMOJI { return None; }
    }
    let valid = match (&entry.key, &entry.value) {
        (_, StateValue::Deleted) => true,
        (Accept(_) | Block(_) | Delete(_), StateValue::Flag) => true,
        (Draft(_), StateValue::Draft(draft)) => draft.text.len() <= wire::MAX_TEXT,
        (Knock(to), StateValue::Knock(signed)) => *to == signed.to,
        (React(_), StateValue::Reaction(_)) => true,
        (key, StateValue::Time(_)) => is_earliest(key) || matches!(key, Safety(_)),
        _ => false,
    };
    valid.then(|| entry.clone())
}

/// The snapshot digest of an entry: the first 16 bytes of
/// SHA-256("psibase chat/1/state" | pssz(Entry)). For an entry `check` passed;
/// panics for one over its wire bounds.
pub fn entry_digest(entry: &Entry) -> Id {
    let hash = digest(
        DOMAIN_STATE,
        &wire::pack(entry).expect("a checked entry is within its bounds"),
    );
    let mut out = [0u8; 16];
    out.copy_from_slice(&hash[..16]);
    out
}

/// The pure merge of two entries of one key.
pub fn merge_entry<'a>(current: Option<&'a Entry>, incoming: &'a Entry) -> &'a Entry {
    match current {
        Some(current) if compare(incoming, current) != Ordering::Greater => current,
        _ => incoming,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StateMap {
    device: Id,
    clock: u64,
    map: BTreeMap<StateKey, Entry>,
}

impl StateMap {
    /// `device`: the stable id of this device, the tie-breaker in stamps.
    pub fn new(device: Id) -> StateMap {
        StateMap {
            device,
            clock: 0,
            map: BTreeMap::new(),
        }
    }

    /// The lamport clock: the highest stamp seen or made.
    pub fn clock(&self) -> u64 {
        self.clock
    }

    /// The live value: none when absent or deleted.
    pub fn get(&self, key: &StateKey) -> Option<&StateValue> {
        self.map
            .get(key)
            .map(|e| &e.value)
            .filter(|value| **value != StateValue::Deleted)
    }

    /// Every entry, tombstones included, by key.
    pub fn entries(&self) -> impl Iterator<Item = &Entry> {
        self.map.values()
    }

    pub fn len(&self) -> usize {
        self.map.len()
    }
    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    /// Sets a value here. Returns the entry to push to the other devices;
    /// none if the key or the value is over its bound.
    pub fn set(&mut self, key: &StateKey, value: StateValue) -> Option<Entry> {
        self.write(Entry {
            key: key.clone(),
            value,
            lamport: 0,
            device: self.device,
        })
    }

    /// Deletes here, leaving a tombstone.
    pub fn delete(&mut self, key: &StateKey) -> Option<Entry> {
        self.write(Entry {
            key: key.clone(),
            value: StateValue::Deleted,
            lamport: 0,
            device: self.device,
        })
    }

    /// (For a key of a class the entry that HOLDS is returned: the earlier
    /// time, or the later saying, if this map had one already.)
    fn write(&mut self, mut entry: Entry) -> Option<Entry> {
        entry.lamport = self.clock.checked_add(1)?;
        let entry = check(&entry)?;
        self.merge(std::slice::from_ref(&entry));
        self.map.get(&entry.key).cloned()
    }

    /// The entry of a key as it is, a tombstone included.
    pub fn entry_of(&self, key: &StateKey) -> Option<&Entry> {
        self.map.get(key)
    }

    /// The time an first-observation key holds: when it first happened, on any device.
    pub fn time(&self, key: &StateKey) -> Option<u64> {
        self.map.get(key).and_then(time_of)
    }

    /// What a reaction key holds: what was last said.
    pub fn said(&self, key: &StateKey) -> Option<Reacted> {
        self.map.get(key).and_then(reacted)
    }

    /// Seek to this message and visit just its contiguous reaction keys.
    pub fn reactions(&self, target: MessageKey) -> impl Iterator<Item = (&ReactionKey, Reacted)> {
        let first = StateKey::React(ReactionKey { target, ..Default::default() });
        self.map.range(first..)
            .take_while(move |(key, _)| matches!(key, StateKey::React(key) if key.target == target))
            .filter_map(|(key, entry)| match key {
                StateKey::React(key) => Some((key, reacted(entry)?)),
                _ => None,
            })
    }

    /// Merges entries from anywhere (another device, the disk). Returns
    /// those that changed this map: what to write to the store. An entry
    /// that is not well formed is skipped.
    pub fn merge(&mut self, entries: &[Entry]) -> Vec<Entry> {
        let mut changed = Vec::new();
        for entry in entries {
            let Some(entry) = check(entry) else { continue };
            self.clock = self.clock.max(entry.lamport);
            let current = self.map.get(&entry.key);
            if let Some(current) = current {
                if compare(&entry, current) != Ordering::Greater {
                    continue;
                }
            }
            self.map.insert(entry.key.clone(), entry.clone());
            changed.push(entry);
        }
        changed
    }

    /// Equal on two devices exactly when their state is the same: the
    /// SHA-256 of the digests in order.
    pub fn snapshot(&self) -> [u8; 32] {
        let mut digests = self.entries().map(entry_digest).collect::<Vec<_>>();
        digests.sort_unstable();
        let mut all = Vec::with_capacity(digests.len() * 16);
        for d in digests {
            all.extend_from_slice(&d);
        }
        digest(DOMAIN_STATE, &all)
    }
}

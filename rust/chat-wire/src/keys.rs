//! AN ACCOUNT'S CHAT KEYS ON CHAIN, THE ONES IN FORCE AND THE ONES BEFORE.
//!
//! An account sets its chat keys with `setKeys`: the first are version
//! 1, and each setting after has the next version. A line or a note of
//! a public room names the version it was signed under, and a device
//! that comes a year later checks it UNDER THE KEYS OF THAT VERSION. So
//! the chain keeps, in the account's key row beside the keys in force,
//! the versions before them: the newest [`KEPT_VERSIONS`] in all. When
//! one more is set the oldest leaves, and what was signed under it can
//! be checked by nobody that comes later ([`Named::Gone`]).
//!
//! AN EARLIER VERSION SIGNS NOTHING NEW. Every version says when it was
//! set, and an earlier one was replaced when the version after it was
//! set ([`Named::Earlier`]). What is signed under an earlier version is
//! taken only as history dated before that time (`chat_core::room`): a
//! key that was replaced because it leaked writes nothing from then on.
//!
//! The rule is here once, as pure functions: the service keeps a row's
//! earlier versions with [`replaced`], and a device finds the version a
//! record names with [`named`]. Nothing here reads a chain or a clock.

use psio::{JsonText, PsszPack, PsszUnpack, PsszView, ToPsszSchema};

/// How many versions of an account's chat keys the chain keeps: the one
/// in force and the seven before it.
pub const KEPT_VERSIONS: usize = 8;

/// One version of an account's chat keys: what its key row says, or
/// said. The account's row keeps the earlier ones as these, typed.
#[derive(Debug, Clone, PartialEq, Eq, PsszPack, PsszUnpack, PsszView, ToPsszSchema, JsonText)]
pub struct KeyRow {
    /// 1 for the first keys, one more with every change.
    pub version: u32,
    /// The key others seal to: 33 bytes, a compressed P-256 point.
    pub enc_key: Vec<u8>,
    /// The key others check this account's signatures with: the same form.
    pub sign_key: Vec<u8>,
    /// The time of the block that set them, in seconds.
    pub set_at: u32,
}

/// THE SERVICE'S RULE WHEN AN ACCOUNT SETS NEW KEYS. `was`: what its row
/// said until now. It joins the earlier versions, which are kept the
/// oldest first; and where more than [`KEPT_VERSIONS`] would then be
/// kept with the new one in force, the oldest leave.
pub fn replaced(earlier: &mut Vec<KeyRow>, was: KeyRow) {
    earlier.push(was);
    let over = earlier.len().saturating_sub(KEPT_VERSIONS - 1);
    earlier.drain(..over);
}

/// What the chain keeps of the version a record names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Named<'a> {
    /// The version in force.
    InForce,
    /// An earlier one that the chain keeps: its keys, and the time of the
    /// block that set the version after it, in seconds. THAT IS WHEN IT
    /// WAS REPLACED.
    Earlier { row: &'a KeyRow, replaced_at: u32 },
    /// None: a version the chain keeps no longer, or one it does not
    /// have.
    Gone,
}

/// The keys of version `names` of an account. `in_force`: what its key
/// row says now; `earlier`: the versions before it as that row keeps
/// them.
pub fn named<'a>(names: u32, in_force: &KeyRow, earlier: &'a [KeyRow]) -> Named<'a> {
    if names == in_force.version {
        return Named::InForce;
    }
    let kept = |version: u32| earlier.iter().find(|row| row.version == version);
    let Some(row) = kept(names) else {
        return Named::Gone;
    };
    // The version after it: in force, or kept too. (The versions an
    // account sets have no gaps; a row that says otherwise is not read.)
    let next = match names.checked_add(1) {
        Some(next) if next == in_force.version => Some(in_force),
        Some(next) => kept(next),
        None => None,
    };
    match next {
        Some(next) => Named::Earlier {
            row,
            replaced_at: next.set_at,
        },
        None => Named::Gone,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Version `version` of somebody's keys, set at `1000 + version`.
    fn row(version: u32) -> KeyRow {
        KeyRow {
            version,
            enc_key: vec![2; 33],
            sign_key: vec![3, version as u8],
            set_at: 1000 + version,
        }
    }

    /// The earlier versions an account's row keeps once it has set its
    /// keys `times` times, and the row in force.
    fn after(times: u32) -> (Vec<KeyRow>, KeyRow) {
        let mut earlier = vec![];
        for version in 1..times {
            replaced(&mut earlier, row(version));
        }
        (earlier, row(times))
    }

    #[test]
    fn the_chain_keeps_the_newest_eight_versions_and_the_oldest_leaves() {
        // The earlier versions the row keeps once the keys were set this many times. (The version in
        // force is the test's own: nothing is asked of it here.)
        let versions = |times: u32| -> Vec<u32> {
            let (earlier, _) = after(times);
            earlier.iter().map(|row| row.version).collect()
        };
        assert_eq!(versions(1), Vec::<u32>::new());
        assert_eq!(versions(2), [1]);
        // Eight in all: the seven before the one in force, the oldest first.
        assert_eq!(versions(8), (1..=7).collect::<Vec<u32>>());
        // One more, and version 1 is kept no longer; and so on, however often the keys are set.
        assert_eq!(versions(9), (2..=8).collect::<Vec<u32>>());
        assert_eq!(versions(100), (93..=99).collect::<Vec<u32>>());
        // What is kept is what the row said: the keys and the time they were set.
        let (earlier, _) = after(9);
        assert_eq!(earlier[0], row(2));
        assert_eq!(KEPT_VERSIONS, 8);
    }

    #[test]
    fn a_record_is_checked_under_the_version_it_names_and_an_earlier_one_says_when_it_was_replaced() {
        let (earlier, in_force) = after(12);
        // The version in force.
        assert_eq!(named(12, &in_force, &earlier), Named::InForce);
        // An earlier one that is kept: its own keys, replaced when the next was set.
        for version in 5..=11 {
            let expected = Named::Earlier {
                row: &row(version),
                replaced_at: 1000 + version + 1,
            };
            assert_eq!(named(version, &in_force, &earlier), expected, "{version}");
        }
        // Kept no longer; never set; not set yet.
        for version in [4, 1, 0, 13, u32::MAX] {
            assert_eq!(named(version, &in_force, &earlier), Named::Gone, "{version}");
        }
        // The first keys of an account that set them once: in force, and nothing before them.
        let (earlier, in_force) = after(1);
        assert_eq!(named(1, &in_force, &earlier), Named::InForce);
        assert_eq!(named(0, &in_force, &earlier), Named::Gone);
    }

    #[test]
    fn a_version_whose_next_the_row_does_not_show_is_not_read() {
        // A row that keeps version 3 and is at version 6, with nothing between: when 3 was replaced is said
        // nowhere, so nothing is checked under it.
        let earlier = vec![row(3)];
        assert_eq!(named(3, &row(6), &earlier), Named::Gone);
        assert_eq!(named(3, &row(4), &earlier), Named::Earlier { row: &row(3), replaced_at: 1004 });
    }
}

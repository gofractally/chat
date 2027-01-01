//! THE LABELS of this crate's digests, in one table.
//!
//! A labelled digest is SHA-256 of the label and then the bytes, with
//! nothing between. So NO LABEL MAY BEGIN ANOTHER: where one did, bytes
//! hashed under the shorter could be the very bytes hashed under the
//! longer, and a signature over the one would be a signature over the
//! other. EVERY LABELLED DIGEST, of this crate and of the client plugin,
//! takes its label from [`Label`]: [`digest`] takes an entry of the table
//! and nothing else, so a label that is not in the table does not
//! compile. (Two ids are made with a hasher fed in parts, `crate::conv`:
//! their labels are entries too.) A test holds the table to the rule, and
//! known answers hold a room's line, its note and their ids each to its
//! own label (`checks/label.rs`, `checks/line.rs`).
//!
//! The texts are in use (they are inside signatures, ids and keys that
//! devices hold): an entry is added, never changed.
//!
//! Not here: a hash with no label (`crate::keys::hash`: a content's hash,
//! or what binds a header; nothing signs one, and none is compared with a
//! labelled digest), and what HKDF is told (`info`), which is no digest.

use sha2::{Digest, Sha256};

macro_rules! labels {
    ($($(#[$doc:meta])* $name:ident = $text:literal,)*) => {
        /// A label of the table.
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum Label {
            $($(#[$doc])* $name,)*
        }

        impl Label {
            /// Every label there is.
            pub const ALL: &[Label] = &[$(Label::$name,)*];

            /// Its bytes: what the digest begins with.
            pub const fn bytes(self) -> &'static [u8] {
                match self {
                    $(Label::$name => $text,)*
                }
            }
        }
    };
}

labels! {
    /// A direct channel's `Hello` (`crate::hello`).
    Hello = b"psibase chat/1/hello",
    /// The `Proof` that answers one.
    Proof = b"psibase chat/1/proof",
    /// A call bound to its DTLS session.
    CallBind = b"psibase chat/1/callbind",
    /// An operation of a group's signed log (`crate::group`).
    Op = b"psibase chat/1/op",
    /// A sealed message, as its sender signs it (`crate::seal`).
    Sealed = b"psibase chat/1/sealed",
    /// What a sealed message's ephemeral key, content key and nonce are
    /// drawn with: the message, beside the caller's random bytes.
    SealRandom = b"psibase chat/1/seal-random",
    /// The id of the conversation of two accounts (`crate::conv`).
    Dm = b"psibase chat/1/dm",
    /// A group's id.
    Group = b"psibase chat/1/group",
    /// A state entry's id, and a state's snapshot (`crate::state`).
    State = b"psibase chat/1/state",
    /// A `Knock` (`crate::clear`).
    Knock = b"psibase chat/1/knock",
    /// The `Welcome` that answers one.
    Welcome = b"psibase chat/1/welcome",
    /// A line of a public room.
    RoomLine = b"psibase chat/1/room-line",
    /// A note on a message of a public room.
    RoomNote = b"psibase chat/1/room-note",
    /// The id of a line of a public room (`crate::clear::room_line_id`).
    LineId = b"psibase chat/1/id-of-room-line",
    /// The id of a note: a label of the notes' own, so that a note's id
    /// is no line's.
    NoteId = b"psibase chat/1/id-of-room-note",
    /// What a line's work is over: the line with the work's number zero
    /// (`crate::clear::room_line_work_of`).
    WorkOf = b"psibase chat/1/work-of-room-line",
    /// What the work's function is given for a number.
    WorkInput = b"psibase chat/1/work-input",
    /// A try's digest, from what the function answered.
    WorkFinal = b"psibase chat/1/work-final",
    /// The seed of the work's function, from the value the work starts
    /// from (`crate::work::Work::new`).
    WorkStart = b"psibase chat/1/work-start",
    /// THE CLIENT PLUGIN'S OWN. The place of a row in its sealed store.
    RowKey = b"psibase chat/1/rowkey",
    /// The key of an envelope held for a group not known yet.
    Held = b"psibase chat/1/held",
    /// The mark of a mail that was handled on this device.
    Handled = b"psibase chat/1/handled",
    /// What two devices of one account compare of a group's head. (Once
    /// "psibase chat/1/grouphead", which `Group` begins.)
    GroupHead = b"psibase chat/1/head-of-group",
    /// The key of a call's line in a conversation's log.
    LocalCall = b"psibase chat/1/local-call",
    /// The mark of an operation that was issued again after a fork.
    Reissued = b"psibase chat/1/reissued",
    /// What is remembered of a contact's card, to tell when it changed.
    CardNotice = b"psibase chat/card-notice/v1",
}

/// SHA-256 of the label and then the bytes.
pub fn digest(label: Label, bytes: &[u8]) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(label.bytes());
    h.update(bytes);
    h.finalize().into()
}

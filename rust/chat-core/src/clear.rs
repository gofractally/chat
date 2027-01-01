//! The clear, signed messages: what is sent WITHOUT sealing, because the
//! reader has no key to seal to (a `Knock` and its `Welcome`) or because
//! everybody may read it (a `RoomLine` of a public room, and a `RoomNote`
//! on one of its messages). Each is signed by its sender's chat signing key
//! under a label of its own (`crate::label`), and verified against the key
//! row of the version it names.
//!
//! A ROOM'S LINE AND NOTE ARE VERIFIED INSIDE THE CRATE ONLY. That a line
//! is its author's says nothing of the room it came in, nor of what its
//! author may do there: `crate::room` asks all of it, and is the one door
//! that says a line or a note is good.

use crate::conv::first16;
use crate::keys::{digest, verify_digest, Identity, PinnedKey};
use crate::label::{self, Label};
use crate::wire::{
    self, Account, Knock, KnockSigned, RoomImage, RoomLine, RoomLineSigned, RoomName, RoomNote,
    RoomNoteSigned, RoomNoteWhat, RoomWork, Welcome, WelcomeSigned, MAX_ROOM_IMAGE,
    MAX_ROOM_PARENTS, MAX_ROOM_TEXT, ROOM_IMAGE_MIMES, ROOM_REACTIONS, ROOM_REACTION_OFF,
};
use crate::Id;

pub const DOMAIN_KNOCK: &[u8] = Label::Knock.bytes();
pub const DOMAIN_WELCOME: &[u8] = Label::Welcome.bytes();

/// A knock, or its welcome, older or newer than this against the reader's
/// clock is not taken.
pub const KNOCK_WINDOW_MS: u64 = 24 * 3600 * 1000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClearError {
    /// Not from the account the carrier says it is from.
    WrongSender,
    /// Not for this account.
    NotForMe,
    /// Signed by another version of the key row than the one given.
    WrongKeyVersion,
    BadSignature,
    /// Too old, or from the future.
    Stale,
    /// Not the answer to that knock.
    WrongKnock,
    /// What may not be a room's record: a name that is none; or a line
    /// with too long a text, with more than two named lines, one of them
    /// twice or out of order, or with a reaction or an image that may not
    /// be.
    Malformed,
}

fn knock_digest(knock: &KnockSigned) -> [u8; 32] {
    digest(
        crate::label::Label::Knock,
        &wire::pack(knock).expect("a KnockSigned is fixed-size"),
    )
}

fn welcome_digest(welcome: &WelcomeSigned) -> [u8; 32] {
    digest(
        crate::label::Label::Welcome,
        &wire::pack(welcome).expect("a WelcomeSigned is fixed-size"),
    )
}

fn fresh(at_ms: u64, now_ms: u64) -> bool {
    at_ms.abs_diff(now_ms) <= KNOCK_WINDOW_MS
}

/// "`from` wants to write to `to`". `nonce`: 16 fresh random bytes.
pub fn make_knock(
    identity: &Identity,
    from: Account,
    from_version: u32,
    to: Account,
    at_ms: u64,
    nonce: [u8; 16],
) -> Knock {
    let knock = KnockSigned {
        from,
        from_version,
        to,
        at_ms,
        nonce,
    };
    let sig = identity.sign_digest(&knock_digest(&knock));
    Knock { knock, sig }
}

/// Whether a knock the carrier says is from `from` is one: for `me`, in
/// time, and signed by `sender`, the key row of `from` at the version the
/// knock names.
pub fn verify_knock(
    knock: &Knock,
    from: Account,
    me: Account,
    sender: &PinnedKey,
    now_ms: u64,
) -> Result<(), ClearError> {
    let said = &knock.knock;
    if said.from != from || sender.account != from {
        return Err(ClearError::WrongSender);
    }
    if said.to != me {
        return Err(ClearError::NotForMe);
    }
    if said.from_version != sender.version {
        return Err(ClearError::WrongKeyVersion);
    }
    if !verify_digest(&sender.sign, &knock_digest(said), &knock.sig) {
        return Err(ClearError::BadSignature);
    }
    if !fresh(said.at_ms, now_ms) {
        return Err(ClearError::Stale);
    }
    Ok(())
}

/// The answer to `knock`, by the account it was for, which has version
/// `version` of a key row now.
pub fn make_welcome(
    identity: &Identity,
    me: Account,
    version: u32,
    knock: &Knock,
    at_ms: u64,
) -> Welcome {
    let welcome = WelcomeSigned {
        from: me,
        from_version: version,
        to: knock.knock.from,
        nonce: knock.knock.nonce,
        at_ms,
    };
    let sig = identity.sign_digest(&welcome_digest(&welcome));
    Welcome { welcome, sig }
}

/// Whether `welcome` answers `knock` (this account's own): from the account
/// knocked at, signed by `sender`, its key row at the version it names.
pub fn verify_welcome(
    welcome: &Welcome,
    knock: &KnockSigned,
    sender: &PinnedKey,
    now_ms: u64,
) -> Result<(), ClearError> {
    let said = &welcome.welcome;
    if said.from != knock.to || sender.account != said.from {
        return Err(ClearError::WrongSender);
    }
    if said.to != knock.from || said.nonce != knock.nonce {
        return Err(ClearError::WrongKnock);
    }
    if said.from_version != sender.version {
        return Err(ClearError::WrongKeyVersion);
    }
    if !verify_digest(&sender.sign, &welcome_digest(said), &welcome.sig) {
        return Err(ClearError::BadSignature);
    }
    if !fresh(said.at_ms, now_ms) {
        return Err(ClearError::Stale);
    }
    Ok(())
}

/// Whether a code is a reaction: 1 to `ROOM_REACTIONS`, or the same with
/// `ROOM_REACTION_OFF` set (the reaction is taken back).
fn a_reaction(code: u8) -> bool {
    (1..=ROOM_REACTIONS).contains(&(code & !ROOM_REACTION_OFF))
}

/// Whether an image's reference may be one: a content id of one raw block
/// (version 1, raw, sha2-256), 1 to `MAX_ROOM_IMAGE` bytes, of a type a
/// room shows.
fn image_allowed(image: &RoomImage) -> bool {
    image.cid[..4] == [1, 0x55, 0x12, 0x20]
        && (1..=MAX_ROOM_IMAGE).contains(&image.size)
        && ROOM_IMAGE_MIMES.contains(&image.mime.as_str())
}

/// Whether a record may be a line: a room's name of 3 to 32 bytes; at
/// most `MAX_ROOM_PARENTS` lines named, in the order of their ids and
/// none twice (so one set of them has one form); a text of at most
/// `MAX_ROOM_TEXT` bytes; an image's reference that may be one; and
/// - a line of text (`reaction` 0): a text that is not blank, or an image;
/// - a reaction: the line it is to (`reply_to`), no text and no image.
fn line_allowed(line: &RoomLineSigned) -> bool {
    line.room.is_name()
        && line.parents.len() <= MAX_ROOM_PARENTS
        && line.parents.windows(2).all(|pair| pair[0] < pair[1])
        && line.text.len() <= MAX_ROOM_TEXT
        && line.image.as_ref().is_none_or(image_allowed)
        && match line.reaction {
            0 => !line.text.trim().is_empty() || line.image.is_some(),
            code if a_reaction(code) => {
                line.reply_to.is_some() && line.text.is_empty() && line.image.is_none()
            }
            _ => false,
        }
}

fn line_digest(label: Label, line: &RoomLineSigned) -> Result<[u8; 32], ClearError> {
    Ok(label::digest(
        label,
        &wire::pack(line).map_err(|_| ClearError::Malformed)?,
    ))
}

/// What a line's signature is over: the digest, under the line's label, of
/// the whole packed record, the work in it. They are the 32 bytes a line's
/// own author hands on when it takes the line back
/// (`wire::RoomDelete::signed`). A record that is no allowed line has none.
pub fn room_line_signed(line: &RoomLineSigned) -> Result<[u8; 32], ClearError> {
    if !line_allowed(line) {
        return Err(ClearError::Malformed);
    }
    line_digest(Label::RoomLine, line)
}

/// What a line's work is over: the digest, under a label of its own, of
/// the packed record WITH THE WORK'S NUMBER ZERO. All the rest of the
/// line is in it: its room, its author, its time, its text, the block the
/// work starts from. So work done for one line is work for no other.
pub fn room_line_work_of(line: &RoomLineSigned) -> Result<[u8; 32], ClearError> {
    if !line_allowed(line) {
        return Err(ClearError::Malformed);
    }
    let unworked = RoomLineSigned {
        work: RoomWork {
            block: line.work.block,
            nonce: 0,
        },
        ..line.clone()
    };
    line_digest(Label::WorkOf, &unworked)
}

/// An id made of an author and of what that author signed: the first 16
/// bytes of the digest, under an id label, of the author as 8 bytes little
/// endian and then the 32 bytes signed. NOTHING ELSE goes into an id.
fn id_under(label: Label, author: Account, signed: &[u8; 32]) -> Id {
    let mut bytes = [0u8; 40];
    bytes[..8].copy_from_slice(&author.to_le_bytes());
    bytes[8..].copy_from_slice(signed);
    first16(label::digest(label, &bytes))
}

/// The id of the line that `author` signed as `signed`
/// ([`room_line_signed`]). Anybody computes it, holding nothing of the
/// line: so a note that hands on the 32 bytes of a line shows whether its
/// own author wrote that line (`crate::room::judge_note`).
pub fn room_line_id_of(author: Account, signed: &[u8; 32]) -> Id {
    id_under(Label::LineId, author, signed)
}

/// A line's id. NO LINE CARRIES ITS ID: every device computes it from the
/// line's author and from what the author signed, which is all of the
/// record. So nobody picks an id: a line whose room, random bytes, author,
/// key version, time, own end, reaction, named lines, work, text, reply or
/// image differ has another id, and a copy that another member signs has
/// another id too and shadows nothing.
///
/// Known and accepted: the id is 16 bytes, so an author with about 2^64
/// work could make two lines OF ITS OWN with one id, and so could two
/// authors who work together, a line each. A device then shows the one
/// that came first.
pub fn room_line_id(line: &RoomLineSigned) -> Result<Id, ClearError> {
    Ok(room_line_id_of(line.author, &room_line_signed(line)?))
}

/// Signs a line as it is: every field is the caller's, the work in it
/// (done before, with its number zero: [`room_line_work_of`]). The random
/// bytes are the caller's to draw (this crate draws nothing).
pub fn sign_room_line(identity: &Identity, line: RoomLineSigned) -> Result<RoomLine, ClearError> {
    let sig = identity.sign_digest(&room_line_signed(&line)?);
    Ok(RoomLine { line, sig })
}

/// A line of text of the public room `room`, by `author`, with no work,
/// no image and the counter zero. `nonce`: 16 fresh random bytes.
/// `expire`: the seconds after `at_ms` at which the line ends by its
/// writer's own wish, 0: none of its own (`crate::room::line_end`).
/// `parents`: the lines it names, at most `MAX_ROOM_PARENTS`, in any
/// order (they are signed in the order of their ids).
#[allow(clippy::too_many_arguments)]
pub fn make_room_line(
    identity: &Identity,
    room: &RoomName,
    nonce: [u8; 16],
    author: Account,
    author_version: u32,
    at_ms: u64,
    expire: u32,
    text: &str,
    reply_to: Option<Id>,
    parents: &[Id],
) -> Result<RoomLine, ClearError> {
    let mut parents = parents.to_vec();
    parents.sort_unstable();
    parents.dedup();
    sign_room_line(
        identity,
        RoomLineSigned {
            room: room.clone(),
            nonce,
            author,
            author_version,
            at_ms,
            expire,
            parents,
            text: text.to_string(),
            reply_to,
            ..RoomLineSigned::default()
        },
    )
}

/// Whether a line is its author's: signed by `author`, the key row of the
/// account and version the line names. (For `crate::room::judge_line`,
/// which asks the rest.)
pub(crate) fn verify_room_line(line: &RoomLine, author: &PinnedKey) -> Result<(), ClearError> {
    check_room_line_author(line, author)?;
    if !verify_digest(
        &author.sign,
        &line_digest(Label::RoomLine, &line.line)?,
        &line.sig,
    ) {
        return Err(ClearError::BadSignature);
    }
    Ok(())
}

fn check_room_line_author(line: &RoomLine, author: &PinnedKey) -> Result<(), ClearError> {
    let said = &line.line;
    if !line_allowed(said) {
        return Err(ClearError::Malformed);
    }
    if said.author != author.account {
        return Err(ClearError::WrongSender);
    }
    if said.author_version != author.version {
        return Err(ClearError::WrongKeyVersion);
    }
    Ok(())
}

/// WebCrypto hashes its input. Use the same label and packing as line_digest.
/// This only prepares bytes. It never establishes authenticity.
pub(crate) fn room_line_verification_input(
    line: &RoomLine,
    author: &PinnedKey,
) -> Result<Vec<u8>, ClearError> {
    check_room_line_author(line, author)?;
    // A browser can accept both forms. Only the low-S form is valid in Chat.
    let signature = p256::ecdsa::Signature::from_slice(&line.sig)
        .map_err(|_| ClearError::BadSignature)?;
    if signature.normalize_s().is_some() {
        return Err(ClearError::BadSignature);
    }
    let mut message = Label::RoomLine.bytes().to_vec();
    message.extend(wire::pack(&line.line).map_err(|_| ClearError::Malformed)?);
    Ok(message)
}

fn note_digest(note: &RoomNoteSigned) -> [u8; 32] {
    label::digest(
        Label::RoomNote,
        &wire::pack(note).expect("a RoomNoteSigned with a room's name is within its size"),
    )
}

/// A note's id: a line's function ([`room_line_id`]) over the note's
/// author and what the note signs, under a label of the notes' own. So a
/// note's id is no line's, and the 32 bytes a note signs show nobody to
/// be the writer of a line. A note without a room's name has none.
pub fn room_note_id(note: &RoomNoteSigned) -> Result<Id, ClearError> {
    if !note.room.is_name() {
        return Err(ClearError::Malformed);
    }
    Ok(id_under(Label::NoteId, note.author, &note_digest(note)))
}

/// Signs a note as it is: every field is the caller's.
pub fn sign_room_note(identity: &Identity, note: RoomNoteSigned) -> Result<RoomNote, ClearError> {
    if !note.room.is_name() {
        return Err(ClearError::Malformed);
    }
    let sig = identity.sign_digest(&note_digest(&note));
    Ok(RoomNote { note, sig })
}

/// A note on a message of the public room `room`, by `author`, with the
/// counter zero.
pub fn make_room_note(
    identity: &Identity,
    room: &RoomName,
    author: Account,
    author_version: u32,
    at_ms: u64,
    what: RoomNoteWhat,
) -> Result<RoomNote, ClearError> {
    sign_room_note(
        identity,
        RoomNoteSigned {
            room: room.clone(),
            author,
            author_version,
            at_ms,
            tick: 0,
            what,
        },
    )
}

/// Whether a note is its author's: signed by `author`, the key row of the
/// account and version the note names. (Whether its author MAY say what it
/// says is not asked here: `crate::room::judge_note` asks it, and the rest.)
pub(crate) fn verify_room_note(note: &RoomNote, author: &PinnedKey) -> Result<(), ClearError> {
    let said = &note.note;
    if !said.room.is_name() {
        return Err(ClearError::Malformed);
    }
    if said.author != author.account {
        return Err(ClearError::WrongSender);
    }
    if said.author_version != author.version {
        return Err(ClearError::WrongKeyVersion);
    }
    if !verify_digest(&author.sign, &note_digest(said), &note.sig) {
        return Err(ClearError::BadSignature);
    }
    Ok(())
}

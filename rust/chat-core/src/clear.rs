//! The clear, signed messages: what is sent WITHOUT sealing, because the
//! reader has no key to seal to (a `Knock` and its `Welcome`) or because
//! everybody may read it (a `RoomLine` of a public room). Each is signed by
//! its sender's chat signing key over a domain of its own, and verified
//! against the key row of the version it names.

use crate::keys::{digest, verify_digest, Identity, PinnedKey};
use crate::wire::{
    self, Account, Knock, KnockSigned, RoomImage, RoomLine, RoomLineSigned, Welcome, WelcomeSigned,
    MAX_ROOM_NAME, MAX_ROOM_TEXT, MIN_ROOM_NAME,
};
use crate::Id;

pub const DOMAIN_KNOCK: &[u8] = b"psibase chat/1/knock";
pub const DOMAIN_WELCOME: &[u8] = b"psibase chat/1/welcome";
pub const DOMAIN_ROOM_LINE: &[u8] = b"psibase chat/1/room-line";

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
    /// A room's name or a line's text that is not allowed.
    Malformed,
}

fn knock_digest(knock: &KnockSigned) -> [u8; 32] {
    digest(
        DOMAIN_KNOCK,
        &wire::pack(knock).expect("a KnockSigned is fixed-size"),
    )
}

fn welcome_digest(welcome: &WelcomeSigned) -> [u8; 32] {
    digest(
        DOMAIN_WELCOME,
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

/// Whether a room's name and a line's text are allowed: a name of 3 to 32
/// bytes, a text of 1 to `MAX_ROOM_TEXT`.
fn line_allowed(line: &RoomLineSigned) -> bool {
    (MIN_ROOM_NAME..=MAX_ROOM_NAME).contains(&line.room.len())
        && line.at_ms >= line.observed_ms
        && line.at_ms <= u64::MAX >> 16
        && line.parents.len() <= 2
        && line.parents.windows(2).all(|p| p[0] < p[1])
        && line.receipt.len() <= 192
        && match line.reaction {
            0 => !line.text.trim().is_empty() || line.image.is_some(),
            1..=6 | 129..=134 => {
                line.reply_to.is_some() && line.text.is_empty() && line.image.is_none()
            }
            _ => false,
        }
        && line.image.as_ref().is_none_or(|image| {
            image.cid[..4] == [1, 0x55, 0x12, 0x20]
                && (1..=256 * 1024).contains(&image.size)
                && matches!(
                    image.mime.as_str(),
                    "image/png" | "image/jpeg" | "image/webp"
                )
        })
        && line.text.len() <= MAX_ROOM_TEXT
}

fn line_digest(line: &RoomLineSigned) -> Result<[u8; 32], ClearError> {
    Ok(digest(
        DOMAIN_ROOM_LINE,
        &wire::pack(line).map_err(|_| ClearError::Malformed)?,
    ))
}

/// A line of the public room `room`, by `author`.
#[allow(clippy::too_many_arguments)]
pub fn make_room_line(
    identity: &Identity,
    room: &str,
    id: Id,
    author: Account,
    author_version: u32,
    at_ms: u64,
    text: &str,
    reply_to: Option<Id>,
) -> Result<RoomLine, ClearError> {
    make_room_post(
        identity,
        room,
        id,
        author,
        author_version,
        at_ms,
        text,
        reply_to,
        None,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn make_room_post(
    identity: &Identity,
    room: &str,
    id: Id,
    author: Account,
    author_version: u32,
    at_ms: u64,
    text: &str,
    reply_to: Option<Id>,
    image: Option<RoomImage>,
) -> Result<RoomLine, ClearError> {
    sign_room_line(
        identity,
        RoomLineSigned {
            room: room.to_string(),
            id,
            author,
            author_version,
            at_ms,
            text: text.to_string(),
            reply_to,
            image,
            observed_ms: at_ms,
            spent_at: 0,
            reaction: 0,
            tick: 0,
            parents: vec![],
            receipt: vec![],
        },
    )
}

/// Every field including the causal links, clock and reservation is signed.
pub fn sign_room_line(identity: &Identity, line: RoomLineSigned) -> Result<RoomLine, ClearError> {
    if !line_allowed(&line) {
        return Err(ClearError::Malformed);
    }
    let sig = identity.sign_digest(&line_digest(&line)?);
    Ok(RoomLine { line, sig })
}

/// Whether a line is its author's: signed by `author`, the key row of the
/// account and version the line names.
pub fn verify_room_line(line: &RoomLine, author: &PinnedKey) -> Result<(), ClearError> {
    verified_room_id(line, author).map(|_| ())
}

/// Address the exact signed contents, including the author's random nonce.
/// A sender who copies another post's nonce cannot redirect its replies.
/// Reuse the already required signing digest and exclude signature encoding.
pub fn verified_room_id(line: &RoomLine, author: &PinnedKey) -> Result<Id, ClearError> {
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
    let digest = line_digest(said)?;
    if !verify_digest(&author.sign, &digest, &line.sig) {
        return Err(ClearError::BadSignature);
    }
    let mut id = [0; 16];
    id.copy_from_slice(&digest[..16]);
    Ok(id)
}

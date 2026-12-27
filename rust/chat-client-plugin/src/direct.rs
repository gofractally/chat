//! THE DIRECT CARRIER: verified data channels between different accounts, introduced with no transaction.
//!
//! Supervisor owns the authenticated data transport. Chat's page passes
//! through its binary payloads and actual DTLS fingerprints. The plugin decides who
//! is introduced to whom, what an introduction says, whether the far side
//! is who it says, what goes over a channel and what is taken from one.
//!
//! AN INTRODUCTION is a `Message` whose body is `Intro` (`Hello`: "this
//! device is open"; `Offer { sdp }`; `Answer { sdp }`; `Bye`), SEALED to the
//! other account's pinned chat key and
//! signed, in the schema's envelope `intro`. It travels
//!   - over an authenticated Supervisor route (`peer_send` to the page,
//!     `peer_in` from it). A hello targets the account. Follow-up packets
//!     are bound to the instance that responded. The offer and answer
//!     carry only that route's certificate fingerprints, not media SDP.
//!   - or, ONLY WHERE THE PAGE SAYS THERE IS NO INTRODUCER
//!     (`intro_state(false)`: it is not in the dock), by the chain's
//!     `signal` (THE LABELLED FALLBACK: a transaction each, parts above
//!     1900 bytes, and only when a message is being sent: `want(.., true)`).
//! An instance id is a routing label. WHO THE FAR SIDE IS is decided twice,
//! and never by the label: the introduction's signature under the sender's
//! pinned chain key (before anything in it is acted on), and then, on the
//! channel itself, the `hello`/`proof` handshake (`chat_core::hello`): each
//! side signs the two DTLS fingerprints of the session it is in, so
//! somebody in the middle, who has another certificate, cannot complete it.
//! NOTHING BUT `hello` AND `proof` IS TAKEN FROM A CHANNEL BEFORE THAT.
//!
//! WHO OFFERS: the device with the LOWER device id. A `Hello` from a device
//! with a higher id is answered with an offer; one from a lower id with a
//! `Hello` addressed to it, so that it offers.
//!
//! WHO IS ANSWERED: other accounts the user knows
//! (`Core::known`). An introduction from anybody else is dropped unread: a
//! stranger does not learn that this device is open.
//!
//! ON A VERIFIED CHANNEL (every frame an envelope of Chat's schema):
//!   - `mail` (and `part`s of one above 16 KiB): placed by the same
//!     pipeline as mail from the chain (`engine::place_from`); from another
//!     account it is answered `ack`, and that is all "delivered" costs;
//!   - `ack`: the account has the message (`engine::acked`);
//!   - `typing`.
//! Supervisor independently handles same-account replication of sealed rows.

use crate::engine::{self, changed, emit, hex, identity, lock, name, with, Placed, Source};
use crate::rand;
use crate::store::{code, OutRow};
use chat_client_api as api;
use chat_core::parts::{self, Assembler};
use chat_core::receive::{Received, Reject};
use chat_core::schema::{self, Carrier, ChatWire, Messages};
use chat_core::seal::{self, OpenError};
use chat_core::wire::{self, Account, Body, Hello, Intro, IntroWhat, Message, Sdp, Sealed};
use chat_core::{conv, hello, Id, Identity};
use psibase_client_plugin::{self as pcp, host, Error, Result};
use std::cell::RefCell;
use std::collections::{BTreeMap, VecDeque};

/// How long a message that went over a channel waits for its `Ack` before
/// the same envelope goes by the mailbox.
pub const ACK_MS: u64 = 10_000;
/// An account is said `Hello` to at most this often.
pub const HELLO_EVERY_MS: u64 = 30_000;
/// A connection that is being made is not begun again for this long.
const STALE_MS: u64 = 3_000;
/// A connection that is not verified after this long is given up.
pub const SESSION_MS: u64 = 30_000;
/// An introduction older (or newer) than this is not acted on.
pub const INTRO_FRESH_MS: u64 = 5 * 60_000;
/// For how long what the page said of an account's presence is believed.
pub const PRESENCE_FRESH_MS: u64 = 90_000;
/// The most connections at once.
pub const MAX_SESSIONS: usize = 16;
/// From how many senders pieces of introductions are kept at once.
const MAX_PART_SENDERS: usize = 32;
pub type Cid = [u8; 8];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    /// The page is making the offer.
    Offering,
    /// The offer was sent: its answer is waited for.
    Offered,
    /// The page is making the answer.
    Answering,
    /// The answer was sent, or taken: the channel is waited for.
    Answered,
    /// The channel is open and this side's `hello` was sent.
    Hello,
    Verified,
}

struct Session {
    account: Account,
    device: Id,
    /// The instance of `account` the introductions go to ("": by the chain).
    instance: String,
    /// Its introductions travel by the chain's signal.
    chain: bool,
    stage: Stage,
    at_ms: u64,
    verified_ms: u64,
    mine: Option<Hello>,
    theirs: Option<Hello>,
    parts: Assembler,
    // ---- what it cost ----
    intro_out: u32,
    intro_in: u32,
}

#[derive(Default)]
struct Direct {
    /// What the page said of the introducer; none: nothing yet.
    up: Option<bool>,
    sessions: BTreeMap<Cid, Session>,
    helloed: BTreeMap<Account, u64>,
    present: BTreeMap<Account, (bool, u64)>,
    /// Parts of introductions that come as signals, by sender.
    signal_parts: BTreeMap<Account, Assembler>,
    /// Parts of introductions that come through the dock's introducer, by sender and its instance.
    peer_parts: BTreeMap<(Account, String), Assembler>,
    /// The introductions seen (replays are dropped).
    seen: VecDeque<Id>,
    /// Bytes of introductions that belong to no connection yet: (out, in).
    loose: BTreeMap<Account, (u32, u32)>,
}

thread_local! {
    static DIRECT: RefCell<Direct> = RefCell::new(Direct::default());
}

fn d<R>(f: impl FnOnce(&mut Direct) -> R) -> R {
    DIRECT.with(|direct| f(&mut direct.borrow_mut()))
}

fn cid_of(text: &str) -> Result<Cid> {
    psio::hex::from_hex(text)
        .ok()
        .and_then(|bytes| Cid::try_from(bytes).ok())
        .ok_or_else(|| Error::new("a connection's id is 16 hex digits"))
}

/// Everything is forgotten (another seed was opened). Nothing is said.
pub fn forget() {
    crate::calls::clear();
    d(|direct| {
        let up = direct.up;
        *direct = Direct {
            up,
            ..Direct::default()
        };
    });
}

// ------------------------------------------------------------ what is asked

/// How introductions travel: `provider`, `chain` or `none`.
pub fn introducer() -> &'static str {
    match d(|direct| direct.up) {
        Some(true) => "provider",
        Some(false) => "chain",
        None => "none",
    }
}

fn verified(account: Account) -> Vec<Cid> {
    d(|direct| {
        direct
            .sessions
            .iter()
            .filter(|(_, session)| session.account == account && session.stage == Stage::Verified)
            .map(|(cid, _)| *cid)
            .collect()
    })
}

/// Whether every one of these accounts has a verified channel to at least
/// one of its devices (and there is one at all).
pub fn routable(to: &[Account]) -> bool {
    !to.is_empty()
        && d(|direct| {
            to.iter().all(|account| {
                direct
                    .sessions
                    .values()
                    .any(|session| session.account == *account && session.stage == Stage::Verified)
            })
        })
}

/// Only a privacy-filtered presence answer indicates availability.
pub fn online(account: Account) -> bool {
    let now = pcp::now_ms();
    d(|direct| {
        direct
            .present
            .get(&account)
            .is_some_and(|(online, at)| *online && now.saturating_sub(*at) < PRESENCE_FRESH_MS)
    })
}

pub fn remote(cid: &str, verified: bool) -> Result<(Account, String)> {
    let cid = cid_of(cid)?;
    d(|direct| {
        direct
            .sessions
            .get(&cid)
            .filter(|s| !s.chain && (!verified || s.stage == Stage::Verified))
            .map(|s| (s.account, s.instance.clone()))
    })
    .ok_or_else(|| Error::new("No active Supervisor session"))
}

pub fn channels() -> Vec<api::Channel> {
    d(|direct| {
        direct
            .sessions
            .iter()
            .map(|(cid, session)| api::Channel {
                cid: hex(cid),
                account: name(session.account),
                device: hex(&session.device),
                verified: session.stage == Stage::Verified,
                via: if session.chain { "chain" } else { "provider" }.to_string(),
                intro_out: session.intro_out,
                intro_in: session.intro_in,
                verified_ms: session.verified_ms,
            })
            .collect()
    })
}

// ---------------------------------------------------------------- frames

fn frame(cid: &Cid, message: &ChatWire) {
    match schema::pack(message) {
        Ok(bytes) => emit().rtc_send(hex(cid), bytes),
        Err(_) => pcp::log("chat: a frame was not packed"),
    }
}

/// A packed `mail` envelope over one channel: whole, or as parts.
fn send_mail(cid: &Cid, bytes: &[u8], shown: bool) {
    // Only a visible text can prompt a Home notification. Never alert
    // for delivery, reactions, typing, or every part of a large envelope.
    let send = |bytes: Vec<u8>, first: bool| {
        if shown && first {
            emit().rtc_message(hex(cid), bytes);
        } else {
            emit().rtc_send(hex(cid), bytes);
        }
    };
    if wire::fits_frame(bytes.len()) {
        return send(bytes.to_vec(), true);
    }
    match parts::split(bytes, wire::MAX_PART_BYTES) {
        Ok(all) => {
            for (i, part) in all.into_iter().enumerate() {
                match schema::pack(&ChatWire::Part(part)) {
                    Ok(bytes) => send(bytes, i == 0),
                    Err(_) => pcp::log("chat: a message part was not packed"),
                };
            }
        }
        Err(_) => pcp::log("chat: an envelope too large for a channel was not sent"),
    }
}

/// THE DIRECT ROUTE of a message (`carrier::route` chose it): its envelope
/// to every verified channel of every account it goes to, and ten seconds
/// for each account to acknowledge it.
pub fn carry(out: &OutRow) {
    for account in &out.to {
        for cid in verified(*account) {
            send_mail(&cid, &out.bytes, out.shown);
        }
    }
    let id = out.id;
    pcp::spawn(async move {
        let _ = host::sleep(ACK_MS as u32).await;
        let Ok(identity) = identity() else {
            return Ok(());
        };
        let _guard = lock().await;
        engine::unacked(&identity, &id).await
    });
}

/// `typing(conv, on)`: to the verified channels of the conversation's other members.
pub fn typing(conv: &Id, on: bool) {
    let others: Vec<Account> = with(|core| match core.groups.get(conv) {
        Some(group) if group.is_member(core.me) => group
            .members()
            .iter()
            .copied()
            .filter(|account| *account != core.me)
            .collect(),
        Some(_) => Vec::new(),
        None => core
            .convs
            .get(conv)
            .filter(|row| !row.request && row.peer != core.me)
            .map(|row| vec![row.peer])
            .unwrap_or_default(),
    });
    for account in others {
        for cid in verified(account) {
            frame(&cid, &ChatWire::Typing(wire::Typing { conv: *conv, on }));
        }
    }
}

// --------------------------------------------------------- introductions

/// Seals one introduction for `account` and hands it to the introducer:
/// the dock's (to `instance`; "": every instance of the account), or the
/// chain's signal where `chain`. How many bytes it was.
async fn send_intro(
    identity: &Identity,
    account: Account,
    instance: &str,
    chain: bool,
    to_device: Option<Id>,
    cid: Cid,
    what: IntroWhat,
) -> Result<usize> {
    let (me, version, device) = with(|core| (core.me, core.my_version(), core.device));
    let pin = with(|core| core.pin(account));
    let pin = pin.ok_or_else(|| Error::new("no chat key is pinned for that account"))?;
    let body = Body::Intro(Intro {
        from_device: device,
        to_device,
        cid,
        what,
    });
    let message = Message {
        id: rand::bytes::<16>()?,
        conv: conv::dm(me, account),
        sent_ms: pcp::now_ms(),
        body,
    };
    let sealed = seal::seal(
        identity,
        me,
        version,
        &[pin],
        &message,
        &rand::bytes::<64>()?,
    )
    .map_err(|_| Error::new("the introduction could not be sealed"))?;
    let bytes = schema::pack(&ChatWire::Intro(sealed))
        .map_err(|_| Error::new("the introduction is too large"))?;
    let size = bytes.len();
    if chain {
        let datas = if size <= wire::MAX_SIGNAL {
            vec![bytes]
        } else {
            let all = parts::split(&bytes, wire::SIGNAL_PART_BYTES)
                .map_err(|_| Error::new("the introduction is too large for the chain's signal"))?;
            all.into_iter()
                .map(|part| schema::pack(&ChatWire::Part(part)))
                .collect::<std::result::Result<Vec<_>, _>>()
                .map_err(|_| Error::new("the introduction is too large for the chain's signal"))?
        };
        with(|core| core.signals.push((account, datas)));
        engine::want_sync();
    } else if size > wire::MAX_PEER {
        // AN INTRODUCTION WITH MANY CANDIDATES (a machine with several interfaces; a server's candidates) is
        // larger than the introducer passes at once. It is NOT dropped and nothing is cut out of it: it goes as
        // the schema's `part`s, each within what the introducer passes, and the other side puts them together
        // and opens the whole as the sealed, signed `intro` it is (`peer_part`).
        let all = parts::split(&bytes, wire::PEER_PART_BYTES)
            .map_err(|_| Error::new("the introduction is too large for the introducer"))?;
        let packed = all
            .into_iter()
            .map(|part| schema::pack(&ChatWire::Part(part)))
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|_| Error::new("the introduction is too large for the introducer"))?;
        for part in packed {
            emit().peer_send(name(account), instance.to_string(), part);
        }
    } else {
        emit().peer_send(name(account), instance.to_string(), bytes);
    }
    Ok(size)
}

fn count_out(account: Account, cid: Option<&Cid>, bytes: usize) {
    d(
        |direct| match cid.and_then(|cid| direct.sessions.get_mut(cid)) {
            Some(session) => session.intro_out += bytes as u32,
            None => direct.loose.entry(account).or_default().0 += bytes as u32,
        },
    );
}

/// Connections that never were verified are given up.
fn sweep(now: u64) {
    let stale: Vec<Cid> = d(|direct| {
        direct
            .sessions
            .iter()
            .filter(|(_, session)| {
                session.stage != Stage::Verified && now.saturating_sub(session.at_ms) > SESSION_MS
            })
            .map(|(cid, _)| *cid)
            .collect()
    });
    for cid in stale {
        d(|direct| direct.sessions.remove(&cid));
        emit().rtc_close(hex(&cid));
    }
}

/// The page says whether the introducer can be reached (it is in the dock
/// and somebody is signed in). IT IS SAID BY A PAGE THAT JUST STARTED: the
/// connections of the page before it went with that page, so none is kept.
pub async fn intro_state(up: bool) -> Result<()> {
    crate::calls::clear();
    let old: Vec<Cid> = d(|direct| {
        direct.up = Some(up);
        direct.helloed.clear();
        std::mem::take(&mut direct.sessions).into_keys().collect()
    });
    for cid in &old {
        emit().rtc_close(hex(cid));
    }
    if let Ok(identity) = identity() {
        let _guard = lock().await;
        fall_back(&identity, None).await?;
    }
    engine::status_changed();
    changed(&[0; 16]);
    Ok(())
}

/// What was on its way over channels that are gone goes by the mailbox
/// (`account`: only what went to that account; none: everything).
async fn fall_back(identity: &Identity, account: Option<Account>) -> Result<()> {
    let ids: Vec<Id> = with(|core| {
        core.outbox
            .values()
            .filter(|out| {
                out.state == code::DIRECT && account.is_none_or(|account| out.to.contains(&account))
            })
            .map(|out| out.id)
            .collect()
    });
    for id in ids {
        engine::unacked(identity, &id).await?;
    }
    Ok(())
}

/// A CHANNEL TO THESE ACCOUNTS IS WANTED (a conversation with them was
/// opened, a message is being sent to them, or the page says they are
/// here): each that the user knows, has no connection and was not said
/// hello to lately is sent one `Hello`. `spend`: a message is being sent,
/// so where the introducer is the chain's signal the hello may ride in
/// that transaction; otherwise the fallback sends nothing.
pub async fn want(accounts: &[Account], spend: bool) -> Result<()> {
    let Ok(identity) = identity() else {
        return Ok(());
    };
    let Some(up) = d(|direct| direct.up) else {
        return Ok(());
    };
    if (!up && !spend) || with(|core| core.my_version()) == 0 {
        return Ok(());
    }
    let now = pcp::now_ms();
    sweep(now);
    let me = with(|core| core.me);
    let known: Vec<Account> = with(|core| {
        accounts
            .iter()
            .copied()
            .filter(|account| *account != me && core.known(*account))
            .collect()
    });
    let targets: Vec<Account> = d(|direct| {
        let room = MAX_SESSIONS.saturating_sub(direct.sessions.len());
        known
            .into_iter()
            .filter(|account| {
                !direct
                    .sessions
                    .values()
                    .any(|session| session.account == *account)
            })
            .filter(|account| {
                direct
                    .helloed
                    .get(account)
                    .is_none_or(|at| now.saturating_sub(*at) >= HELLO_EVERY_MS)
            })
            .take(room)
            .collect()
    });
    if targets.is_empty() {
        return Ok(());
    }
    let _guard = lock().await;
    let keyless = engine::pin_missing(&identity, &targets).await?;
    for account in targets
        .into_iter()
        .filter(|account| !keyless.contains(account))
    {
        d(|direct| direct.helloed.insert(account, now));
        match send_intro(&identity, account, "", !up, None, [0; 8], IntroWhat::Hello).await {
            Ok(size) => count_out(account, None, size),
            Err(error) => pcp::log(&format!(
                "chat: {} was not said hello to: {error}",
                name(account)
            )),
        }
    }
    Ok(())
}

/// What the page learned of who is here (`dock.peer.isPresent`, or a send
/// that found nobody). Those that are here are said hello to.
pub async fn presence(said: Vec<(Account, bool)>) -> Result<()> {
    let now = pcp::now_ms();
    let moved = d(|direct| {
        let mut moved = false;
        for (account, online) in &said {
            moved |= direct
                .present
                .insert(*account, (*online, now))
                .is_none_or(|(was, _)| was != *online);
        }
        moved
    });
    if moved {
        changed(&[0; 16]);
    }
    let here: Vec<Account> = said
        .into_iter()
        .filter(|(_, online)| *online)
        .map(|(account, _)| account)
        .collect();
    want(&here, false).await
}

/// An introduction of the chain's signal: whole, or one part of one.
pub async fn signal_in(from: Account, data: &[u8]) -> Result<()> {
    match schema::open(Carrier::Signal, data) {
        Ok((ChatWire::Intro(sealed), _)) => intro_in(from, "", sealed, data.len(), true).await,
        Ok((ChatWire::Part(part), _)) => {
            let whole = d(|direct| {
                direct
                    .signal_parts
                    .entry(from)
                    .or_insert_with(|| Assembler::new(2))
                    .push(part)
            });
            let Ok(Some(whole)) = whole else {
                return Ok(());
            };
            match ChatWire::open_with_id(&whole) {
                Ok((ChatWire::Intro(sealed), None)) if whole.len() <= wire::MAX_FRAME => {
                    intro_in(from, "", sealed, whole.len(), true).await
                }
                _ => Ok(()),
            }
        }
        _ => Ok(()),
    }
}

/// A PIECE OF AN INTRODUCTION through the dock's introducer, from
/// `instance` of `from` (the node's words). Pieces are kept only for the
/// other accounts the user knows, by where they came
/// from; what they make is taken only if it is an `intro` envelope no
/// larger than a frame, and then it is an introduction like any other:
/// nothing in it is acted on before its signature verifies.
pub async fn peer_part(from: Account, instance: &str, part: wire::Part) -> Result<()> {
    if identity().is_err() || !with(|core| from != core.me && core.known(from)) {
        return Ok(());
    }
    let whole = d(|direct| {
        let key = (from, instance.to_string());
        if direct.peer_parts.len() >= MAX_PART_SENDERS && !direct.peer_parts.contains_key(&key) {
            direct.peer_parts.clear();
        }
        direct
            .peer_parts
            .entry(key)
            .or_insert_with(|| Assembler::new(2))
            .push(part)
    });
    let Ok(Some(whole)) = whole else {
        return Ok(());
    };
    match ChatWire::open_with_id(&whole) {
        Ok((ChatWire::Intro(sealed), None)) if whole.len() <= wire::MAX_FRAME => {
            intro_in(from, instance, sealed, whole.len(), false).await
        }
        _ => Ok(()),
    }
}

/// AN INTRODUCTION ARRIVED, said by its carrier to be from `from` (the
/// node's word through the dock; the chain's for a signal). Nothing in it
/// is acted on before: it is from another account the user
/// knows; its signature verifies under that account's PINNED key; it opens
/// with this account's key; it is of the conversation of the two; it is
/// fresh, not seen before, and for this device.
pub async fn intro_in(
    from: Account,
    instance: &str,
    sealed: Sealed,
    size: usize,
    chain: bool,
) -> Result<()> {
    let Ok(identity) = identity() else {
        return Ok(());
    };
    let _guard = lock().await;
    let (me, device, version) = with(|core| (core.me, core.device, core.my_version()));
    if version == 0 || sealed.from != from || sealed.suite != wire::SUITE_P256 {
        return Ok(());
    }
    if from == me || !with(|core| core.known(from)) {
        // A stranger learns nothing, not even that somebody is here.
        return Ok(());
    }
    if !engine::pin_missing(&identity, &[from]).await?.is_empty() {
        return Ok(());
    }
    let mut again = true;
    let message = loop {
        match engine::rules(&identity, &sealed) {
            Received::Accepted(message) => break message,
            Received::Rejected(Reject::Open(OpenError::WrongKeyVersion)) if again => {
                again = false;
                if let Some(row) = engine::chain_keys(&[from]).await?.remove(0) {
                    engine::take_row(&identity, from, &row).await?;
                }
            }
            other => {
                pcp::log(&format!(
                    "chat: an introduction said to be of {} was dropped: {other:?}",
                    name(from)
                ));
                return Ok(());
            }
        }
    };
    let Body::Intro(intro) = message.body else {
        return Ok(());
    };
    let now = pcp::now_ms();
    if now.abs_diff(message.sent_ms) > INTRO_FRESH_MS
        || intro.from_device == device
        || intro.to_device.is_some_and(|to| to != device)
    {
        return Ok(());
    }
    let replay = d(|direct| {
        if direct.seen.contains(&message.id) {
            return true;
        }
        direct.seen.push_back(message.id);
        if direct.seen.len() > 128 {
            direct.seen.pop_front();
        }
        false
    });
    if replay {
        return Ok(());
    }
    sweep(now);
    let theirs = intro.from_device;
    let existing: Option<(Cid, Stage, u64)> = d(|direct| {
        direct
            .sessions
            .iter()
            .find(|(_, session)| session.account == from && session.device == theirs)
            .map(|(cid, session)| (*cid, session.stage, session.at_ms))
    });
    d(
        |direct| match existing.and_then(|(cid, _, _)| direct.sessions.get_mut(&cid)) {
            Some(session) => session.intro_in += size as u32,
            None => direct.loose.entry(from).or_default().1 += size as u32,
        },
    );
    match intro.what {
        IntroWhat::Hello => {
            match existing {
                // A hello to everybody from a device there is a connection to, verified or still being made:
                // its page started again (it says hello to everybody once at each start, and to an account at
                // most once in `HELLO_EVERY_MS`), and whatever there was went with the page before it.
                Some((cid, _, _)) if intro.to_device.is_none() => {
                    drop_session(&identity, &cid).await?
                }
                // One addressed here is the answer to this device's own hello: the connection being made
                // stands, unless it has stood for a while without getting anywhere.
                Some((cid, stage, at))
                    if stage != Stage::Verified && now.saturating_sub(at) > STALE_MS =>
                {
                    drop_session(&identity, &cid).await?
                }
                Some(_) => return Ok(()),
                None => {}
            }
            if d(|direct| direct.sessions.len()) >= MAX_SESSIONS {
                return Ok(());
            }
            if device < theirs {
                // THE LOWER DEVICE ID OFFERS.
                let cid = rand::bytes::<8>()?;
                open_session(cid, from, theirs, instance, chain, Stage::Offering, now);
                emit().rtc_offer(hex(&cid), name(from), hex(&theirs));
            } else if intro.to_device.is_none() {
                // It offers: it is told that this device is here, and which it is.
                match send_intro(
                    &identity,
                    from,
                    instance,
                    chain,
                    Some(theirs),
                    [0; 8],
                    IntroWhat::Hello,
                )
                .await
                {
                    Ok(size) => count_out(from, None, size),
                    Err(error) => pcp::log(&format!("chat: a hello was not answered: {error}")),
                }
            }
        }
        IntroWhat::Offer(Sdp { sdp }) => {
            // Only the device with the lower id offers, and to this device by name.
            if intro.to_device != Some(device) || theirs >= device || intro.cid == [0; 8] {
                return Ok(());
            }
            if let Some((cid, _, _)) = existing {
                drop_session(&identity, &cid).await?;
            }
            if d(|direct| {
                direct.sessions.len() >= MAX_SESSIONS || direct.sessions.contains_key(&intro.cid)
            }) {
                return Ok(());
            }
            open_session(
                intro.cid,
                from,
                theirs,
                instance,
                chain,
                Stage::Answering,
                now,
            );
            emit().rtc_answer(hex(&intro.cid), name(from), hex(&theirs), sdp);
        }
        IntroWhat::Answer(Sdp { sdp }) => {
            let ours = d(|direct| {
                let session = direct.sessions.get_mut(&intro.cid).filter(|session| {
                    session.account == from
                        && session.device == theirs
                        && session.stage == Stage::Offered
                })?;
                session.stage = Stage::Answered;
                Some(())
            });
            if ours.is_some() {
                emit().rtc_accept(hex(&intro.cid), sdp);
            }
        }
        IntroWhat::Bye => {
            if let Some((cid, _, _)) = existing {
                drop_session(&identity, &cid).await?;
            }
        }
    }
    Ok(())
}

fn open_session(
    cid: Cid,
    account: Account,
    device: Id,
    instance: &str,
    chain: bool,
    stage: Stage,
    now: u64,
) {
    d(|direct| {
        let (out, heard) = direct.loose.remove(&account).unwrap_or_default();
        direct.sessions.insert(
            cid,
            Session {
                account,
                device,
                instance: instance.to_string(),
                chain,
                stage,
                at_ms: now,
                verified_ms: 0,
                mine: None,
                theirs: None,
                parts: Assembler::new(4),
                intro_out: out,
                intro_in: heard,
            },
        );
    });
}

/// A connection is over: the page closes it, what was on its way over it
/// goes by the mailbox, and the lists say who is (not) connected. Under the lock.
async fn drop_session(identity: &Identity, cid: &Cid) -> Result<()> {
    let Some(session) = d(|direct| direct.sessions.remove(cid)) else {
        return Ok(());
    };
    emit().rtc_close(hex(cid));
    gone(identity, session.account, session.stage == Stage::Verified).await
}

async fn gone(identity: &Identity, account: Account, was_verified: bool) -> Result<()> {
    if was_verified {
        if !routable(&[account]) {
            fall_back(identity, Some(account)).await?;
        }
        let me = with(|core| core.me);
        changed(&[0; 16]);
        changed(&conv::dm(me, account));
    }
    Ok(())
}

// ------------------------------------------------- what the page reports

/// The offer or the answer the page made for `cid`, with its candidates.
pub async fn rtc_local(cid: &str, sdp: String) -> Result<()> {
    let cid = cid_of(cid)?;
    let Ok(identity) = identity() else {
        return Ok(());
    };
    let _guard = lock().await;
    let Some((account, device, instance, chain, stage)) = d(|direct| {
        direct.sessions.get(&cid).map(|session| {
            (
                session.account,
                session.device,
                session.instance.clone(),
                session.chain,
                session.stage,
            )
        })
    }) else {
        return Ok(());
    };
    let (what, next) = match stage {
        Stage::Offering => (IntroWhat::Offer(Sdp { sdp }), Stage::Offered),
        Stage::Answering => (IntroWhat::Answer(Sdp { sdp }), Stage::Answered),
        _ => return Ok(()),
    };
    match send_intro(
        &identity,
        account,
        &instance,
        chain,
        Some(device),
        cid,
        what,
    )
    .await
    {
        Ok(size) => {
            d(|direct| {
                direct
                    .sessions
                    .get_mut(&cid)
                    .map(|session| session.stage = next)
            });
            count_out(account, Some(&cid), size);
            Ok(())
        }
        Err(error) => {
            pcp::log(&format!(
                "chat: a connection to {} was given up: {error}",
                name(account)
            ));
            drop_session(&identity, &cid).await
        }
    }
}

/// The data channel of `cid` is open: this side's `hello`, which names the
/// two DTLS fingerprints the page read from the descriptions it applied.
pub async fn rtc_open(cid: &str, fp_local: Vec<u8>, fp_remote: Vec<u8>) -> Result<()> {
    let cid = cid_of(cid)?;
    let Ok(identity) = identity() else {
        return Ok(());
    };
    let _guard = lock().await;
    let ready = d(|direct| {
        direct
            .sessions
            .get(&cid)
            .is_some_and(|session| matches!(session.stage, Stage::Offered | Stage::Answered))
    });
    let (Ok(fp_local), Ok(fp_remote), true) = (
        <[u8; 32]>::try_from(fp_local),
        <[u8; 32]>::try_from(fp_remote),
        ready,
    ) else {
        return drop_session(&identity, &cid).await;
    };
    let (me, version, device) = with(|core| (core.me, core.my_version(), core.device));
    let signed = hello::make_hello(
        &identity,
        me,
        version,
        device,
        rand::bytes::<32>()?,
        fp_local,
        fp_remote,
    );
    d(|direct| {
        if let Some(session) = direct.sessions.get_mut(&cid) {
            session.mine = Some(signed.hello.clone());
            session.stage = Stage::Hello;
        }
    });
    frame(&cid, &ChatWire::Hello(signed));
    Ok(())
}

pub async fn rtc_closed(cid: &str) -> Result<()> {
    let cid = cid_of(cid)?;
    let Some(session) = d(|direct| direct.sessions.remove(&cid)) else {
        return Ok(());
    };
    let Ok(identity) = identity() else {
        return Ok(());
    };
    let _guard = lock().await;
    gone(&identity, session.account, session.stage == Stage::Verified).await
}

/// One frame of the channel `cid`.
pub async fn rtc_frame(cid: &str, bytes: Vec<u8>) -> Result<()> {
    let cid = cid_of(cid)?;
    let Ok(identity) = identity() else {
        return Ok(());
    };
    let _guard = lock().await;
    match d(|direct| direct.sessions.get(&cid).map(|session| session.stage)) {
        Some(Stage::Hello) => handshake(&identity, &cid, &bytes).await,
        Some(Stage::Verified) => channel(&identity, &cid, &bytes).await,
        // No such connection, or one whose channel the page never said was open.
        _ => Ok(()),
    }
}

/// BEFORE THE CHANNEL IS VERIFIED: `hello` and `proof`, and nothing else.
async fn handshake(identity: &Identity, cid: &Cid, bytes: &[u8]) -> Result<()> {
    let Some((account, device, mine, theirs)) = d(|direct| {
        direct.sessions.get(cid).and_then(|session| {
            Some((
                session.account,
                session.device,
                session.mine.clone()?,
                session.theirs.clone(),
            ))
        })
    }) else {
        return Ok(());
    };
    let refuse = |why: String| {
        pcp::log(&format!(
            "chat: the channel to {} was not verified and is closed: {why}",
            name(account)
        ));
    };
    match schema::open(Carrier::Handshake, bytes) {
        Ok((ChatWire::Hello(signed), None)) => {
            if theirs.is_some() {
                return Ok(());
            }
            if signed.hello.device != device {
                refuse(
                    "its hello is of another device than the one that was introduced".to_string(),
                );
                return drop_session(identity, cid).await;
            }
            // (A key version this device has not pinned yet: the chain's row is read, once.)
            if with(|core| core.pin_at(account, signed.hello.version).is_none()) {
                if let Some(row) = engine::chain_keys(&[account]).await?.remove(0) {
                    engine::take_row(identity, account, &row).await?;
                }
            }
            let Some(pin) = with(|core| core.pin_at(account, signed.hello.version)) else {
                refuse("its hello names a key that is not pinned".to_string());
                return drop_session(identity, cid).await;
            };
            if let Err(error) = hello::verify_hello(&mine, &signed, &pin) {
                refuse(format!("{error:?}"));
                return drop_session(identity, cid).await;
            }
            let proof = hello::make_proof(identity, &mine, &signed.hello);
            d(|direct| {
                direct
                    .sessions
                    .get_mut(cid)
                    .map(|session| session.theirs = Some(signed.hello))
            });
            frame(cid, &ChatWire::Proof(proof));
            Ok(())
        }
        Ok((ChatWire::Proof(proof), None)) => {
            let ok = theirs.as_ref().and_then(|theirs| {
                with(|core| core.pin_at(account, theirs.version))
                    .map(|pin| hello::verify_proof(&mine, theirs, &proof, &pin))
            });
            match ok {
                Some(Ok(())) => now_verified(identity, cid, account).await,
                other => {
                    refuse(format!("its proof: {other:?}"));
                    drop_session(identity, cid).await
                }
            }
        }
        // Anything else before the proof is not looked at.
        _ => Ok(()),
    }
}

async fn now_verified(identity: &Identity, cid: &Cid, account: Account) -> Result<()> {
    let now = pcp::now_ms();
    let me = with(|core| core.me);
    d(|direct| {
        if let Some(session) = direct.sessions.get_mut(cid) {
            session.stage = Stage::Verified;
            session.verified_ms = now;
        }
    });
    changed(&[0; 16]);
    changed(&conv::dm(me, account));
    engine::offer_waiting(identity).await?;
    engine::receipts_over(identity, account).await
}

/// A frame of a verified channel.
async fn channel(identity: &Identity, cid: &Cid, bytes: &[u8]) -> Result<()> {
    let Some(account) = d(|direct| direct.sessions.get(cid).map(|session| session.account)) else {
        return Ok(());
    };
    let me = with(|core| core.me);
    let (message, call) = match schema::open(Carrier::Channel, bytes) {
        Ok(opened) => opened,
        Err(refused) => {
            pcp::log(&format!(
                "chat: a frame of {} was dropped: {refused:?}",
                name(account)
            ));
            return Ok(());
        }
    };
    if call.is_some() || account == me {
        return Ok(());
    }
    match message {
        ChatWire::Mail(_) => mail(identity, cid, account, bytes, Carrier::Channel).await,
        ChatWire::Part(part) => match d(|direct| {
            direct
                .sessions
                .get_mut(cid)
                .map(|session| session.parts.push(part))
        }) {
            Some(Ok(Some(whole))) => mail(identity, cid, account, &whole, Carrier::Parts).await,
            _ => Ok(()),
        },
        ChatWire::Ack(ack) => {
            for id in &ack.ids {
                engine::acked(identity, id, account).await?;
            }
            Ok(())
        }
        ChatWire::Typing(typing) => {
            let member = with(|core| match core.groups.get(&typing.conv) {
                Some(group) => group.is_member(account) && group.is_member(me),
                None => {
                    typing.conv == conv::dm(me, account)
                        && core.convs.get(&typing.conv).is_some_and(|row| !row.request)
                }
            });
            if member {
                emit().typing(hex(&typing.conv), name(account), typing.on);
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

/// Mail a verified channel brought: placed like any mail. From another
/// account it is acknowledged ON THE CHANNEL (no receipt, no transaction).
async fn mail(
    identity: &Identity,
    cid: &Cid,
    account: Account,
    bytes: &[u8],
    carrier: Carrier,
) -> Result<()> {
    let source = Source::Peer(account);
    let (placed, id) = engine::place_from(identity, bytes, carrier, source).await?;
    if let Placed::Dropped(why) = placed {
        if why != engine::COPY {
            pcp::log(&format!("chat: mail of a channel was dropped: {why}"));
        }
    }
    let has =
        matches!(placed, Placed::Stored | Placed::Held) || placed == Placed::Dropped(engine::COPY);
    if let (true, Some(id)) = (has, id) {
        frame(cid, &ChatWire::Ack(wire::Ack { ids: vec![id] }));
    }
    Ok(())
}

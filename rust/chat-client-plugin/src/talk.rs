//! THE MESSAGES OF PUBLIC ROOMS ON THIS DEVICE (code name `talk`: the
//! registry's public rooms, which are not the app rooms of [`crate::rooms`]).
//!
//! A room's lines and notes are never on chain. Each device keeps what it
//! took of a room in a [`HeldRoom`] (`chat_core::held`), which is pure:
//! it judges, bounds and orders, and answers WHAT TO WRITE after each
//! call. This module is its caller on a device, and nothing more:
//!
//! - THE STORE. One sealed table, `Talk`: a row is one `RoomRow` of one
//!   room (its head, a slot or a mark), kept under the room's name and the
//!   row's number. A room is read alone by its numbers: the head says the
//!   highest in use, which is never more than three times what the room
//!   keeps and two. What one call says to write is written together, or
//!   not at all ([`Batch`]).
//! - HOW MUCH. A room keeps at most `chat_core::wire::ROOM_KEEP` slots,
//!   whatever its caller asks for ([`open`]): the value holds what it
//!   is handed to that. The device stops keeping a room by [`close`],
//!   which removes its rows and takes it out of memory.
//! - MEMORY. A room that was read stays in memory until it is closed,
//!   another account signs in or the device is locked; the store is what is
//!   true. IT IS KEPT THERE BY WHOSE IT IS AND ITS NAME ([`Place`]): the
//!   rows of a room are one account's, sealed under its seed, and a
//!   room read for one account is never found by a call of another.
//!   A CALL ASKS WHOSE IT IS WHEN ITS TURN HAS COME, not when it began:
//!   where another account signed in while it waited, or the device was
//!   locked, it is no call of the account that began it, and it reads
//!   and changes nothing of that account's.
//!   A CALL THAT CHANGED A ROOM IN MEMORY AND DID NOT SEE ITS
//!   WRITE COME BACK forgets the room here, and the next call reads it
//!   again from its rows: the write failed, or the call itself was
//!   dropped where it waited (the runtime drops the task of a request
//!   that is withdrawn). The host serves what a plugin asks of its store
//!   in the order it was asked, so the rows read then are those after
//!   that write, whether it was applied or not.
//! - ONE CALL AT A TIME changes a room: a call that changes one waits
//!   for its turn, so the rows of two calls are written in the order the
//!   value changed. (A turn is given on when its holder is done, or is
//!   dropped: every call that waits is woken then, and nothing waits by
//!   a clock.)
//!
//! WHAT THE CHAIN SAYS OF A WRITER IS HANDED IN ([`Writer`]: its key row,
//! its standing, the room's settings for the line's time). Nothing here
//! reads the chain, and nothing here is a method of the plugin's
//! interface: a page hands in nothing that is believed.
//!
//! THE ROOM IS THE ONE A RECORD CAME IN FOR, said by the caller with
//! each record ([`take_line`], [`take_note`]) and with each ask of a
//! peer ([`answer`]): the room of the link it
//! came over, never the room the record itself names. What is read of
//! the writer is read for that room, and says so; a record signed for
//! another room is dropped by the judge, and a reading made for another
//! room or another date than the record's judges nothing
//! (`chat_core::held::Why::ReadForAnother`). An ask that names another
//! room than its link's is answered from no room, and counted in none.
//!
//! WHAT IS HANDED IN FOR A RECORD IS MADE BY [`reads`], from the rows of
//! the chain as the caller read them: the room's policy (the service's
//! table 13, `chat_wire::policy`), the writer's key row, and whether it
//! is a member, since when, and whether it is banned. Membership as it
//! is now (IN THE NETWORK'S OWN ROOM, which has no member rows, every
//! account is a member from the room's making, no wait applies, and the
//! ban is the only standing: [`reads`] says so, no caller does); the
//! settings and the writer's rights as they stood at the
//! record's own date; a record dated before the policy's log reaches
//! could not be checked and is refused; and so is one of a writer of
//! which the chain has no key row. (A note by a right its author held
//! at the note's date is not asked for its author's membership now:
//! only a ban voids it. `chat_core::room`.)
//!
//! THE KEYS HANDED IN ARE THOSE OF THE VERSION A RECORD NAMES, as the
//! chain has them now ([`Keys`]): the ones in force, or an earlier
//! version that the chain keeps, with the time it was replaced; under
//! such a one the judge takes only history from before that time. AND
//! WITH THE TIME THAT VERSION WAS SET: under no version does the judge
//! take what is dated before its keys were, less the window of the
//! clocks (`chat_core::room::Dropped::BeforeKey`). A
//! version the chain keeps no longer, or does not have, is no key row:
//! the record is refused (`chat_core::held::Writer`,
//! `chat_wire::keys`). TWO LIMITS STAND, said in `chat_core::room`:
//! eight settings of new keys cut a device that comes later off from
//! all its account signed before, an administrator's deletes and pins
//! among it; and the holder of a replaced key still signs notes dated
//! into that key's time.
//!
//! WORK. Where a room asks for work, the caller also reads the block a
//! line names as what its work starts from, and hands it in
//! ([`Chain::start`]); the judge checks the work, no page does. A line
//! of the user's own is given its work here, within a constant number
//! of tries ([`WORK_TRIES`]). NO ROOM CAN ASK FOR WORK YET: the service
//! refuses an effort other than 0 until the chain's read of a final
//! block's id is built.
//!
//! AN OWN RECORD IS DATED NO EARLIER THAN THE CHAIN LETS IT STAND
//! ([`write_line`], [`write_note`]). The judge reads a record by what
//! stood at its own date, and a device's clock may be behind the
//! chain's: a line dated five seconds before its writer joined is the
//! line of one who had not joined, on every device and for good. So the
//! writer keeps the judge's rule on its own records ([`own_floor`]): no
//! earlier than the room's making; no earlier than the newest change of
//! the room's policy, from which on what is read for a date is what
//! stands now (a seat given is such a change); and, but for a note made
//! by a right, no earlier than the writer's joining and the wait the
//! room asks. A DELETE IS DATED NO EARLIER THAN THE LINE IT NAMES, AND
//! A PIN AFTER THE PIN THAT HOLDS (`chat_core::held`).
//!
//! AND AN OWN LINE IS DATED SO THAT A DEVICE THAT COMES LATER TAKES IT.
//! Such a device holds a writer's lines to its rate BY THEIR DATES (ten
//! and then one an interval, in any stretch of time), where a device
//! that is there counts them as they arrive. While the date the chain
//! asks for is ahead of the clock, every line would carry that one
//! date: the devices that are there would take them, and one that
//! comes later would leave all but ten. So a line is dated no earlier
//! than the rate admits one more by the dates of the writer's own lines
//! that this device holds (`HeldRoom::admits`): the eleventh line of a
//! date stands an interval after it, the twelfth two.
//!
//! WHERE THE DATE SO ASKED FOR LIES FURTHER AHEAD OF THE CLOCK THAN THE
//! JUDGE'S WINDOW, NOTHING IS WRITTEN, and the refusal says which of
//! the three it is ([`NotYet`]): the account's wait is not over; the
//! room was made or its settings changed later than this device's clock
//! reaches; or the room's rate. Within the window the record is dated
//! ahead of the device's clock, as the judge lets any writer date one.
//!
//! No clock runs here either: every call is handed the time, and a room
//! asks its peers when one comes ([`peer_came`]), never by a timer.

use crate::engine::identity;
use crate::rand;
use crate::store::{self, Talk};
use chat_core::clear::{room_line_work_of, sign_room_line, sign_room_note};
use chat_core::held::{HeldRoom, Outcome, Reads, Refused, Writer, Writes};
use chat_core::keys::{Key, PinnedKey};
use chat_core::room::{Earlier, Standing, Start, WorkAsked, RIGHT_DELETE, RIGHT_PIN};
use chat_core::wire::{
    self, Account, RoomAnswer, RoomAsk, RoomImage, RoomLine, RoomLineSigned, RoomName, RoomNote,
    RoomNoteSigned, RoomRefused, RoomRow, RoomRowWhat, RoomWork, ROOM_LIVE_WINDOW_MS, ROOM_ROWS,
};
use chat_core::work::Work;
use chat_core::{Id, Identity};
use chat_wire::keys::{named, KeyRow, Named};
use chat_wire::policy::{Policy, Read as Stood, Seat};
use psibase_client_plugin::{Batch, Error, Result};
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, VecDeque};
use std::future::Future;
use std::pin::Pin;
use std::task::{Context, Poll, Waker};

/// WHERE A ROOM STANDS IN MEMORY: under the chat signing key of the
/// identity whose rows it was read from, and its name. (The key is the
/// account's on this device for as long as its seed is; another account
/// has another.)
type Place = (Key, RoomName);

fn place_of(identity: &Identity, room: &RoomName) -> Place {
    (identity.public().sign, room.clone())
}

thread_local! {
    static ROOMS: RefCell<BTreeMap<Place, HeldRoom>> = const { RefCell::new(BTreeMap::new()) };
    /// A call is changing a room, and the calls that wait for their turn.
    static CHANGING: Cell<bool> = const { Cell::new(false) };
    static WAITING: RefCell<VecDeque<Waker>> = const { RefCell::new(VecDeque::new()) };
}

/// The turn of one call that changes a room: given on when it is dropped.
/// EVERY CALL THAT WAITS IS WOKEN THEN, in the order they came, and each
/// takes the turn or waits again. (A call that was dropped where it
/// waited is woken to no effect. Were only the first in the queue woken
/// and that one gone, the calls behind it would wait until some other
/// call happened to end a turn.)
struct Turn(());

impl Drop for Turn {
    fn drop(&mut self) {
        let _ = CHANGING.try_with(|changing| changing.set(false));
        let waiting = WAITING.try_with(|waiting| std::mem::take(&mut *waiting.borrow_mut()));
        for next in waiting.unwrap_or_default() {
            next.wake();
        }
    }
}

struct Wait;

impl Future for Wait {
    type Output = Turn;
    fn poll(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Turn> {
        if CHANGING.with(|changing| changing.replace(true)) {
            WAITING.with(|waiting| waiting.borrow_mut().push_back(context.waker().clone()));
            Poll::Pending
        } else {
            Poll::Ready(Turn(()))
        }
    }
}

/// Another account signs in, or the device is locked: nothing of a room
/// stays in memory.
pub fn forget() {
    ROOMS.with(|rooms| rooms.borrow_mut().clear());
}

fn broken() -> Error {
    Error::new("the store on this device: a public room's rows are not what was written")
}

// ---------------------------------------------------------------- the store

/// The room as its rows say; none: the device keeps nothing of it.
async fn read(identity: &Identity, room: &RoomName) -> Result<Option<HeldRoom>> {
    let row = |bytes: Vec<u8>| wire::unpack_exact::<RoomRow>(&bytes).map_err(|_| broken());
    let name = room.as_str();
    let Some(head) = store::get::<Talk>(identity, &store::key_talk(name, 0)).await? else {
        return Ok(None);
    };
    let head = row(head)?;
    let RoomRowWhat::Head(said) = &head.what else {
        return Err(broken());
    };
    // (As many slots as it keeps, as many marks of each of their two
    // sets, and the row a call puts before it drops another.)
    // NEVER MORE ROWS THAN ANY ROOM HAS, whatever the head says it keeps:
    // the bound of this reading is a constant, not the row's own word.
    let top = said.top;
    if top > ROOM_ROWS || top > said.keep.saturating_mul(3).saturating_add(2) {
        return Err(broken());
    }
    let mut rows = vec![head];
    for n in 1..=top {
        if let Some(bytes) = store::get::<Talk>(identity, &store::key_talk(name, n)).await? {
            rows.push(row(bytes)?);
        }
    }
    HeldRoom::from_rows(room, rows).map(Some).ok_or_else(broken)
}

/// What a call said to write, together.
async fn write(identity: &Identity, room: &RoomName, writes: Writes) -> Result<()> {
    if writes.put.is_empty() && writes.drop.is_empty() {
        return Ok(());
    }
    let name = room.as_str();
    let mut batch = Batch::new();
    for n in &writes.drop {
        batch = batch.erase::<Talk>(&store::place::<Talk>(identity, &store::key_talk(name, *n)));
    }
    for row in &writes.put {
        let plain = wire::pack(row).map_err(|_| broken())?;
        let own = store::key_talk(name, row.n);
        batch = batch.put(&store::sealed::<Talk>(identity, &own, &plain)?);
    }
    if batch.commit().await? {
        Ok(())
    } else {
        Err(broken())
    }
}

// ----------------------------------------------------------------- memory

/// The device keeps nothing of the room that a call names.
fn none() -> Error {
    Error::new("this device keeps nothing of that room")
}

/// The room is in memory, read from its rows if it was not; false: the
/// device keeps nothing of it. For the call whose turn it is: no row is
/// read while another call writes.
async fn load(identity: &Identity, room: &RoomName) -> Result<bool> {
    let place = place_of(identity, room);
    if ROOMS.with(|rooms| rooms.borrow().contains_key(&place)) {
        return Ok(true);
    }
    let Some(held) = read(identity, room).await? else {
        return Ok(false);
    };
    ROOMS.with(|rooms| rooms.borrow_mut().insert(place, held));
    Ok(true)
}

/// Something read of a room, or changed in what it only remembers; none:
/// the device keeps nothing of it.
///
/// A READ WAITS FOR NO WRITE. Of a room that a call is changing, whose
/// write has not come back ([`Ahead`]), what is read is the room as
/// changed: what the judge made of the records. If that write fails,
/// the room is read again from its rows, and a page or a peer was told,
/// for that moment, of a change the device did not keep; the records
/// are new to it when they come again. (A read waits for a turn only
/// where the room is not in memory, to read its rows.)
async fn look_if<R>(room: &RoomName, read: impl FnOnce(&mut HeldRoom) -> R) -> Result<Option<R>> {
    let mut place = place_of(&*identity()?, room);
    if !ROOMS.with(|rooms| rooms.borrow().contains_key(&place)) {
        let _turn = Wait.await;
        // (Whose call this is, is asked when its turn has come.)
        let identity = identity()?;
        place = place_of(&identity, room);
        if !load(&identity, room).await? {
            return Ok(None);
        }
    }
    ROOMS.with(|rooms| Ok(rooms.borrow_mut().get_mut(&place).map(read)))
}

/// The same of a room that the device keeps.
async fn look<R>(room: &RoomName, read: impl FnOnce(&mut HeldRoom) -> R) -> Result<R> {
    look_if(room, read).await?.ok_or_else(none)
}

/// A room in memory that MAY BE AHEAD OF ITS ROWS: a call is changing it,
/// and its write has not come back. Dropped before it has (the write
/// failed, or the call was dropped where it waited), this forgets the
/// room from memory: the next call reads it again from its rows, which
/// are what is true.
struct Ahead<'a> {
    place: &'a Place,
    written: bool,
}

impl Drop for Ahead<'_> {
    fn drop(&mut self) {
        if self.written {
            return;
        }
        let _ = ROOMS.try_with(|rooms| {
            if let Ok(mut rooms) = rooms.try_borrow_mut() {
                rooms.remove(self.place);
            }
        });
    }
}

/// A call that changes a room: the value changes, and what it says to
/// write is written before the call's answer is given. Unless the write
/// came back, the room is forgotten from memory ([`Ahead`]) before the
/// turn is given on.
///
/// WHOSE CALL IT IS, IS ASKED WHEN ITS TURN HAS COME. While it waited,
/// another account may have signed in, or the device was locked: then
/// it fails, or is that account's call, and nothing of the account that
/// began it is read or written by it.
async fn change<R>(room: &RoomName, call: impl FnOnce(&mut HeldRoom) -> (R, Writes)) -> Result<R> {
    // (A device that is locked waits for no turn.)
    identity()?;
    let _turn = Wait.await;
    let identity = identity()?;
    if !load(&identity, room).await? {
        return Err(none());
    }
    let place = place_of(&identity, room);
    // (Made after the turn, so dropped before it.)
    let mut ahead = Ahead {
        place: &place,
        written: false,
    };
    let (answer, writes) = ROOMS.with(|rooms| {
        let mut rooms = rooms.borrow_mut();
        Ok::<_, Error>(call(rooms.get_mut(&place).ok_or_else(none)?))
    })?;
    write(&identity, room, writes).await?;
    ahead.written = true;
    Ok(answer)
}

// -------------------------------------------------------------- the calls

/// The device keeps the room from now on, at most `keep` slots of it:
/// AT MOST `chat_core::wire::ROOM_KEEP`, and at least 2, whatever the
/// caller says (`HeldRoom::new` holds it there). `made_here`: this device
/// made the room. `made_s`: THE TIME THE CHAIN SAYS THE ROOM WAS MADE,
/// in seconds (the room row's `created`). Whether it is new here: of a
/// room that is kept already nothing changes.
///
/// A ROOM OF THE NAME THAT WAS MADE AT ANOTHER TIME IS NOT THIS ONE. A
/// name is free again when its room is closed on chain; where the device
/// keeps a room of the name with another making, that room is gone: its
/// rows are dropped with the one write that puts the new head, and the
/// room is new here. (Until a caller opens the room so, nothing that is
/// read for the chain's room is taken into the one that is kept:
/// `chat_core::held::Why::ReadForAnother`.)
pub async fn open(room: &RoomName, keep: u32, made_here: bool, made_s: u32) -> Result<bool> {
    if !room.is_name() {
        return Err(Error::new("that is no room's name"));
    }
    identity()?;
    let _turn = Wait.await;
    let identity = identity()?;
    let made_ms = u64::from(made_s) * 1000;
    let place = place_of(&identity, room);
    let (held, writes) = match load(&identity, room).await? {
        false => HeldRoom::new(room.clone(), keep, made_here, made_ms),
        true => {
            let was = ROOMS.with(|rooms| rooms.borrow_mut().remove(&place)).ok_or_else(none)?;
            if was.made_ms() == made_ms {
                ROOMS.with(|rooms| rooms.borrow_mut().insert(place, was));
                return Ok(false);
            }
            // (Out of memory until the write is back: if it does not
            // come back, the room is read again from its rows.)
            was.another(keep, made_here, made_ms)
        }
    };
    write(&identity, room, writes).await?;
    ROOMS.with(|rooms| rooms.borrow_mut().insert(place, held));
    Ok(true)
}

/// THE DEVICE KEEPS THE ROOM NO LONGER: every row of it is removed, in
/// one write for an ordinary room, and nothing of it stays in memory.
/// (The rows are removed by their numbers, up to the highest that the
/// room's head says and never beyond what a room can use; OF A HEAD THAT
/// CANNOT BE READ, every number a room can use: a head whose row does
/// not open, or opens and is no head. So a room whose rows are not what
/// was written is closed like any other, and can be opened anew. Where
/// the head's row could not be read at all, the answer is that the room
/// was kept.)
pub async fn close(room: &RoomName) -> Result<bool> {
    identity()?;
    let _turn = Wait.await;
    let identity = identity()?;
    let name = room.as_str();
    let head = store::read_sealed::<Talk>(&identity, &store::key_talk(name, 0)).await?;
    let Some(head) = head else {
        return Ok(false);
    };
    if place_of(crate::engine::identity()?.as_ref(), room) != place_of(&identity, room) {
        return Err(Error::new("Account changed."));
    }
    let said = match head.ok().and_then(|bytes| wire::unpack_exact::<RoomRow>(&bytes).ok()) {
        Some(RoomRow { what: RoomRowWhat::Head(head), .. }) => Some(head.top),
        _ => None,
    };
    // (Out of memory first: if the write does not come back, the room is
    // read again from its rows.)
    let place = place_of(&identity, room);
    ROOMS.with(|rooms| rooms.borrow_mut().remove(&place));
    let mut top = said.unwrap_or(ROOM_ROWS).min(ROOM_ROWS);
    loop {
        // A damaged head has no trustworthy high water mark. Its bounded
        // sweep may exceed a single host write. Erase from the end and
        // leave row zero for the final commit so an interrupted cleanup
        // can be retried. A readable room retains its atomic close.
        let first = if said.is_none() {
            (top + 1).saturating_sub(psibase_client_plugin::page::MAX_WRITES as u32)
        } else {
            0
        };
        let mut batch = Batch::new();
        for n in first..=top {
            batch = batch.erase::<Talk>(&store::place::<Talk>(&identity, &store::key_talk(name, n)));
        }
        if !batch.commit().await? {
            return Err(broken());
        }
        if first == 0 {
            return Ok(true);
        }
        if place_of(crate::engine::identity()?.as_ref(), room) != place {
            return Err(Error::new("Account changed."));
        }
        top = first - 1;
    }
}

/// A line reached this device AS IT WAS WRITTEN. `room`: THE ROOM IT
/// CAME IN FOR, the room of the link it came over; what the line itself
/// names is checked against it and chooses nothing (a line signed for
/// another room is dropped: `Dropped::OtherRoom`). `by`: what the chain
/// says of its author in that room for the line's own date ([`reads`]).
/// What became of it, and whether it is handed on to the neighbours.
/// (What was written before comes in an answer to an ask of this
/// device, [`take_answer`], and by no other door: a line dated in the
/// past that comes by itself is out of its time.)
pub async fn take_line(
    room: &RoomName,
    line: &RoomLine,
    by: &Writer,
    now_ms: u64,
) -> Result<(Outcome, bool)> {
    change(room, |held| {
        let took = held.take_line(line, by, now_ms);
        ((took.what, took.pass_on), took.writes)
    })
    .await
}

/// A note on a message reached this device as it was written. `room`:
/// the room it came in for, as of a line.
pub async fn take_note(
    room: &RoomName,
    note: &RoomNote,
    by: &Writer,
    now_ms: u64,
) -> Result<(Outcome, bool)> {
    change(room, |held| {
        let took = held.take_note(note, by, now_ms);
        ((took.what, took.pass_on), took.writes)
    })
    .await
}

/// THE EARLIEST DATE AN OWN RECORD OF `account` MAY CARRY, by what the
/// chain says now, in milliseconds. The judge reads a record by what
/// stood at the record's date, and its writer makes it by what stands
/// now. So: NO EARLIER THAN THE ROOM'S MAKING, AND THAN THE NEWEST
/// CHANGE OF THE ROOM'S POLICY (a wait or admins-only set or lifted,
/// work asked, a seat given), from which on what is read for a date is
/// what stands now; AND NO EARLIER THAN THE ACCOUNT'S JOINING AND THE
/// WAIT the room asks for now. In the network's own room there is
/// neither joining nor wait ([`membership`]).
///
/// `right`: for a note, the right that lets one be made of another's
/// message. OF AN ACCOUNT THAT HOLDS IT NOW the judge asks neither
/// membership nor a wait, and neither is asked here. (An account that
/// does not hold it makes a note only of a line of its own, as a
/// member.)
///
/// WITH IT, WHICH OF THE TWO HOLDS THE DATE UP: the wait, where the
/// joining and the wait end later than the room's making and its newest
/// change; else those.
fn own_floor(chain: &Chain, account: Account, right: Option<u32>) -> (u64, NotYet) {
    let made_ms = u64::from(chain.made_s) * 1000;
    let floor = made_ms.max(chain.policy.changed_ms());
    let (settings, seats) = chain.policy.now();
    let holds = |right: u32| {
        let its = |seat: &Seat| seat.account == account && seat.rights & right != 0;
        seats.iter().any(its)
    };
    if right.is_some_and(holds) {
        return (floor, NotYet::Changed);
    }
    let (_, joined_s, wait_s) = membership(chain, settings.wait_s);
    let waited = u64::from(joined_s) * 1000 + u64::from(wait_s) * 1000;
    match waited > floor {
        true => (waited, NotYet::Wait),
        false => (floor, NotYet::Changed),
    }
}

/// WHY NOTHING OF THE USER'S OWN IS WRITTEN NOW: the date the record
/// would carry lies further ahead of this device's clock than the
/// judge's window, and every device would refuse it as one out of its
/// time. ONE WORD FOR EACH CAUSE, and the refusal's text is the word's
/// ([`NotYet::text`]): a caller tells the user what is true.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotYet {
    /// The account's wait in the room is not over: its joining and the
    /// wait the room asks end later than that.
    Wait,
    /// The room was made, or its settings or seats changed, at a time
    /// of the chain's that lies later than that: this device's clock is
    /// behind the chain's.
    Changed,
    /// The room's rate: by the dates of the account's own lines that
    /// this device holds, its next line is not due until later than
    /// that.
    Rate,
}

impl NotYet {
    /// The refusal's text.
    pub const fn text(self) -> &'static str {
        match self {
            NotYet::Wait => {
                "this account writes nothing in that room yet: its wait there is not over"
            }
            NotYet::Changed => {
                "nothing is written in that room yet: it was made or changed later than this device's clock reaches"
            }
            NotYet::Rate => {
                "this account writes no line in that room yet: by the room's rate its next line is not due"
            }
        }
    }

    fn refusal<T>(self) -> Result<T> {
        Err(Error::new(self.text()))
    }
}

/// The date an own record is given at `now_ms`: the clock's, and no
/// earlier than `floor` ([`own_floor`]). WHERE THE FLOOR LIES FURTHER
/// AHEAD OF THE CLOCK THAN THE JUDGE'S WINDOW, NOTHING IS WRITTEN: every
/// device would refuse the record, as one out of its time. The refusal
/// says what holds the floor there.
fn dated((floor, held_by): (u64, NotYet), now_ms: u64) -> Result<u64> {
    if floor > now_ms.saturating_add(ROOM_LIVE_WINDOW_MS) {
        return held_by.refusal();
    }
    Ok(now_ms.max(floor))
}

/// A line of the user's own, written now: dated and naming as the room
/// says (`HeldRoom::to_write`), signed with the chat key, and taken as any
/// other line is. `author_version`: the version of the user's key row
/// that signs; `chain`: what the chain says of the room and of the user
/// in it now, from which what the judge is handed is made FOR THE DATE
/// THE LINE IS GIVEN ([`reads`]). The line, to be handed to the
/// neighbours if it was kept and passed on.
///
/// ITS DATE is the clock handed in, AND NO EARLIER THAN WHAT THE CHAIN
/// SAYS LETS A LINE OF THIS ACCOUNT STAND ([`own_floor`]): a device's
/// clock may be behind the chain's. AND NO EARLIER THAN THE ROOM'S RATE
/// ADMITS ONE MORE LINE OF THIS ACCOUNT BY THE DATES of its own lines
/// that the device holds (`HeldRoom::admits`, at the interval the chain
/// says now): the rule a device that comes later takes them by. Where
/// the date lies further ahead than the judge's window, nothing is
/// written, and the refusal says why ([`NotYet`]).
///
/// WHERE THE ROOM ASKS FOR WORK (the effort in force at the line's
/// date), the work is done here, over the line as it will be signed and
/// from the block handed in ([`Chain::start`]): the newest final block
/// the caller read. At most [`WORK_TRIES`] tries; if none of them is
/// work, nothing is written and the caller may call again (a new line
/// has other random bytes, so other tries).
#[allow(clippy::too_many_arguments)]
pub async fn write_line(
    room: &RoomName,
    author: Account,
    author_version: u32,
    chain: &Chain<'_>,
    now_ms: u64,
    said: Said,
) -> Result<(RoomLine, Outcome, bool)> {
    let identity = identity()?;
    let nonce = rand::bytes::<16>()?;
    let from_ms = dated(own_floor(chain, author, None), now_ms)?;
    let every_ms = u64::from(chain.policy.every_ms);
    let write = look(room, |held| held.to_write(held.admits(author, from_ms, every_ms))).await?;
    if write.at_ms > now_ms.saturating_add(ROOM_LIVE_WINDOW_MS) {
        return NotYet::Rate.refusal();
    }
    let Reads::Writer(by) = reads(chain, author, author_version, write.at_ms) else {
        return Err(Error::new(
            "the chain does not say what holds for a line of this account written now",
        ));
    };
    let by = &by;
    let line = RoomLineSigned {
        room: room.clone(),
        nonce,
        author,
        author_version,
        at_ms: write.at_ms,
        tick: write.tick,
        expire: said.expire,
        reaction: said.reaction,
        parents: write.parents,
        work: RoomWork::default(),
        text: said.text,
        reply_to: said.reply_to,
        image: said.image,
    };
    let line = worked(line, &by.work)?;
    let line = sign_room_line(&identity, line)
        .map_err(|_| Error::new("that cannot be a line of a public room"))?;
    let (what, pass_on) = take_line(room, &line, by, now_ms).await?;
    Ok((line, what, pass_on))
}

/// The tries one call makes to find a line's work: enough for an effort
/// of 8 bits all but always, and for one of 12 about two times in three.
pub const WORK_TRIES: u32 = 4096;

/// The line with the work its room asks for; as it is where none is asked.
fn worked(mut line: RoomLineSigned, asked: &WorkAsked) -> Result<RoomLineSigned> {
    if asked.effort == 0 {
        return Ok(line);
    }
    let Some(start) = asked.start else {
        return Err(Error::new("the room asks for work and no block was read"));
    };
    line.work.block = start.block;
    let of = room_line_work_of(&line)
        .map_err(|_| Error::new("that cannot be a line of a public room"))?;
    let found = Work::new(&start.id).find(&of, asked.effort, 0, WORK_TRIES);
    line.work.nonce = found.ok_or_else(|| Error::new("no work was found in this call"))?;
    Ok(line)
}

/// What the user says in a line of their own.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Said {
    pub text: String,
    pub reply_to: Option<Id>,
    /// 0: a line of text; else a reaction (`RoomLineSigned::reaction`).
    pub reaction: u8,
    pub image: Option<RoomImage>,
    /// Seconds after which the line ends by its writer's wish; 0: none.
    pub expire: u32,
}

/// What the user says in a note of their own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Noted {
    /// The line with this id is taken back.
    Delete(Id),
    /// This message is the pinned one; none: nothing is pinned.
    Pin(Option<Id>),
}

/// A NOTE OF THE USER'S OWN, written now: a line is taken back, or the
/// pin is set. Dated as the room says (`HeldRoom::to_delete`,
/// `HeldRoom::to_pin`): by the clock handed in, and no earlier than
/// what the chain says lets a note of this account stand
/// ([`own_floor`]); A DELETE NEVER BEFORE THE LINE IT NAMES, a pin after
/// the pin that holds. A delete of a line of the user's own that the
/// device holds shows the line to be the user's and needs no right;
/// every other note is made by a right, which the judge reads for the
/// note's date. Signed with the chat key, and taken as any other note
/// is: what the judge said of it is in the result (a note by a right
/// that the account does not hold is dropped here, as on every device).
/// The note, to be handed to the neighbours if it was kept and passed
/// on.
pub async fn write_note(
    room: &RoomName,
    author: Account,
    author_version: u32,
    chain: &Chain<'_>,
    now_ms: u64,
    said: Noted,
) -> Result<(RoomNote, Outcome, bool)> {
    let identity = identity()?;
    let right = match said {
        Noted::Delete(_) => RIGHT_DELETE,
        Noted::Pin(_) => RIGHT_PIN,
    };
    let at_ms = dated(own_floor(chain, author, Some(right)), now_ms)?;
    let noting = look(room, |held| match said {
        Noted::Delete(id) => held.to_delete(at_ms, author, id),
        Noted::Pin(message) => held.to_pin(at_ms, message),
    })
    .await?;
    let Reads::Writer(by) = reads(chain, author, author_version, noting.at_ms) else {
        return Err(Error::new(
            "the chain does not say what holds for a note of this account written now",
        ));
    };
    let note = RoomNoteSigned {
        room: room.clone(),
        author,
        author_version,
        at_ms: noting.at_ms,
        tick: noting.tick,
        what: noting.what,
    };
    let note = sign_room_note(&identity, note)
        .map_err(|_| Error::new("that cannot be a note of a public room"))?;
    let (what, pass_on) = take_note(room, &note, &by, now_ms).await?;
    Ok((note, what, pass_on))
}

/// The chain says that `author` is banned from the room, has left it or
/// was removed: what this device holds of its lines is dropped, and
/// shown and given to nobody (`HeldRoom::wipe`). NOTHING HERE READS THE
/// CHAIN: the caller that does calls this.
pub async fn wipe(room: &RoomName, author: Account) -> Result<()> {
    change(room, |held| ((), held.wipe(author))).await
}

/// The time is `now_ms`: the lines whose end has come are lines no longer.
pub async fn at(room: &RoomName, now_ms: u64) -> Result<()> {
    change(room, |held| ((), held.at(now_ms))).await
}

/// AN ASK, AND THE PEERS IT GOES TO: a bit a peer's number. The caller
/// sends it to each of them and to nobody else, and hands it back with
/// each answer ([`take_answer`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToAsk {
    pub ask: RoomAsk,
    pub peers: u64,
}

/// The peer numbered `from`, alone.
fn alone(from: u32) -> u64 {
    1u64.checked_shl(from).unwrap_or(0)
}

/// THE ASKS THAT ARE DUE NOW. First, of each peer that was asked nothing
/// for a window of this device's clock (its count of asks was spent, or
/// it said that it answers no more: [`refused`]) and whose window has
/// passed by `now_ms`: what a peer that comes is asked, each ask to that
/// peer alone (`HeldRoom::again`). Then the ask that is due for every
/// peer, if one is. THIS IS WHERE THE WINDOW IS LOOKED AT: when the
/// device asks, which is at an event, never by a timer.
fn due(held: &mut HeldRoom, peers: u32, now_ms: u64, most: u32) -> Vec<ToAsk> {
    let again = held.again(peers, now_ms, most);
    let again = again.into_iter().map(|(from, ask)| ToAsk {
        ask,
        peers: alone(from),
    });
    let mut asks: Vec<ToAsk> = again.collect();
    if let Some(ask) = held.ask(peers, now_ms, most) {
        let peers = held.goes_to(&ask);
        asks.push(ToAsk { ask, peers });
    }
    asks
}

/// A PEER CAME, numbered `from` by the caller (a number under
/// `chat_core::wire::ROOM_ASK_PEERS`): WHAT TO ASK, AND WHOM. The peer
/// that came is asked, and it alone: the notes made since, the lines
/// written since (at most `most` lines an answer), what the peers that
/// stay are waited for, and what they were asked in vain. NO PEER THAT
/// STAYS IS ASKED ANYTHING BECAUSE ANOTHER CAME (`HeldRoom::peer_came`).
/// A PEER'S COMING GIVES NO COUNT BACK: one that was asked as often as
/// a peer is asked in a window, or that said it answers no more, is
/// asked nothing at its coming until that window has passed. Last: the
/// asks that are due whoever comes ([`next_ask`]), the first ask of a
/// device that had nobody to ask until now among them. Nothing here
/// goes by a timer.
pub async fn peer_came(
    room: &RoomName,
    from: u32,
    peers: u32,
    now_ms: u64,
    most: u32,
) -> Result<Vec<ToAsk>> {
    look(room, |held| {
        let its = held.peer_came(from, now_ms, most);
        let its = its.into_iter().map(|ask| ToAsk {
            ask,
            peers: alone(from),
        });
        let mut asks: Vec<ToAsk> = its.collect();
        asks.extend(due(held, peers, now_ms, most));
        asks
    })
    .await
}

/// PEER `from` WILL ANSWER NOTHING: it left, or the request to it came
/// to nothing. No ask waits for it. ([`next_ask`] says what to ask
/// then.)
pub async fn peer_left(room: &RoomName, from: u32, now_ms: u64) -> Result<()> {
    change(room, |held| ((), held.peer_left(from, now_ms))).await
}

/// PEER `from` SAID THAT IT ANSWERS NO MORE FOR NOW: its word came over
/// its link in the place of an answer (`chat_core::wire::RoomRefused`).
/// `room`: THE ROOM OF THAT LINK; a word that names another room is no
/// word for this one, and nothing is done for it (false). Else no ask
/// waits for that peer, as of one that left, and THIS DEVICE ASKS IT
/// NOTHING MORE until one window of its own clock has passed from
/// `now_ms` (`HeldRoom::refused`): not what is due for every peer, and
/// nothing at its coming. The other peers are asked as before
/// ([`next_ask`] says what to ask them then, and asks this peer again
/// when its window has passed).
pub async fn refused(room: &RoomName, word: &RoomRefused, from: u32, now_ms: u64) -> Result<bool> {
    if word.room != *room {
        return Ok(false);
    }
    change(room, |held| (true, held.refused(from, now_ms))).await
}

/// What to ask next, and whom, after an answer was taken, a peer left
/// or a peer said that it answers no more; none: nothing new now. (An
/// ask that is open is not said again.) Among them, each to its peer
/// alone: what a peer is asked that was asked nothing for a window and
/// whose window has passed. (For the caller that links devices: such a
/// peer is asked WHETHER OR NOT IT IS LINKED NOW, since the room knows
/// how many numbers were given out and not who is there. An ask said
/// here for a peer that is gone is answered with [`peer_left`], or the
/// asks that peer was taken into wait for it.)
pub async fn next_ask(room: &RoomName, peers: u32, now_ms: u64, most: u32) -> Result<Vec<ToAsk>> {
    look(room, |held| due(held, peers, now_ms, most)).await
}

/// The answer to an ask of peer number `from` (the caller's number for
/// it, as in [`peer_came`]), from what a page of this device reads.
/// `room`: THE ROOM OF THE LINK THE ASK CAME OVER. The room an ask names
/// chooses nothing: AN ASK THAT NAMES ANOTHER ROOM THAN ITS LINK'S IS
/// REFUSED ([`Refused::OtherRoom`]) before any room is looked at, AND
/// IS COUNTED NOWHERE. (A peer linked for one room is answered from no
/// other room the device keeps, and its asks spend nothing of the peer
/// that has its number there.)
/// COUNTED: in one window of this device's clock (an hour) a peer is
/// given no more answers than give it twice all that the device keeps,
/// and never fewer than eight comings take (`HeldRoom::answer_to`,
/// `chat_core::wire::room_window_answers`), and its coming again gives
/// none back.
/// Asking on, it is refused in one word, [`Refused::Enough`]: the
/// caller hands the peer that word in place of an answer
/// (`Refused::word`), and the peer asks this device nothing more until
/// a window of its own clock has passed ([`refused`]). An ask over the
/// link of a room the device keeps nothing of is refused in the word
/// for another room too, and the peer is told nothing.
pub async fn answer(
    room: &RoomName,
    ask: &RoomAsk,
    from: u32,
    peers: u32,
    now_ms: u64,
    wait_ms: u64,
) -> Result<std::result::Result<RoomAnswer, Refused>> {
    if ask.room != *room {
        return Ok(Err(Refused::OtherRoom));
    }
    let give = |held: &mut HeldRoom| held.answer_to(from, ask, peers, now_ms, wait_ms);
    let answer = look_if(room, give).await?;
    Ok(answer.unwrap_or(Err(Refused::OtherRoom)))
}

/// What became of an answer: of each of its notes and each of its lines,
/// and the next ask for the peer that gave it, if it may hold more notes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answered {
    pub notes: Vec<Outcome>,
    pub lines: Vec<Outcome>,
    pub more: Option<RoomAsk>,
}

/// The answer of peer number `from` to an ask this device made: the ask is
/// handed back with it, and the answer is taken only if that ask is open
/// for that peer, once. `writer`: what the chain says of an author IN THE
/// ROOM OF THE ASK, by its account and key version, for a record's own
/// date, and of the block a line names (the last number; 0 for a note):
/// what [`reads`] makes of the chain's rows, or that nothing is known of
/// it yet ([`Reads::NotYet`]: the caller reads of it and hands the
/// answer in again). ONE ANSWER AN ASK: while an answer waits so, it is
/// that answer that is taken, and of another answer of that peer to
/// that ask nothing is judged (`HeldRoom::take_answer`); the caller
/// keeps no count of a peer's answers. Nothing of an answer is handed
/// on.
pub async fn take_answer(
    ask: &RoomAsk,
    answer: &RoomAnswer,
    from: u32,
    now_ms: u64,
    writer: impl Fn(Account, u32, u64, u32) -> Reads,
) -> Result<Answered> {
    change(&ask.room, |held| {
        let took = held.take_answer(ask, answer, from, now_ms, writer);
        let answered = Answered {
            notes: took.notes,
            lines: took.lines,
            more: took.more,
        };
        (answered, took.writes)
    })
    .await
}

/// A line as a page reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub id: Id,
    pub author: Account,
    pub at_ms: u64,
    pub tick: u16,
    pub reaction: u8,
    pub text: String,
    pub reply_to: Option<Id>,
    pub image: Option<RoomImage>,
    /// Something before this line is missing.
    pub gap: bool,
}

/// What a page reads of a room at `now_ms`: its lines in order, the
/// pinned message's id, and what lies before the oldest line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Read {
    pub lines: Vec<Line>,
    pub pinned: Option<Id>,
    pub earlier: Earlier,
}

/// `peers` and `wait_ms`: the peers there are to ask, and how long a
/// request stays open, as the caller reads them (no timer here).
/// WHILE EVERY PEER THERE IS TO ASK IS SHUT (each was asked as often as
/// one peer is asked in a window, or said that it answers no more:
/// [`refused`]), `earlier` is `Earlier::NotNow` with the earliest time
/// of this device's clock at which one of them is asked again: neither
/// "more" nor "nothing earlier". A reading asks nothing, at that time
/// or after: the caller asks what is due ([`next_ask`]) at its next
/// event after it.
pub async fn page(room: &RoomName, peers: u32, now_ms: u64, wait_ms: u64) -> Result<Read> {
    look(room, |held| Read {
        lines: held
            .lines(now_ms)
            .into_iter()
            .map(|line| Line {
                id: line.id,
                author: line.author,
                at_ms: line.at_ms,
                tick: line.tick,
                reaction: line.reaction,
                text: line.text.to_string(),
                reply_to: line.reply_to,
                image: line.image.cloned(),
                gap: line.gap,
            })
            .collect(),
        pinned: held.pin(now_ms).map(|(id, _)| id),
        earlier: held.earlier(peers, now_ms, wait_ms),
    })
    .await
}

// ----------------------------------------------- what the chain says

/// What the chain says of a room and of one account in it, as the caller
/// read it now.
#[derive(Debug, Clone, Copy)]
pub struct Chain<'a> {
    /// The room these rows are of.
    pub room: &'a RoomName,
    /// The room's policy row, unpacked.
    pub policy: &'a Policy,
    /// The account's key row as the chain has it now. None: the chain
    /// has no key row of that account.
    pub keys: Option<Keys<'a>>,
    /// Whether the account is a member of the room now, and the time of
    /// the block in which it joined, in seconds. (Of the network's own
    /// room, which has no member rows, neither is read: [`reads`].)
    pub member: bool,
    pub joined_s: u32,
    /// The time of the block that made the room, in seconds (the room
    /// row's `created`): which room of the name these rows are of
    /// ([`open`]).
    pub made_s: u32,
    /// Whether the account is banned from the room now.
    pub banned: bool,
    /// For a line, where the room asked for work at the line's date: the
    /// block the line names, if the chain has a FINAL block of that
    /// number (`chat_core::room::Start`). Else none.
    pub start: Option<Start>,
}

/// An account's chat keys as its row on chain says them
/// (`chat_wire::keys`).
#[derive(Debug, Clone, Copy)]
pub struct Keys<'a> {
    /// The keys in force.
    pub in_force: &'a KeyRow,
    /// The versions before them that the row keeps, as it keeps them.
    pub earlier: &'a [KeyRow],
}

/// The keys of one version as the judge takes them; none: what the row
/// says is no pair of keys.
fn pinned(account: Account, row: &KeyRow) -> Option<PinnedKey> {
    Some(PinnedKey {
        account,
        version: row.version,
        enc: row.enc_key.as_slice().try_into().ok()?,
        sign: row.sign_key.as_slice().try_into().ok()?,
    })
}

/// Whether the account is a member of the room, the time it joined in
/// seconds, and the wait that applies to it, where the room's settings
/// say a wait of `wait_s`. As the chain's rows say; and OF THE NETWORK'S
/// OWN ROOM, which has no member rows: a member from the room's making,
/// with no wait ([`reads`]).
fn membership(chain: &Chain, wait_s: u32) -> (bool, u32, u32) {
    match chain.room.as_str() == chat_wire::DEFAULT_ROOM {
        true => (true, chain.made_s, 0),
        false => (chain.member, chain.joined_s, wait_s),
    }
}

/// WHAT THE JUDGE IS HANDED for a record of `account` dated `at_ms`
/// that names `version` of its author's keys: THE KEYS OF THAT VERSION,
/// in force or earlier, with the time that version was set, and for an
/// earlier one the time it was replaced
/// (a version the chain keeps no longer, or does not have: no key row);
/// membership and the ban as they are now (nothing more is taken of a
/// writer that left or is banned; what the device holds of it already
/// is dropped by [`wipe`], which the caller that reads the chain calls),
/// the room's settings and the account's rights as they stood at `at_ms`,
/// the interval of the rate as it is now, and the work asked at
/// `at_ms` with the block handed in. Dated before the policy's log
/// reaches: it could not be checked, and nothing is guessed. No key row:
/// the chain has no such writer. The one place that turns the chain's
/// rows into a [`Writer`], which says the room and the date it is for.
///
/// THE NETWORK'S OWN ROOM (`chat_wire::DEFAULT_ROOM`) HAS NO MEMBER
/// ROWS. There every account is a member from the room's making, no
/// wait applies, and the ban list is the only standing: whatever the
/// caller read of membership for it is not used, and the wait its
/// policy says is not either.
pub fn reads(chain: &Chain, account: Account, version: u32, at_ms: u64) -> Reads {
    let Some(keys) = chain.keys else {
        return Reads::NoKey;
    };
    // (The keys of that version, and so the time THAT VERSION was set.)
    let (row, replaced_ms) = match named(version, keys.in_force, keys.earlier) {
        Named::InForce => (keys.in_force, None),
        Named::Earlier { row, replaced_at } => (row, Some(u64::from(replaced_at) * 1000)),
        Named::Gone => return Reads::NoKey,
    };
    let Some(key) = pinned(account, row) else {
        return Reads::NoKey;
    };
    let Stood::Stood(stood) = chain.policy.at(account, at_ms) else {
        return Reads::BeyondReach;
    };
    let (member, joined_s, wait_s) = membership(chain, stood.settings.wait_s);
    Reads::Writer(Writer {
        room: chain.room.clone(),
        at_ms,
        made_ms: u64::from(chain.made_s) * 1000,
        key,
        replaced_ms,
        set_ms: u64::from(row.set_at) * 1000,
        standing: Standing {
            member,
            joined_ms: u64::from(joined_s) * 1000,
            removed: chain.banned,
            rights: stood.rights,
        },
        admins_only: stood.settings.admins_only,
        wait_ms: u64::from(wait_s) * 1000,
        timer: stood.settings.timer_s,
        every_ms: u64::from(chain.policy.every_ms),
        work: WorkAsked {
            effort: stood.settings.effort,
            start: chain.start,
        },
    })
}

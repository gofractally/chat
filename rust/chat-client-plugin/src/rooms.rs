//! Public rooms. Authenticated prepared queries pin each admission decision to a
//! single registry read. The peer link authenticates the relay, never the author.
use crate::{
    engine::{account, emit, hex, id_of, identity, name, with},
    rand,
    room_pql::{access, browse, detail, peers},
};
use chat_client_api::{Room, RoomImage, RoomPost};
use chat_core::{
    clear,
    schema::{self, Carrier, ChatWire},
    wire::{self, RoomLine},
    Id, PinnedKey,
};
use psibase::AccountNumber;
use psibase_client_plugin::{
    self as pcp, host, page::cursor_of, Batch, Connection, Edge, Error, Page, PageInfo, Result,
    Table,
};
use psio::graphql::prepared::Answer;
use psio::{to_key, to_pssz, PsszPack, PsszUnpack, ToPsszSchema};
mod mentions;
pub use mentions::{room_badges, room_follow, room_follows, room_seen, room_unread};
mod tangle;
use tangle::{frontier, stamp};
pub use tangle::{room_missing, room_tips};
pub use work::{room_report_work, room_set_work, room_work, room_work_head};

type Access = access::DataRoomAccess;

fn read<T>(answer: std::result::Result<Answer<T>, &str>) -> Result<T> {
    match answer.map_err(Error::new)? {
        Answer::Data {
            data: Some(d),
            errors,
        } if errors.is_empty() => Ok(d),
        Answer::Data { errors, .. } => Err(Error::new(
            errors
                .into_iter()
                .next()
                .map(|e| e.message)
                .unwrap_or_else(|| "No registry answer".into()),
        )),
        Answer::OtherDefinitions => Err(Error::new("Room registry version mismatch")),
        Answer::Refused(why) => Err(Error::new(why)),
    }
}
macro_rules! query {
    ($module:ident, $vars:expr) => {{
        let request = $vars.request().map_err(Error::new)?;
        read($module::read(&host::query_as(host::PQL, request).await?))?
    }};
}
mod work;
macro_rules! card {
    ($v:expr) => {{
        let c = $v;
        let r = c.room;
        Room {
            name: r.name,
            title: r.title,
            description: r.description,
            picture: r.picture,
            accent: r.accent,
            creator: r.creator.to_string(),
            admins: r.admins.into_iter().map(|a| a.to_string()).collect(),
            created: r.created,
            members: r.members,
            bans: r.bans,
            joined: c.joined,
            banned: c.banned,
            images: c.images,
            slow: c.slow,
            work_target: c.work_target,
            work_since: c.work_since,
            work_revision: c.work_revision,
        }
    }};
}
fn missing() -> Error {
    Error::new("No room registry result")
}
pub async fn rooms(
    prefix: String,
    mine: bool,
    first: u32,
    after: Option<String>,
) -> Result<Connection<Room>> {
    let page = query!(
        browse,
        browse::Variables {
            prefix,
            mine,
            first: first.clamp(1, 50) as i32,
            after: after.unwrap_or_default()
        }
    )
    .room_browse
    .ok_or_else(missing)?;
    let info = page.page_info;
    Ok(Connection {
        edges: page
            .edges
            .into_iter()
            .map(|e| Edge {
                node: card!(e.node),
                cursor: e.cursor,
            })
            .collect(),
        page_info: PageInfo {
            has_next_page: info.has_next_page,
            has_previous_page: info.has_previous_page,
            start_cursor: info.start_cursor.unwrap_or_default(),
            end_cursor: info.end_cursor.unwrap_or_default(),
        },
        block: 0,
    })
}
pub async fn room(name: String) -> Result<Option<Room>> {
    Ok(query!(detail, detail::Variables { name })
        .room_card
        .map(|v| card!(v)))
}
pub async fn room_peers(name: String, limit: u32) -> Result<Vec<String>> {
    let start = u64::from_le_bytes(rand::bytes()?);
    let muted = muted().await?;
    let mut peers = query!(
        peers,
        peers::Variables {
            name,
            start,
            limit: limit.clamp(1, 50) as i32
        }
    )
    .room_peers
    .ok_or_else(missing)?;
    peers.retain(|s| !muted.contains(s));
    Ok(peers)
}
async fn access(room: &str, accounts: Vec<String>) -> Result<Vec<Access>> {
    let len = accounts.len();
    query!(
        access,
        access::Variables {
            name: room.into(),
            accounts
        }
    )
    .room_access
    .filter(|rows| rows.len() == len)
    .ok_or_else(missing)
}
/// One room, one access read. Always check the reader, even when all
/// candidates are local mutes. Preserve the spelling used by the transport.
pub async fn room_routes(room: String, accounts: Vec<String>) -> Result<Vec<String>> {
    if !(1..=12).contains(&accounts.len()) {
        return Err(Error::new("Choose 1 to 12 candidate peers"));
    }
    let canonical = accounts
        .iter()
        .map(|who| account(who).map(name))
        .collect::<Result<Vec<_>>>()?;
    let snapshot = access(&room, canonical.clone()).await?;
    let mut excluded = muted().await?;
    excluded.push(name(user()));
    let mut routes = Vec::new();
    for ((spelling, who), key) in accounts.into_iter().zip(canonical).zip(snapshot) {
        if key.eligible && !excluded.contains(&who) {
            excluded.push(who);
            routes.push(spelling);
        }
    }
    Ok(routes)
}

pub async fn room_eligible(room: String, who: String) -> Result<bool> {
    let canonical = name(account(&who)?);
    Ok(!muted().await?.contains(&canonical) && access(&room, vec![canonical]).await?[0].eligible)
}
async fn submit(room: String, method: &str, args: Vec<u8>) -> Result<()> {
    let mut tx = host::transaction();
    tx.add(method, args);
    tx.submit().await?;
    with(|c| c.transactions += 1);
    emit().room_changed(room);
    Ok(())
}
pub async fn room_create(
    name: String,
    title: String,
    description: String,
    accent: u16,
) -> Result<()> {
    submit(
        name.clone(),
        "createRoom",
        to_pssz(&(
            name,
            title,
            description,
            Vec::<u8>::new(),
            accent,
            None::<AccountNumber>,
        )),
    )
    .await
}
pub async fn room_join(name: String) -> Result<()> {
    submit(name.clone(), "joinRoom", to_pssz(&(name,))).await
}
pub async fn room_leave(name: String) -> Result<()> {
    submit(name.clone(), "leaveRoom", to_pssz(&(name.clone(),))).await?;
    mentions::leave(name).await
}
pub async fn room_policy(name: String, images: bool, slow: u32) -> Result<()> {
    submit(name.clone(), "setPolicy", to_pssz(&(name, images, slow))).await
}
pub async fn room_ban(name: String, subject: String, banned: bool) -> Result<()> {
    submit(
        name.clone(),
        if banned { "ban" } else { "unban" },
        to_pssz(&(name, AccountNumber::new(account(&subject)?))),
    )
    .await
}

// Device-local and account scoped. Blocks only exist behind a retained, eligible
// signed post. A reservation includes the image before its first chunk arrives.
const BUDGET: u32 = 16 * 1024 * 1024;
const MAX_PAGE: u32 = 32;
#[derive(PsszPack, PsszUnpack, ToPsszSchema)]
struct Mutes {
    user: u64,
    accounts: Vec<String>,
}
pcp::table!(Mutes as "local/v2/RoomMutes",persistent,u64,|r|r.user);
fn user() -> u64 {
    with(|c| c.me)
}
async fn muted() -> Result<Vec<String>> {
    Ok(Table::<Mutes>::new()
        .get(&user())
        .await?
        .map_or_else(Vec::new, |r| r.accounts))
}
pub async fn room_mutes() -> Result<Vec<String>> {
    muted().await
}
pub async fn room_mute(who: String, muted: bool) -> Result<()> {
    let user = user();
    let target = account(&who)?;
    let who = name(target);
    if target == user {
        return Err(Error::new("Choose another account"));
    }
    let table = Table::<Mutes>::new();
    loop {
        let old = table.get(&user).await?;
        let mut accounts = old.as_ref().map_or_else(Vec::new, |r| r.accounts.clone());
        accounts.retain(|a| *a != who);
        if muted {
            if accounts.len() >= 1024 {
                return Err(Error::new("Mute list full"));
            }
            accounts.push(who.clone());
        }
        if table
            .put_if(&Mutes { user, accounts }, old.as_ref())
            .await?
        {
            return Ok(());
        }
    }
}
#[derive(PsszPack, PsszUnpack, ToPsszSchema)]
struct Meter {
    user: u64,
    revision: u64,
    used: u32,
}
pcp::table!(Meter as "local/v2/RoomMeter",persistent,u64,|r|r.user);
#[derive(PsszPack, PsszUnpack, ToPsszSchema)]
struct Log {
    user: u64,
    room: String,
    ms: u64,
    id: Id,
    bytes: Vec<u8>,
}
pcp::table!(Log as "local/v2/RoomLog",persistent,(u64,String,u64,Id),|r|(r.user,r.room.clone(),r.ms,r.id));
#[derive(PsszPack, PsszUnpack, ToPsszSchema)]
struct ById {
    normal: bool,
    author: u64,
    generation: Option<u32>,
    invalid: bool,
    user: u64,
    room: String,
    id: Id,
    ms: u64,
}
pcp::table!(ById as "local/v2/RoomId",persistent,(u64,String,Id),|r|(r.user,r.room.clone(),r.id));
#[derive(PsszPack, PsszUnpack, ToPsszSchema)]
struct Time {
    user: u64,
    room: String,
    author: u64,
    ms: u64,
    id: Id,
}
pcp::table!(Time as "local/v2/RoomTime",persistent,(u64,String,u64,u64,Id),|r|(r.user,r.room.clone(),r.author,r.ms,r.id));
#[derive(PsszPack, PsszUnpack, ToPsszSchema)]
struct Age {
    observed: u64,
    spend: Option<(u32, Id)>,
    user: u64,
    room: String,
    author: u64,
    ms: u64,
    id: Id,
    cid: Vec<u8>,
    cost: u32,
}
pcp::table!(Age as "local/v2/RoomAge",persistent,(u64,u64,Id,String),|r|(r.user,r.ms,r.id,r.room.clone()));
#[derive(PsszPack, PsszUnpack, ToPsszSchema)]
struct Block {
    user: u64,
    cid: Vec<u8>,
    refs: u32,
    bytes: Vec<u8>,
}
pcp::table!(Block as "local/v2/RoomBlock",persistent,(u64,Vec<u8>),|r|(r.user,r.cid.clone()));

pub async fn room_usage() -> Result<u32> {
    Ok(Table::<Meter>::new()
        .get(&user())
        .await?
        .map_or(0, |m| m.used))
}
fn malformed() -> Error {
    Error::new("Invalid signed room post")
}
fn unpack(room: &str, bytes: &[u8]) -> Result<RoomLine> {
    if bytes.len() > 3072 {
        return Err(malformed());
    }
    match schema::open(Carrier::Room, bytes)
        .map_err(|_| malformed())?
        .0
    {
        ChatWire::RoomLine(line) if line.line.room == room => Ok(line),
        _ => Err(malformed()),
    }
}
fn check(post: &RoomLine, access: &Access, now: u64) -> Result<Id> {
    let l = &post.line;
    if !access.eligible {
        return Err(Error::new("Room member required"));
    }
    if !access.images && l.image.is_some() {
        return Err(Error::new("Images are disabled in this room"));
    }
    if l.observed_ms < u64::from(access.created) * 1000 || l.at_ms > now.saturating_add(120000) {
        return Err(Error::new("Invalid room post time"));
    }
    let key = PinnedKey {
        account: l.author,
        version: access.version,
        enc: [0; 33],
        sign: access
            .signing
            .as_slice()
            .try_into()
            .map_err(|_| malformed())?,
    };
    clear::verified_room_id(post, &key).map_err(|_| malformed())
}
fn display(id: Id, post: RoomLine, bytes: Vec<u8>, pending: bool) -> RoomPost {
    let l = post.line;
    RoomPost {
        mentioned: mentions::mentioned(&l),
        room: l.room,
        id: hex(&id),
        author: name(l.author),
        at_ms: l.at_ms,
        tick: l.tick,
        observed_ms: l.observed_ms,
        spent_at: l.spent_at,
        reaction: l.reaction,
        parents: l.parents.iter().map(|p| hex(p)).collect(),
        pending,
        receipt: l.receipt,
        text: l.text,
        reply_to: l.reply_to.map(|id| hex(&id)),
        image: l.image.map(|r| RoomImage {
            cid: r.cid.to_vec(),
            size: r.size,
            mime: r.mime,
        }),
        bytes,
    }
}
fn id(bytes: Vec<u8>) -> Result<Id> {
    bytes.try_into().map_err(|_| malformed())
}
// The index reservation covers the PSSZ row metadata, keys and raw-block
// header at the maximum room name length. The retention test measures both
// keys and values, including the separate per-account meter.
fn charge(bytes: usize, image: u32) -> u32 {
    bytes as u32 + image + 1280
}
// Test the entire exclusion interval, not just the latest entry. An older
// backfill is subject to the same rule as the next live post.
async fn rate(user: u64, l: &wire::RoomLineSigned, slow: u32) -> Result<()> {
    if slow == 0 {
        return Ok(());
    }
    let gap = u64::from(slow) * 1000;
    let key = (
        user,
        l.room.clone(),
        l.author,
        l.observed_ms.saturating_sub(gap),
        [u8::MAX; 16],
    );
    let page = Table::<Time>::new()
        .range(Page::after(1, cursor_of(&to_key(&key))))
        .await?;
    if page.edges.iter().any(|e| {
        let t = &e.node;
        t.user == user
            && t.room == l.room
            && t.author == l.author
            && t.ms.abs_diff(l.observed_ms) < gap
    }) {
        return Err(Error::new(format!(
            "Slow mode: allow {slow} seconds between posts"
        )));
    }
    Ok(())
}
async fn log(user: u64, room: &str, id: Id) -> Result<Option<Log>> {
    let Some(index) = Table::<ById>::new()
        .get(&(user, room.to_owned(), id))
        .await?
    else {
        return Ok(None);
    };
    Table::<Log>::new()
        .get(&(user, room.to_owned(), index.ms, id))
        .await
}
async fn evict(meter: &Meter, need: u32) -> Result<()> {
    let user = meter.user;
    let first = (user, 0u64, [0u8; 16], String::new());
    let rows = Table::<Age>::new()
        .range(Page::after(24, cursor_of(&to_key(&first))))
        .await?;
    let mut freed = 0;
    let mut batch = Batch::new();
    let mut refs = std::collections::BTreeMap::<Vec<u8>, u32>::new();
    let mut rooms = std::collections::BTreeMap::new();
    for row in rows.edges {
        let age = row.node;
        if age.user != user {
            break;
        }
        batch = work::evict(batch, &age).await?;
        let name = age.room;
        if !rooms.contains_key(&name) {
            rooms.insert(name.clone(), frontier(&name).await?);
        }
        if let Some(f) = rooms.get_mut(&name) {
            f.forget(age.id)
        }
        batch = batch
            .erase::<Log>(&(user, name.clone(), age.ms, age.id))
            .erase::<ById>(&(user, name.clone(), age.id))
            .erase::<Time>(&(user, name.clone(), age.author, age.observed, age.id))
            .erase::<Age>(&(user, age.ms, age.id, name));
        if !age.cid.is_empty() {
            *refs.entry(age.cid).or_default() += 1;
        }
        freed += age.cost;
        if freed >= need {
            break;
        }
    }
    if freed == 0 {
        if Table::<Meter>::new()
            .get(&user)
            .await?
            .is_some_and(|r| r.revision == meter.revision)
        {
            return Err(Error::new("Room cache index missing"));
        }
        return Ok(());
    }
    for f in rooms.values() {
        batch = batch.put(f)
    }
    for (cid, n) in refs {
        let key = (user, cid);
        let Some(mut block) = Table::<Block>::new().get(&key).await? else {
            continue;
        };
        if block.refs <= n {
            batch = batch.erase::<Block>(&key)
        } else {
            block.refs -= n;
            batch = batch.put(&block);
        }
    }
    let next = Meter {
        user,
        used: meter.used.saturating_sub(freed),
        revision: meter.revision + 1,
    };
    batch.put_if(&next, Some(meter)).commit().await?;
    Ok(())
}
/// None requests a fresh local signature after a concurrent clock advance.
/// No state or work reservation has been committed in that case.
async fn admit(
    room: String,
    from: String,
    bytes: Vec<u8>,
    save: bool,
    local: bool,
    live: bool,
    quote: Option<chat_client_api::RoomWork>,
) -> Result<Option<RoomPost>> {
    let user = user();
    let post = unpack(&room, &bytes)?;
    let l = &post.line;
    let author = name(l.author);
    let from = name(account(&from)?);
    let muted = muted().await?;
    if muted.contains(&author) || muted.contains(&from) {
        return Err(Error::new("Muted room participant"));
    }
    let principals = if author == from {
        vec![author]
    } else {
        vec![author, from]
    };
    let keys = access(&room, principals).await?;
    if keys.get(1).is_some_and(|key| !key.eligible) {
        return Err(Error::new("Relay must belong to the room"));
    }
    let id = check(&post, &keys[0], pcp::now_ms())?;
    let spend = work::validate(l, id, &keys[0], quote).await?;
    let cost = charge(bytes.len(), l.image.as_ref().map_or(0, |i| i.size));
    loop {
        let old = Table::<Meter>::new().get(&user).await?;
        let mut f = frontier(&room).await?;
        if let Some(prev) = log(user, &room, id).await? {
            if prev.bytes != bytes {
                return Err(Error::new("Conflicting room post id"));
            }
            return Ok(Some(display(id, post, bytes, f.pending(id))));
        }
        if local && stamp(l) <= f.clock {
            return Ok(None);
        }
        rate(user, l, keys[0].slow).await?;
        let (mut batch, loser) = match &spend {
            Some(s) => s.record(local, Batch::new()).await?,
            None => (Batch::new(), None),
        };
        let mut invalid = f.insert(l, id, spend.as_ref()).await?;
        if let Some((loser, ms)) = loser {
            f.forget(loser);
            if !invalid.contains(&(loser, ms)) {
                invalid.push((loser, ms));
            }
        }
        if !save {
            return Ok(Some(display(id, post, bytes, f.pending(id))));
        }
        let used = old.as_ref().map_or(0, |r| r.used);
        if used + cost > BUDGET {
            evict(old.as_ref().ok_or_else(malformed)?, used + cost - BUDGET).await?;
            continue;
        }
        let ms = stamp(l);
        let author = l.author;
        let cid = l.image.as_ref().map_or_else(Vec::new, |i| i.cid.to_vec());
        let next = Meter {
            user,
            used: used + cost,
            revision: old.as_ref().map_or(1, |r| r.revision + 1),
        };
        for &(bad, stamp) in &invalid {
            // Keep the original Age entry for eviction and replay rejection.
            // Clear the signed bytes so no path serves the invalid child.
            if let Some(mut index) = Table::<ById>::new().get(&(user, room.clone(), bad)).await? {
                index.invalid = true;
                batch = batch.put(&index).put(&Log {
                    user,
                    room: room.clone(),
                    ms: stamp,
                    id: bad,
                    bytes: vec![],
                });
            }
        }
        batch = batch
            .put(&f)
            .put_if(&next, old.as_ref())
            .put(&Log {
                user,
                room: room.clone(),
                ms,
                id,
                bytes: bytes.clone(),
            })
            .put(&ById {
                normal: l.reaction == 0,
                author,
                generation: spend.as_ref().map(|s| s.since),
                invalid: false,
                user,
                room: room.clone(),
                ms,
                id,
            })
            .put(&Age {
                observed: l.observed_ms,
                spend: spend.as_ref().map(|s| (s.since, s.previous)),
                user,
                room: room.clone(),
                author,
                ms,
                id,
                cid: cid.clone(),
                cost,
            })
            .put(&Time {
                user,
                room: room.clone(),
                author,
                ms: l.observed_ms,
                id,
            });
        if !cid.is_empty() {
            let mut block = Table::<Block>::new()
                .get(&(user, cid.clone()))
                .await?
                .unwrap_or(Block {
                    user,
                    cid,
                    bytes: vec![],
                    refs: 0,
                });
            block.refs += 1;
            batch = batch.put(&block);
        }
        let (batch, notify) = mentions::record(batch, l, id, live, &invalid).await?;
        if batch.commit().await? {
            if notify {
                emit().room_mention(room.clone(), hex(&id), name(l.author))
            }
            for (bad, _) in invalid {
                emit().room_rejected(room.clone(), hex(&bad))
            }
            return Ok(Some(display(id, post, bytes, f.pending(id))));
        }
    }
}
pub async fn room_post(
    room: String,
    text: Vec<u8>,
    reply_to: Option<String>,
    image: Option<RoomImage>,
) -> Result<RoomPost> {
    room_post_reserved(room, text, reply_to, image, vec![]).await
}
pub async fn room_post_reserved(
    room: String,
    text: Vec<u8>,
    reply_to: Option<String>,
    image: Option<RoomImage>,
    receipt: Vec<u8>,
) -> Result<RoomPost> {
    publish_post(room, text, reply_to, image, receipt, 0).await
}
pub async fn room_react(
    room: String,
    reply_to: String,
    reaction: u8,
    receipt: Vec<u8>,
) -> Result<RoomPost> {
    if !matches!(reaction,1..=6|129..=134) {
        return Err(Error::new("Invalid room reaction"));
    }
    publish_post(room, vec![], Some(reply_to), None, receipt, reaction).await
}
async fn publish_post(
    room: String,
    text: Vec<u8>,
    reply_to: Option<String>,
    image: Option<RoomImage>,
    receipt: Vec<u8>,
    reaction: u8,
) -> Result<RoomPost> {
    // Only the sender must already have the parent. The receiving peer
    // may still be on a newer page of history when this reply arrives.
    let reply_to = match reply_to {
        None => None,
        Some(parent) => {
            let id = id_of(&parent)?;
            if parent != hex(&id)
                || room_get(room.clone(), id.to_vec())
                    .await?
                    .is_none_or(|p| reaction != 0 && p.reaction != 0)
            {
                return Err(Error::new(
                    "Choose an available post in this room to reply to",
                ));
            }
            Some(id)
        }
    };
    let seed = identity()?;
    let (user, version, published) = with(|c| (c.me, c.my_version(), c.published()));
    if !published {
        return Err(Error::new("Publish your Chat keys first"));
    }
    let text = std::str::from_utf8(&text).map_err(|_| malformed())?;
    let image = match image {
        None => None,
        Some(i) => Some(wire::RoomImage {
            cid: i.cid.try_into().map_err(|_| malformed())?,
            size: i.size,
            mime: i.mime,
        }),
    };
    // A peer can commit between reading tips and storing our signed post.
    // Refresh the tips, clock, and chain quote on that race only. Never
    // retry policy refusals or sign a second spend after a successful CAS.
    for _ in 0..4 {
        let quote = if receipt.is_empty() {
            None
        } else {
            Some(work::quote(&room, user, &receipt).await?)
        };
        let spent_at = quote.as_ref().map_or(0, |q| q.now);
        let f = frontier(&room).await?;
        let mut parents: Vec<_> = f
            .eligible()
            .await?
            .into_iter()
            .filter(|id| !f.pending(*id))
            .take(2)
            .collect();
        parents.sort_unstable();
        let observed_ms = pcp::now_ms();
        let ms = f.send_clock(observed_ms)?;
        let post = clear::sign_room_line(
            &seed,
            wire::RoomLineSigned {
                room: room.clone(),
                id: rand::bytes()?,
                author: user,
                author_version: version,
                at_ms: ms >> 16,
                tick: ms as u16,
                observed_ms,
                spent_at,
                parents,
                receipt: receipt.clone(),
                text: text.into(),
                reply_to,
                reaction,
                image: image.clone(),
            },
        )
        .map_err(|_| malformed())?;
        let bytes = schema::pack(&ChatWire::RoomLine(post)).map_err(|_| malformed())?;
        if let Some(saved) =
            admit(room.clone(), name(user), bytes, true, true, false, quote).await?
        {
            return Ok(saved);
        }
    }
    Err(Error::new("Room advanced while signing, retry"))
}
pub async fn room_verify(room: String, from: String, bytes: Vec<u8>) -> Result<RoomPost> {
    admit(room, from, bytes, false, false, false, None)
        .await?
        .ok_or_else(malformed)
}
pub async fn room_remember_live(room: String, from: String, bytes: Vec<u8>) -> Result<RoomPost> {
    admit(room, from, bytes, true, false, true, None)
        .await?
        .ok_or_else(malformed)
}
pub async fn room_remember(room: String, from: String, bytes: Vec<u8>) -> Result<RoomPost> {
    admit(room, from, bytes, true, false, false, None)
        .await?
        .ok_or_else(malformed)
}
async fn visible(room: &str, rows: Vec<Log>) -> Result<Vec<RoomPost>> {
    let muted = muted().await?;
    let mut items = Vec::new();
    let mut authors = Vec::new();
    for row in rows {
        if row.bytes.is_empty() {
            continue;
        }
        let post = unpack(room, &row.bytes)?;
        if row.ms != stamp(&post.line) {
            return Err(malformed());
        }
        let author = name(post.line.author);
        if !muted.contains(&author) {
            let index = authors
                .iter()
                .position(|a| *a == author)
                .unwrap_or_else(|| {
                    authors.push(author);
                    authors.len() - 1
                });
            items.push((row.id, post, row.bytes, index));
        }
    }
    if authors.is_empty() {
        return Ok(vec![]);
    }
    let keys = access(room, authors).await?;
    let f = frontier(room).await?;
    let now = pcp::now_ms();
    Ok(items
        .into_iter()
        .filter_map(|(id, post, bytes, index)| {
            let verified = check(&post, &keys[index], now).ok()?;
            (verified == id).then(|| display(id, post, bytes, f.pending(id)))
        })
        .collect())
}
pub async fn room_get(room: String, bytes: Vec<u8>) -> Result<Option<RoomPost>> {
    let Some(row) = log(user(), &room, id(bytes)?).await? else {
        return Ok(None);
    };
    Ok(visible(&room, vec![row]).await?.pop())
}
pub async fn room_range(
    room: String,
    before_ms: u64,
    before_tick: u16,
    before_id: Vec<u8>,
    limit: u32,
) -> Result<Vec<RoomPost>> {
    let user = user();
    let mut before = (
        user,
        room.clone(),
        if before_ms == 0 {
            u64::MAX
        } else if before_ms > u64::MAX >> 16 {
            return Err(malformed());
        } else {
            (before_ms << 16) | u64::from(before_tick)
        },
        if before_id.is_empty() {
            [0; 16]
        } else {
            id(before_id)?
        },
    );
    let limit = limit.clamp(1, MAX_PAGE);
    let mut page = Vec::new();
    for _ in 0..8 {
        let count = limit - page.len() as u32;
        let rows = Table::<Log>::new()
            .range(Page::before(count, cursor_of(&to_key(&before))))
            .await?;
        let rows: Vec<Log> = rows
            .edges
            .into_iter()
            .rev()
            .map(|e| e.node)
            .take_while(|row| row.user == user && row.room == room)
            .collect();
        let Some(last) = rows.last() else { break };
        before.2 = last.ms;
        before.3 = last.id;
        let done = rows.len() < count as usize;
        page.extend(visible(&room, rows).await?);
        if done || page.len() == limit as usize {
            break;
        }
    }
    Ok(page)
}
fn valid_block(image: &RoomImage, bytes: &[u8]) -> bool {
    bytes.len() == image.size as usize
        && ipfs_client_api::apps::id_of(bytes).as_slice() == image.cid
        && match image.mime.as_str() {
            "image/png" => bytes.starts_with(b"\x89PNG\r\n\x1a\n"),
            "image/jpeg" => bytes.starts_with(&[255, 216, 255]),
            "image/webp" => bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP"),
            _ => false,
        }
}
pub async fn room_image(room: String, id: Vec<u8>) -> Result<Option<Vec<u8>>> {
    let Some(image) = room_get(room, id).await?.and_then(|r| r.image) else {
        return Ok(None);
    };
    Ok(Table::<Block>::new()
        .get(&(user(), image.cid.clone()))
        .await?
        .filter(|b| valid_block(&image, &b.bytes))
        .map(|b| b.bytes))
}
pub async fn room_image_put(room: String, id: Vec<u8>, bytes: Vec<u8>) -> Result<()> {
    let user = user();
    loop {
        let old = Table::<Meter>::new()
            .get(&user)
            .await?
            .ok_or_else(malformed)?;
        let image = room_get(room.clone(), id.clone())
            .await?
            .and_then(|r| r.image)
            .ok_or_else(malformed)?;
        if !valid_block(&image, &bytes) {
            return Err(Error::new("Room image does not match its signed reference"));
        }
        let mut block = Table::<Block>::new()
            .get(&(user, image.cid))
            .await?
            .ok_or_else(malformed)?;
        if block.bytes == bytes {
            return Ok(());
        }
        block.bytes.clone_from(&bytes);
        let next = Meter {
            user,
            used: old.used,
            revision: old.revision + 1,
        };
        if Batch::new()
            .put_if(&next, Some(&old))
            .put(&block)
            .commit()
            .await?
        {
            return Ok(());
        }
    }
}

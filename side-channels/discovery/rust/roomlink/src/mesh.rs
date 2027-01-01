//! Optional public-room federation. Only the local operator supplies link IDs.
//! A remote clock can never extend a lease here by more than one local TTL.
use super::{
    service::{put, Lease},
    wire::{Member, Signal},
};
use psibase::*;
use psio::{from_pssz, to_pssz, PsszPack, PsszUnpack};
use std::collections::{BTreeMap, BTreeSet};

type Link = [u8; 32];
const MIME: &str = "application/x-chat-link-v1";
const MAX_ROUTES: usize = 2048;
const MAX_HOPS: u8 = 8;
const MAX_MAIL: usize = 128;
const MAX_BATCH: usize = 32;
const ROUTES: &[u8] = &[2];
const MAIL: &[u8] = &[3];

#[derive(Clone, PsszPack, PsszUnpack)]
struct Ad {
    app: AccountNumber,
    #[psio(max = 31)]
    room: String,
    member: Member,
    until: u32,
    distance: u8,
}
#[derive(Clone, PsszPack, PsszUnpack)]
pub(super) struct Route {
    via: Link,
    ad: Ad,
}
#[derive(Clone, PsszPack, PsszUnpack)]
struct Message {
    app: AccountNumber,
    #[psio(max = 31)]
    room: String,
    from: u64,
    packet: Signal,
    expires: u32,
    hops: u8,
}
#[derive(Clone, PsszPack, PsszUnpack)]
struct Pending {
    via: Link,
    msg: Message,
}
#[derive(PsszPack, PsszUnpack)]
struct Frame {
    chain: [u8; 32],
    #[psio(max = 2048)]
    ads: Vec<Ad>,
    #[psio(max = 32)]
    messages: Vec<Message>,
}

pub(super) fn valid_room(room: &str) -> bool {
    !room.is_empty()
        && room.len() <= 31
        && room
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
}
pub(super) fn routes(db: &KvHandle, now: u32) -> Vec<Route> {
    let mut routes: Vec<Route> = kv_get_bytes(db, ROUTES)
        .map(|s| from_pssz(&s).unwrap())
        .unwrap_or_default();
    routes.retain(|r| r.ad.until > now);
    routes
}
pub(super) fn extend(routes: &[Route], app: AccountNumber, room: &str, members: &mut Vec<Member>) {
    let mut known: BTreeSet<_> = members.iter().map(|m| m.id).collect();
    for r in routes {
        if members.len() >= 512 {
            break;
        }
        if r.ad.app == app && r.ad.room == room && known.insert(r.ad.member.id) {
            members.push(r.ad.member.clone());
        }
    }
}
fn pending(db: &KvHandle, now: u32) -> Vec<Pending> {
    let mut letters: Vec<Pending> = kv_get_bytes(db, MAIL)
        .map(|s| from_pssz(&s).unwrap())
        .unwrap_or_default();
    letters.retain(|v| v.msg.expires > now);
    letters
}
fn enqueue(letters: &mut Vec<Pending>, via: Link, msg: Message) {
    letters.retain(|v| {
        !(v.msg.app == msg.app
            && v.msg.room == msg.room
            && v.msg.from == msg.from
            && v.msg.packet.peer == msg.packet.peer)
    });
    if letters.len() < MAX_MAIL {
        letters.push(Pending { via, msg });
    }
}
pub(super) fn send(
    db: &KvHandle,
    routes: &[Route],
    app: AccountNumber,
    room: &str,
    from: u64,
    s: &Signal,
    now: u32,
) {
    if let Some(r) = routes
        .iter()
        .find(|r| r.ad.app == app && r.ad.room == room && r.ad.member.id == s.peer)
    {
        let mut letters = pending(db, now);
        enqueue(
            &mut letters,
            r.via,
            Message {
                app,
                room: room.into(),
                from,
                packet: s.clone(),
                expires: now + 12,
                hops: 0,
            },
        );
        kv_put_bytes(db, MAIL, &to_pssz(&letters));
    }
}

type Address = (u64, String, u64);
fn addr(app: AccountNumber, room: &str, id: u64) -> Address {
    (app.value, room.to_owned(), id)
}
fn address(ad: &Ad) -> Address {
    addr(ad.app, &ad.room, ad.member.id)
}
fn learn(
    table: &mut BTreeMap<Address, Route>,
    local: &BTreeSet<Address>,
    via: Link,
    ads: &[Ad],
    now: u32,
) {
    for ad in ads {
        if ad.until <= now
            || ad.until > now.saturating_add(24)
            || ad.distance >= MAX_HOPS
            || ad.app.value == 0
            || !valid_room(&ad.room)
            || ad.member.id & 1 == 0
            || ad.member.key.len() != 33
            || !matches!(ad.member.key[0], 2 | 3)
        {
            continue;
        }
        let dest = address(ad);
        if local.contains(&dest) {
            continue;
        }
        if let Some(old) = table.get(&dest) {
            // Do not replace a live key or let reflected copies refresh time.
            if old.ad.member.key != ad.member.key
                || old.ad.until > ad.until
                || (old.ad.until == ad.until && old.ad.distance <= ad.distance + 1)
            {
                continue;
            }
        } else if table.len() >= MAX_ROUTES {
            continue;
        }
        let mut ad = ad.clone();
        ad.distance += 1;
        table.insert(dest, Route { via, ad });
    }
}

fn exchange(db: &KvHandle, now: u32, via: Link, frame: &Frame) -> Vec<u8> {
    let leases: Vec<Lease> = kv_get_bytes(db, &[0])
        .map(|s| from_pssz(&s).unwrap())
        .unwrap_or_default();
    let mut ads: Vec<_> = leases
        .into_iter()
        .filter(|l| l.until > now)
        .map(|l| Ad {
            app: l.app,
            room: l.room,
            member: l.member,
            until: l.until,
            distance: 0,
        })
        .collect();
    let local: BTreeSet<_> = ads.iter().map(address).collect();
    let mut table: BTreeMap<_, _> = routes(db, now)
        .into_iter()
        .map(|r| (address(&r.ad), r))
        .filter(|(a, _)| !local.contains(a))
        .collect();
    learn(&mut table, &local, via, &frame.ads, now);
    let mut letters = pending(db, now);
    for m in &frame.messages {
        if m.expires <= now
            || m.expires > now.saturating_add(12)
            || m.hops >= MAX_HOPS
            || m.packet.peer == m.from
            || !m.packet.description.starts_with("v=0\r\n")
            || m.packet.description.len() > 3800
        {
            continue;
        }
        let source = addr(m.app, &m.room, m.from);
        // A signal must come from the learned direction of a live member.
        if table.get(&source).map(|r| r.via) != Some(via) {
            continue;
        }
        let dest = addr(m.app, &m.room, m.packet.peer);
        if local.contains(&dest) {
            put(db, m.app, now, m.from, &m.packet, m.expires);
        } else if let Some(route) = table.get(&dest) {
            if route.via != via && m.hops + 1 < MAX_HOPS {
                let mut next = m.clone();
                next.hops += 1;
                enqueue(&mut letters, route.via, next);
            }
        }
    }
    let mut messages = Vec::new();
    letters.retain(|v| {
        if v.via != via || messages.len() >= MAX_BATCH {
            return true;
        }
        messages.push(v.msg.clone());
        false
    });
    let routes: Vec<_> = table.into_values().collect();
    // Split horizon. Forward only public fields, never owner, session or app payload.
    ads.extend(
        routes
            .iter()
            .filter(|r| r.via != via && r.ad.distance < MAX_HOPS)
            .take(MAX_ROUTES - ads.len())
            .map(|r| r.ad.clone()),
    );
    kv_put_bytes(db, ROUTES, &to_pssz(&routes));
    kv_put_bytes(db, MAIL, &to_pssz(&letters));
    to_pssz(&Frame {
        chain: frame.chain,
        ads,
        messages,
    })
}

fn reply(status: u16, body: Vec<u8>) -> Option<HttpReply> {
    Some(HttpReply {
        status,
        contentType: MIME.into(),
        body,
        headers: vec![],
    })
}
pub(super) fn http(request: HttpRequest, socket: Option<i32>) -> Option<HttpReply> {
    if get_sender() != account!("x-http")
        || socket.is_none()
        || request.get_header("origin").is_some()
    {
        return reply(403, vec![]);
    }
    if request.path() != "/link" || request.method != "POST" || request.contentType != MIME {
        return None;
    }
    if !(32..=524320).contains(&request.body.len()) {
        return reply(400, vec![]);
    }
    // The SDK's user-service feature set does not export the XAdmin wrapper.
    let Ok(result) = native::call(
        get_service(),
        account!("x-admin"),
        MethodNumber::from("checkAuth"),
        &to_pssz(&(&request, socket)),
        0,
    ) else {
        return reply(403, vec![]);
    };
    match from_pssz::<Option<HttpReply>>(&result) {
        Ok(None) => (),
        Ok(Some(denied)) => return Some(denied),
        Err(_) => return reply(403, vec![]),
    }
    let via: Link = request.body[..32].try_into().unwrap();
    let status = kv_get::<StatusRow, _>(
        &KvHandle::new(DbId::Native, &[], KvMode::Read),
        &status_key(),
    )
    .unwrap()
    .unwrap();
    let chain = status.chainId;
    let frame = if request.body.len() == 32 {
        Frame {
            chain,
            ads: vec![],
            messages: vec![],
        }
    } else {
        let Ok(f) = from_pssz::<Frame>(&request.body[32..]) else {
            return reply(400, vec![]);
        };
        if f.chain != chain {
            return reply(409, vec![]);
        }
        if f.ads.len() > MAX_ROUTES || f.messages.len() > MAX_BATCH {
            return reply(400, vec![]);
        }
        f
    };
    let db = KvHandle::new(
        DbId::Session,
        &psio::to_key(&get_service()),
        KvMode::ReadWrite,
    );
    subjective_tx! {reply(200,exchange(&db,status.current.time.ticks(),via,&frame))}
}

//! Soft state public-room discovery over negotiated XPeers links.
//! Flood a room digest per site. Fetch changed members only on demand.
//! Neither app messages nor browser session secrets enter these frames.
use super::{
    service::{put, Lease},
    wire::{Member, Signal},
};
use psibase::*;
use psio::{from_pssz, to_pssz, PsszPack, PsszUnpack};
use std::collections::{BTreeMap, BTreeSet};
type Hash = [u8; 32];
const MAX_HOPS: u8 = 8;
const MAX_SITES: usize = 512;
const MAX_MEMBERS: usize = 4096;
const PAGE: usize = 72;
const ROUTES: &[u8] = &[4];
const MAIL: &[u8] = &[5];
const NODE: &[u8] = &[6];
#[derive(Clone, PsszPack, PsszUnpack)]
struct Packet {
    peer: u64,
    data: Vec<u8>,
}
#[derive(Clone, PsszPack, PsszUnpack)]
struct Batch {
    peers: Vec<u64>,
    packets: Vec<Packet>,
}
#[derive(Clone, PsszPack, PsszUnpack)]
struct Ad {
    room: Hash,
    site: u64,
    digest: Hash,
    count: u16,
    until: u32,
    seq: u64,
    hops: u8,
}
#[derive(Clone, PsszPack, PsszUnpack)]
pub(super) struct Route {
    ad: Ad,
    via: u64,
    members: Vec<Member>,
    asked: u32,
    demand: u32,
}
#[derive(Clone, PsszPack, PsszUnpack)]
struct Local {
    site: u64,
    seq: u64,
    links: Vec<u64>,
    ads: Vec<Ad>,
}
#[derive(Clone, PsszPack, PsszUnpack)]
struct Page {
    room: Hash,
    site: u64,
    digest: Hash,
    start: u16,
    #[psio(max = 72)]
    members: Vec<Member>,
}
#[derive(Clone, PsszPack, PsszUnpack)]
struct Message {
    room: Hash,
    site: u64,
    from: u64,
    packet: Signal,
    expires: u32,
    hops: u8,
}
#[derive(Clone, PsszPack, PsszUnpack)]
struct Frame {
    chain: Hash,
    #[psio(max = 48)]
    ads: Vec<Ad>,
    // An empty page requests a range, a nonempty page answers.
    #[psio(max = 16)]
    pages: Vec<Page>,
    #[psio(max = 8)]
    messages: Vec<Message>,
}
pub(super) fn valid_room(room: &str) -> bool {
    !room.is_empty()
        && room.len() <= 31
        && room
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
}
fn topic(app: AccountNumber, room: &str) -> Hash {
    sha256(&to_pssz(&(app, room)))
}
fn digest(m: &Vec<Member>) -> Hash {
    sha256(&to_pssz(m))
}
pub(super) fn routes(db: &KvHandle, now: u32) -> Vec<Route> {
    let mut all: Vec<Route> = kv_get_bytes(db, ROUTES)
        .map(|v| from_pssz(&v).unwrap())
        .unwrap_or_default();
    all.retain(|r| r.ad.until > now);
    all
}
impl Route {
    fn complete(&self) -> bool {
        self.members.len() == self.ad.count as usize
    }
}
pub(super) fn extend(all: &[Route], app: AccountNumber, room: &str, out: &mut Vec<Member>) {
    let key = topic(app, room);
    let mut ids: BTreeSet<_> = out.iter().map(|m| m.id).collect();
    for r in all.iter().filter(|r| r.ad.room == key && r.complete()) {
        for m in &r.members {
            if out.len() >= 512 {
                return;
            }
            if ids.insert(m.id) {
                out.push(m.clone())
            }
        }
    }
}
fn pending(db: &KvHandle, now: u32) -> Vec<Message> {
    let mut mail: Vec<Message> = kv_get_bytes(db, MAIL)
        .map(|v| from_pssz(&v).unwrap())
        .unwrap_or_default();
    mail.retain(|m| m.expires > now);
    mail
}
pub(super) fn send(
    db: &KvHandle,
    all: &[Route],
    app: AccountNumber,
    room: &str,
    from: u64,
    s: &Signal,
    now: u32,
) {
    let room = topic(app, room);
    if let Some(r) = all
        .iter()
        .find(|r| r.ad.room == room && r.complete() && r.members.iter().any(|m| m.id == s.peer))
    {
        let mut q = pending(db, now);
        if q.len() < 64 {
            q.push(Message {
                room,
                site: r.ad.site,
                from,
                packet: s.clone(),
                expires: now + 12,
                hops: 0,
            });
            kv_put_bytes(db, MAIL, &to_pssz(&q));
        }
    }
}
struct Out {
    chain: Hash,
    packets: Vec<Packet>,
    total: usize,
    used: BTreeMap<u64, usize>,
}
impl Out {
    fn frame(&mut self, peer: u64, ads: Vec<Ad>, pages: Vec<Page>, messages: Vec<Message>) -> bool {
        let data = to_pssz(&Frame {
            chain: self.chain,
            ads,
            pages,
            messages,
        });
        let size = data.len() + 40;
        let used = self.used.entry(peer).or_default();
        if size > 8192
            || self.total + size > 48800
            || *used + size > 15800
            || self.packets.len() >= 64
        {
            return false;
        }
        self.total += size;
        *used += size;
        self.packets.push(Packet { peer, data });
        true
    }
}
pub(super) fn tick(db: &KvHandle, now: u32, chain: Hash, data: &[u8]) -> Vec<u8> {
    let Ok(batch) = from_pssz::<Batch>(data) else {
        return vec![];
    };
    if batch.peers.is_empty() {
        return vec![];
    }
    let mut node: Local = kv_get_bytes(db, NODE)
        .map(|v| from_pssz(&v).unwrap())
        .unwrap_or_else(|| Local {
            site: batch.peers[0],
            seq: 0,
            links: vec![],
            ads: vec![],
        });
    let mut out = Out {
        chain,
        packets: vec![],
        total: 0,
        used: BTreeMap::new(),
    };
    let mut paths = routes(db, now);
    paths.retain(|r| batch.peers.contains(&r.via));
    let leases: Vec<Lease> = kv_get_bytes(db, &[0])
        .map(|v| from_pssz(&v).unwrap())
        .unwrap_or_default();
    let mut local: BTreeMap<Hash, Vec<Member>> = BTreeMap::new();
    let mut deadlines = BTreeMap::new();
    for l in leases.iter().filter(|l| l.until > now) {
        let key = topic(l.app, &l.room);
        let last = deadlines.entry(key).or_insert(0u32);
        *last = (*last).max(l.until);
        local.entry(key).or_default().push(l.member.clone());
    }
    // A lease cannot keep extending its announcement by merely being cached.
    // A local node refreshes only when a member has actually polled again.
    let mut news = BTreeSet::new();
    let mut ads = vec![];
    for (&room, list) in &mut local {
        list.sort_by_key(|m| m.id);
        let hash = digest(list);
        if let Some(ad) = node.ads.iter().find(|a| {
            a.room == room
                && a.digest == hash
                && (a.until > now + 18 || a.until >= deadlines[&room])
        }) {
            ads.push(ad.clone());
        } else {
            node.seq += 1;
            ads.push(Ad {
                room,
                site: node.site,
                digest: hash,
                count: list.len() as u16,
                until: deadlines[&room],
                seq: node.seq,
                hops: 0,
            });
            news.insert((room, node.site));
        }
    }
    node.ads = ads;
    // Charge advertised cardinality before allocating roster pages. A new
    // sequence renews the route. An identical sequence can only shorten it.
    let mut total: usize = paths.iter().map(|r| r.ad.count as usize).sum();
    let mut mail = pending(db, now);
    for packet in batch.packets {
        let via = packet.peer;
        if !batch.peers.contains(&via) {
            continue;
        }
        let Ok(frame) = from_pssz::<Frame>(&packet.data) else {
            continue;
        };
        if frame.chain != chain {
            continue;
        }
        for mut ad in frame.ads {
            if ad.site == node.site
                || ad.site == 0
                || ad.until <= now
                || ad.until > now + 26
                || ad.count == 0
                || ad.count > 512
                || ad.hops >= MAX_HOPS
            {
                continue;
            }
            ad.hops += 1;
            let id = (ad.room, ad.site);
            if let Some(r) = paths.iter_mut().find(|r| (r.ad.room, r.ad.site) == id) {
                if ad.seq < r.ad.seq
                    || ad.until < r.ad.until
                    || (ad.seq == r.ad.seq
                        && (ad.hops >= r.ad.hops
                            || ad.digest != r.ad.digest
                            || ad.until != r.ad.until
                            || ad.count != r.ad.count))
                {
                    continue;
                }
                let updated = total - r.ad.count as usize + ad.count as usize;
                if updated > MAX_MEMBERS {
                    continue;
                }
                total = updated;
                if r.ad.digest != ad.digest || r.ad.count != ad.count {
                    r.members.clear();
                    r.asked = 0;
                }
                r.ad = ad;
                r.via = via;
            } else if paths.len() < MAX_SITES && total + ad.count as usize <= MAX_MEMBERS {
                total += ad.count as usize;
                paths.push(Route {
                    ad,
                    via,
                    members: vec![],
                    asked: 0,
                    demand: 0,
                });
            } else {
                continue;
            }
            news.insert(id);
        }
        for mut page in frame.pages {
            let start = page.start as usize;
            if page.members.is_empty() {
                let source = if page.site == node.site {
                    local.get(&page.room).filter(|_| {
                        node.ads
                            .iter()
                            .any(|a| a.room == page.room && a.digest == page.digest)
                    })
                } else if let Some(r) = paths.iter_mut().find(|r| {
                    r.via != via
                        && r.ad.site == page.site
                        && r.ad.room == page.room
                        && r.ad.digest == page.digest
                }) {
                    r.demand = now + 8;
                    Some(&r.members)
                } else {
                    None
                };
                if let Some(list) = source.filter(|l| start < l.len()) {
                    page.members = list[start..list.len().min(start + PAGE)].to_vec();
                    out.frame(via, vec![], vec![page], vec![]);
                }
            } else if let Some(r) = paths.iter_mut().find(|r| {
                r.via == via
                    && r.ad.site == page.site
                    && r.ad.room == page.room
                    && r.ad.digest == page.digest
                    && r.members.len() == start
                    && r.asked > 0
            }) {
                if start + page.members.len() > r.ad.count as usize
                    || page
                        .members
                        .iter()
                        .any(|m| m.id == 0 || m.key.len() != 33 || !matches!(m.key[0], 2 | 3))
                {
                    continue;
                }
                r.members.append(&mut page.members);
                r.asked = 0;
                if r.complete()
                    && (digest(&r.members) != r.ad.digest
                        || r.members.windows(2).any(|w| w[0].id >= w[1].id))
                {
                    r.members.clear();
                    r.asked = now
                }
            }
        }
        for mut m in frame.messages {
            if m.expires <= now
                || m.expires > now + 14
                || m.hops >= MAX_HOPS
                || m.from == m.packet.peer
                || !m.packet.description.starts_with("v=0\r\n")
                || m.packet.description.len() > 3800
            {
                continue;
            }
            m.hops += 1;
            if m.site == node.site {
                if let Some(l) = leases.iter().find(|l| {
                    l.until > now && l.member.id == m.packet.peer && topic(l.app, &l.room) == m.room
                }) {
                    if paths.iter().any(|r| {
                        r.ad.room == m.room
                            && r.complete()
                            && r.members.iter().any(|s| s.id == m.from)
                    }) {
                        put(db, l.app, now, m.from, &m.packet, m.expires)
                    }
                }
            } else if mail.len() < 64
                && paths
                    .iter()
                    .any(|r| r.ad.site == m.site && r.ad.room == m.room && r.via != via)
            {
                mail.push(m)
            }
        }
    }
    mail.retain(|m| {
        if let Some(r) = paths
            .iter()
            .find(|r| r.ad.site == m.site && r.ad.room == m.room)
        {
            !out.frame(r.via, vec![], vec![], vec![m.clone()])
        } else {
            false
        }
    });
    kv_put_bytes(db, MAIL, &to_pssz(&mail));
    // Send only changed routes, except for a snapshot on new links.
    for &via in &batch.peers {
        let fresh = !node.links.contains(&via);
        let update: Vec<_> = node
            .ads
            .iter()
            .chain(
                paths
                    .iter()
                    .filter(|r| r.via != via && r.ad.hops < MAX_HOPS)
                    .map(|r| &r.ad),
            )
            .filter(|a| fresh || news.contains(&(a.room, a.site)))
            .cloned()
            .collect();
        for chunk in update.chunks(48) {
            out.frame(via, chunk.to_vec(), vec![], vec![]);
        }
        let mut wants = vec![];
        for r in paths.iter_mut().filter(|r| {
            r.via == via
                && !r.complete()
                && r.asked < now
                && (local.contains_key(&r.ad.room) || r.demand > now)
        }) {
            wants.push(Page {
                room: r.ad.room,
                site: r.ad.site,
                digest: r.ad.digest,
                start: r.members.len() as u16,
                members: vec![],
            });
            r.asked = now;
            if wants.len() == 16 {
                break;
            }
        }
        if !wants.is_empty() {
            out.frame(via, vec![], wants, vec![]);
        }
    }
    node.links = batch.peers;
    kv_put_bytes(db, NODE, &to_pssz(&node));
    kv_put_bytes(db, ROUTES, &to_pssz(&paths));
    to_pssz(&out.packets)
}

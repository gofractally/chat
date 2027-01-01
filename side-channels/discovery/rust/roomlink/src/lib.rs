//! An optional, unprivileged, node-local Psibase service for Chat public rooms.
//! Session data only. The calling app owns its room namespace.
mod mesh;
mod wire;
#[psibase::service(name = "roomlink")]
pub mod service {
    use super::{mesh, wire::*};
    use psibase::*;
    use psio::{from_pssz, to_pssz, PsszPack, PsszUnpack};

    #[derive(Clone, PsszPack, PsszUnpack)]
    pub(super) struct Lease {
        pub(super) app: AccountNumber,
        pub(super) room: String,
        owner: AccountNumber,
        pub(super) until: u32,
        window: u32,
        quota: u8,
        pub(super) member: Member,
    }

    #[derive(Clone, PsszPack, PsszUnpack)]
    struct Letter {
        expires: u32,
        packet: Signal,
    }
    fn mailbox(app: AccountNumber, id: u64) -> Vec<u8> {
        psio::to_key(&(1u8, app, id))
    }
    pub(super) fn put(
        db: &KvHandle,
        app: AccountNumber,
        now: u32,
        from: u64,
        s: &Signal,
        expires: u32,
    ) {
        let target = mailbox(app, s.peer);
        let mut held: Vec<Letter> = kv_get_bytes(db, &target)
            .map(|r| from_pssz(&r).unwrap())
            .unwrap_or_default();
        held.retain(|v| v.expires > now && v.packet.peer != from);
        if held.len() < 16 {
            let mut packet = s.clone();
            packet.peer = from;
            held.push(Letter { expires, packet });
            kv_put_bytes(db, &target, &to_pssz(&held));
        }
    }

    fn deliver(
        db: &KvHandle,
        app: AccountNumber,
        user: AccountNumber,
        now: u32,
        p: &Poll,
    ) -> Vec<u8> {
        let addr = sha256(&to_pssz(&(app, user, &p.room, &p.session)));
        let id = u64::from_le_bytes(addr[..8].try_into().unwrap()) | 1;
        let mut leases: Vec<Lease> = kv_get_bytes(db, &[0])
            .map(|r| from_pssz(&r).unwrap())
            .unwrap_or_default();
        leases.retain(|l| {
            if l.until <= now || (l.app == app && l.member.id == id && p.leave) {
                kv_remove_bytes(db, &mailbox(l.app, l.member.id));
                false
            } else {
                true
            }
        });
        let mut answer = Roster {
            id,
            members: vec![],
            inbox: vec![],
        };
        if p.leave {
            kv_put_bytes(db, &[0], &to_pssz(&leases));
            return to_pssz(&answer);
        }
        let same = |l: &Lease| l.app == app && l.room == p.room;
        if let Some(l) = leases.iter_mut().find(|l| same(l) && l.member.id == id) {
            if l.member.key != p.key || l.owner != user {
                return vec![];
            }
            if l.window != now {
                l.window = now;
                l.quota = 0
            }
            l.quota = l.quota.saturating_add(1 + p.send.len() as u8);
            if l.quota > 15 {
                return vec![];
            }
            l.until = now + 24;
        } else {
            if leases.len() >= 2048
                || leases.iter().filter(|l| same(l)).count() >= 512
                || leases
                    .iter()
                    .filter(|l| l.app == app && l.owner == user)
                    .count()
                    >= 6
                || !p.send.is_empty()
            {
                return vec![];
            }
            leases.push(Lease {
                app,
                room: p.room.clone(),
                owner: user,
                until: now + 24,
                window: now,
                quota: 1,
                member: Member {
                    id,
                    key: p.key.clone(),
                },
            });
        }
        answer.members = leases
            .iter()
            .filter(|l| same(l))
            .map(|l| l.member.clone())
            .collect();
        let mesh = mesh::routes(db, now);
        mesh::extend(&mesh, app, &p.room, &mut answer.members);
        let live = |peer| peer != id && answer.members.iter().any(|m| m.id == peer);
        let mine = mailbox(app, id);
        let read = |key: &[u8]| -> Vec<Letter> {
            kv_get_bytes(db, key)
                .map(|r| from_pssz(&r).unwrap())
                .unwrap_or_default()
        };
        let held = read(&mine);
        if !held.is_empty() {
            let mut messages = held
                .into_iter()
                .filter(|v| v.expires > now && live(v.packet.peer));
            answer.inbox = messages.by_ref().take(8).map(|v| v.packet).collect();
            let rest: Vec<_> = messages.collect();
            if rest.is_empty() {
                kv_remove_bytes(db, &mine)
            } else {
                kv_put_bytes(db, &mine, &to_pssz(&rest));
            }
        }
        for s in &p.send {
            if !live(s.peer) || !s.description.starts_with("v=0\r\n") || s.description.len() > 3800
            {
                continue;
            }
            if leases.iter().any(|l| same(l) && l.member.id == s.peer) {
                put(db, app, now, id, s, now + 12);
            } else {
                mesh::send(db, &mesh, app, &p.room, id, s, now);
            }
        }
        kv_put_bytes(db, &[0], &to_pssz(&leases));
        to_pssz(&answer)
    }

    #[action]
    fn peerTick(data: Vec<u8>) -> Vec<u8> {
        if get_sender() != account!("x-peers") || data.len() > 56000 {
            return vec![];
        }
        let status = kv_get::<StatusRow, _>(
            &KvHandle::new(DbId::Native, &[], KvMode::Read),
            &status_key(),
        )
        .unwrap()
        .unwrap();
        let db = KvHandle::new(
            DbId::Session,
            &psio::to_key(&get_service()),
            KvMode::ReadWrite,
        );
        subjective_tx! {mesh::tick(&db,status.current.time.ticks(),status.chainId,&data)}
    }

    #[action]
    fn meet(user: AccountNumber, data: Vec<u8>) -> Vec<u8> {
        let app = get_sender();
        if data.len() > 32768 || user.value == 0 {
            return vec![];
        }
        let Ok(p) = from_pssz::<Poll>(&data) else {
            return vec![];
        };
        if p.key.len() != 33
            || !matches!(p.key[0], 2 | 3)
            || p.session.len() != 32
            || p.send.len() > 8
            || !mesh::valid_room(&p.room)
        {
            return vec![];
        }
        let status = kv_get::<StatusRow, _>(
            &KvHandle::new(DbId::Native, &[], KvMode::Read),
            &status_key(),
        )
        .unwrap()
        .unwrap();
        let now = status.current.time.ticks();
        let db = KvHandle::new(
            DbId::Session,
            &psio::to_key(&get_service()),
            KvMode::ReadWrite,
        );
        subjective_tx! {deliver(&db,app,user,now,&p)}
    }
}

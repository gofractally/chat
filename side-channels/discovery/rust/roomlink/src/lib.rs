//! Public rooms over authenticated, node-local XIntro streams.
mod mesh;
mod wire;
#[psibase::service(name = "roomlink")]
pub mod service {
    use super::{mesh, wire::*};
    use psibase::*;
    use psio::{from_pssz, to_pssz, PsszPack, PsszUnpack};
    use std::collections::{BTreeMap, BTreeSet};

    const LIVE: &[u8] = &[7];
    const VIEW: &[u8] = &[8];
    #[derive(Clone, PsszPack, PsszUnpack)]
    pub(super) struct Lease {
        pub(super) app: AccountNumber,
        pub(super) room: String,
        owner: AccountNumber,
        handle: u64,
        pub(super) member: Member,
    }
    fn session() -> KvHandle {
        KvHandle::new(
            DbId::Session,
            &psio::to_key(&get_service()),
            KvMode::ReadWrite,
        )
    }
    fn status() -> StatusRow {
        kv_get::<StatusRow, _>(
            &KvHandle::new(DbId::Native, &[], KvMode::Read),
            &status_key(),
        )
        .unwrap()
        .unwrap()
    }
    pub(super) fn live(db: &KvHandle) -> Vec<Lease> {
        kv_get_bytes(db, LIVE)
            .map(|v| from_pssz(&v).unwrap())
            .unwrap_or_default()
    }
    pub(super) fn wake(ms: u32) {
        native::call(
            get_service(),
            account!("x-peers"),
            MethodNumber::from("wake"),
            &to_pssz(&(ms,)),
            0,
        )
        .expect("schedule RoomLink");
    }
    fn publish(handles: Vec<u64>, event: Roster) {
        if !handles.is_empty() {
            native::call(
                get_service(),
                account!("x-intro"),
                MethodNumber::from("publish"),
                &to_pssz(&(handles, to_pssz(&event))),
                0,
            )
            .expect("publish");
        }
    }
    pub(super) fn signal(l: &Lease, from: u64, s: &Signal) {
        let mut packet = s.clone();
        packet.peer = from;
        publish(
            vec![l.handle],
            Roster {
                id: 0,
                members: vec![],
                left: vec![],
                inbox: vec![packet],
            },
        );
    }
    #[derive(PsszPack, PsszUnpack)]
    struct View {
        app: AccountNumber,
        room: String,
        members: Vec<Member>,
    }
    // Take each snapshot and its matching delta from one view. A subscriber
    // joining mid-batch must never retain someone who also left mid-batch.
    pub(super) fn update(db: &KvHandle, leases: &[Lease], paths: &[mesh::Route]) {
        let old: Vec<View> = kv_get_bytes(db, VIEW)
            .map(|v| from_pssz(&v).unwrap())
            .unwrap_or_default();
        let mut views = vec![];
        let mut rooms = BTreeMap::new();
        for l in leases {
            rooms
                .entry((l.app.value, &l.room))
                .or_insert_with(Vec::new)
                .push(l);
        }
        for ((_, room), group) in rooms {
            let app = group[0].app;
            let prior = old.iter().find(|v| v.app == app && v.room == *room);
            let mut members: Vec<Member> = group.iter().map(|l| l.member.clone()).collect();
            mesh::extend(paths, app, room, &mut members);
            members.sort_by_key(|m| m.id);
            let prev = prior.map(|v| v.members.as_slice()).unwrap_or_default();
            if members != prev {
                let ids: BTreeSet<_> = members.iter().map(|m| m.id).collect();
                let left = prev
                    .iter()
                    .filter(|m| !ids.contains(&m.id))
                    .map(|m| m.id)
                    .collect();
                let added = members
                    .iter()
                    .filter(|m| {
                        prev.binary_search_by_key(&m.id, |p| p.id)
                            .map(|i| prev[i].key != m.key)
                            .unwrap_or(true)
                    })
                    .cloned()
                    .collect();
                let mut existing = Vec::new();
                for l in group {
                    if prev.binary_search_by_key(&l.member.id, |m| m.id).is_ok() {
                        existing.push(l.handle);
                    } else {
                        publish(
                            vec![l.handle],
                            Roster {
                                id: l.member.id,
                                members: members.clone(),
                                left: vec![],
                                inbox: vec![],
                            },
                        );
                    }
                }
                publish(
                    existing,
                    Roster {
                        id: 0,
                        members: added,
                        left,
                        inbox: vec![],
                    },
                );
            }
            views.push(View {
                app,
                room: room.clone(),
                members,
            });
        }
        kv_put_bytes(db, VIEW, &to_pssz(&views));
    }
    fn event(
        db: &KvHandle,
        now: u32,
        handle: u64,
        user: AccountNumber,
        app: AccountNumber,
        kind: u8,
        data: &[u8],
    ) -> bool {
        let mut leases = live(db);
        let held = leases
            .iter()
            .position(|l| l.handle == handle && l.owner == user && l.app == app);
        match kind {
            240 if held.is_none() => {
                let Ok(j) = from_pssz::<Join>(data) else {
                    return false;
                };
                if !mesh::valid_room(&j.room)
                    || j.key.len() != 33
                    || !matches!(j.key[0], 2 | 3)
                    || leases.len() >= 2048
                    || leases
                        .iter()
                        .filter(|l| l.app == app && l.owner == user)
                        .count()
                        >= 6
                {
                    return false;
                }
                let hash = sha256(&to_pssz(&(app, user, handle)));
                let id = u64::from_le_bytes(hash[..8].try_into().unwrap()) | 1;
                let mut members: Vec<Member> = leases
                    .iter()
                    .filter(|l| l.app == app && l.room == j.room)
                    .map(|l| l.member.clone())
                    .collect();
                mesh::extend(&mesh::routes(db, now), app, &j.room, &mut members);
                if members.len() >= 512 || members.iter().any(|m| m.id == id) {
                    return false;
                }
                let member = Member { id, key: j.key };
                leases.push(Lease {
                    app,
                    owner: user,
                    handle,
                    room: j.room,
                    member,
                });
                kv_put_bytes(db, LIVE, &to_pssz(&leases));
                wake(60);
            }
            241 => {
                let Some(idx) = held else { return false };
                let Ok(s) = from_pssz::<Signal>(data) else {
                    return false;
                };
                let me = &leases[idx];
                if s.peer == me.member.id
                    || !s.description.starts_with("v=0\r\n")
                    || s.description.len() > 3800
                {
                    return false;
                }
                if let Some(target) = leases
                    .iter()
                    .find(|l| l.app == app && l.room == me.room && l.member.id == s.peer)
                {
                    signal(target, me.member.id, &s);
                } else {
                    mesh::send(
                        db,
                        &mesh::routes(db, now),
                        app,
                        &me.room,
                        me.member.id,
                        &s,
                        now,
                    );
                    wake(10);
                }
            }
            242 => {
                if let Some(idx) = held {
                    leases.swap_remove(idx);
                    kv_put_bytes(db, LIVE, &to_pssz(&leases));
                    wake(60);
                }
            }
            _ => return false,
        }
        true
    }
    #[action]
    fn uiStream(
        handle: u64,
        user: AccountNumber,
        app: AccountNumber,
        kind: u8,
        data: Vec<u8>,
    ) -> bool {
        if get_sender() != account!("x-intro")
            || data.len() > 4096
            || user.value == 0
            || app.value == 0
        {
            return false;
        }
        let now = status().current.time.ticks();
        let db = session();
        subjective_tx! {event(&db,now,handle,user,app,kind,&data)}
    }
    #[action]
    fn peerTick(data: Vec<u8>) -> Vec<u8> {
        if get_sender() != account!("x-peers") || data.len() > 56000 {
            return vec![];
        }
        let state = status();
        let db = session();
        subjective_tx! {mesh::tick(&db,state.current.time.ticks(),state.chainId,&data)}
    }
}

//! Per-device preferences and recent unread mentions. A history page never
//! creates a notification. The ID and the log entry commit in the same CAS.
use super::*;
use chat_client_api::RoomBadge;
const MAX_ROOMS: usize = 128;
const MAX_FOLLOWS: usize = 32;
const MAX_UNREAD: usize = 256;

#[derive(Clone, PsszPack, PsszUnpack, ToPsszSchema)]
struct Mention {
    id: Id,
    author: u64,
    stamp: u64,
}
#[derive(Clone, Default, PsszPack, PsszUnpack, ToPsszSchema)]
struct Feed {
    room: String,
    follow: bool,
    through: u64,
    unread: Vec<Mention>,
}
#[derive(Clone, PsszPack, PsszUnpack, ToPsszSchema)]
struct Inbox {
    user: u64,
    rooms: Vec<Feed>,
}
pcp::table!(Inbox as "local/v2/RoomInbox",persistent,u64,|r|r.user);

impl Inbox {
    fn next(old: &Option<Self>) -> Self {
        old.clone().unwrap_or_else(|| Self {
            user: user(),
            rooms: vec![],
        })
    }
    fn recent(&mut self, room: &str) -> &mut Feed {
        let feed = if let Some(i) = self.rooms.iter().position(|r| r.room == room) {
            self.rooms.remove(i)
        } else {
            if self.rooms.len() >= MAX_ROOMS {
                // An unread burst cannot displace an explicit follow.
                if let Some(i) = self.rooms.iter().position(|r| !r.follow) {
                    self.rooms.remove(i);
                }
            }
            Feed {
                room: room.into(),
                ..Default::default()
            }
        };
        self.rooms.push(feed);
        self.rooms.last_mut().unwrap()
    }
}

pub(super) fn mentioned(l: &wire::RoomLineSigned) -> bool {
    if l.author == user() || l.reaction != 0 || !l.text.contains('@') {
        return false;
    }
    let who = name(user());
    let part = |c: char| c.is_alphanumeric() || matches!(c, '_' | '-' | '+' | '@');
    l.text.match_indices('@').any(|(offset, _)| {
        if l.text[..offset]
            .chars()
            .next_back()
            .is_some_and(|c| part(c) || c == '.')
        {
            return false;
        }
        let Some(rest) = l.text[offset + 1..].strip_prefix(&who) else {
            return false;
        };
        !rest.starts_with(part)
            && !rest
                .strip_prefix('.')
                .is_some_and(|tail| tail.starts_with(part))
    })
}

enum Change {
    Follow(bool),
    Seen,
    Leave,
}
async fn update(room: String, change: Change) -> Result<()> {
    let table = Table::<Inbox>::new();
    loop {
        let old = table.get(&user()).await?;
        let mut next = Inbox::next(&old);
        match change {
            Change::Follow(enabled) => {
                if enabled
                    && next
                        .rooms
                        .iter()
                        .filter(|f| f.follow && f.room != room)
                        .count()
                        >= MAX_FOLLOWS
                {
                    return Err(Error::new("Room follow list full"));
                }
                if !enabled && !next.rooms.iter().any(|f| f.room == room) {
                    return Ok(());
                }
                next.recent(&room).follow = enabled;
            }
            Change::Seen => {
                let feed = next.recent(&room);
                feed.through = feed.through.max(frontier(&room).await?.clock);
                feed.unread.clear();
            }
            Change::Leave => {
                if !next.rooms.iter().any(|f| f.room == room) {
                    return Ok(());
                }
                next.rooms.retain(|f| f.room != room);
            }
        }
        if table.put_if(&next, old.as_ref()).await? {
            return Ok(());
        }
    }
}
pub(super) async fn leave(room: String) -> Result<()> {
    update(room, Change::Leave).await
}
pub async fn room_follow(room: String, enabled: bool) -> Result<()> {
    if enabled && !access(&room, vec![name(user())]).await?[0].eligible {
        return Err(Error::new("Join this room first"));
    }
    update(room, Change::Follow(enabled)).await
}
pub async fn room_follows() -> Result<Vec<String>> {
    let mut current = vec![];
    if let Some(inbox) = Table::<Inbox>::new().get(&user()).await? {
        for f in inbox.rooms.into_iter().filter(|f| f.follow) {
            // A denied or unavailable registry never starts a background route.
            if access(&f.room, vec![name(user())])
                .await
                .is_ok_and(|r| r[0].eligible)
            {
                current.push(f.room)
            }
        }
    }
    current.sort();
    Ok(current)
}
pub async fn room_badges() -> Result<Vec<RoomBadge>> {
    let mut counts = vec![];
    if let Some(inbox) = Table::<Inbox>::new().get(&user()).await? {
        let muted = muted().await?;
        for f in inbox.rooms {
            let count = f
                .unread
                .iter()
                .filter(|m| !muted.contains(&name(m.author)))
                .count() as u32;
            if count > 0 {
                counts.push(RoomBadge {
                    room: f.room,
                    count,
                });
            }
        }
    }
    Ok(counts)
}
pub async fn room_unread(room: String) -> Result<u32> {
    Ok(room_badges()
        .await?
        .into_iter()
        .find(|b| b.room == room)
        .map_or(0, |b| b.count))
}
pub async fn room_seen(room: String) -> Result<()> {
    if !(3..=32).contains(&room.len()) {
        return Err(Error::new("Invalid room name"));
    }
    update(room, Change::Seen).await
}

pub(super) async fn record(
    batch: Batch,
    l: &wire::RoomLineSigned,
    id: Id,
    live: bool,
    invalid: &[(Id, u64)],
) -> Result<(Batch, bool)> {
    let candidate = live && mentioned(l);
    if !candidate && invalid.is_empty() {
        return Ok((batch, false));
    }
    let old = Table::<Inbox>::new().get(&user()).await?;
    let mut next = Inbox::next(&old);
    let f = next.recent(&l.room);
    let before = f.unread.len();
    f.unread
        .retain(|m| !invalid.iter().any(|(bad, _)| *bad == m.id));
    let stamp = stamp(l);
    let notify = candidate && stamp > f.through && !f.unread.iter().any(|m| m.id == id);
    if notify {
        f.unread.push(Mention {
            id,
            author: l.author,
            stamp,
        });
        f.unread
            .sort_unstable_by_key(|m| std::cmp::Reverse((m.stamp, m.id)));
        if let Some(dropped) = f.unread.get(MAX_UNREAD) {
            f.through = f.through.max(dropped.stamp);
            f.unread.truncate(MAX_UNREAD);
        }
    } else if before == f.unread.len() {
        return Ok((batch, false));
    }
    Ok((batch.put_if(&next, old.as_ref()), notify))
}

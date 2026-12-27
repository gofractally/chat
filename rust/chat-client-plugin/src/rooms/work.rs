//! Policy and one-use accounting. The worker verifies the round's Wasm proof
//! before storage and relay. This module binds its receipt to the signed post,
//! the authoritative PQL projection, and a single previous author position.
use super::*;
use crate::room_pql::work as policy;
use chat_client_api::RoomWork;

pub async fn room_set_work(name: String, target: u32) -> Result<()> {
    submit(name.clone(), "setWork", to_pssz(&(name, target))).await
}
pub async fn room_report_work(name: String, bucket: u32, posts: u32) -> Result<()> {
    submit(name.clone(), "reportWork", to_pssz(&(name, bucket, posts))).await
}
pub async fn room_work(
    name: String,
    revision: u32,
    account: String,
    window: u32,
) -> Result<RoomWork> {
    let q = query!(
        policy,
        policy::Variables {
            name,
            revision,
            account,
            window
        }
    )
    .room_work
    .ok_or_else(missing)?;
    Ok(RoomWork {
        target: q.target,
        effort: q.effort,
        revision: q.revision,
        since: q.since,
        start: q.start,
        end: q.end,
        now: q.now,
        owner: q.owner,
        chain: q.chain,
        window: q.window,
        difficulty: q.difficulty,
        seed: q.seed,
        program: q.program,
        native: q.native,
    })
}

#[derive(PsszPack, PsszUnpack, ToPsszSchema)]
struct Receipt {
    revision: u32,
    window: u32,
    issued: u32,
    effort: u32,
    previous: Id,
    nonce: u64,
}

#[derive(PsszPack, PsszUnpack, ToPsszSchema)]
pub(super) struct Spend {
    user: u64,
    room: String,
    pub(super) since: u32,
    author: u64,
    pub(super) previous: Id,
    id: Id,
    ms: u64,
}
pcp::table!(Spend as "local/v2/RoomSpend",persistent,(u64,String,u32,u64,Id),|r|(r.user,r.room.clone(),r.since,r.author,r.previous));

// Only the local author needs a head beyond the bounded recent cache.
// Policy resets replace the old head rather than making a row per revision.
#[derive(PsszPack, PsszUnpack, ToPsszSchema)]
struct Head {
    user: u64,
    room: String,
    since: u32,
    id: Id,
    ms: u64,
}
pcp::table!(Head as "local/v2/RoomHead",persistent,(u64,String),|r|(r.user,r.room.clone()));

async fn head(room: &str, since: u32) -> Result<Option<Head>> {
    Ok(Table::<Head>::new()
        .get(&(user(), room.to_owned()))
        .await?
        .filter(|h| h.since == since))
}

pub async fn room_work_head(room: String) -> Result<Vec<u8>> {
    let policy = &access(&room, vec![name(user())]).await?[0];
    if !policy.eligible {
        return Err(Error::new("Join this room first"));
    }
    Ok(head(&room, policy.work_since)
        .await?
        .map_or([0; 16], |h| h.id)
        .to_vec())
}

fn invalid() -> Error {
    Error::new("Missing, expired or invalid room work reservation")
}

/// Both live and sparse historical reads check the policy that applied at
/// issue. A retarget does not cancel an unspent ticket. A manual reset does.
pub(super) async fn quote(room: &str, author: u64, bytes: &[u8]) -> Result<RoomWork> {
    if bytes.len() != 41 || bytes[0] != 40 {
        return Err(invalid());
    }
    let r: Receipt = psio::from_pssz(bytes).map_err(|_| invalid())?;
    let q = room_work(room.into(), r.revision, name(author), r.window).await?;
    if q.owner != author
        || q.target == 0
        || q.revision != r.revision
        || q.effort != r.effort
        || q.window != (r.window & 0x7fff_ffff)
        || q.native != (r.window >> 31 == 0)
        || q.window != r.issued / 420
        || r.issued < q.start
        || (q.end != 0 && r.issued >= q.end)
        || r.issued > q.now
    {
        return Err(invalid());
    }
    Ok(q)
}

pub(super) async fn validate(
    l: &wire::RoomLineSigned,
    id: Id,
    key: &Access,
    issued: Option<RoomWork>,
) -> Result<Option<Spend>> {
    if l.receipt.is_empty() {
        if key.work_target != 0 || l.spent_at != 0 {
            return Err(invalid());
        }
        return Ok(None);
    }
    if key.work_target == 0 {
        return Err(invalid());
    }
    let q = match issued {
        Some(q) => q,
        None => quote(&l.room, l.author, &l.receipt).await?,
    };
    let r: Receipt = psio::from_pssz(&l.receipt).map_err(|_| invalid())?;
    if q.since != key.work_since
        || l.spent_at > q.now
        || l.spent_at < r.issued
        || l.spent_at - r.issued >= 600
        || r.previous == id
    {
        return Err(invalid());
    }
    Ok(Some(Spend {
        user: user(),
        room: l.room.clone(),
        author: l.author,
        since: q.since,
        previous: r.previous,
        id,
        ms: stamp(l),
    }))
}

impl Spend {
    /// The smaller signed content id resolves concurrent spends identically,
    /// even when two devices mined different nonces for the same position.
    pub(super) async fn record(
        &self,
        local: bool,
        mut batch: Batch,
    ) -> Result<(Batch, Option<(Id, u64)>)> {
        let spend = Table::<Spend>::new()
            .get(&(
                self.user,
                self.room.clone(),
                self.since,
                self.author,
                self.previous,
            ))
            .await?;
        if spend.as_ref().is_some_and(|s| s.id <= self.id) {
            return Err(Error::new("Room work reservation already spent"));
        }
        if self.author == self.user {
            let h = head(&self.room, self.since).await?;
            if local && h.as_ref().map_or([0; 16], |r| r.id) != self.previous {
                return Err(Error::new("Room work reservation no longer current"));
            }
            if h.as_ref()
                .is_none_or(|r| r.ms < self.ms || spend.as_ref().is_some_and(|s| s.id == r.id))
            {
                batch = batch.put(&Head {
                    user: self.user,
                    room: self.room.clone(),
                    since: self.since,
                    id: self.id,
                    ms: self.ms,
                });
            }
        }
        Ok((batch.put(self), spend.map(|s| (s.id, s.ms))))
    }
}

pub(super) async fn evict(batch: Batch, age: &Age) -> Result<Batch> {
    let Some((since, previous)) = age.spend else {
        return Ok(batch);
    };
    let key = (age.user, age.room.clone(), since, age.author, previous);
    if Table::<Spend>::new()
        .get(&key)
        .await?
        .is_some_and(|s| s.id == age.id)
    {
        Ok(batch.erase::<Spend>(&key))
    } else {
        Ok(batch)
    }
}

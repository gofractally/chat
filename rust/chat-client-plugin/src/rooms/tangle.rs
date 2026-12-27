//! Sparse room DAG. The log index is ordered directly by (physical ms,
//! logical tick, content id). No topological scan, local sequence number,
//! reward or arrival-order tie break enters the display key.
use super::*;
const TIPS: usize = 32;
const PENDING: usize = 128;

pub(super) fn stamp(l: &wire::RoomLineSigned) -> u64 {
    (l.at_ms << 16) | u64::from(l.tick)
}
#[derive(Clone, PsszPack, PsszUnpack, ToPsszSchema)]
struct Tip {
    ms: u64,
    id: Id,
    author: u64,
    version: u32,
}
#[derive(PsszPack, PsszUnpack, ToPsszSchema)]
struct Wait {
    // A reaction may only refer to an ordinary (non-reaction) post.
    normal_required: bool,
    child: Id,
    author: u64,
    ms: u64,
    parent: Id,
    // A prior reservation links the same author in the same generation.
    generation: Option<u32>,
}
#[derive(PsszPack, PsszUnpack, ToPsszSchema)]
pub(super) struct Frontier {
    user: u64,
    room: String,
    pub(super) clock: u64,
    tips: Vec<Tip>,
    waiting: Vec<Wait>,
}
pcp::table!(Frontier as "local/v2/RoomFrontier",persistent,(u64,String),|r|(r.user,r.room.clone()));
pub(super) async fn frontier(room: &str) -> Result<Frontier> {
    let user = user();
    Ok(Table::<Frontier>::new()
        .get(&(user, room.into()))
        .await?
        .unwrap_or_else(|| Frontier {
            user,
            room: room.into(),
            clock: 0,
            tips: vec![],
            waiting: vec![],
        }))
}
impl Frontier {
    pub(super) fn send_clock(&self, now: u64) -> Result<u64> {
        if now > u64::MAX >> 16 {
            return Err(malformed());
        }
        Ok((now << 16).max(self.clock.checked_add(1).ok_or_else(malformed)?))
    }
    pub(super) fn pending(&self, id: Id) -> bool {
        self.waiting.iter().any(|w| w.child == id)
    }
    pub(super) fn forget(&mut self, id: Id) {
        self.tips.retain(|t| t.id != id);
        self.waiting.retain(|w| w.child != id);
    }
    /// Bound the fanout of both advertisements and PQL. Excluded, muted or
    /// key-rotated authors cannot become local merge references.
    pub(super) async fn eligible(&self) -> Result<Vec<Id>> {
        let muted = muted().await?;
        let candidates: Vec<_> = self
            .tips
            .iter()
            .filter(|t| !muted.contains(&name(t.author)))
            .collect();
        if candidates.is_empty() {
            return Ok(vec![]);
        }
        let keys = access(
            &self.room,
            candidates.iter().map(|t| name(t.author)).collect(),
        )
        .await?;
        Ok(candidates
            .into_iter()
            .zip(keys)
            .filter_map(|(tip, k)| (k.eligible && tip.version == k.version).then_some(tip.id))
            .collect())
    }
    /// The same edge rule applies in either delivery order. A missing
    /// reference marks a visible sparse post pending. Never drop a pending
    /// check while keeping its child, even on adversarial sparse backfills.
    pub(super) async fn insert(
        &mut self,
        l: &wire::RoomLineSigned,
        id: Id,
        spend: Option<&work::Spend>,
    ) -> Result<Vec<(Id, u64)>> {
        let ms = stamp(l);
        let mut links = l.parents.clone();
        if let Some(reply) = l.reply_to {
            links.push(reply)
        }
        let previous = spend.filter(|s| s.previous != [0; 16]);
        if let Some(prev) = previous {
            links.push(prev.previous)
        }
        links.sort_unstable();
        links.dedup();
        let generation = spend.map(|s| s.since);
        let mut invalid = Vec::new();
        let mut has_child = false;
        self.waiting.retain(|w| {
            if w.parent != id {
                return true;
            }
            if ms >= w.ms
                || (w.normal_required && l.reaction != 0)
                || (w.generation.is_some() && (generation != w.generation || l.author != w.author))
            {
                invalid.push((w.child, w.ms));
            } else {
                has_child = true
            }
            false
        });
        for &(child, _) in &invalid {
            self.forget(child)
        }
        for &parent in &links {
            if parent == id {
                return Err(malformed());
            }
            let normal_required = l.reaction != 0 && l.reply_to == Some(parent);
            let expected = previous.filter(|s| s.previous == parent).map(|s| s.since);
            if let Some(p) = Table::<ById>::new()
                .get(&(self.user, self.room.clone(), parent))
                .await?
            {
                if p.invalid
                    || (normal_required && !p.normal)
                    || p.ms >= ms
                    || (expected.is_some() && (expected != p.generation || p.author != l.author))
                {
                    return Err(Error::new("Invalid causal parent"));
                }
            } else {
                if self.waiting.len() >= PENDING {
                    return Err(Error::new(
                        "Resolve outstanding room links before requesting more",
                    ));
                }
                self.waiting.push(Wait {
                    normal_required,
                    child: id,
                    ms,
                    author: l.author,
                    parent,
                    generation: expected,
                });
            }
        }
        self.clock = self.clock.max(ms);
        self.tips.retain(|t| !links.contains(&t.id));
        if !has_child {
            self.tips.push(Tip {
                ms,
                id,
                author: l.author,
                version: l.author_version,
            });
            self.tips
                .sort_unstable_by_key(|t| std::cmp::Reverse((t.ms, t.id)));
            self.tips.truncate(TIPS);
        }
        Ok(invalid)
    }
}
pub async fn room_tips(room: String) -> Result<Vec<String>> {
    Ok(frontier(&room)
        .await?
        .eligible()
        .await?
        .iter()
        .map(|id| hex(id))
        .collect())
}
pub async fn room_missing(room: String, limit: u32) -> Result<Vec<String>> {
    let mut f = frontier(&room).await?;
    let muted = muted().await?;
    f.waiting
        .sort_unstable_by_key(|w| std::cmp::Reverse((w.ms, w.parent)));
    let mut ids = vec![];
    for w in f.waiting {
        if !muted.contains(&name(w.author)) && !ids.contains(&w.parent) {
            ids.push(w.parent)
        }
        if ids.len() >= limit.clamp(1, MAX_PAGE) as usize {
            break;
        }
    }
    Ok(ids.iter().map(|id| hex(id)).collect())
}

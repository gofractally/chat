//! Supervisor moves sealed rows, including while Chat is closed. The plugin alone opens
//! them and runs the ordinary receive checks. Replay markers, conversation order,
//! the outbox, receipts owed to other accounts and reader cursors stay on this device.
//!
//! A stable key per envelope lets an erase replace its bytes on every device. The
//! encrypted index contains only keys, in append order per writer. A cold open
//! reads this compact index and fetches only new envelopes, never old attachments.
//! Independent devices never edit each other's pages.
use crate::{
    engine::{self, with, Source},
    store::{self, History, HistoryPage, Marks, Meta, Replay, Sealed, State, StateRow},
};
use chat_core::{schema::Carrier, store::open_row, wire::Entry, Id, Identity};
use psibase_client_plugin::{Batch, Error, Page, Result, Row, Table};
use psio::{PsszPack, PsszUnpack};

const PAGE: usize = 128;
const NEXT: &[u8] = b"history/next";

#[derive(Default, PsszPack, PsszUnpack)]
struct Index {
    writer: Id,
    number: u64,
    // key_env: sender (8 bytes LE), signed message ID (16 bytes)
    #[psio(max = 128)]
    ids: Vec<[u8; 24]>,
}

#[derive(PsszPack, PsszUnpack)]
struct Packet {
    env: [u8; 24],
    #[psio(max = 262208)]
    bytes: Vec<u8>,
}

fn index_key(writer: &Id, number: u64) -> Vec<u8> {
    [&writer[..], &number.to_le_bytes()[..]].concat()
}

fn opened<T: Sealed>(identity: &Identity, key: &[u8], row: T) -> Option<Vec<u8>> {
    let (stored, value) = row.parts();
    if key.len() != 16 || stored != key {
        return None;
    }
    open_row(identity.store_key(), T::NAME, key, &value).ok()
}

/// A local acceptance and the index entry are committed together. Two active
/// instances on a device may race for the next slot. Retry a lost compare.
pub async fn remember(identity: &Identity, key: &[u8], bytes: &[u8]) -> Result<()> {
    let env: [u8; 24] = key
        .try_into()
        .map_err(|_| Error::new("invalid message key"))?;
    let writer = with(|core| core.device);
    let packet = store::sealed::<History>(
        identity,
        key,
        &store::pack(&Packet {
            env,
            bytes: bytes.to_vec(),
        }),
    )?;
    let marker = store::sealed::<Replay>(identity, key, &[])?;
    let counter = store::place::<Meta>(identity, NEXT);
    loop {
        let old = Table::<Meta>::new().get(&counter).await?;
        let n = match old.clone() {
            Some(row) => {
                let plain = opened(identity, &counter, row)
                    .ok_or_else(|| Error::new("invalid history cursor"))?;
                store::unpack::<u64>(&plain)?
            }
            None => 0,
        };
        let number = n / PAGE as u64;
        let which = index_key(&writer, number);
        let mut index = match store::get::<HistoryPage>(identity, &which).await? {
            Some(plain) => store::unpack::<Index>(&plain)?,
            None => Index {
                writer,
                number,
                ids: Vec::new(),
            },
        };
        if index.writer != writer
            || index.number != number
            || index.ids.len() != (n % PAGE as u64) as usize
        {
            // A concurrent instance may have moved on since the cursor read.
            if old != Table::<Meta>::new().get(&counter).await? {
                continue;
            }
            return Err(Error::new("history index does not match its cursor"));
        }
        index.ids.push(env);
        let next = n
            .checked_add(1)
            .ok_or_else(|| Error::new("history cursor exhausted"))?;
        let next = store::sealed::<Meta>(identity, NEXT, &store::pack(&next))?;
        let page = store::sealed::<HistoryPage>(identity, &which, &store::pack(&index))?;
        if Batch::new()
            .put_if(&next, old.as_ref())
            .put(&packet)
            .put(&marker)
            .put(&page)
            .commit()
            .await?
        {
            return Ok(());
        }
    }
}

pub async fn redact(identity: &Identity, key: &[u8]) -> Result<()> {
    // An encrypted empty marker removes the body while keeping the page addressable.
    // A missing row instead means the packet and index are still arriving.
    store::put::<History>(identity, key, &[]).await
}

fn mark_key(entry: &Entry) -> Vec<u8> {
    [&entry.device[..], entry.key.as_bytes()].concat()
}

/// Keep each writer's contribution separately. Supervisor's last write policy
/// must not overrule Chat's earliest-read and latest-reaction policies.
pub async fn record(identity: &Identity, row: &StateRow) -> Result<()> {
    let bytes = store::pack(row);
    let shared = store::sealed::<Marks>(identity, &mark_key(&row.entry), &bytes)?;
    let local = store::sealed::<State>(identity, row.entry.key.as_bytes(), &bytes)?;
    Batch::new().put(&local).put(&shared).commit().await?;
    Ok(())
}

async fn marks(identity: &Identity, rows: Vec<Marks>) -> Result<()> {
    let mut entries = Vec::new();
    for row in rows {
        let key = row.key.clone();
        if let Some(plain) = opened(identity, &key, row) {
            let entry = store::unpack::<StateRow>(&plain)?.entry;
            if key == store::place::<Marks>(identity, &mark_key(&entry)) {
                entries.push(entry);
            }
        }
    }
    engine::merge_state(identity, &entries).await
}

/// The outer seal binds the row to its opaque key. The inner mail binds its
/// sender and message ID to the original signature, checked by place_from.
async fn apply(identity: &Identity, row: History) -> Result<bool> {
    let key = row.key.clone();
    let Some(plain) = opened(identity, &key, row) else {
        return Ok(false);
    };
    if plain.is_empty() {
        return Ok(true);
    }
    let packet: Packet = store::unpack(&plain)?;
    if key != store::place::<History>(identity, &packet.env) {
        return Ok(false);
    }
    if store::get::<Replay>(identity, &packet.env).await?.is_none() {
        engine::place_from(
            identity,
            &packet.bytes,
            Carrier::Parts,
            Source::Shared(packet.env),
        )
        .await?;
    }
    Ok(true)
}

/// Pages have opaque keys, so their storage order is unrelated to the author's
/// order. Read the outstanding index entries first, then replay in writer order.
type Pending = (Index, Vec<u8>, usize);

async fn pending(identity: &Identity, row: HistoryPage) -> Result<Option<Pending>> {
    let key = row.key.clone();
    let Some(plain) = opened(identity, &key, row) else {
        return Ok(None);
    };
    let index: Index = store::unpack(&plain)?;
    let which = index_key(&index.writer, index.number);
    if index.ids.len() > PAGE || key != store::place::<HistoryPage>(identity, &which) {
        return Ok(None);
    }
    let cursor = [&b"history/seen/"[..], &which].concat();
    let start = match store::get::<Meta>(identity, &cursor).await? {
        Some(bytes) => store::unpack::<u32>(&bytes)? as usize,
        None => 0,
    };
    Ok((start < index.ids.len()).then_some((index, cursor, start)))
}

async fn import_page(identity: &Identity, (index, cursor, start): Pending) -> Result<()> {
    let mut n = start;
    for (slot, env) in index.ids.iter().enumerate().skip(start) {
        if store::get::<Replay>(identity, env).await?.is_none() {
            let Some(row) = Table::<History>::new()
                .get(&store::place::<History>(identity, env))
                .await?
            else {
                // Do not advance over a hole or hide later records in the same page.
                continue;
            };
            if !apply(identity, row).await? {
                continue;
            }
        }
        if n == slot {
            n += 1;
        }
    }
    if n > start {
        store::put::<Meta>(identity, &cursor, &store::pack(&(n as u32))).await?;
    }
    Ok(())
}

/// The only full reads on unlock are small state entries and pages of IDs.
/// Apply the state first, so a deleted message is never restored by replay.
pub async fn restore(identity: &Identity) -> Result<()> {
    let mut page = Page::first(100);
    loop {
        let read = Table::<Marks>::new().range(page).await?;
        marks(identity, read.edges.into_iter().map(|e| e.node).collect()).await?;
        if !read.page_info.has_next_page {
            break;
        }
        page = Page::after(100, read.page_info.end_cursor);
    }
    let mut indexes = Vec::new();
    let mut page = Page::first(100);
    loop {
        let read = Table::<HistoryPage>::new().range(page).await?;
        for edge in read.edges {
            if let Some(index) = pending(identity, edge.node).await? {
                indexes.push(index)
            }
        }
        if !read.page_info.has_next_page {
            break;
        }
        page = Page::after(100, read.page_info.end_cursor);
    }
    indexes.sort_by_key(|(index, _, _)| (index.writer, index.number));
    for index in indexes {
        import_page(identity, index).await?;
    }
    Ok(())
}

/// Invalidation carries no plaintext or untrusted caller-supplied value. Read
/// the exact stored row under the signed-in app identity, never republish it.
pub async fn changed(identity: &Identity, table: &str, keys: Vec<Vec<u8>>) -> Result<()> {
    for encoded in keys {
        let Ok(key) = psio::key::from_key::<Vec<u8>>(&encoded) else {
            continue;
        };
        if key.len() != 16 {
            continue;
        }
        match table {
            Marks::NAME => {
                if let Some(row) = Table::<Marks>::new().get(&key).await? {
                    marks(identity, vec![row]).await?;
                }
            }
            History::NAME => {
                if let Some(row) = Table::<History>::new().get(&key).await? {
                    apply(identity, row).await?;
                }
            }
            _ => {}
        }
    }
    Ok(())
}

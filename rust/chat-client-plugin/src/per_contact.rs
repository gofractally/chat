//! Direct-conversation notification policy, available even before unlocking Chat.
//! These are plain host-local preferences, separate from Chat's sealed, synced
//! conversation state. No message or conversation name goes into them.
use crate::contact_settings::*;
use psibase_client_plugin::{
    self as pcp, envelope, host,
    live::Live,
    names::{kept, AccountNumber},
    Error, Result, Signal,
};
use std::{cell::RefCell, collections::BTreeSet};

const MUTE: u32 = 1;
const PREVIEWS: u32 = 2;
const STATUS_ID: u32 = 3;

const START: u32 = 4;
const BLOCK: u32 = 5;

// Numeric identity is shared by plain and hashed account names. Load once
// when opening the engine, then update under its lock on either edit path.
thread_local! {
    static BLOCKED: RefCell<BTreeSet<u64>> = RefCell::new(BTreeSet::new());
    static BLOCK_EDITS: Signal = Signal::new();
}

pub fn reset() {
    BLOCKED.with(|ids| ids.borrow_mut().clear());
    BLOCK_EDITS.with(Signal::notify_all);
}

pub fn blocked(id: u64) -> bool {
    BLOCKED.with(|ids| ids.borrow().contains(&id))
}

pub fn has_blocks() -> bool {
    BLOCKED.with(|ids| !ids.borrow().is_empty())
}

pub fn visible(msg: &crate::store::Msg) -> bool {
    use crate::store::code;
    !msg.deleted && (matches!(msg.kind, code::GROUP | code::SAFETY) || !blocked(msg.from))
}

/// Cached reply previews do not identify the author. When a conversation
/// may include blocked authors, only allow quotes of visible lines.
pub fn filter_quotes<'a>(lines: impl Iterator<Item = &'a mut crate::api::MessageLine>) {
    let rows: Vec<_> = lines.collect();
    let visible: BTreeSet<_> = rows.iter().map(|row| row.id.clone()).collect();
    for row in rows {
        if !row.reply_to.as_ref().is_some_and(|id| visible.contains(id)) {
            row.reply_preview = None;
        }
    }
}

pub fn viewer() -> Result<String> {
    let user = crate::me()?;
    if host::sender() != envelope::view_address(&host::service()) {
        return Err(Error::new("Open this action in Chat."));
    }
    Ok(user)
}

pub fn other(user: &str, account: &str) -> Result<u64> {
    let id = crate::engine::account(account)?;
    if id == 0 || id == crate::engine::account(user)? {
        return Err(Error::new("Choose another account."));
    }
    Ok(id)
}

pub async fn load_blocks() -> Result<Vec<u64>> {
    let ids: Vec<_> = all_local()
        .await?
        .into_iter()
        .filter_map(|(id, s)| (s.number(BLOCK) == 1).then_some(id))
        .collect();
    BLOCKED.with(|cache| *cache.borrow_mut() = ids.iter().copied().collect());
    Ok(ids)
}

pub async fn serve_blocks() -> Result<Live> {
    let owner = viewer()?;
    let signal = BLOCK_EDITS.with(Signal::clone);
    pcp::live::serve(&signal, || async {
        let ids = {
            let _guard = crate::engine::lock().await;
            if owner != viewer()? {
                return Err(Error::new("Account changed."));
            }
            load_blocks().await?
        };
        let names: crate::api::BlockedAccounts =
            kept::worded_now(|| ids.iter().copied().map(kept::written).collect()).await?;
        if owner != viewer()? {
            return Err(Error::new("Account changed."));
        }
        Ok(Live {
            block: 0,
            pending: false,
            followed: true,
            answer: psio::to_pssz(&names),
        })
    })
    .await
}

pub async fn set_block(account: String, blocked: bool) -> Result<bool> {
    let owner = viewer()?;
    other(&owner, &account)?;
    let prior = snapshot(account.clone()).await?;
    if owner != viewer()? {
        return Err(Error::new("Account changed."));
    }
    let edit = Edit {
        account,
        revision: prior.revision,
        value: Value {
            id: BLOCK,
            inherited: !blocked,
            number: i32::from(blocked),
            text: String::new(),
        },
    };
    save(edit).await?;
    changed();
    Ok(true)
}

pub fn schema() -> Schema {
    Schema {
        version: 1,
        fields: vec![
            Field {
                id: MUTE,
                kind: TOGGLE,
                label: "Mute direct alerts".into(),
                help: "Keep messages and unread markers in Chat. Exclude this conversation from future Home notices and the badge count.".into(),
                ..Default::default()
            },
            Field {
                id: PREVIEWS,
                kind: TOGGLE,
                label: "Show message previews".into(),
                help: "Include direct message text in new Home notices. A message request always stays private.".into(),
                ..Default::default()
            },
            Field {
                id: STATUS_ID,
                kind: STATUS,
                label: "Direct conversation".into(),
                help: "Based on Chat’s current state on this device.".into(),
                ..Default::default()
            },
            Field {
                id: START,
                kind: LINK,
                label: "Start a chat".into(),
                help: "Open a direct conversation with this person.".into(),
                ..Default::default()
            },
            Field {
                id: BLOCK,
                kind: TOGGLE,
                label: "Block in Chat".into(),
                help: "Hide this person’s messages and silence incoming calls from them in Chat on this device.".into(),
                ..Default::default()
            },
        ],
    }
}

/// Do not resolve names, unlock the device or open a conversation for a
/// status lookup. The same pure account conversion handles hashed names.
fn defaults(account: &str) -> Vec<Value> {
    let who = AccountNumber::from_text(account).map(|n| n.value);
    let status = crate::engine::with(|core| {
        if core.identity.is_none() {
            return "Chat is locked".to_owned();
        }
        match who.and_then(|peer| core.convs.get(&chat_core::conv::dm(core.me, peer))) {
            None => "No direct conversation".to_owned(),
            Some(row) if row.request => "Message request".to_owned(),
            Some(row) if row.unread == 0 => "All caught up".to_owned(),
            Some(row) => format!("{} unread", row.unread),
        }
    });
    vec![
        Value::number(MUTE, 0),
        Value::number(PREVIEWS, 1),
        Value::text(STATUS_ID, status),
        Value::text(START, format!("/new/{account}")),
        Value::number(BLOCK, 0),
    ]
}

pub async fn snapshot(account: String) -> Result<Snapshot> {
    load_local(&account, defaults(&account)).await
}

pub async fn save(edit: Edit) -> Result<Snapshot> {
    let fields = defaults(&edit.account);
    if edit.value.id != BLOCK {
        return save_local(edit, fields).await;
    }
    let owner = host::user();
    let id = other(&owner, &edit.account)?;
    let _guard = crate::engine::lock().await;
    if owner != host::user() {
        return Err(Error::new("Account changed."));
    }
    let saved = save_local(edit, fields).await?;
    BLOCKED.with(|ids| {
        if saved.number(BLOCK) == 1 {
            ids.borrow_mut().insert(id);
        } else {
            ids.borrow_mut().remove(&id);
        }
    });
    BLOCK_EDITS.with(Signal::notify_all);
    let open = crate::engine::with(|core| {
        core.noticed.clear();
        core.identity.is_some()
    });
    crate::live::say();
    if open {
        crate::badge::look();
    }
    Ok(saved)
}

pub fn muted(row: &crate::store::ConvRow, settings: Option<&Snapshot>) -> bool {
    !row.group && settings.is_some_and(|prefs| prefs.number(MUTE) == 1 || prefs.number(BLOCK) == 1)
}

pub fn preview(row: &crate::store::ConvRow, settings: Option<&Snapshot>, words: String) -> String {
    if row.request {
        return crate::badge::REQUEST.to_owned();
    }
    if !row.group
        && settings.is_some_and(|prefs| {
            prefs
                .values
                .iter()
                .any(|v| v.id == PREVIEWS && v.number == 0)
        })
    {
        "New message".to_owned()
    } else {
        words
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn block_hides_messages_without_removing_group_state() {
        use crate::store::{code, ConvRow, Msg};
        assert!(other("alice", "alice").is_err());
        let peer = other("alice", "bob").unwrap();
        BLOCKED.with(|ids| ids.borrow_mut().insert(peer));
        let mut msg = Msg {
            from: peer,
            kind: code::TEXT,
            ..Default::default()
        };
        assert!(!visible(&msg));
        msg.kind = code::GROUP;
        assert!(visible(&msg));
        let policy = Snapshot {
            revision: 1,
            values: vec![Value::number(BLOCK, 1)],
        };
        assert!(muted(&ConvRow::default(), Some(&policy)));
        reset();
        msg.kind = code::TEXT;
        assert!(visible(&msg));
    }
    #[test]
    fn direct_only_and_requests_are_never_revealed() {
        let mut dm = crate::store::ConvRow::default();
        let policy = Snapshot {
            revision: 1,
            values: vec![Value::number(MUTE, 1), Value::number(PREVIEWS, 0)],
        };
        fn words(row: &crate::store::ConvRow, prefs: Option<&Snapshot>) -> String {
            preview(row, prefs, "hello".into())
        }
        assert!(!muted(&dm, None));
        assert_eq!(words(&dm, None), "hello");
        assert!(muted(&dm, Some(&policy)));
        assert_eq!(words(&dm, Some(&policy)), "New message");
        dm.group = true;
        assert!(!muted(&dm, Some(&policy)));
        assert_eq!(words(&dm, Some(&policy)), "hello");
        dm.request = true;
        assert_eq!(words(&dm, None), crate::badge::REQUEST);
    }
}

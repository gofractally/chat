//! Direct-conversation notification policy, available even before unlocking Chat.
//! These are plain host-local preferences, separate from Chat's sealed, synced
//! conversation state. No message or conversation name goes into them.
use crate::contact_settings::*;
use psibase_client_plugin::{names::AccountNumber, Result};

const MUTE: u32 = 1;
const PREVIEWS: u32 = 2;
const STATUS_ID: u32 = 3;

const START: u32 = 4;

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
    ]
}

pub async fn snapshot(account: String) -> Result<Snapshot> {
    load_local(&account, defaults(&account)).await
}

pub async fn save(edit: Edit) -> Result<Snapshot> {
    let fields = defaults(&edit.account);
    // The next normal badge read/notification will use these overrides.
    // A settings edit must never trigger name resolution or an alert.
    save_local(edit, fields).await
}

pub fn muted(row: &crate::store::ConvRow, settings: Option<&Snapshot>) -> bool {
    !row.group && settings.is_some_and(|prefs| prefs.number(MUTE) == 1)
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

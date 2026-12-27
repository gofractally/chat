//! Chat's prepared private queries. The host forwards the PQL request and
//! response as bytes. Only the generated code knows the selected fields.
//! The real service test includes this module to exercise both ends.

use psibase::AccountNumber;
use psibase_client_plugin::{Error, Result};
use psio::graphql::prepared::Answer;
#[path = "direct_pql.rs"]
pub mod queries;
use queries::{accounts, heads, inbox, keys, mail, pulse};

/// The most accounts one `keysOf` names (the service's bound).
pub const MAX_KEYS: usize = 32;
/// The mails of one page of the inbox (the service's most).
pub const INBOX_PAGE: u32 = 50;

/// A row of the key directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyRow {
    pub account: String,
    pub version: u32,
    pub enc_key: Vec<u8>,
    pub sign_key: Vec<u8>,
}

/// What the service says of an account name: whether the network has
/// such an account, and its chat keys if it has set any.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Known {
    pub account: String,
    pub exists: bool,
    pub keys: Option<KeyRow>,
}

/// A mail of the user's inbox.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MailRow {
    pub id: u64,
    pub from: String,
    pub sent: u32,
    pub expires: u32,
    pub size: u32,
    pub body: Vec<u8>,
}

/// One page of the inbox. `more`: there is another, after `end`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InboxPage {
    pub mails: Vec<MailRow>,
    pub more: bool,
    pub end: Option<String>,
}

fn account(name: &str) -> Result<AccountNumber> {
    AccountNumber::from_exact(name).map_err(|_| Error::new("invalid Chat account"))
}
fn accounts(names: &[String]) -> Result<Vec<AccountNumber>> {
    names.iter().map(|name| account(name)).collect()
}

pub fn keys_of(names: &[String]) -> Result<Vec<u8>> {
    keys::Variables {
        accounts: accounts(names)?,
    }
    .request()
    .map_err(Error::new)
}

pub fn accounts_of(names: &[String]) -> Result<Vec<u8>> {
    accounts::Variables {
        accounts: accounts(names)?,
    }
    .request()
    .map_err(Error::new)
}

pub fn inbox(user: &str, after: Option<&str>) -> Result<Vec<u8>> {
    inbox::Variables {
        user: account(user)?,
        after: after.map(str::to_owned),
    }
    .request()
    .map_err(Error::new)
}

/// Only the metadata for reconciliation. Never fetch bodies on this path.
pub fn heads(user: &str, after: Option<&str>) -> Result<Vec<u8>> {
    heads::Variables {
        user: account(user)?,
        after: after.map(str::to_owned),
    }
    .request()
    .map_err(Error::new)
}

pub fn mail(user: &str, id: u64) -> Result<Vec<u8>> {
    mail::Variables {
        user: account(user)?,
        id,
    }
    .request()
    .map_err(Error::new)
}

/// Subscribing to this service also delivers private mail and signalling events.
pub fn pulse() -> Result<Vec<u8>> {
    pulse::Variables {}.request().map_err(Error::new)
}

fn data<T>(answer: std::result::Result<Answer<T>, &str>) -> Result<T> {
    match answer.map_err(Error::new)? {
        Answer::Data {
            data: Some(d),
            errors,
        } if errors.is_empty() => Ok(d),
        Answer::Data { errors, .. } => Err(Error::new(
            errors
                .into_iter()
                .next()
                .map(|e| e.message)
                .unwrap_or_else(|| "the chat service gave no answer".into()),
        )),
        Answer::OtherDefinitions => Err(Error::new("Chat query schema mismatch")),
        Answer::Refused(why) => Err(Error::new(why)),
    }
}

fn present<T>(field: Option<T>) -> Result<T> {
    field.ok_or_else(|| Error::new("the chat service gave no answer"))
}

pub fn read_keys(answer: &[u8]) -> Result<Vec<Option<KeyRow>>> {
    Ok(present(data(keys::read(answer))?.keys_of)?
        .into_iter()
        .map(|key| {
            key.map(|k| KeyRow {
                account: k.account.to_string(),
                version: k.version,
                enc_key: k.enc_key,
                sign_key: k.sign_key,
            })
        })
        .collect())
}

pub fn read_accounts(answer: &[u8]) -> Result<Vec<Known>> {
    Ok(present(data(accounts::read(answer))?.accounts_of)?
        .into_iter()
        .map(|a| Known {
            account: a.account.to_string(),
            exists: a.exists,
            keys: a.keys.map(|k| KeyRow {
                account: k.account.to_string(),
                version: k.version,
                enc_key: k.enc_key,
                sign_key: k.sign_key,
            }),
        })
        .collect())
}

pub fn read_inbox(answer: &[u8]) -> Result<InboxPage> {
    let page = present(data(inbox::read(answer))?.inbox)?;
    Ok(InboxPage {
        mails: page
            .edges
            .into_iter()
            .map(|e| {
                let n = e.node;
                MailRow {
                    id: n.id,
                    from: n.from.to_string(),
                    sent: n.sent,
                    expires: n.expires,
                    size: n.size,
                    body: n.body,
                }
            })
            .collect(),
        more: page.page_info.has_next_page,
        end: page.page_info.end_cursor,
    })
}

pub fn read_heads(answer: &[u8]) -> Result<InboxPage> {
    let page = present(data(heads::read(answer))?.inbox)?;
    Ok(InboxPage {
        mails: page
            .edges
            .into_iter()
            .map(|e| {
                let n = e.node;
                MailRow {
                    id: n.id,
                    from: n.from.to_string(),
                    sent: n.sent,
                    expires: n.expires,
                    size: n.size,
                    body: Vec::new(),
                }
            })
            .collect(),
        more: page.page_info.has_next_page,
        end: page.page_info.end_cursor,
    })
}

pub fn read_mail(answer: &[u8]) -> Result<Option<MailRow>> {
    Ok(present(data(mail::read(answer))?.mail)?.map(|n| MailRow {
        id: n.id,
        from: n.from.to_string(),
        sent: n.sent,
        expires: n.expires,
        size: n.size,
        body: n.body,
    }))
}

pub fn read_pulse(answer: &[u8]) -> Result<u32> {
    Ok(data(pulse::read(answer))?.head_block)
}

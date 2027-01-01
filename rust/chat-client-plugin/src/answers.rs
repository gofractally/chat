//! The one module of query text and answer parsing: what is asked of
//! Chat's query service (`r-chat`), and what its answers are. Nothing else
//! in the plugin, and nothing in a view, knows what an answer looks like.
//! It needs no host and no chain.
//!
//! The text is GraphQL; the service takes compiled queries (pql) only, and
//! the plugin's HOST compiles the text and writes the pssz answer as the
//! JSON of a GraphQL response. No compiler is linked here.
//!
//! IT IS THE CLIENT'S ALONE. The JSON of an answer is read here, with
//! `serde_json`, and nowhere on the service's side: neither the service
//! nor the query service is built from this module, and no manifest of
//! theirs, of `chat-wire` or of `chat-core` names `serde_json` among
//! its dependencies, but the service's for its tests. (The platform's
//! own crates bring it into the build of each of the four, `psio`
//! into every one; no source of the four calls it but the service's
//! tests.) THAT THE SERVICE ANSWERS
//! WHAT IS READ HERE IS HELD BY FILES (`rust/chat-wire/vectors`, test
//! data and no code): each holds one text of this module and the answer
//! that the query service gives to it for a small state the file names.
//! The service's tests set that state up on a chain, ask the file's text
//! and hold the answer to the file; the tests at the end of this module
//! hold each text to the one written here, and read each answer with
//! the readers here. So neither side's tests are built from the other's
//! code.

use psibase_client_plugin::{Error, Result};
use serde_json::Value;

/// The most accounts one `keysOf` or `accountsOf` names: the figure the
/// query service holds both to, named from where it stands.
pub const MAX_KEYS: usize = chat_wire::limits::MAX_RECIPIENTS;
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

/// A string as GraphQL text takes it.
pub fn quoted(text: &str) -> String {
    serde_json::to_string(text).unwrap_or_else(|_| "\"\"".to_string())
}

/// The key rows of up to [`MAX_KEYS`] accounts, in the order asked.
pub fn keys_of(accounts: &[String]) -> String {
    let names: Vec<String> = accounts.iter().map(|account| quoted(account)).collect();
    format!(
        "query {{ keysOf(accounts: [{}]) {{ account version encKey signKey }} }}",
        names.join(", ")
    )
}

/// Whether up to [`MAX_KEYS`] names are accounts, and their key rows, in the order asked.
pub fn accounts_of(accounts: &[String]) -> String {
    let names: Vec<String> = accounts.iter().map(|account| quoted(account)).collect();
    format!("query {{ accountsOf(accounts: [{}]) {{ account exists keys {{ account version encKey signKey }} }} }}", names.join(", "))
}

/// One page of `user`'s inbox, oldest first. `bodies`: with each mail's
/// body (without: only what is there).
pub fn inbox(user: &str, after: Option<&str>, bodies: bool) -> String {
    let after = after
        .map(|cursor| format!(", after: {}", quoted(cursor)))
        .unwrap_or_default();
    let body = if bodies { " body" } else { "" };
    format!(
        "query {{ inbox(user: {}, first: {INBOX_PAGE}{after}) {{ edges {{ node {{ id from sent expires size{body} }} }} pageInfo {{ hasNextPage endCursor }} }} }}",
        quoted(user)
    )
}

/// One mail of `user`'s inbox, by its id.
pub fn mail(user: &str, id: u64) -> String {
    format!(
        "query {{ mail(user: {}, id: {id}) {{ id from sent expires size body }} }}",
        quoted(user)
    )
}

/// What a subscription asks: nothing that is kept.
pub const PULSE: &str = "query { headBlock }";

// ---------------------------------------------------------------- answers

/// The data of a GraphQL answer; a refusal is the failure, in the
/// service's words.
pub fn data(answer: &[u8]) -> Result<Value> {
    let mut answer: Value = serde_json::from_slice(answer)
        .map_err(|e| Error::new(format!("the chat service's answer: {e}")))?;
    if let Some(error) = answer
        .get("errors")
        .and_then(Value::as_array)
        .and_then(|errors| errors.first())
    {
        return Err(Error::new(
            error
                .get("message")
                .and_then(Value::as_str)
                .map_or_else(|| error.to_string(), str::to_string),
        ));
    }
    match answer.get_mut("data").map(Value::take) {
        Some(data) if !data.is_null() => Ok(data),
        _ => Err(Error::new("the chat service gave no answer")),
    }
}

/// A number of an answer: a number, or text where JSON's number would not hold it.
fn number(value: &Value, name: &str) -> Result<u64> {
    let field = &value[name];
    field
        .as_u64()
        .or_else(|| field.as_str().and_then(|text| text.parse().ok()))
        .ok_or_else(|| Error::new(format!("the chat service's answer: {name} is not a number")))
}

fn text(value: &Value, name: &str) -> Result<String> {
    value[name]
        .as_str()
        .map(str::to_string)
        .ok_or_else(|| Error::new(format!("the chat service's answer: {name} is not text")))
}

fn bytes(value: &Value, name: &str) -> Result<Vec<u8>> {
    psio::hex::from_hex(&text(value, name)?)
        .map_err(|_| Error::new(format!("the chat service's answer: {name} is not hex")))
}

fn key_row(value: &Value) -> Result<KeyRow> {
    Ok(KeyRow {
        account: text(value, "account")?,
        version: number(value, "version")? as u32,
        enc_key: bytes(value, "encKey")?,
        sign_key: bytes(value, "signKey")?,
    })
}

fn mail_row(value: &Value) -> Result<MailRow> {
    Ok(MailRow {
        id: number(value, "id")?,
        from: text(value, "from")?,
        sent: number(value, "sent")? as u32,
        expires: number(value, "expires")? as u32,
        size: number(value, "size")? as u32,
        // (Not asked for where only the ids are wanted.)
        body: if value["body"].is_null() {
            Vec::new()
        } else {
            bytes(value, "body")?
        },
    })
}

/// The answer to [`keys_of`]: none for an account that has set no keys.
pub fn read_keys(answer: &[u8]) -> Result<Vec<Option<KeyRow>>> {
    let data = data(answer)?;
    let rows = data["keysOf"]
        .as_array()
        .ok_or_else(|| Error::new("the chat service's answer: keysOf is not a list"))?;
    rows.iter()
        .map(|row| {
            if row.is_null() {
                Ok(None)
            } else {
                key_row(row).map(Some)
            }
        })
        .collect()
}

/// The answer to [`accounts_of`].
pub fn read_accounts(answer: &[u8]) -> Result<Vec<Known>> {
    let data = data(answer)?;
    let rows = data["accountsOf"]
        .as_array()
        .ok_or_else(|| Error::new("the chat service's answer: accountsOf is not a list"))?;
    rows.iter()
        .map(|row| {
            Ok(Known {
                account: text(row, "account")?,
                exists: row["exists"].as_bool().ok_or_else(|| {
                    Error::new("the chat service's answer: exists is not yes or no")
                })?,
                keys: if row["keys"].is_null() {
                    None
                } else {
                    Some(key_row(&row["keys"])?)
                },
            })
        })
        .collect()
}

/// The answer to [`inbox`].
pub fn read_inbox(answer: &[u8]) -> Result<InboxPage> {
    let data = data(answer)?;
    let page = &data["inbox"];
    let edges = page["edges"]
        .as_array()
        .ok_or_else(|| Error::new("the chat service's answer: inbox has no edges"))?;
    Ok(InboxPage {
        mails: edges
            .iter()
            .map(|edge| mail_row(&edge["node"]))
            .collect::<Result<_>>()?,
        more: page["pageInfo"]["hasNextPage"].as_bool().unwrap_or(false),
        end: page["pageInfo"]["endCursor"].as_str().map(str::to_string),
    })
}

/// The answer to [`mail`]: none if it is not there (any more).
pub fn read_mail(answer: &[u8]) -> Result<Option<MailRow>> {
    let data = data(answer)?;
    if data["mail"].is_null() {
        return Ok(None);
    }
    mail_row(&data["mail"]).map(Some)
}

#[cfg(test)]
mod vectors {
    //! THE FILES OF WHAT IS ASKED AND ANSWERED (`rust/chat-wire/vectors`),
    //! each read with this module: the text it says is asked is the text
    //! written here, and the answer it says is given reads as the typed
    //! rows below. The service's tests hold the query service's answers
    //! to the same files. THE STATE a file is of (each says its own):
    //! alice, bob and carol set their keys once; mallory is an account
    //! without keys; no account is named `nobody`, with a number after
    //! it or without; the chain's first two mails are bob's, one from
    //! alice and one from carol. (One file is of another state: 51
    //! mails for bob, for a page that is full.)
    use super::*;
    use chat_wire::limits::{DEFAULT_TTL, KEY_LEN};

    /// The text a file's step says is asked, and the answer it says is
    /// given: the bytes a host hands the plugin.
    fn step(step: &Value) -> (String, Vec<u8>) {
        let query = step["query"].as_str().expect("a vector file says its query");
        assert!(step["answer"].is_object(), "a vector file says its answer");
        (query.to_string(), serde_json::to_vec(&step["answer"]).unwrap())
    }

    /// What a file says is asked and answered.
    fn vector(file: &str) -> (String, Vec<u8>) {
        step(&serde_json::from_str(file).expect("a vector file is JSON"))
    }

    /// What a file says is asked and answered NEXT (`next`), by the
    /// same account in the same state.
    fn next(file: &str) -> (String, Vec<u8>) {
        let file: Value = serde_json::from_str(file).expect("a vector file is JSON");
        step(&file["next"])
    }

    fn names(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| name.to_string()).collect()
    }

    /// A key as the service's tests make it: `n` in every byte but the
    /// first, which is 2 or 3.
    fn key(n: u8) -> Vec<u8> {
        let mut key = vec![n; KEY_LEN];
        key[0] = 2 + n % 2;
        key
    }

    /// The first keys of the `n`-th of the three.
    fn keys(account: &str, n: u8) -> KeyRow {
        KeyRow {
            account: account.into(),
            version: 1,
            enc_key: key(n),
            sign_key: key(10 + n),
        }
    }

    /// The time the files say a mail was sent at.
    const SENT: u32 = 1_800_000_000;

    fn mail_row(id: u64, from: &str, body: &[u8]) -> MailRow {
        MailRow {
            id,
            from: from.into(),
            sent: SENT,
            expires: SENT + DEFAULT_TTL,
            size: 10,
            body: body.to_vec(),
        }
    }

    #[test]
    fn the_key_rows_are_asked_by_the_files_text_and_its_answer_is_read() {
        let (query, answer) = vector(include_str!("../../chat-wire/vectors/keys-of.json"));
        assert_eq!(keys_of(&names(&["bob", "mallory", "alice"])), query);
        // In the order asked; none for the account that set no keys.
        let rows = vec![Some(keys("bob", 1)), None, Some(keys("alice", 0))];
        assert_eq!(read_keys(&answer), Ok(rows));
    }

    /// AS MANY NAMES AS ONE QUESTION TAKES ([`MAX_KEYS`], the service's
    /// own figure): the text written here for that many is the file's,
    /// name for name, and its answer has a place for each.
    #[test]
    fn the_most_names_one_question_takes_are_asked_by_the_files_text_and_its_answer_is_read() {
        let (query, answer) = vector(include_str!("../../chat-wire/vectors/keys-of-most.json"));
        // Names nobody has, and carol in the eighth place.
        let name = |n: usize| match n {
            7 => "carol".to_string(),
            _ => format!("nobody{n}"),
        };
        let most: Vec<String> = (0..MAX_KEYS).map(name).collect();
        assert_eq!(keys_of(&most), query);
        let mut rows = vec![None; MAX_KEYS];
        rows[7] = Some(keys("carol", 2));
        assert_eq!(read_keys(&answer), Ok(rows));
    }

    #[test]
    fn who_exists_is_asked_by_the_files_text_and_its_answer_is_read() {
        let (query, answer) = vector(include_str!("../../chat-wire/vectors/accounts-of.json"));
        assert_eq!(accounts_of(&names(&["bob", "mallory", "nobody", "chat"])), query);
        let known = |account: &str, exists: bool, keys: Option<KeyRow>| Known {
            account: account.into(),
            exists,
            keys,
        };
        let rows = vec![
            known("bob", true, Some(keys("bob", 1))),
            known("mallory", true, None),
            known("nobody", false, None),
            known("chat", true, None),
        ];
        assert_eq!(read_accounts(&answer), Ok(rows));
    }

    #[test]
    fn an_inbox_page_is_asked_by_the_files_text_and_its_answer_is_read() {
        let (query, answer) = vector(include_str!("../../chat-wire/vectors/inbox.json"));
        assert_eq!(inbox("bob", None, true), query);
        let page = InboxPage {
            mails: vec![mail_row(1, "alice", b"sealed one"), mail_row(2, "carol", b"sealed two")],
            more: false,
            end: Some("0000000000000002".into()),
        };
        assert_eq!(read_inbox(&answer), Ok(page));
    }

    #[test]
    fn the_page_after_a_cursor_without_bodies_is_asked_by_the_files_text_and_read() {
        let (query, answer) = vector(include_str!("../../chat-wire/vectors/inbox-after.json"));
        assert_eq!(inbox("bob", Some("0000000000000001"), false), query);
        // (A mail that was asked for without its body has none here; its size says how long it is.)
        let page = InboxPage {
            mails: vec![mail_row(2, "carol", b"")],
            more: false,
            end: Some("0000000000000002".into()),
        };
        assert_eq!(read_inbox(&answer), Ok(page));
    }

    /// A FULL PAGE, AND ITS CURSOR FOLLOWED. The file's first answer is
    /// a page of as many mails as one page asks for, with the word that
    /// there is another. The text written here FROM THE END THAT WAS
    /// READ is the text the file says is asked next, and its answer is
    /// the one mail left and the word that there is no more.
    #[test]
    fn a_full_page_says_there_is_another_and_the_text_from_its_end_is_the_files_next() {
        let file = include_str!("../../chat-wire/vectors/inbox-full.json");
        let (query, answer) = vector(file);
        assert_eq!(inbox("bob", None, true), query);
        let first = read_inbox(&answer).unwrap();
        assert_eq!((first.mails.len(), first.more), (INBOX_PAGE as usize, true));
        let (query, answer) = next(file);
        assert_eq!(inbox("bob", first.end.as_deref(), true), query);
        let second = read_inbox(&answer).unwrap();
        assert_eq!((second.mails.len(), second.more), (1, false));
        assert_eq!(second.end, Some("0000000000000033".into()));
        // Every mail of the 51 once, in the order of the ids, each with its own ten bytes.
        let all: Vec<MailRow> = first.mails.into_iter().chain(second.mails).collect();
        let sealed = |id: u64| mail_row(id, "alice", format!("sealed {id:03}").as_bytes());
        assert_eq!(all, (1..=51).map(sealed).collect::<Vec<MailRow>>());
    }

    /// A PAGE OF EXACTLY THE MOST, AND NO MAIL AFTER IT: the file's
    /// fifty and their end, with the word that there is NO other. (The
    /// service's tests hold the query service to that answer while the
    /// file's 51st mail is not yet sent.) THE WORD IS READ, NOT THE
    /// COUNT: the page is the last, though it is full.
    #[test]
    fn a_page_of_exactly_the_most_with_the_word_that_there_is_no_other_is_the_last() {
        let file = include_str!("../../chat-wire/vectors/inbox-full.json");
        let file: Value = serde_json::from_str(file).expect("a vector file is JSON");
        let mut answer = file["answer"].clone();
        answer["data"]["inbox"]["pageInfo"]["hasNextPage"] = false.into();
        let page = read_inbox(&serde_json::to_vec(&answer).unwrap()).unwrap();
        assert_eq!((page.mails.len(), page.more), (INBOX_PAGE as usize, false));
        assert_eq!(page.end, Some("0000000000000032".into()));
    }

    #[test]
    fn a_refusal_is_read_as_a_failure_in_the_services_words() {
        let (query, answer) = vector(include_str!("../../chat-wire/vectors/inbox-refused.json"));
        // (The same text as the inbox's own: it is another account that asks.)
        assert_eq!(inbox("bob", None, true), query);
        let words = "permission denied: this is answered to 'bob' only, signed in to chat";
        assert_eq!(read_inbox(&answer), Err(Error::new(words)));
    }

    #[test]
    fn one_mail_is_asked_by_the_files_text_and_its_answer_is_read() {
        let (query, answer) = vector(include_str!("../../chat-wire/vectors/mail.json"));
        assert_eq!(mail("bob", 1), query);
        assert_eq!(read_mail(&answer), Ok(Some(mail_row(1, "alice", b"sealed one"))));
        // A mail that is not there is none, and no failure.
        let (query, answer) = vector(include_str!("../../chat-wire/vectors/mail-none.json"));
        assert_eq!(mail("bob", 3), query);
        assert_eq!(read_mail(&answer), Ok(None));
    }

    #[test]
    fn what_a_subscription_asks_is_the_files_text_and_its_answer_is_data() {
        let (query, answer) = vector(include_str!("../../chat-wire/vectors/pulse.json"));
        assert_eq!(PULSE, query);
        assert!(data(&answer).unwrap()["headBlock"].is_u64());
    }
}

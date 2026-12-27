//! Simulated PQL transport. Check the entire generated request with its
//! decoded parameters before answering from this world's in-memory chain.
use super::{account, Chain, Mail, DEFAULT_TTL, MAX_RECIPIENTS};
use chat_client_plugin::answers::queries::{accounts, heads, inbox, keys, mail, pulse};
use psibase::AccountNumber;
use psio::{from_pssz, to_pssz};

#[derive(Clone, Debug)]
pub enum Query {
    Keys(Vec<AccountNumber>),
    Accounts(Vec<AccountNumber>),
    Inbox(Option<String>),
    Heads(Option<String>),
    Mail(u64),
}

impl Query {
    pub fn parse(reader: &str, input: &[u8]) -> Option<Self> {
        let pql = &input[8..];
        let read = |len: usize, slot: usize, fixed: bool| {
            let bytes = &pql[len..];
            let index = 2 + slot * 2;
            let at = u16::from_le_bytes(bytes[index..index + 2].try_into().unwrap()) as usize;
            if at == 0 {
                return None;
            }
            if fixed {
                return Some(&bytes[at..at + 8]);
            }
            let size = u16::from_le_bytes(bytes[at..at + 2].try_into().unwrap()) as usize;
            Some(&bytes[at + 2..at + 2 + size])
        };
        let user = AccountNumber::new(account(reader));
        let id = if pql.starts_with(keys::PQL) {
            let vars = keys::Variables {
                accounts: from_pssz(read(keys::PQL.len(), 0, false).unwrap()).unwrap(),
            };
            assert_eq!(input, vars.request().unwrap());
            Self::Keys(vars.accounts)
        } else if pql.starts_with(accounts::PQL) {
            let vars = accounts::Variables {
                accounts: from_pssz(read(accounts::PQL.len(), 0, false).unwrap()).unwrap(),
            };
            assert_eq!(input, vars.request().unwrap());
            Self::Accounts(vars.accounts)
        } else if pql.starts_with(inbox::PQL) {
            let vars = inbox::Variables {
                user,
                after: read(inbox::PQL.len(), 1, false).map(|v| from_pssz(v).unwrap()),
            };
            assert_eq!(input, vars.request().unwrap());
            Self::Inbox(vars.after)
        } else if pql.starts_with(heads::PQL) {
            let vars = heads::Variables {
                user,
                after: read(heads::PQL.len(), 1, false).map(|v| from_pssz(v).unwrap()),
            };
            assert_eq!(input, vars.request().unwrap());
            Self::Heads(vars.after)
        } else if pql.starts_with(mail::PQL) {
            let vars = mail::Variables {
                user,
                id: from_pssz(read(mail::PQL.len(), 1, true).unwrap()).unwrap(),
            };
            assert_eq!(input, vars.request().unwrap());
            Self::Mail(vars.id)
        } else {
            return None;
        };
        Some(id)
    }

    pub fn field(&self) -> &'static str {
        match self {
            Self::Keys(_) => "keysOf",
            Self::Accounts(_) => "accountsOf",
            Self::Inbox(_) | Self::Heads(_) => "inbox",
            Self::Mail(_) => "mail",
        }
    }
}

fn framed(data: Vec<u8>) -> Vec<u8> {
    let mut reply = vec![0];
    reply.extend((data.len() as u32).to_le_bytes());
    reply.extend(data);
    reply.extend(to_pssz(&Vec::<u32>::new()));
    reply
}
pub fn first() -> Vec<u8> {
    framed(to_pssz(&pulse::Data { head_block: 1 }))
}
macro_rules! node {
    ($kind:path, $m:expr $(,$body:ident)?) => {{
        let m:&Mail=$m;
        $kind {id:m.id,from:AccountNumber::new(m.from),sent:1,expires:1+DEFAULT_TTL,
            size:m.body.len() as u32, $($body:m.body.clone(),)? }
    }};
}
impl Chain {
    pub fn answer(&mut self, user: &str, q: &Query) -> Vec<u8> {
        self.queries.push((user.to_owned(), q.clone()));
        let reader = account(user);
        let data = match q {
            Query::Keys(names) => {
                assert!(names.len() <= MAX_RECIPIENTS);
                let rows = names
                    .iter()
                    .map(|&account| {
                        self.keys
                            .get(&account.value)
                            .map(|(v, e, s)| keys::DataKeysOf {
                                account,
                                version: *v,
                                enc_key: e.clone(),
                                sign_key: s.clone(),
                            })
                    })
                    .collect();
                to_pssz(&keys::Data {
                    keys_of: Some(rows),
                })
            }
            Query::Accounts(names) => {
                assert!(names.len() <= MAX_RECIPIENTS);
                let rows = names
                    .iter()
                    .map(|&account| {
                        let keys = self.keys.get(&account.value).map(|(v, e, s)| {
                            accounts::DataAccountsOfKeys {
                                account,
                                version: *v,
                                enc_key: e.clone(),
                                sign_key: s.clone(),
                            }
                        });
                        accounts::DataAccountsOf {
                            account,
                            exists: keys.is_some() || self.accounts.contains(&account.value),
                            keys,
                        }
                    })
                    .collect();
                to_pssz(&accounts::Data {
                    accounts_of: Some(rows),
                })
            }
            Query::Inbox(after) | Query::Heads(after) => {
                let after = after
                    .as_ref()
                    .map_or(0, |s| u64::from_str_radix(s, 16).unwrap());
                let mut mine = self
                    .mails
                    .values()
                    .filter(|m| m.id > after && m.to.contains(&reader));
                let page: Vec<_> = mine.by_ref().take(50).collect();
                let has_next_page = mine.next().is_some();
                let end_cursor = page.last().map(|m| format!("{:016x}", m.id));
                if matches!(q, Query::Inbox(_)) {
                    let edges = page
                        .into_iter()
                        .map(|m| inbox::DataInboxEdges {
                            node: node!(inbox::DataInboxEdgesNode, m, body),
                        })
                        .collect();
                    let page_info = inbox::DataInboxPageInfo {
                        has_next_page,
                        end_cursor,
                    };
                    to_pssz(&inbox::Data {
                        inbox: Some(inbox::DataInbox { edges, page_info }),
                    })
                } else {
                    let edges = page
                        .into_iter()
                        .map(|m| heads::DataInboxEdges {
                            node: node!(heads::DataInboxEdgesNode, m),
                        })
                        .collect();
                    let page_info = heads::DataInboxPageInfo {
                        has_next_page,
                        end_cursor,
                    };
                    to_pssz(&heads::Data {
                        inbox: Some(heads::DataInbox { edges, page_info }),
                    })
                }
            }
            Query::Mail(id) => {
                let row = self
                    .mails
                    .get(id)
                    .filter(|m| m.to.contains(&reader))
                    .map(|m| node!(mail::DataMail, m, body));
                to_pssz(&mail::Data { mail: Some(row) })
            }
        };
        framed(data)
    }
}

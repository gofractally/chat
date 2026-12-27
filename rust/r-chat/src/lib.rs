//! Chat's queries.
//!
//! One GraphQL schema, served as pql and nothing else: a client compiles
//! its query text against the schema published at `/pql-schema` and posts
//! the compiled query to `/pql`; the answer is pssz (`psio::graphql`). No
//! query text is parsed here and no JSON is written: there is no `/graphql`.
//!
//! WHO MAY READ WHAT. The key directory is public, with whether an account
//! of a name exists (asked of Accounts), and so is the registry of rooms: a room's row, its members and its bans. An inbox, a mail and
//! the list of rooms an account joined are answered only when the
//! request's signed-in user is the user asked about, and the refusal is
//! the same words whatever the answer would have been.
//!
//! A CLOSED ROOM IS GONE AT ONCE. `closeRoom` removes the room's row and
//! only some of its membership and ban rows; the rest wait for `sweepRoom`,
//! and no event tells of their going. So every list is defined over rooms
//! that exist: the members and bans of a room that is gone are empty,
//! nobody is banned from it, and it is in nobody's `myRooms`. A client
//! applies the one event of the closing (`RoomChanged` with `present`
//! false) to all of them.
//!
//! EXPIRED ROWS ARE REFUSED. A mail whose time has run out stays in the
//! tables until an action removes it (`chat`: `send`, `sweep`), and no
//! event tells of its going. So that nothing can be read past its time,
//! and so that an answer does not depend on when somebody happened to
//! sweep, an inbox answer is defined as: the rows addressed to the user,
//! not acknowledged by it, WITH `expires` GREATER THAN THE TIME OF THE
//! BLOCK THE ANSWER WAS READ AT (`time`, beside `headBlock`). This is the
//! one place a field depends on the block of the query, by the owner's
//! decision. A client keeps its copy in step without asking again: it
//! applies `Mail` and `Acked` events, and drops a row by itself when the
//! chain's time reaches the row's `expires`.
//!
//! A ROOM'S NAME IS TEXT (`String`), in every argument and every answer.
//! THE NETWORK'S OWN ROOM (`chat_wire::DEFAULT_ROOM`) is a room like any
//! other for browsing, joining, membership checks and peer discovery.
//! Its name is reserved. It is not in `featuredRooms`,
//! which is the order of the other rooms (a client shows it first itself,
//! under the network's name and logo: its `title` and `picture` are not
//! what is shown).
//!
//! Every query is a key lookup or one bounded page of a range.

#[psibase::service(name = "chat+1", query = "Query")]
#[allow(non_snake_case)]
mod service {
    use chat::tables::{
        BanTable, BodyTable, FeaturedTable, InboxTable, KeysTable, MailHead, MailTable,
        MemberTable, PolicyTable, RoomTable, WorkQuote, WorkQuoteTable, WorkTable,
    };
    use chat_wire::limits::{a_room_name, name_byte, MAX_RECIPIENTS, ROOM_NAME_MAX};
    use psibase::services::{accounts, http_server};
    use psibase::*;
    use psio::graphql::{Connection, Edge, PageInfo};
    use std::ops::Bound;

    const CHAT: AccountNumber = chat::SERVICE;

    /// The most mails one page of an inbox has.
    pub const MAX_ROWS: usize = 50;
    /// The mails of a page when `first` is not given.
    pub const DEFAULT_ROWS: usize = 25;
    /// The most bytes of bodies one page carries (a body is up to 16 KiB):
    /// a page ends before the mail that would pass it, and always has at
    /// least one mail.
    pub const MAX_PAGE_BYTES: usize = 256 * 1024;
    /// The most inbox rows one page looks at. Rows that are expired and not
    /// yet removed are looked at and left out; this bounds the walk over them.
    pub const MAX_SCAN: usize = 200;

    const NOT_A_CURSOR: &str = "not a cursor of this list";

    /// What a field that can refuse answers: the refusal is the field's
    /// error, in these words, and the field is null.
    type Answer<T> = Result<T, String>;

    /// An account's public chat keys. A key is 33 bytes.
    #[derive(psio::GraphqlObject)]
    pub struct Keys {
        pub account: AccountNumber,
        pub version: u32,
        pub enc_key: Vec<u8>,
        pub sign_key: Vec<u8>,
        pub set_at: u32,
    }

    /// What is known of an account name: whether the network has an
    /// account of that name (Accounts says), and its chat keys if it has
    /// set any. An account that exists and has no keys has not opened Chat.
    #[derive(psio::GraphqlObject)]
    pub struct Account {
        pub account: AccountNumber,
        pub exists: bool,
        pub keys: Option<Keys>,
    }

    /// A mail in a reader's inbox. `body`: the sealed bytes.
    #[derive(psio::GraphqlObject)]
    pub struct Mail {
        pub id: u64,
        pub from: AccountNumber,
        pub sent: u32,
        pub expires: u32,
        pub size: u32,
        pub body: Vec<u8>,
    }

    /// A room of the registry, as `chat` keeps it. `name`: its name, text
    /// of 3 to 32 small letters, digits and hyphens. `picture`: the binary
    /// content id (36 bytes) of a file kept in Files, as hex; empty for
    /// none. `accent`: a hue, 0 to 359. `admins`: in the order they were
    /// set. `public` is true and `keeper` is what was given.
    // (`public` and `keeper`: neither has any behaviour yet.)
    #[derive(psio::GraphqlObject)]
    pub struct Room {
        pub name: String,
        pub title: String,
        pub description: String,
        pub picture: String,
        pub accent: u32,
        pub creator: AccountNumber,
        pub admins: Vec<AccountNumber>,
        pub public: bool,
        pub created: u32,
        pub keeper: Option<AccountNumber>,
        pub members: u32,
        pub bans: u32,
    }

    /// An account of one of a room's lists: a member, or a banned account.
    #[derive(psio::GraphqlObject)]
    pub struct RoomAccount {
        pub room: String,
        pub account: AccountNumber,
    }

    fn room_of(row: chat::tables::Room) -> Room {
        Room {
            name: row.name,
            title: row.title,
            description: row.description,
            picture: psio::hex::to_hex_lower(&row.picture),
            accent: row.accent as u32,
            creator: row.creator,
            admins: row.admins,
            public: row.public,
            created: row.created,
            keeper: row.keeper,
            members: row.members,
            bans: row.bans,
        }
    }

    /// Room details plus membership at the block of the query.
    #[derive(psio::GraphqlObject)]
    pub struct RoomCard {
        pub images: bool,
        pub slow: u32,
        pub work_target: u32,
        pub work_since: u32,
        pub work_revision: u32,
        pub room: Room,
        pub joined: bool,
        pub banned: bool,
    }

    /// A key and membership read together, including revocation.
    #[derive(psio::GraphqlObject)]
    pub struct RoomAccess {
        pub images: bool,
        pub slow: u32,
        pub work_target: u32,
        pub work_since: u32,
        pub work_revision: u32,
        pub eligible: bool,
        pub version: u32,
        pub signing: Vec<u8>,
        pub created: u32,
    }

    fn banned(name: &str, account: AccountNumber) -> bool {
        BanTable::with_service(CHAT)
            .get_index_pk()
            .get(&(name.to_owned(), account))
            .is_some()
    }
    fn joined(name: &str, account: AccountNumber) -> bool {
        MemberTable::with_service(CHAT)
            .get_index_pk()
            .get(&(name.to_owned(), account))
            .is_some()
    }
    fn policy(name: &str) -> (bool, u32) {
        PolicyTable::with_service(CHAT)
            .get_index_pk()
            .get(&name.to_owned())
            .map_or((true, 0), |p| (p.images, p.slow))
    }
    /// Current room policy and a specific work seed. Times are chain seconds,
    /// start is inclusive and end exclusive. Zero end means still current.
    #[derive(psio::GraphqlObject)]
    pub struct RoomWork {
        pub target: u32,
        pub effort: u32,
        pub revision: u32,
        pub since: u32,
        pub start: u32,
        pub end: u32,
        pub now: u32,
        pub owner: u64,
        pub chain: Vec<u8>,
        pub window: u32,
        pub difficulty: u32,
        pub seed: Vec<u8>,
        pub program: Vec<u8>,
        pub native: bool,
    }

    // Only @pwp can read its round rows. Ask its public workAt action
    // for the five typed fields if the network has installed that service.
    type Round = (u32, [u8; 32], u8, [u8; 32], u32);
    fn native_round(window: u32) -> Answer<Option<Round>> {
        let pwp = account!("pwp");
        let native = KvHandle::new(DbId::Native, &[], KvMode::Read);
        let deployed = kv_get::<CodeRow, _>(&native, &code_key(pwp))
            .map_err(|_| "Cannot read PoWeR Play installation")?
            .is_some_and(|r| r.codeHash != [0; 32]);
        if !deployed {
            return Ok(None);
        }
        let bytes = call(
            get_service(),
            pwp,
            method!("workAt"),
            &psio::to_pssz(&(window,)),
            0,
        )
        .map_err(|_| "Cannot read PoWeR Play round")?;
        let round =
            psio::from_pssz::<Option<Round>>(&bytes).map_err(|_| "Unsupported PoWeR Play round")?;
        if round.as_ref().is_some_and(|r| r.0 != window) {
            return Err("Invalid PoWeR Play window".into());
        }
        Ok(round)
    }

    fn work_policy(name: &String) -> (u32, u32, u32) {
        WorkTable::with_service(CHAT)
            .get_index_pk()
            .get(name)
            .filter(|r| r.target != 0)
            .map_or((0, 0, 0), |r| (r.target, r.since, r.revision))
    }
    fn card(room: Room, user: AccountNumber) -> RoomCard {
        let banned = banned(&room.name, user);
        let (images, slow) = policy(&room.name);
        let (work_target, work_since, work_revision) = work_policy(&room.name);
        RoomCard {
            work_target,
            work_since,
            work_revision,
            images,
            slow,
            joined: !banned && joined(&room.name, user),
            banned,
            room,
        }
    }
    fn eligible(name: &str, user: AccountNumber) -> bool {
        joined(name, user) && !banned(name, user)
    }

    #[cfg(test)]
    #[test]
    fn similar_names_do_not_collapse_discovery_onto_one_page() {
        use chat::tables::{name_slot, resolved_slot};
        let plain =
            |name: &str| resolved_slot(name.parse().unwrap(), |_| panic!("reversible name"));
        assert_eq!(
            psio::hex::to_hex_lower(&plain("alice")),
            "2bd806c97f0e00af1a1fc3328fa763a9269723c8"
        );
        assert_eq!(plain("alice+1"), name_slot("alice+1"));
        let long = "abcdefghijklmnopqrstuvwx+255";
        let account = AccountNumber::from_exact(long).unwrap();
        assert!(account.is_hashed());
        assert_eq!(resolved_slot(account, |_| long.to_owned()), name_slot(long));
        let mut slots: Vec<_> = (0..100_000)
            .map(|n| {
                let key = name_slot(&format!("p{n}"));
                u64::from_be_bytes(key[..8].try_into().unwrap())
            })
            .collect();
        slots.sort_unstable();
        // No seek target receives even 0.1% of the cursor space on this roster.
        let bound = u64::MAX / 1000;
        assert!(slots[0].wrapping_sub(*slots.last().unwrap()) < bound);
        for pair in slots.windows(2) {
            assert!(pair[0] < pair[1] && pair[1] - pair[0] < bound);
        }
    }

    #[cfg(test)]
    #[test]
    fn room_pql_is_prepared_from_this_schema() {
        use psio::graphql::{codegen, schema_of, Variables};
        let schema = schema_of::<Query>().unwrap();
        let fields="room { name title description picture accent creator admins created members bans } joined banned images slow workTarget workSince workRevision";
        let mut output=String::from("// Prepared from r-chat. Regenerate with its room_pql_is_prepared_from_this_schema test.\n");
        for (name,query) in [
            ("browse",format!("query($prefix:String!,$mine:Boolean!,$first:Int!,$after:String!){{roomBrowse(prefix:$prefix,mine:$mine,first:$first,after:$after){{edges{{cursor node{{{fields}}}}} pageInfo{{hasNextPage hasPreviousPage startCursor endCursor}}}}}}")),
            ("detail",format!("query($name:String!){{roomCard(name:$name){{{fields}}}}}")),
            ("access","query($name:String!,$accounts:[String!]!){roomAccess(name:$name,accounts:$accounts){eligible version signing created images slow workTarget workSince workRevision}}".to_string()),
            ("work","query($name:String!,$revision:Int!,$account:String!,$window:Int!){roomWork(name:$name,revision:$revision,account:$account,window:$window){target effort revision since start end now owner chain window difficulty seed program native}}".to_string()),
            ("peers","query($name:String!,$start:UInt64!,$limit:Int!){roomPeers(name:$name,start:$start,limit:$limit)}".to_string()),
        ] {
            let options=codegen::Options{name,visibility:"pub",scalars:&[("AccountNumber","::psibase::AccountNumber"),("Account","::psibase::AccountNumber")],psio:"::psio"};
            output.push_str(&codegen::rust_module(&schema,&query,None,&Variables::new(),&options).unwrap());
        }
        let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .join(
                if std::path::Path::new(env!("CARGO_MANIFEST_DIR")).ends_with("query-service") {
                    "client-plugin/src/room_pql.rs"
                } else {
                    "chat-client-plugin/src/room_pql.rs"
                },
            );
        let query = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("query.graphql");
        let sdl = psio::graphql::to_sdl(&schema);
        if std::env::var_os("PSIO_WRITE_FIXTURES").is_some() {
            std::fs::write(&file, &output).unwrap();
            std::fs::write(&query, &sdl).unwrap();
        }
        assert_eq!(std::fs::read_to_string(file).unwrap(), output);
        assert_eq!(std::fs::read_to_string(query).unwrap(), sdl);
    }

    #[cfg(test)]
    #[test]
    fn direct_pql_is_prepared_from_this_schema() {
        use psio::graphql::{codegen, schema_of, Variables};
        let schema = schema_of::<Query>().unwrap();
        let mut output = String::from("// Prepared from r-chat. Regenerate with direct_pql_is_prepared_from_this_schema.\n");
        for (name, query) in [
            ("keys", "query($accounts:[AccountNumber!]!){keysOf(accounts:$accounts){account version encKey signKey}}"),
            ("accounts", "query($accounts:[AccountNumber!]!){accountsOf(accounts:$accounts){account exists keys{account version encKey signKey}}}"),
            ("inbox", "query($user:AccountNumber!,$after:String){inbox(user:$user,first:50,after:$after){edges{node{id from sent expires size body}} pageInfo{hasNextPage endCursor}}}"),
            ("heads", "query($user:AccountNumber!,$after:String){inbox(user:$user,first:50,after:$after){edges{node{id from sent expires size}} pageInfo{hasNextPage endCursor}}}"),
            ("mail", "query($user:AccountNumber!,$id:UInt64!){mail(user:$user,id:$id){id from sent expires size body}}"),
            ("pulse", "query{headBlock}"),
        ] {
            let options = codegen::Options {
                name,
                visibility: "pub",
                scalars: &[("AccountNumber", "::psibase::AccountNumber")],
                psio: "::psio",
            };
            output.push_str(&codegen::rust_module(&schema, query, None, &Variables::new(), &options).unwrap());
        }
        let base = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let path = if base.ends_with("query-service") {
            "client-plugin/src/direct_pql.rs"
        } else {
            "chat-client-plugin/src/direct_pql.rs"
        };
        let file = base.parent().unwrap().join(path);
        if std::env::var_os("PSIO_WRITE_FIXTURES").is_some() {
            std::fs::write(&file, &output).unwrap();
        }
        assert_eq!(std::fs::read_to_string(file).unwrap(), output);
    }

    /// The room of this name; text that can be no room's name is no room's.
    fn room(name: &String) -> Option<Room> {
        if !a_room_name(name) {
            return None;
        }
        RoomTable::with_service(CHAT)
            .get_index_pk()
            .get(name)
            .map(room_of)
    }

    /// The rows of one page: `first`, held to the most a page has.
    fn page_size(first: Option<i32>) -> usize {
        first.map_or(DEFAULT_ROWS, |first| (first.max(0) as usize).min(MAX_ROWS))
    }

    /// One page of a list whose rows are all returned: up to `limit` of
    /// `rows` (which begin after the cursor), each with its cursor.
    fn page<T>(
        limit: usize,
        after: bool,
        mut rows: impl Iterator<Item = (String, T)>,
    ) -> Connection<T> {
        let mut edges: Vec<Edge<T>> = Vec::new();
        let mut more = false;
        while let Some((cursor, node)) = rows.next() {
            if edges.len() == limit {
                more = true;
                break;
            }
            edges.push(Edge { cursor, node });
        }
        let page_info = PageInfo {
            has_previous_page: after,
            has_next_page: more,
            start_cursor: edges.first().map(|edge| edge.cursor.clone()),
            end_cursor: edges.last().map(|edge| edge.cursor.clone()),
        };
        Connection { edges, page_info }
    }

    /// Whether `text` can begin a room's name: at most 32 of the bytes a
    /// name is written with.
    fn name_text(text: &str) -> bool {
        text.len() <= ROOM_NAME_MAX && text.bytes().all(name_byte)
    }

    /// A cursor that is a room's name, or a place between names: text a
    /// name can begin with, not empty.
    fn name_cursor(after: &Option<String>) -> Answer<()> {
        if after
            .as_deref()
            .is_some_and(|cursor| cursor.is_empty() || !name_text(cursor))
        {
            return Err(NOT_A_CURSOR.to_string());
        }
        Ok(())
    }

    /// One page of the rooms whose names begin with `prefix`, in the order
    /// of their names: one range of the rooms' own key. A cursor is a
    /// room's name.
    fn rooms_from(
        prefix: &str,
        first: Option<i32>,
        after: Option<String>,
    ) -> Answer<Connection<Room>> {
        name_cursor(&after)?;
        // A cursor before the prefix's range begins nothing sooner than the range.
        let start = match &after {
            Some(cursor) if cursor.as_str() >= prefix => Bound::Excluded(cursor.clone()),
            _ => Bound::Included(prefix.to_string()),
        };
        let rooms = RoomTable::with_service(CHAT);
        let index = rooms.get_index_pk();
        let rows = index
            .range((start, Bound::Unbounded))
            .take_while(|row| row.name.starts_with(prefix))
            .map(|row| (row.name.clone(), room_of(row)));
        Ok(page(page_size(first), after.is_some(), rows))
    }

    /// A cursor of a list of accounts: the account's number, as 16 hex digits.
    fn account_cursor(account: AccountNumber) -> String {
        cursor(account.value)
    }

    /// Where a list of accounts continues after `after`: none if nothing
    /// can follow it.
    fn accounts_after(after: &Option<String>) -> Answer<Option<AccountNumber>> {
        Ok(match after {
            None => Some(AccountNumber::MIN),
            Some(cursor) => id_of(cursor)
                .ok_or(NOT_A_CURSOR)?
                .checked_add(1)
                .map(AccountNumber::new),
        })
    }

    /// A cursor of the featured order: a room's key in it, as 16 hex
    /// digits (what is left of the most members, then of the latest time)
    /// and then the room's name.
    fn featured_cursor(key: &chat::tables::Featured) -> String {
        let mut bytes = [0u8; 8];
        bytes[..4].copy_from_slice(&key.fewer.to_be_bytes());
        bytes[4..].copy_from_slice(&key.older.to_be_bytes());
        let mut cursor = psio::hex::to_hex_lower(&bytes);
        cursor.push_str(&key.name);
        cursor
    }

    fn featured_of(cursor: &str) -> Option<(u32, u32, String)> {
        let (place, name) = (cursor.get(..16)?, cursor.get(16..)?);
        if name.is_empty() || !name_text(name) {
            return None;
        }
        let bytes = psio::hex::from_hex(place).ok()?;
        let fewer = u32::from_be_bytes(bytes.get(..4)?.try_into().ok()?);
        let older = u32::from_be_bytes(bytes.get(4..8)?.try_into().ok()?);
        Some((fewer, older, name.to_string()))
    }

    /// A cursor of an inbox: a mail's id, as 16 hex digits.
    fn cursor(id: u64) -> String {
        psio::hex::to_hex_lower(&id.to_be_bytes())
    }

    fn id_of(cursor: &str) -> Option<u64> {
        if cursor.len() != 16 {
            return None;
        }
        Some(u64::from_be_bytes(
            psio::hex::from_hex(cursor).ok()?.try_into().ok()?,
        ))
    }

    fn status() -> Option<StatusRow> {
        let native = KvHandle::new(DbId::Native, &[], KvMode::Read);
        kv_get::<StatusRow, _>(&native, &status_key())
            .ok()
            .flatten()
    }

    struct Query {
        user: Option<AccountNumber>,
        /// The time of the block this request is answered at, in seconds:
        /// what an action run in the same state would be given as the time.
        now: u32,
        head_block: u32,
        chain: [u8; 32],
    }

    impl Query {
        fn check_user(&self, user: AccountNumber) -> Answer<()> {
            if self.user != Some(user) {
                return Err(format!(
                    "permission denied: this is answered to '{user}' only, signed in to chat"
                ));
            }
            Ok(())
        }

        fn keys_of(&self, table: &KeysTable, account: AccountNumber) -> Option<Keys> {
            table.get_index_pk().get(&account).map(|row| Keys {
                account: row.account,
                version: row.version,
                enc_key: row.enc_key,
                sign_key: row.sign_key,
                set_at: row.set_at,
            })
        }

        fn account_of(&self, table: &KeysTable, account: AccountNumber) -> Account {
            let keys = self.keys_of(table, account);
            // (A key row is set by a transaction the account signed: it exists.)
            let exists =
                keys.is_some() || (account.value != 0 && accounts::Wrapper::call().exists(account));
            Account {
                account,
                exists,
                keys,
            }
        }

        /// The mail of a head, if its time has not run out.
        fn mail_of(&self, head: MailHead) -> Option<Mail> {
            if chat::expired(head.expires, self.now) {
                return None;
            }
            let body = BodyTable::with_service(CHAT).get_index_pk().get(&head.id)?;
            Some(Mail {
                id: head.id,
                from: head.from,
                sent: head.sent,
                expires: head.expires,
                size: head.size,
                body: body.body,
            })
        }
    }

    // The query root, on psio's engine alone: each method is a field, its
    // parameters the field's arguments, an `Err` the field's error.
    #[psio::graphql_object]
    impl Query {
        /// The head block's number, as of this request (as `tokens` gives
        /// it): a page applies the events of later blocks only.
        fn headBlock(&self) -> u32 {
            self.head_block
        }

        /// The block time this request was answered at, in seconds. A mail
        /// with `expires` at or before it is not returned by any field.
        fn time(&self) -> u32 {
            self.now
        }

        /// An account's public chat keys; none if it has set none.
        fn keys(&self, account: AccountNumber) -> Option<Keys> {
            self.keys_of(&KeysTable::with_service(CHAT), account)
        }

        /// The keys of up to 32 accounts, in the order asked; none for an
        /// account that has set none.
        fn keysOf(&self, accounts: Vec<AccountNumber>) -> Answer<Vec<Option<Keys>>> {
            if accounts.len() > MAX_RECIPIENTS {
                return Err("at most 32 accounts".to_string());
            }
            let table = KeysTable::with_service(CHAT);
            Ok(accounts
                .iter()
                .map(|account| self.keys_of(&table, *account))
                .collect())
        }

        /// Whether the network has an account of this name, and its chat
        /// keys. Public, as the key directory and the accounts are.
        fn account(&self, name: AccountNumber) -> Account {
            self.account_of(&KeysTable::with_service(CHAT), name)
        }

        /// The same of up to 32 names, in the order asked.
        fn accountsOf(&self, accounts: Vec<AccountNumber>) -> Answer<Vec<Account>> {
            if accounts.len() > MAX_RECIPIENTS {
                return Err("at most 32 accounts".to_string());
            }
            let table = KeysTable::with_service(CHAT);
            Ok(accounts
                .iter()
                .map(|account| self.account_of(&table, *account))
                .collect())
        }

        /// `user`'s mail that it has not acknowledged and whose time has
        /// not run out, oldest first (by id).
        /// The user only.
        // (When a mail's time runs out: see the top of this file.)
        ///
        /// A page has at most `first` mails (50 at most, 25 if not given)
        /// and at most 256 KiB of bodies. `pageInfo.endCursor` is where the
        /// next page continues (`after`): the last inbox row this page
        /// looked at, which may be an expired row that was left out, so a
        /// page can be short or even empty and still have a next page.
        /// Follow `hasNextPage`, not the number of rows.
        fn inbox(
            &self,
            user: AccountNumber,
            first: Option<i32>,
            after: Option<String>,
        ) -> Answer<Connection<Mail>> {
            self.check_user(user)?;
            let limit = first.map_or(DEFAULT_ROWS, |first| (first.max(0) as usize).min(MAX_ROWS));
            let start = match &after {
                None => Some(0),
                Some(cursor) => id_of(cursor).ok_or(NOT_A_CURSOR)?.checked_add(1),
            };
            let mut edges: Vec<Edge<Mail>> = Vec::new();
            let mut more = false;
            let mut last_seen = None;
            if let Some(start) = start {
                let mails = MailTable::with_service(CHAT);
                let inboxes = InboxTable::with_service(CHAT);
                let index = inboxes.get_index_pk();
                let mut bytes = 0;
                for (scanned, row) in index.range((user, start)..=(user, u64::MAX)).enumerate() {
                    if edges.len() == limit || scanned == MAX_SCAN {
                        more = true;
                        break;
                    }
                    if let Some(head) = mails.get_index_pk().get(&row.id) {
                        let size = head.size as usize;
                        if !chat::expired(head.expires, self.now)
                            && !edges.is_empty()
                            && bytes + size > MAX_PAGE_BYTES
                        {
                            more = true;
                            break;
                        }
                        if let Some(mail) = self.mail_of(head) {
                            bytes += size;
                            edges.push(Edge {
                                cursor: cursor(row.id),
                                node: mail,
                            });
                        }
                    }
                    last_seen = Some(row.id);
                }
            }
            let page_info = PageInfo {
                has_previous_page: after.is_some(),
                has_next_page: more,
                start_cursor: edges.first().map(|edge| edge.cursor.clone()),
                end_cursor: last_seen.map(cursor),
            };
            Ok(Connection { edges, page_info })
        }

        /// One mail of `user`'s inbox; none if there is none with this id
        /// addressed to it, if the user acknowledged it, or if its time has
        /// run out. The user only.
        fn mail(&self, user: AccountNumber, id: u64) -> Answer<Option<Mail>> {
            self.check_user(user)?;
            if InboxTable::with_service(CHAT)
                .get_index_pk()
                .get(&(user, id))
                .is_none()
            {
                return Ok(None);
            }
            Ok(MailTable::with_service(CHAT)
                .get_index_pk()
                .get(&id)
                .and_then(|head| self.mail_of(head)))
        }

        /// A page of the registry, including my membership and ban for each room.
        fn roomBrowse(
            &self,
            prefix: String,
            mine: bool,
            first: i32,
            after: String,
        ) -> Answer<Connection<RoomCard>> {
            let user = self.user.ok_or("Sign in to Chat")?;
            if !name_text(&prefix) {
                return Err("Invalid room prefix".into());
            }
            let after = (!after.is_empty()).then_some(after);
            let page = if mine {
                self.rooms_of(user, Some(first), after)?
            } else {
                rooms_from(&prefix, Some(first), after)?
            };
            let edges = page
                .edges
                .into_iter()
                .filter(|e| !mine || e.node.name.starts_with(&prefix))
                .map(|e| Edge {
                    cursor: e.cursor,
                    node: card(e.node, user),
                })
                .collect();
            Ok(Connection {
                edges,
                page_info: page.page_info,
            })
        }

        /// One room, including the signed-in account's membership and ban.
        fn roomCard(&self, name: String) -> Option<RoomCard> {
            let user = self.user?;
            Some(card(room(&name)?, user))
        }

        /// A member's reservation terms. Revision and window zero request
        /// the current values. Window bit 31 replays a local-only receipt
        /// even if the network opened that window after the receipt was made.
        fn roomWork(
            &self,
            name: String,
            revision: u32,
            account: String,
            window: u32,
        ) -> Answer<RoomWork> {
            let user = self.user.ok_or("Sign in to Chat")?;
            room(&name).ok_or("Room not found")?;
            let who = AccountNumber::from_exact(&account).map_err(|_| "Invalid room account")?;
            if !eligible(&name, user) || !eligible(&name, who) {
                return Err("Room work is for current members".into());
            }
            let row = WorkTable::with_service(CHAT)
                .get_index_pk()
                .get(&name)
                .filter(|r| r.target != 0)
                .ok_or("Room work is disabled")?;
            let (revision, start, end, effort) = if revision == 0 || revision == row.revision {
                (row.revision, row.start, 0, row.effort)
            } else {
                let quote = WorkQuoteTable::with_service(CHAT)
                    .get_index_pk()
                    .get(&(name, revision % WorkQuote::SLOTS))
                    .filter(|q| q.revision == revision && q.since == row.since)
                    .ok_or("Unknown or expired work revision")?;
                (revision, quote.start, quote.end, quote.effort)
            };
            const LOCAL: u32 = 1 << 31;
            // A native window accepts proofs for this and the next 420s
            // interval. A new reservation must have all 600s to spend.
            // Explicit window lookups replay terms, even late in the round.
            const WINDOW: u32 = 420;
            const LIFETIME: u32 = 600;
            let local =
                window & LOCAL != 0 || (window == 0 && self.now % WINDOW > 2 * WINDOW - LIFETIME);
            let current = self.now / WINDOW;
            let window = match window & !LOCAL {
                0 => current,
                w if w <= current => w,
                _ => return Err("Future work window".into()),
            };
            let round = if local { None } else { native_round(window)? };
            let native = round.is_some();
            let (difficulty, seed, program) = if let Some((_, seed, bits, program, _)) = round {
                (u32::from(bits), seed, program.to_vec())
            } else {
                let mut source = b"chat/local-work/v1".to_vec();
                source.extend_from_slice(&self.chain);
                source.extend_from_slice(&window.to_le_bytes());
                (18, sha256(&source), Vec::new())
            };
            Ok(RoomWork {
                target: row.target,
                revision,
                since: row.since,
                start,
                end,
                effort,
                now: self.now,
                owner: who.value,
                chain: self.chain.to_vec(),
                window,
                difficulty,
                seed: seed.to_vec(),
                program,
                native,
            })
        }

        /// A single snapshot of membership, bans and public signing keys.
        /// The reader must also be a current member. Retains input order.
        fn roomAccess(&self, name: String, accounts: Vec<String>) -> Answer<Vec<RoomAccess>> {
            if accounts.len() > 32 {
                return Err("At most 32 room accounts".into());
            }
            let user = self.user.ok_or("Sign in to Chat")?;
            let room = room(&name).ok_or("Room not found")?;
            if !eligible(&name, user) {
                return Err("Join this room first".into());
            }
            let keys = KeysTable::with_service(CHAT);
            let (images, slow) = policy(&name);
            let (work_target, work_since, work_revision) = work_policy(&name);
            accounts
                .into_iter()
                .map(|text| {
                    let who =
                        AccountNumber::from_exact(&text).map_err(|_| "Invalid room account")?;
                    let key = keys
                        .get_index_pk()
                        .get(&who)
                        .filter(|_| eligible(&name, who));
                    Ok(RoomAccess {
                        work_target,
                        work_since,
                        work_revision,
                        images,
                        slow,
                        eligible: key.is_some(),
                        version: key.as_ref().map_or(0, |row| row.version),
                        signing: key.map_or_else(Vec::new, |row| row.sign_key),
                        created: room.created,
                    })
                })
                .collect()
        }

        /// Sample explicitly joined peers from a random point in this room's
        /// membership index. Only current members may request a sample.
        fn roomPeers(&self, name: String, start: u64, limit: i32) -> Answer<Vec<String>> {
            let user = self.user.ok_or("Sign in to Chat")?;
            room(&name).ok_or("Room not found")?;
            if !eligible(&name, user) {
                return Err("Join this room first".into());
            }
            let limit = page_size(Some(limit));
            let keys = KeysTable::with_service(CHAT);
            let mut result = Vec::new();
            let mut accept = |who: AccountNumber| {
                if result.len() >= limit {
                    return true;
                }
                if who != user
                    && !result.contains(&who)
                    && eligible(&name, who)
                    && keys.get_index_pk().get(&who).is_some()
                {
                    result.push(who);
                }
                result.len() >= limit
            };
            // A compact random seek supplies the high 64 bits of a 160-bit slot.
            let mut slot = [0u8; 20];
            slot[..8].copy_from_slice(&start.to_be_bytes());
            let members = MemberTable::with_service(CHAT);
            let index = members.get_index_by_sample();
            let begin = (name.clone(), slot, AccountNumber::new(0));
            let rows = index
                .range(begin.clone()..=(name.clone(), [u8::MAX; 20], AccountNumber::MAX))
                .chain(index.range((name.clone(), [0; 20], AccountNumber::new(0))..begin))
                .take(MAX_SCAN);
            rows.map(|row| row.account).any(&mut accept);
            Ok(result.into_iter().map(|who| who.to_string()).collect())
        }

        /// The room of this name; none if there is none.
        fn room(&self, name: String) -> Option<Room> {
            room(&name)
        }

        /// The rooms, the network's own among them, in the order of their
        /// names (of the names' bytes: a name comes before every name it
        /// begins). A page has at most `first` rooms (50 at most, 25 if
        /// not given); a cursor is a room's name.
        fn rooms(&self, first: Option<i32>, after: Option<String>) -> Answer<Connection<Room>> {
            rooms_from("", first, after)
        }

        /// The rooms in the featured order, without the network's own
        /// (which a client shows first by itself): the room with the most
        /// members first; of rooms with as many, the newest (`created`)
        /// first; of those made at the same time, the one whose name comes
        /// first. Paged as `rooms`; a cursor is a place in the order (16
        /// hex digits, then a name), not a room, and a room whose count
        /// changes between two pages can be met twice or missed.
        fn featuredRooms(
            &self,
            first: Option<i32>,
            after: Option<String>,
        ) -> Answer<Connection<Room>> {
            self.featured(first, after)
        }

        /// The rooms whose NAME begins with `prefix` (at most 32 of `a` to
        /// `z`, the digits and `-`; empty: every room), in the order of
        /// their names. Titles and descriptions are not searched.
        /// Paged as `rooms`.
        fn searchRooms(
            &self,
            prefix: String,
            first: Option<i32>,
            after: Option<String>,
        ) -> Answer<Connection<Room>> {
            if !name_text(&prefix) {
                return Err("a prefix is at most 32 characters of a room name".to_string());
            }
            rooms_from(&prefix, first, after)
        }

        /// The accounts that joined the room, in the order of their
        /// numbers; empty for a room that does not exist. Paged as
        /// `rooms`; a cursor is an account's number as 16 hex digits.
        /// Includes explicit members of the reserved network room.
        fn roomMembers(
            &self,
            name: String,
            first: Option<i32>,
            after: Option<String>,
        ) -> Answer<Connection<RoomAccount>> {
            self.room_accounts(name, first, after, false)
        }

        /// The accounts banned from the room: as `roomMembers`.
        fn roomBans(
            &self,
            name: String,
            first: Option<i32>,
            after: Option<String>,
        ) -> Answer<Connection<RoomAccount>> {
            self.room_accounts(name, first, after, true)
        }

        /// Whether `account` is banned from the room; false for a room
        /// that does not exist.
        fn isBanned(&self, name: String, account: AccountNumber) -> bool {
            room_exists(&name)
                && BanTable::with_service(CHAT)
                    .get_index_pk()
                    .get(&(name, account))
                    .is_some()
        }

        /// The rooms `user` joined, including those it made and the network
        /// room if joined, in the order of their names. The user only.
        ///
        /// Paged as `inbox`: `pageInfo.endCursor` is the last membership
        /// this page looked at (a room's name), which may be of a room
        /// that was closed and is left out, so a page can be short and
        /// still have a next page. Follow `hasNextPage`.
        fn myRooms(
            &self,
            user: AccountNumber,
            first: Option<i32>,
            after: Option<String>,
        ) -> Answer<Connection<Room>> {
            self.rooms_of(user, first, after)
        }
    }

    // The registry of rooms. Separate from the fields above only in the
    // source: psio takes one `graphql_object` block, so these are methods
    // the block's fields call.
    impl Query {
        fn room_accounts(
            &self,
            name: String,
            first: Option<i32>,
            after: Option<String>,
            banned: bool,
        ) -> Answer<Connection<RoomAccount>> {
            let start = accounts_after(&after)?;
            let limit = page_size(first);
            let (Some(start), true) = (start, room_exists(&name)) else {
                return Ok(page(limit, after.is_some(), std::iter::empty()));
            };
            let range = (name.clone(), start)..=(name.clone(), AccountNumber::MAX);
            let node = |account: AccountNumber| {
                (
                    account_cursor(account),
                    RoomAccount {
                        room: name.clone(),
                        account,
                    },
                )
            };
            Ok(if banned {
                let bans = BanTable::with_service(CHAT);
                let index = bans.get_index_pk();
                page(
                    limit,
                    after.is_some(),
                    index.range(range).map(|row| node(row.account)),
                )
            } else {
                let members = MemberTable::with_service(CHAT);
                let index = members.get_index_pk();
                page(
                    limit,
                    after.is_some(),
                    index.range(range).map(|row| node(row.account)),
                )
            })
        }

        fn rooms_of(
            &self,
            user: AccountNumber,
            first: Option<i32>,
            after: Option<String>,
        ) -> Answer<Connection<Room>> {
            self.check_user(user)?;
            name_cursor(&after)?;
            let limit = page_size(first);
            let start = match &after {
                Some(cursor) => Bound::Excluded((user, cursor.clone())),
                None => Bound::Included((user, String::new())),
            };
            let mut edges: Vec<Edge<Room>> = Vec::new();
            let mut more = false;
            let mut last_seen = None;
            let members = MemberTable::with_service(CHAT);
            let index = members.get_index::<(AccountNumber, String)>(1);
            for (scanned, row) in index
                .range((start, Bound::Unbounded))
                .take_while(|row| row.account == user)
                .enumerate()
            {
                if edges.len() == limit || scanned == MAX_SCAN {
                    more = true;
                    break;
                }
                if let Some(node) = room(&row.room) {
                    edges.push(Edge {
                        cursor: row.room.clone(),
                        node,
                    });
                }
                last_seen = Some(row.room);
            }
            let page_info = PageInfo {
                has_previous_page: after.is_some(),
                has_next_page: more,
                start_cursor: edges.first().map(|edge| edge.cursor.clone()),
                end_cursor: last_seen,
            };
            Ok(Connection { edges, page_info })
        }

        fn featured(&self, first: Option<i32>, after: Option<String>) -> Answer<Connection<Room>> {
            let start = match &after {
                None => Bound::Unbounded,
                Some(cursor) => Bound::Excluded(featured_of(cursor).ok_or(NOT_A_CURSOR)?),
            };
            let order = FeaturedTable::with_service(CHAT);
            let rooms = RoomTable::with_service(CHAT);
            let index = order.get_index_pk();
            let rows = index.range((start, Bound::Unbounded)).filter_map(|row| {
                Some((
                    featured_cursor(&row),
                    room_of(rooms.get_index_pk().get(&row.name)?),
                ))
            });
            Ok(page(page_size(first), after.is_some(), rows))
        }
    }

    fn room_exists(name: &String) -> bool {
        a_room_name(name)
            && RoomTable::with_service(CHAT)
                .get_index_pk()
                .get(name)
                .is_some()
    }

    #[action]
    #[allow(unused_variables)]
    fn serveSys(
        request: HttpRequest,
        socket: Option<i32>,
        user: Option<AccountNumber>,
    ) -> Option<HttpReply> {
        assert_eq!(
            get_sender(),
            http_server::SERVICE,
            "permission denied: only 'http-server' may call serveSys"
        );

        // A session of another host, or a request another app's page made
        // through the node, is told what anybody is told.
        let root = http_server::Wrapper::call().rootHost(request.host.clone());
        let root = root.to_string_lossy();
        let via_another_app = request
            .headers
            .iter()
            .any(|header| header.matches("X-Psibase-Via"));
        let user = (!via_another_app && request.host.eq_ignore_ascii_case(&format!("chat.{root}")))
            .then_some(user)
            .flatten();

        // Who is asking and at which block are decided once, above.
        // `POST /pql` and `GET /pql-schema` are the queries; anything else
        // is a file of the site, which is kept in Files (the folder `site`).
        let status = status();
        let now = status
            .as_ref()
            .map_or(0, |status| status.current.time.ticks());
        let chain = status.as_ref().map_or([0; 32], |s| s.chainId);
        let head_block = status
            .and_then(|status| status.head)
            .map_or(0, |head| head.header.blockNum);
        let root = Query {
            user,
            now,
            head_block,
            chain,
        };
        serve_pql(&request, &root).or_else(|| psibase::serve_site(&request, "site"))
    }
}

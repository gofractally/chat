//! Chat on chain.
//!
//! Private messages are sealed by the sender's client. The chain sees only
//! ciphertext for this mail. Public app rooms have separate plaintext rows.
//!
//! - THE KEY DIRECTORY: each account's public chat keys (one to seal to, one
//!   to check signatures with). The transaction that sets them is signed by
//!   the account, and that is the chain's word that the keys are its own.
//!   Public.
//! - MAIL: a sealed, opaque body for recipients who may be away, kept until
//!   every recipient has acknowledged it or its time has run out, whichever
//!   is first. Only a recipient can acknowledge; nobody can read another's.
//! - nothing of a SIGNAL: it is emitted as a live event to its readers and
//!   stored nowhere.
//!
//! STORAGE. A mail is a small head (who, when, the recipients who have not
//! acknowledged yet), its body in a row of its own (so that an
//! acknowledgement rewrites the head only), one inbox row for each
//! recipient who has not acknowledged, and its place in the order of
//! expiry (the head's second key). Whoever removes rows is credited the
//! storage they free: a recipient who acknowledges the last copy, a sender
//! whose `send` clears expired mail first, anybody who calls `sweep`.
//!
//! THE REGISTRY OF ROOMS. A room is a public row: a name (unique text of 3
//! to 32 small letters, digits and hyphens, which is the row's key, so the
//! rooms lie in the order of their names), a title, a one-line description, a picture (a content id of a file kept in Files)
//! and an accent (a hue), its creator and admins, and counts of its
//! members and bans. Who joined and who is banned are rows of their own,
//! keyed by room and account, so that neither list rewrites the room. The
//! registry says who a room's people are; a room's messages are not here.
//! `public` is stored true and `keeper` is stored as given: neither has
//! any behaviour yet.
//!
//! APP ROOMS. A separate, public timeline keyed by (owning service, slug).
//! Posting the first line creates the room with the service as its owner.
//! Every post is public in transaction history, even after it drops out of
//! the last 64 lines or is removed by the owner. No Chat keys or membership
//! are required, and no read of these rooms exposes private mail.
//!
//! THE NETWORK'S OWN ROOM (`wire::DEFAULT_ROOM`). One name is reserved and
//! its row is made by `init`, which the package's install runs as this
//! service's account: nobody can take the name first, and the row's creator
//! and first admin is the service's own account (`chat`). So what is done
//! to that room as its creator (its admins, and through them its bans and
//! its words) is done by whoever controls the account `chat`: the party
//! that can replace this service's code, which on a network booted from
//! the packages is the network's governance (`root` owns the accounts of
//! its services). It is the rule Branding has for the network's name and
//! logo, which only the account `branding` sets. Everybody is in that room
//! and no row says so: `joinRoom` and `leaveRoom` refuse it, its `members`
//! is 0, it has no place in the featured order and it cannot be closed. Its
//! admins need not be members (there are none); everything else is as for
//! any room.
//!
//! EXPIRY. Nothing runs by itself on a chain, so an expired mail is in the
//! tables until an action removes it. It is not readable in the meantime:
//! the queries refuse a row whose time has passed (`r-chat`).
//!
//! EVERY INPUT IS BOUNDED (`limits`), and each bound is checked before the
//! action does anything else. No action walks more rows than a stated
//! bound: `send` reads at most 33 key rows, removes at most 2 expired mails
//! (each at most 34 rows) and writes at most 35 rows; `ack` touches at most
//! 64 mails; `sweep` at most 32. A room's name is at most 32 bytes, held to
//! its form before anything is read by it. Of the room actions, `setAdmins` reads at
//! most 16 membership rows, and `closeRoom` and `sweepRoom` remove at most
//! 64 rows of a room; every other one touches a fixed handful. A room's
//! policy row (table 13) is one row of at most 16 KiB whatever is done to
//! the room: its log of changes holds 64, each at most the 16 seats. An
//! account's key row (table 0) holds at most 8 versions of its keys, the
//! one in force and the 7 before it, however often the keys are set.

mod statement;
pub use chat_wire as wire;
pub use chat_wire::{events, limits};

/// Whether a mail that expires at `expires` is gone at `now`: to the
/// queries, and for the actions that clear.
pub fn expired(expires: u32, now: u32) -> bool {
    expires <= now
}

#[psibase::service_tables]
pub mod tables {
    use psibase::AccountNumber;

    /// An account's public chat keys: the ones in force and, in the same
    /// row, the versions before them that the chain keeps. Public.
    #[table(name = "KeysTable", index = 0)]
    #[derive(
        Debug,
        Clone,
        PartialEq,
        Eq,
        psio::PsszPack,
        psio::PsszUnpack,
        psio::PsszView,
        psio::ToPsszSchema,
        psio::JsonText,
        psio::Serde,
    )]
    pub struct Keys {
        #[primary_key]
        pub account: AccountNumber,
        /// 1 for the first keys, one more with every change.
        pub version: u32,
        /// The key others seal to: 33 bytes, a compressed P-256 point.
        pub enc_key: Vec<u8>,
        /// The key others check this account's signatures with: the same form.
        pub sign_key: Vec<u8>,
        /// The time of the block that set them, in seconds.
        pub set_at: u32,
        /// THE VERSIONS BEFORE THIS ONE THAT THE CHAIN KEEPS, the oldest
        /// first, each as the row said it (`chat_wire::keys::KeyRow`: its
        /// version, its two keys, when it was set): typed members, and no
        /// run of bytes. At most `chat_wire::keys::KEPT_VERSIONS` less
        /// one, so eight versions in all; when one more is set the oldest
        /// leaves. A line or a note of a public room names the version it
        /// was signed under, and a device that comes later checks it
        /// under that version's keys; an earlier version was replaced
        /// when the one after it was set, and signs nothing dated from
        /// then on. The rule is in `chat_wire::keys`, once: `setKeys`
        /// keeps them with it and a device reads with it.
        pub earlier: Vec<chat_wire::keys::KeyRow>,
    }

    /// The id of the last mail stored: one row.
    #[table(name = "CounterTable", index = 1)]
    #[derive(
        Debug,
        Clone,
        Default,
        PartialEq,
        Eq,
        psio::PsszPack,
        psio::PsszUnpack,
        psio::PsszView,
        psio::ToPsszSchema,
        psio::JsonText,
        psio::Serde,
    )]
    pub struct Counter {
        pub last: u64,
    }
    impl Counter {
        #[primary_key]
        fn pk(&self) {}
    }

    /// A mail, without its body. `to`: the recipients that have not
    /// acknowledged it yet, at most 32; the mail is removed with the last.
    #[table(name = "MailTable", index = 2)]
    #[derive(
        Debug,
        Clone,
        PartialEq,
        Eq,
        psio::PsszPack,
        psio::PsszUnpack,
        psio::PsszView,
        psio::ToPsszSchema,
        psio::JsonText,
        psio::Serde,
    )]
    pub struct MailHead {
        pub id: u64,
        pub from: AccountNumber,
        /// The time of the block that stored it, in seconds.
        pub sent: u32,
        /// From this time on it is gone to every query, and may be removed.
        pub expires: u32,
        /// The bytes of its body.
        pub size: u32,
        pub to: Vec<AccountNumber>,
    }
    impl MailHead {
        #[primary_key]
        fn pk(&self) -> u64 {
            self.id
        }

        /// The order mails expire in.
        #[secondary_key(1)]
        fn by_expiry(&self) -> (u32, u64) {
            (self.expires, self.id)
        }
    }

    /// A mail's sealed body: opaque to the chain.
    #[table(name = "BodyTable", index = 3)]
    #[derive(
        Debug,
        Clone,
        PartialEq,
        Eq,
        psio::PsszPack,
        psio::PsszUnpack,
        psio::PsszView,
        psio::ToPsszSchema,
        psio::JsonText,
        psio::Serde,
    )]
    pub struct MailBody {
        #[primary_key]
        pub id: u64,
        pub body: Vec<u8>,
    }

    /// An account's unacknowledged mail, by id: a fact that is its key.
    #[table(name = "InboxTable", index = 4)]
    #[derive(
        Debug,
        Clone,
        PartialEq,
        Eq,
        psio::PsszPack,
        psio::PsszUnpack,
        psio::PsszView,
        psio::ToPsszSchema,
        psio::JsonText,
        psio::Serde,
    )]
    pub struct Inbox {
        pub to: AccountNumber,
        pub id: u64,
    }
    impl Inbox {
        #[primary_key]
        fn pk(&self) -> (AccountNumber, u64) {
            (self.to, self.id)
        }
    }

    /// A room of the registry. Public.
    #[table(name = "RoomTable", index = 5)]
    #[derive(
        Debug,
        Clone,
        PartialEq,
        Eq,
        psio::PsszPack,
        psio::PsszUnpack,
        psio::PsszView,
        psio::ToPsszSchema,
        psio::JsonText,
        psio::Serde,
    )]
    pub struct Room {
        /// Unique: 3 to 32 of `a` to `z`, the digits and `-`, a letter
        /// first, no `-` last, no two together (`limits::a_room_name`).
        /// The key: the rooms lie in the order of their names' bytes, and
        /// the names that begin alike are one range.
        #[primary_key]
        pub name: String,
        /// 1 to 64 bytes, one line.
        pub title: String,
        /// At most 160 bytes, one line.
        pub description: String,
        /// The binary content id (36 bytes) of a file kept in Files; empty: none.
        pub picture: Vec<u8>,
        /// A hue, 0 to 359.
        pub accent: u16,
        pub creator: AccountNumber,
        /// 1 to 16 accounts, each a member, the creator among them. (Of
        /// the network's own room: 1 to 16 accounts, the creator among them.)
        pub admins: Vec<AccountNumber>,
        /// True. (A room that is not public is not built: nothing sets or reads this.)
        pub public: bool,
        /// The time of the block that made it, in seconds.
        pub created: u32,
        /// Who may hold the room's history. Stored; nothing reads it yet.
        pub keeper: Option<AccountNumber>,
        /// How many accounts have joined and not left: the rows of
        /// `MemberTable`. (0 for the network's own room.)
        pub members: u32,
        /// How many accounts are banned, at most 1,024: the rows of `BanTable`.
        pub bans: u32,
    }

    /// `account` joined `room`: a fact that is its key. Public.
    #[table(name = "MemberTable", index = 6)]
    #[derive(
        Debug,
        Clone,
        PartialEq,
        Eq,
        psio::PsszPack,
        psio::PsszUnpack,
        psio::PsszView,
        psio::ToPsszSchema,
        psio::JsonText,
        psio::Serde,
    )]
    pub struct Member {
        pub room: String,
        pub account: AccountNumber,
        /// The time of the block in which it joined, in seconds: a room's
        /// wait after joining is counted from it.
        pub joined: u32,
    }
    impl Member {
        #[primary_key]
        fn pk(&self) -> (String, AccountNumber) {
            (self.room.clone(), self.account)
        }

        /// The rooms an account joined, in the order of their names.
        #[secondary_key(1)]
        fn by_account(&self) -> (AccountNumber, String) {
            (self.account, self.room.clone())
        }
    }

    /// `account` is banned from `room`: a fact that is its key. Public.
    #[table(name = "BanTable", index = 7)]
    #[derive(
        Debug,
        Clone,
        PartialEq,
        Eq,
        psio::PsszPack,
        psio::PsszUnpack,
        psio::PsszView,
        psio::ToPsszSchema,
        psio::JsonText,
        psio::Serde,
    )]
    pub struct Ban {
        pub room: String,
        pub account: AccountNumber,
    }
    impl Ban {
        #[primary_key]
        fn pk(&self) -> (String, AccountNumber) {
            (self.room.clone(), self.account)
        }
    }

    /// A room's place in the featured order, which is the order of this
    /// key: most members first, then newest, then by name. One row for
    /// each room but the network's own (which is in no order: a client
    /// shows it first by itself), replaced when the room's `members` changes.
    #[table(name = "FeaturedTable", index = 8)]
    #[derive(
        Debug,
        Clone,
        PartialEq,
        Eq,
        psio::PsszPack,
        psio::PsszUnpack,
        psio::PsszView,
        psio::ToPsszSchema,
        psio::JsonText,
        psio::Serde,
    )]
    pub struct Featured {
        /// `u32::MAX` less the room's `members`.
        pub fewer: u32,
        /// `u32::MAX` less the room's `created`.
        pub older: u32,
        pub name: String,
    }
    impl Featured {
        #[primary_key]
        fn pk(&self) -> (u32, u32, String) {
            (self.fewer, self.older, self.name.clone())
        }
    }

    /// The service account is part of every key. A room cannot be transferred.
    #[table(name = "AppRoomTable", index = 9)]
    #[derive(
        Debug,
        Clone,
        PartialEq,
        Eq,
        psio::PsszPack,
        psio::PsszUnpack,
        psio::PsszView,
        psio::ToPsszSchema,
        psio::JsonText,
        psio::Serde,
    )]
    pub struct AppRoom {
        pub owner: AccountNumber,
        pub room: String,
        pub last: u64,
        pub bans: u32,
        pub closed: bool,
    }
    impl AppRoom {
        #[primary_key]
        fn pk(&self) -> (AccountNumber, String) {
            (self.owner, self.room.clone())
        }
    }

    /// A bounded timeline. The secondary index gives the last post by an
    /// author without a scan or a permanent per-user record.
    #[table(name = "AppPostTable", index = 10)]
    #[derive(
        Debug,
        Clone,
        PartialEq,
        Eq,
        psio::PsszPack,
        psio::PsszUnpack,
        psio::PsszView,
        psio::ToPsszSchema,
        psio::JsonText,
        psio::Serde,
    )]
    pub struct AppPost {
        pub owner: AccountNumber,
        pub room: String,
        pub id: u64,
        pub author: AccountNumber,
        pub via: AccountNumber,
        pub sent: u32,
        pub text: String,
        /// ID of the posting transaction. Absent on pre-upgrade rows.
        pub transaction: Option<[u8; 32]>,
        /// PSSZ (parent ID or zero, message nonce and Vault receipt). Older rows
        /// have no standalone signature. Keep this off the live feed.
        pub proof: Option<Vec<u8>>,
    }
    impl AppPost {
        #[primary_key]
        fn pk(&self) -> (AccountNumber, String, u64) {
            (self.owner, self.room.clone(), self.id)
        }

        #[secondary_key(1)]
        fn by_author(&self) -> (AccountNumber, String, AccountNumber, u64) {
            (self.owner, self.room.clone(), self.author, self.id)
        }
    }

    #[table(name = "AppBanTable", index = 11)]
    #[derive(
        Debug,
        Clone,
        PartialEq,
        Eq,
        psio::PsszPack,
        psio::PsszUnpack,
        psio::PsszView,
        psio::ToPsszSchema,
        psio::JsonText,
        psio::Serde,
    )]
    pub struct AppBan {
        pub owner: AccountNumber,
        pub room: String,
        pub account: AccountNumber,
    }
    impl AppBan {
        #[primary_key]
        fn pk(&self) -> (AccountNumber, String, AccountNumber) {
            (self.owner, self.room.clone(), self.account)
        }
    }

    #[derive(
        Debug,
        Clone,
        PartialEq,
        Eq,
        psio::PsszPack,
        psio::PsszUnpack,
        psio::PsszView,
        psio::ToPsszSchema,
        psio::JsonText,
        psio::Serde,
    )]
    pub struct AppReaction {
        pub actor: AccountNumber,
        pub emoji: u8,
    }

    /// Sparse by post. Reactions can change without rewriting the authenticated
    /// post or its author index. A reply references an ID, never copied text.
    #[table(name = "AppActivityTable", index = 12)]
    #[derive(
        Debug,
        Clone,
        PartialEq,
        Eq,
        psio::PsszPack,
        psio::PsszUnpack,
        psio::PsszView,
        psio::ToPsszSchema,
        psio::JsonText,
        psio::Serde,
    )]
    pub struct AppActivity {
        pub owner: AccountNumber,
        pub room: String,
        pub id: u64,
        pub reply_to: u64,
        pub reactions: Vec<AppReaction>,
    }
    impl AppActivity {
        #[primary_key]
        fn pk(&self) -> (AccountNumber, String, u64) {
            (self.owner, self.room.clone(), self.id)
        }
    }

    /// A public room's policy for what its members write. The lines and
    /// notes of a room are never on chain: each device judges them, and
    /// this row is what its judge is handed. `policy`: the record of
    /// `chat_wire::policy` (what is in force, and a bounded log of the
    /// changes, with the seats after each change of them, so that a line
    /// is judged by what stood at its own date), A TYPED MEMBER of the
    /// row and no run of bytes: a query of the table shows its members.
    /// The service changes it and a device reads it with that module's
    /// functions: the rule is in one place. Made with the room and
    /// removed with it. Public. At most `chat_wire::policy::MAX_POLICY`
    /// bytes packed, whatever is done to a room.
    #[table(name = "TalkPolicyTable", index = 13)]
    #[derive(
        Debug,
        Clone,
        PartialEq,
        Eq,
        psio::PsszPack,
        psio::PsszUnpack,
        psio::PsszView,
        psio::ToPsszSchema,
        psio::JsonText,
        psio::Serde,
    )]
    pub struct TalkPolicy {
        pub room: String,
        pub policy: chat_wire::policy::Policy,
    }
    impl TalkPolicy {
        #[primary_key]
        fn pk(&self) -> String {
            self.room.clone()
        }
    }
}

/// A room's place in the featured order.
pub fn featured(members: u32, created: u32, name: &str) -> tables::Featured {
    tables::Featured {
        fewer: u32::MAX - members,
        older: u32::MAX - created,
        name: name.to_string(),
    }
}

/// Whether `name` is the network's own room's (`wire::DEFAULT_ROOM`).
pub fn the_default_room(name: &str) -> bool {
    name == chat_wire::DEFAULT_ROOM
}

// The network's Claim names the verifier by its full stored code hash.
// The SDK still ships the earlier account-based Claim. Match the Transact
// contract pinned in providers/ and project only the signed actions.
mod posting {
    use psibase::{Action, Checksum256, Tapos};

    #[derive(psio::PsszPack)]
    struct Claim {
        verifier: Checksum256,
        raw_data: Vec<u8>,
    }

    #[derive(psio::PsszPack, psio::PsszView)]
    struct Transaction {
        tapos: Tapos,
        actions: Vec<Action>,
        claims: Vec<Claim>,
    }

    pub fn contains(transaction: &[u8], expected: &Action) -> bool {
        // Only Transact.getTransaction supplies this trusted byte slice.
        let tx = psio::PsszView::<Transaction>::trusted(transaction);
        let encoded = psio::to_pssz(expected);
        tx.actions().iter().any(|a| a.bytes() == encoded.as_slice())
    }
}

#[psibase::service(name = "chat", tables = "tables")]
#[allow(non_snake_case)]
pub mod service {
    use crate::tables::*;
    use chat_wire::events::{self, Event};
    use chat_wire::limits::*;
    use chat_wire::policy::{By, Policy, Seat, Settings, EVERY_RIGHT};
    use psibase::services::transact::Wrapper as Transact;
    use psibase::*;

    /// The block's time, in seconds. One field of the header, read where it lies.
    fn now() -> u32 {
        let act = Transact::pack_from(get_service()).currentBlock();
        let header = call_or_abort(act.sender, act.service, act.method, &act.rawData, 0);
        use psibase::BlockHeaderPsszAccessors;
        let time = psio::PsszView::<BlockHeader>::trusted(&header).time();
        u32::from_le_bytes(time.bytes()[..4].try_into().unwrap())
    }

    /// A live event: streamed to the pages that may read it, stored nowhere.
    fn emit(event: &Event, to: &[AccountNumber]) {
        let mut readers = [0u64; MAX_SIGNAL_READERS];
        let count = to.len().min(readers.len());
        for (reader, account) in readers.iter_mut().zip(to) {
            *reader = account.value;
        }
        if let Some(packed) = event.pack(&readers[..count]) {
            unsafe { native_raw::emitEvent(0, packed.as_ptr(), packed.len() as u32) }
        }
    }

    fn stored<E>(result: Result<(), E>) {
        if result.is_err() {
            abort_message("a row could not be stored");
        }
    }

    /// A block's time as a room's policy dates a change: milliseconds.
    fn policy_time(seconds: u32) -> u64 {
        u64::from(seconds) * 1000
    }

    /// The room's policy, as its row keeps it. EVERY ROOM HAS THE ROW FROM
    /// ITS MAKING, and it leaves with the room: where there is none the
    /// action is refused. (There is one form of a room, and no reader of
    /// an older one: a policy made up here would begin at a time of this
    /// service's choosing, and say of the room's seats what no log
    /// shows.)
    fn policy_of(table: &TalkPolicyTable, room: &Room) -> Policy {
        let Some(row) = table.get_index_pk().get(&room.name) else {
            abort_message("the room has no policy row")
        };
        row.policy
    }

    fn put_policy(table: &TalkPolicyTable, room: &str, policy: &Policy) {
        stored(table.put(&TalkPolicy {
            room: room.to_string(),
            policy: policy.clone(),
        }));
    }

    /// What a change of a policy came to: whether anything changed.
    fn changed(result: Result<bool, chat_wire::policy::Refused>) -> bool {
        match result {
            Ok(changed) => changed,
            Err(chat_wire::policy::Refused::OverBound) => {
                abort_message("a wait of at most 30 days, an effort of at most 40, an interval of at most an hour")
            }
            Err(chat_wire::policy::Refused::Full) => abort_message("a room has 1 to 16 admins"),
            Err(chat_wire::policy::Refused::TooOften) => abort_message(TOO_OFTEN),
        }
    }

    /// Why a change of a room's settings or seats is refused where the
    /// room's log has no place for it (`chat_wire::policy`).
    const TOO_OFTEN: &str =
        "this room was changed as often as it may be in 24 hours: 8 changes were made in the 24 hours before this one, or 4 where an admin that is not its creator asks, whoever made them";

    /// Who asks for a change of a room's policy: its creator, or another
    /// of its admins.
    fn asks(room: &Room) -> By {
        match get_sender() == room.creator {
            true => By::Creator,
            false => By::Admin,
        }
    }

    /// The seats of a room's policy are the room's admins' from now on:
    /// ONE CHANGE of the policy's log, however many seats it gives and
    /// takes, and none where the seats are those already. Refused where
    /// the log has no place for it; NEVER where the creator asks and the
    /// change only takes seats away
    /// (`chat_wire::policy::Policy::set_seats`).
    fn seat_admins(room: &Room) {
        let table = TalkPolicyTable::new();
        let mut policy = policy_of(&table, room);
        let seat = |admin: &AccountNumber| Seat {
            account: admin.value,
            rights: EVERY_RIGHT,
        };
        let seats: Vec<Seat> = room.admins.iter().map(seat).collect();
        if changed(policy.set_seats(policy_time(now()), &seats, asks(room))) {
            put_policy(&table, &room.name, &policy);
        }
    }

    /// AN ADMIN LEFT THE ROOM BY ITS OWN ACT: its seat in the room's
    /// policy ends now. NEVER REFUSED for what was changed in the 24
    /// hours before (`chat_wire::policy::Policy::leave`): the day's
    /// count holds nobody in a seat.
    fn seat_left(room: &Room, account: AccountNumber) {
        let table = TalkPolicyTable::new();
        let mut policy = policy_of(&table, room);
        if policy.leave(policy_time(now()), account.value) {
            put_policy(&table, &room.name, &policy);
        }
    }

    fn a_key(key: &[u8]) -> bool {
        key.len() == KEY_LEN && (key[0] == 2 || key[0] == 3)
    }

    fn distinct(accounts: &[AccountNumber]) -> bool {
        accounts
            .iter()
            .enumerate()
            .all(|(at, account)| !accounts[..at].contains(account))
    }

    fn has_keys(keys: &KeysTable, account: AccountNumber) -> bool {
        keys.get_index_pk().get(&account).is_some()
    }

    /// Removes up to `most` mails whose time has run out at `now`, the one
    /// that expired first first: head, body, and the inbox rows of the
    /// recipients who never acknowledged. How many it removed.
    fn clear_expired(now: u32, most: u32) -> u32 {
        let mails = MailTable::new();
        let bodies = BodyTable::new();
        let inboxes = InboxTable::new();
        let mut cleared = 0;
        while cleared < most {
            let first = mails
                .get_index::<(u32, u64)>(1)
                .range(..=(now, u64::MAX))
                .next();
            let Some(head) = first else { break };
            for to in &head.to {
                inboxes.erase(&(*to, head.id));
            }
            bodies.erase(&head.id);
            mails.remove(&head);
            cleared += 1;
        }
        cleared
    }

    // ------------------------------------------------------------ rooms

    const NO_ROOM: &str = "no such room";
    const EVERYONE: &str = "everyone is in this room";

    fn told_room(room: &Room) {
        let event = events::RoomChanged {
            name: room.name.clone(),
            present: true,
            title: room.title.clone(),
            description: room.description.clone(),
            picture: room.picture.clone(),
            accent: room.accent,
            creator: room.creator.value,
            admins: room.admins.iter().map(|admin| admin.value).collect(),
            public: room.public,
            created: room.created,
            keeper: room.keeper.map_or(0, |keeper| keeper.value),
            members: room.members,
            bans: room.bans,
        };
        emit(&Event::RoomChanged(event), &[]);
    }

    fn told_member(room: &Room, account: AccountNumber, joined: bool) {
        emit(
            &Event::RoomMember(events::RoomMember {
                name: room.name.clone(),
                account: account.value,
                joined,
                members: room.members,
            }),
            &[],
        );
    }

    fn told_membership(room: &str, account: AccountNumber, joined: bool) {
        emit(
            &Event::RoomMembership(events::RoomMembership {
                name: room.to_string(),
                account: account.value,
                joined,
            }),
            &[],
        );
    }

    fn told_ban(room: &Room, account: AccountNumber, banned: bool) {
        emit(
            &Event::RoomBan(events::RoomBan {
                name: room.name.clone(),
                account: account.value,
                banned,
                members: room.members,
                bans: room.bans,
            }),
            &[],
        );
    }

    /// What a room says of itself, held to its bounds: before anything is read.
    fn check_words(title: &str, description: &str, picture: &[u8], accent: u16) {
        if title.is_empty() || title.len() > MAX_TITLE || !one_line(title) {
            abort_message("a title is 1 to 64 bytes on one line");
        }
        if description.len() > MAX_DESCRIPTION || !one_line(description) {
            abort_message("a description is at most 160 bytes on one line");
        }
        if !a_picture(picture) {
            abort_message("a picture is a content id of 36 bytes, or none");
        }
        if accent >= HUES {
            abort_message("an accent is a hue, 0 to 359");
        }
    }

    fn check_keeper(keeper: Option<AccountNumber>) {
        if keeper.is_some_and(|keeper| !has_keys(&KeysTable::new(), keeper)) {
            abort_message("keeper has no chat key");
        }
    }

    /// The room of this name. (Text that can be no room's name is the name
    /// of no room: nothing is read for it.)
    fn room_of(rooms: &RoomTable, name: &String) -> Room {
        if !a_room_name(name) {
            abort_message(NO_ROOM);
        }
        let Some(room) = rooms.get_index_pk().get(name) else {
            abort_message(NO_ROOM)
        };
        room
    }

    fn admin_room(rooms: &RoomTable, name: &String) -> Room {
        let room = room_of(rooms, name);
        if !room.admins.contains(&get_sender()) {
            abort_message("admins only");
        }
        room
    }

    fn creators_room(rooms: &RoomTable, name: &String) -> Room {
        let room = room_of(rooms, name);
        if room.creator != get_sender() {
            abort_message("the creator only");
        }
        room
    }

    /// Stores a room whose `members` changed from `before`, and its new
    /// place in the featured order: one row removed and one written.
    /// (Never the network's own room: its `members` does not change.)
    fn put_counted(rooms: &RoomTable, room: &Room, before: u32) {
        let order = FeaturedTable::new();
        order.remove(&crate::featured(before, room.created, &room.name));
        stored(order.put(&crate::featured(room.members, room.created, &room.name)));
        stored(rooms.put(room));
    }

    fn member_row(members: &MemberTable, room: &str, account: AccountNumber) -> Option<Member> {
        members.get_index_pk().get(&(room.to_string(), account))
    }

    fn ban_row(bans: &BanTable, room: &str, account: AccountNumber) -> Option<Ban> {
        bans.get_index_pk().get(&(room.to_string(), account))
    }

    fn first_member(members: &MemberTable, room: &str) -> Option<Member> {
        members
            .get_index_pk()
            .range((room.to_string(), AccountNumber::MIN)..=(room.to_string(), AccountNumber::MAX))
            .next()
    }

    fn first_ban(bans: &BanTable, room: &str) -> Option<Ban> {
        bans.get_index_pk()
            .range((room.to_string(), AccountNumber::MIN)..=(room.to_string(), AccountNumber::MAX))
            .next()
    }

    /// Removes up to `most` of a room's membership rows, then ban rows.
    fn clear_room(room: &str, most: u32) {
        let members = MemberTable::new();
        let bans = BanTable::new();
        let mut cleared = 0;
        while cleared < most {
            if let Some(row) = first_member(&members, room) {
                members.remove(&row);
            } else if let Some(row) = first_ban(&bans, room) {
                bans.remove(&row);
            } else {
                break;
            }
            cleared += 1;
        }
    }

    // ------------------------------------------------------- public app rooms

    fn tell_app(owner: AccountNumber, room: String) {
        emit(
            &Event::AppRoomChanged(events::AppRoomChanged {
                owner: owner.value,
                room,
            }),
            &[],
        );
    }

    fn check_post(room: &str, author: AccountNumber, text: &str) {
        if !a_room_name(room) {
            abort_message("invalid public room name");
        }
        if author.value == 0 {
            abort_message("sign in to post");
        }
        if !app_text(text) {
            abort_message("enter one line of 1 to 240 UTF-8 bytes");
        }
    }

    /// Read exactly one authenticated public message. Other services can
    /// attach it to a report in the same transaction as this lookup.
    /// This action never consults private mail or membership.
    #[action]
    fn getAppPost(owner: AccountNumber, room: String, id: u64) -> Option<AppPost> {
        if id == 0 || !a_room_name(&room) {
            return None;
        }
        AppPostTable::new().get_index_pk().get(&(owner, room, id))
    }

    // Use the transaction bytes supplied by Transact for both authorization
    // and the receipt. Avoid a second fetch or hashing a view-supplied ID.
    fn posting_transaction(expected: &Action, missing: &str) -> Checksum256 {
        let act = Transact::pack_from(get_service()).getTransaction();
        let bytes = call_or_abort(act.sender, act.service, act.method, &act.rawData, 0);
        if !crate::posting::contains(&bytes, expected) {
            abort_message(missing);
        }
        sha256(&bytes)
    }

    fn check_participant(state: &AppRoom, author: AccountNumber) {
        if state.closed {
            abort_message("this public room is closed");
        }
        if state.bans != 0
            && AppBanTable::new()
                .get_index_pk()
                .get(&(state.owner, state.room.clone(), author))
                .is_some()
        {
            abort_message("banned from this public room");
        }
    }

    fn check_target(owner: AccountNumber, room: &str, target: u64) {
        if target == 0
            || AppPostTable::new()
                .get_index_pk()
                .get(&(owner, room.to_owned(), target))
                .is_none()
        {
            abort_message("no such post");
        }
    }

    // The original plugin signs for the author. Check its current Vault
    // key separately from the transaction that authorized this post.
    fn verify_line(
        owner: AccountNumber,
        room: &str,
        author: AccountNumber,
        via: AccountNumber,
        target: u64,
        text: &str,
        proof: &[u8],
    ) {
        if proof.len() != 84 || text != text.trim() {
            abort_message("invalid public message signature");
        }
        let nonce: [u8; 16] = proof[..16].try_into().unwrap();
        let payload = psio::to_pssz(&(owner.value, room, author.value, via.value, target, nonce, text));
        if !crate::statement::verify(author, via, b"chat.public-message.v1", &payload, &proof[16..]) {
            abort_message("invalid Vault signature for this public message");
        }
    }

    /// All posting paths share the same checks, history and rate limit.
    /// Only the verified owner path may make a missing room.
    fn store_post(
        owner: AccountNumber,
        room: String,
        author: AccountNumber,
        via: AccountNumber,
        text: String,
        transaction: Checksum256,
        reply_to: Option<u64>,
        proof: Vec<u8>,
    ) {
        let rooms = AppRoomTable::new();
        let mut state = rooms
            .get_index_pk()
            .get(&(owner, room.clone()))
            .unwrap_or_else(|| {
                if owner != via {
                    abort_message(NO_ROOM);
                }
                AppRoom {
                    owner,
                    room: room.clone(),
                    last: 0,
                    bans: 0,
                    closed: false,
                }
            });
        check_participant(&state, author);
        if let Some(target) = reply_to {
            check_target(owner, &room, target);
        }
        let posts = AppPostTable::new();
        let sent = now();
        let previous = posts
            .get_index_by_author()
            .range((owner, room.clone(), author, 0)..=(owner, room.clone(), author, u64::MAX))
            .next_back();
        if let Some(last) = previous {
            if app_wait(sent, last.sent, &last.text, &text) != 0 {
                abort_message("wait 3 seconds between posts and 30 seconds to repeat a message");
            }
        }
        let target = reply_to.unwrap_or(0);
        verify_line(owner, &room, author, via, target, &text, &proof);
        // The owner's relay checked its own policy already. A foreign app
        // needs the same review. Only an existing room can reach this hook.
        if via != owner {
            let args = psio::to_pssz(&(room.clone(), author, text.clone()));
            if let Err(reason) = native::call(
                get_service(),
                owner,
                MethodNumber::from("checkRoomPost"),
                &args,
                0,
            ) {
                abort_message_bytes(&reason);
            }
        }
        state.last = state
            .last
            .checked_add(1)
            .unwrap_or_else(|| abort_message("room is full"));
        let id = state.last;
        stored(rooms.put(&state));
        stored(posts.put(&AppPost {
            owner,
            room: room.clone(),
            id,
            author,
            via,
            sent,
            text,
            transaction: Some(transaction.0),
            proof: Some(psio::to_pssz(&(target, proof))),
        }));
        if let Some(target) = reply_to {
            stored(AppActivityTable::new().put(&AppActivity {
                owner,
                room: room.clone(),
                id,
                reply_to: target,
                reactions: Vec::new(),
            }));
        }
        if id > APP_HISTORY {
            let expired = (owner, room.clone(), id - APP_HISTORY);
            posts.erase(&expired);
            AppActivityTable::new().erase(&expired);
        }
        tell_app(owner, room);
    }

    /// Called by a service from its standard postRoom(room, text, proof) action.
    /// An exact signed action binds the user to both the namespace and the
    /// unmodified bytes. The first valid post also provisions the room.
    #[action]
    fn postAppRoom(room: String, author: AccountNumber, text: String, proof: Vec<u8>) {
        let owner = get_sender();
        check_post(&room, author, &text);
        if proof.len() != 84 {
            abort_message("invalid public message signature");
        }
        let data = psio::to_pssz(&(room.clone(), text.clone(), proof.clone()));
        let method = MethodNumber::from("postRoom");
        let transaction = posting_transaction(
            &Action { sender: author, service: owner, method, rawData: data },
            "missing the author's matching postRoom action",
        );
        store_post(owner, room, author, owner, text, transaction, None, proof);
    }

    /// After permission in Chat, the user signs a direct Chat action for a
    /// different service's existing room. The signer declares the source
    /// app. Only the owner's verified relay may use its own attribution.
    #[action]
    fn postRoomAs(owner: AccountNumber, room: String, via: AccountNumber, text: String, proof: Vec<u8>) {
        let author = get_sender();
        check_post(&room, author, &text);
        if via.value == 0 || via == owner {
            abort_message("the owning service must relay its own posts");
        }
        let action = get_current_action();
        let transaction = posting_transaction(&action, "a direct signed postRoomAs action is required");
        store_post(owner, room, author, via, text, transaction, None, proof);
    }

    /// A direct Chat reply signs the parent ID and goes through the same
    /// owner policy, timing checks and receipt path as a direct public post.
    #[action]
    fn replyRoom(owner: AccountNumber, room: String, target: u64, text: String, proof: Vec<u8>) {
        let author = get_sender();
        check_post(&room, author, &text);
        let via = get_service();
        if via == owner {
            abort_message("the owning service must relay its own posts");
        }
        let action = get_current_action();
        let transaction = posting_transaction(&action, "a direct signed replyRoom action is required");
        store_post(owner, room, author, via, text, transaction, Some(target), proof);
    }

    /// Each signer has at most one choice on an active post. Changing or
    /// withdrawing it remains possible when the post is at capacity.
    #[action]
    fn reactRoom(owner: AccountNumber, room: String, target: u64, emoji: u8) {
        const MAX_REACTORS: usize = 128;
        let actor = get_sender();
        if !a_room_name(&room) || actor.value == 0 || emoji > 6 {
            abort_message("invalid public room reaction");
        }
        let action = get_current_action();
        let _ = posting_transaction(&action, "a direct signed reactRoom action is required");
        let state = AppRoomTable::new()
            .get_index_pk()
            .get(&(owner, room.clone()))
            .unwrap_or_else(|| abort_message(NO_ROOM));
        check_participant(&state, actor);
        check_target(owner, &room, target);
        let activity = AppActivityTable::new();
        let key = (owner, room.clone(), target);
        let mut row = activity
            .get_index_pk()
            .get(&key)
            .unwrap_or_else(|| AppActivity {
                owner,
                room: room.clone(),
                id: target,
                reply_to: 0,
                reactions: Vec::new(),
            });
        match row.reactions.iter().position(|r| r.actor == actor) {
            Some(i) if emoji == 0 => {
                row.reactions.remove(i);
            }
            Some(i) if row.reactions[i].emoji == emoji => return,
            Some(i) => row.reactions[i].emoji = emoji,
            None if emoji == 0 => return,
            None => {
                if row.reactions.len() >= MAX_REACTORS {
                    abort_message("this post has reached its reaction limit");
                }
                row.reactions.push(AppReaction { actor, emoji });
            }
        }
        if row.reactions.is_empty() && row.reply_to == 0 {
            activity.erase(&key);
        } else {
            stored(activity.put(&row));
        }
        tell_app(owner, room);
    }

    /// Administrative actions never take an owner from the caller.
    fn owned_room(room: &str) -> AppRoom {
        if !a_room_name(room) {
            abort_message(NO_ROOM);
        }
        AppRoomTable::new()
            .get_index_pk()
            .get(&(get_sender(), room.to_owned()))
            .unwrap_or_else(|| abort_message(NO_ROOM))
    }

    /// Suspend posting or reopen a room without resetting its sequence or bans.
    #[action]
    fn closeAppRoom(room: String, closed: bool) {
        let mut state = owned_room(&room);
        if state.closed != closed {
            state.closed = closed;
            stored(AppRoomTable::new().put(&state));
            tell_app(state.owner, room);
        }
    }

    /// Ban or unban an account. This applies to all clients, including Chat.
    #[action]
    fn banAppRoom(room: String, account: AccountNumber, banned: bool) {
        let mut state = owned_room(&room);
        if account.value == 0 {
            abort_message("choose an account");
        }
        let owner = state.owner;
        let bans = AppBanTable::new();
        let key = (owner, room.clone(), account);
        if bans.get_index_pk().get(&key).is_some() == banned {
            return;
        }
        if banned {
            if state.bans >= MAX_BANS {
                abort_message("the room's ban list is full");
            }
            stored(bans.put(&AppBan {
                owner,
                room: room.clone(),
                account,
            }));
            state.bans += 1;
        } else {
            bans.erase(&key);
            state.bans -= 1;
        }
        stored(AppRoomTable::new().put(&state));
        tell_app(owner, room);
    }

    /// Remove one post from the active window. Transaction history is public.
    #[action]
    fn dropAppPost(room: String, id: u64) {
        let owner = owned_room(&room).owner;
        let posts = AppPostTable::new();
        let Some(post) = posts.get_index_pk().get(&(owner, room.clone(), id)) else {
            abort_message("no such post")
        };
        posts.remove(&post);
        AppActivityTable::new().erase(&(owner, room.clone(), id));
        tell_app(owner, room);
    }

    /// Makes the network's own room (`wire::DEFAULT_ROOM`) if it is not
    /// there: the one room whose name nobody can take, with this service's
    /// account as its creator and only admin, no members (everybody is in
    /// it, and no row says so) and no place in the featured order. Its
    /// title is a word that is stored and not shown: a client shows the
    /// network's own name and logo there. This service's account only; the
    /// package's install runs it (the `[[install]]` step of `app.toml`).
    /// Done once: with the room there it does nothing, whoever its creator
    /// and admins are by then.
    #[action]
    fn init() {
        if get_sender() != get_service() {
            abort_message("the chat account only");
        }
        let rooms = RoomTable::new();
        let name = chat_wire::DEFAULT_ROOM.to_string();
        if rooms.get_index_pk().get(&name).is_some() {
            return;
        }
        let creator = get_service();
        let room = Room {
            name,
            title: "Everyone".to_string(),
            description: String::new(),
            picture: Vec::new(),
            accent: 0,
            creator,
            admins: vec![creator],
            public: true,
            created: now(),
            keeper: None,
            members: 0,
            bans: 0,
        };
        stored(rooms.put(&room));
        let policy = Policy::new(policy_time(room.created), creator.value);
        put_policy(&TalkPolicyTable::new(), &room.name, &policy);
        told_room(&room);
    }

    /// Makes the room `name`: a name no room has, 3 to 32 of `a` to `z`,
    /// the digits and `-`, a letter first, no `-` last and no two together
    /// (and not the one name that is the network's own room's). The
    /// sender must have chat keys; it pays for the rows and is the room's
    /// creator, its first admin and its first member. `title`: 1 to 64
    /// bytes; `description`: at most 160; both one line. `picture`: the
    /// binary content id (36 bytes) of a file kept in Files, or empty.
    /// `accent`: a hue, 0 to 359. `keeper`: an account with chat keys, or
    /// none (stored; nothing acts on it yet). The room is public.
    ///
    /// A name whose last room was closed cannot be used again until every
    /// membership and ban row of that room has been removed (`sweepRoom`):
    /// an old ban or member never attaches to a new room.
    #[action]
    fn createRoom(
        name: String,
        title: String,
        description: String,
        picture: Vec<u8>,
        accent: u16,
        keeper: Option<AccountNumber>,
    ) {
        if !a_room_name(&name) {
            abort_message(
                "a room name is 3 to 32 of a-z, 0-9 and -, a letter first, no - last or doubled",
            );
        }
        check_words(&title, &description, &picture, accent);
        if crate::the_default_room(&name) {
            abort_message("room name is reserved");
        }
        let creator = get_sender();
        if !has_keys(&KeysTable::new(), creator) {
            abort_message("sender has no chat key");
        }
        check_keeper(keeper);
        let rooms = RoomTable::new();
        if rooms.get_index_pk().get(&name).is_some() {
            abort_message("room name is taken");
        }
        let members = MemberTable::new();
        if first_member(&members, &name).is_some() || first_ban(&BanTable::new(), &name).is_some() {
            abort_message("room name is being cleared: sweepRoom first");
        }
        let room = Room {
            name,
            title,
            description,
            picture,
            accent,
            creator,
            admins: vec![creator],
            public: true,
            created: now(),
            keeper,
            members: 1,
            bans: 0,
        };
        stored(rooms.put(&room));
        stored(FeaturedTable::new().put(&crate::featured(1, room.created, &room.name)));
        stored(members.put(&Member {
            room: room.name.clone(),
            account: creator,
            joined: room.created,
        }));
        let policy = Policy::new(policy_time(room.created), creator.value);
        put_policy(&TalkPolicyTable::new(), &room.name, &policy);
        told_room(&room);
        told_member(&room, creator, true);
        told_membership(&room.name, creator, true);
    }

    /// Changes what the room says of itself: all of it, as in `createRoom`.
    /// An admin. (Of the network's own room the title and the picture are
    /// stored like any other and shown by no client: there a client shows
    /// the network's name and logo. Its description and accent are shown.)
    #[action]
    fn editRoom(
        name: String,
        title: String,
        description: String,
        picture: Vec<u8>,
        accent: u16,
        keeper: Option<AccountNumber>,
    ) {
        check_words(&title, &description, &picture, accent);
        let rooms = RoomTable::new();
        let mut room = admin_room(&rooms, &name);
        check_keeper(keeper);
        room.title = title;
        room.description = description;
        room.picture = picture;
        room.accent = accent;
        room.keeper = keeper;
        stored(rooms.put(&room));
        told_room(&room);
    }

    /// Sets the room's admins: 1 to 16 accounts, each once, each a member
    /// of the room, the creator among them (the creator stops being an
    /// admin only by handing the room over). An admin. (The network's own
    /// room has no member rows: any account can be made an admin of it.)
    ///
    /// The seats of the room's policy are these admins' from this block's
    /// time on. ONE CALL IS ONE CHANGE of the room's log, however many
    /// seats it gives and takes; admins that are the admins already are
    /// no change. Refused where the log has no place for it (see
    /// `setTalkPolicy`). THE CREATOR'S CALL THAT ONLY TAKES ADMINS AWAY
    /// (it names no account that is not an admin already) IS NEVER
    /// REFUSED FOR THAT: the creator can always take a seat away. Its
    /// change is one of the places taken for what is asked after it.
    #[action]
    fn setAdmins(name: String, admins: Vec<AccountNumber>) {
        if admins.is_empty() || admins.len() > MAX_ADMINS {
            abort_message("a room has 1 to 16 admins");
        }
        if !distinct(&admins) {
            abort_message("an admin is named once");
        }
        let rooms = RoomTable::new();
        let mut room = admin_room(&rooms, &name);
        if !admins.contains(&room.creator) {
            abort_message("the creator is an admin");
        }
        if !crate::the_default_room(&name) {
            let members = MemberTable::new();
            for admin in &admins {
                if member_row(&members, &name, *admin).is_none() {
                    abort_message("an admin is a member of the room");
                }
            }
        }
        room.admins = admins;
        stored(rooms.put(&room));
        seat_admins(&room);
        told_room(&room);
    }

    /// Makes `to`, an admin of the room, its creator. The creator, who
    /// stays an admin.
    #[action]
    fn handOver(name: String, to: AccountNumber) {
        let rooms = RoomTable::new();
        let mut room = creators_room(&rooms, &name);
        if to == room.creator {
            abort_message("already the creator");
        }
        if !room.admins.contains(&to) {
            abort_message("the new creator must be an admin");
        }
        room.creator = to;
        stored(rooms.put(&room));
        told_room(&room);
    }

    /// Bans `account` from the room: it cannot join, and if it is a member
    /// it is one no longer. An admin (the creator is one) cannot be
    /// banned: take it from the admins first. At most 1,024 accounts are
    /// banned from a room. An admin.
    #[action]
    fn ban(name: String, account: AccountNumber) {
        let rooms = RoomTable::new();
        let mut room = admin_room(&rooms, &name);
        if room.admins.contains(&account) {
            abort_message("an admin cannot be banned");
        }
        let bans = BanTable::new();
        if ban_row(&bans, &name, account).is_some() {
            abort_message("already banned");
        }
        if room.bans >= MAX_BANS {
            abort_message("the ban list is full");
        }
        stored(bans.put(&Ban {
            room: name.clone(),
            account,
        }));
        room.bans += 1;
        let members = MemberTable::new();
        let member = member_row(&members, &name, account);
        if let Some(row) = &member {
            members.remove(row);
            room.members -= 1;
            put_counted(&rooms, &room, room.members + 1);
        } else {
            stored(rooms.put(&room));
        }
        told_ban(&room, account, true);
        if member.is_some() {
            told_membership(&name, account, false);
        }
    }

    /// Lifts the ban of `account`, which may then join again. An admin.
    #[action]
    fn unban(name: String, account: AccountNumber) {
        let rooms = RoomTable::new();
        let mut room = admin_room(&rooms, &name);
        let bans = BanTable::new();
        let Some(row) = ban_row(&bans, &name, account) else {
            abort_message("not banned")
        };
        bans.remove(&row);
        room.bans -= 1;
        stored(rooms.put(&room));
        told_ban(&room, account, false);
    }

    /// Sets the room's policy for what its members write: whether only
    /// admins write lines (`adminsOnly`), how long after joining an
    /// account writes nothing (`wait`, seconds, at most 30 days), after
    /// how long a line ends (`timer`, seconds; 0: never), the effort of
    /// the work asked of a line (`effort`; 0: none), and the interval of
    /// a writer's rate (`every`, milliseconds, at most an hour; 0: a
    /// second). An admin.
    ///
    /// A change of the first four holds from this block's time on and
    /// takes one place in the room's log of 64 changes: a line is judged
    /// by what stood at its own date, and what is dated before the log
    /// reaches can no longer be checked by a device that comes later. A
    /// change of the interval alone takes no place. What changes nothing
    /// takes none and tells nobody.
    ///
    /// A CHANGE THAT WOULD TAKE A PLACE IS REFUSED WHERE 8 PLACES WERE
    /// TAKEN IN THE 24 HOURS BEFORE IT (of the settings and of the seats
    /// together: `setAdmins`, and an admin that leaves). For an admin
    /// that is not the room's creator it is refused where 4 were taken:
    /// the other places are the creator's alone. The interval is never
    /// refused by this.
    ///
    /// TWO CHANGES ARE NEVER REFUSED BY IT, and each takes a place all
    /// the same: an admin's own leaving (`leaveRoom`), and the creator's
    /// `setAdmins` that only takes admins away. So 24 hours hold at most
    /// 23 changes (8, and one end for each of the 15 seats beside the
    /// creator's), and the log reaches back at least two days before its
    /// newest change, or to the room's making; eight days wherever no
    /// seat ends. WHAT THE CREATOR LOSES BY IT: once 8 places were taken
    /// in 24 hours, other admins' leavings among them, its changes of
    /// these settings and its seatings WAIT UNTIL FEWER THAN 8 PLACES
    /// LIE IN THE 24 HOURS BEFORE THE CALL. Taking the admins away,
    /// which it is never refused, keeps them from taking more; AND THAT
    /// TAKING IS ITSELF ONE OF THE PLACES THAT LIE THERE, so the wait
    /// is no shorter for it.
    ///
    /// WORK IS NOT SWITCHED ON: an effort other than 0 is refused until
    /// the chain gives a value that nobody knows before a window starts.
    #[action]
    fn setTalkPolicy(name: String, adminsOnly: bool, wait: u32, timer: u32, effort: u32, every: u32) {
        let rooms = RoomTable::new();
        let room = admin_room(&rooms, &name);
        if effort != 0 {
            abort_message("work is not switched on");
        }
        let table = TalkPolicyTable::new();
        let mut policy = policy_of(&table, &room);
        let settings = Settings {
            admins_only: adminsOnly,
            wait_s: wait,
            timer_s: timer,
            effort,
        };
        let set = changed(policy.set(policy_time(now()), settings, asks(&room)));
        let turned = changed(policy.set_every(every));
        if set || turned {
            put_policy(&table, &name, &policy);
            // (The room's row is as it was: the event says that the room
            // changed, and a device that holds it reads its policy again.)
            told_room(&room);
        }
    }

    /// The sender joins the room. It must have chat keys and not be banned.
    /// Nobody joins the network's own room: everybody is in it.
    #[action]
    fn joinRoom(name: String) {
        if crate::the_default_room(&name) {
            abort_message(EVERYONE);
        }
        let account = get_sender();
        if !has_keys(&KeysTable::new(), account) {
            abort_message("sender has no chat key");
        }
        let rooms = RoomTable::new();
        let mut room = room_of(&rooms, &name);
        if ban_row(&BanTable::new(), &name, account).is_some() {
            abort_message("banned");
        }
        let members = MemberTable::new();
        if member_row(&members, &name, account).is_some() {
            abort_message("already a member");
        }
        let Some(count) = room.members.checked_add(1) else {
            abort_message("the room is full")
        };
        stored(members.put(&Member {
            room: name.clone(),
            account,
            joined: now(),
        }));
        room.members = count;
        put_counted(&rooms, &room, count - 1);
        told_member(&room, account, true);
        told_membership(&name, account, true);
    }

    /// The sender leaves the room; if it was an admin it is one no longer,
    /// and its seat ends: one change of the room's log, NEVER REFUSED for
    /// what was changed in the 24 hours before, and one of the places
    /// taken for whatever is asked after it (see `setTalkPolicy`).
    /// The creator cannot leave: it hands the room over or closes it.
    /// Nobody leaves the network's own room (not showing it is a setting
    /// of the client's).
    #[action]
    fn leaveRoom(name: String) {
        if crate::the_default_room(&name) {
            abort_message(EVERYONE);
        }
        let account = get_sender();
        let rooms = RoomTable::new();
        let mut room = room_of(&rooms, &name);
        let members = MemberTable::new();
        let Some(row) = member_row(&members, &name, account) else {
            abort_message("not a member")
        };
        if room.creator == account {
            abort_message("the creator cannot leave");
        }
        members.remove(&row);
        room.members -= 1;
        let admin = room.admins.iter().position(|admin| *admin == account);
        if let Some(at) = admin {
            room.admins.remove(at);
        }
        put_counted(&rooms, &room, room.members + 1);
        told_member(&room, account, false);
        if admin.is_some() {
            seat_left(&room, account);
            told_room(&room);
        }
        told_membership(&name, account, false);
    }

    /// Closes the room: its row is removed, and with it up to 64 of its
    /// membership and ban rows (members first). The creator. The network's
    /// own room is never closed, by anybody.
    ///
    /// What is left of a larger room is removed by `sweepRoom`, 64 rows at
    /// a time, by anybody. Until the last row is gone the name cannot be
    /// used for a new room, so that no old ban or member attaches to one.
    /// To every query the room and its lists are gone at once.
    #[action]
    fn closeRoom(name: String) {
        if crate::the_default_room(&name) {
            abort_message("the network's room is not closed");
        }
        let rooms = RoomTable::new();
        let room = creators_room(&rooms, &name);
        rooms.remove(&room);
        FeaturedTable::new().remove(&crate::featured(room.members, room.created, &name));
        let policies = TalkPolicyTable::new();
        if let Some(policy) = policies.get_index_pk().get(&name) {
            policies.remove(&policy);
        }
        clear_room(&name, CLOSE_SWEEP);
        emit(
            &Event::RoomChanged(events::RoomChanged {
                name,
                ..Default::default()
            }),
            &[],
        );
    }

    /// Removes up to `n` (1 to 64) membership and ban rows left by a room
    /// that was closed. Anybody; whoever removes them is credited the
    /// storage they free. Refused while a room of this name is open; with
    /// nothing left to remove it does nothing.
    #[action]
    fn sweepRoom(name: String, n: u8) {
        if n == 0 || n > MAX_ROOM_SWEEP {
            abort_message("1 to 64 rows are swept at a time");
        }
        if !a_room_name(&name) {
            abort_message(NO_ROOM);
        }
        if RoomTable::new().get_index_pk().get(&name).is_some() {
            abort_message("the room is open");
        }
        clear_room(&name, n as u32);
    }

    // THE RECORD. Four of these changes are what somebody may look for
    // later, and so would be history events too (stored by the node, read
    // through a query): a room made, closed, handed over, and a ban set
    // or lifted. None is declared: in this tree `#[event(history)]` needs
    // the service to link async-graphql (with `gql = false` the macro's
    // output does not compile), which an action service of one page must
    // not. Until then every change is a live event only, and the present
    // state is in the tables.

    // ------------------------------------------------------------- keys

    /// Sets the sender's chat keys. `expectVersion`: the version of the
    /// keys it has now, 0 for none; the new keys have the next. Each key is
    /// 33 bytes, a compressed P-256 point (first byte 2 or 3); whether it
    /// is on the curve is for whoever uses it to check. THE KEYS THAT
    /// WERE IN FORCE ARE KEPT in the row as an earlier version, with the
    /// time they were set: the newest eight versions in all, and the
    /// oldest leaves (`Keys::earlier`).
    #[action]
    fn setKeys(expectVersion: u32, encKey: Vec<u8>, signKey: Vec<u8>) {
        if !a_key(&encKey) || !a_key(&signKey) {
            abort_message("a key is 33 bytes, the first 2 or 3");
        }
        let account = get_sender();
        let keys = KeysTable::new();
        let was = keys.get_index_pk().get(&account);
        let version = was.as_ref().map_or(0, |row| row.version);
        if version != expectVersion {
            abort_message("the keys are not at the version expected");
        }
        let Some(version) = version.checked_add(1) else {
            abort_message("no more versions")
        };
        let mut earlier = Vec::new();
        if let Some(was) = was {
            earlier = was.earlier;
            let was = chat_wire::keys::KeyRow {
                version: was.version,
                enc_key: was.enc_key,
                sign_key: was.sign_key,
                set_at: was.set_at,
            };
            chat_wire::keys::replaced(&mut earlier, was);
        }
        let row = Keys {
            account,
            version,
            enc_key: encKey,
            sign_key: signKey,
            set_at: now(),
            earlier,
        };
        stored(keys.put(&row));
        let event = events::KeysChanged {
            account: account.value,
            version,
            enc_key: row.enc_key,
            sign_key: row.sign_key,
        };
        emit(&Event::KeysChanged(event), &[]);
    }

    /// Stores a sealed mail for `to` (1 to 32 accounts, each once, each
    /// with chat keys; the sender may be one of them), to be kept for `ttl`
    /// seconds (0: 30 days; otherwise a minute to 30 days). Its id. Before
    /// it stores anything it removes up to 2 mails whose time has run out.
    #[action]
    fn send(to: Vec<AccountNumber>, ttl: u32, body: Vec<u8>) -> u64 {
        if to.is_empty() || to.len() > MAX_RECIPIENTS {
            abort_message("a mail has 1 to 32 recipients");
        }
        if body.is_empty() || body.len() > MAX_BODY {
            abort_message("a body is 1 to 16384 bytes");
        }
        let ttl = if ttl == 0 { DEFAULT_TTL } else { ttl };
        if !(MIN_TTL..=MAX_TTL).contains(&ttl) {
            abort_message("a mail is kept a minute to 30 days");
        }
        if !distinct(&to) {
            abort_message("a recipient is named once");
        }
        let from = get_sender();
        let keys = KeysTable::new();
        if !has_keys(&keys, from) {
            abort_message("sender has no chat key");
        }
        for account in &to {
            if !has_keys(&keys, *account) {
                abort_message("recipient has no chat key");
            }
        }

        let now = now();
        clear_expired(now, CLEAR_PER_SEND);

        let counter = CounterTable::new();
        let id = counter.get_index_pk().get(&()).map_or(0, |row| row.last) + 1;
        stored(counter.put(&Counter { last: id }));

        let size = body.len() as u32;
        let expires = now + ttl;
        let inboxes = InboxTable::new();
        for account in &to {
            stored(inboxes.put(&Inbox { to: *account, id }));
        }
        let head = MailHead {
            id,
            from,
            sent: now,
            expires,
            size,
            to,
        };
        stored(MailTable::new().put(&head));
        let row = MailBody { id, body };
        stored(BodyTable::new().put(&row));

        let inline = if row.body.len() <= EVENT_INLINE_BODY {
            row.body
        } else {
            Vec::new()
        };
        let event = events::Mail {
            id,
            from: from.value,
            sent: now,
            expires,
            size,
            body: inline,
        };
        emit(&Event::Mail(event), &head.to);
        id
    }

    /// The sender has these mails (1 to 64 ids) and needs them kept no
    /// longer. Each must be addressed to the sender and not acknowledged by
    /// it before; a mail is removed when its last recipient acknowledges.
    #[action]
    fn ack(ids: Vec<u64>) {
        if ids.is_empty() || ids.len() > MAX_ACK {
            abort_message("1 to 64 mails are acknowledged at a time");
        }
        let account = get_sender();
        let mails = MailTable::new();
        let inboxes = InboxTable::new();
        for id in &ids {
            let Some(mut head) = mails.get_index_pk().get(id) else {
                abort_message("no such mail")
            };
            let Some(at) = head.to.iter().position(|to| *to == account) else {
                abort_message("not addressed to you")
            };
            inboxes.erase(&(account, *id));
            if head.to.len() == 1 {
                BodyTable::new().erase(id);
                mails.remove(&head);
            } else {
                head.to.remove(at);
                stored(mails.put(&head));
            }
        }
        emit(
            &Event::Acked(events::Acked {
                account: account.value,
                ids,
            }),
            &[],
        );
    }

    /// Removes up to `n` (1 to 32) mails whose time has run out, the one
    /// that expired first first. Anybody.
    #[action]
    fn sweep(n: u8) {
        if n == 0 || n > MAX_SWEEP {
            abort_message("1 to 32 mails are swept at a time");
        }
        clear_expired(now(), n as u32);
    }

    /// Sends `data` (1 to 1900 bytes, sealed by the sender's client) to the
    /// connected pages of `to` (1 to 64 accounts, each once). Nothing is
    /// stored: a reader that is away never learns of it.
    #[action]
    fn signal(to: Vec<AccountNumber>, data: Vec<u8>) {
        if to.is_empty() || to.len() > MAX_SIGNAL_READERS {
            abort_message("a signal has 1 to 64 readers");
        }
        if data.is_empty() || data.len() > MAX_SIGNAL {
            abort_message("a signal is 1 to 1900 bytes");
        }
        if !distinct(&to) {
            abort_message("a reader is named once");
        }
        let from = get_sender();
        if !has_keys(&KeysTable::new(), from) {
            abort_message("sender has no chat key");
        }
        emit(
            &Event::Signal(events::Signal {
                from: from.value,
                data,
            }),
            &to,
        );
    }
}

#[cfg(test)]
mod tests;

//! A private change notice for the open direct conversation. The Profiles
//! LiveQuery enforces its own grant and never prompts. No address-book data
//! is requested or touched. Only fingerprints are kept, in Chat's sealed
//! per-identity store. A review link is navigation, never an acknowledgement.
use crate::{engine, store};
use chat_core::{conv, keys::digest};
use psibase_client_plugin::{self as pcp, envelope, host, live::Live, Error, Result, Signal};
use psio::{PsszPack, PsszUnpack};
use std::{cell::RefCell, rc::Rc};

thread_local! {
    static CHANGED: Signal = Signal::new();
}

pub fn changed() {
    let _ = CHANGED.try_with(Signal::notify_all);
}

struct Direct {
    owner: u64,
    peer: u64,
    epoch: u64,
    key: Vec<u8>,
}

impl Direct {
    fn open(peer: &str) -> Result<Self> {
        let owner = engine::account(&crate::me()?)?;
        let peer = engine::account(peer)?;
        let direct = Self {
            owner,
            peer,
            epoch: engine::with(|core| core.epoch),
            key: store::pack(&(String::from("card-notice-v1"), owner, peer)),
        };
        direct.check()?;
        Ok(direct)
    }

    fn check(&self) -> Result<()> {
        engine::mine()?;
        if host::sender() != envelope::view_address(&host::service())
            || engine::account(&crate::me()?)? != self.owner
            || self.owner == self.peer
            || self.peer == 0
            || !engine::with(|core| {
                self.owner == core.me
                    && self.epoch == core.epoch
                    && core.identity.is_some()
                    && core
                        .convs
                        .get(&conv::dm(core.me, self.peer))
                        .is_some_and(|row| row.peer == self.peer && !row.request)
            })
        {
            return Err(Error::new(
                "Open an accepted direct conversation in Chat first",
            ));
        }
        Ok(())
    }

    // The caller holds engine::lock across the read/modify/write.
    async fn load(&self) -> Result<Option<Mark>> {
        self.check()?;
        let identity = engine::identity()?;
        let row = store::get::<store::Meta>(&identity, &self.key).await?;
        self.check()?;
        row.map(|bytes| store::unpack(&bytes)).transpose()
    }

    async fn save(&self, mark: &Mark) -> Result<()> {
        self.check()?;
        let identity = engine::identity()?;
        store::put::<store::Meta>(&identity, &self.key, &store::pack(mark)).await?;
        self.check()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Card {
    name: String,
    bio: String,
    picture: String,
    picture_block: u32,
}

impl Card {
    fn permitted(peer: &str, data: shown::Data) -> Option<Self> {
        if data.permission?.state != profiles_client_api::live::state::GRANTED {
            return None;
        }
        let mut rows = data.profiles?;
        if rows.len() != 1 {
            return None;
        }
        // An explicitly absent public profile is a valid empty baseline.
        let Some(row) = rows.pop()? else {
            return Some(Self::default());
        };
        if row.account != peer
            || (!row.picture.is_empty() && row.picture != format!("/avatar/{peer}"))
        {
            return None;
        }
        Some(Self {
            name: row.display_name,
            bio: row.bio,
            picture_block: if row.picture.is_empty() {
                0
            } else {
                row.picture_block
            },
            picture: row.picture,
        })
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, PsszPack, PsszUnpack)]
struct Mark {
    fingerprint: [u8; 32],
    picture_block: u32,
    revision: u64,
    pending: bool,
    block: u32,
}

impl Mark {
    fn observe(&self, card: &Card, block: u32) -> Option<Self> {
        if block != 0 && block < self.block {
            return None;
        }
        let has_picture = !card.picture.is_empty();
        let fingerprint = digest(
            chat_core::label::Label::CardNotice,
            &store::pack(&(card.name.clone(), card.bio.clone(), has_picture)),
        );
        // A node may omit the original upload height. Do not convert an
        // unknown height into either a removal or a new photo.
        let picture_block = if has_picture && card.picture_block == 0 {
            self.picture_block
        } else {
            card.picture_block
        };
        let changed = self.fingerprint != fingerprint
            || (self.picture_block != 0 && picture_block != self.picture_block);
        if !changed && picture_block == self.picture_block {
            return Some(self.clone());
        }
        Some(Self {
            fingerprint,
            picture_block,
            revision: self.revision.checked_add(u64::from(changed))?,
            pending: self.pending || (changed && self.revision != 0),
            block: block.max(self.block),
        })
    }

    fn acknowledge(&mut self, revision: u64, keep_mine: bool) -> bool {
        if !keep_mine || !self.pending || self.revision != revision {
            return false;
        }
        self.pending = false;
        true
    }
}

pub async fn acknowledge(request: Vec<u8>) -> Result<Vec<u8>> {
    crate::me()?;
    if request.len() > 128 {
        return Err(Error::new("Invalid card notice"));
    }
    let (peer, revision, keep_mine): crate::api::CardDecision = store::unpack(&request)?;
    let direct = Direct::open(&peer)?;
    let _guard = engine::lock().await;
    let mut mark = direct.load().await?.unwrap_or_default();
    let ok: crate::api::CardAccepted = mark.acknowledge(revision, keep_mine);
    if ok {
        direct.save(&mark).await?;
        changed();
    }
    Ok(store::pack(&ok))
}

struct Observation {
    card: Card,
    block: u32,
    followed: bool,
}

fn read(peer: &str, item: Result<Live>) -> Option<Observation> {
    let item = item.ok()?;
    if item.pending {
        return None;
    }
    let shown::Answer::Data {
        data: Some(data),
        errors,
    } = shown::read(&item.answer).ok()?
    else {
        return None;
    };
    if !errors.is_empty() {
        return None;
    }
    Some(Observation {
        card: Card::permitted(peer, data)?,
        block: item.block,
        followed: item.followed,
    })
}

fn card_notice(value: crate::api::CardNotice) -> Vec<u8> {
    store::pack(&value)
}

fn empty() -> Live {
    Live {
        answer: card_notice((
            false,
            String::new(),
            String::new(),
            String::new(),
            0u32,
            0u64,
        )),
        ..Default::default()
    }
}

#[derive(Default)]
struct StreamState {
    latest: RefCell<Option<Rc<Observation>>>,
    observed: RefCell<std::rc::Weak<Observation>>,
}

impl StreamState {
    fn current(&self, observation: &Rc<Observation>) -> bool {
        self.latest
            .borrow()
            .as_ref()
            .is_some_and(|p| Rc::ptr_eq(p, observation))
    }

    async fn evaluate(&self, direct: &Direct) -> Result<Live> {
        direct.check()?;
        let Some(item) = self.latest.borrow().clone() else {
            return Ok(empty());
        };
        let _guard = engine::lock().await;
        let old = direct.load().await?.unwrap_or_default();
        if !self.current(&item) {
            return Ok(empty());
        }
        let Some(mark) = old.observe(&item.card, item.block) else {
            return Ok(empty());
        };
        // An acknowledgement in this or another view wakes this stream.
        // Never replay an older observation over a more recent change.
        if old != mark {
            if self
                .observed
                .borrow()
                .upgrade()
                .is_some_and(|p| Rc::ptr_eq(&p, &item))
            {
                return Ok(empty());
            }
            direct.save(&mark).await?;
        }
        if !self.current(&item) {
            return Ok(empty());
        }
        *self.observed.borrow_mut() = Rc::downgrade(&item);
        let card = &item.card;
        Ok(Live {
            block: item.block,
            pending: false,
            followed: item.followed,
            answer: card_notice((
                mark.pending,
                card.name.clone(),
                card.bio.clone(),
                card.picture.clone(),
                mark.picture_block,
                mark.revision,
            )),
        })
    }
}

pub async fn serve(peer: &[u8]) -> Result<Live> {
    let direct =
        Direct::open(std::str::from_utf8(peer).map_err(|_| Error::new("Invalid account"))?)?;
    let peer = engine::name(direct.peer);
    let query = shown::Variables {
        accounts: vec![peer.clone()],
    }
    .request()
    .map_err(Error::new)?;
    let state = Rc::new(StreamState::default());
    let updates = state.clone();
    let signal = CHANGED.with(Signal::clone);
    let _watch = pcp::live::watch(profiles_client_api::SERVICE, query, move |item| {
        *updates.latest.borrow_mut() = read(&peer, item).map(Rc::new);
        changed();
    });
    pcp::live::serve(&signal, || state.evaluate(&direct)).await
}

/// A prepared query (docs/pql.md), generated by `psio::graphql::codegen`:
///
/// ```graphql
/// query($accounts: [String!]!) { permission(what: "profiles") { state } profiles(accounts: $accounts) { account displayName bio picture pictureBlock } }
/// ```
#[allow(dead_code, clippy::all)]
mod shown {
    /// The query: constant for the schema it was prepared against.
    pub const PQL: &[u8] = &[
        112, 1, 0, 1, 13, 0, 10, 0, 3, 48, 1, 0, 0, 129, 0, 0, 1, 0, 1, 48, 5, 0, 0, 131, 0, 0, 1,
        0, 2, 0, 3, 0, 4, 0, 1, 0, 0, 0, 8, 0, 112, 114, 111, 102, 105, 108, 101, 115,
    ];
    /// What the query expects of the fields it uses: a service whose
    /// definitions differ answers `OtherDefinitions`.
    pub const SIGNATURE: u64 = 0x091efab2e0ecdab2;
    /// The text it was prepared from.
    pub const TEXT: &str = "query($accounts: [String!]!) { permission(what: \"profiles\") { state } profiles(accounts: $accounts) { account displayName bio picture pictureBlock } }";
    /// The unit index and the response key of each field: what the path
    /// of a field error names.
    pub const FIELDS: &[(u32, &str)] = &[
        (0, "permission"),
        (4, "state"),
        (5, "profiles"),
        (8, "account"),
        (9, "displayName"),
        (10, "bio"),
        (11, "picture"),
        (12, "pictureBlock"),
    ];
    /// How many parameters a request gives values for.
    pub const PARAMETERS: usize = 1;

    /// The variables of one request.
    #[derive(Clone, Debug, PartialEq)]
    pub struct Variables {
        /// `$accounts: [String!]!`
        pub accounts: ::std::vec::Vec<::std::string::String>,
    }

    impl Variables {
        /// The values, as the bytes that follow the query in a request.
        pub fn values(&self) -> ::core::result::Result<::std::vec::Vec<u8>, &'static str> {
            #[allow(unused_mut)]
            let mut values = ::psio::graphql::prepared::Values::new(PARAMETERS);
            values.value(&self.accounts);
            values.finish()
        }
        /// The request body: the signature, the query and the values.
        pub fn request(&self) -> ::core::result::Result<::std::vec::Vec<u8>, &'static str> {
            ::core::result::Result::Ok(::psio::graphql::prepared::request(
                SIGNATURE,
                PQL,
                &self.values()?,
            ))
        }
    }

    /// What is selected on `Permission`.
    #[derive(Clone, Debug, PartialEq, ::psio::PsszPack, ::psio::PsszUnpack)]
    pub struct DataPermission {
        /// `state`
        pub state: ::std::string::String,
    }

    /// What is selected on `Profile`.
    #[derive(Clone, Debug, PartialEq, ::psio::PsszPack, ::psio::PsszUnpack)]
    pub struct DataProfiles {
        /// `account`
        pub account: ::std::string::String,
        /// `displayName`
        pub display_name: ::std::string::String,
        /// `bio`
        pub bio: ::std::string::String,
        /// `picture`
        pub picture: ::std::string::String,
        /// `pictureBlock`
        pub picture_block: u32,
    }

    /// What is selected on `Query`.
    #[derive(Clone, Debug, PartialEq, ::psio::PsszPack, ::psio::PsszUnpack)]
    pub struct Data {
        /// `permission`
        pub permission: ::core::option::Option<DataPermission>,
        /// `profiles`
        pub profiles: ::core::option::Option<::std::vec::Vec<::core::option::Option<DataProfiles>>>,
    }

    /// What a service answered.
    pub type Answer = ::psio::graphql::prepared::Answer<Data>;

    /// Reads a service's answer to this query.
    pub fn read(answer: &[u8]) -> ::core::result::Result<Answer, &'static str> {
        ::psio::graphql::prepared::read::<Data>(answer)
    }

    /// Where a field error is, in response keys: `page.edges[2].node`.
    pub fn path(error: &::psio::graphql::FieldError) -> ::std::string::String {
        ::psio::graphql::prepared::path(FIELDS, error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use profiles_client_api::live::state;

    fn example(block: u32) -> Card {
        Card {
            name: "Alice".into(),
            bio: "Hello".into(),
            picture: "/avatar/alice".into(),
            picture_block: block,
        }
    }

    #[test]
    fn first_read_is_quiet_changes_survive_reopen_and_only_exact_keep_dismisses() {
        let mut card = example(10);
        let first = Mark::default().observe(&card, 20).unwrap();
        assert!(!first.pending);
        assert_eq!(first.observe(&card, 21), Some(first.clone()));
        card.bio = "Changed bio".into();
        let changed = first.observe(&card, 21).unwrap();
        assert!(changed.pending);
        let mut reopened: Mark = store::unpack(&store::pack(&changed)).unwrap();
        assert_eq!(reopened.observe(&card, 22), Some(changed.clone()));
        assert!(!reopened.acknowledge(changed.revision, false));
        assert!(!reopened.acknowledge(first.revision, true));
        assert!(reopened.pending);
        assert!(reopened.acknowledge(changed.revision, true));
        assert!(!reopened.acknowledge(changed.revision, true));
        assert!(!reopened.observe(&card, 22).unwrap().pending);
        card.name = "Alice Example".into();
        let later = reopened.observe(&card, 23).unwrap();
        assert!(later.pending);
        assert_eq!(later.revision, changed.revision + 1);
        assert!(later.observe(&example(10), 20).is_none());
    }

    #[test]
    fn photo_only_updates_need_confirmed_height_or_a_presence_change() {
        let initial = Mark::default().observe(&Card::default(), 1).unwrap();
        let mut with_photo = initial.observe(&example(0), 2).unwrap();
        assert!(with_photo.acknowledge(with_photo.revision, true));
        let known = with_photo.observe(&example(2), 3).unwrap();
        assert!(!known.pending);
        let unknown = known.observe(&example(0), 4).unwrap();
        assert_eq!(unknown.picture_block, 2);
        assert!(!unknown.pending);
        let mut replacement = unknown.observe(&example(5), 5).unwrap();
        assert!(replacement.pending);
        assert!(replacement.acknowledge(replacement.revision, true));
        let mut removed = example(0);
        removed.picture.clear();
        let newer = replacement.observe(&removed, 6).unwrap();
        assert!(newer.pending);
        assert_eq!(newer.picture_block, 0);
        assert!(replacement.observe(&Card::default(), 6).unwrap().pending);
    }

    #[test]
    fn denied_permission_malformed_snapshots_and_other_accounts_never_supply_a_card() {
        let data = |state: &str, path: &str| shown::Data {
            permission: Some(shown::DataPermission {
                state: state.into(),
            }),
            profiles: Some(vec![Some(shown::DataProfiles {
                account: "alice".into(),
                display_name: "Alice".into(),
                bio: "Hello".into(),
                picture: path.into(),
                picture_block: 10,
            })]),
        };
        let allowed = data(state::GRANTED, "/avatar/alice");
        assert_eq!(Card::permitted("alice", allowed.clone()), Some(example(10)));
        assert!(Card::permitted("bob", allowed).is_none());
        assert!(Card::permitted("alice", data(state::DECLINED, "/avatar/alice")).is_none());
        for path in [
            "https://example.org/avatar/alice",
            "/avatar/bob",
            "/avatar/alice?tracker",
        ] {
            assert!(Card::permitted("alice", data(state::GRANTED, path)).is_none());
        }
        let mut failed = data(state::GRANTED, "");
        failed.profiles = None;
        assert!(Card::permitted("alice", failed.clone()).is_none());
        failed.profiles = Some(vec![None]);
        assert_eq!(Card::permitted("alice", failed), Some(Card::default()));
        let response: (bool, String, String, String, u32, u64) =
            store::unpack(&empty().answer).unwrap();
        assert_eq!(response, Default::default());
    }
}

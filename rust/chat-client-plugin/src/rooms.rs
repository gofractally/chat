//! A separate, public path through Chat. No seed, private mailbox, peer
//! engine, membership, or standing grant is needed to read a public room.
use crate::{
    api::rooms::{self, EnhancedMessage, EnhancedPage, Message, Page, RoomRequest},
    civility,
    engine::account,
};
use crate::statement;
use chat_wire::{
    events::Event,
    limits::{a_room_name, app_text, APP_HISTORY},
};
use psibase_client_plugin::{
    self as pcp, envelope, host, kind, live::Live, method, names::kept, Error, Result,
};
use psio::graphql::prepared::Answer;

pub struct Rooms;

// Requests live only in the active broker. There is no saved grant and
// unposted messages never enter Chat's private store.
struct Pending {
    id: String,
    chain: String,
    caller_transaction: u64,
    post: RoomRequest,
    proof: Vec<u8>,
    expires: u64,
    decision: Option<bool>,
}

thread_local! {
    static PENDING: std::cell::RefCell<Vec<Pending>> = const { std::cell::RefCell::new(Vec::new()) };
}

pub(super) fn clear_pending() {
    PENDING.with(|p| p.borrow_mut().clear());
}

fn pending<T>(f: impl FnOnce(&mut Vec<Pending>) -> Result<T>) -> Result<T> {
    let now = pcp::now_ms();
    let user = host::user();
    let chain = host::chain();
    PENDING.with(|p| {
        let mut rows = p.borrow_mut();
        rows.retain(|r| r.expires > now && r.post.user == user && r.chain == chain);
        f(&mut rows)
    })
}

fn expired() -> Error {
    Error::new("This post request has expired or was already answered")
}

fn target(owner: &str, app: &str) -> Result<(u64, u64)> {
    let owner = account(owner)?;
    let via = account(app)?;
    if owner == via || owner == 0 {
        return Err(Error::new(
            "Publish through the owning app's postRoom action",
        ));
    }
    Ok((owner, via))
}

fn posting_app(sender: &str, origin: &str) -> Result<String> {
    if sender == envelope::view_address(rooms::SERVICE) && origin == rooms::SERVICE {
        return Ok(origin.to_owned());
    }
    if sender.is_empty()
        || sender == envelope::HOST
        || envelope::is_view(sender)
        || origin != sender
    {
        return Err(Error::new("Open the posting app directly"));
    }
    account(sender)?;
    Ok(sender.to_owned())
}

async fn review(owner: &str, room: &str, text: &str) -> Result<()> {
    if !a_room_name(room) || !app_text(text) {
        return Err(Error::new(
            "Enter one line of 1 to 240 UTF-8 bytes in a valid room",
        ));
    }
    let who = host::user();
    let chain = host::chain();
    if who.is_empty() {
        return Err(Error::of(kind::NOT_SIGNED_IN, "Sign in to post"));
    }
    civility::before(&format!("rooms/{owner}/{room}"), text).await?;
    if host::user() != who || host::chain() != chain {
        return Err(Error::new("Account or network changed"));
    }
    Ok(())
}

/// Only Chat's own signed-in view can act on individual public messages.
fn own_message_action(owner: &str, room: &str, target: u64) -> Result<u64> {
    crate::me()?;
    if host::sender() != envelope::view_address(rooms::SERVICE) {
        return Err(Error::new("Open the message in Chat"));
    }
    let owner = account(owner)?;
    if owner == 0 || !a_room_name(room) || target == 0 {
        return Err(Error::new("Invalid public message"));
    }
    Ok(owner)
}

// A relay is never authority to file a report. The host preserves the
// requesting app as origin across both calls. Neither its name nor a
// reviewer destination is accepted from the caller.
async fn report(author: String, room: String, target: u64, text: String, proof: Vec<u8>) -> Result<bool> {
    let app = posting_app(&host::sender(), &host::origin())?;
    if app == rooms::SERVICE || host::user().is_empty() || author.len() > 64
        || account(&author)? == 0 || account(&author)? == account(&host::user())?
    {
        return Err(Error::new("Choose a message by another account in the current app."));
    }
    // Versioned evidence variant of the existing report-draft API. Keep
    // text and receipts binary throughout the broker relay.
    let mut body = b"CR01".to_vec();
    body.extend(psio::to_pssz(&(author, room, target, text, proof)));
    let reply = pcp::Remote::new("civility")
        .timeout(0)
        .call_raw("open_report", body)
        .await?;
    psio::from_pssz(&reply).map_err(|_| Error::new("Invalid report draft response."))
}

impl rooms::ApiHandler for Rooms {
    async fn report_room_post(&self, room: String, target: u64, author: String) -> Result<bool> {
        if !a_room_name(&room) || target == 0 {
            return Err(Error::new("Choose a public room post."));
        }
        report(author, room, target, String::new(), Vec::new()).await
    }

    async fn report_live_message(&self, author: String, text: String, proof: Vec<u8>) -> Result<bool> {
        if text.trim().is_empty() || text.len() > 1536 || proof.len() > 2048 {
            return Err(Error::new("Choose one live message."));
        }
        report(author, String::new(), 0, text, proof).await
    }

    async fn prepare_room_post(&self, room: String, text: String) -> Result<()> {
        let owner = posting_app(&host::sender(), &host::origin())?;
        review(&owner, &room, &text).await
    }

    async fn post_to_room(&self, owner: String, room: String, text: String) -> Result<String> {
        let via = posting_app(&host::sender(), &host::origin())?;
        if via != rooms::SERVICE {
            return Err(Error::new("Use request_room_post with a signed statement from your app"));
        }
        let (owner_id, via) = target(&owner, &via)?;
        let text = text.trim().to_owned();
        review(&owner, &room, &text).await?;
        let proof = statement::public_line(&owner, &room, rooms::SERVICE, 0, &text).await?;
        let mut tx = host::transaction();
        tx.add(method!("postRoomAs"), psio::to_pssz(&(owner_id, room, via, text, proof)));
        Ok(tx.submit().await?.id.map(psio::to_hex_lower).unwrap_or_default())
    }

    async fn reply_to_room(
        &self,
        owner: String,
        room: String,
        target: u64,
        text: String,
    ) -> Result<String> {
        let owner_id = own_message_action(&owner, &room, target)?;
        let text = text.trim().to_owned();
        review(&owner, &room, &text).await?;
        let proof = statement::public_line(&owner, &room, rooms::SERVICE, target, &text).await?;
        let mut tx = host::transaction();
        tx.add(method!("replyRoom"), psio::to_pssz(&(owner_id, room, target, text, proof)));
        Ok(tx.submit().await?.id.map(psio::to_hex_lower).unwrap_or_default())
    }

    async fn react_in_room(
        &self,
        owner: String,
        room: String,
        target: u64,
        emoji: u8,
    ) -> Result<String> {
        let owner_id = own_message_action(&owner, &room, target)?;
        if emoji > 6 {
            return Err(Error::new("Invalid reaction"));
        }
        let mut tx = host::transaction();
        tx.add(method!("reactRoom"), psio::to_pssz(&(owner_id, room, target, emoji)));
        Ok(tx.submit().await?.id.map(psio::to_hex_lower).unwrap_or_default())
    }

    async fn request_room_post(
        &self,
        owner: String,
        room: String,
        text: String,
        proof: Vec<u8>,
    ) -> Result<()> {
        if proof.len() != 84 || text.trim() != text {
            return Err(Error::new("Expected a signed public message"));
        }
        let app = posting_app(&host::sender(), &host::origin())?;
        if app == rooms::SERVICE || host::user().is_empty() {
            return Err(Error::new("Open the requesting app and sign in first"));
        }
        let (owner_id, via) = target(&owner, &app)?;
        let post = RoomRequest {
            user: host::user(),
            app,
            owner,
            room,
            text: text.trim().to_owned(),
        };

        // The broker redelivers this call on dismiss. Look up its transaction
        // on every delivery. This broker-private ID binds the decision to one
        // open transaction even when the app has several requests in flight.
        let tx = host::proxy().tx_callers().await?.ok_or_else(|| {
            Error::new("Open a transaction before requesting a public post")
        })?;
        // Consume a matching decision before yielding again.
        let decision = pending(|rows| {
            let Some(index) = rows
                .iter()
                .position(|p| p.caller_transaction == tx && p.post.app == post.app)
            else {
                return Ok(None);
            };
            if rows[index].post != post || rows[index].proof != proof {
                return Err(Error::new("The requested post changed"));
            }
            let allowed = rows[index]
                .decision
                .ok_or_else(|| Error::new("Already awaiting approval"))?;
            rows.swap_remove(index);
            Ok(Some(allowed))
        })?;
        match decision {
            Some(false) => return Err(Error::of(kind::DECLINED, "Post cancelled")),
            Some(true) => {
                let bytes = psio::to_pssz(&(owner_id, post.room, via, post.text, proof));
                let action = host::Action {
                    method: method!("postRoomAs"),
                    data: bytes,
                    service: None,
                };
                return host::proxy()
                    .tx_add_allowed(tx, vec![action], host::Allowed::Once as u8)
                    .await;
            }
            None => {}
        }
        review(&post.owner, &post.room, &post.text).await?;
        let id: String = crate::rand::bytes::<16>()?
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        pending(|rows| {
            if rows.len() >= 32
                || rows
                    .iter()
                    .any(|p| p.id == id || (p.caller_transaction == tx && p.post.app == post.app))
            {
                return Err(Error::new("Another post is awaiting approval"));
            }
            rows.push(Pending {
                id: id.clone(),
                chain: host::chain(),
                caller_transaction: tx,
                post,
                proof,
                expires: pcp::now_ms().saturating_add(120_000),
                decision: None,
            });
            Ok(())
        })?;
        if let Err(error) = host::present("request", id.clone()).await {
            PENDING.with(|p| p.borrow_mut().retain(|r| r.id != id));
            return Err(error);
        }
        Err(Error::needs_user(
            rooms::SERVICE,
            &id,
            "Review this public post in Chat",
        ))
    }

    async fn room_request(&self, id: String) -> Result<RoomRequest> {
        crate::me()?;
        pending(|rows| {
            rows.iter()
                .find(|r| r.id == id && r.decision.is_none())
                .map(|r| r.post.clone())
                .ok_or_else(expired)
        })
    }

    async fn decide_room_post(&self, id: String, approve: bool) -> Result<()> {
        crate::me()?;
        pending(|rows| {
            let row = rows
                .iter_mut()
                .find(|r| r.id == id && r.decision.is_none())
                .ok_or_else(expired)?;
            row.decision = Some(approve);
            Ok(())
        })?;
        if let Err(error) = host::dismiss(id.clone()).await {
            PENDING.with(|p| p.borrow_mut().retain(|r| r.id != id));
            return Err(error);
        }
        Ok(())
    }
}

fn request(owner: u64, room: &str, enhanced: bool) -> Result<Vec<u8>> {
    app_room::Variables {
        owner,
        room: room.to_owned(),
    }
    .request(enhanced)
    .map_err(Error::new)
}

fn changed(bytes: &[u8], chat: u64, owner: u64, room: &str) -> bool {
    let Some((service, index, data)) = event_wire::unpack_body(bytes) else {
        return false;
    };
    service == chat
        && index == chat_wire::events::index::APP_ROOM_CHANGED
        && matches!(Event::unpack(index, data), Some(Event::AppRoomChanged(e)) if e.owner == owner && e.room == room)
}

fn data<T>(answer: Answer<T>) -> Result<T> {
    match answer {
        Answer::Data { ref errors, .. } if !errors.is_empty() => {
            return Err(Error::new(errors[0].message.clone()))
        }
        Answer::Data {
            data: Some(data), ..
        } => Ok(data),
        Answer::Refused(why) => return Err(Error::new(why)),
        _ => {
            return Err(Error::new(
                "The Chat service and plugin have different room interfaces",
            ))
        }
    }
}

// Only AR02 readers fetch reactions or resolve the actors' names.
async fn project(bytes: &[u8], enhanced: bool) -> Result<Vec<u8>> {
    if enhanced {
        let snapshot = data(
            psio::graphql::prepared::read::<app_room::EnhancedData>(bytes).map_err(Error::new)?,
        )?
        .app_room;
        if snapshot.messages.len() > APP_HISTORY as usize {
            return Err(Error::new("Too many public messages"));
        }
        let page = kept::worded_now(|| EnhancedPage {
            exists: snapshot.exists,
            closed: snapshot.closed,
            messages: snapshot
                .messages
                .iter()
                .map(|p| EnhancedMessage {
                    id: p.id,
                    author: kept::written(p.author),
                    via: kept::written(p.via),
                    sent: p.sent,
                    text: p.text.clone(),
                    reply_to: p.reply_to,
                    reactions: p
                        .reactions
                        .iter()
                        .map(|r| (kept::written(r.actor), r.emoji))
                        .collect(),
                })
                .collect(),
        })
        .await?;
        return Ok(psio::to_pssz(&page));
    }
    let snapshot = data(app_room::read(bytes).map_err(Error::new)?)?.app_room;
    if snapshot.messages.len() > APP_HISTORY as usize {
        return Err(Error::new("Too many public messages"));
    }
    let page = kept::worded_now(|| Page {
        exists: snapshot.exists,
        closed: snapshot.closed,
        messages: snapshot
            .messages
            .iter()
            .map(|p| Message {
                id: p.id,
                author: kept::written(p.author),
                via: kept::written(p.via),
                sent: p.sent,
                text: p.text.clone(),
            })
            .collect(),
    })
    .await?;
    Ok(psio::to_pssz(&page))
}

pub async fn serve(filter: &[u8], enhanced: bool) -> Result<Live> {
    if filter.len() > 128 {
        return Err(Error::new("Invalid room address"));
    }
    let (owner, room): rooms::RoomAddress =
        psio::from_pssz(filter).map_err(|_| Error::new("Invalid room address"))?;
    let owner = account(&owner)?;
    if owner == 0 || !a_room_name(&room) {
        return Err(Error::new("Invalid room address"));
    }
    let chain = host::chain();
    let user = host::user();
    let chat = account(rooms::SERVICE)?;
    let query = request(owner, &room, enhanced)?;
    let send = |page: &[u8], block: u32, followed: bool| {
        if host::user() != user || host::chain() != chain {
            return Err(Error::new("Account or network changed"));
        }
        pcp::rt::next(psio::to_pssz(&Live {
            block,
            followed,
            pending: false,
            answer: page.to_vec(),
        }))
    };
    if user.is_empty() {
        let page = project(&host::query_as(host::PQL, query).await?, enhanced).await?;
        send(&page, 0, false)?;
        return std::future::pending().await;
    }
    // The node begins each subscription with a fresh snapshot. A dropped
    // requester drops this stream too. No task is detached from the query.
    let mut events = host::subscribe_pql(query.clone());
    let mut current = None;
    let mut followed = false;
    while let Some(update) = events.next().await {
        let update = update?;
        if let Some(answer) = update.answer {
            current = Some(project(&answer, enhanced).await?);
            followed = false;
        } else {
            if update.events.iter().any(|e| changed(e, chat, owner, &room)) {
                current = Some(
                    project(&host::query_as(host::PQL, query.clone()).await?, enhanced).await?,
                );
            } else if followed {
                continue;
            }
            followed = true;
        }
        send(
            current
                .as_ref()
                .ok_or_else(|| Error::new("Missing Chat snapshot"))?,
            update.block,
            followed,
        )?;
    }
    Err(Error::new("Room connection closed"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_direct_posting_apps_and_chats_own_view() {
        assert_eq!(posting_app("oply", "oply").unwrap(), "oply");
        assert_eq!(posting_app("chat/view", "chat").unwrap(), "chat");
        for (sender, origin) in [
            ("oply", "exchange"),
            ("oply/view", "oply"),
            ("chat/view", "oply"),
            ("host", "host"),
            ("", ""),
        ] {
            assert!(posting_app(sender, origin).is_err());
        }
    }
}

/// A prepared query (docs/pql.md), generated by `psio::graphql::codegen`:
///
/// ```graphql
/// query($owner:AccountNumber!, $room:String!) { appRoom(owner:$owner, room:$room) { exists closed messages { id author via sent text } } }
/// ```
#[allow(dead_code, clippy::all)]
mod app_room {
    /// The query: constant for the schema it was prepared against.
    pub const PQL: &[u8] = &[
        112, 1, 0, 2, 13, 0, 0, 0, 16, 48, 9, 0, 0, 3, 1, 135, 0, 0, 1, 0, 2, 16, 5, 0, 0, 0, 1, 0,
        2, 0, 3, 0, 4, 0, 1, 0, 0, 0, 1, 0, 0, 0,
    ];
    /// What the query expects of the fields it uses: a service whose
    /// definitions differ answers `OtherDefinitions`.
    pub const SIGNATURE: u64 = 0xca7aa91dadafbcd9;
    // AR02 selects two additional fields while preserving the same variables.
    pub const ENHANCED_TEXT: &str = "query($owner:AccountNumber!, $room:String!) { appRoom(owner:$owner, room:$room) { exists closed messages { id author via sent text replyTo reactions { actor emoji } } } }";
    pub const ENHANCED_PQL: &[u8] = &[
        112, 1, 0, 2, 18, 0, 0, 0, 16, 48, 14, 0, 0, 3, 1, 135, 0, 0, 1, 0, 2, 16, 10, 0, 0, 0, 1,
        0, 2, 0, 3, 0, 4, 0, 5, 0, 6, 16, 2, 0, 0, 0, 1, 0, 1, 0, 0, 0, 1, 0, 0, 0,
    ];
    pub const ENHANCED_SIGNATURE: u64 = 0x7682e394660eb9fa;

    #[derive(Clone, Debug, PartialEq, ::psio::PsszPack, ::psio::PsszUnpack)]
    pub struct Reaction {
        pub actor: u64,
        pub emoji: u8,
    }

    #[derive(Clone, Debug, PartialEq, ::psio::PsszPack, ::psio::PsszUnpack)]
    pub struct EnhancedPost {
        pub id: u64,
        pub author: u64,
        pub via: u64,
        pub sent: u32,
        pub text: String,
        pub reply_to: u64,
        pub reactions: Vec<Reaction>,
    }

    #[derive(Clone, Debug, PartialEq, ::psio::PsszPack, ::psio::PsszUnpack)]
    pub struct EnhancedRoom {
        pub exists: bool,
        pub closed: bool,
        pub messages: Vec<EnhancedPost>,
    }

    #[derive(Clone, Debug, PartialEq, ::psio::PsszPack, ::psio::PsszUnpack)]
    pub struct EnhancedData {
        pub app_room: EnhancedRoom,
    }

    /// The text it was prepared from.
    pub const TEXT: &str = "query($owner:AccountNumber!, $room:String!) { appRoom(owner:$owner, room:$room) { exists closed messages { id author via sent text } } }";
    /// The unit index and the response key of each field: what the path
    /// of a field error names.
    pub const FIELDS: &[(u32, &str)] = &[
        (0, "appRoom"),
        (4, "exists"),
        (5, "closed"),
        (6, "messages"),
        (8, "id"),
        (9, "author"),
        (10, "via"),
        (11, "sent"),
        (12, "text"),
    ];
    /// How many parameters a request gives values for.
    pub const PARAMETERS: usize = 2;

    /// The variables of one request.
    #[derive(Clone, Debug, PartialEq)]
    pub struct Variables {
        /// `$owner: AccountNumber!`
        pub owner: u64,
        /// `$room: String!`
        pub room: ::std::string::String,
    }

    impl Variables {
        /// The values, as the bytes that follow the query in a request.
        pub fn values(&self) -> ::core::result::Result<::std::vec::Vec<u8>, &'static str> {
            #[allow(unused_mut)]
            let mut values = ::psio::graphql::prepared::Values::new(PARAMETERS);
            values.value(&self.owner);
            values.value(&self.room);
            values.finish()
        }
        /// The request body: the signature, the query and the values.
        pub fn request(
            &self,
            enhanced: bool,
        ) -> ::core::result::Result<::std::vec::Vec<u8>, &'static str> {
            ::core::result::Result::Ok(::psio::graphql::prepared::request(
                if enhanced {
                    ENHANCED_SIGNATURE
                } else {
                    SIGNATURE
                },
                if enhanced { ENHANCED_PQL } else { PQL },
                &self.values()?,
            ))
        }
    }

    /// What is selected on `AppPost`.
    #[derive(Clone, Debug, PartialEq, ::psio::PsszPack, ::psio::PsszUnpack)]
    pub struct DataAppRoomMessages {
        /// `id`
        pub id: u64,
        /// `author`
        pub author: u64,
        /// `via`
        pub via: u64,
        /// `sent`
        pub sent: u32,
        /// `text`
        pub text: ::std::string::String,
    }

    /// What is selected on `AppRoom`.
    #[derive(Clone, Debug, PartialEq, ::psio::PsszPack, ::psio::PsszUnpack)]
    pub struct DataAppRoom {
        /// `exists`
        pub exists: bool,
        /// `closed`
        pub closed: bool,
        /// `messages`
        pub messages: ::std::vec::Vec<DataAppRoomMessages>,
    }

    /// What is selected on `Query`.
    #[derive(Clone, Debug, PartialEq, ::psio::PsszPack, ::psio::PsszUnpack)]
    pub struct Data {
        /// `appRoom`
        pub app_room: DataAppRoom,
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

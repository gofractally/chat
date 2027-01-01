//! CHAT'S MESSAGE SCHEMA: every message Chat sends to Chat, on every
//! carrier, declared once (`psibase_client_plugin::messages!`). The chain's
//! mailbox (`chat::send`'s body), the peer introducer (`dock.peer`), a
//! signalling event (`chat::signal`'s data) and a frame of a direct channel
//! all carry the SAME thing: one envelope `{ app: "chat", type, version,
//! sealed, body, id? }` whose body is the pssz of the type named. The
//! published document ([`published`]) is the file `/message-schema` of
//! Chat's site (`../site-settings/message-schema`, which a test keeps equal
//! to what the types here say).
//!
//! CLEAR OR SEALED, truthfully:
//! - SEALED (`mail`, `intro`): the body is a [`Sealed`]: signed by the
//!   sender, its content sealed to each recipient's pinned chat key. What
//!   it opens to is a [`Message`] (the types `inside`).
//! - CLEAR and signed, readable by anybody who carries them, with no
//!   content beyond who and when: `knock`, `welcome` (for an account that
//!   cannot be sealed to yet), `hello`, `proof` (the handshake of a direct
//!   channel, which names the DTLS session), `call-bind`; and `room-line`,
//!   a line of a PUBLIC room, with `room-note`, a note that one of its
//!   messages is taken back or is the pinned one.
//! - CLEAR and unsigned, because they ride ONLY inside a direct channel
//!   that is already verified (DTLS between the two devices, its
//!   fingerprints signed by both accounts' chat keys in `hello`/`proof`):
//!   `part`, `typing`, `ack`, `call`, `call-offer`, `call-answer`,
//!   `summary`, `have`, `want`, `fetched`, `state`. The engine takes them
//!   from no other carrier ([`Carrier::takes`]): through the dock or the
//!   mailbox they would be readable by the node, so they are refused there.
//!   ONE EXCEPTION, which gives the node nothing to read: a `part` also
//!   rides the two introducers (the dock's and the chain's signal), where
//!   its bytes are a piece of an `intro`, which is sealed and signed as a
//!   whole. An introduction with many candidates is larger than either
//!   passes at once (4096 bytes, 1900 bytes), and is not dropped for that.
//!   And `room-ask` with `room-answer`, one device's ask of another for a
//!   public room's earlier messages: unsigned because nothing is believed
//!   for their sake. Every line and note in an answer is signed by its own
//!   author and judged by the asker like any other, and what an answer
//!   says beyond them is one peer's word (`crate::room::earlier`). They
//!   ride a room's carrier and no other. And `room-refused`, the word a
//!   device sends in the place of an answer when it gives that peer no
//!   more for now: it moves only what the asker asks of the device that
//!   sent it (`crate::held`). It is no half of the call (a call has one
//!   kind of reply), names no ask, and is kept by nobody.
//!
//! CALLS (the optional pairing; a request may be answered by several
//! devices, and the app chooses): `knock` -> `welcome`, `call-offer` ->
//! `call-answer`, `summary` -> `have`, `want` -> `fetched`, `room-ask` ->
//! `room-answer`.

use crate::wire::{
    Ack, Call, CallAnswer, CallBind, CallOffer, Fetched, Have, Knock, Message, Part, Proof,
    RoomAnswer, RoomAsk, RoomLine, RoomNote, RoomRefused, Sealed, SignedHello, StateEntries,
    Summary, Typing, Want, Welcome, WireError, MAX_FRAME, MAX_PART_BYTES, MAX_ROOM_ANSWER,
    MAX_ROOM_ASK, MAX_ROOM_LINE, MAX_ROOM_NOTE, MAX_ROOM_REFUSED, MAX_SDP, MAX_SEALED,
};
pub use psibase_client_plugin::message::{MessageError, MessageSchema, Messages};

psibase_client_plugin::messages! {
    // THE VERSION IS 3 FOR 24 TYPES, AND WAS 3 FOR 23: `room-refused`
    // was added under the number that stood. A new version adds, and a
    // receiver refuses a type's name that it does not know. So the
    // number is right ONLY WHILE NO BUILD WITH THE 23 RUNS ANYWHERE: a
    // device of such a build would refuse `room-refused` as an unknown
    // name, and go on waiting for the answer. Where one is installed on
    // any chain, the number is 4.
    /// A message of Chat's, as any carrier has it.
    pub enum ChatWire: app = "chat", version = 3 {
        sealed Mail("mail") => Sealed, max = MAX_SEALED;
        sealed Intro("intro") => Sealed, max = MAX_SEALED;
        clear Knock("knock") => Knock, max = 128;
        clear Welcome("welcome") => Welcome, max = 128;
        clear RoomLine("room-line") => RoomLine, max = MAX_ROOM_LINE;
        clear Hello("hello") => SignedHello, max = 192;
        clear Proof("proof") => Proof, max = 64;
        clear Part("part") => Part, max = MAX_PART_BYTES + 64;
        clear Typing("typing") => Typing, max = 32;
        clear Ack("ack") => Ack, max = MAX_FRAME;
        clear Call("call") => Call, max = 64;
        clear CallOffer("call-offer") => CallOffer, max = MAX_SDP + 64;
        clear CallAnswer("call-answer") => CallAnswer, max = MAX_SDP + 64;
        clear CallBind("call-bind") => CallBind, max = 160;
        clear Summary("summary") => Summary, max = 64;
        clear Have("have") => Have, max = MAX_FRAME;
        clear Want("want") => Want, max = MAX_FRAME;
        clear Fetched("fetched") => Fetched, max = 64;
        clear State("state") => StateEntries, max = MAX_FRAME;
        // Append a sealed type without changing the original envelope
        // indices. No call signal is ever sent using legacy clear frames.
        sealed Media("call-signal") => Sealed, max = MAX_FRAME - 64;
        // Version 3: a public room's note, and the ask for a room's
        // earlier messages with its answer.
        clear RoomNote("room-note") => RoomNote, max = MAX_ROOM_NOTE;
        clear RoomAsk("room-ask") => RoomAsk, max = MAX_ROOM_ASK;
        clear RoomAnswer("room-answer") => RoomAnswer, max = MAX_ROOM_ANSWER;
        // The word in the place of an answer: no more for now.
        clear RoomRefused("room-refused") => RoomRefused, max = MAX_ROOM_REFUSED;
    }
    inside {
        // What a `mail` opens to: `Message.body` says which (a text, a
        // reaction, a receipt, a group's operations, a group's picture, a
        // missed call, own-device state).
        "message" in "mail" => Message;
        // What an `intro` opens to: a `Message` whose body is `Intro`.
        "introduction" in "intro" => Message;
        "media-signal" in "call-signal" => Message;
    }
    calls {
        "knock": "knock" => "welcome";
        "call": "call-offer" => "call-answer";
        "sync": "summary" => "have";
        "fetch": "want" => "fetched";
        "earlier": "room-ask" => "room-answer";
    }
}

/// What takes an envelope from one end to the other.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Carrier {
    /// The chain's mailbox (`chat::send`): kept for a reader who is away.
    Mailbox,
    /// A signalling event of the chain (`chat::signal`).
    Signal,
    /// The peer introducer, through the dock (`dock.peer`).
    Peer,
    /// A direct channel, after its handshake verified.
    Channel,
    /// A direct channel before that: only the handshake.
    Handshake,
    /// What a verified channel's `part`s were put together to: mail only,
    /// as large as a `Sealed` may be.
    Parts,
    /// A public room, between two devices of it: its lines and the notes
    /// on them as each device hands them on, and one device's ask of the
    /// other for earlier messages with the answer, or the word that no
    /// answer is given for now.
    Room,
}

impl Carrier {
    /// Whether a message of this type may come by this carrier. THE ONE
    /// PLACE that says which clear type rides where: what is not sealed and
    /// not signed goes only where the channel itself is verified.
    pub fn takes(self, message: &ChatWire) -> bool {
        use ChatWire::*;
        match self {
            Carrier::Mailbox | Carrier::Parts => matches!(message, Mail(_)),
            Carrier::Signal => matches!(message, Intro(_) | Part(_)),
            // (A `part` here is a piece of an `intro` that is larger than the introducer passes at once: what the
            // pieces make is opened as an `intro`, sealed and signed, or it is nothing.)
            Carrier::Peer => matches!(message, Intro(_) | Knock(_) | Welcome(_) | Part(_) | Media(_)),
            Carrier::Handshake => matches!(message, Hello(_) | Proof(_)),
            Carrier::Channel => !matches!(
                message,
                Knock(_)
                    | Welcome(_)
                    | RoomLine(_)
                    | RoomNote(_)
                    | RoomAsk(_)
                    | RoomAnswer(_)
                    | RoomRefused(_)
                    | Intro(_)
            ),
            Carrier::Room => matches!(
                message,
                RoomLine(_) | RoomNote(_) | RoomAsk(_) | RoomAnswer(_) | RoomRefused(_)
            ),
        }
    }

    /// The most bytes of an envelope on this carrier.
    pub fn max(self) -> usize {
        match self {
            Carrier::Mailbox => crate::wire::MAX_MAILBOX,
            Carrier::Signal => crate::wire::MAX_SIGNAL,
            Carrier::Peer => crate::wire::MAX_PEER,
            Carrier::Channel | Carrier::Handshake => MAX_FRAME,
            Carrier::Parts => MAX_SEALED + 64,
            // (An answer with earlier messages fills a frame. A line and a
            // note keep their own bounds: the envelope's reader refuses a
            // body over its type's.)
            Carrier::Room => MAX_FRAME,
        }
    }

    /// Whether this carrier keeps `message` for later: a call's half never
    /// goes there. The mailbox keeps all it takes. Of a room, every device
    /// keeps the lines and the notes; an ask for earlier messages and its
    /// answer are a call between two devices, and neither keeps them, nor
    /// the word that is sent in an answer's place.
    pub fn stores(self, message: &ChatWire) -> bool {
        use ChatWire::{RoomAnswer, RoomAsk, RoomRefused};
        match self {
            Carrier::Mailbox => true,
            Carrier::Room => !matches!(message, RoomAsk(_) | RoomAnswer(_) | RoomRefused(_)),
            _ => false,
        }
    }
}

/// Why an envelope was not taken.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refused {
    /// More bytes than the carrier takes.
    TooLarge,
    /// Not an envelope of Chat's schema ([`MessageError`] says what).
    Message(MessageError),
    /// A type that does not come by this carrier.
    WrongCarrier(&'static str),
    /// By a room's carrier, and not the bytes that its record packs to:
    /// members were added at an end, or it is another form of the same
    /// record.
    NotAsPacked,
}

/// The bytes the app's site serves at `/message-schema`.
pub fn published() -> Vec<u8> {
    ChatWire::published()
}

/// The envelope of a message.
pub fn pack(message: &ChatWire) -> Result<Vec<u8>, WireError> {
    message.pack().map_err(|error| match error {
        MessageError::TooLarge(_) => WireError::TooLarge,
        _ => WireError::Malformed,
    })
}

/// Opens an envelope that came by `carrier`: its size, its header against
/// the schema (this app's, a type that exists, sealed exactly where
/// declared), that the type comes by this carrier, and (where the carrier
/// keeps things) that it is no call's half. Nothing of a refused one is
/// returned. The call's id, if it is one half of a call.
pub fn open(carrier: Carrier, bytes: &[u8]) -> Result<(ChatWire, Option<u64>), Refused> {
    if bytes.len() > carrier.max() {
        return Err(Refused::TooLarge);
    }
    let (message, id) = ChatWire::open_with_id(bytes).map_err(Refused::Message)?;
    if !carrier.takes(&message) {
        return Err(Refused::WrongCarrier(message.name()));
    }
    if id.is_some() && carrier.stores(&message) {
        return Err(Refused::Message(MessageError::NotACall(
            message.name().to_string(),
        )));
    }
    // A ROOM'S RECORDS HAVE ONE FORM ON THE WIRE. The reader takes a
    // record with members added at its end and drops them, so one signed
    // line could come in many forms, each with the same id and a good
    // signature. What a room's carrier brings is, byte for byte, the
    // envelope that its record packs to, or it is refused: nothing that
    // keeps, counts or passes on bytes as they came is handed padding.
    if carrier == Carrier::Room {
        let again = match id {
            Some(id) => message.pack_call(id),
            None => message.pack(),
        };
        if again.ok().as_deref() != Some(bytes) {
            return Err(Refused::NotAsPacked);
        }
    }
    Ok((message, id))
}

/// What the envelope adds to a `mail`'s `Sealed`.
pub fn mail_overhead() -> usize {
    psibase_client_plugin::message::overhead(ChatWire::APP, "mail")
}

//! Call control on authenticated Supervisor links. The page negotiates a
//! separate media connection. Both devices sign its actual DTLS fingerprints
//! before the UI can enable a microphone or camera.
use crate::{
    conv_row,
    engine::{emit, hex, id_of, identity, name, with},
    rand,
};
use chat_client_api::CallPeer;
use chat_core::{
    hello,
    schema::{self, Carrier, ChatWire},
    wire::{Account, Call, CallAnswer, CallOffer, CallSdp, CallWhat, Ring},
    Id,
};
use psibase_client_plugin::{Error, Result};
use std::cell::RefCell;

thread_local! { static CURRENT: RefCell<Option<Session>> = const {RefCell::new(None)}; }
pub fn clear() {
    CURRENT.with(|c| *c.borrow_mut() = None)
}
#[derive(PartialEq, Clone, Copy)]
enum Phase {
    Incoming,
    Outgoing,
    Connecting,
    Active,
}
struct Session {
    call: Id,
    conv: Id,
    peer: Account,
    incoming: bool,
    instance: String,
    video: bool,
    phase: Phase,
    local: Option<([u8; 32], [u8; 32])>,
    remote: Option<chat_core::wire::CallBind>,
}
fn unavailable() -> Error {
    Error::new("No matching active call")
}
impl Session {
    fn announce(&self, end: Option<&str>) {
        let verified = end.is_none() && self.phase == Phase::Active;
        let state = if end.is_some() {
            "ended"
        } else {
            match self.phase {
                Phase::Incoming => "ringing-in",
                Phase::Outgoing => "ringing-out",
                Phase::Connecting => "connecting",
                Phase::Active => "active",
            }
        };
        let from = if self.incoming {
            self.peer
        } else {
            with(|core| core.me)
        };
        emit().call(
            hex(&self.call),
            hex(&self.conv),
            name(from),
            self.video,
            state.into(),
            end.unwrap_or("").into(),
            verified,
            vec![CallPeer {
                account: name(self.peer),
                cid: self.instance.clone(),
                verified,
            }],
        );
    }
    fn send(&self, kind: &str, wire: ChatWire) -> Result<()> {
        let bytes = schema::pack(&wire).map_err(|_| Error::new("Invalid call control"))?;
        emit().call_send(
            name(self.peer),
            self.instance.clone(),
            kind.into(),
            hex(&self.call),
            bytes,
        );
        Ok(())
    }
    fn control(&self, kind: &str, what: CallWhat) -> Result<()> {
        self.send(
            kind,
            ChatWire::Call(Call {
                call: self.call,
                what,
            }),
        )
    }
    fn verify(&mut self) -> Result<()> {
        let (Some((local, remote)), Some(bind)) = (self.local, &self.remote) else {
            return Ok(());
        };
        let peer = with(|core| core.pin(self.peer)).ok_or_else(unavailable)?;
        hello::verify_call_bind(bind, &peer, &self.call, &local, &remote)
            .map_err(|_| Error::new("Call identity or media binding mismatch"))?;
        self.phase = Phase::Active;
        self.announce(None);
        Ok(())
    }
}

fn validate(conv: &str) -> Result<(Id, Account)> {
    identity()?;
    let (id, row) = conv_row(conv)?;
    if row.request
        || row.safety
        || row.group
        || with(|c| row.peer == c.me || c.pin(row.peer).is_none() || !c.published())
    {
        return Err(Error::new(
            "Choose a direct conversation with a published Chat key",
        ));
    }
    Ok((id, row.peer))
}
pub fn start(conv: &str, video: bool) -> Result<String> {
    let (conv, peer) = validate(conv)?;
    CURRENT.with(|cell| {
        let mut state = cell.borrow_mut();
        if state.is_some() {
            return Err(Error::new("End the current call first"));
        }
        let s = Session {
            call: rand::bytes()?,
            conv,
            peer,
            incoming: false,
            instance: String::new(),
            video,
            phase: Phase::Outgoing,
            local: None,
            remote: None,
        };
        let token = hex(&s.call);
        s.announce(None);
        s.control("invite", CallWhat::Ring(Ring { conv, video }))?;
        *state = Some(s);
        Ok(token)
    })
}
pub fn respond(token: &str, what: CallWhat) -> Result<()> {
    let call = id_of(token)?;
    CURRENT.with(|cell| {
        let mut state = cell.borrow_mut();
        let s = state
            .as_mut()
            .filter(|s| s.call == call)
            .ok_or_else(unavailable)?;
        match what {
            CallWhat::Accept if s.phase == Phase::Incoming => {
                s.phase = Phase::Connecting;
                s.announce(None);
                s.control("accept", what)
            }
            CallWhat::Decline if s.phase == Phase::Incoming => {
                s.control("decline", what)?;
                s.announce(Some("Declined"));
                *state = None;
                Ok(())
            }
            CallWhat::Hangup => {
                s.control("cancel", what)?;
                s.announce(Some(""));
                *state = None;
                Ok(())
            }
            _ => Err(unavailable()),
        }
    })
}
pub fn input(from: Account, instance: String, kind: &str, token: &str, data: &[u8]) -> Result<()> {
    if instance.len() != 16 || !instance.bytes().all(|x| x.is_ascii_hexdigit()) {
        return Err(unavailable());
    }
    let packet = if data.is_empty() && matches!(kind, "decline" | "cancel") {
        ChatWire::Call(Call {
            call: id_of(token)?,
            what: if kind == "decline" {
                CallWhat::Decline
            } else {
                CallWhat::Hangup
            },
        })
    } else {
        let (w, None) = schema::open(Carrier::Channel, data).map_err(|_| unavailable())? else {
            return Err(unavailable());
        };
        w
    };
    CURRENT.with(|cell| {
        let mut current = cell.borrow_mut();
        if let ChatWire::Call(Call {
            call,
            what: CallWhat::Ring(ring),
        }) = &packet
        {
            if kind != "invite" || id_of(token)? != *call || validate(&hex(&ring.conv))?.1 != from {
                return Err(unavailable());
            }
            let s = Session {
                call: *call,
                conv: ring.conv,
                peer: from,
                instance,
                video: ring.video,
                incoming: true,
                phase: Phase::Incoming,
                local: None,
                remote: None,
            };
            if current.is_some() {
                return s.control("decline", CallWhat::Busy);
            }
            s.announce(None);
            *current = Some(s);
            return Ok(());
        }
        let s = current
            .as_mut()
            .filter(|s| s.peer == from && (s.instance.is_empty() || s.instance == instance))
            .ok_or_else(unavailable)?;
        if kind != "signal" && id_of(token)? != s.call {
            return Err(unavailable());
        }
        let progress = s.phase == Phase::Connecting && kind == "signal";
        match packet {
            ChatWire::Call(Call { call, what }) if call == s.call => match (kind, what) {
                ("accept", CallWhat::Accept) if s.phase == Phase::Outgoing => {
                    s.instance = instance;
                    s.phase = Phase::Connecting;
                    s.announce(None);
                    emit().call_sdp(
                        hex(&call),
                        s.instance.clone(),
                        "start".into(),
                        String::new(),
                    );
                }
                ("cancel", CallWhat::Hangup) | ("decline", CallWhat::Decline | CallWhat::Busy) => {
                    if kind == "decline" && s.phase != Phase::Outgoing {
                        return Err(unavailable());
                    }
                    s.announce(Some(if kind == "decline" { "Declined" } else { "" }));
                    *current = None;
                }
                _ => return Err(unavailable()),
            },
            ChatWire::CallOffer(o)
                if progress
                    && s.incoming
                    && s.call == o.call
                    && s.conv == o.conv
                    && s.video == o.offer.video =>
            {
                emit().call_sdp(hex(&s.call), instance, "offer".into(), o.offer.sdp);
            }
            ChatWire::CallAnswer(a)
                if progress && !s.incoming && s.call == a.call && s.video == a.answer.video =>
            {
                emit().call_sdp(hex(&s.call), instance, "answer".into(), a.answer.sdp);
            }
            ChatWire::CallBind(b) if progress && b.call == s.call && s.remote.is_none() => {
                s.remote = Some(b);
                if s.verify().is_err() {
                    s.announce(Some("Media verification failed"));
                    *current = None;
                }
            }
            _ => return Err(unavailable()),
        }
        Ok(())
    })
}
pub fn sdp(
    token: &str,
    instance: &str,
    kind: &str,
    sdp: String,
    fp_local: Vec<u8>,
    fp_remote: Vec<u8>,
) -> Result<()> {
    let call = id_of(token)?;
    let identity = identity()?;
    CURRENT.with(|cell| {
        let mut state = cell.borrow_mut();
        let s = state
            .as_mut()
            .filter(|s| s.call == call && s.instance == instance && s.phase == Phase::Connecting)
            .ok_or_else(unavailable)?;
        let desc = CallSdp {
            video: s.video,
            sdp,
        };
        match kind {
            "offer" if !s.incoming => s.send(
                "signal",
                ChatWire::CallOffer(CallOffer {
                    call,
                    conv: s.conv,
                    offer: desc,
                }),
            ),
            "answer" if s.incoming => s.send(
                "signal",
                ChatWire::CallAnswer(CallAnswer { call, answer: desc }),
            ),
            "bind" if s.local.is_none() => {
                let local = fp_local.try_into().map_err(|_| unavailable())?;
                let remote = fp_remote.try_into().map_err(|_| unavailable())?;
                let (me, version) = with(|c| (c.me, c.my_version()));
                let bind = hello::make_call_bind(&identity, me, version, call, local, remote);
                s.local = Some((local, remote));
                s.send("signal", ChatWire::CallBind(bind))?;
                s.verify()
            }
            _ => Err(unavailable()),
        }
    })
}

//! Chat's message schema (`chat_core::schema`): every declared type goes
//! round through the envelope, the published document is the file the site
//! serves and says what the Rust types say, what is refused, which type
//! rides which carrier, and the clear signed messages (`chat_core::clear`).

use super::common;
use chat_core::clear::{
    make_knock, make_room_line, make_welcome, verify_knock, verify_room_line, verify_welcome,
    ClearError, KNOCK_WINDOW_MS,
};
use chat_core::hello::make_hello;
use chat_core::schema::{self, Carrier, ChatWire, MessageError, MessageSchema, Messages, Refused};
use chat_core::seal::seal;
use chat_core::wire::*;
use common::*;
use psibase_client_plugin::message::{describe, describe_inside, open_envelope, MessageEnvelope};

const ID: [u8; 16] = [7; 16];

fn sealed(body: Body) -> Sealed {
    let alice = who(1);
    let message = Message {
        id: ID,
        conv: ID,
        sent_ms: 5,
        body,
    };
    seal(
        &alice.id,
        alice.account,
        1,
        &[alice.pin()],
        &message,
        &rnd(1),
    )
    .unwrap()
}

fn intro() -> Body {
    Body::Intro(Intro {
        from_device: ID,
        to_device: None,
        cid: [1; 8],
        what: IntroWhat::Hello,
    })
}

/// One of every type an envelope may name, BY ITS NAME: a type added to the
/// schema with no line here fails `every_declared_type_goes_round`.
fn sample(name: &str) -> Option<ChatWire> {
    let alice = who(1);
    let knock = make_knock(&alice.id, alice.account, 1, who(2).account, 1000, [3; 16]);
    Some(match name {
        "mail" => ChatWire::Mail(sealed(Body::Text(Text {
            text: "hello".into(),
            reply_to: None,
            attachments: vec![],
        }))),
        "intro" => ChatWire::Intro(sealed(intro())),
        "knock" => ChatWire::Knock(knock),
        "welcome" => ChatWire::Welcome(make_welcome(&who(2).id, who(2).account, 1, &knock, 2000)),
        "room-line" => ChatWire::RoomLine(
            make_room_line(
                &alice.id,
                "lobby",
                ID,
                alice.account,
                1,
                1000,
                "good morning",
                Some([9; 16]),
            )
            .unwrap(),
        ),
        "hello" => ChatWire::Hello(make_hello(
            &alice.id,
            alice.account,
            1,
            ID,
            [1; 32],
            [2; 32],
            [3; 32],
        )),
        "proof" => ChatWire::Proof(Proof { sig: [4; 64] }),
        "part" => ChatWire::Part(Part {
            id: ID,
            index: 1,
            count: 2,
            bytes: vec![1, 2, 3],
        }),
        "typing" => ChatWire::Typing(Typing { conv: ID, on: true }),
        "ack" => ChatWire::Ack(Ack { ids: vec![ID] }),
        "call" => ChatWire::Call(Call {
            call: ID,
            what: CallWhat::Ring(Ring {
                conv: ID,
                video: true,
            }),
        }),
        "call-offer" => ChatWire::CallOffer(CallOffer {
            call: ID,
            conv: ID,
            offer: CallSdp {
                video: true,
                sdp: "v=0".into(),
            },
        }),
        "call-answer" => ChatWire::CallAnswer(CallAnswer {
            call: ID,
            answer: CallSdp {
                video: false,
                sdp: "v=0".into(),
            },
        }),
        "call-bind" => ChatWire::CallBind(CallBind {
            call: ID,
            fp_local: [1; 32],
            fp_remote: [2; 32],
            sig: [3; 64],
        }),
        _ => return None,
    })
}

/// What each sealed type opens to, by the inner type's name.
fn inside(name: &str) -> Option<Message> {
    let body = match name {
        "message" => Body::Group(GroupOps {
            ops: vec![SignedOp::default()],
        }),
        "introduction" => intro(),
        _ => return None,
    };
    Some(Message {
        id: ID,
        conv: ID,
        sent_ms: 5,
        body,
    })
}

const SEALED: [&str; 2] = ["mail", "intro"];

#[test]
fn every_declared_type_goes_round() {
    let schema = ChatWire::schema();
    assert_eq!((schema.app.as_str(), schema.version), ("chat", 1));
    let published: MessageSchema = psio::from_pssz(&schema::published()).unwrap();
    let mut wire = 0;
    for of in &schema.messages {
        if !of.inside.is_empty() {
            // An inner type: never named by an envelope; decoded, by the published schema, once its sealed type is opened.
            let plain = inside(&of.name).unwrap_or_else(|| {
                panic!(
                    "no sample of the inner type \"{}\": add one to this test",
                    of.name
                )
            });
            assert!(
                SEALED.contains(&of.inside.as_str()),
                "{} is inside a type that is not sealed",
                of.name
            );
            let (name, json) =
                describe_inside(&published, &of.inside, &psio::to_pssz(&plain)).unwrap();
            assert_eq!(name, of.name);
            assert_eq!(psio::from_json::<Message>(&json).unwrap(), plain, "{json}");
            assert!(matches!(
                ChatWire::wrap(&of.name, psio::to_pssz(&plain), None),
                Err(MessageError::UnknownType(_))
            ));
            continue;
        }
        wire += 1;
        let message = sample(&of.name).unwrap_or_else(|| {
            panic!(
                "no sample of the type \"{}\": add one to this test",
                of.name
            )
        });
        assert_eq!(message.name(), of.name);
        // CLEAR OR SEALED is what the schema says, and only these two are sealed.
        assert_eq!(of.sealed, SEALED.contains(&of.name.as_str()), "{}", of.name);
        let packed = schema::pack(&message).unwrap();
        assert_eq!(ChatWire::open(&packed), Ok(message.clone()), "{}", of.name);
        let header = open_envelope(&packed).unwrap();
        assert_eq!(
            (
                header.app.as_str(),
                header.r#type.as_str(),
                header.version,
                header.sealed,
                header.id
            ),
            ("chat", of.name.as_str(), 1, of.sealed, None)
        );
        // The flag turned: refused, each way.
        let turned = psio::to_pssz(&MessageEnvelope {
            sealed: !header.sealed,
            ..header.clone()
        });
        let expected = if of.sealed {
            MessageError::SealedSentClear(of.name.clone())
        } else {
            MessageError::ClearClaimsSealed(of.name.clone())
        };
        assert_eq!(ChatWire::open(&turned), Err(expected), "{}", of.name);
        // Under another app's label: refused.
        assert_eq!(
            ChatWire::open(&psio::to_pssz(&MessageEnvelope {
                app: "forum".into(),
                ..header.clone()
            })),
            Err(MessageError::WrongApp)
        );
        // A READER WITH ONLY THE PUBLISHED SCHEMA decodes it (a terminal, a developer's tool).
        let said = describe(&published, &packed).unwrap();
        assert_eq!(
            (said.r#type.as_str(), said.sealed),
            (of.name.as_str(), of.sealed)
        );
        assert!(said.json.starts_with('{'), "{}: {}", of.name, said.json);
    }
    assert_eq!(wire, 14, "the types an envelope may name");
    assert_eq!(schema.messages.len(), 16);
}

#[test]
fn the_published_schema_is_the_file_the_site_serves() {
    let now = schema::published();
    // The browser runner checks the file from the active editor checkout.
    #[cfg(target_arch = "wasm32")]
    {
        extern "C" {
            fn matches_site_schema(ptr: *const u8, len: usize) -> i32;
        }
        assert_eq!(unsafe { matches_site_schema(now.as_ptr(), now.len()) }, 1);
    }
    #[cfg(not(target_arch = "wasm32"))]
    assert_eq!(
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../site-settings/message-schema"
        ))
        .as_slice(),
        now
    );
    // And it says what the Rust types say.
    let published: MessageSchema = psio::from_pssz(&now).unwrap();
    assert_eq!(published, ChatWire::schema());
    let names: Vec<String> = published
        .messages
        .iter()
        .map(|of| {
            format!(
                "{}{}{}",
                of.name,
                if of.sealed { " sealed" } else { " clear" },
                if of.inside.is_empty() {
                    String::new()
                } else {
                    format!(" in {}", of.inside)
                }
            )
        })
        .collect();
    assert_eq!(
        names,
        [
            "mail sealed",
            "intro sealed",
            "knock clear",
            "welcome clear",
            "room-line clear",
            "hello clear",
            "proof clear",
            "part clear",
            "typing clear",
            "ack clear",
            "call clear",
            "call-offer clear",
            "call-answer clear",
            "call-bind clear",
            "message clear in mail",
            "introduction clear in intro",
        ]
    );
    let calls: Vec<String> = published
        .calls
        .iter()
        .map(|call| format!("{}: {} -> {}", call.name, call.request, call.reply))
        .collect();
    assert_eq!(
        calls,
        ["knock: knock -> welcome", "call: call-offer -> call-answer",]
    );
    println!("SIZE the published schema: {} bytes", now.len());
}

#[test]
fn an_unknown_type_and_a_bare_sealed_are_refused() {
    let mail = sealed(Body::Text(Text {
        text: "x".into(),
        reply_to: None,
        attachments: vec![],
    }));
    let body = psio::to_pssz(&mail);
    let envelope = |name: &str, sealed: bool, version: u32| {
        psio::to_pssz(&MessageEnvelope {
            app: "chat".into(),
            r#type: name.into(),
            version,
            sealed,
            body: body.clone(),
            id: None,
        })
    };
    assert_eq!(
        schema::open(Carrier::Mailbox, &envelope("letter", true, 1)),
        Err(Refused::Message(MessageError::UnknownType("letter".into())))
    );
    // A type of a LATER version that this build does not know: refused; one it knows, from a later version: read.
    assert_eq!(
        schema::open(Carrier::Mailbox, &envelope("letter", true, 2)),
        Err(Refused::Message(MessageError::UnknownType("letter".into())))
    );
    assert!(schema::open(Carrier::Mailbox, &envelope("mail", true, 2)).is_ok());
    // An inner type's name is no type of the wire.
    assert_eq!(
        schema::open(Carrier::Mailbox, &envelope("message", false, 1)),
        Err(Refused::Message(MessageError::UnknownType(
            "message".into()
        )))
    );
    // SEALED SENT CLEAR.
    assert_eq!(
        schema::open(Carrier::Mailbox, &envelope("mail", false, 1)),
        Err(Refused::Message(MessageError::SealedSentClear(
            "mail".into()
        )))
    );
    // NO LEGACY: what the mailbox carried before (a bare packed `Sealed`) is not an envelope.
    assert!(matches!(
        schema::open(Carrier::Mailbox, &body),
        Err(Refused::Message(MessageError::BadEnvelope))
    ));
    // A clear type that claims to be sealed.
    let knock = psio::to_pssz(&make_knock(&who(1).id, 1001, 1, 1002, 0, [0; 16]));
    let claims = psio::to_pssz(&MessageEnvelope {
        app: "chat".into(),
        r#type: "knock".into(),
        version: 1,
        sealed: true,
        body: knock,
        id: None,
    });
    assert_eq!(
        schema::open(Carrier::Peer, &claims),
        Err(Refused::Message(MessageError::ClearClaimsSealed(
            "knock".into()
        )))
    );
    // Over the carrier's size: before anything is read.
    assert_eq!(
        schema::open(Carrier::Mailbox, &vec![0; MAX_MAILBOX + 1]),
        Err(Refused::TooLarge)
    );
}

#[test]
fn each_type_rides_only_the_carriers_that_protect_it() {
    let all: Vec<ChatWire> = ChatWire::schema()
        .messages
        .iter()
        .filter(|of| of.inside.is_empty())
        .map(|of| sample(&of.name).unwrap())
        .collect();
    let taken = |carrier: Carrier| -> Vec<&'static str> {
        all.iter()
            .filter(|message| schema::open(carrier, &schema::pack(message).unwrap()).is_ok())
            .map(|message| message.name())
            .collect()
    };
    // The chain's mailbox keeps SEALED mail and nothing else: no clear type, not even a knock.
    assert_eq!(taken(Carrier::Mailbox), ["mail"]);
    // Through the dock (the node passes it and could read it): what is sealed, and what is clear, signed and without content.
    // (And a `part`: a piece of an `intro` larger than the introducer passes at once. Its bytes are sealed.)
    assert_eq!(taken(Carrier::Peer), ["intro", "knock", "welcome", "part"]);
    assert_eq!(taken(Carrier::Signal), ["intro", "part"]);
    assert_eq!(taken(Carrier::Handshake), ["hello", "proof"]);
    assert_eq!(taken(Carrier::Room), ["room-line"]);
    // What is clear and unsigned rides only a verified channel.
    for name in ["typing", "ack", "call", "call-offer", "call-answer"] {
        assert!(taken(Carrier::Channel).contains(&name), "{name}");
        for carrier in [
            Carrier::Mailbox,
            Carrier::Peer,
            Carrier::Signal,
            Carrier::Handshake,
            Carrier::Room,
        ] {
            assert!(!taken(carrier).contains(&name), "{name} by {carrier:?}");
        }
    }
    assert_eq!(
        schema::open(
            Carrier::Peer,
            &schema::pack(&sample("typing").unwrap()).unwrap()
        ),
        Err(Refused::WrongCarrier("typing"))
    );
}

#[test]
fn a_call_is_never_taken_from_the_mailbox() {
    // (No type the mailbox takes is a call's half; and were one declared so, the carrier refuses an id.)
    let mail = sample("mail").unwrap();
    assert_eq!(
        mail.pack_call(1),
        Err(MessageError::NotACall("mail".into()))
    );
    let ChatWire::Mail(inner) = mail else {
        panic!()
    };
    let forged = psio::to_pssz(&MessageEnvelope {
        app: "chat".into(),
        r#type: "mail".into(),
        version: 1,
        sealed: true,
        body: psio::to_pssz(&inner),
        id: Some(1),
    });
    assert_eq!(
        schema::open(Carrier::Mailbox, &forged),
        Err(Refused::Message(MessageError::NotACall("mail".into())))
    );
    // A room's log keeps things too: a line with a call's id is refused there.
    assert!(
        Carrier::Mailbox.stores()
            && Carrier::Room.stores()
            && !Carrier::Peer.stores()
            && !Carrier::Channel.stores()
    );
    // On a live carrier a request has its id.
    let knock = sample("knock").unwrap();
    let request = knock.pack_call(9).unwrap();
    assert_eq!(schema::open(Carrier::Peer, &request), Ok((knock, Some(9))));
    assert_eq!(
        psibase_client_plugin::message_calls::mailable(&request),
        Err(MessageError::NotACall("knock".into()))
    );
}

#[test]
fn a_knock_says_who_and_nothing_else_and_is_its_senders() {
    let (alice, bob, carol) = (who(1), who(2), who(3));
    let knock = make_knock(&alice.id, alice.account, 1, bob.account, 10_000, [5; 16]);
    // NO CONTENT: who, to whom, when, a nonce, a signature. 109 bytes of fixed fields.
    assert_eq!(psio::to_pssz(&knock).len(), 8 + 4 + 8 + 8 + 16 + 64);
    assert_eq!(
        verify_knock(&knock, alice.account, bob.account, &alice.pin(), 10_500),
        Ok(())
    );
    // Not for carol; not from the account the carrier names; not under another key or version; not changed; not old.
    assert_eq!(
        verify_knock(&knock, alice.account, carol.account, &alice.pin(), 10_500),
        Err(ClearError::NotForMe)
    );
    assert_eq!(
        verify_knock(&knock, carol.account, bob.account, &carol.pin(), 10_500),
        Err(ClearError::WrongSender)
    );
    let mut other = alice.pin();
    other.version = 2;
    assert_eq!(
        verify_knock(&knock, alice.account, bob.account, &other, 10_500),
        Err(ClearError::WrongKeyVersion)
    );
    let mut forged = alice.pin();
    forged.sign = carol.pin().sign;
    assert_eq!(
        verify_knock(&knock, alice.account, bob.account, &forged, 10_500),
        Err(ClearError::BadSignature)
    );
    let mut changed = knock.clone();
    changed.knock.at_ms += 1;
    assert_eq!(
        verify_knock(&changed, alice.account, bob.account, &alice.pin(), 10_500),
        Err(ClearError::BadSignature)
    );
    assert_eq!(
        verify_knock(
            &knock,
            alice.account,
            bob.account,
            &alice.pin(),
            10_000 + KNOCK_WINDOW_MS + 1
        ),
        Err(ClearError::Stale)
    );

    // The welcome answers THAT knock, from the account knocked at.
    let welcome = make_welcome(&bob.id, bob.account, 1, &knock, 11_000);
    assert_eq!(
        verify_welcome(&welcome, &knock.knock, &bob.pin(), 11_500),
        Ok(())
    );
    let another = make_knock(&alice.id, alice.account, 1, bob.account, 10_000, [6; 16]);
    assert_eq!(
        verify_welcome(&welcome, &another.knock, &bob.pin(), 11_500),
        Err(ClearError::WrongKnock)
    );
    assert_eq!(
        verify_welcome(
            &make_welcome(&carol.id, carol.account, 1, &knock, 11_000),
            &knock.knock,
            &carol.pin(),
            11_500
        ),
        Err(ClearError::WrongSender)
    );
    let mut forged = bob.pin();
    forged.sign = carol.pin().sign;
    assert_eq!(
        verify_welcome(&welcome, &knock.knock, &forged, 11_500),
        Err(ClearError::BadSignature)
    );
}

#[test]
fn a_room_line_is_clear_and_signed_by_its_author_within_its_bounds() {
    let (alice, bob) = (who(1), who(2));
    let line = make_room_line(
        &alice.id,
        "lobby",
        ID,
        alice.account,
        1,
        1000,
        "good morning",
        Some([9; 16]),
    )
    .unwrap();
    assert_eq!(verify_room_line(&line, &alice.pin()), Ok(()));
    // Through the envelope, as a room's log will carry it.
    let packed = schema::pack(&ChatWire::RoomLine(line.clone())).unwrap();
    assert!(!open_envelope(&packed).unwrap().sealed);
    assert_eq!(
        schema::open(Carrier::Room, &packed),
        Ok((ChatWire::RoomLine(line.clone()), None))
    );
    // Anything changed: the text, the room it is said in, its author, what it answers.
    for change in [
        |l: &mut RoomLine| l.line.text.push('!'),
        |l: &mut RoomLine| l.line.room = "other".into(),
        |l: &mut RoomLine| l.line.reply_to = None,
        |l: &mut RoomLine| l.line.at_ms += 1,
        |l: &mut RoomLine| l.line.tick += 1,
        |l: &mut RoomLine| l.line.observed_ms -= 1,
        |l: &mut RoomLine| l.line.parents.push([1; 16]),
        |l: &mut RoomLine| l.line.receipt.push(1),
        |l: &mut RoomLine| l.line.spent_at += 1,
        |l: &mut RoomLine| l.line.id[0] ^= 1,
    ] {
        let mut changed = line.clone();
        change(&mut changed);
        assert_eq!(
            verify_room_line(&changed, &alice.pin()),
            Err(ClearError::BadSignature)
        );
    }
    assert_eq!(
        verify_room_line(&line, &bob.pin()),
        Err(ClearError::WrongSender)
    );
    let mut other = alice.pin();
    other.version = 2;
    assert_eq!(
        verify_room_line(&line, &other),
        Err(ClearError::WrongKeyVersion)
    );
    // Bounds: a room's name is 3 to 32 bytes, a line 1 to MAX_ROOM_TEXT.
    let make = |room: &str, text: &str| {
        make_room_line(&alice.id, room, ID, alice.account, 1, 1, text, None)
    };
    assert!(
        make("abc", "x").is_ok()
            && make(&"r".repeat(MAX_ROOM_NAME), &"x".repeat(MAX_ROOM_TEXT)).is_ok()
    );
    for (room, text) in [
        ("ab", "x".to_string()),
        (&*"r".repeat(MAX_ROOM_NAME + 1), "x".to_string()),
        ("lobby", String::new()),
        ("lobby", "x".repeat(MAX_ROOM_TEXT + 1)),
    ] {
        assert_eq!(
            make(room, &text).err(),
            Some(ClearError::Malformed),
            "{room:?}"
        );
    }
    // One that is over a bound does not unpack, and one made by hand with a short name does not verify.
    let mut long = line.clone();
    long.line.text = "x".repeat(MAX_ROOM_TEXT + 1);
    assert!(psio::try_to_pssz(&long).is_err());
    let mut short = line.clone();
    short.line.room = "ab".into();
    assert_eq!(
        verify_room_line(&short, &alice.pin()),
        Err(ClearError::Malformed)
    );
    assert!(
        schema::pack(&ChatWire::RoomLine(
            make(&"r".repeat(MAX_ROOM_NAME), &"x".repeat(MAX_ROOM_TEXT)).unwrap()
        ))
        .unwrap()
        .len()
            <= Carrier::Room.max()
    );
}

#[test]
fn supervisor_history_is_not_a_chat_channel_protocol() {
    let schema = ChatWire::schema();
    for old in ["summary", "have", "want", "fetched", "state"] {
        assert!(!schema.messages.iter().any(|m| m.name == old));
    }
    for old in ["sync", "fetch"] {
        assert!(!schema.calls.iter().any(|c| c.name == old));
    }
}

#[test]
fn public_image_reference_is_signed_and_bounded() {
    let alice = who(1);
    let mut cid = [0; 36];
    cid[..4].copy_from_slice(&[1, 0x55, 0x12, 0x20]);
    let image = RoomImage {
        cid,
        size: 256 * 1024,
        mime: "image/png".into(),
    };
    let make = |image| {
        chat_core::clear::make_room_post(
            &alice.id,
            "lobby",
            ID,
            alice.account,
            1,
            1000,
            "",
            None,
            Some(image),
        )
    };
    let line = make(image.clone()).unwrap();
    assert_eq!(verify_room_line(&line, &alice.pin()), Ok(()));
    for field in 0..3 {
        let mut changed = line.clone();
        let image = changed.line.image.as_mut().unwrap();
        match field {
            0 => image.cid[35] ^= 1,
            1 => image.size -= 1,
            _ => image.mime = "image/webp".into(),
        }
        assert_eq!(
            verify_room_line(&changed, &alice.pin()),
            Err(ClearError::BadSignature)
        );
    }
    assert!(make(RoomImage {
        size: 256 * 1024 + 1,
        ..image.clone()
    })
    .is_err());
    assert!(make(RoomImage {
        mime: "image/svg+xml".into(),
        ..image
    })
    .is_err());
}

#[test]
fn public_tangle_requires_canonical_parent_order_and_bounded_work() {
    let alice = who(1);
    let mut body = RoomLineSigned {
        room: "sandbox".into(),
        id: ID,
        author: alice.account,
        author_version: 1,
        at_ms: 1200,
        observed_ms: 1100,
        tick: 4,
        text: "x".repeat(MAX_ROOM_TEXT),
        parents: vec![[1; 16], [2; 16]],
        reply_to: Some([8; 16]),
        receipt: vec![3; 192],
        ..Default::default()
    };
    let sign = |b: &RoomLineSigned| chat_core::clear::sign_room_line(&alice.id, b.clone());
    let post = sign(&body).unwrap();
    let bytes = schema::pack(&ChatWire::RoomLine(post.clone())).unwrap();
    assert_eq!(
        schema::open(Carrier::Room, &bytes),
        Ok((ChatWire::RoomLine(post), None))
    );
    for bad in [
        vec![[1; 16]; 2],
        vec![[2; 16], [1; 16]],
        vec![[1; 16], [2; 16], [3; 16]],
    ] {
        body.parents = bad;
        assert!(sign(&body).is_err());
    }
    body.parents.clear();
    body.receipt.push(99);
    assert!(sign(&body).is_err());
    body.receipt.clear();
    body.observed_ms = 1201;
    assert!(sign(&body).is_err());
}

#[test]
fn a_room_reaction_is_a_single_signed_operation_on_one_target() {
    let alice = who(1);
    let mut body = RoomLineSigned {
        room: "garden".into(),
        id: ID,
        author: alice.account,
        author_version: 1,
        observed_ms: 2000,
        at_ms: 2000,
        reply_to: Some([3; 16]),
        reaction: 1,
        ..Default::default()
    };
    let sign = |line: &RoomLineSigned| chat_core::clear::sign_room_line(&alice.id, line.clone());
    for code in 0..=u8::MAX {
        body.reaction = code;
        assert_eq!(sign(&body).is_ok(), matches!(code,1..=6|129..=134));
    }
    body.reaction = 2;
    body.text = " ".into();
    assert!(sign(&body).is_err());
    body.text.clear();
    body.reply_to = None;
    assert!(sign(&body).is_err());
}

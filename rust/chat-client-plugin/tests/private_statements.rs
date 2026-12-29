//! Test the same Chat dispatcher and sealed mail used by the direct channel.
//! Transport authentication alone must not make unsigned content readable.
mod common;

use chat_core::schema::{self, ChatWire};
use chat_core::wire::{Body, Message, Text};
use chat_core::{conv, seal, Identity};
use common::*;

fn identity(user: &str) -> Identity {
    Identity::from_seed(&seed(user).try_into().unwrap(), &vault::CHAIN)
}

#[test]
fn encrypted_content_needs_the_senders_independent_vault_statement() {
    let world = World::new();
    let alice = world.member("alice");
    let bob = world.member("bob");
    let (sender, recipient) = (account("alice"), account("bob"));
    let dm = bob.open_dm("alice");
    for i in 0u8..5 {
        let mut message = Message {
            id: [i + 1; 16],
            conv: conv::dm(sender, recipient),
            sent_ms: 1_700_000_000_000 + u64::from(i),
            body: Body::Text(Text {
                text: format!("test {i}"),
                ..Text::default()
            }),
            statement: None,
        };
        match i {
            0 => {}                                            // no second signature
            1 => vault::sign_private(recipient, &mut message), // different account
            2 => {
                vault::sign_private(sender, &mut message);
                message.sent_ms += 1;
            }
            3 => {
                vault::sign_private(sender, &mut message);
                message.statement.as_mut().unwrap()[4] ^= 1;
            }
            _ => vault::sign_private(sender, &mut message),
        }
        let sealed = seal::seal(
            &identity("alice"),
            sender,
            1,
            &[identity("bob").pinned(recipient, 1)],
            &message,
            &[i + 1; 64],
        )
        .unwrap();
        let bytes = schema::pack(&ChatWire::Mail(sealed)).unwrap();
        world
            .chain(|chain| chain.send(sender, vec![recipient], bytes))
            .unwrap();
    }
    world.settle(&[&alice, &bob]);
    assert_eq!(bob.texts(&dm), ["test 4"]);
    let reply = bob.send(&dm, "Acknowledged");
    world.settle(&[&alice, &bob]);
    assert_eq!(alice.line(&dm, &reply).text, "Acknowledged");
    let bob = world.restart(bob);
    assert_eq!(bob.texts(&dm), ["test 4", "Acknowledged"]);
}

//! Synthetic broker endpoints, backed by the SDK's actual scoped K1 primitives.
//! The fixture seed is deterministic and only applies to these native tests.
#![allow(dead_code)]
use psibase_app_keys as keys;
use psibase_client_plugin::{host::api::args, Envelope};
use psio::{from_pssz, to_pssz};

pub const CHAIN_ID: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
pub const CHAIN: [u8; 32] = [0xaa; 32];
pub const VERSION: u32 = 17;
const CHAT: &str = "chat";
const PRIVATE: &[u8] = b"chat.private-message.v1";

fn number(name: &str) -> u64 {
    psibase::AccountNumber::from_exact(name).unwrap().value
}

pub fn scope(user: &str, app: &str) -> keys::Scope {
    keys::Scope {
        chain_id: CHAIN,
        account: number(user),
        app: number(app),
    }
}

fn root(scope: &keys::Scope) -> keys::Xprv {
    keys::root_private(&[42; 32], &scope.chain_id, scope.account, keys::KIND_SIG).unwrap()
}

pub fn key(scope: &keys::Scope) -> [u8; 33] {
    keys::app_public(&root(scope).public().unwrap(), scope.app).unwrap()
}

pub fn digest(payload: &[u8]) -> [u8; 32] {
    keys::sha256(&to_pssz(&(VERSION, payload.to_vec())))
}

pub fn sign(scope: &keys::Scope, context: &[u8], digest: &[u8; 32]) -> [u8; 64] {
    let secret = keys::app_private(&root(scope), scope.app).unwrap();
    keys::sign_for(&secret, scope, context, digest).unwrap()
}

/// A fixture composed outside the dispatcher still needs a genuine statement.
pub fn sign_private(from: u64, message: &mut chat_core::wire::Message) {
    let scope = keys::Scope {
        account: from,
        app: number(CHAT),
        chain_id: CHAIN,
    };
    let sig = sign(
        &scope,
        PRIVATE,
        &digest(&message.statement_bytes().unwrap()),
    );
    let mut proof = [0u8; 68];
    proof[..4].copy_from_slice(&VERSION.to_le_bytes());
    proof[4..].copy_from_slice(&sig);
    message.statement = Some(proof);
}

pub fn directory(request: &Envelope) -> Vec<u8> {
    assert_eq!(request.to, "contacts");
    match request.method.as_str() {
        "signing_key" => {
            let (user, app): (String, String) = from_pssz(&request.body).unwrap();
            to_pssz(&(VERSION, key(&scope(&user, &app)).to_vec()))
        }
        "verify_app" => {
            let (account, app, version, context, digest, proof): (
                u64,
                u64,
                u32,
                Vec<u8>,
                [u8; 32],
                Vec<u8>,
            ) = from_pssz(&request.body).unwrap();
            let scope = keys::Scope {
                chain_id: CHAIN,
                account,
                app,
            };
            let ok = version == VERSION
                && keys::verify_for(&key(&scope), &scope, &context, &digest, &proof);
            vec![u8::from(ok)]
        }
        method => panic!("Unexpected directory method {method}"),
    }
}

pub fn app_sign(user: &str, request: &Envelope) -> Vec<u8> {
    let args: args::app_sign = from_pssz(&request.body).unwrap();
    let scope = scope(user, CHAT);
    assert_eq!(args.expected, key(&scope));
    let signatures: Vec<_> = args
        .items
        .into_iter()
        .map(|item| {
            assert!(!item.context.is_empty());
            sign(&scope, &item.context, &item.digest.try_into().unwrap()).to_vec()
        })
        .collect();
    to_pssz(&signatures)
}

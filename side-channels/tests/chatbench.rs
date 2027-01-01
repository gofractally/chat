//! Operator-only test fixture. Build in a temporary SDK project with Chat's wire.rs.
//! One POST performs one real meet call. This code is never part of ChatRoomLink.
mod wire;
#[psibase::service(name = "chatbench")]
pub mod service {
    use super::wire::*;
    use psibase::*;
    use psio::{from_pssz, to_pssz};
    fn reply(status: u16, txt: &str) -> Option<HttpReply> {
        Some(HttpReply {
            status,
            contentType: "text/plain".into(),
            body: txt.as_bytes().to_vec(),
            headers: vec![],
        })
    }
    #[action]
    fn serveSys(request: HttpRequest, socket: Option<i32>) -> Option<HttpReply> {
        if get_sender() != account!("x-http")
            || socket.is_none()
            || request.get_header("origin").is_some()
            || request.method != "POST"
            || request.path() != "/poll"
            || request.body.len() != 2
        {
            return reply(403, "denied");
        }
        let Ok(r) = native::call(
            get_service(),
            account!("x-admin"),
            MethodNumber::from("checkAuth"),
            &to_pssz(&(&request, socket)),
            0,
        ) else {
            return reply(403, "denied");
        };
        if !matches!(from_pssz::<Option<HttpReply>>(&r), Ok(None)) {
            return reply(403, "denied");
        }
        let code = u16::from_le_bytes(request.body.try_into().unwrap());
        let n = code & 511;
        let target = match n {
            1..=100 => n + 400,
            401..=500 => n - 400,
            _ => 0,
        };
        let mut send = vec![];
        if target != 0 && code > 511 {
            let other = AccountNumber {
                value: 10000 + target as u64,
            };
            let session = sha256(&target.to_le_bytes()).to_vec();
            let hash = sha256(&to_pssz(&(get_service(), other, "load-test", &session)));
            send.push(Signal {
                peer: u64::from_le_bytes(hash[..8].try_into().unwrap()) | 1,
                attempt: (code >> 9) as u64,
                answer: false,
                description: format!("v=0\r\n{}", "x".repeat(1995)),
            })
        }
        if n == 0 || n > 500 {
            return reply(400, "range");
        }
        let mut key = vec![2u8];
        key.extend(sha256(&n.to_be_bytes()));
        let user = AccountNumber {
            value: 10000 + n as u64,
        };
        let poll = Poll {
            room: "load-test".into(),
            session: sha256(&n.to_le_bytes()).to_vec(),
            key,
            leave: false,
            send,
        };
        let Ok(res) = native::call(
            get_service(),
            account!("roomlink"),
            MethodNumber::from("meet"),
            &to_pssz(&(user, to_pssz(&poll))),
            0,
        ) else {
            return reply(503, "roomlink");
        };
        let bytes = from_pssz::<Vec<u8>>(&res).unwrap();
        let Ok(m) = from_pssz::<Roster>(&bytes) else {
            return reply(503, "invalid");
        };
        reply(200, &format!("[{},{}]", m.members.len(), m.inbox.len()))
    }
}

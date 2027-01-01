//! Binary substreams over a separate carrier. Reuse the signed line, judge and
//! expiry rules unchanged. Never give this demonstration signer an account seed.
//! Only the room host may instantiate this module or access its memory.
use chat_core::{
    clear::{room_line_id, room_line_work_of, sign_room_line},
    keys::hash,
    room::{
        judge_line, line_end, prepare_line_verification, Arrival, Judged, Rate, Reception, Room, Standing, Start, WorkAsked,
    },
    wire::{RoomLine, RoomLineSigned, RoomName},
    work::Work,
    Identity, PinnedKey,
};
use std::{cell::RefCell, fmt::Write};

const SIZE: usize = 4096;
const MAX_BODY: usize = 960;
thread_local! {
    static BUFFER: RefCell<[u8; SIZE]> = const { RefCell::new([0; SIZE]) };
    static KEY: RefCell<Option<Identity>> = const {RefCell::new(None)};
}

struct Read<'a>(&'a [u8]);
impl Read<'_> {
    fn n<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (first, last) = self.0.split_at_checked(N)?;
        self.0 = last;
        first.try_into().ok()
    }
    fn byte(&mut self) -> Option<u8> {
        Some(self.n::<1>()?[0])
    }
    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.n()?))
    }
    fn u64(&mut self) -> Option<u64> {
        Some(u64::from_le_bytes(self.n()?))
    }
}
fn text(b: &[u8]) -> String {
    let mut s = String::with_capacity(b.len() * 2);
    for n in b {
        write!(&mut s, "{n:02x}").unwrap();
    }
    s
}
fn run(input: &[u8]) -> Option<Vec<u8>> {
    let mut r = Read(input);
    let op = r.byte()?;
    if op == 0 {
        let secret = r.n()?;
        if !r.0.is_empty() {
            return None;
        }
        let identity = Identity::from_seed(&secret, b"chat/room-channel/disposable-session/v1");
        let key = identity.public().sign.to_vec();
        KEY.with(|k| k.replace(Some(identity)));
        return Some(key);
    }
    let scope: [u8; 32] = r.n()?;
    let tag = text(&scope);
    let name = RoomName::new(&format!("sc-{}", &tag[..28]))?;
    let author = r.u64()?;
    let author_version = r.u32()?;
    if author == 0 || author_version == 0 {
        return None;
    }
    let now = r.u64()?;
    let ttl = r.u32()?;
    if ttl == 0 {
        return None;
    }
    let effort = u32::from(r.byte()?);
    if effort > 8 {
        return None;
    }
    let start = if effort == 0 {
        None
    } else {
        let start = Start {
            block: r.u32()?,
            id: r.n()?,
            made_ms: r.u64()?,
        };
        if start.block == 0 {
            return None;
        }
        Some(start)
    };
    if op == 1 {
        let first = r.u64()?;
        let tick = u16::from_le_bytes(r.n()?);
        let nonce = r.n()?;
        let count = r.byte()?;
        if count > 2 {
            return None;
        }
        let mut parents = vec![];
        for _ in 0..count {
            parents.push(r.n()?);
        }
        if r.0.is_empty() || r.0.len() > MAX_BODY {
            return None;
        }
        let mut line = RoomLineSigned {
            room: name,
            author,
            author_version,
            nonce,
            parents,
            at_ms: now,
            tick,
            expire: ttl,
            text: tag + &text(&hash(r.0)),
            ..Default::default()
        };
        if let Some(anchor) = start {
            line.work.block = anchor.block;
            let of = room_line_work_of(&line).ok()?;
            // Let the host yield and check revocation between bounded batches.
            let Some(nonce) = Work::new(&anchor.id).find(&of, effort, first, 8) else {
                return Some(vec![0]);
            };
            line.work.nonce = nonce;
        }
        let mut packet = line.work.block.to_le_bytes().to_vec();
        let signed = KEY.with(|k| sign_room_line(k.borrow().as_ref()?, line).ok())?;
        let bytes = psio::to_pssz(&signed);
        packet.extend(u16::try_from(bytes.len()).ok()?.to_le_bytes());
        packet.extend(bytes);
        packet.extend(r.0);
        return Some(packet);
    }
    if !matches!(op, 2 | 3) {
        return None;
    }
    let key = PinnedKey {
        account: author,
        version: author_version,
        enc: [0; 33],
        sign: r.n()?,
    };
    let next_live_ms = r.u64()?;
    let every_ms = r.u64()?;
    let flags = r.byte()?;
    let joined_ms = r.u64()?;
    let wait_ms = r.u64()?;
    let set_ms = r.u64()?;
    let block = r.u32()?;
    let len = u16::from_le_bytes(r.n()?) as usize;
    let (bytes, body) = r.0.split_at_checked(len)?;
    if body.is_empty() || body.len() > MAX_BODY {
        return None;
    }
    let signed: RoomLine = psio::from_pssz(bytes).ok()?;
    let line = &signed.line;
    if line.expire == 0
        || line.expire > ttl
        || line.reaction != 0
        || line.reply_to.is_some()
        || line.image.is_some()
        || line.work.block != block
        || (effort == 0 && (block != 0 || line.work.nonce != 0))
        || psio::to_pssz(&signed) != bytes
        || line.text != tag + &text(&hash(body))
    {
        return None;
    }
    let at = Reception {
        room: Room {
            name: &name,
            admins_only: flags & 8 != 0,
            wait_ms,
            timer: ttl,
            every_ms,
            work: WorkAsked { effort, start },
        },
        key: &key,
        replaced_ms: None,
        set_ms,
        standing: Standing {
            member: flags & 1 != 0,
            removed: flags & 2 != 0,
            rights: if flags & 4 != 0 { 1 } else { 0 },
            joined_ms,
        },
        arrival: if flags & 16 != 0 {
            Arrival::History
        } else {
            Arrival::Live
        },
        now_ms: now,
        seen: false,
        rate: Rate::default(),
        by_right: Rate::default(),
    };
    // The side channel allows one live event per interval, without a burst.
    if flags & 16 == 0 && now < next_live_ms {
        return None;
    }
    let mut out = Vec::new();
    if op == 3 {
        // Op 3 returns a verification request. The host must verify it before
        // using any of the trailing bytes. Op 2 remains the full WASM judge.
        let message = prepare_line_verification(&signed, &at).ok()?;
        out.extend(signed.sig);
        out.extend(u16::try_from(message.len()).ok()?.to_le_bytes());
        out.extend(message);
    } else if !matches!(judge_line(&signed, &at), Judged::Accepted(_)) {
        return None;
    }
    out.extend(room_line_id(line).ok()?);
    out.extend(now.saturating_add(every_ms).to_le_bytes());
    out.extend(line_end(line, ttl)?.to_le_bytes());
    out.extend(line.at_ms.to_le_bytes());
    out.extend(line.tick.to_le_bytes());
    out.push(line.parents.len() as u8);
    for p in &line.parents {
        out.extend(p);
    }
    out.extend(body);
    Some(out)
}
#[no_mangle]
pub extern "C" fn buffer() -> *mut u8 {
    BUFFER.with(|b| b.borrow_mut().as_mut_ptr())
}
#[no_mangle]
pub extern "C" fn execute(n: usize) -> usize {
    BUFFER.with(|b| {
        let mut data = b.borrow_mut();
        let answer = data.get(..n).and_then(run);
        data.fill(0);
        if let Some(out) = answer.filter(|v| v.len() <= SIZE) {
            data[..out.len()].copy_from_slice(&out);
            out.len()
        } else {
            0
        }
    })
}

#[test]
fn signed_bytes_require_scope_membership_and_freshness() {
    let key = run(&[0; 33]).unwrap();
    let mut hdr = vec![1; 32];
    hdr.extend(7u64.to_le_bytes());
    hdr.extend(1u32.to_le_bytes());
    hdr.extend(1000u64.to_le_bytes());
    hdr.extend(15u32.to_le_bytes());
    hdr.push(0);
    let mut make = vec![1];
    make.extend(&hdr);
    make.extend([0; 27]);
    make.extend([0, 34, 255]);
    let frame = run(&make).unwrap();
    let mut check = vec![2];
    check.extend(&hdr);
    check.extend(key);
    check.extend([0; 16]);
    let flag = check.len();
    check.push(1);
    check.extend([0; 16]);
    let set = check.len();
    check.extend([0; 8]);
    check.extend(frame);
    let mut before_key = check.clone();
    before_key[set..set + 8].copy_from_slice(&u64::MAX.to_le_bytes());
    assert!(run(&before_key).is_none());
    assert!(run(&check).unwrap().ends_with(&[0, 34, 255]));
    let mut native = check.clone();
    native[0] = 3;
    let request = run(&native).unwrap();
    let offset = 66 + u16::from_le_bytes(request[64..66].try_into().unwrap()) as usize;
    assert_eq!(&request[offset..], run(&check).unwrap());
    assert!(chat_core::keys::verify_digest(
        &native[58..91].try_into().unwrap(),
        &hash(&request[66..offset]),
        &request[..64].try_into().unwrap(),
    ));
    for (position, value) in [
        (1, 12),
        (33, 8),
        (flag, 3),
        (flag, 0),
        (45, 255),
        (check.len() - 1, 0),
    ] {
        let mut bad = check.clone();
        if position == 45 {
            bad[45..53].copy_from_slice(&16000u64.to_le_bytes());
        } else if position == check.len() - 1 {
            bad[position] ^= 1;
        } else {
            bad[position] = value;
        }
        assert!(run(&bad).is_none());
    }
    for i in 0..check.len() {
        assert!(run(&check[..i]).is_none());
    }
}

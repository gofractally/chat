//! The outer protocols of Chat. These bytes travel outside the signed
//! ChatWire envelope. The existing transport concatenates a fixed PSSZ
//! prefix with the remainder of the packet in several places. Those parts
//! have separate named types so codecs never assume a length or an offset
//! that is absent on the wire. See docs/Transport.md for their order.

use crate::{wire::MAX_FRAME, Id};
use psio::pssz::{
    schema_ir::{Schema, SchemaBuilder},
    BoundedList,
};
use psio::{PsszPack, PsszUnpack, ToPsszSchema};

pub const PAGE: usize = 24;
pub const MAX_LINE: usize = 4096;
pub const MAX_IMAGE: usize = 256 * 1024;
pub const ROOM_CHANNEL: [u8; 8] = *b"ROOM\0\0\0\x01";

pub type ConnectionId = [u8; 8];
pub type RoomIds = BoundedList<Id, PAGE>;
pub type RoomLineBytes = BoundedList<u8, MAX_LINE>;
pub type RoomBatch = BoundedList<RoomLineBytes, PAGE>;
pub type ImageBytes = BoundedList<u8, MAX_IMAGE>;
pub type ChannelData = BoundedList<u8, MAX_FRAME>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PsszPack, PsszUnpack, ToPsszSchema)]
#[repr(u8)]
pub enum RoomKind {
    Hello = 1,
    Welcome = 2,
    Have = 3,
    Want = 4,
    Data = 5,
    Range = 6,
    Index = 7,
    Request = 8,
    Batch = 9,
    Image = 10,
    Block = 11,
    Missing = 12,
    Goodbye = 13,
    Changed = 14,
    Reference = 15,
    Original = 16,
    Unavailable = 17,
    Tips = 18,
}

#[derive(Debug, Clone, PartialEq, Eq, PsszPack, PsszUnpack, ToPsszSchema)]
pub struct RoomFrame {
    pub channel: [u8; 8],
    pub kind: RoomKind,
    #[psio(max = 32)]
    pub room: String,
    #[psio(max = 262160)]
    pub body: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq, PsszPack, PsszUnpack, ToPsszSchema)]
pub struct RoomRange {
    pub before_ms: u64,
    pub before_tick: u16,
    pub before_id: Id,
    pub limit: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, PsszPack, PsszUnpack, ToPsszSchema)]
pub struct RoomHint {
    pub protocol: [u8; 4],
    pub kind: RoomKind,
    pub room_tag: [u8; 8],
    pub id: Id,
}

#[derive(Debug, Clone, PartialEq, Eq, PsszPack, PsszUnpack, ToPsszSchema)]
#[psio(definition_will_not_change)]
pub struct ImageRequest {
    pub id: Id,
    pub hops: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, PsszPack, PsszUnpack, ToPsszSchema)]
#[psio(definition_will_not_change)]
pub struct ChannelReceipt {
    pub cid: ConnectionId,
    pub conv: Id,
    pub id: Id,
}

/// Payloads of Home's local structured-clone operations. The system handles
/// its dock header. The room group identifies a route, never a credential.
#[derive(Debug, Clone, PartialEq, Eq, PsszPack, PsszUnpack, ToPsszSchema)]
pub struct Mention {
    #[psio(max = 24)]
    pub account: String,
    pub group: Id,
}

#[derive(Debug, Clone, PartialEq, Eq, PsszPack, PsszUnpack, ToPsszSchema)]
pub struct MentionClear {
    pub group: Id,
    pub account: Option<psio::pssz::BoundedString<24>>,
}

/// The public /transport-schema.pssz is a standard PSSZ schema. Only a ChatWire
/// message is eligible for the separate /message-schema decoder.
pub fn schema() -> Schema {
    let mut builder = SchemaBuilder::new();
    builder.insert_named::<RoomFrame>("RoomFrame").unwrap();
    builder.insert_named::<RoomKind>("RoomKind").unwrap();
    builder.insert_named::<RoomHint>("RoomHint").unwrap();
    builder.insert_named::<RoomRange>("RoomRange").unwrap();
    builder.insert_named::<bool>("RoomIndexMore").unwrap();
    builder.insert_named::<Id>("RoomId").unwrap();
    builder.insert_named::<RoomIds>("RoomIds").unwrap();
    builder
        .insert_named::<RoomLineBytes>("RoomLineBytes")
        .unwrap();
    builder.insert_named::<RoomBatch>("RoomBatch").unwrap();
    builder
        .insert_named::<ImageRequest>("ImageRequest")
        .unwrap();
    builder.insert_named::<ImageBytes>("ImageBytes").unwrap();
    builder
        .insert_named::<ConnectionId>("ConnectionId")
        .unwrap();
    builder.insert_named::<ChannelData>("ChannelData").unwrap();
    builder
        .insert_named::<ChannelReceipt>("ChannelReceipt")
        .unwrap();
    builder.insert_named::<Mention>("Mention").unwrap();
    builder
        .insert_named::<MentionClear>("MentionClear")
        .unwrap();
    builder.insert_named::<Id>("MentionOpen").unwrap();
    let mut schema = builder.finish();
    schema.package.name = "chat-transport".into();
    schema.package.version = "1.0.0".into();
    schema
}

#[cfg(test)]
mod tests {
    use super::*;

    // A single PSSZ list shared by the browser codec tests and Cargo. Test
    // payloads are deliberately short, opaque stand-ins for signed content.
    fn vectors() -> Vec<u8> {
        let id: Id = std::array::from_fn(|i| (i + 1) as u8);
        let boundary = psio::to_pssz(&RoomRange {
            before_ms: 12_345_678,
            before_tick: 258,
            before_id: id,
            limit: PAGE as u8,
        });
        let hint = psio::to_pssz(&RoomHint {
            protocol: *b"ROOM",
            kind: RoomKind::Have,
            room_tag: id[..8].try_into().unwrap(),
            id,
        });
        let frame = psio::to_pssz(&RoomFrame {
            channel: ROOM_CHANNEL,
            kind: RoomKind::Missing,
            room: "test-room".into(),
            body: id.into(),
        });
        let batch = psio::to_pssz(
            &RoomBatch::try_from_vec(vec![
                RoomLineBytes::try_from_vec(vec![170, 187]).unwrap(),
                RoomLineBytes::try_from_vec(vec![204]).unwrap(),
            ])
            .unwrap(),
        );
        let receipt = psio::to_pssz(&ChannelReceipt {
            cid: [0xcd; 8],
            conv: [0xab; 16],
            id: [0xef; 16],
        });
        let ids = RoomIds::try_from_vec(vec![id, id]).unwrap();
        let index = [boundary.clone(), psio::to_pssz(&true), psio::to_pssz(&ids)].concat();
        let image = psio::to_pssz(&ImageRequest { id, hops: 2 });
        let data = [
            psio::to_pssz(&id),
            psio::to_pssz(&RoomLineBytes::try_from_vec(vec![1, 2]).unwrap()),
        ]
        .concat();
        let channel = [
            psio::to_pssz(&[0xcdu8; 8]),
            psio::to_pssz(&ChannelData::try_from_vec(vec![1, 2]).unwrap()),
        ]
        .concat();
        let kinds = psio::to_pssz(&vec![
            RoomKind::Hello,
            RoomKind::Welcome,
            RoomKind::Have,
            RoomKind::Want,
            RoomKind::Data,
            RoomKind::Range,
            RoomKind::Index,
            RoomKind::Request,
            RoomKind::Batch,
            RoomKind::Image,
            RoomKind::Block,
            RoomKind::Missing,
            RoomKind::Goodbye,
            RoomKind::Changed,
            RoomKind::Reference,
            RoomKind::Original,
            RoomKind::Unavailable,
            RoomKind::Tips,
        ]);
        psio::to_pssz(&vec![
            boundary, hint, frame, batch, receipt, index, image, data, channel, kinds,
        ])
    }

    #[test]
    fn outer_frames_match_published_schema_and_browser_vectors() {
        let schema = crate::schema::published_transport();
        let decoded: Schema = psio::from_pssz(&schema).unwrap();
        decoded.check_ir_version().unwrap();
        assert_eq!(decoded.package.name, "chat-transport");
        let fixture = vectors();
        let frames: Vec<Vec<u8>> = psio::from_pssz(&fixture).unwrap();
        assert_eq!(
            frames.iter().map(Vec::len).collect::<Vec<_>>(),
            [28, 30, 46, 11, 40, 61, 17, 18, 10, 18]
        );
        #[cfg(target_arch = "wasm32")]
        {
            extern "C" {
                fn matches_transport(ptr: *const u8, len: usize, vectors: i32) -> i32;
            }
            assert_eq!(
                unsafe { matches_transport(schema.as_ptr(), schema.len(), 0) },
                1
            );
            assert_eq!(
                unsafe { matches_transport(fixture.as_ptr(), fixture.len(), 1) },
                1
            );
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(dest) = std::env::var_os("CHAT_WRITE_TRANSPORT_FIXTURES") {
            let path = std::path::PathBuf::from(dest);
            std::fs::write(path.join("transport-schema.pssz"), schema).unwrap();
            std::fs::write(path.join("transport.pssz"), fixture).unwrap();
        }
    }

    #[test]
    fn outer_frames_enforce_binary_bounds() {
        let frames: Vec<Vec<u8>> = psio::from_pssz(&vectors()).unwrap();
        let mut frame = frames[2].clone();
        assert_eq!(
            psio::from_pssz::<RoomFrame>(&frame).unwrap().kind,
            RoomKind::Missing
        );
        frame[12] = 0;
        assert!(psio::from_pssz::<RoomFrame>(&frame).is_err());
        assert_eq!(psio::from_pssz::<RoomBatch>(&frames[3]).unwrap().len(), 2);
        assert!(psio::from_pssz::<RoomBatch>(&psio::to_pssz(&vec![vec![0u8]; PAGE + 1])).is_err());
        assert!(
            psio::from_pssz::<RoomBatch>(&psio::to_pssz(&vec![vec![0u8; MAX_LINE + 1]])).is_err()
        );
        assert!(psio::from_pssz::<RoomIds>(&[0; 16 * (PAGE + 1)]).is_err());
        assert!(psio::from_pssz::<ChannelReceipt>(&frames[4][1..]).is_err());
        assert!(psio::from_pssz::<ImageBytes>(&vec![0; MAX_IMAGE + 1]).is_err());
    }
}

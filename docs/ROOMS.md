# Public rooms

Use **Rooms** in Home to find or create a room. The active room participates in exchange while it is open. Membership and room policy live in the Chat registry. The public posts and image bytes stay with members. Public posts are signed and readable by recipients who can make copies. They have no confidentiality or guaranteed retention. An admin ban stops cooperating peers from serving or accepting more content from that account. It cannot revoke copies that people already have.

## Connections

Home controls which accounts can reach the device. Joining a room grants no contact, presence, call, notification or read-receipt permission. The **Messages and calls** setting and individual exceptions still apply. Contact-only settings can partition a public room. A member may opt in to **Everyone** or allow specific accounts. The settings are personal, never changed by Chat.

Supervisor authenticates WebRTC introductions and shares its routes across apps. Its 12-route budget caps non-contact use at eight so that room traffic leaves space for contacts. This reservation does not automatically connect the address book. Only Home supplies the contact classification. Opening the same account in another app can reuse the route.

The client asks the registry for up to four wrapping samples of 32 eligible accounts at random account-number cursors. It tries two at a time, targets four links and accepts up to eight per room. Disconnect events can initiate another bounded search. A sample has no guarantee of being online or uniformly distributed. No global online list, third-party DHT or always-on creator is required. Use refresh to try again after a partition. Current discovery can be slow when the fraction of reachable peers is low.

## Transport

- Live gossip uses a 30-byte PSSZ inventory or request with a protocol marker, operation, eight-byte room tag and 128-bit ID. The tag is for routing only. The recipient asks one advertiser for the body. Further offers supply alternate sources. Retries are bounded and use a single alarm while a request is outstanding. A peer advertises only after verifying and storing a post.
- Each full post carries a signed room name, author, timestamp, ID and text, plus an optional signed image reference. The plugin verifies current membership and signing keys. Authenticated links identify relays separately from authors. A peer must present a current authorization before receiving bodies or history. Policy hints cause a fresh registry lookup. A hint alone cannot change the rules.
- The newest page comes first. A page advertises at most 24 IDs. The recipient requests missing IDs together and receives one bounded batch of signed envelopes. The exclusive cursor uses signed milliseconds and the full ID. Backward navigation is user initiated. A bounded 512-post display window drops the opposite end when needed. **Jump to latest** resets it. Ordering is local and deterministic for the same posts. Partitions and unsynchronized clocks can yield different views.
- Each device keeps a local 16 MiB budget per account across public rooms. The plugin charges a conservative allowance for indexes and the signed image size even before the block is fetched. This measures retained content, not browser database overhead or transient memory. Old entries leave first and the last reference releases a block.
- Each PNG, JPEG or WebP up to 262,144 bytes is a single raw IPFS block with a CIDv1 SHA-256 reference. Chat keeps its own local block table. A click tries the local block, the author and other connected sources. A relay can follow the source of a recent post with a decreasing hop limit. The receiver checks the length, format and signed digest before caching. The Files app's catalog and public gateways are not involved. A peer must have a matching accessible post. There is no arbitrary CID read endpoint.
- Mutes apply across public rooms on this device. The plugin filters muted authors on admission and read. The active controller suppresses their advertisements, hides retained copies and drops their room links. Unmuting can restore locally retained posts. A user can still receive those posts via other paths that do not pass through the muting peer.
- Slow mode is a per-author interval checked against both adjacent signed times in retained history, including during backfill. It is a cooperative limit. There is no global arrival clock or consensus ordering. A closed and immediately reused name is also not a distinct signed generation. A creation-time check limits reuse but cannot separate overlapping timestamps. Do not rely on name reuse for replay isolation.

## Verification

Run **Tests → Working files → Run all** in PsiDE or the commands in the README. The same SDK and project inputs are used by clpsi.

| Suite | Coverage |
| --- | --- |
| tests/rooms.users.json | Separate frames and Wasm clients. Alice and Carol connect only through Bob. A fourth account stays outside. Real registry reads, signed two-page history, a two-hop 256 KiB block, cache reuse, over-limit and altered content, mutes, admin controls and removal. |
| lib/room-wire | SDK PSSZ vectors, view-based reads, bounds and malformed offsets. |
| lib/room-mesh | Production inventory, request and retry logic with logical peers and simulated delivery waves. Includes independent sampled and indexed topologies, loss and churn. |
| tests/room-ui.test.tsx | Directory, scrolling and navigation, posting, moderation, image controls and connection help in the DOM. |
| native/plugin-tests/rooms.rs | Plugin-level checks including clock ties, eviction, mutes and authorization. |

The large model uses a single deterministic scheduler with 100,000 logical members, 10,000 online and bounded adjacency lists. It exercises the real gossip state machine and frame codec with a 256-byte representative signed body. Uniform random contacts and successful eligible dialing are modeling assumptions. It measures application frames, hops, copies and reachability. It does not measure 10,000 ICE sessions, real-world latency, signing throughput or a registry populated with 100,000 accounts. A separate small WebRTC suite exercises actual browser connections. Compare both layers before changing topology or fanout.

# Discovering peers in a public Chat room

An app embeds the Chat channel client, the WebRTC carrier and the signed line verifier from this folder. An installed node-local service, ChatRoomLink, introduces the people in the public room. No private contact list, direct invitation or posted chat message participates in discovery.

## Install on a development node

The service uses PSIDK 0.4.0-local.9, the matching development platform and tester from the lock files and a local Psibase 0.29 package manager. Use a fresh build directory. The last command needs node operator access. Install once on each node serving rooms. This package has no privilege flags or chain installation. Its single HTTP route is reserved for the node operator.

```sh
cd side-channels
psidk build discovery --out "$OUT/link"
python3 package.py "$OUT/link" "$OUT/repo"
psibase install --local --package-source "$OUT/repo" ChatRoomLink -a "$NODE"
```

## Connect nodes

Use [the Chat federation guide](FEDERATION.md) to connect one or more upstreams. With the link disabled, local introductions still work. Block synchronization by itself carries no live Chat information. Applications using publicRoom keep the same Poll, Roster, signatures and WebRTC data protocol across nodes.

## App integration

- Create one publicRoom per market or other public topic. Both sides must select the same chain, room, protocol owner, protocol name, major version, policy revision and channel work policy. Close the handle on a room or account change. Each participant needs only a disposable signing key to verify the outer Chat stream. A calling app must verify its own payload and determine the account entitled to make a statement.
- The app plugin encodes the Poll from discovery/rust/roomlink/src/wire.rs and calls host::query_as with application/x-chat-room-v1. The authenticated query service checks its HTTP caller, signed-in user, request size and content type, then calls roomlink.meet(user, data) as itself. Its sender scopes the rooms. Decode the Roster and pass it back to the transport. Keep the 32-byte per-join session secret in the browser. Only opaque member IDs and ephemeral public keys go into the roster.
- Each node maintains a volatile list in DbId::Session. Membership expires after 24 seconds of block time. A departure is best effort. Cleanup runs on a subsequent poll. Only live members of the same app and room can address one another. A description has a 12-second lifetime, a mailbox holds at most 16 and one poll returns at most eight. A member can have eight direct edges. A signed message can reach more members through relaying. Selections use a sorted ring plus chords with a single initiating endpoint per edge.
- The rendezvous server sees membership and SDP. A peer can learn network addresses. Use this for public data only. The app controls participation by entering and leaving the public channel. This is independent of Home's private-message preferences. A room operator can disrupt discovery. They have no role in verifying the application signatures.
- The current pilot limits each node to 2,048 leases, each app room to 512 and each account to six leases per app. The roster is polled, with faster retries during negotiation. A topology test covers 500 members, not 500 browser sessions. Measure server cost and use incremental roster updates before deploying to a busy network. The optional [node link](FEDERATION.md) extends the public room across servers on the same chain. Managed private rooms are outside this protocol.

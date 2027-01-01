# Discovering peers in a public Chat room

An app embeds the Chat channel client, the WebRTC carrier and the signed line verifier from this folder. An installed node-local service, ChatRoomLink, introduces the people in the public room. No private contact list, direct invitation or posted chat message participates in discovery.

## Install on a development node

The service uses PSIDK 0.4.0-local.9, the matching development platform and tester from the lock files and a local Psibase 0.29 package manager. Use a fresh build directory. The last command needs node operator access. Install once on each node serving rooms. This package has no privilege flags or chain installation. It has no HTTP server.

```sh
cd side-channels
psidk build discovery --out "$OUT/link"
python3 package.py "$OUT/link" "$OUT/repo"
psibase install --local --package-source "$OUT/repo" ChatRoomLink -a "$NODE"
```

## Connect nodes

Enable [XIntro and XPeers](FEDERATION.md) on each serving node. XPeers supplies the event scheduler even on a standalone node. Only adjacent nodes with negotiated channels exchange room traffic.

## App integration

- Create one publicRoom per market or other public topic. Both sides must select the same chain, room, protocol owner, protocol name, major version, policy revision and channel work policy. Close the handle on a room or account change. Each participant needs only a disposable signing key to verify the outer Chat stream. A calling app must verify its own payload and determine the account entitled to make a statement.
- Provide `codec.open(Join)` and `codec.signal(Signal)` returning promises of binary PSSZ bytes, and `codec.read(bytes)` returning a promise of a Roster. See [wire.rs](discovery/rust/roomlink/src/wire.rs). Preserve the full u64 identifiers, e.g. with decimal strings or BigInt. Keep the private signing key in the browser.
- The embedded app calls `publicRoom`. Home opens a subscription on its authenticated XIntro connection. The first event contains the local ID and the complete view. Events with ID zero contain changed members, removed IDs or addressed SDP. Socket loss clears the view. The client resubscribes with backoff. The operator sees the account, and federation distributes opaque IDs and public session keys.
- Each node keeps memberships in DbId::Session until stream closure. Remote advertisements expire after 24 seconds of chain time without renewal. A departure triggers a change or withdrawal. Room discovery gives no on-chain authority.
- Serving nodes and relays on the path can see membership and SDP. A peer can learn network addresses. Use this for public data only. The app controls participation by entering and leaving the public channel. This is independent of Home's private-message preferences. A room operator can disrupt discovery. They have no role in verifying the application signatures.
- The current pilot limits each node to 2,048 leases, each app room to 512 and each account to six leases per app. The [load test](FEDERATION.md) exercises roster fan-out and signaling on independent authenticated sockets. Managed private rooms remain outside this protocol.

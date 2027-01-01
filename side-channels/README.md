# Binary room channels

A Chat host can carry multiple application streams on a single room's existing WebRTC connections. Each stream has its own signed messages, parents, retention, member interval, aggregate rate and repair requests. A drawing app can share ink and pointer movement independently. No app-specific rules are in the transport.

[Automatic public-room discovery](PUBLIC.md) uses the optional ChatRoomLink node-local package. The publicRoom helper creates the session identity, finds participants and connects a bounded number of WebRTC links automatically. Each browser learns up to eight adjacent identities. Open room messages carry the original signing key, and a small inventory exchange repairs recent gaps. It uses the [public room core](https://github.com/gofractally/chat/tree/aea78872ac901ea131118a8e7951492cd4fe5088) and the carrier in this directory. The app embeds these Chat sources. Operators can [link public rooms across nodes](FEDERATION.md) using a small set of configured peers. There are no changes to the private messaging plugin or the chain tables.

The following lower-level API is useful for applications that already have a roster and signaling. The [integration requests](CORE-REQUESTS.md) cover richer membership and plugin support.

## Ownership

1. A trusted host creates `carrier()` from `webrtc.mjs` and calls `createHost({ module, chain, actor, member, policy, grant, send: routes.send })` from `host.mjs`. The module is `WebAssembly.compileStreaming(fetch(...))` of `judge.wasm`. Actor IDs are decimal strings.
2. For a managed room, the harness provides the roster. `member(id, room)` returns the current compressed public key as hex, positive membership version and optional `banned` status. The host generates a disposable key for each session. It never reads an account secret.
3. The host resolves an authenticated caller and passes only `host.forApp(caller)` across its app boundary. `grant(caller, ref, access)` decides access. `policy(ref)` returns approved settings. Change the revision with every policy change and use a new incarnation for a recreated room.
4. Open streams on both ends before connecting. Call `routes.attach(host, peerId, pc, isOfferer)` for each authenticated RTCPeerConnection. The caller supplies signaling and the peer binding. Call `host.sweep()` on membership or authorization changes and periodically for expiry. Detach and reattach connections to negotiate a different set of scopes.
5. Close handles when the requesting app leaves. Close the host and carrier when the account changes.

```js
const ref = { room: 'studio', protocolOwner: 'sketch', protocolName: 'ink', major: 1 }
const settings = { incarnation: 'studio-1', revision: 1, ttl: 60, keep: 200,
  maxBytes: 256, every: 1000, perSecond: 100 }
const stream = await appChannels.open(ref, 'publish')
const unsubscribe = stream.subscribe(async reason => {
  if (reason === 'changed') draw((await stream.snapshot()).events)
})
await stream.publish(Uint8Array.of(0, 255, 1), 10000)
```

TTL is in seconds in the policy. The optional publication lifetime is in whole seconds expressed in milliseconds. `every` is the minimum spacing in milliseconds per author. Snapshots copy the payload and sort by logical clock then signed ID. Replay of a prior message cannot reactivate it. History repair asks a peer for its last 32 retained messages on that stream. Histories converge when peers have the same valid events. Partial connectivity, expiry and local rate decisions can produce different views.

## What is signed

`judge.rs` calls Chat's existing line signing, ID, validation and expiry functions. A binary frame carries the signed line on a separate data channel. Its synthetic room and body commit to the chain, room instance, room name, protocol owner and name, major version and policy revision. Wire version 2 carries a little-endian u32 block hint, a u16 PSSZ line length, the signed line and up to 960 unmodified payload bytes. The signed text commits to the scope and payload hashes. The receiver verifies the hint against the signed block. These lines never enter text chat. The 960 byte transport constraint has no bearing on transaction claims. All admitted peers can read a stream. Use a separate direct protocol for sensitive data.

The checked-in Wasm is built with the core pinned by this branch. Set `work` to 1–8 leading zero bits for a bounded test policy. The host supplies `start(block?)`, returning the latest final block for publication or that exact final block for verification as `{ block, id: Uint8Array(32), madeMs }`. An unavailable anchor prevents publishing and acceptance. The host mines in batches of eight tries with a yield between batches and rechecks access before relay. Chat core checks work for live and history traffic. Zero disables work. Effort is fixed for a policy revision. The page host is a testing boundary. An installed host must own both credentials and caller authentication.

## Reproduce

Run in the Chat checkout. The checked-in Wasm suffices for the JS tests. `rtc.cjs` expects Playwright on the Node module path and Chrome installed. Its three Chrome contexts connect in a line, with SDP relayed by the harness, then test independent streams, late catch-up, forwarding and removal over real data channels.

```sh
node --test side-channels/*.test.mjs
node side-channels/rtc.cjs
# Optional rebuild and Rust adapter test, with the offline dependencies for native/test.py
python3 -B side-channels/build.py /path/to/psibase /path/to/psio
```

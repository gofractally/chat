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
- Provide `codec.open(Join)` and `codec.signal(Signal)` returning promises of binary PSSZ bytes, and `codec.read(bytes)` returning a promise of `PeerUpdate`. Use [the wire types](discovery/rust/roomlink/src/wire.rs). Preserve the full u64 identifiers. Keep the private signing key in the browser.
- A nonzero `id` establishes your session. `peers` and `removed` update your direct edges only. `signals` carries addressed SDP. Each browser receives up to eight assignments. `update` reports `joined`, the current number of assigned edges and the number of open WebRTC channels as `assigned` and `peers`. No field represents room population.
- The open protocol has its own channel scope. It carries the originating public key with each signed line. Recipients derive its short routing id and use the full key and channel scope for verification. Relays may forward valid lines written by non-neighbors. Budgeting, expiration and deduplication still apply. The generic host keeps existing membership checks for managed channels by default.
- The service keeps only its local sockets and bounded bridge samples for remote topics. Local close removes the session. Remote advertisements expire after 24 seconds of chain time without renewal. Public offers can remain valid until signed expiry even when the author's connection closes.
- A server or relay can learn metadata and interfere with discovery. WebRTC peers may learn network addresses. An anonymous session key establishes no authority to trade. Each application verifies its own payload. Public rooms are independent of Home's private contact preferences.
- The current node cap is 2,048 local subscriptions and six per app per account. The channel host retains bounded recent history. See [federation and the WebRTC benchmark](FEDERATION.md) for the other resource limits.

## Receiver options

See [verification and freshness](README.md#signature-verification-in-a-browser) for the native P-256 verifier and WASM fallback. The local `minRemainingMs` policy is optional. Use it for replaceable data where a missed old update is preferable to a growing backlog. Old, busy and evicted events are counted locally. Normal room messages keep the existing policy unless their host opts in.

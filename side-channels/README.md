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

TTL is in seconds in the policy. The optional publication lifetime is in whole seconds expressed in milliseconds. `every` is the minimum spacing in milliseconds per author. Snapshots copy the payload and sort by logical clock then signed ID. Replay of a prior message cannot reactivate it. Managed history repair asks a peer for its last 32 retained messages on that stream. Public streams use [compact inventory and targeted requests](PUBLIC.md#public-data-channel-v4). Histories converge when peers have the same valid events. Partial connectivity, expiry and local rate decisions can produce different views.

## Signature verification in a browser

For a managed channel, `await host.receive(peer, frame)` reports admission. A public batch may describe many lines and returns whether its envelope was handled. Use stream notifications and `read(id)` for verified public events. Signature verification is asynchronous. The carrier can hand it a frame without waiting. The host bounds concurrent work, copies input, and rechecks permission, membership, policy revision, deduplication, quota and expiry after the wait.

The channel still uses Chat suite 1. At startup the host tries a locally signed message with a compressed P-256 key and WebCrypto. If that fails, the session uses the complete WASM judge. A failed check of a peer message cannot select a different verifier. `publicRoom().verifier()` reports the selected backend. This applies to binary Chat side channels. The private messaging plugin and account authorization stay unchanged.

The WASM adapter checks the typed line, author binding, canonical low-S signature form, work, payload hash and room rules. Its op 3 returns a **pending** request with the signature, labelled PSSZ bytes and untrusted event fields. The JS host passes the original bytes to ECDSA with SHA-256. Giving WebCrypto the already hashed digest would sign or check a different message. Only successful verification allows the host to decode and admit the event. Op 2 continues to perform the whole check in WASM. Only public key imports and routing IDs are cached by key. Caches are bounded to 1,024 entries each per JS realm.

## Optional freshness limit

A trusted local policy can set `minRemainingMs` to reserve time before the signed line expires. For example, with 3000 a message with 30 seconds left is useful for another 27 seconds regardless of transit time. At the cutoff the host stops serving it to reads, subscriptions and repair. Omitting the setting keeps the ordinary signed lifetime. Applications must also enforce any earlier payload deadline. Clock skew still matters.

Both paths can reject late data, unwanted repairs and known IDs before doing signature work. Both paths check again before admission. A stream with this policy allows up to eight concurrent incoming checks and the public helper keeps at most 32 pending IDs, evicting the oldest when full. Applications can read `publicRoom().drops()` for cumulative stale, busy and evicted counts. These count local operations, including repeated copies. They are not unique messages lost by the network.

`stream.subscribe((reason, id) => …)` includes the new message ID on insertion. `stream.read(id)` returns a fresh copy with its local deadline or nothing if unavailable. The public helper uses this incremental path instead of copying the entire snapshot for each new line. Its optional third callback argument is the deadline in Unix milliseconds. A single idle timer per ephemeral stream reclaims expired payloads and IDs. Reads and repairs always check deadlines. An application holding its own copy must still enforce any independent business deadline.

## What is signed

`judge.rs` calls Chat's existing line signing, ID, validation and expiry functions. A binary frame carries the signed line on a separate data channel. Its synthetic room and body commit to the chain, room instance, room name, protocol owner and name, major version and policy revision. Wire version 2 carries a little-endian u32 block hint, a u16 PSSZ line length, the signed line and up to 960 unmodified payload bytes. The signed text commits to the scope and payload hashes. The receiver verifies the hint against the signed block. These lines never enter text chat. The 960 byte transport constraint has no bearing on transaction claims. All admitted peers can read a stream. Use a separate direct protocol for sensitive data.

The checked-in Wasm is built with the core pinned by this branch. Set `work` to 1–8 leading zero bits for a bounded test policy. The host supplies `start(block?)`, returning the latest final block for publication or that exact final block for verification as `{ block, id: Uint8Array(32), madeMs }`. An unavailable anchor prevents publishing and acceptance. The host mines in batches of eight tries with a yield between batches and rechecks access before relay. Chat core checks work for live and history traffic. Zero disables work. Effort is local. The default for a positive floor is fixed until the host changes it. The page host is a testing boundary. An installed host must own both credentials and caller authentication.

## Public streams with application authentication

Use [application admission](PUBLIC.md#application-admission) for payloads that already carry verifiable authority and time bounds. Chat enforces local delivery and rate limits on the identity returned by the host's callback. This path skips the Chat signing and work judge. Managed rooms and ordinary signed channels retain their original validation.

## Adaptive work

For worked channels the scope commits to the anchored format (public v5 or managed v3). The numeric floor, cap, target, current effort and neighbor hints are excluded. An unworked channel retains its original scope (public v4 or managed v2). Migrate all worked clients together. No judge or discovery service rebuild is needed.

* Supply `work` in 1–8, `start(block?)` and optional `adaptive: { max, target }`. The maximum is between the floor and 8. The positive integer target counts authenticated live messages per second and cannot exceed `perSecond`. The callback may return a promise. Resolve only against local final history. Cache recent blocks, budget unknown lookups and refuse unavailable or stale anchors.
* Only admitted live messages count. Three consecutive one-second windows above 80% of target add one bit. Ten below 40% subtract one bit. A boundary value or a reading between the thresholds breaks a streak. Each step resets its streak. Empty windows count lazily, with bounded work after a long pause. Local arrival time drives this loop, independent of sender timestamps.
* `workStatus()` returns `floor`, `bits`, `max`, `peak`, `rises` and `falls`. A [public room](PUBLIC.md#local-proof-of-work) may voluntarily mine one bit higher. A receiver always checks the actual proof against its own sampled floor. Author intervals, ingress limits, expiration and queue limits remain mandatory. The controller neither guarantees a global rate nor makes an ephemeral identity unique. It adds cost to publishing, and each receiving device also pays for one verification.
* The optional publication callback is checked between mining batches and again before local admission. Cancelled attempts do not consume the author quota. A policy change cannot resurrect an expired message.

## Reproduce

Run in the Chat checkout. The checked-in Wasm suffices for the JS tests. `rtc.cjs` expects Playwright on the Node module path and Chrome installed. Its three Chrome contexts connect in a line, with SDP relayed by the harness, then test independent streams, late catch-up, forwarding and removal over real data channels.

```sh
node --test side-channels/*.test.mjs
node side-channels/rtc.cjs
# With Playwright installed in a scratch working directory and Chrome on this machine
cp "$CHAT_SOURCE/side-channels/tests/verify-bench.mjs" .
node verify-bench.mjs "$CHAT_SOURCE/side-channels"
# Optional rebuild and Rust adapter test, with the offline dependencies for native/test.py
python3 -B side-channels/build.py /path/to/psibase /path/to/psio --psinet /path/to/psinet
```

### Reading the browser benchmark

The sequential test alternates five rounds per verifier over 1,000 signed lines from 32 keys. It checks that both backends agree on the decoded events and reject 1,000 mutations. The worker test uses the same corpus with 16 total requests in flight and six rotating rounds of 3,000 lines per configuration. `workerRounds` gives elapsed milliseconds. `0` runs the browser verifier on the page, while `1` and `4` include structured cloning to and from dedicated workers. The generated test signing keys stay in the page. This measures isolated verification with warmed keys. The live host uses asynchronous WebCrypto and does not start a pool per conversation.

## SDK checkouts

Build the test judge from this directory with `python3 -B build.py /path/to/psibase /path/to/psio --psinet /path/to/psinet` before running `node --test *.test.mjs`. The SDK project includes source only. The app-admitted stream does not load the judge.

For signed channels backed by chain keys, provide the block time when the key was set as `setMs` on the member record. Ephemeral public room keys have no chain registration time. Rebuild the judge when updating its local codec. This does not change peer frames.

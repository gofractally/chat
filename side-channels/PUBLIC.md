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

- Create one publicRoom per market or other public topic. Both sides must select the same chain, room, protocol owner, protocol name, major version, policy revision and admission format. Local difficulty and tuning may differ. Close the handle on a room or account change. Each participant needs only a disposable signing key to verify the outer Chat stream. A calling app must verify its own payload and determine the account entitled to make a statement.
- Provide `codec.open(Join)` and `codec.signal(Signal)` returning promises of binary PSSZ bytes, and `codec.read(bytes)` returning a promise of `PeerUpdate`. Use [the wire types](discovery/rust/roomlink/src/wire.rs). Preserve the full u64 identifiers. Keep the private signing key in the browser.
- A nonzero `id` establishes your session. `peers` and `removed` update your direct edges only. `signals` carries addressed SDP. Each browser receives up to eight assignments. `update` reports `joined`, the current number of assigned edges and the number of open WebRTC channels as `assigned` and `peers`. No field represents room population.
- Embed `work.mjs` and `pull.mjs` alongside `codec.mjs`, `host.mjs`, `webrtc.mjs` and `public.mjs`. Deploy matching public clients together. Ordinary public streams keep their v4 scope. Worked public streams use v5 and require updated clients. The ChatRoomLink node service, XIntro and XPeers do not change.
- The service keeps only its local sockets and bounded bridge samples for remote topics. Local close removes the session. Remote advertisements expire after 24 seconds of chain time without renewal. Public offers can remain valid until signed expiry even when the author's connection closes.
- A server or relay can learn metadata and interfere with discovery. WebRTC peers may learn network addresses. An anonymous session key establishes no authority to trade. Each application verifies its own payload. Public rooms are independent of Home's private contact preferences.
- The current node cap is 2,048 local subscriptions and six per app per account. The channel host retains bounded recent history. See [federation and the WebRTC benchmark](FEDERATION.md) for the other resource limits.

## Receiver options

See [verification and freshness](README.md#signature-verification-in-a-browser) for the native P-256 verifier and WASM fallback. The local `minRemainingMs` policy is optional. Use it for replaceable data where a missed old update is preferable to a growing backlog. Old, busy and evicted events are counted locally. Normal room messages keep the existing policy unless their host opts in.

## Application admission

A public app may authenticate its own binary messages. Supply an asynchronous `admit` function when opening `publicRoom`. Both publication and receipt follow the same checks. Ordinary rooms keep the signed Chat path. This option is incompatible with Chat work and managed channels.

```js
async function admit(bytes, { ref, available, now }) {
  const claim = decode(bytes)
  if (!claim || claim.expires <= now || !matchesTopic(claim, ref)) return
  const identity = canonicalIdentity(claim)
  if (!available(identity, claim.issuedAt)) return
  if (!(await verifyWithTrustedKey(claim, bytes))) return
  return {
    identity,
    issuedAt: claim.issuedAt,
    expires: claim.expires,
    every: 1000,
  }
}
```

The application provides the decoding, topic checks, canonical identity and authority verification in this example. Authentication must cover the content, time bounds and intended application context. A room ID or peer-provided key cannot establish an account. A routing token still identifies each WebRTC session to RoomLink. It has no signing role. This mode requires no Chat judge module.

* Return a nonempty identity string of at most 128 code units. Absolute times are safe integers in Unix milliseconds. Issuance must increase strictly for each identity. Chat allows at most two seconds of future skew. Expiration must follow issuance within the channel TTL. The remaining-time reserve applies as usual. Applications permitting independent simultaneous messages should batch them or use distinct authorized identities.
* Optional `every` sets the minimum interval in milliseconds after acceptance, bounded below by the host policy and above by one hour. The interval belongs to the verified identity across all neighbors of this local stream. Local state is lost on room teardown. It is neither consensus nor a network-wide quota.
* `available(identity, issuedAt)` is a read-only precheck. It cannot reserve quota or establish authenticity. Rejection, exceptions, stale work, withdrawal and lost membership prevent publication. Chat rechecks the request, time, local access, aggregate capacity and identity immediately before committing the rate and timestamp. The attempt budget still bounds unsuccessful work. An application must also bound its own external lookups and verification work.
* `receive(bytes, identity, expires)` receives the admitted application identity. Local publications are suppressed by origin. The independent `priority` function only sees accepted bytes. Each relay verifies the message itself. The callback receives a snapshot separate from the forwarding buffer.
* This format uses a distinct `chat/channel/open/app/v1` scope. The full message ID is the first 16 bytes of SHA-256 over the 32-byte scope followed by the exact application payload. The normal 8-byte hints and bulk requests are unchanged. An application reply is a little-endian u16 payload length, full ID and payload. It carries no Chat public key, outer signature, parents or work proof. The receiver checks the requested ID and recomputes it before calling the app.

## Local proof of work

For anchored messages use, for example, `{ work: 1, adaptive: { max: 4, target: 25 }, start }` in addition to the existing stream policy. `start(block?)` resolves a recent final block locally. [Work policy and limits](README.md#adaptive-work) describe its result. With no `adaptive` object the positive floor is fixed. With zero work the format is unanchored.

Each public peer advertises its current admission floor in the top three bits of the reply count on **existing** anchored packets. The hint is advisory. A strict majority of connected neighbors with hints fresher than three seconds asking for more can raise a publisher’s effort by one bit within its own ceiling. Silence counts against that majority. A hint cannot lower admission, change the channel, force a vote, or raise the local ceiling. No heartbeats or per-line difficulty fields are needed.

Relays preserve the signed line. They cannot increase its work. Two peers on the same route may accept different subsets. Work already admitted stays in the cache until normal eviction or expiry. Raising the floor affects subsequent checks. A sender can observe `room.workStatus()` and supply a synchronous `stillCurrent` callback to `room.publish(bytes, ttlMs, stillCurrent)` to abandon pending work. Once sent, bytes cannot be recalled.

## Public data channel v4

The browser opens one reliable, ordered binary WebRTC channel per scope and neighbor. The application supplies its own opaque bytes, retention, membership and authorization policy. The transport has no knowledge of tokens, orders or settlement.

```text
Origin                       Neighbor                      Next neighbor
  |   announce 8-byte IDs       |                                |
  |---------------------------->| check local and pending IDs    |
  |   request missing IDs       |                                |
  |<----------------------------|                                |
  |   requested signed lines    |                                |
  |---------------------------->| verify, admit once             |
  |                             |   announce admitted IDs        |
  |                             |------------------------------->|
```

The three message types can travel together in one frame. By default the sender sorts queued announcements and replies by signed time and tick, newest first. An optional local priority can precede that ordering. A requester has only arrival order until it verifies a message. At most one neighbor is selected for a missing prefix at a time. A disconnected supplier, a rejected line, or a missing reply after 2.6 seconds lets another announcer supply the line. Six seconds without a fresh hint retires an unassigned request. This timer has no authority over signed message validity.

A normal announcement uses the first eight bytes of the existing 16-byte Chat line ID. The 64-bit author routing ID is a separate field. An announcement conveys no authority. Full-ID inventories cover recent lines at link setup and after activity, with a 4.2-second coalescing window. A known prefix collision switches the relevant announcement to the full ID. A collision may delay discovery until repair. Repair is bounded to 32 recent lines. A rapid turnover can leave gaps.

A receiver accepts a body for an outstanding request from that neighbor only. The canonical parser must reproduce the supplied **full** ID from the line. The host derives the original author from its public key, verifies the original signature, and enforces the live channel limits even for repair. A short prefix never enters the authenticated deduplication table. Requests carry no application claims.

### Local queue priority

An app can pass an optional synchronous `priority(payload, author, expires)` to `publicRoom`. Chat calls it for each retained, verified public line, including the local publisher's own lines. The payload is a byte view independent of the forwarding buffer. The author is the Chat session ID. The expiry is the local cutoff in milliseconds, including any time reserved for the app. The callback runs independently of the asynchronous UI delivery queue.

Return a function `score(nowMs)` for a live preference. Chat samples it at send and overflow decisions and sorts higher values first. Use a finite number or a bigint. Returning no function, an invalid score or throwing leaves zero priority. An optional `score.release()` can remove an entry from a local index on expiry, retention eviction or host shutdown. Check deadlines in the scorer too, since cleanup is batched. Keep only small extracted values and keep scoring cheap. For example, to favor the active drawing layer when it changes:

```js
function priority(payload) {
  const layer = payload[0]
  return () => layer === activeLayer ? 1 : 0
}
```

The local policy applies to announcements, full-ID repair and queued replies. It cannot affect admission, authentication, retention limits, expiry, or data already sent. Each relay makes a new decision from its own view. No score or application field travels on the wire. A receiver of unknown IDs knows only advertisement order within an inventory and local arrival order between inventories. The protocol groups short IDs before full IDs.

### Buffer ownership

Public v4 short IDs are unsigned big-endian 64-bit integers in the JavaScript codec. Full IDs remain 16 bytes on the wire. Parsing borrows record views from a single packet. After request, peer, duplicate and queue checks, the host owns one ID/key/line snapshot per selected reply. Verification and forwarding share that snapshot. No queued reply pins the input batch. The WASM adapter writes input fields directly into scratch and snapshots output before yielding. Application reads and snapshots are isolated copies.

### Binary layout

| In order | Encoding |
|---|---|
| Kind and scope | One byte equal to 5, followed by 32 bytes of channel scope |
| Counts | Four u8 counts for short offers, full offers, short requests and full requests. Byte 37 is the reply count in v4. In anchored v5 its low five bits count replies and the high three encode floor minus one |
| Inventory and requests | Four arrays of raw IDs in count order, 8 or 16 bytes per ID |
| Signed Chat reply | Two-byte little-endian line length, 16-byte ID, 33-byte compressed public key and the signed line |
| Application reply | Two-byte little-endian payload length, 16-byte ID and original application bytes |

Each packet is at most 12 KiB, with at most 32 announcements, 32 requests and 16 replies. A reply may only be requested using a hint previously sent to that peer. The carrier pauses an edge before its buffered data plus the next packet exceeds 24 KiB. WebRTC's low-water event resumes it at 8 KiB. Each edge retains at most 64 queued announcements and 64 replies, evicting expired messages first, then the lowest priority and oldest within a tie. Expired and evicted bodies are checked again before sending. Bytes already inside WebRTC cannot be reprioritized.

Each stream tracks at most 256 missing prefixes, 56 assigned requests and 64 queued incoming bodies. Capacity is checked before processing. Peers share the channel budget. Five new hints or local publications within a 250 ms counting window enable a 145 ms batching interval for 800 ms after activity. Quiet streams use a 5 ms coalescing delay with at least 8 ms between flushes. Only pending work and expiry schedule timers.

The Chrome load driver reports short and full announcement counts, requests, transmitted bodies, packet bytes, queue drops and backpressure. Compare useful recipient copies with bodies transmitted. A reduction in redundant copies can coincide with a rise in total bytes when more people receive each message.

# Public rooms over psinode P2P

Install [ChatRoomLink](PUBLIC.md) on **each participating psinode**, including any intermediate node that should relay introductions. This is a review implementation for cooperating operators on the same chain. It uses binary service messages on existing P2P WebSockets. The old /link endpoint and per-node connector have been removed.

## Enable

Install the matching XPeers and XTimer packages from [the reviewed Psibase source](https://github.com/gofractally/psibase/tree/2710f1669816e92cef5a0da06366b647010384ac/packages/local/XPeers). XTimer lets a callback schedule its next tick. ChatRoomLink 0.3.0 has no HTTP route and no privilege flags. Set the XPeers allowlist on both ends using the authenticated operator interface **before** connecting. PUT replaces the full channel allowlist. Include any other enabled services.

```sh
curl --unix-socket "$SOCKET" -X PUT -H 'Content-Type: application/json' \
  -d '{"services":["roomlink"]}' "http://x-peers.$DOMAIN/channels"
curl --unix-socket "$SOCKET" "http://x-peers.$DOMAIN/channels"
```

Re-establish existing peer connections to negotiate the service. Check for `roomlink` on each desired link. An operator can disable it with `{"services":[]}` when it is the only configured channel. Other peers can still follow blocks. Before removing a local package, disable its channel. Install a compatible version at both ends. The /1 token negotiates the XPeers envelope only.

For nodes upgraded from 0.2, stop the previous connector and clear the obsolete HTTP mapping once on each operator socket. This revision of the local package manager can retain that mapping when the account remains installed.

```sh
curl --unix-socket "$SOCKET" -H 'Content-Type: application/json' \
  -d '"roomlink"' "http://x-http.$DOMAIN/unregister_server"
```

## Where traffic goes

| Step | Traffic | State |
| --- | --- | --- |
| Local join | Authenticated app query invokes `meet` | Disposable public key and opaque member ID, app, room, account and browser-derived lease ID on the serving node |
| Discover | Small presence advertisement for each active origin and room, propagated up to eight hops | Best known route to that origin via a session handle, deadline, sequence and roster digest |
| Fetch | Interested node asks its next hop for a changed roster, in pages of up to 72 members | Relays coalesce demand and can answer from cache. A branch with no local or downstream interest receives advertisements only |
| Introduce | Short-lived connection description addressed to a destination site and member | Next hop, then the destination mailbox. SDP expires in 12 seconds |
| Exchange | Browser-to-browser binary Chat channels | The app verifies its own signed messages. Settlement follows the normal transaction submission route |

An occupied node advertises one digest for a given room, whether it hosts one user or 400. A digest is SHA-256 over sorted PSSZ members. Topics bind the app service and room. Every frame carries the chain ID. The local site ID is a session nonce taken from a random XPeers handle. Remote peers never receive the browser's secret, its account record or an instruction to use a raw socket. The digest detects inconsistent page assembly. It does not certify who created a roster.

An unchanged roster normally sends a refresh about every six seconds of block time. The origin deadline follows its latest live lease and is never advanced by a relay. Nodes accept fresh sequences or a shorter path for the same sequence and suppress duplicates. No immediate global removal is guaranteed. After a link closes the next tick drops routes via that handle. A later refresh can restore an alternate path. During a partition a node can continue local introductions. Block time can stall on an isolated node.

## Bounds and trust

512 visible members per room, 2,048 local leases, six per application account, 512 remote routes, 4,096 advertised remote members across rooms, 64 queued outbound descriptions and 16 letters per local mailbox. XPeers supplies independent framing and traffic limits. Wide graphs and high churn can exhaust these limits. A changed digest refetches the whole affected site's roster. Partial pages are not exposed to browsers. Signals are best effort and browsers retry connectivity.

Only deploy on links where operator access and network exposure are acceptable. Participants in discovery can observe topics, public keys and SDP, including possible network addresses. An enabled peer can invent or suppress advertisements, elicit a public roster or modify signaling. Neither names nor hashes authenticate relays. Transport encryption depends on the underlying node connection. Use the normal secure browser origin and node transport policy. This protocol adds no new certificate authority. It is unsuitable for confidential or access-controlled rooms. WebRTC reachability across restrictive NATs may still require ICE infrastructure.

## Reproduce load on an isolated developer chain

In `side-channels` run `sh tests/build-fixture.sh "$OUT/benchmark"`. Install the separate ChatBench package from `$OUT/benchmark/repo` locally only on the two test endpoints, never on a public node. Use the three-host fixture in the Exchange repository. Run `python3 tests/load.py "$EAST_SOCKET" "$HUB_SOCKET" "$WEST_SOCKET" 60`. For alternate test site names append three host prefixes after the duration, e.g. `45 pithub pita pitwest`. Set `MAJORITY_AT_WEST=1` to reverse the 400/100 placement. Remove ChatBench or discard the isolated chain afterward. Only the protected test endpoint accepts synthetic account numbers. It operates in its own app namespace and performs real RoomLink calls.

The script samples the three heads approximately every 20 ms, checks matching IDs at contiguous common heights, and records observed delays in ms (median, p95, max). Negative observed delays can arise from sampling order. Counters show service-frame bytes and incoming budget drops. The two phases are quiet and loaded. The latter targets 400 and 100 sessions polling every 3.3 s. It adds 2,000-byte synthetic signaling descriptions in both directions with a warmup and drain period. Signals are best effort and a newer pending description from the same sender replaces an older one. Check achieved poll counts, complete rosters, sent and read counts and head delays together. This measures discovery, signaling and block following on a local chain. It excludes browser ICE cost, WAN congestion, independent delta-only sync, and the WebRTC data plane.

To separate sampling delays from block application, retain the two follower logs with millisecond UTC timestamps and accepted block IDs. On the same machine run `python3 tests/compare-blocks.py first.log last.log 15222-15267 15267-15312` with your own phase heights. The lower endpoint is the initial sample. The script requires every subsequent height and matching block IDs. It reports the median, p95 and maximum time from the first follower's acceptance to the last follower's acceptance and the last follower's block interval. Do not interpret a gap in the polling trace as proof of a missing block. The log comparison uses a shared clock.

# Public room discovery across psinodes

## Install and enable

Use the matching [Psibase review](https://github.com/gofractally/psibase/tree/0304b6f03e2605ce9e15dbfc3c24bf6f6a4f553b). Build Home with its service stream support and serve it on the chain. Install XTimer, XPeers, XIntro and [ChatRoomLink](PUBLIC.md) locally. Reconnect P2P links after enabling channels. For upgrades from earlier reviews, restart the test nodes with empty session tables. Disable obsolete RoomLink proxy mappings. No separate rendezvous server or federation certificates are required.

The commands replace entire operator allowlists. Use a protected operator socket, retaining any other enabled services. Enable the channel on every hop. Only nodes serving browsers need the XIntro policy.

```sh
curl -fsS --unix-socket "$SOCKET" -X PUT -H 'Content-Type: application/json' \
  -d '{"services":["roomlink"]}' "http://x-peers.$DOMAIN/channels"
curl -fsS --unix-socket "$SOCKET" -X PUT -H 'Content-Type: application/json' \
  -d '{"services":["roomlink"]}' "http://x-intro.$DOMAIN/streams"
curl -fsS --unix-socket "$SOCKET" "http://x-peers.$DOMAIN/channels"
```

## Introductions and data take different paths

```text
     producer site                 transit site                  follower site
  50 Chrome actors              50 Chrome actors                400 Chrome actors
    |  XIntro                      |  XIntro                       |  XIntro
    v                              v                               v
  RoomLink <----- XPeers -----> RoomLink <------- XPeers ------> RoomLink
  local slots and a bounded sample of up to eight endpoints per remote site and topic

  A -- B ------ C ======= D ---- E ---- F ======== G ---- H ------ I
   \--/          \======= J ---/          \======= K ------ L ----/
          Chrome to Chrome signed WebRTC events, inventory and repair
```

1. A local XIntro subscription supplies an ephemeral key. The local node keeps its own connected sockets, groups them by app and topic, and assigns a position. A binary tree plus a second set of deterministic edges gives at most six local links. Joining appends a slot. On departure the last local slot in that room replaces the departed one. Other rooms keep their order.
2. A site announces its first eight bridge slots, or fewer in a small room. XPeers relays this per-topic sample. No member pages or per-user directory are exchanged. Later joins beyond these slots do not change the advertisement. Each update has a chain, sequence, site, expiry and hop count. A newer advertisement wins, as does a shorter path to the same revision. Duplicates stop. The hop limit is eight. Expiry is 24 seconds of chain time, with renewal after six seconds while occupied. The last local departure publishes a withdrawal.
3. Participating sites form a ring in site-id order. Steps of 1, 3, 13 and 53 are used where the ring is large enough. Each step gets dedicated positions in the sample. Smaller sites reuse positions within the degree bound. A node computes only its local incident edges. Each browser receives its own id and up to eight neighbors. Later events contain only changed assignments and addressed descriptions. Active links do not require roster polling.
4. One endpoint initiates each assigned edge. SDP follows the selected paths, with a twelve-second deadline. XPeers coalesces callbacks on incoming traffic, topology changes and local deadlines. It runs no periodic channel tick for inactive rooms. Chain time can stall when block production stops.
5. Each public application publication has a signed, scope-bound Chat line. The carrier includes the 33-byte original key on every relay. A receiver derives the author's 64-bit routing id from the first eight SHA-256 bytes in little-endian order, verifies the signature with the full key, enforces expiration and rate limits, drops duplicates, and relays admitted live lines to other adjacent peers. An app's own authorization still applies. The scope separates open gossip from managed channels.
6. New and repaired paths exchange an inventory of up to 32 recent IDs. After activity a 1.2-second timer coalesces further inventories. The recipient requests missing IDs once per outstanding request and accepts replies only for explicitly requested IDs with the matching nonce. Repair goes to the requester. A repaired line can be advertised on the next inventory. No timer runs when the stream is quiet. This is bounded repair of recent history, without guaranteed catch-up or total ordering.

## Review limits

- Version 2 of the inter-node room frame and the new browser event shape require coordinated RoomLink **0.5.0** and client deployment. Close older subscriptions and clear session state during this pilot upgrade. Existing XIntro, XPeers and XTimer code is unchanged.
- 2,048 local subscriptions per node, six per account and app, 512 remote site-topic routes per node and 64 queued signals. Each remote route has at most eight public keys. The local service still recomputes its bounded local layout on membership changes. Operators can see introductions. They choose which routes to advertise. They can omit, delay or disrupt them.
- Bridge slots are stable and favor early joiners. Future work includes rotation, more diverse path discovery, and replacing assigned but unreachable links. The current client retries the same edge. Anonymous public keys are inexpensive. The operator must continue budgeting connection and signaling work. Private room permissions must use an authenticated membership source.
- Per-link byte and frame budgets limit optional traffic. Block traffic shares the same ordered sockets. These tests do not establish resource isolation, hostile-network behavior or 100,000-user performance.

## Unit checks

From `side-channels` run `node --test *.test.mjs` to exercise the signing adapter, managed permissions, open-room relay, inventory repair and WebRTC carrier. Run `rustc --edition 2021 --test discovery/rust/roomlink/src/graph.rs -o "$OUT/graph" && "$OUT/graph"` for topology checks, including local groups above 512.

## Reproduce the Chrome benchmark

Use three isolated local test nodes connected in a line, with XIntro and RoomLink enabled on **all three**. Use Node 22 with esbuild on PATH, Chrome, and ws and playwright installed in a private output directory. Raise the open-file soft allowance of the driver and each node as needed. Keep all disposable login material outside the checkout. The driver supports only Unix sockets. Test probes must use a dedicated topic on this disposable chain.

```sh
ulimit -Sn 8192
sh tests/build-load.sh "$PSIBASE_SOURCE" "$OUT"
cd "$OUT"
QA_USERS="$PRIVATE" node load.mjs "$EAST" "$HUB" "$WEST" > west.jsonl
PRODUCER_MAJORITY=1 QA_USERS="$REVERSE" node load.mjs "$EAST" "$HUB" "$WEST" > east.jsonl
python3 "$CHAT_SOURCE/side-channels/tests/compare-blocks.py" "$HUB_LOG" "$WEST_LOG" FIRST-LAST
```

Each private directory holds individual `0.auth` through `499.auth` login outputs of disposable accounts on the assigned node. In each group of ten, the first eight use west, the ninth uses hub, and the tenth uses east. Reverse east and west for the second run. Default host prefixes are pitnet, pithub, pitwest under .localhost. Override with `QA_HOSTS`.

The driver serves test scripts from Playwright routes. Every peer gets a separate WebSocket, actor key, Chat host and real Chrome RTCPeerConnections. Twenty renderer pages in ten Chrome instances run 500 actors, with the test harness substituting for Home's transport to access Unix sockets. Only introductions travel through the driver. Application data uses Chrome data channels. A graph traversal counts only reciprocal open links. Synthetic 210-byte probes use the same channel scope, policy, signing code and network carrier as Pit. They do not invoke a wallet.

Default phases last 32 seconds each. After the idle control the driver admits five clients every 145 ms, waits for all 500 to connect, measures idle channels and sends two probes per second during the middle 24 seconds. A separate observer samples HTTP block heights, IDs and link counters approximately every 20 ms. Compare the same heights in the two follower logs using millisecond UTC timestamps for higher resolution. The first height of each interval is excluded. Use `CONTROL_ONLY=1` for an independent quiet control.

For an application test set `SESSIONS=498 SECONDS_PER_PHASE=0 OBSERVE_SECONDS=60 QA_ROOM=m-2-11`. Once the driver reports observing, join with two real Pit browsers and run an order and fill. This mode suppresses synthetic probes. The Pit test helper `checkGossipTrade` records first RTC sends for comparison. Receiver timestamps are recorded using performance.timeOrigin plus performance.now on the same machine. On separate machines this requires clock synchronization.

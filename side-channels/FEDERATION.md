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

## Where each message goes

```text
 App A inside Home                                        App B inside Home
       | authenticated XIntro                         authenticated XIntro |
       v                                                                   v
    psinode A  <------- XPeers -------> relay <------- XPeers -------> psinode B
    RoomLink                          RoomLink                         RoomLink
       |    room digest, on-demand pages, addressed SDP                     |
       +-------------------------------------------------------------------+
 App A <=============== signed binary WebRTC side channel ===============> App B
```

1. The browser opens an app-scoped subscription. The node registers a disposable member key and returns a snapshot. Roster changes are batched, with additions and removals computed against the last published view. Disconnect removes the membership.
2. A node gossips one digest per local room. A sequence number suppresses old announcements and duplicate routes. An equally fresh shorter route can win. The hop limit is eight. Relays without local members forward digests. They fetch pages only when downstream requests require them. Pages contain up to 72 members, and an assembled roster must be ordered and match its digest. During an update the last good roster can remain visible until its original expiration.
3. Channel traffic, link changes and local service requests wake XPeers. A local join or leave requests a callback within 60 ms of scheduler time. A queued signal requests one within 10 ms. When occupied, a site renews its advertisement after six seconds of chain time. An empty room sends a withdrawal. Stale routes expire after 24 seconds of chain time. Outstanding lookups retry. An idle channel with no work has no periodic tick. If chain time stalls, discovery TTLs can stall too.
4. Offer and answer SDP follow the selected path to the named participant. Nodes can see metadata and descriptions. No trade data travels in RoomLink. Applications verify signed channel data and retain their own authority checks. Discovery and signaling are lossy. Clients reconnect using a new snapshot. A node's reported membership is advisory.

## Capacity and trust

XPeers limits messages and bytes per link over elapsed time. Waking early cannot refill the budget. RoomLink bounds metadata to 512 route entries, 4,096 advertised members plus at most 4,096 previously verified members during replacement, and 64 queued signals. There are 2,048 local memberships per node, six per account and app, and 512 visible members per room. Different sites can see different subsets if a room exceeds capacity. Neither a key nor an app label proves an economic identity. Restrict this pilot to reviewed operators. Node CPU, aggregate output across many subscribers and block traffic still share resources. Apply additional room-level delivery budgets and transport prioritization before open public rollout.

## Reproduce the three-node load run

Use isolated local test nodes in a line. The middle node has no clients. Use Node 22 with esbuild on PATH and ws installed in a private output directory. In `QA_USERS` prepare a separate file `0.auth` through `499.auth` with the login output of individual throwaway test accounts for the assigned node. Keep test credentials outside all repositories. Default host prefixes are pitnet, pithub and pitwest, under .localhost. Override the three comma-separated prefixes with `QA_HOSTS`.

```sh
sh tests/build-load.sh "$PSIBASE_SOURCE" "$OUT"
ulimit -n 4096
QA_USERS="$PRIVATE" node "$OUT/load.mjs" "$EAST" "$HUB" "$WEST" > west.jsonl
# Reverse the node-specific account login assignments before repeating.
MAJORITY_AT_PRODUCER=1 QA_USERS="$REVERSE" node "$OUT/load.mjs" "$EAST" "$HUB" "$WEST" > east.jsonl
python3 tests/compare-blocks.py "$HUB_LOG" "$WEST_LOG" FIRST-LAST
```

Pass paths to three Unix sockets. Accounts 0–399 use west initially and 400–499 use east. For a simultaneous application test use `SESSIONS=498` with two separate browser sessions. Set `QA_APP` to the test app and `QA_ROOM` to a dedicated, otherwise empty test topic, distinct from the browser topic. Round the 80% group size up when assigning logins. Keep this on the isolated test fixture. A 32-second quiet period is followed by gradual admission, a 32-second idle period and a 32-second signaling period with a 24-second active center. Each direction carries ten 2,000-byte synthetic descriptions per second. The driver checks the authenticated account count, roster identities, recipient, duplicate delivery and disconnect fan-out. These are real WebSockets in a separate test namespace. WebRTC media, ICE and wallet execution require independent browser tests.

Only the measurement process samples XPeers /channels for block heights, IDs and link counters at roughly 20 ms intervals. Its lag estimates can be negative due to sampling order. For higher resolution use the matching accepted-block logs on one clock, passing each reported first-last height interval. The first height is excluded. Do not infer WAN behavior or consensus safety from local timings.

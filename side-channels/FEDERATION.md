# Public Chat rooms across Psibase nodes

A browser joins through its own signed-in app. The app calls `roomlink.meet` on the local node as described in [PUBLIC.md](PUBLIC.md). The node operator can run `federate.mjs` to connect that roster to other operators on the same chain. There is no app-specific configuration, peer picker, domain list in the browser or change to the private-message settings.

```text
     browser A  <==== signed binary WebRTC data ====>  browser B
         |                                                 |
     app A on east                                    app A on west
         |                                                 |
   local roomlink                                    local roomlink
         |                                                 |
   east connector  --->  shared Chat introducer  <--- west connector
                          (another psinode)
```

Either connector can instead dial the other directly. The arrows show who opens the TLS connection. Exchanges always travel both ways. A home server behind NAT needs only an outgoing connection. The middle node needs no browser or account in the room. In a larger network, connect a few regional introducers with redundant paths. A personal node could use its sync provider and an independent second provider if both offer Chat links. A partitioned graph cannot discover across the partition.

## Launch

Install [ChatRoomLink 0.2](PUBLIC.md) on each participating node. For an existing installation, use the local install command with `--reinstall` and the new package source. Keep peers on the same chain and current on blocks. The operator connector requires Node 22 and the node's Unix socket. No npm dependencies are needed.

Use a dedicated private CA for a group of mutually trusted operators. Issue a different certificate and private key to each connector. A listener needs a certificate with a subject alternative name matching the configured HTTPS host. Enable TLS server authentication on listeners and TLS client authentication on dialers. Keep private keys and socket access restricted to the operator. Every client the CA admits can introduce public members, affect routes and see public presence throughout the group. Do not use the Web's public root bundle as a client CA.

Example configuration on the shared introducer, `hub.json`

```json
{
  "host": "central.example",
  "socket": "/run/psinode/socket",
  "ca": "/etc/chat/operators.pem",
  "cert": "/etc/chat/central.pem",
  "key": "/etc/chat/central.key",
  "listen": { "address": "10.0.0.2", "port": 9443 }
}
```

Example on each dialer, `node.json`. Set `host` to the local psinode's base domain, without a scheme, service prefix or port. Set `peers` to the remote connectors' HTTPS origins. A connector can have both `listen` and `peers`. One connection per pair suffices.

```json
{
  "host": "west.example",
  "socket": "/run/psinode/socket",
  "ca": "/etc/chat/operators.pem",
  "cert": "/etc/chat/west.pem",
  "key": "/etc/chat/west.key",
  "peers": ["https://central.example:9443"]
}
```

Start one connector per node in the directory containing its configuration, or use absolute paths and supervise it as a separate process.

```sh
node federate.mjs /etc/chat/node.json
```

The node's `roomlink` service takes operator requests at `POST /link` over its socket. It requires XHttp, refuses browser origins and delegates authorization to XAdmin. On a node that requires administrator authentication on its socket, set `authorizationFile` to the name of a private file containing the value of the local HTTP Authorization header. This value is read at startup and stays on that node. Restart the connector after rotation. Development nodes in this test accepted operator calls over their local sockets without a file. Never expose a development admin socket to the network.

## What crosses the links

1. The dialer polls at 750 ms plus request time and retries with backoff up to 15 seconds. The public network endpoint is `POST /chat/link/v1` over mutual TLS 1.3. A frame is typed binary PSSZ with media type `application/x-chat-link-v1`. The connector supplies its own 32-byte next-hop identifier only when talking to its local node. A remote server cannot choose that identifier or tell the connector where to dial.
2. [The service](discovery/rust/roomlink/src/mesh.rs) checks the chain ID. Advertisements contain the app account number, room, opaque member ID, ephemeral public key, absolute block-time expiration and hop distance. Keep the freshest route, then the shortest on ties. Preserve the original expiry across hops and avoid advertising a route back to its source. Direct local membership wins. A remote operator cannot change a live key for that address. Stale sessions can appear for up to 24 seconds of advancing chain time after a reload or partition.
3. Connection descriptions follow the live next hop for a member of the same app and room. Each hop checks the incoming route for the sender. Descriptions expire in 12 seconds. Failure or a temporary asymmetric route can drop an exchange. Browsers retry negotiation. The room overlay chooses at most eight WebRTC neighbors. Each application verifies its own data. Operators can observe room membership and the SDP they route, including possible network addresses. Account names, browser session secrets, orders, chats and signing keys have no fields in these discovery frames.
4. The service uses session storage. An operator can stop the connector to isolate new introductions while retaining local rooms. No new chain state or block messages are required. Block sync alone carries no Chat membership. STUN and TURN assist the browser in finding a usable network path after signaling.

## Bounds and tests

This is a pilot for cooperating operators. It has no automatic node enrollment or seed selection. Every connector sees public rosters, even for rooms without local clients. A full snapshot carries up to 2,048 advertisements and 32 queued signals, capped at 512 KiB. A node retains up to 2,048 remote routes and 128 outgoing signals. Routes and signals have an eight-hop limit. There are up to 16 configured upstreams and 128 inbound connections per listener. The listener limits exchanges per certificate to one per 300 ms. A congested graph can yield incomplete rosters. For larger deployments use room subscriptions, incremental updates and measured bandwidth limits before expanding admission. The operators are trusted for routing and availability. The protocol does not prove funds or prevent an admitted operator from announcing bogus members.

```sh
# Run against a disposable node with the package installed.
ROOMLINK_TEST_SOCKET=/run/psinode/socket ROOMLINK_TEST_HOST=west.example node --test *.test.mjs
```

To confirm the boundary, open the same public room on two domains, then stop the link, reload the pages and wait for 24 seconds of blocks plus one poll. Each should show only its local member. Reconnect through a third synced node with no browser. Allow time for fresh introductions and ICE. Check that both browsers have a WebRTC connection, then send a signed application message and verify that a different room does not receive it. No trade or on-chain action is needed for this check.

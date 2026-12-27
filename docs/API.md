# Chat APIs

Use the [plugin](../rust/chat-client-api/src/lib.rs) for conversations in Home. The [service](chat.rs) stores key records, sealed mail and a public room registry. The [query service](chat-rpc.rs) exposes a PQL interface for reading the network's records. A public room is a directory entry with members. Private group conversations have a separate membership log managed by the plugin.

## Reading the network

**@chat+1** serves requests for the Chat host. Obtain its binary schema with `GET /pql-schema`, compile the query against that schema using PSIO, and send the request bytes to `POST /pql` with the `application/octet-stream` content type. Decode the binary answer with the same schema and compiled query. Use the platform's AccountNumber scalar handler for account names. The [documented GraphQL schema](../rust/r-chat/query.graphql) describes the syntax for the compiler. There is no text GraphQL endpoint.

For example, compile the following public query to see whether an account has set up Chat.

```graphql
{
  headBlock
  time
  account(name: "alice") {
    exists
    keys { version setAt }
  }
}
```

| Fields | Access and semantics |
| --- | --- |
| `headBlock`, `time` | Public snapshot height and block time in seconds. Apply live updates from later blocks. |
| `keys`, `keysOf`, `account`, `accountsOf` | Public key directory. Batch reads accept up to 32 accounts in input order. An existing account may have no keys yet. |
| `room`, `rooms`, `featuredRooms`, `searchRooms` | Public registry. List pages use name order. Search matches the start of a room name. Featured rooms sort by member count, then creation time, and omit everyone. |
| `roomMembers`, `roomBans`, `isBanned` | Public membership and exclusion information. |
| `inbox`, `mail`, `myRooms` | Private to the requested account signed in directly to Chat. Requests through another app and sessions for a different host use public access only. |

For a private inbox page, compile this query with the intended account's session. Follow `pageInfo.hasNextPage` and use `endCursor` for the next `after` argument, even if expiry filtering leaves the page short.

```graphql
{
  inbox(user: "bob", first: 10) {
    nodes { id from sent expires size }
    pageInfo { hasNextPage endCursor }
  }
}
```

Read a sealed body through `mail(user, id)`. Acknowledged or expired deliveries disappear. Keep IDs as unsigned 64-bit values. PQL exposes keys and bodies in hex.

## Writing network state

See the [action and field annotations](chat.rs) for limits and authorization. Callers normally use the client plugin, which prepares the envelopes. A sender supplies the current key version to `setKeys` to prevent a stale rotation. The chain checks compressed key length and prefix. Clients must check public points before use.

A successful `send` returns a mail ID. Small envelopes travel in live events. The service retains a copy for each unacknowledged recipient until expiry or final acknowledgment. Only acknowledge successfully processed mail. A `signal` reaches connected readers and has no durable copy. Room roles, bans, handover, closure and bounded cleanup are independent of mailbox state.

## Calling the client plugin in Home

The [page entry](../ui/src/main.tsx) obtains the current app's plugin through the Supervisor. The [TypeScript contract](../ui/src/plugin.ts) maps each method to its arguments and result. The host owns the login binding. A page does not pick another caller by passing an account name.

```ts
import { clientPlugin } from "@psibase/common-lib";
import type { Methods, Events } from "./plugin";

const plugin = clientPlugin<Methods, Events>();
const state = await plugin.call("status", {});
const stop = plugin.on("changed", ({ conv }) => {
    // Refresh this conversation, or the whole list when conv is empty.
});
// On teardown
stop();
```

| Task | Calls and events |
| --- | --- |
| Set up an identity | Check `status`, read `settings_read`, and ask `make_seed_needed` before creating a seed. The page uses Vault to seal the seed and `settings_write` to save the sealed file. Call `unlock` locally. Ask before replacing mismatched public keys with `publish_keys`. Never log a seed. |
| Find people | Use `people` for matching accounts, `contacts_lookup` for permission status and `people_in_contacts` after the user requests contact lookup. `open_dm` returns the conversation ID. A person without keys may receive a knock before sealed delivery is possible. |
| Read conversations | Read `conversations`, `conversation`, `messages` and `attachment`. [Live plugin queries](../rust/chat-client-api/schema.graphql) also expose conversation, request and message views. These local views contain information the network query API cannot read. |
| Send or update a message | `send_text` stores a pending message locally. Observe changes and use `retry` on a failed message. Other calls include `set_draft`, `react`, `delete_for_me`, `mark_read`, `seen_at` and `typing`. |
| Manage requests and groups | `accept_request`, `decline_request` and `acknowledge_safety` record the user's decision. Use `create_group`, `add_members`, `remove_members`, `rename_group`, the group picture calls and `leave_group` for private groups. |
| Flush mailbox work | Listen for `changed` and `status` and reread the affected view. Handle `sync_wanted` by calling `sync` from the page, where the host can submit the pending transaction. |
| Connect different accounts | The [Supervisor adapter](../ui/src/rtc/supervised.ts) binds the authenticated account, instance and DTLS fingerprints to the plugin’s signed introduction. The sealed mailbox remains available without WebRTC. |
| Report a read | `mark_read` updates the user’s own state. For a visible direct conversation call the adapter’s `seen` with the peer, conversation and latest message ID. Supervisor checks the contact policy again on the separate receipt channel. The plugin checks the verified connection and addressee before `rtc_read` updates a tick. |
| Start or end a call | `call_start` takes a direct conversation and video flag. Use the returned token for `call_accept`, `call_decline` or `call_hangup`. Handle `call` events to display progress and verification. `call_send` carries outgoing packets. `call_in` receives Supervisor-authenticated control packets. |
| Connect media | [Direct media](../ui/src/rtc/direct-media.ts) exchanges descriptions through `call_sdp` only after acceptance. The [plugin](../rust/chat-client-plugin/src/calls.rs) signs and verifies both applied DTLS fingerprints, bound to the call ID. Only after verification may an explicit unmute or camera action start capture. |

Supervisor sends binary data with an eight-byte Chat channel ID prefix. A zero ID denotes an introduction. Only visible messages use the notification-eligible message kind. A read packet contains a 16-byte conversation ID and 16-byte message ID. Its sender and instance come from Supervisor. Receiving a message or opening a connection never implies presence.


## Shared history

[The plugin](../rust/chat-client-plugin/src/history.rs) opts into Supervisor replication using three persistent tables. Each row uses the Chat identity's storage seal. The table name and opaque primary key are authenticated. A network node has no plaintext copy of this history. Device discovery and transport belong to Supervisor. Chat opens a peer channel only to a different account.

| Table | Granularity | Purpose |
| --- | --- | --- |
| `shared/v1/History` | One row per original sender and message ID | Signed, sealed texts, attachments, missed calls and group operations. A deletion replaces the packet with an encrypted empty marker. |
| `shared/v1/HistoryPage` | Up to 128 IDs per writer and page | A compact encrypted index lets a returning reader skip old message bodies and attachments. The writer updates its page, packet, local replay marker and local append position atomically. |
| `shared/v1/Marks` | One row per originating device and state key | Read times, delivery ticks, reactions, drafts, request decisions, deletion and other account state. Independent writers preserve Chat's earliest read, latest reaction and logical clock rules across offline edits. |

Home can hold incoming call invitations while Chat is inactive. No media connection is opened by the history sync. On unlock, Chat reads the marks and compact index, then checks new envelopes against pinned sender keys, recipient slots, conversation membership and signed message IDs. A missing packet leaves the reader cursor behind it so a later delivery can fill the gap. An unlocked instance handles `shared_changed(table, keys)` by rereading the affected keys and updating its views. A shared delivery does not send a new receipt or a new copy of the message. The page's `sync` method handles pending mailbox transactions only.

Device IDs, key pins, credentials, pending sends, replay markers, reader positions and local view indexes stay on that device. Reading old messages from another account still requires a verifiable sender key at the original version. A fresh device may need access to the network's key directory. An unsent message waiting on a recipient's first Chat key remains local until it can be sealed. Two devices that never overlap online have no direct transfer path. These tables start fresh and contain no reader for the previous device-local layout.

The current [published message schema](../site/message-schema) omits the private device reconciliation calls and frames from the original design notes. The plugin's `channels` list now describes peer accounts only. Home reports same-account device status.

# Chat APIs

Use the [plugin](../rust/chat-client-api/src/lib.rs) for conversations in Home. The [service](chat.rs) stores key records, sealed mail and a public room registry. The [query service](chat-rpc.rs) exposes a PQL interface for reading the network's records. A public room is a directory entry with members. Private group conversations have a separate membership log managed by the plugin.

## Direct message alerts in Contacts

Open a person's Chat controls in Contacts in Home or clpsi. **Mute direct alerts** removes that person's conversation from future Home notices and the badge count. Turning off **Show message previews** replaces the text in new direct notices with “New message”. Requests always hide their text. Both settings take effect the next time Chat evaluates its badge. Unread markers inside Chat, group conversations and delivery continue as usual. Reset a field to restore its default. Alerts and previews start enabled.

**Direct conversation** shows the current local status. A locked Chat stays locked. Reading the status never opens a conversation, fetches keys or starts mailbox synchronization.

Chat owns the [PSSZ provider](../rust/chat-client-plugin/src/per_contact.rs). Its own view and the Contacts plugin acting for the Contacts view can use `contact_schema`, `contact_settings`, `set_contact_setting` and a `live` query for the selected account. Local storage is scoped to the chain, user and Chat plugin. These preferences are available before the seed is unlocked and are separate from the sealed, synchronized chat history. Chat can apply them without permission to read any address book fields.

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
| Synchronize | Listen for `changed` and `status` and reread the affected view. Handle `sync_wanted` by calling `sync` from the page, where the host can submit the pending transaction. |
| Connect devices | [Peer routing](../ui/src/peer.ts) bridges authenticated Home messages to `peer_in` and `peer_send`. The [RTC adapter](../ui/src/rtc/live.ts) handles data-channel negotiation and events. The mailbox remains available without WebRTC. |

Voice and video signaling methods `call_start`, `call_accept`, `call_decline`, `call_hangup` and `call_sdp` currently return an unsupported-operation error in the [plugin implementation](../rust/chat-client-plugin/src/lib.rs). Browser tests exercise the controls with simulated call state. They do not establish a live media call.

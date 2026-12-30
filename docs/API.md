# Chat APIs

Use the [plugin](../rust/chat-client-api/src/lib.rs) for conversations in Home. The [service](chat.rs) stores key records, sealed mail and a public room registry. The [query service](chat-rpc.rs) exposes a PQL interface for reading the network's records. The original named room registry holds directory entries and members. App-scoped public rooms have separate message timelines. Private group conversations have a separate membership log managed by the plugin.

## Public rooms for other apps

A room belongs to a service account on the current chain. The owner and a local slug form the address, such as `oply/lobby`. Open `/rooms/oply/lobby` in Chat to view it. This feature is independent of the named room directory and private inbox. No membership, seed, contacts permission or install-time room declaration is required. An empty subscription has no storage cost on chain.

The client API is in [rooms.rs](../rust/chat-client-api/src/rooms.rs). Use the same binding in Home and clpsi. For a client plugin handling a request from its own view, the following calls open and release a subscription, then publish one line.

```rust
use chat_client_api::rooms;
let mut feed = rooms::messages("oply", "lobby");
if let Some(item) = feed.next().await {
    let snapshot: rooms::Page = psio::from_pssz(&item?.answer)?;
    // Present snapshot.messages in sequence order.
}
drop(feed);
let receipt = rooms::get_or_create_post("lobby".into(), text).await?;
```

The caller keeps its LiveQuery alive while the user is viewing the room. The query bytes are the version marker `AR01` followed by a PSSZ pair of owner and room strings. Each answer is a PSSZ `Page` containing existence, closure and up to 64 posts. Chat subscribes with prepared binary PQL and refreshes after a matching public `AppRoomChanged` event. The subscription ends with the requesting view. Public queries never unlock private conversations.

For the owner path, the helper asks Chat to review the outgoing text and signs a single `postRoom(room, text, proof)` action at the calling service through the normal host. The service validates the room name and its posting policy. It forwards `postAppRoom(room, get_sender(), text, proof)` to Chat. Chat takes ownership from the calling service and verifies the exact top-level action signed by the author. The first successful post creates the room atomically. Rejected posts leave no room behind.

To post in another service’s existing room, call the [Rust helper](../rust/chat-client-api/src/rooms.rs) from your plugin. Add Chat in Home so it can display its approval sheet.

```rust
let receipt = rooms::post_to_room("oply".into(), "lobby".into(), text).await?;
```

The helper opens a shared transaction and sends Chat a PSSZ `request_room_post(owner, room, text, proof)`. The broker identifies the open transaction on each delivery, including approval retries. Chat checks the text, then shows the caller’s account, author, destination and exact message on its own approval page. Cancel drops the transaction. Post lets Chat add one `postRoomAs` action using `Allowed::Once`. The caller submits the transaction. The returned string is its ID where available. Some browser hosts return an empty string on success. Use the room feed to confirm the posted line. Chat consumes the decision before adding the action. Requests expire after two minutes and are discarded on sign-in changes. No standing grant is stored.

The caller and author come from the broker. The owner’s `checkRoomPost(room, author, text)` enforces its policy. Only the owning service can produce an owner-attributed post. For foreign posts the author signs the originating app’s name. A manually constructed transaction can claim a foreign source, so treat that label as the signer’s statement. The raw `post_to_room` plugin method remains for Chat’s own view and clients with native transaction confirmation. Browser integrations should use the helper above. Rebuild older foreign callers with this version of the binding. Room owners should rebuild with the new proof argument on both actions.

The owner authorizes `banAppRoom`, `dropAppPost` and `closeAppRoom`. Bans and closure apply to every posting path. The timeline accepts one line up to 240 UTF-8 bytes. Allow three seconds between posts and thirty seconds to repeat the last one. Older and removed posts may remain in public transaction history. Never send private information to this API.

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
| `appRoom`, `appRoomBanned` | Service-owned public timelines and posting bans. |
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

### Authenticated public post evidence

A service can call Chat’s read-only `getAppPost(owner, room, id)` action using PSSZ. The result is an optional public row with the owner, room, unsigned 64-bit post ID, signing account, origin, block time in seconds, stored message, optional 32-byte posting transaction ID and optional PSSZ proof bytes. Existing posts created before transaction tracking have no transaction ID. The author signed the matching post action. The owner relay is checked by Chat, while a different origin is declared in the signed action.

The report link is `/rooms/<owner>/<room>#post-<id>`. Only the latest 64 public rows remain available and the room owner can remove a post. Resolve and check the author when accepting the report and retain the returned evidence for the authorized reviewers. A missing row cannot be reconstructed from a client quotation. This API cannot read encrypted messages.

Each public post and reply has an independent Vault K1 signature from the originating app. Chat checks it against the author's current public root in Contacts. The regular signed transaction still authorizes submission. Earlier public posts keep their original proofs.

After `prepare_room_post(room, text)` checks the text, the caller signs it using [statement.rs](../rust/chat-client-api/src/statement.rs). Forward the resulting 84 bytes unchanged in `postRoom(room, text, proof)` and `postAppRoom(room, get_sender(), text, proof)`. In a foreign room, send the signed line through the Chat consent flow. Chat binds each decision to that exact proof and transaction.

The first 16 bytes of the proof are a random message ID. The remaining 68 are the little-endian Vault root version and compact K1 signature. Pass the context `chat.public-message.v1` and the PSSZ tuple `(owner: u64, room: String, author: u64, via: u64, target: u64, nonce: [u8; 16], text: String)` to `statement::verify_at`. The app argument must be the expected origin. Trim once before signing and use zero for a top-level post. Vault binds the author, chain, app and context. Status 1 means current, 2 identifies an older key without proving when it signed, and 0 means invalid. Private Chat statements use a separate context and stay inside the encrypted envelope.

The row’s proof is the PSSZ pair `(target: u64, proof: Vec<u8>)`. Older posts may lack it. The ordinary feed omits these bytes. Retain this pair and the transaction ID with the report while the post is available.

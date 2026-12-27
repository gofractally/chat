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

Read a sealed body through `mail(user, id)`. Acknowledged or expired deliveries disappear. Keep IDs as unsigned 64-bit values. PQL returns keys and sealed bodies as byte vectors. The prepared heads query omits the body.

## Writing network state

See the [action and field annotations](chat.rs) for limits and authorization. Callers normally use the client plugin, which prepares the envelopes. A sender supplies the current key version to `setKeys` to prevent a stale rotation. The chain checks compressed key length and prefix. Clients must check public points before use.

A successful `send` returns a mail ID. Small envelopes travel in live events. The service retains a copy for each unacknowledged recipient until expiry or final acknowledgment. Only acknowledge successfully processed mail. A `signal` reaches connected readers and has no durable copy. Room roles, bans, handover, closure and bounded cleanup are independent of mailbox state.

## Calling the client plugin in Home

The [page entry](../ui/src/main.tsx) obtains the current app's plugin through the Supervisor. The [TypeScript contract](../ui/src/plugin.ts) maps each method to its arguments and result. The host owns the login binding. A page does not pick another caller by passing an account name.

```ts
import { clientPlugin } from "@psibase/common-lib";
import type { Calls, Signals } from "./page";

const plugin = clientPlugin<Calls, Signals>({transport: "pssz", bytes: "binary"});
const state = await plugin.call("status", {});
const stop = plugin.on("changed", ({ conv }) => {
    // Refresh the conversation identified by the 16 bytes in conv.
});
// On teardown
stop();
```

[The binary interface](../rust/chat-client-api/src/lib.rs) uses fixed 16-byte conversation, message, call and device identifiers. Shared GraphQL output records use byte vectors for these fields because the query codec uses lists. A device ID is empty before first unlock. Channel IDs are eight bytes. Picture digests are 32 bytes. A picture change has a separate optional `picture_hash` field. Removal leaves it absent. IDs become display keys in [the view adapter](../ui/src/page.ts). Media, sealed data and peer payloads stay binary. Text routes, opaque cursors, browser SDP and Supervisor instance labels have their own formats.

Chat passes exactly 32 seed bytes to Vault under the name `identity`. The sealed PSSZ record contains the version, 12-byte nonce and authenticated ciphertext. An invalid file is unreadable and never counts as an absent file. Use a fresh development profile with this format.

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

The [peer transport schema and framing rules](Transport.md) cover direct channels, public room frames and local notification payloads. Supervisor sends binary data with an eight-byte Chat channel ID prefix. A zero ID denotes an introduction. Only visible messages use the notification-eligible message kind. A read packet contains a 16-byte conversation ID and 16-byte message ID. Its sender and instance come from Supervisor. Receiving a message or opening a connection never implies presence.


## Public rooms

The registry stores names, roles, membership, exclusions and policy. Public posts and image blocks travel between peers. A member can read and copy the contents. A local mute hides and stops forwarding that account's posts on this device.

The client plugin uses [prepared PQL](../rust/chat-client-plugin/src/room_pql.rs) with PSSZ parameters and responses. The `r-chat` test `room_pql_is_prepared_from_this_schema` compares all four operations with the current query schema. Run that test with `PSIO_WRITE_FIXTURES=1` to regenerate the operations and [SDL](../rust/r-chat/query.graphql) following a schema edit.

| Plugin methods | Contract |
| --- | --- |
| `rooms`, `room` | Use a room-name prefix, `mine` and a page cursor, or one exact name. Each card includes `joined`, `banned`, `images`, `slow`, `work_target`, `work_since` and `work_revision` for the signed-in user. The network reserves `everyone` and creates it empty through `@chat.init`. A member must join explicitly. Publishing keys or holding an administrator role grants no relay access. |
| `room_create`, `room_join`, `room_leave` | Submit the corresponding registry action. Prior key publication is required. |
| `room_ban`, `room_policy` | Administrators may ban or unban one account, allow images and set slow mode from 0 through 86,400 seconds. A ban removes membership. An unbanned user joins again. An absent policy means images allowed and slow mode off. |
| `room_peers`, `room_eligible` | The caller must be a current member of this exact room. A fresh random cursor samples up to 50 other members from the room’s 160-bit account-name hash index, wrapping once and checking at most 200 rows. The plugin removes local mutes. Membership, signing key and ban checks come from the same registry read. |
| `room_routes` | Pass `name` and 1–12 candidate `accounts`. One prepared `roomAccess` read checks the caller and candidates. Returns the original spelling of each eligible destination in input order, omitting the caller, duplicates, mutes, exclusions and accounts without keys. Membership is checked again for each batch. |
| `room_mute`, `room_mutes` | Set or list up to 1,024 muted accounts on this device. The mute list is local to the signed-in account. |
| `room_post` | Supply UTF-8 `text` bytes, an optional `reply_to` and an optional image descriptor. For a local reply the parent must have a 16-byte ID and be retained and readable in this room before signing. A remote reply may arrive before its parent during paged history retrieval. The plugin signs and retains the post. Text is bounded to 2,000 bytes and may be empty only with an image. |
| `room_set_work`, `room_report_work` | An admin configures `name, target` (0 disables, otherwise up to 10,000 events/second) and reports `name, bucket, posts` for the last complete UTC 30-second bucket. |
| `room_work`, `room_work_head` | Use a UTF-8 byte array for the name (`name` and `room`, respectively) to select binary transport. Quote arguments also include `account`, `revision` and `window`. Zero selects the current values. The head returns the local author's previous spend as 16 bytes. |
| `room_post_reserved` | Same as `room_post` with the additional 41-byte `receipt`. See [issue and spend](TANGLE.md). |
| `room_react` | Supply `room`, target ID `reply_to`, `reaction` (1–6 add, 129–134 clear) and `receipt` (empty when work is disabled). Returns the signed event. |
| `room_tips`, `room_missing` | Supply `room` and, for missing references, `limit`. Returns a bounded list of IDs. The plugin emits `room_rejected` with `room, id` on late invalidation. |
| `room_follow`, `room_follows` | Set a device-local preference with `room, enabled` or list currently eligible followed room names. The caller must also hold Home's background page permission to restore them. |
| `room_remember_live` | Verifies the same signed envelope as `room_remember`. Use only for new live deliveries. Atomically records the message and any unread mention, then emits `room_mention {room, id, author}`. History uses `room_remember`. |
| `room_badges`, `room_unread`, `room_seen` | Read nonzero `{room, count}` pairs, read one room's count or mark that room seen. The returned `RoomPost.mentioned` flag is computed for the local account. |
| `room_verify`, `room_remember` | Pass the exact signed envelope as `bytes` and the authenticated sending peer as `from`. Both verify the author and the relay. Run the Wasm verifier on incoming receipts between the two calls. Only `room_remember` persists. Same ID and bytes are idempotent. A conflicting ID fails. |
| `room_range`, `room_get` | Read eligible posts newest first, up to 32 per page, or by binary ID. Start with `before_ms: 0`, `before_tick: 0` and an empty `before_id`. Continue strictly below the last signed timestamp, logical counter and 16-byte ID. A positive timestamp with an empty ID excludes all posts at that millisecond. |
| `room_image_put`, `room_image` | Address by room and retained post ID. The plugin checks the signed CIDv1 raw SHA-256 digest, length (1–262,144 bytes) and PNG, JPEG or WebP signature. It reads only the local blockstore. |
| `room_usage` | Reserved bytes of the device's 16 MiB public history budget for this account, across rooms. Includes envelope, index allowance and signed image sizes before download. Identical blocks are stored once, with a conservative reservation per reference. Eviction drops oldest posts and deletes unreferenced blocks. |

A `RoomPost` carries 16-byte IDs in `id`, `parents` and optional `reply_to`. The view formats them for indexing and navigation. `observed_ms` is the local observation. `at_ms, tick, id` sort the signed record. `pending` identifies missing context. `spent_at` gives chain seconds for a reservation, otherwise zero. `reaction` is zero for ordinary posts. `reactions` is a local UI projection of signed operations. The envelope, image CID, binary method arguments and image data are `Uint8Array`. Relay the original signed envelope. Recreating it from display fields loses the signature.

Slow mode compares the signed timestamp against retained posts by the same author in the room, both before and after the proposed timestamp. This applies equally to local sends, relayed posts and older pages. It is a peer-enforced spacing rule. Clocks and retained history vary between peers, and a sender can choose a historical timestamp. Receivers reject posts dated before the room was created or more than two minutes into the future. The service neither orders public posts nor proves when the author actually sent them.

## Shared history

Each [state entry](../rust/chat-core/src/wire.rs) pairs a typed `StateKey` with a typed `StateValue`. The key distinguishes drafts, consent, safety, deletion, message timestamps, delivery and read receipts, reactions and knocks. Device counters, writer IDs and deletion stamps keep their earlier ordering rules.

[The plugin](../rust/chat-client-plugin/src/history.rs) opts into Supervisor replication using three persistent tables. Each row uses the Chat identity's storage seal. The table name and opaque primary key are authenticated. A network node has no plaintext copy of this history. Device discovery and transport belong to Supervisor. Chat opens a peer channel only to a different account.

| Table | Granularity | Purpose |
| --- | --- | --- |
| `shared/v1/History` | One row per original sender and message ID | Signed, sealed texts, attachments, missed calls and group operations. A deletion replaces the packet with an encrypted empty marker. |
| `shared/v1/HistoryPage` | Up to 128 IDs per writer and page | A compact encrypted index lets a returning reader skip old message bodies and attachments. The writer updates its page, packet, local replay marker and local append position atomically. |
| `shared/v1/Marks` | One row per originating device and state key | Read times, delivery ticks, reactions, drafts, request decisions, deletion and other account state. Independent writers preserve Chat's earliest read, latest reaction and logical clock rules across offline edits. |

Home can hold incoming call invitations while Chat is inactive. No media connection is opened by the history sync. On unlock, Chat reads the marks and compact index, then checks new envelopes against pinned sender keys, recipient slots, conversation membership and signed message IDs. A missing packet leaves the reader cursor behind it so a later delivery can fill the gap. An unlocked instance handles `shared_changed(table, keys)` by rereading the affected keys and updating its views. A shared delivery does not send a new receipt or a new copy of the message. The page's `sync` method handles pending mailbox transactions only.

Device IDs, key pins, credentials, pending sends, replay markers, reader positions and local view indexes stay on that device. Reading old messages from another account still requires a verifiable sender key at the original version. A fresh device may need access to the network's key directory. An unsent message waiting on a recipient's first Chat key remains local until it can be sealed. Two devices that never overlap online have no direct transfer path. These tables start fresh and contain no reader for the previous device-local layout.

The current [published message schema](../site/message-schema) omits the private device reconciliation calls and frames from the original design notes. The plugin's `channels` list now describes peer accounts only. Home reports same-account device status.

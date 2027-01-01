// PsiDE API annotations. Names and fields are checked against the compiled ABI.

/// Create the network room everyone if absent, together with its policy record. Further calls preserve the existing room, including its administrators and settings.
/// @action init
/// @auth Only the Chat service account.
/// @emits RoomChanged on first creation.
/// @return No return value. Invalid requests abort the action.
fn init() {}

/// Publish or rotate the sender's two public keys atomically. A successful write increments the version and keeps the replaced keys in the same record as an earlier version. The eight newest versions are kept and the oldest is dropped. Two limits follow and are not mended here: once a version is dropped, a device that joins a public room later can check nothing its account signed under it, so that account's earlier room messages, and the deletes and pins it made as an administrator, are gone for that device (eight publications do this, and nothing but the transaction cost limits them); and whoever holds the private half of a replaced version can still sign room notes dated into that version's time, which a later device believes where the account was an administrator then, at no rate limit. Clients must validate points before use. Never submit private keys or a seed.
/// @action setKeys
/// @param expectVersion Current on-chain version, or 0 on first publication. A stale version rejects the update.
/// @param encKey Encryption public key, 33 compressed P-256 bytes beginning with 02 or 03.
/// @param signKey Signing public key in the same compressed format.
/// @auth The sender can only publish its own keys.
/// @emits KeysChanged broadcasts the two keys and new version.
/// @return No return value. Invalid requests abort the action.
fn setKeys() {}

/// Store an opaque sealed envelope for offline delivery. Removes at most two expired mails first. Clients should use the plugin to seal the message.
/// @action send
/// @param to One to 32 distinct recipient accounts with Chat keys. Self-delivery is allowed.
/// @param ttl Lifetime in seconds from 60 to 2592000. Zero selects the 30-day default.
/// @param body One to 16384 sealed bytes. Supply the bytes as hex in action JSON.
/// @auth The sender and every recipient must have Chat keys.
/// @emits Mail reaches recipients. Bodies up to 1536 bytes travel in the event. Fetch larger ones with mail(user, id).
/// @return The newly allocated unsigned 64-bit mail ID.
fn send() {}

/// Confirm receipt after saving the message locally. Each ID must still be addressed to the sender. The last acknowledgment removes the stored header and body.
/// @action ack
/// @param ids One to 64 distinct mail IDs. Keep their full 64-bit precision.
/// @auth The recipient acknowledging its own inbox.
/// @emits Acked informs the recipient's devices of the acknowledged IDs.
/// @example {"ids":["42"]}
/// @return No return value. Invalid requests abort the action.
fn ack() {}

/// Delete expired mails and their remaining inbox rows in expiry order. Queries already hide expired mail.
/// @action sweep
/// @param n Maximum mails to remove, from 1 to 32.
/// @auth Any account.
/// @example {"n":8}
/// @return No return value. Invalid requests abort the action.
fn sweep() {}

/// Relay a short sealed packet to connected readers without storing it. Offline readers cannot recover the packet through the inbox.
/// @action signal
/// @param to One to 64 distinct reader accounts.
/// @param data One to 1900 bytes sealed by the client.
/// @auth The sender must have Chat keys.
/// @emits Signal reaches the listed accounts.
/// @return No return value. Invalid requests abort the action.
fn signal() {}

/// Register a public room and make the sender its creator, first administrator and first member. Its policy record starts at the creation block with default settings and the creator in the only seat. A closed name is reusable only after all old memberships and bans are removed.
/// @action createRoom
/// @param name Unused name of 3 to 32 lowercase ASCII letters, digits or hyphens. Start with a letter. No trailing or doubled hyphen. The name everyone is reserved.
/// @param title Single line of 1 to 64 UTF-8 bytes.
/// @param description Single line of at most 160 UTF-8 bytes. May be empty.
/// @param picture Binary content ID of a picture in Files, exactly 36 bytes, or empty to omit.
/// @param accent Hue in degrees from 0 to 359.
/// @param keeper Optional account with Chat keys. Currently stored as metadata only.
/// @auth The sender must have Chat keys.
/// @emits RoomChanged and RoomMember update the registry. RoomMembership notifies the creator.
/// @example {"name":"project-room","title":"Project","description":"","picture":"","accent":165,"keeper":null}
/// @return No return value. Invalid requests abort the action.
fn createRoom() {}

/// Replace all room presentation fields and the keeper together. Clients show the network name and logo for everyone even when its stored title and picture change.
/// @action editRoom
/// @param name Exact room name in the registry.
/// @param title Single line of 1 to 64 UTF-8 bytes.
/// @param description Single line of at most 160 UTF-8 bytes. May be empty.
/// @param picture Binary content ID of a picture in Files, exactly 36 bytes, or empty to omit.
/// @param accent Hue in degrees from 0 to 359.
/// @param keeper Optional account with Chat keys. Currently stored as metadata only.
/// @auth A current room administrator.
/// @emits RoomChanged updates the public room record.
/// @return No return value. Invalid requests abort the action.
fn editRoom() {}

/// Replace the full administrator list. The creator stays on it until ownership changes. A changed set of administrators takes one place in the room's policy log, however many seats it gives and takes, and is rejected when no place is free in the 24 hours before the call (see setTalkPolicy). A call by the creator that only removes administrators is never rejected for that reason, though it takes a place. Reordering the same administrators takes none.
/// @action setAdmins
/// @param name Exact room name in the registry.
/// @param admins One to 16 distinct members including the creator. The everyone room has no member rows and permits any accounts.
/// @auth A current room administrator.
/// @emits RoomChanged updates the public room record.
/// @return No return value. Invalid requests abort the action.
fn setAdmins() {}

/// Transfer control to another current administrator. The outgoing creator stays an administrator.
/// @action handOver
/// @param name Exact room name in the registry.
/// @param to Administrator taking over. Must differ from the current creator.
/// @auth Only the current room creator.
/// @emits RoomChanged updates the public room record.
/// @return No return value. Invalid requests abort the action.
fn handOver() {}

/// Add the sender to a public room and record the block time of joining. A repeated join is rejected. Everyone already belongs to the network room.
/// @action joinRoom
/// @param name Open room other than everyone.
/// @auth A nonmember with Chat keys who is not banned.
/// @emits RoomMember updates the public count. RoomMembership notifies the joining account.
/// @return No return value. Invalid requests abort the action.
fn joinRoom() {}

/// Remove the sender's membership and administrator role if held. An administrator's departure gives up its seat. That takes one place in the room's policy log and is never rejected for the number of places taken that day, though it counts among them for every change asked after it (see setTalkPolicy). A creator must first transfer control or close the room.
/// @action leaveRoom
/// @param name Joined room other than everyone.
/// @auth A member other than the creator.
/// @emits RoomMember and RoomMembership record departure. RoomChanged reflects any administrator change.
/// @return No return value. Invalid requests abort the action.
fn leaveRoom() {}

/// Prevent an account from joining. Removes an existing membership immediately. A room can have up to 1024 bans.
/// @action ban
/// @param name Exact room name in the registry.
/// @param account Account to exclude. Remove any administrator role first. An existing ban cannot be added twice.
/// @auth A current room administrator.
/// @emits RoomBan reports the ban and updated counts. RoomMembership notifies a removed member.
/// @return No return value. Invalid requests abort the action.
fn ban() {}

/// Lift an existing ban. The account may join again and does not automatically regain membership.
/// @action unban
/// @param name Exact room name in the registry.
/// @param account Currently banned account.
/// @auth A current room administrator.
/// @emits RoomBan reports the removal and updated counts.
/// @return No return value. Invalid requests abort the action.
fn unban() {}

/// Hide the room and its lists immediately. Deletes the room's policy record and up to 64 membership and ban rows, members first. Use sweepRoom for any remainder. A room created later under the same name starts a new policy log.
/// @action closeRoom
/// @param name Open room other than everyone.
/// @auth Only the current room creator.
/// @emits RoomChanged announces closure.
/// @return No return value. Invalid requests abort the action.
fn closeRoom() {}

/// Set the rules a public room applies to its members' messages. Messages are never stored on chain. Each device checks them against this record as it stood at the message's own date. A change of adminsOnly, wait or timer takes one place in the room's log of 64 changes. A change is rejected once 8 places were taken in the 24 hours before the call; where an administrator other than the creator asks, once 4 were taken in that time, whoever took them. Two changes take a place and are never rejected for this: an administrator's own leaving, and a setAdmins call by the creator that only removes administrators. So 24 hours can hold more than 8 places (at most 23: 8, and one for each of the 15 seats beside the creator's), each of them counts among the places taken for the changes asked after it, and the log reaches back to the room's creation or at least two days before its newest change, eight days where no seat ends. Once 8 places were taken in 24 hours, other administrators' leavings among them, the creator's changes of these settings and its additions of administrators wait until fewer than 8 places lie in the 24 hours before the call. Removing the administrators is never rejected and keeps them from taking more places; that removal is itself one of the places counted, so the wait is no shorter for it. The interval takes no place and is never rejected for that reason. Settings already in force change nothing.
/// @action setTalkPolicy
/// @param name Exact room name in the registry.
/// @param adminsOnly True when only administrators write messages. A member can still take back its own message.
/// @param wait Seconds a new member waits after joining before it writes, at most 30 days. Zero for none.
/// @param timer Seconds after which a message ends. Zero for never.
/// @param effort Proof-of-work bits asked of each message. Must be 0 until work is switched on.
/// @param every Milliseconds between one writer's messages after a burst of ten, at most one hour. Zero means one second.
/// @auth A current room administrator.
/// @emits RoomChanged repeats the public room record so that holders of the room read its policy again. Nothing is emitted when nothing changed.
/// @example {"name":"project-room","adminsOnly":false,"wait":30,"timer":0,"effort":0,"every":1000}
/// @return No return value. Invalid requests abort the action.
fn setTalkPolicy() {}

/// Remove remaining member and ban rows after closure. Repeat until the name can be reused. An open room cannot be swept.
/// @action sweepRoom
/// @param name Name of the closed room.
/// @param n Maximum rows to delete, from 1 to 64.
/// @auth Any account.
/// @example {"name":"project-room","n":64}
/// @return No return value. Invalid requests abort the action.
fn sweepRoom() {}

/// Look up a single public post accepted by Chat. This lookup never reads sealed mail.
/// @action getAppPost
/// @param owner The service that owns the room.
/// @param room Room slug within the owner's namespace.
/// @param id Exact room-local sequence number.
/// @auth Anyone can read a public post. No membership required.
/// @return The authenticated AppPost, or no value for a missing, removed or expired post.
fn getAppPost() {}

/// Post a public line as the signed author. The first post creates a timeline owned by the calling service. Each room retains at most 64 posts. Transaction history remains public.
/// @action postAppRoom
/// @param room Local slug of 3 to 32 lowercase letters, digits or hyphens. Start with a letter. No trailing or doubled hyphen.
/// @param author Signer of the matching top-level postRoom action to the service.
/// @param text One line of 1 to 240 UTF-8 bytes. Wait three seconds between posts and thirty before repeating the last line.
/// @param proof A 16-byte message nonce, 4-byte Vault root version and 64-byte K1 signature over this exact public statement.
/// @auth The sender is the owning service. The signed postRoom action must match the room and text exactly.
/// @emits AppRoomChanged identifies the public timeline to refresh.
/// @return No return value. Invalid requests abort the action.
fn postAppRoom() {}

/// Publish to an existing room from a different app. Chat asks for permission before submitting. The owner checks its policy with checkRoomPost before publication.
/// @action postRoomAs
/// @param owner The service that controls the room.
/// @param room Local room slug under owner.
/// @param via The originating application named in the signed action. Only the owner's relay can use its own attribution.
/// @param text One public line of 1 to 240 UTF-8 bytes. Subject to the same exclusions and posting limits as postAppRoom.
/// @param proof A 16-byte message nonce, 4-byte Vault root version and 64-byte K1 signature over this exact public statement.
/// @auth The author signs the direct Chat action. The originating app cannot select another author.
/// @emits AppRoomChanged identifies the public timeline to refresh.
/// @return No return value. Invalid requests abort the action.
fn postRoomAs() {}

/// Reply from Chat to an active public post. The room owner checks the text with checkRoomPost. The original post may later leave the room's 64-post window.
/// @action replyRoom
/// @param owner The service that controls the room.
/// @param room Local room slug under owner.
/// @param target Sequence number of an active post in this room.
/// @param text One public line of 1 to 240 UTF-8 bytes. Replies and other posts share the same posting limits.
/// @param proof A 16-byte message nonce, 4-byte Vault root version and 64-byte K1 signature over this exact public statement.
/// @auth The author signs a direct Chat action including the target. The originating app is Chat.
/// @emits AppRoomChanged identifies the public timeline to refresh.
/// @return No return value. Invalid requests abort the action.
fn replyRoom() {}

/// Set, replace or remove your public reaction to a post. Each post can have reactions from up to 128 distinct accounts.
/// @action reactRoom
/// @param owner The service that controls the room.
/// @param room Local room slug under owner.
/// @param target Sequence number of an active post in this room.
/// @param emoji Reaction code from 1 to 6, or 0 to remove your reaction.
/// @auth The reacting account signs a direct Chat action. The room must be open and the signer must be allowed to post.
/// @emits AppRoomChanged when the reaction changes.
/// @return No return value. Selecting the existing value has no effect. Invalid requests abort the action.
fn reactRoom() {}

/// Pause posting in a public app room or reopen it. Existing posts, bans and sequence numbers survive closure.
/// @action closeAppRoom
/// @param room Room slug under the sender's service account.
/// @param closed True to close, false to reopen.
/// @auth The owner only.
/// @emits AppRoomChanged when the state changes.
/// @return No return value. Invalid requests abort the action.
fn closeAppRoom() {}

/// Change an account's ability to post in the service's public room. The room can have up to 1024 banned accounts.
/// @action banAppRoom
/// @param room Room slug under the sender's service account.
/// @param account Account to ban or unban.
/// @param banned True to ban, false to unban.
/// @auth The owner only.
/// @emits AppRoomChanged when the ban changes.
/// @return No return value. Invalid requests abort the action.
fn banAppRoom() {}

/// Remove a post from the active public timeline. This cannot erase transaction history.
/// @action dropAppPost
/// @param room Room slug under the sender's service account.
/// @param id Room-local post sequence number.
/// @auth The owner only.
/// @emits AppRoomChanged identifies the timeline to refresh.
/// @return No return value. Invalid requests abort the action.
fn dropAppPost() {}

/// Psibase account identifier. Use the account name in action JSON. PQL clients need the AccountNumber scalar handler for names.
/// @type AccountNumber
struct AccountNumber;

/// Public key directory entry for one account: the keys in force and the versions they replaced.
/// @type Keys
/// @field account Key owner.
/// @field version Increments from 1 on each successful publication.
/// @field enc_key Compressed P-256 encryption public key.
/// @field sign_key Compressed P-256 signing public key.
/// @field set_at Publication block time in seconds. A public room message under these keys is refused when it is dated more than 120 seconds before this time.
/// @field earlier Up to seven replaced versions, oldest first. A public room message names the version that signed it and is checked against that version.
struct Keys;

/// One replaced version of an account's keys, exactly as its record published it.
/// @type KeyRow
/// @field version Version number of these keys.
/// @field enc_key Compressed P-256 encryption public key.
/// @field sign_key Compressed P-256 signing public key.
/// @field set_at Publication block time in seconds. The next version's time is when these keys were replaced, and they sign nothing dated from then on. A version also signs nothing dated more than 120 seconds before its own publication time.
struct KeyRow;

/// Singleton sequence for mail delivery.
/// @type Counter
/// @field last Most recently assigned mail ID. Deletion does not recycle it.
struct Counter;

/// Delivery metadata retained until expiry cleanup or the last acknowledgment.
/// @type MailHead
/// @field id Network mail ID.
/// @field from Sender account.
/// @field sent Block time at submission in seconds.
/// @field expires First block time in seconds when queries hide this mail.
/// @field size Length of the sealed body in bytes.
/// @field to Remaining recipients that have not acknowledged the mail.
struct MailHead;

/// Payload stored separately from its delivery metadata.
/// @type MailBody
/// @field id Matching MailHead ID.
/// @field body Opaque sealed bytes exactly as submitted.
struct MailBody;

/// Index entry for one unacknowledged delivery.
/// @type Inbox
/// @field to Recipient account.
/// @field id Mail ID ordered within this recipient's inbox.
struct Inbox;

/// Registry entry for a public room. Joining a room and joining an encrypted private group are different operations.
/// @type Room
/// @field name Unique room name.
/// @field title Single line of 1 to 64 UTF-8 bytes.
/// @field description Single line of at most 160 UTF-8 bytes. May be empty.
/// @field picture Binary content ID of a picture in Files, exactly 36 bytes, or empty to omit.
/// @field accent Hue in degrees from 0 to 359.
/// @field keeper Optional account with Chat keys. Currently stored as metadata only.
/// @field creator Account that controls handover and closure.
/// @field admins Current administrators including the creator.
/// @field public Public visibility flag, true for rooms created here.
/// @field created Creation block time in seconds.
/// @field members Count of explicit memberships. Everyone has no membership rows.
/// @field bans Number of active exclusions.
struct Room;

/// One explicit membership in a room.
/// @type Member
/// @field room Exact room name in the registry.
/// @field account Member account.
/// @field joined Block time of joining in seconds. A room's wait counts from it. Leaving and joining again sets a new time.
struct Member;

/// A public room's rules for its members' messages. Created with the room and removed when it closes.
/// @type TalkPolicy
/// @field room Exact room name in the registry.
/// @field policy Settings in force, administrator seats and the log of their changes.
struct TalkPolicy;

/// Rules of one room with a bounded history, so that a message is checked against what applied at its own date.
/// @type Policy
/// @field since_ms Time the log reaches back to, in milliseconds. A message dated earlier cannot be checked and is refused by devices that arrive later.
/// @field base Settings in force at that time.
/// @field seats Administrator seats held at that time, at most 16.
/// @field log Up to 64 later changes, oldest first. One more folds the oldest into base and seats and moves since_ms forward.
/// @field every_ms Current interval of a writer's rate in milliseconds. Zero means one second. Never logged.
struct Policy;

/// Room settings recorded in the policy log.
/// @type Settings
/// @field admins_only True when only administrators write messages.
/// @field wait_s Seconds a new member waits after joining before it writes.
/// @field timer_s Seconds after which a message ends. Zero for never.
/// @field effort Proof-of-work bits asked of each message. Always 0 until work is switched on.
struct Settings;

/// One administrator seat.
/// @type Seat
/// @field account Seat holder, by the account's number: an unsigned 64-bit number here, where other records show an account by its name.
/// @field rights Bit set of rights. Every administrator currently holds all of them.
struct Seat;

/// Complete seat list after one change.
/// @type Seats
/// @field seats Every seat in account order, at most 16.
struct Seats;

/// One logged change and the time it took effect.
/// @type Entry
/// @field at_ms Block time of the change in milliseconds.
/// @field what The new settings or the new seat list.
struct Entry;

/// What one logged change put in force from its time on, as exactly one of two alternatives. Settings holds the room settings in force from then on. Seats holds every seat held from then on, and one call that gives and takes several seats is one change.
/// @type Change
struct Change;

/// One active exclusion from a room.
/// @type Ban
/// @field room Exact room name in the registry.
/// @field account Excluded account.
struct Ban;

/// Public discovery order, excluding everyone. Larger rooms come first, followed by newer rooms and then names.
/// @type Featured
/// @field fewer Unsigned 32-bit maximum minus the member count.
/// @field older Unsigned 32-bit maximum minus creation time.
/// @field name Room name used to break ties.
struct Featured;

/// Public timeline under a service account. Separate from membership rooms and sealed mail.
/// @type AppRoom
/// @field owner Owning service.
/// @field room Room slug relative to the service.
/// @field last Last post sequence. Removal never reuses an ID.
/// @field bans Number of accounts excluded from posting.
/// @field closed True when posting is suspended.
struct AppRoom;

/// One active public message.
/// @type AppPost
/// @field owner Owning service.
/// @field room Room slug relative to the service.
/// @field id Sequence in this room, starting at 1.
/// @field author Signer of the post.
/// @field via The originating service. The owner relays directly and the user declares any other source in the signed Chat request.
/// @field sent Block time of publication in seconds.
/// @field text Public plain text.
/// @field transaction Original posting transaction ID in bytes, absent for older rows.
/// @field proof Optional PSSZ pair containing the parent post ID (zero for an original post) and the message nonce plus Vault receipt. Excluded from timeline reads.
struct AppPost;

/// Additional public data for a reply or a post with reactions. Removed together with its post.
/// @type AppActivity
/// @field owner Owning service.
/// @field room Room slug relative to the service.
/// @field id The post this row describes.
/// @field reply_to Parent sequence in this room, or zero for an original post. A parent may no longer be available.
/// @field reactions Up to 128 public reactions, one per account.
struct AppActivity;

/// A signed public reaction.
/// @type AppReaction
/// @field actor Account that signed the reaction.
/// @field emoji Reaction code from 1 to 6.
struct AppReaction;

/// Exclusion from a public app room.
/// @type AppBan
/// @field owner Owning service.
/// @field room Room slug relative to the service.
/// @field account Account barred from posting.
struct AppBan;

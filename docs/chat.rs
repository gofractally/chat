// PsiDE API annotations. Names and fields are checked against the compiled ABI.

/// Create the reserved network room everyone with no members if absent. Further calls preserve its memberships, administrators and settings.
/// @action init
/// @auth Only the Chat service account.
/// @emits RoomChanged on first creation.
/// @return No return value. Invalid requests abort the action.
fn init() {}

/// Publish or rotate the sender's two public keys atomically. A successful write increments the version. Clients must validate points before use. Never submit private keys or a seed.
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

/// Register a public room and make the sender its creator, first administrator and first member. A closed name is reusable only after all old memberships and bans are removed.
/// @action createRoom
/// @param name Unused name of 3 to 32 lowercase ASCII letters, digits or hyphens. Start with a letter. No trailing or doubled hyphen. The name everyone is reserved.
/// @param title Single line of 1 to 64 UTF-8 bytes.
/// @param description Single line of at most 160 UTF-8 bytes. May be empty.
/// @param picture Binary content ID of a picture in Files, exactly 36 bytes, or empty to omit.
/// @param accent Hue in degrees from 0 to 359.
/// @param keeper Optional account with Chat keys. This is metadata only and grants no membership or forwarding privileges.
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
/// @param keeper Optional account with Chat keys. This is metadata only and grants no membership or forwarding privileges.
/// @auth A current room administrator.
/// @emits RoomChanged updates the public room record.
/// @return No return value. Invalid requests abort the action.
fn editRoom() {}

/// Set image permission and the minimum delay between signed posts from one account. Each receiving client enforces the policy for live posts and backfills.
/// @action setPolicy
/// @param name Exact room name in the registry.
/// @param images True to allow signed PNG, JPEG and WebP references. False to accept only text.
/// @param slow Seconds between posts from the same account. Zero disables slow mode. The maximum is 86400.
/// @auth A current room administrator.
/// @emits RoomChanged prompts subscribers to refresh their room policy.
/// @example {"name":"project-room","images":false,"slow":10}
/// @return No return value. Invalid requests abort the action.
fn setPolicy() {}

/// Enable a room-wide work target or turn it off. A change resets the rolling counts, starts a new reservation generation at effort 256 and invalidates outstanding work. Repeating the existing target preserves the generation.
/// @action setWork
/// @param name Exact room name in the registry.
/// @param target Target posts per second over five minutes, 1 through 10000. Zero disables reservations.
/// @auth A current room administrator.
/// @emits RoomChanged when the target changes.
/// @example {"name":"project-room","target":5}
/// @return No return value. Invalid targets and two changes in the same chain second abort the action.
fn setWork() {}

/// Report one complete 30-second count from an administrator's view of room traffic. The chain knows the reporter and interval. It cannot independently count peer messages. The first accepted report wins and skipping an interval restarts sampling.
/// @action reportWork
/// @param name Exact room name in the registry.
/// @param bucket Index of the last closed interval, equal to floor of chain seconds divided by 30, less one.
/// @param posts Count of distinct posts observed in this interval. Zero means the interval was observed and quiet.
/// @auth A current room administrator.
/// @emits RoomChanged only when effort changes.
/// @example {"name":"project-room","bucket":58000000,"posts":150}
/// @return No return value. Disabled work, duplicate, partial, stale and future intervals abort the action.
fn reportWork() {}

/// Replace the full administrator list. The creator stays on it until ownership changes.
/// @action setAdmins
/// @param name Exact room name in the registry.
/// @param admins One to 16 distinct members including the creator. Everyone permits nonmember administrators. They must still join before participating.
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

/// Add the sender to a public room. All rooms require an explicit membership, including everyone. A repeated join is rejected.
/// @action joinRoom
/// @param name Open room, including everyone.
/// @auth A nonmember with Chat keys who is not banned.
/// @emits RoomMember updates the public count. RoomMembership notifies the joining account.
/// @return No return value. Invalid requests abort the action.
fn joinRoom() {}

/// Remove the sender's membership and administrator role if held. A creator must first transfer control or close the room.
/// @action leaveRoom
/// @param name Joined room, including everyone.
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

/// Hide the room and its lists immediately. Deletes up to 64 membership and ban rows, members first. Use sweepRoom for any remainder.
/// @action closeRoom
/// @param name Open room other than everyone.
/// @auth Only the current room creator.
/// @emits RoomChanged announces closure.
/// @return No return value. Invalid requests abort the action.
fn closeRoom() {}

/// Remove remaining member and ban rows after closure. Repeat until the name can be reused. An open room cannot be swept.
/// @action sweepRoom
/// @param name Name of the closed room.
/// @param n Maximum rows to delete, from 1 to 64.
/// @auth Any account.
/// @example {"name":"project-room","n":64}
/// @return No return value. Invalid requests abort the action.
fn sweepRoom() {}

/// Psibase account identifier. Use the account name in action JSON. PQL clients need the AccountNumber scalar handler for names.
/// @type AccountNumber
struct AccountNumber;

/// Latest public key directory entry for one account.
/// @type Keys
/// @field account Key owner.
/// @field version Increments from 1 on each successful publication.
/// @field enc_key Compressed P-256 encryption public key.
/// @field sign_key Compressed P-256 signing public key.
/// @field set_at Publication block time in seconds.
struct Keys;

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
/// @field keeper Optional account with Chat keys. This is metadata only and grants no membership or forwarding privileges.
/// @field creator Account that controls handover and closure.
/// @field admins Current administrators including the creator.
/// @field public Public visibility flag, true for rooms created here.
/// @field created Creation block time in seconds.
/// @field members Count of explicit memberships. The same rule applies to everyone.
/// @field bans Number of active exclusions.
struct Room;

/// Optional room moderation row. Closing the room removes this row. Absence means images enabled and slow mode disabled.
/// @type Policy
/// @field name Exact room name in the registry.
/// @field images Whether the clients accept image posts.
/// @field slow Minimum seconds between one account's signed posts, from 0 through 86400.
struct Policy;

/// Room-wide work policy. Only observed counts contribute to the five-minute rolling average. Retargeting uses the tenth root of the ratio of observed to expected messages, clipped to 0.5 through 2 before the root, with a 5 percent dead band.
/// @type Work
/// @field name Exact room name in the registry.
/// @field target Aggregate posts per second. Zero means disabled.
/// @field since Chain second of the last manual target change.
/// @field revision Room-local quote number. Advances on an effort or target change.
/// @field start First chain second this revision may issue work.
/// @field effort Expected attempts per post, 64 through 4096.
/// @field bucket Index of the most recently sampled 30-second interval.
/// @field samples At most ten consecutive completed intervals, oldest first.
struct Work;

/// Historical reservation terms. The oldest slot is reused after 2880 changes. A target change invalidates all prior generations.
/// @type WorkQuote
/// @field slot Reusable index for this revision modulo 2880.
/// @field name Exact room name in the registry.
/// @field revision Revision that issued these terms.
/// @field since Chain second of the last manual change when issued.
/// @field start First chain second this revision may issue work.
/// @field end First chain second the next revision may issue work.
/// @field effort Expected attempts per post for this revision.
struct WorkQuote;

/// One explicit membership in a room.
/// @type Member
/// @field room Exact room name in the registry.
/// @field account Member account.
/// @field slot First 160 bits of SHA-256 of the registered account name for sampling this room.
struct Member;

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

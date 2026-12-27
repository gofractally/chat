# Public room history

Each publisher signs a message, its causal references and clock. Room history travels over Supervisor WebRTC. The registry holds membership, keys and optional rate settings. An administrator can attest aggregate counts without publishing the conversation.

## Using a room

* Use **Reply** to quote an earlier post. Choose the smile button to add or remove a reaction. Tap an emoji count to see the accounts. Viewing a count costs no reservation.
* A room administrator can set a PoWeR Play target in posts per second. Zero disables it. For bursts, leave the independent per-person **Slow mode** delay at zero.
* In a work-enabled room, choose **Prepare** once. Chat computes one reservation, then rests. Sending a message or changing a reaction uses it and starts the next. **Stop**, leaving the view and expiry stop preparation. An expired reservation requires another tap. There is no wallet action or background renewal.
* One connected admin can switch on **Report room activity**. This authorizes one signed count transaction per complete 30-second interval while observing the room. The admin can stop reporting. Closing the view, losing the last link, losing admin rights or encountering a reporting error stops reports. Without reports, the last difficulty holds.

## Order and repair

A 128-bit ID is the first 16 bytes of the signing digest. A random nonce inside the signed record distinguishes otherwise identical posts. A publisher selects at most two eligible tips. A reply can reference a third, older message. In work mode, the signed previous-spend reference also imposes causal order.

```text
                  ┌── Alice 1 ── Alice 2 ──┐
shared original ──┤                        ├── merge
                  └── Bob 1 ──── Bob 2 ───┘
```

Arrows run from earlier to later. The merge contains the two branch-tip IDs. A quote of the original is independent of those edges.

* The timestamp used for ordering is a hybrid logical clock. The sender takes the larger of observed milliseconds shifted left 16 bits and the highest retained clock plus one. The observed device time remains a separate field. The index and page cursor use milliseconds, 16-bit logical counter, then 128-bit ID in ascending byte order. No peer chooses ties based on arrival. Each known parent must have a strictly earlier clock.
* Two readers with the same eligible signed events compute the same order. New arrivals can insert before previously displayed concurrent messages. This provides no instant finality or proof of real-world sending time. Mutes, missing history, bans, device clocks, network partitions and cache eviction can give readers different event sets.
* A peer can verify a signature before obtaining the referenced event. The plugin keeps 32 recent tips and at most 128 unresolved direct edges per room. It excludes unresolved tips from local parent selection and checks late edges when the parent arrives. An invalid child is suppressed and the plugin emits `room_rejected`. The bound prevents untrusted links from causing unlimited backfill.
* First visits request the newest page. Returning peers compare tip IDs and exchange inventories, then request missing signed events in pages of 24. Automatic repair is bounded to 21 pages per renewed link and can stop at overlap. The user can request earlier available content by scrolling. Disconnected islands need a new authenticated route to converge. **Find peers** retries discovery.
* Each signed reaction carries a target and one byte. Codes 1 through 6 mean 👍, ❤️, 😂, 😮, 😢 and 🙏. Setting bit 7 removes that account's reaction. A reaction has no text or image and cannot target a reaction. Replay in display order, keeping the last operation for each target, account and emoji. Counts and account lists use the visible client's loaded, unmuted events. Totals can change as history loads or expires. There is no unsigned increment or decrement packet.

## Reservations and verification

A reservation is private until its first spend. It is a 41-byte fixed PSSZ value. Multibyte integers use little-endian encoding.

| Byte offset | Field |
| --- | --- |
| 0 | Fixed section size, 40 |
| 1 | Policy revision, u32 |
| 5 | PoWeR Play window, u32. Bit 31 selects the local generator |
| 9 | Issue time in chain seconds, u32 |
| 13 | Expected attempts, u32 |
| 17 | Previous signed spend ID for the account in this room and policy, 16 bytes. Initially zero |
| 33 | Nonce, u64 |

Scope binds the chain, room, policy start, numeric account and previous ID. The challenge binds the scope and receipt prefix. See [the ticket construction](../ui/src/rooms/reservations.ts) and [the work engine](../ui/src/rooms/work/jobs.ts). The author signs the final post including the receipt and spend time. This lets users prepare before typing. A reservation lasts through second 599. At second 600 a new spend fails. Clients check live freshness against the chain. Historical replays check the signed spend time. A signature alone cannot prove a real-time deadline during a partition.

The client plugin checks signatures, membership, quote, timing and spend references. The Chat controller additionally runs the Wasm verifier before storing incoming bodies. All clients using the plugin directly must do the same. Two competing spends of one previous ID resolve to the smaller content ID while the evidence is retained. This is local spam resistance with bounded evidence. It cannot guarantee a globally unique reservation across offline devices.

The query asks an installed PoWeR Play service for its public `workAt` projection. Native rounds are 420 seconds each. A new reservation uses a native round only if open with its full 600-second lifetime still verifiable. After second 240 of a round, or if the service or round is absent, the same generator uses a chain-bound local seed. The source bit allows explicit replay after a late round opening. Missing historical native rounds and expired policy revisions fail closed. New peers cannot verify those old receipts. The room retains up to 2,880 past effort quotes. A manual policy reset starts a different generation. This release neither submits PSI claims nor waits for a network win.

The Rust generator, miner and the engine and instantiation adapters come from [PowerPlay d8d59cd](https://github.com/gofractally/powerplay/tree/d8d59cd1ed791280634fb66550f775a507620ebd). PsiDE builds them from the checked-in sources. The page runs searches in a cancellable worker. An isolated test frame instantiates the same built Wasm with a yielding scheduler.

## Five-minute controller

The reporter counts new accepted events by their first observed spend slot. Backfill and silent reservation preparation add nothing. An admin attests the count for the last complete 30 seconds. The service takes one report per interval and uses the latest ten consecutive reports. A gap restarts sampling. Admin counts are trusted observations. Other members cannot prove the reporter saw the entire mesh.

For a target of one post per second, 300 posts followed by silence for the rest of five minutes leave effort at 256. When the rolling total reaches 600, effort moves to 274. The service skips deviations up to 5%, clamps the observed ratio to 0.5–2 and uses its tenth root per update, with deterministic integer arithmetic and bounds of 64–4,096 expected attempts. Existing reservations retain their quoted effort. Actual throughput depends on devices, demand and already prepared work. This is an average target with no per-second hard cap.

## Reproducing the tests

Use the matching PsiDE test runner with frame artifacts, Supervisor connectivity steps and a controllable ledger clock. Run both scenarios in **Tests** or select them from the command line.

```sh
for browser in chromium webkit
do
  clpsi pside test . --sdk "$SDK" --browser "$browser" --suite tests/tangle.users.json
  clpsi pside test . --sdk "$SDK" --browser "$browser" --suite tests/room-rate.users.json
done
```

The split test disconnects Bob's Supervisor while both devices retain ledger access. Alice and Bob post independently, both react, then compare signed IDs in order over the restored WebRTC link. Bob then follows the room, hides Chat and receives one notification for a message addressing him twice. He restarts the room controller while hidden, restores the follow and unread count, opens the room and verifies that the badge clears. Revocation must take effect before he can follow again. A third account checks isolation. The clock scenario advances the disposable ledger and submits aggregate fixtures to the real service. It exercises the five-minute window and both sides of the reservation expiry boundary without sleeping ten minutes. See [native tests](../native/README.md) for real PoWeR Play round integration.

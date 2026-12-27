# Chat

Public rooms, private messages and group conversations in Psibase Home. One-to-one calls use a direct media connection after acceptance. Supervisor handles WebRTC messaging and call signaling. The network stores public Chat keys and sealed mail until readers acknowledge it or the mail expires. The client plugin handles identity, messages, storage and access to other apps. The page renders the conversation and manages call media.

## Run in PsiDE

1. In a PsiDE release with the system package SDK pinned by [pside.lock](pside.lock), choose **Open from GitHub** and clone **gofractally/chat**, or open this project folder.
2. Open **Tests** and select **Working files**. **Discover** lists the core and browser checks. PsiDE with Home multi-device testing also lists `tests/peer.users.json` and `tests/devices.users.json`. **Run all** compiles and runs the suites in isolated frames. Rerunning the same checkout reuses the compiled bundle.
3. Select **Build**. PsiDE compiles the action service for **@chat**, query service for **@chat+1**, client plugin, terminal entry and React page. The terminal entry currently only describes its status. The interactive app runs in Home.
4. Use **Run in Home** on your disposable development chain. Review the Chat system package upgrade before confirming it. Open Chat in Home with a test account, set up Chat and start a conversation with a second test account. The room initializer leaves the existing **everyone** room intact.

A clone and its matching SDK include the inputs for builds and editor tests. These steps require no JavaScript package installation. Running the app in Home uses a chain, the Supervisor, app permissions and signed-in accounts.

## Public rooms

Choose **Rooms**, browse or search by name, then open a room to join. All rooms, including **Everyone**, require an explicit join. Use **Keep live** to relay a room while browsing elsewhere in Chat. Reply to a post or use **Load original** to follow a thread without loading the intervening history. Check Home’s **Messages and calls** settings if you cannot connect. Use **Everyone** there only if you want to allow non-contact introductions.

Type an exact `@account` or select **Mention** from the author's menu. A mention of you highlights the message and adds an **@** count to the room. Select **Follow in background** when joining, or change **Follow** in Room settings. Home asks for permission before keeping a page active. [Background access and limits](docs/ROOMS.md#mentions-and-background-access) explains how to stop it.

Public messages form a [signed tangle](docs/TANGLE.md). After a split, members can merge branches and display the same signed events in the same order. Use the smile button on a post to add or remove an emoji. Tap a count to see who reacted. In a PoWeR Play room, choose **Prepare** to reserve one post for ten minutes. The room targets a five-minute average, allowing bursts. Room work never depends on finding a PSI reward.

Run **tests/tangle.users.json** to disconnect and reconnect Supervisor clients. Run **tests/room-rate.users.json** for the rolling controller and reservation expiry. Use a fresh development registry and room store with this signed schema. PsiDE needs frame Wasm artifacts, Supervisor frame connectivity steps and test-chain time control.

See [Public room transport and tests](docs/ROOMS.md) for data placement, privacy, delivery, performance and scale assumptions. In the PsiDE **Tests** tab, run **tests/rooms.users.json** for four independent clients, **tests/relay.users.json** for room isolation and replies, and **lib/room-mesh** for the 100,000-member model.

```sh
clpsi pside test . --sdk "$SDK" --browser chromium --suite tests/rooms.users.json
clpsi pside test . --sdk "$SDK" --browser webkit --suite tests/relay.users.json
clpsi pside test . --sdk "$SDK" --browser webkit --suite lib/room-mesh
```

## Calls and privacy

Open **Conversation info → Calls and privacy** to allow call alerts while Home is open and Chat is closed. To change an earlier decision, select **Manage in Home**. Home owns contact exceptions, presence, read receipts and notification settings. Opening a ringing alert lets you review the caller. Accepting starts negotiation with both devices muted. After the call is verified, choose **Unmute** or **Camera on** to start capture.

Read receipts are optional and live only. Chat sends them for the latest incoming text in a focused direct conversation at the bottom of the thread. Opening a request, replying by mail, reacting or syncing another device sends no read receipt. Delivery still works independently.

## Test private WebRTC messages and audio

In **Tests**, select [tests/peer.users.json](tests/peer.users.json) and run the complete scenario. From this checkout, use the same PsiDE SDK with a browser that supports WebRTC data channels.

```sh
clpsi pside test . --sdk "$PSIDE_SDK" --suite tests/peer.users.json --browser chromium
clpsi pside test . --sdk "$PSIDE_SDK" --suite tests/peer.users.json --browser webkit
```

PsiDE starts a disposable chain with this project’s Chat service, query service and client plugin. Alice, Bob and Carol each run in their own frame with an ephemeral Chat seed. They publish their public keys on the test chain. No personal sign-in, microphone or camera is required.

The [frame entry](tests/peer.ts) connects the production [Supervisor adapter](ui/src/rtc/supervised.ts) through a private test port. The in-memory provider authenticates introductions. WebRTC carries actual packets. Chat verifies the published peer key and both DTLS fingerprints.

Alice sees Bob as away. Bob sees Alice online. Only Bob permits read receipts. After declining an initial call, Bob drops the Chat subscription. Home receives a second invite and holds it for him. Bob reconnects, accepts and verifies the call. Each browser decodes a distinct synthesized tone from the other browser. The test checks that mute and hangup stop capture and that Carol receives no events. For a headful browser, press Start test audio in each marked frame when prompted. The test uses local networking. External traversal, real devices, video and production Home sign-in require a separate setup.

## Test history with only Home open

In **Tests** choose [tests/devices.users.json](tests/devices.users.json), or run the same checkout from the command line with a PsiDE SDK that supports Home device sync and `closeApp`.

```sh
clpsi pside test . --sdk "$PSIDE_SDK" --suite tests/devices.users.json --browser chromium
clpsi pside test . --sdk "$PSIDE_SDK" --suite tests/devices.users.json --browser webkit
```

The test starts four independent clients. Alice's phone is disconnected while her Mac receives a signed message from Bob, replies, clears pending mailbox acknowledgements and saves a private note and draft. All Chat plugins are closed before the phone reconnects. The test checks Home sync completes with Chat still closed, then unlocks the phone to verify both directions of the conversation, the note and draft. A new phone note also appears on the open Mac. Carol receives zero shared rows or introductions and has no conversation. The fixed seeds are disposable test data. The two Alice clients use the same test Chat identity and independent local databases.

With a real account, sign in directly to the same chain on both devices, keep Vault unlocked and leave Home open on both. The devices need to be reachable together. Supervisor transfers the sealed records. When you open Chat, it needs the same Chat identity to read them. See [shared history](docs/API.md#shared-history) for the tables, trust checks and offline behavior.

## Check types and API documentation

Use PsiDE's TypeScript check on the working files or run the command below with Node 22.18+ or 24+ and the matching PsiDE SDK directory. The check uses the editor's strict compiler and pinned React and Common API declarations. It checks the application and browser tests together without installing packages. The [router](ui/vendor/router.d.mts) and [icon](ui/vendor/icons.d.mts) declarations describe the exports used by this app.

```sh
node tools/check.mts /path/to/PsiDE
node tools/check.mts /path/to/PsiDE /path/to/build-output
```

For the second command, supply the build directory holding `schema/chat.json` and `schema/chat-rpc.json`. The script generates annotations in memory, checks each action, argument and named type and verifies the documentation hash against the exact schema bytes. The [API guide](docs/API.md) covers service actions, private reads, client plugin calls and current limitations.

## Source and dependencies

| Files | Purpose |
| --- | --- |
| [pside.json](pside.json), [network.json](network.json) | Local Rust units, web entry and network package |
| [psibase.json](psibase.json) | Chat's runtime dependencies and what it uses them for |
| [dependencies.lock](dependencies.lock), [deps](deps) | Required interface methods and pinned schema snapshots |
| [rust](rust) | Contract, query, message formats, core library, plugin, API source and CLI |
| [ui/src](ui/src), [settings bootstrap](ui/prepaint.ts), [site](site) | Home page, styles, settings bootstrap, CSP and published message schema |
| [tests](tests), [core checks](rust/chat-core/src/checks) | Browser runner, UI fixtures and Rust cases |
| [native](native/README.md) | Additional Cargo, chain and end-to-end coverage |

Use **Application → Dependencies → Check compatibility** for the SDK snapshot or connected network. Review changes in **View API** before updating an interface. The typed interfaces, the network's package requirements and the permissions granted to the plugin serve different purposes.

The SDK supplies React and the supervisor library. [tools/package-lock.json](tools/package-lock.json) pins the optional maintainer tools for the router and icons committed in [ui/vendor](ui/vendor). After changing their versions or exported symbols, run `npm ci --ignore-scripts` and `npm run vendor` in `tools/`. Check the generated modules and [license notices](site/DEPENDENCIES.txt) before committing. Keep `node_modules` outside the source package.

## What the tests cover

The 131 web cases exercise conversation rendering, contacts and requests, key setup, group membership, attachments, message drafts, media controls, peer signaling and error handling. They use real browser DOM events with in-memory plugin, Vault, storage and peer fixtures. They do not open microphones, contact another account or use real wallet credentials.

The 82 Rust cases run the same source under Cargo and in PsiDE's disposable Wasm module. They check bounds, message formats and the published schema, direct connections, group updates, sealing and receiving, ordering, stored state and conflict handling. The test module and its host fixtures stay out of the installed app.

The extra native suites exercise plugin dispatch, wire format and deployed service behavior. See [native/README.md](native/README.md) for requirements and test boundaries.

## Design notes

The original [application design](DESIGN.md), [message format](MESSAGE-SCHEMA.md), [room design](ROOMS-DESIGN.md) and [key design](KEYS-DESIGN.md) record the reasoning behind Chat and proposals for its evolution. See the [API guide](docs/API.md) for current behavior and the [workspace mapping](native/README.md#psibase-workspace) for paths.

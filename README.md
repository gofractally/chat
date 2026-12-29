# Chat

Private messages and group conversations in Psibase Home. Start a voice or video call from a conversation, Contacts or Teams. Calls support two to four participants. The browser asks for devices only after you choose to start or answer. Give Chat permission in Home and enable the corresponding browser media permissions. Participants need Chat open and online. Media travels over WebRTC after the client plugins verify the call identity and connection fingerprints. The network stores public Chat keys and sealed mail until readers acknowledge it or the mail expires. The client plugin handles identity, messages, storage and access to other apps. The web page renders the conversation and manages the browser's media and peer connections.

## Public app rooms

Open a public discussion from its host app with **Open in Chat**. The header identifies the app that owns the room. Each message shows its author and time. A “via” label appears only when the message came from a different app. Messages are public and can remain in transaction history. Private conversations and calls are separate. See the [room API](docs/API.md#public-rooms-for-other-apps) for implementation details.

For a public post, Chat checks the signature with the Contacts key directory. Direct messages and attachments stay private. Blocking a person in Chat hides their messages and silences their calls for your current account on this device.

## Test a call

Use `tests/calls.users.json` with a peer-enabled PsiDE test runner. This optional scenario requires multi-user support beyond the standard workspace suite. Alice and Bob decline, redial, verify media and hang up. Carol must stay outside the calls. Each user has a separate plugin and page on a disposable test chain. The test generates synthetic audio and video in those pages. No physical capture, real login or paid relay is needed.

The separate `tests/call-loopback.cjs` exercises two browser contexts with the real call controls, synthetic devices and simulated signaling. The native tests in `rust/test-native.sh` cover group calls, timeouts and device changes. Real NAT traversal and device quality require separate checks.

## Message checks

Home supplies the shared Civility and Veil clients under `/common/`. The plugin checks outgoing text before sending. If Civility flags the wording, **Reconsider** keeps the draft and **Send anyway** continues. If Civility is unavailable, the user gets a notice. Veil requires a successful check before an image can be sent. Readers apply their own text and image preferences on display.

The warning estimates which of three illustrative settings would filter a message. It measures no actual recipients. The choice expires after a minute.

These are personal client settings. They do not enforce a network posting policy. If you choose a remote Civility model, checked text can reach that provider, including private messages.

## Provider checks

Use the provider schemas built for the same [psinet](https://github.com/gofractally/psinet) revision as Chat. Run both checks before deploying. Each uses a directory containing the selected network's service schemas.

```sh
psidk deps check . --source "$NETWORK_SCHEMAS"
psidk deps check providers --source "$NETWORK_SCHEMAS"
```

The first check covers the interfaces available in the base SDK. The [provider lock](providers/dependencies.lock) adds three methods for which the SDK snapshot is older than the network. Chat checks public statements with [Contacts.verifyApp](https://github.com/gofractally/contacts/blob/main/rust/contacts/src/lib.rs) and binds public posts to the matching action in Transact's transaction. Transact also supplies the current block time. Both checks must pass. Deploy only the main Chat build. The [provider documentation](providers/docs/index.html) is a separate dependency check target.

Home needs the matching Contacts plugin and Vault key directory. Publish the account's signing key in Contacts before sending. A signature that cannot be verified cannot authorize a new post.

## Run in PsiDE

1. In a PsiDE release with the system package SDK pinned by [pside.lock](pside.lock), choose **Open from GitHub** and clone **gofractally/chat**, or open this project folder.
2. Choose **Tests** → **Run all** or run `psidk test .` to compile the Rust test module and run its cases with the browser checks. Use `psidk test . --list` for the case names. A first run needs more time to compile. Rerunning the same checkout reuses the compiled bundle.
3. Select **Build**. PsiDE compiles the action service for **@chat**, query service for **@chat+1**, client plugin, terminal entry and React page. The terminal entry currently only describes its status. The interactive app runs in Home.
4. Use **Run in Home** on your disposable development chain. Review the Chat system package upgrade before confirming it. Open Chat in Home with a test account, set up Chat and start a conversation with a second test account. The room initializer leaves the existing **everyone** room intact.

A clone and its matching SDK include the inputs for builds and editor tests. These steps require no JavaScript package installation. Running the app in Home uses a chain, the Supervisor, app permissions and signed-in accounts.

## Check types and API documentation

Use PsiDE's TypeScript check on the working files or run the command below with Node and the matching PsiDE SDK directory. The check uses the editor's strict compiler and pinned React and Common API declarations. It checks the application and browser tests together without installing packages. [Router](ui/vendor/router.d.mts) and [icon](ui/vendor/icons.d.mts) declarations describe the router and icon exports used by this app.

```sh
node tools/check.mjs /path/to/PsiDE
node tools/check.mjs /path/to/PsiDE /path/to/build-output
```

For the second command, supply the build directory holding `schema/chat.json` and `schema/chat-rpc.json`. The script generates annotations in memory, checks each action, argument and named type and verifies the documentation hash against the exact schema bytes. The [API guide](docs/API.md) covers service actions, private reads, client plugin calls and current limitations.

## Source and dependencies

| Files | Purpose |
| --- | --- |
| [app.toml](app.toml), [network.json](network.json) | Local Rust units, web entry and network package |
| [dependencies.lock](dependencies.lock), [deps](deps) | Required interface methods and pinned schema snapshots |
| [rust](rust) | Contract, query, message formats, core library, plugin, API source and CLI |
| [ui/src](ui/src), [site](site) | Home page, styles, settings bootstrap, CSP and published message schema |
| [tests](tests), [core checks](rust/chat-core/src/checks) | Browser runner, UI fixtures and Rust cases |
| [native](native/README.md) | Additional Cargo, chain and end-to-end coverage |

Use **Application → Dependencies → Check compatibility** for the SDK snapshot or connected network. Review changes in **View API** before updating an interface. The typed interfaces, the network's package requirements and the permissions granted to the plugin serve different purposes.

The SDK supplies React and the supervisor library. [tools/package-lock.json](tools/package-lock.json) pins the optional maintainer tools for the router and icons committed in [ui/vendor](ui/vendor). After changing their versions or exported symbols, run `npm ci --ignore-scripts` and `npm run vendor` in `tools/`. Check the generated modules and [license notices](site/DEPENDENCIES.txt) before committing. Keep `node_modules` outside the source package.

## What the tests cover

The browser tests exercise conversation rendering, contacts and requests, key setup, group membership, attachments, message drafts, media controls, peer signaling and error handling. They use real browser DOM events with in-memory plugin, Vault, storage and peer fixtures. They do not open microphones, contact another account or use real wallet credentials.

The 85 Rust cases run the same source under Cargo and in PsiDE's disposable Wasm module. They check bounds, message formats and the published schema, direct connections, group updates, sealing and receiving, ordering, stored state and conflict handling. The test module and its host fixtures stay out of the installed app.

The extra native suites exercise plugin dispatch, wire format and deployed service behavior. See [native/README.md](native/README.md) for requirements and test boundaries.

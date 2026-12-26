# Chat

Private messages and group conversations in Psibase Home. Voice and video controls use simulated media in tests. The plugin does not implement live calls yet. The network stores public Chat keys and sealed mail until readers acknowledge it or the mail expires. The client plugin handles identity, messages, storage and access to other apps. The web page renders the conversation and manages the browser's media and peer connections.

## Run in PsiDE

1. In a PsiDE release with the system package SDK pinned by [pside.lock](pside.lock), choose **Open from GitHub** and clone **gofractally/chat**, or open this project folder.
2. Open **Tests** and select **Working files**. **Discover** lists 216 checks. **Run all** compiles the Rust test module and exercises it with the web tests in an isolated frame. A first run needs more time to compile. Rerunning the same checkout reuses the compiled bundle.
3. Select **Build**. PsiDE compiles the action service for **@chat**, query service for **@chat+1**, client plugin, terminal entry and React page. The terminal entry currently only describes its status. The interactive app runs in Home.
4. Use **Run in Home** on your disposable development chain. Review the Chat system package upgrade before confirming it. Open Chat in Home with a test account, set up Chat and start a conversation with a second test account. The room initializer leaves the existing **everyone** room intact.

A clone and its matching SDK include the inputs for builds and editor tests. These steps require no JavaScript package installation. Running the app in Home uses a chain, the Supervisor, app permissions and signed-in accounts.

## Check types and API documentation

Use PsiDE's TypeScript check on the working files or run the command below with Node and the matching PsiDE SDK directory. The check uses the editor's strict compiler and pinned React and Common API declarations. It checks the application and browser tests together without installing packages. [Vendor types](ui/vendor/declarations.d.ts) describe the router and icon exports used by this app.

```sh
node tools/check.mjs /path/to/PsiDE
node tools/check.mjs /path/to/PsiDE /path/to/build-output
```

For the second command, supply the build directory holding `schema/chat.json` and `schema/chat-rpc.json`. The script generates annotations in memory, checks each action, argument and named type and verifies the documentation hash against the exact schema bytes. The [API guide](docs/API.md) covers service actions, private reads, client plugin calls and current limitations.

## Source and dependencies

| Files | Purpose |
| --- | --- |
| [pside.json](pside.json), [network.json](network.json) | Local Rust units, web entry and network package |
| [psibase.json](psibase.json) | Chat's runtime dependencies and what it uses them for |
| [dependencies.lock](dependencies.lock), [deps](deps) | Required interface methods and pinned schema snapshots |
| [rust](rust) | Contract, query, message formats, core library, plugin, API source and CLI |
| [ui/src](ui/src), [site](site) | Home page, styles, settings bootstrap, CSP and published message schema |
| [tests](tests), [core checks](rust/chat-core/src/checks) | Browser runner, UI fixtures and Rust cases |
| [native](native/README.md) | Additional Cargo, chain and end-to-end coverage |

Use **Application → Dependencies → Check compatibility** for the SDK snapshot or connected network. Review changes in **View API** before updating an interface. The typed interfaces, the network's package requirements and the permissions granted to the plugin serve different purposes.

The SDK supplies React and the supervisor library. [tools/package-lock.json](tools/package-lock.json) pins the optional maintainer tools for the router and icons committed in [ui/vendor](ui/vendor). After changing their versions or exported symbols, run `npm ci --ignore-scripts` and `npm run vendor` in `tools/`. Check the generated modules and [license notices](site/DEPENDENCIES.txt) before committing. Keep `node_modules` outside the source package.

## What the tests cover

The 131 web cases exercise conversation rendering, contacts and requests, key setup, group membership, attachments, message drafts, media controls, peer signaling and error handling. They use real browser DOM events with in-memory plugin, Vault, storage and peer fixtures. They do not open microphones, contact another account or use real wallet credentials.

The 85 Rust cases run the same source under Cargo and in PsiDE's disposable Wasm module. They check bounds, message formats and the published schema, direct connections, group updates, sealing and receiving, ordering, stored state and conflict handling. The test module and its host fixtures stay out of the installed app.

The extra native suites exercise plugin dispatch, wire format and deployed service behavior. See [native/README.md](native/README.md) for requirements and test boundaries.

## Design notes

The original [application design](DESIGN.md), [message format](MESSAGE-SCHEMA.md), [room design](ROOMS-DESIGN.md) and [key design](KEYS-DESIGN.md) record the reasoning behind Chat and proposals for its evolution. See the [API guide](docs/API.md) for current behavior and the [workspace mapping](native/README.md#psibase-workspace) for paths.

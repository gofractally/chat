# Additional Chat tests

PsiDE reads [tests/pside.json](../tests/pside.json) for normal development. The following suites need the native Rust toolchain or a live disposable chain. They are kept here with Chat so changes to the plugin or service can include test changes in the same commit.

## Rust and service tests

Use Python 3.12 or newer, Rust 1.100.0 and local Git checkouts of [Psibase](https://github.com/gofractally/psibase) and its PSIO submodule. [test.py](test.py) pins Psibase at `dcea9c728f779e3fd1c2b515b4c639d3470f5dba` and PSIO at `c9504032f069cdb49c6d6b7f6cf6a7add4a0413d`. Each checkout needs to contain the named commit. The runner exports the pinned Cargo workspace to a temporary directory, replaces the Chat sources and tests with the ones from this project, then runs Cargo there.

From the project root, run the core, wire and query tests plus [plugin tests](plugin-tests) with their simulated host.

```sh
python3 native/test.py --psibase /path/to/psibase
```

For [service tests](../rust/chat/src/tests.rs), use the matching cargo-psibase and psitest tools with the platform's test packages available.

```sh
python3 native/test.py --psibase /path/to/psibase --chain \
  --cargo-psibase /path/to/bin/cargo-psibase --psitest /path/to/bin/psitest-rs
```

To verify the optional PoWeR Play path, add `--powerplay-wasm /path/to/pwp.wasm` to the chain command. Use the service Wasm from [PowerPlay](https://github.com/gofractally/powerplay) with the `workAt` action and a compatible platform ABI. The [extra test](work-round.rs) installs it on a disposable chain, opens a round with an empty pot, and compares Chat’s quote with PoWeR Play’s window, difficulty, seed and program. It also checks local reservations made before the round opens and native rollover. No live chain or credentials are used.

If PSIO is outside the Psibase checkout, include `--psio /path/to/psio`. Set `CARGO_TARGET_DIR` outside this project for a persistent build cache. Once Cargo's pinned inputs are cached locally, set `CARGO_NET_OFFLINE=true` for offline runs. The chain checks exercise the contract and queries in psitest. They do not launch the Home page.

## Live browser scenarios

Use Node 22.18+ or 24+ with built-in TypeScript support. The [e2e](e2e) scripts are optional integration scenarios inherited from the platform. They create accounts or exercise account operations and may generate screenshots. Run them only against a disposable test chain. Their headers document the scenarios and environment. Set `PSIBASE_ROOT` to the above platform checkout for shared Home, Supervisor, Tokens, Vault and PQL helpers. The multi-device scenarios also need the external `CHAT_LIB` scratch-chain harness, or a configured test host, test certificate and Playwright depending on the script. PsiDE's in-editor tests are independent of this external harness.

The [fixture contracts](e2e/fixtures.d.ts) describe the external helpers. The optional native runners use Playwright Core and Node at runtime. PsiDE checks these scripts with local declaration files and no network access. The [direct-channel walk](e2e/stage-c.mts) reads binary channel IDs through the typed page interface. Same-account synchronization is checked in Home’s account menu and by comparing messages, read marks and drafts.

## Psibase workspace

The Psibase workspace checks out this repository at `packages/user/Chat/app`. Its Cargo and Vite adapters use the same files as PsiDE. From `packages/user/Chat/ui`, `yarn test` runs the browser assertions with Vitest and `yarn build` builds the workspace page. Run `cargo test --locked -p chat-core -p chat-wire -p chat-client-plugin -p chat-cli-view` from `packages/user` for native tests against that workspace. The standalone runner above still selects its own pinned dependencies. The service tests require psitest in either layout.

The design documents describe the original workspace paths. In this checkout, `client-plugin` maps to `rust/chat-client-plugin`, its `api` to `rust/chat-client-api`, and its tests to `native/plugin-tests`. The other Rust units are listed in [pside.json](../pside.json). The end-to-end scripts are under [native/e2e](e2e).

# Additional Chat tests

PsiDE and `psidk test .` read [tests/suite.json](../tests/suite.json) from the project root. The following suites need the native Rust toolchain or a live disposable chain. They are kept here with Chat so changes to the plugin or service can include test changes in the same commit.

## Rust and service tests

The plugin tests use Python 3.12 or newer, Rust 1.100.0 and local Git checkouts containing [Psibase `01a90c3663`](https://github.com/gofractally/psibase/commit/01a90c36638a649d3a5fac7a952c163dee682baa) and PSIO `c9504032f069cdb49c6d6b7f6cf6a7add4a0413d`. The runner links this checkout’s Chat crates to that runtime in a temporary directory. Pass `--psio /path/to/psio` when PSIO is outside `psibase/external/psio`.

**Native prerequisite** — Even with `--source`, the runner needs Psinet’s `tools/native-workspace.py` and `tools/app-deps.py`. For a standalone clone, pass `--psinet /path/to/psinet` unless Psibase is checked out at `psinet/psibase`. By default it reads the exact provider commits from the local Psinet mirrors. To supply the libraries yourself, use `--source DIR` with a directory of CID folders or a project containing `libraries/`. Pin verification runs in a temporary cache using `psidk` on PATH or `--psidk /path/to/psidk`.

Run the core and current plugin tests offline, including public room transaction approval and redelivery.

```sh
sh rust/test-native.sh /path/to/psibase
```

From the project root, run the core tests, wire tests and [plugin tests](plugin-tests) with their simulated host.

```sh
python3 native/test.py --psibase /path/to/psibase
```

The separate [service tests](../rust/chat/src/tests.rs) use the historical cargo-psibase package fixture at `dcea9c728f779e3fd1c2b515b4c639d3470f5dba`. They need matching cargo-psibase and psitest tools and the platform’s test packages.

```sh
python3 native/test.py --psibase /path/to/psibase --chain \
  --cargo-psibase /path/to/bin/cargo-psibase --psitest /path/to/bin/psitest-rs
```

If PSIO is outside the Psibase checkout, include `--psio /path/to/psio`. Set `CARGO_TARGET_DIR` outside this project for a persistent build cache. Once Cargo's pinned inputs are cached locally, set `CARGO_NET_OFFLINE=true` for offline runs. The chain checks exercise the contract and queries in psitest. They do not launch the Home page.

### The two roads of the service tests

The suite file names the service tests for the kit's own runner as well: `rustTests` in [tests/suite.json](../tests/suite.json) lists the crate `chat`, the package `Chat`, and under `pages` the package `ChatPages`, which is this project's package together with its pages.

- The suite needs a kit whose test compiler reads `rustTests.pages`. A kit that knows `rustTests` but not `pages` does not skip the entry: it refuses `tests/suite.json` as a whole, as an invalid `rustTests` configuration, and then runs nothing the file names, the web tests included. What a kit from before `rustTests` does with the file is not described here. Update the kit before concluding that the web tests fail.
- The `--chain` command above builds the historical fixture's package, which is named `Chat`. Nothing on that road makes a package named `ChatPages`. One service test, `the_query_service_answers_pql_and_serves_the_site_from_files`, asks for `ChatPages` and does not start there. It is started by the kit's runner (PsiDE, or `psidk test .`) with a kit as described above, which builds that package from this project. Every other service test asks for `Chat`.

## Live browser scenarios

The [e2e](e2e) scripts are optional integration scenarios inherited from the platform. They create accounts or exercise account operations and may generate screenshots. Run them only against a disposable test chain. Their headers document the scenarios and environment. Set `PSIBASE_ROOT` to the above platform checkout for shared Home, Supervisor, Tokens, Vault and PQL helpers. The multi-device scenarios also need the external `CHAT_LIB` scratch-chain harness, or a configured test host, test certificate and Playwright depending on the script. PsiDE's in-editor tests are independent of this external harness.

## Browser schema

The public room and profile notice codecs come from PSIO reflection of the types in `rust/chat-client-api`. [The generator](view-schema.rs) registers the API types with `SchemaBuilder`. It writes the packed schema and the existing subscription selectors into [view-schema.ts](../ui/src/lib/view-schema.ts). The TypeScript views load it with `PsszSchema.decode`. The full native run compares a fresh generation with the checked-in module. Regenerate after changing a wire type with the same provider inputs as the native suite.

```sh
python3 native/test.py --view-schema --psibase /path/to/psibase --psinet /path/to/psinet --psidk /path/to/psidk
```

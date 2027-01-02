# Public Chat channels

Public room pages load `openRoom` from the network's common SDK. XRooms assigns neighbors and exchanges signaling through XIntro and XPeers. Chat sends a short binary notice with the newest public post ID and timestamp. A peer cannot insert a post through this channel. The Chat plugin supplies every displayed message, author and reaction. The live subscription remains primary. When it is unavailable a newer notice can request a refresh at most once every ten seconds.

The shared transport, PSSZ discovery and inventory schemas, and local service live in Psibase. The staging script needs `esbuild` to bundle the SDK's reflected inventory codec and its PSIO runtime. The optional signed-line verifier stays here. To test those signed channels against the SDK, build `judge.wasm` with the existing Chat native test inputs, then stage a fresh fixture.

```sh
python3 -I build.py "$PSIBASE" "$PSIBASE/external/psio" --psinet "$PSINET" --psidk "$PSIDK"
python3 -I stage-tests.py "$PSIBASE" "$TMPDIR/room-tests"
cd "$TMPDIR/room-tests"
node --test *.test.mjs
```

Use a new destination for each run. The load driver can be built from the staged tests with `sh tests/build-load.sh "$PSIBASE" "$TMPDIR/room-load"`. It expects the XRooms package in XDefault. No Chat-specific signaling service is installed.

For a paired codec benchmark, stage both SDK versions in separate directories. Run the TypeScript driver with Chrome and Playwright available from the test directory.

```sh
node --experimental-strip-types tests/inventory-bench.ts "$BASELINE" "$CANDIDATE"
```

The driver alternates implementations for nine measured rounds after a warm-up. In a separate pass it counts input slices per unpack. The slice count measures payload copies made via `Uint8Array.slice`, excluding other allocations.

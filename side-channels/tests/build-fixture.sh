#!/bin/sh
# Optional separate benchmark package, only for disposable development chains.
set -eu
dest=${1:?supply a new output directory}
mkdir "$dest"
dest=$(cd "$dest" && pwd)
cd "$(dirname "$0")/.."
src="$dest/project"
mkdir -p "$src/rust/chatbench/src"
cp discovery/*.lock "$src/"
sed s/roomlink/chatbench/g discovery/app.toml > "$src/app.toml"
sed s/roomlink/chatbench/g discovery/rust/roomlink/Cargo.toml > "$src/rust/chatbench/Cargo.toml"
cp discovery/rust/roomlink/src/wire.rs "$src/rust/chatbench/src/"
cp tests/chatbench.rs "$src/rust/chatbench/src/lib.rs"
psidk build "$src" --out "$dest/native"
python3 package.py "$dest/native" "$dest/repo" --test-fixture

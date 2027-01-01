#!/bin/sh
# Build outside the worktree. Use this checkout's own esbuild and ws installations.
set -eu
src=$(cd "$(dirname "$0")" && pwd)
root=$(cd "${1:?Psibase source tree}" && pwd)
out=${2:?private directory with ws installed}
mkdir -p "$out"
esbuild --platform=node --bundle "$src/codec.ts" \
  --alias:home-intro-codec="$root/packages/user/Home/ui/src/intro-codec.ts" \
  --alias:psio-types="$root/external/psio/js/src/types.ts" \
  --outfile="$out/ws-codec.cjs"
esbuild --platform=browser --bundle "$src/page.ts" \
  --alias:home-intro-codec="$root/packages/user/Home/ui/src/intro-codec.ts" \
  --alias:psio-types="$root/external/psio/js/src/types.ts" \
  --outfile="$out/page.js"
cp "$src/../judge.wasm" "$out/"
cp "$src/load.mjs" "$out/load.mjs"

#!/bin/sh
# Native multi-device and room tests using Chat's pinned host and PSIO.
# Usage: rust/test-native.sh /path/to/psibase [--psio /path/to/psio]
set -eu
here=$(CDPATH= cd "$(dirname "$0")" && pwd)
sdk=${1:?Pass the path to the Psibase checkout}
shift
exec python3 "$here/../native/test.py" --plugin --psibase "$sdk" "$@"

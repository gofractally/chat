#!/bin/sh
# Native multi-device tests against the Psibase SDK used by this app.
# Usage: rust/test-native.sh /path/to/psibase
# Only the synthetic host and test accounts are used. Cargo stays offline.
set -eu
here=$(CDPATH= cd "$(dirname "$0")" && pwd)
sdk=$(CDPATH= cd "${1:?Pass the path to the Psibase SDK source checkout}" && pwd)
tmp=$(mktemp -d "${TMPDIR:-/tmp}/chat-native.XXXXXXXX")
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/site" "$tmp/rust"
cp "$here/../site/message-schema" "$tmp/site/message-schema"
cp "$sdk/packages/user/Cargo.lock" "$tmp/rust/Cargo.lock"

# PsiDE uses app.toml and local manifests. For native tests use the SDK's
# matching manifests, resolving the paths to this app's own crate sources.
python3 - "$here" "$sdk" "$tmp/rust" <<'PY'
import json, pathlib, re, shutil, sys
source, sdk, output = map(pathlib.Path, sys.argv[1:])
packages = sdk / 'packages/user'
paths = {
    'chat-client-api': 'Chat/client-plugin/api',
    'chat-client-plugin': 'Chat/client-plugin',
    'chat-core': 'Chat/core',
    'chat-wire': 'Chat/wire',
    'contacts-client-api': 'Contacts/client-plugin/api',
    'profiles-client-api': 'Profiles/client-plugin/api',
    'ipfs-client-api': 'Ipfs/client-plugin/api',
    'xfiles-client-api': '../local/XFiles/client/api',
}
names = {(packages / path).resolve(): name for name, path in paths.items()}
for directory, name in names.items():
    dest = output / name
    shutil.copytree(source / name, dest)
    def dependency(match):
        resolved = (directory / match[1]).resolve()
        target = '../' + names[resolved] if resolved in names else str(resolved)
        return 'path = ' + json.dumps(target, ensure_ascii=False)
    manifest = re.sub(r'path = "([^"]*)"', dependency, (directory / 'Cargo.toml').read_text())
    manifest = re.sub(r'(?m)^workspace = "[^"]*"$', '', manifest)
    if name == 'chat-client-api':
        manifest += '\npsibase.workspace = true\n'
    if name == 'chat-client-plugin':
        manifest += '\npsibase_app_keys = { path = ' + json.dumps(str(sdk / "rust/psibase_app_keys")) + ' }\n'
    (dest / 'Cargo.toml').write_text(manifest)
psio = json.dumps(str(sdk / 'external/psio/rust/psio'), ensure_ascii=False)
psibase = json.dumps(str(sdk / 'rust/psibase'), ensure_ascii=False)
(output / 'Cargo.toml').write_text(f'''
[workspace]
resolver = "2"
members = {json.dumps(list(paths))}

[workspace.package]
version = "0.29.0"
edition = "2021"
rust-version = "1.64"
publish = false

[workspace.dependencies]
psio = {{ path = {psio} }}
psibase = {{ path = {psibase}, version = "0.29.0" }}
serde_json = {{ version = "1.0.120", features = ["preserve_order"] }}
''')
PY
cd "$tmp/rust"
cargo test --offline -p chat-core --lib
cargo test --offline -p chat-client-plugin --lib --test calls --test card_notice --test private_statements --test public_rooms

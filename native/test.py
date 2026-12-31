"""Run standalone Chat Cargo and psitest suites with pinned Psibase dependencies."""
import argparse
import os
import re
from pathlib import Path
import shutil
import subprocess
import tarfile
from tempfile import TemporaryDirectory

ROOT = Path(__file__).resolve().parents[1]
PSIBASE = "7bcb9f233ad3e6ac648e6627c89936587731245c"
# Only --chain needs the historical cargo-psibase Chat package scaffold.
SERVICE_FIXTURE = "dcea9c728f779e3fd1c2b515b4c639d3470f5dba"
PSIO = "c9504032f069cdb49c6d6b7f6cf6a7add4a0413d"
RUST = "1.100.0"


def export(repo, revision, dest, *paths):
    """Take just the pinned platform files, independent of the current branch."""
    dest.mkdir(parents=True, exist_ok=True)
    archive = dest.parent / (revision + ".tar")
    subprocess.run(["git", "--no-replace-objects", "-C", repo, "archive",
                    "-o", archive, revision, *paths], check=True)
    with tarfile.open(archive) as files:
        files.extractall(dest, filter="data")
    archive.unlink()


def plugin_sources(temp, platform, psio, full, service=False):
    """Link the app's crates against the pinned host, which no longer ships Chat."""
    root = temp / "platform"
    export(platform, PSIBASE, root, "packages", "rust", "external/psizam-artifact-codec", "APPS.toml")
    export(psio, PSIO, root / "external/psio", "rust")
    workspace = temp / "rust"
    workspace.mkdir()
    (temp / "site").mkdir()
    shutil.copyfile(ROOT / "site/message-schema", temp / "site/message-schema")
    shutil.copyfile(root / "packages/user/Cargo.lock", workspace / "Cargo.lock")
    # App manifests use PsiDE's SDK names. Resolve those names for Cargo
    # without modifying the app, depending on a second Chat, or installing it.
    crates = ["chat-core", "chat-wire", "chat-client-api", "chat-client-plugin",
              "contacts-client-api", "profiles-client-api", "ipfs-client-api", "xfiles-client-api"]
    if full:
        crates.append("chat-cli-view")
    if service:
        crates.append("chat")
    (workspace / "Cargo.toml").write_text(f"""
[workspace]
resolver = "2"
members = {crates!r}

[workspace.dependencies]
psio = {{ path = "../platform/external/psio/rust/psio" }}
psibase = {{ path = "../platform/rust/psibase" }}
psibase_client_plugin = {{ path = "../platform/rust/psibase_client_plugin" }}
event_wire = {{ package = "event-wire", path = "../platform/packages/user/EventWire" }}
p256 = {{ version = "0.13", default-features = false, features = ["ecdh", "ecdsa"] }}
aes_gcm = {{ package = "aes-gcm", version = "0.10", default-features = false, features = ["aes", "alloc"] }}
hkdf = "0.12"
sha2 = "0.10"
zeroize = {{ version = "1", features = ["alloc"] }}
serde_json = {{ version = "1", features = ["preserve_order"] }}
""" + ("""serde = { version = "1", features = ["derive"] }
psibase_service = { path = "../platform/rust/psibase_service" }
psibase_macros = { path = "../platform/rust/psibase_macros" }
""" if service else ""))
    for crate in crates:
        destination = workspace / crate
        shutil.copytree(ROOT / "rust" / crate, destination)
        manifest = destination / "Cargo.toml"
        text = re.sub(r'(?m)^(\w+) = "\*"$', r'\1.workspace = true', manifest.read_text())
        if crate == "chat-cli-view":
            text = text.replace("ratatui.workspace = true", 'ratatui = { version = "0.29", default-features = false }')
            text = text.replace("psibase_client_plugin.workspace = true",
                                'psibase_client_plugin = { workspace = true, features = ["view"] }')
        if crate == "chat":
            # (Only a shared-build shortcut of the platform's own workspace.)
            text = text.replace("psibase_user_workspace_hack.workspace = true\n", "")
        if crate == "chat-client-plugin":
            text += '\n[dev-dependencies]\npsibase_app_keys = { path = "../../platform/rust/psibase_app_keys" }\n'
            if full:
                # Keep each suite's common/mod.rs alongside its own tests.
                extra = destination / "native"
                shutil.copytree(ROOT / "native/plugin-tests", extra)
                shutil.copyfile(destination / "tests/common/vault.rs", extra / "common/vault.rs")
                for test in sorted(extra.glob("*.rs")):
                    text += f'\n[[test]]\nname = "{test.stem}"\npath = "native/{test.name}"\n'
                (destination / "api").mkdir()
                for schema in ("schema.bin", "schema.graphql"):
                    shutil.copyfile(ROOT / "rust/chat-client-api" / schema, destination / "api" / schema)
        manifest.write_text(text)
    return workspace


def service_sources(temp, platform, psio):
    root = temp / "platform"
    export(platform, SERVICE_FIXTURE, root, "packages", "rust", "external/psizam-artifact-codec",
           "apps", "APPS.toml")
    export(psio, PSIO, root / "external/psio", "rust")
    workspace = root / "packages/user"
    app = workspace / "Chat"

    def replace(source, target):
        if target.exists():
            shutil.rmtree(target)
        shutil.copytree(source, target)

    # Discard all platform Chat tests. The current checkout supplies the
    # complete core, plugin, wire and service cases, including deletions.
    shutil.rmtree(app / "core/tests", ignore_errors=True)
    replace(ROOT / "native/plugin-tests", app / "client-plugin/tests")
    shutil.copyfile(ROOT / "rust/chat-client-plugin/tests/common/vault.rs", app / "client-plugin/tests/common/vault.rs")
    for crate, target in [
        ("chat", "service"),
        ("r-chat", "query-service"),
        ("chat-wire", "wire"),
        ("chat-core", "core"),
        ("chat-client-plugin", "client-plugin"),
        ("chat-client-api", "client-plugin/api"),
        ("chat-cli-view", "cli-view"),
        ("ipfs-client-api", "../Ipfs/client-plugin/api"),
        ("profiles-client-api", "../Profiles/client-plugin/api"),
        ("contacts-client-api", "../Contacts/client-plugin/api"),
        ("xfiles-client-api", "../../local/XFiles/client/api"),
    ]:
        source = ROOT / "rust" / crate
        replace(source / "src", app / target / "src")
        for schema in ("schema.bin", "schema.graphql"):
            if (source / schema).exists():
                shutil.copyfile(source / schema, app / target / schema)

    with (app / "client-plugin/api/Cargo.toml").open("a") as file:
        file.write("\npsibase.workspace = true\n")
    with (app / "client-plugin/Cargo.toml").open("a") as file:
        file.write('\npsibase_app_keys = { path = "../../../../rust/psibase_app_keys" }\n')
    # The wire crate reads the query service's answers (its `answers`),
    # which are JSON: the fixture's manifest is from before that.
    with (app / "wire/Cargo.toml").open("a") as file:
        file.write("\nserde_json.workspace = true\n")
    lock = workspace / "Cargo.lock"
    text = lock.read_text()
    idx = text.index('dependencies = [', text.index('name = "chat-wire"'))
    text = text[:idx] + text[idx:].replace(' "psio",\n', ' "psio",\n "serde_json",\n', 1)
    for name, dep in [("chat-client-api", "psibase"), ("chat-client-plugin", "psibase_app_keys")]:
        idx = text.index('dependencies = [', text.index(f'name = "{name}"'))
        text = text[:idx] + text[idx:].replace(' "psibase_client_plugin",', f' "{dep}",\n "psibase_client_plugin",', 1)
    lock.write_text(text)
    replace(ROOT / "site", app / "site-settings")
    (workspace / "site").mkdir(exist_ok=True)
    shutil.copyfile(ROOT / "site/message-schema", workspace / "site/message-schema")
    replace(ROOT / "appstore", app / "listing/appstore")
    shutil.copyfile(ROOT / "profile.json", app / "listing/profile.json")
    for path in ("ui/dist", "client-plugin/dist"):
        (app / path).mkdir(exist_ok=True)
    return workspace


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--psibase", required=True, type=Path, help="Git checkout containing the pinned Psibase revision")
    parser.add_argument("--psio", type=Path, help="PSIO Git checkout, defaults to PSIBASE/external/psio")
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--chain", action="store_true", help="Run psitest service tests instead of host Rust tests")
    mode.add_argument("--plugin", action="store_true", help="Run the core and current plugin tests offline")
    parser.add_argument("--only", action="append", choices=["chat-core", "chat-wire", "chat-client-plugin"],
                        help="With --plugin: test this crate alone (may be given more than once)")
    parser.add_argument("--check-service", action="store_true",
                        help="With --plugin: only type-check the service for this machine (no chain, nothing is run)")
    parser.add_argument("--cargo-psibase", default="cargo-psibase", help="Path to the Cargo extension for --chain")
    parser.add_argument("--psitest", default="psitest", help="Path to psitest or psitest-rs for --chain")
    args = parser.parse_args()
    if args.only and not args.plugin:
        parser.error("--only goes with --plugin")
    if args.check_service and (not args.plugin or args.only):
        parser.error("--check-service goes with --plugin and without --only")
    env = dict(os.environ, RUSTUP_TOOLCHAIN=RUST)
    with TemporaryDirectory(prefix="chat-native-") as tmp:
        scratch = Path(tmp)
        target = Path(env.get("CARGO_TARGET_DIR", scratch / "target")).resolve()
        if target.is_relative_to(ROOT):
            parser.error("choose CARGO_TARGET_DIR outside the Chat checkout")
        psio = args.psio or args.psibase / "external/psio"
        if args.chain:
            workspace = service_sources(scratch, args.psibase, psio)
            cargo = shutil.which(args.cargo_psibase)
            tester = shutil.which(args.psitest)
            if not cargo or not tester:
                parser.error("use --cargo-psibase and --psitest to select the installed tools")
            command = [Path(cargo).absolute(), "test", "--manifest-path", "Chat/service/Cargo.toml",
                       "--target-dir", target, "--psitest", Path(tester).absolute()]
        else:
            workspace = plugin_sources(scratch, args.psibase, psio, not args.plugin, args.check_service)
            command = ["cargo", "check" if args.check_service else "test", "--target-dir", target]
            checked = ["chat"] if args.check_service else None
            for crate in checked or (args.plugin and args.only) or ["chat-core", "chat-wire", "chat-client-plugin"]:
                command += ["-p", crate]
            if args.plugin:
                command.append("--offline")
            else:
                command += ["--release", "-p", "chat-cli-view"]
        subprocess.run(command, cwd=workspace, env=env, check=True)


if __name__ == "__main__":
    main()

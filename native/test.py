"""Run standalone Chat Cargo and psitest suites with pinned Psibase dependencies."""
import argparse
import os
from pathlib import Path
import shutil
import subprocess
import tarfile
from tempfile import TemporaryDirectory

ROOT = Path(__file__).resolve().parents[1]
PSIBASE = "dcea9c728f779e3fd1c2b515b4c639d3470f5dba"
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


def sources(temp, platform, psio):
    root = temp / "platform"
    export(platform, PSIBASE, root, "packages", "rust", "external/psizam-artifact-codec",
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
        for schema in ("schema.bin", "schema.graphql", "query.graphql"):
            if (source / schema).exists():
                shutil.copyfile(source / schema, app / target / schema)

    replace(ROOT / "site", app / "site-settings")
    replace(ROOT / "appstore", app / "listing/appstore")
    shutil.copyfile(ROOT / "profile.json", app / "listing/profile.json")
    for path in ("ui/dist", "client-plugin/dist"):
        (app / path).mkdir(exist_ok=True)
    return workspace


def add_powerplay_case(workspace, module):
    """Include this optional case only in the temporary psitest checkout."""
    source = workspace / "Chat/service/src"
    shutil.copyfile(module, source / "pwp.wasm")
    shutil.copyfile(ROOT / "native/work-round.rs", source / "work-round.rs")
    with (source / "tests.rs").open("a") as tests:
        tests.write('\ninclude!("work-round.rs");\n')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--psibase", required=True, type=Path, help="Git checkout containing the pinned Psibase revision")
    parser.add_argument("--psio", type=Path, help="PSIO Git checkout, defaults to PSIBASE/external/psio")
    parser.add_argument("--chain", action="store_true", help="Run psitest service tests instead of host Rust tests")
    parser.add_argument("--powerplay-wasm", type=Path,
                        help="Also deploy a local @pwp service Wasm and test native work quotes (--chain only)")
    parser.add_argument("--cargo-psibase", default="cargo-psibase", help="Path to the Cargo extension for --chain")
    parser.add_argument("--psitest", default="psitest", help="Path to psitest or psitest-rs for --chain")
    args = parser.parse_args()
    if args.powerplay_wasm and (not args.chain or not args.powerplay_wasm.is_file()):
        parser.error("--powerplay-wasm requires --chain and a path to pwp.wasm")
    env = dict(os.environ, RUSTUP_TOOLCHAIN=RUST)
    with TemporaryDirectory(prefix="chat-native-") as tmp:
        scratch = Path(tmp)
        target = Path(env.get("CARGO_TARGET_DIR", scratch / "target")).resolve()
        if target.is_relative_to(ROOT):
            parser.error("choose CARGO_TARGET_DIR outside the Chat checkout")
        workspace = sources(scratch, args.psibase, args.psio or args.psibase / "external/psio")
        if args.chain:
            if args.powerplay_wasm:
                add_powerplay_case(workspace, args.powerplay_wasm)
            cargo = shutil.which(args.cargo_psibase)
            tester = shutil.which(args.psitest)
            if not cargo or not tester:
                parser.error("use --cargo-psibase and --psitest to select the installed tools")
            command = [Path(cargo).absolute(), "test", "--manifest-path", "Chat/service/Cargo.toml",
                       "--target-dir", target, "--psitest", Path(tester).absolute()]
        else:
            rustc = subprocess.check_output(["rustc", "-vV"], env=env, text=True)
            host = next(line.split()[1] for line in rustc.splitlines() if line.startswith("host: "))
            command = ["cargo", "test", "--release", "--locked", "--target", host, "--target-dir", target,
                       "-p", "chat-core", "-p", "chat-wire", "-p", "chat-client-plugin",
                       "-p", "chat-cli-view", "-p", "r-chat"]
        subprocess.run(command, cwd=workspace, env=env, check=True)


if __name__ == "__main__":
    main()

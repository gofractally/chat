"""Assemble a disposable test fixture from the common SDK and Chat's verifier."""
import argparse
from pathlib import Path
import shutil
import subprocess

parser = argparse.ArgumentParser()
parser.add_argument("psibase", type=Path)
parser.add_argument("destination", type=Path)
parser.add_argument("--judge", type=Path)
args = parser.parse_args()
source = Path(__file__).resolve().parent
sdk = args.psibase / "packages/user/CommonApi/common/packages/common-lib"
modules = [sdk/"src/rooms"/(name+".ts") for name in ("codec", "work", "pull", "host", "webrtc", "public", "inventory")]
tests = [source/"rtc.cjs", args.judge or source/"judge.wasm", *source.glob("*.test.mjs")]
for path in modules + tests:
    if not path.is_file():
        parser.error(f"Missing {path}")
args.destination.mkdir()
for path in tests:
    shutil.copyfile(path, args.destination/("judge.wasm" if path.suffix == ".wasm" else path.name))
shutil.copytree(source/"tests", args.destination/"tests")
# Only the disposable fixture contains emitted modules. Bundle the same
# TypeScript sources (including the reflected PSIO codec) as the browser.
subprocess.run(["esbuild", *map(str, modules), "--bundle", "--format=esm",
                "--platform=neutral", "--out-extension:.js=.mjs",
                "--outdir="+str(args.destination)], check=True)

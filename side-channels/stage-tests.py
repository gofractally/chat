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
modules = [sdk/"src/rooms"/(name+".mjs") for name in ("codec", "work", "pull", "host", "webrtc", "public")]
tests = [source/"rtc.cjs", args.judge or source/"judge.wasm", *source.glob("*.test.mjs")]
for path in modules + tests:
    if not path.is_file():
        parser.error(f"Missing {path}")
args.destination.mkdir()
for path in modules + tests:
    shutil.copyfile(path, args.destination/("judge.wasm" if path.suffix == ".wasm" else path.name))
shutil.copytree(source/"tests", args.destination/"tests")
# Resolve the SDK's TypeScript PSIO dependency as the browser build does.
subprocess.run(["esbuild", str(sdk/"src/rooms/inventory.mjs"), "--bundle",
                "--format=esm", "--platform=neutral", "--external:./codec.mjs",
                "--outfile="+str(args.destination/"inventory.mjs")], check=True)

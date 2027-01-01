"""Build the room judge for a browser without changing the application workspace."""
import argparse
import importlib.util
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

here = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("chat_native", here.parent / "native/test.py")
native = importlib.util.module_from_spec(spec)
spec.loader.exec_module(native)
parser = argparse.ArgumentParser()
parser.add_argument("psibase", type=Path)
parser.add_argument("psio", type=Path)
parser.add_argument("--out", type=Path, default=here / "judge.wasm")
opt = parser.parse_args()
with tempfile.TemporaryDirectory(prefix="channel-") as tmp:
    root = native.plugin_sources(Path(tmp),opt.psibase.resolve(),opt.psio.resolve(),False)
    toml = root / "Cargo.toml"
    toml.write_text(toml.read_text().replace("members = [",'members = ["channel-judge", ',1))
    crate = root / "channel-judge"
    crate.mkdir()
    (crate / "Cargo.toml").write_text("""[package]
name = "channel-judge"
version = "0.1.0"
edition = "2021"
[lib]
path = "judge.rs"
crate-type = ["cdylib"]
[dependencies]
chat-core = {path = "../chat-core"}
psio.workspace = true
""")
    shutil.copyfile(here / "judge.rs", crate / "judge.rs")
    target = Path(os.environ.get("CARGO_TARGET_DIR", root / "target")).resolve()
    def cargo(*args):
        subprocess.run(["cargo", "+" + native.RUST, *args, "-p", "channel-judge",
            "--target-dir",target,"--offline"],cwd=root,check=True)
    cargo("test")
    cargo("build", "--target", "wasm32-unknown-unknown", "--release")
    shutil.copyfile(target / "wasm32-unknown-unknown/release/channel_judge.wasm",opt.out)

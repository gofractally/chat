"""Package the SDK service for a Psibase node. Local only, no HTTP server or privileged flags."""
from pathlib import Path
from hashlib import sha256
from zipfile import ZipFile, ZipInfo
import base64
import json
import sys

src, dest = map(Path, sys.argv[1:3])
server = src / "server"
test = sys.argv[3:] == ["--test-fixture"]
service = "chatbench" if test else "roomlink"
meta = dict(name="ChatBench" if test else "ChatRoomLink", version="0.3.0", scope="local",
            description="Disposable load fixture" if test else "Chat public room WebRTC introductions across nodes",
            depends=[], accounts=[service], services=[service], exports=[dict(name=service, service=service)])
info = dict(flags=[], schema=json.loads((server / (service + ".schema.json")).read_bytes()))
if test:
    info["server"] = service
assert info["schema"]["service"] == service


def encode(value):
    return json.dumps(value, separators=(",", ":")).encode()


dest.mkdir(parents=True, exist_ok=True)
package = dest / (meta["name"] + ".psi")
with ZipFile(package, "w") as out:
    out.writestr(ZipInfo("meta.json"), encode(meta))
    out.writestr(ZipInfo("service/" + service + ".json"), encode(info))
    out.writestr(ZipInfo("service/" + service + ".wasm"), (server / (service + ".wasm")).read_bytes())
digest = sha256(package.read_bytes()).digest()
cid = "b" + base64.b32encode(bytes([1,85,18,32])+digest).decode().rstrip("=").lower()
(dest/"index.json").write_bytes(encode([dict(meta, file=package.name, sha256=digest.hex(), ipfs=cid)]))

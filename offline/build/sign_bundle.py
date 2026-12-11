"""Sign the exact file inventory of a locally assembled AgentOS bundle."""
import argparse
import hashlib
import json
from pathlib import Path

from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey

parser = argparse.ArgumentParser()
parser.add_argument("directory", type=Path)
parser.add_argument("kind", choices=["install", "update", "prerequisites", "acp"])
parser.add_argument("version")
parser.add_argument("--key", required=True, type=Path)
args = parser.parse_args()
root = args.directory.resolve(strict=True)
key = args.key.resolve(strict=True)
if key.is_relative_to(root):
    parser.error("private key must be outside bundle")
private = Ed25519PrivateKey.from_private_bytes(key.read_bytes())
artifacts = {}
for path in sorted(root.rglob("*")):
    if path.is_symlink():
        raise ValueError("symlink in bundle")
    if not path.is_file() or path in (root / "manifest.json", root / "manifest.sig"):
        continue
    with path.open("rb") as stream:
        artifacts[path.relative_to(root).as_posix()] = {
            "size":path.stat().st_size, "sha256":hashlib.file_digest(stream,"sha256").hexdigest()
        }
required = {"install": {"linux/rootfs.tar.gz"}, "update": {"linux/agentos-core"},
            "acp":{"acp/catalog.json","metadata/sbom.json","metadata/LICENSE.txt"},
            "prerequisites": {"wsl.3.0.5.0.x64.msi", "MicrosoftEdgeWebView2RuntimeInstallerX64.exe"}}[args.kind]
if not required.issubset(artifacts):
    raise ValueError("required payload missing")
data = (json.dumps({"schema":"agentos.offline.v1","kind":args.kind,"version":args.version,
                    "arch":"amd64","artifacts":artifacts}, sort_keys=True, indent=2)+"\n").encode()
(root/"manifest.json").write_bytes(data)
(root/"manifest.sig").write_bytes(private.sign(data))

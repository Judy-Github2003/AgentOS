"""Emit a locked Debian package inventory and SPDX package records from signed upstream metadata."""
import gzip
import json
import sys
from pathlib import Path
from datetime import datetime, timezone

cache, output = map(Path, sys.argv[1:3])
installed = dict((v[0],v[1]) for v in (r.split("\t") for r in (output/"packages.tsv").read_text().splitlines()))
records = []
spdx = []
for block in gzip.open(cache/"Packages.gz","rt").read().strip().split("\n\n"):
    row = dict(x.split(": ",1) for x in block.splitlines() if x and not x[0].isspace() and ": " in x)
    name, ver = row["Package"],row["Version"]
    if installed.get(name) != ver:
        raise ValueError(f"unexpected package {name} {ver}")
    ident = "SPDXRef-" + name.replace("+","-plus-")
    records.append({k:row[k] for k in ("Package","Version","Architecture","Filename","SHA256","Size")})
    spdx.append({"SPDXID":ident,"name":name,"versionInfo":ver,"downloadLocation":"NOASSERTION",
                 "filesAnalyzed":False,"licenseConcluded":"NOASSERTION","licenseDeclared":"NOASSERTION",
                 "copyrightText":"NOASSERTION","checksums":[{"algorithm":"SHA256","checksumValue":row["SHA256"]}],
                 "comment":f"Installed copyright file: /usr/share/doc/{name}/copyright"})
assert len(records)==len(installed)
(output/"packages.lock.json").write_text(json.dumps(records,indent=2)+"\n")
(output/"debian.spdx.json").write_text(json.dumps({
    "spdxVersion":"SPDX-2.3","dataLicense":"CC0-1.0","SPDXID":"SPDXRef-DOCUMENT",
    "name":"AgentOS Debian 13.8 system packages","documentNamespace":"urn:agentos:debian:trixie:20261123:core-0.1.0",
    "creationInfo":{"creators":["Tool: AgentOS package_inventory.py"],
                    "created":datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")},
    "packages":spdx,"documentDescribes":[p["SPDXID"] for p in spdx]},indent=2)+"\n")

"""Create a basic SPDX dependency inventory from committed lock files."""
import datetime
import hashlib
import json
import re
import sys
import tomllib
from pathlib import Path

repo = Path(__file__).resolve().parents[2]
output = Path(sys.argv[1])
manifests = ("offline/core","offline/host","offline/release","offline/studio","pilot/gateway",
             "runtime","adapters/odoo-p1","adapters/dolibarr-p1")
records = {}

def add(ecosystem, name, version, url, hash_value=None, license_name="NOASSERTION"):
    key = (ecosystem,name,version)
    if key in records:
        return
    ident = "SPDXRef-" + hashlib.sha256(repr(key).encode()).hexdigest()[:24]
    record = {"SPDXID":ident,"name":name,"versionInfo":version,"downloadLocation":url,
              "filesAnalyzed":False,"licenseConcluded":"NOASSERTION","licenseDeclared":license_name,
              "copyrightText":"NOASSERTION","comment":ecosystem}
    if hash_value:
        record["checksums"]=[{"algorithm":"SHA256","checksumValue":hash_value}]
    records[key]=record

for parent in manifests:
    filename=repo/parent/"Cargo.lock"
    for p in tomllib.loads(filename.read_text())["package"]:
        name,version=p["name"],p["version"]
        src=f"https://static.crates.io/crates/{name}/{name}-{version}.crate" if p.get("source","").startswith("registry+") else "NOASSERTION"
        add("cargo",name,version,src,p.get("checksum"))

for lock in (repo/"offline/ui/package-lock.json",repo/"pilot/browser/package-lock.json"):
    if not lock.exists():
        continue
    for location,v in json.loads(lock.read_text(encoding="utf-8-sig"))["packages"].items():
        url=v.get("resolved")
        if not url:
            continue
        name=location.split("node_modules/")[-1]
        lic=v.get("license","NOASSERTION")
        if not re.fullmatch(r"[A-Za-z0-9.+-]+",lic):
            lic="NOASSERTION"
        add("npm",name,v["version"],url,license_name=lic)

for row in records.values():
    if row["downloadLocation"] != "NOASSERTION" and row["comment"]=="cargo":
        name,version=row["name"],row["versionInfo"]
        roots=[Path.home()/".cargo/registry/src"]
        if len(sys.argv)>2:
            roots.extend(Path(p) for p in sys.argv[2:])
        p=next((f for r in roots for f in r.glob(f"*/{name}-{version}/Cargo.toml")),None)
        if p:
            lic=tomllib.loads(p.read_text())["package"].get("license")
            if lic:row["licenseDeclared"]=lic.replace(" / "," OR ")

obj={"spdxVersion":"SPDX-2.3","dataLicense":"CC0-1.0","SPDXID":"SPDXRef-DOCUMENT",
     "name":"AgentOS Studio Customer Pilot 0.2.0","documentNamespace":"urn:agentos:pilot-020:dependency-locks",
     "creationInfo":{"creators":["Tool: AgentOS pilot/build/sbom.py"],
                     "created":datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")},
     "packages":list(records.values()),"documentDescribes":[p["SPDXID"] for p in records.values()]}
output.write_text(json.dumps(obj,indent=2)+"\n")
print(len(records))

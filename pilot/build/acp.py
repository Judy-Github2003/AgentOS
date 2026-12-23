"""Assemble signed ACPs with source references and fresh P1 qualification receipts."""
import json
from pathlib import Path
import shutil
import subprocess
import sys

repo = Path(__file__).resolve().parents[2]
out, receipts, sbom, key = map(Path,sys.argv[1:])
catalog = json.loads((repo/"pilot/lab/acp.json").read_text())
for row in catalog:
    path = out/row["id"]
    for relative in ("acp","metadata","p1","sdk/agentos_p1"):
        (path/relative).mkdir(parents=True,exist_ok=True)
    site = row["instance_id"]
    receipt = receipts/f"gateway-{site}.json"
    evidence = json.loads(receipt.read_text())
    if evidence["passed"] is not True or evidence["deployment"]["erp_version"]!=row["erp_version"]:
        raise ValueError(f"wrong P1 evidence for {site}")
    row = {**row, "enabled":False}
    (path/"acp/catalog.json").write_text(json.dumps([row],indent=2)+"\n")
    (path/"manifest.yaml").write_text(json.dumps({
        "apiVersion":"agentos.io/v1","kind":"CapabilityPackage",
        "metadata":{"id":row["id"],"version":row["version"]},
        "target":{"id":site,"verified_version":row["erp_version"]},
        "runtime":{"language":"rust","baseline":"df272ec","runtime_source":"runtime/",
                   "adapter_source":f"adapters/{site}/","deployment":evidence["deployment"]},
        "capabilities":row["capabilities"],"security":{"default_read_only":True,"write_requires_permission":True},
        "verification":{"scope":"synthetic local lab","status":"verified","evidence":"p1/receipt.json"}
    },indent=2)+"\n")
    shutil.copyfile(sbom,path/"metadata/sbom.json")
    shutil.copyfile(receipt,path/"p1/receipt.json")
    shutil.copyfile(repo/f"adapters/{site}/Cargo.lock",path/"p1/adapter.cargo.lock")
    shutil.copyfile(repo/"runtime/Cargo.lock",path/"p1/runtime.cargo.lock")
    for name in ("__init__.py","pilot.py"):
        shutil.copyfile(repo/"sdk/python/agentos_p1"/name,path/"sdk/agentos_p1"/name)
    shutil.copyfile(repo/"pilot/CONTRACT.md",path/"acp/workflow.md")
    shutil.copyfile(repo/"tests/p1_gateway.py",path/"p1/acceptance.py")
    (path/"metadata/LICENSE.txt").write_text("Internal AgentOS pilot. Baseline distribution license requires owner review. Third-party dependency declarations and source URLs are in metadata/sbom.json.\n")
    subprocess.run([sys.executable,repo/"offline/build/sign_bundle.py",path,"acp",row["version"],"--key",key],check=True)
    print(path)

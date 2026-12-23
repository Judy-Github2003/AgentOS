"""Certify the two fixed lab deployments against successful regression receipts."""
import argparse
import hashlib
import json
import os
import sys
import time
import subprocess
import sqlite3
from pathlib import Path

from p1_inventory import RELEASES, SITES, atomic, docker, profile_fingerprint

REPO = Path(__file__).resolve().parents[1]
EVIDENCE = Path(os.environ.get("AGENTOS_P1_EVIDENCE", REPO / "docs/discovery/P1/evidence")).resolve()
if not EVIDENCE.is_relative_to(REPO):
    raise ValueError("Registry receipts must remain under the verified source tree")
LIFECYCLE = ["observed", "correlated", "hypothesized", "verified", "production_approved",
             "needs_revalidation", "deprecated"]


def read(path):
    return json.loads(path.read_text(encoding="utf-8"))


def digest(path):
    h = hashlib.sha256()
    with path.open("rb") as f:
        for block in iter(lambda: f.read(262144), b""):
            h.update(block)
    return h.hexdigest()


def live_images(site):
    project = SITES[site][0]
    ids = docker("ps", "--filter", "label=com.docker.compose.project="+project, "--format", "{{.ID}}").splitlines()
    if len(ids) != 2:
        raise ValueError("Deployment service count changed")
    fmt = '{{index .Config.Labels "com.docker.compose.service"}} {{.Image}}'
    return dict(x.split() for x in docker("inspect", "--format", fmt, *ids).splitlines())


def check(site, mode, tool=None):
    directory = Path(os.environ["AGENTOS_P1_STATE"]) / site
    current = read(directory / "discovery.json")
    # Persistent sessions periodically refresh the controls and assets as well as the image gate.
    if mode == "check" and time.time_ns()-current["recorded_unix_ns"] > 300_000_000_000:
        subprocess.run(["bash",str(REPO/"scripts/p1-discovery.sh"),"inventory",site],
                       stdout=subprocess.DEVNULL,check=True,timeout=40)
        current = read(directory / "discovery.json")
    path = directory / "registry.json"
    with sqlite3.connect((directory/"runtime.sqlite3").as_uri()+"?mode=ro", uri=True) as db:
        ledger_id,=db.execute("SELECT uuid FROM ledger_identity WHERE singleton=1").fetchone()
    if current["erp_instance_id"] != site:
        raise ValueError("Unexpected inventory identity")
    images = {k:v["image_id"] for k,v in current["services"].items()}
    facts = {"erp_instance_id":site,"erp_version":current["release_version"],
             "images":images,"compatibility_fingerprint":profile_fingerprint(current),
             "adapter_sha256":digest(Path(os.environ["AGENTOS_P1_ADAPTER"])),
             "runtime_sha256":digest(Path(os.environ.get("AGENTOS_P1_RUNNING_BIN") or os.environ["AGENTOS_P1_RUNTIME"])),
             "suite_sha256":digest(REPO/"tests/p1_gateway.py"),
             "runtime_lock_sha256":digest(REPO/"runtime/Cargo.lock")}
    receipt_path = EVIDENCE / ("gateway-"+site+".json")
    if mode == "check":
        entry = read(path)
        if (not current["known_release"] or current.get("business_schema",{}).get("coverage")!="complete"
            or entry.get("ledger_id")!=ledger_id or images != live_images(site) or
            entry.get("deployment") != facts or entry.get("receipt_sha256") != digest(receipt_path)):
            if entry.get("status") != "needs_revalidation":
                entry["status"] = "needs_revalidation"
                for cap in entry["capabilities"]:
                    cap["status"] = "needs_revalidation"
                atomic(path, entry)
            raise ValueError("Deployment or test result changed")
        if entry["status"] != "verified" or tool and not any(
            c["tool"] == tool and c["status"] == "verified" for c in entry["capabilities"]
        ):
            raise ValueError("Requested capability requires regression")
        return entry
    receipt = read(receipt_path)
    if path.exists() and read(path).get("ledger_id") not in (None,ledger_id):
        raise ValueError("Restore the ledger paired with this registration")
    if (not current["known_release"] or current.get("business_schema",{}).get("coverage")!="complete"
        or RELEASES[site][1] != facts["erp_version"] or images != live_images(site)
        or receipt.get("passed") is not True or receipt.get("deployment") != facts
        or receipt.get("suite_version") != "agentos.gateway.regression.v1"):
        raise ValueError("A passing release-matched integration receipt is required")
    entry = {"schema":"agentos.registry.v1","status":"verified","production_approved":False,
             "lifecycle":LIFECYCLE,"scope":"lab","deployment":facts,"ledger_id":ledger_id,
             "deployment_mode":"rootless Compose, local loopback","api_version":receipt["api"],
             "frontend":current["system_model"]["frontend_on_observed_page"],
             "dependencies":receipt["dependencies"],"suite_version":receipt["suite_version"],
             "receipt":str(receipt_path.relative_to(REPO)),"receipt_sha256":digest(receipt_path),
             "capabilities":[{"tool":name,"status":"verified" if name in receipt["exercised"] else "observed",
                              "evidence":str(receipt_path.relative_to(REPO)),"erp_version":facts["erp_version"]}
                             for name in sorted(receipt["advertised"])],
             "unsupported":receipt["unsupported"]}
    atomic(path,entry)
    atomic(EVIDENCE/("registry-"+site+".json"),entry)
    return entry


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("mode",choices=["certify","check"])
    p.add_argument("site",choices=SITES)
    p.add_argument("tool",nargs="?")
    a = p.parse_args()
    try:
        print(check(a.site,a.mode,a.tool)["status"])
    except (OSError, KeyError, ValueError, RuntimeError, sqlite3.Error, subprocess.SubprocessError) as e:
        print("Registry validation failed:",type(e).__name__,file=sys.stderr)
        raise SystemExit(1)

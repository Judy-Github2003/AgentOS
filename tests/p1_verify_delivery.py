"""Offline checks for the frozen P1 receipts; run with ordinary Python from any directory."""
import hashlib
import json
from pathlib import Path
import re

ROOT=Path(__file__).resolve().parents[1]
DOC=ROOT/"docs/discovery/P1"
EVIDENCE=DOC/"evidence"

def digest(p):
    return hashlib.sha256(p.read_bytes()).hexdigest()

def read(name):
    return json.loads((EVIDENCE/(name+".json")).read_text(encoding="utf-8"))

def main():
    required="ARCHITECTURE EXECUTION_RECORD ODOO_ADAPTER DOLIBARR_BLIND_TEST SYSTEM_DISCOVERY EVENT_CORRELATION API_CONTRACT MCP_CONTRACT PYTHON_SDK SECURITY_MODEL PERFORMANCE COMPATIBILITY ACCEPTANCE LIMITATIONS".split()
    for filename in ["P1_"+x+".md" for x in required]+["P2_PROPOSAL.md","P0_EVIDENCE_MANIFEST.md"]:
        assert (DOC/filename).is_file(),filename
    for p in DOC.rglob("*.md"):
        for label in re.findall(r"\]\(([^)\n]+)\)",p.read_text(encoding="utf-8")):
            if label.startswith(("https:","http:","#")):continue
            assert (p.parent/label.split("#",1)[0]).exists(),(p.name,label)
    blind=DOC/"blind"
    independent=read("dolibarr-independent")
    assert digest(blind/"SHA256SUMS.txt")==independent["freeze_sha256"]=="cc41191d9b2699fe8b7204cc7035b4ad03aae092efb5376da00628db14f1b054"
    for line in (blind/"SHA256SUMS.txt").read_text().splitlines():
        expected,name=line.split("  ",1)
        assert digest(blind/name)==expected,name
    assert independent["rest_matches_sql_and_ui"] and independent["sql_transaction_read_only"]
    for site in ["odoo-p1","dolibarr-p1"]:
        r=read("registry-"+site)
        gateway=read("gateway-"+site)
        gate=read("release-gate-"+site)
        assert gateway["passed"] and gate["passed"] and r["deployment"]==gateway["deployment"]
        assert r["status"]=="verified" and r["production_approved"] is False
        assert digest(ROOT/r["receipt"])==r["receipt_sha256"]
        assert gateway["deployment"]["suite_sha256"]==digest(ROOT/"tests/p1_gateway.py")
        assert gate["fresh_ledger_with_copied_registry"]=="needs_revalidation" and gate["removed_native_field"]
        assert all(c["status"]=="verified" for c in r["capabilities"])
        assert len(r["capabilities"])==(15 if site=="odoo-p1" else 13)
        assert r["deployment"]["compatibility_fingerprint"]==read("inventory-"+site.removesuffix("-p1"))["compatibility_fingerprint"]
    a=read("odoo-acceptance")
    assert len(a["concurrent"])>=10 and len(a["recovered"])>=10 and a["negative_total"]>=20 and len(a["normal"])>=20
    assert read("odoo-independent-writes")["single_submissions"]==30
    assert read("dolibarr-regression")["strict_correct"]==100 and read("dolibarr-loss")["passed"]
    assert read("runtime-integrity")["passed"] and read("p0-compatibility")["passed"]
    assert read("p0-desktop-compatibility")["contract_version"]=="agentos.p0.v1"
    restarted=read("deployment-rollback")
    assert restarted["passed"] and restarted["all_four_stopped_and_restarted"] and restarted["before"]==restarted["after"]
    for name,fields in [("route-benchmarks","fields"),("route-dolibarr","strict_fields")]:
        data=read(name)
        assert data["complete"] and len(data["samples"])==100
        for route in "ABCD":
            rows=[r for r in data["samples"] if r["route"]==route]
            assert len(rows)==25 and all(r["ok"] and list(r[fields].values())==[True,True] for r in rows)
    for prefix in ["correlation","correlation-repeat"]:
        p=read(prefix+"-performance")
        assert digest(EVIDENCE/(prefix+"-raw.json"))==p["sha256_raw"]
        assert p["server_receipts"]==100
        assert sum(m["received"] for m in p["modes"].values())==sum(m["expected"] for m in p["modes"].values())==2000
    control=read("correlation-controls")
    assert control["false_positives"]==0 and control["negative_cases"]==control["valid_passed"]==100
    assert read("timeline-integration")["other_role"]=="not_found"
    print("PASS: delivery documents, links, frozen bytes, two release gates, ERP workflows, 200 route samples, 200 correlated operations and negative controls")

if __name__=="__main__":
    main()

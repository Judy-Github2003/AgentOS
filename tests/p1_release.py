"""Exercise a certified deployment and controlled version drift without replacing either ERP."""
import argparse
import json
import os
from pathlib import Path
import tempfile
import sqlite3
import time
import uuid
import sys
ROOT=Path(__file__).resolve().parents[1]
sys.path[:0]=[str(ROOT/"sdk/python"),str(ROOT/"discovery")]
from agentos_p1 import Client
from p1_inventory import atomic, profile_fingerprint

def test(site):
    lab=Path.home()/".local/share/agentos-discovery-lab"
    evidence=ROOT/"docs/discovery/P1/evidence"
    state=Path(tempfile.mkdtemp(prefix="p1-release-",dir=lab))
    source=Path(os.environ["AGENTOS_P1_STATE"])/site
    dest=state/site
    dest.mkdir(mode=0o700)
    profile=json.loads((source/"discovery.json").read_text())
    atomic(dest/"discovery.json",profile)
    atomic(dest/"registry.json",json.loads((source/"registry.json").read_text()))
    # Restore the real ledger via SQLite's consistent backup API. A fresh, empty ledger is untrusted.
    with sqlite3.connect((source/"runtime.sqlite3").as_uri()+"?mode=ro",uri=True) as original_db, sqlite3.connect(dest/"runtime.sqlite3") as snapshot:
        original_db.backup(snapshot)
    receipt=json.loads((evidence/("gateway-"+site+".json")).read_text())
    order_id=receipt["synthetic_order"]["id"]
    adapter=lab/("p1-build/odoo/debug/agentos-p1-odoo" if site=="odoo-p1" else "p1-dolibarr/build/debug/agentos-p1-dolibarr")
    env=dict(os.environ,AGENTOS_P1_STATE=str(state),AGENTOS_P1_INSTANCE=site,AGENTOS_P1_ROLE="buyer",AGENTOS_P1_ADAPTER=str(adapter))
    env.pop("AGENTOS_P1_ENROLLMENT",None)
    with Client(env["AGENTOS_P1_RUNTIME"],env=env) as client:
        order=client.call("purchase_order.get",{"id":order_id})
        sid=order["partner_id"][0] if site=="odoo-p1" else order["supplier_id"]
        pid=order["lines"][0]["product_id"]
        args={"supplier_id":sid,"lines":[{"product_id":pid,"unit_price":18.75,"quantity":1,
                                         "tax_rate":15 if site=="odoo-p1" else 0}]}
        def ctx():
            key="release-"+uuid.uuid4().hex[:18]
            return {"operation_id":key,"idempotency_key":key,"expected_state":"absent"}
        before=ctx()
        created=client.call("purchase_order.create_draft",args,context=before)
        assert created["state"]=="draft"
        # Remove one observed required native field in an isolated copy, preserving the live deployment.
        original=json.loads((dest/"discovery.json").read_text())
        drift=json.loads(json.dumps(original))
        model="purchase.order" if site=="odoo-p1" else "supplierorders"
        field="amount_total" if site=="odoo-p1" else "total_ttc"
        del drift["business_schema"]["models"][model]["fields"][field]
        drift["compatibility_fingerprint"]=profile_fingerprint(drift)
        drift["recorded_unix_ns"]=time.time_ns()
        atomic(dest/"discovery.json",drift)
        after=ctx()
        r=client.request("purchase_order.create_draft",args,context=after)
        assert r["code"]=="needs_revalidation" and not r["ok"],r
        pending=client.request("operation.status",{"operation_id":after["operation_id"]})
        assert pending["code"]=="not_found"
        assert json.loads((dest/"registry.json").read_text())["status"]=="needs_revalidation"
        assert client.call("purchase_order.create_draft",args,context=before)["id"]==created["id"]
        atomic(dest/"discovery.json",original)
        assert client.request("purchase_order.create_draft",args,context=ctx())["code"]=="needs_revalidation"
    empty=Path(tempfile.mkdtemp(prefix="p1-empty-ledger-",dir=lab))
    (empty/site).mkdir(mode=0o700)
    atomic(empty/site/"registry.json",json.loads((source/"registry.json").read_text()))
    atomic(empty/site/"discovery.json",profile)
    with Client(env["AGENTOS_P1_RUNTIME"],env=dict(env,AGENTOS_P1_STATE=str(empty))) as client:
        assert client.request("purchase_order.create_draft",args,context=ctx())["code"]=="needs_revalidation"
    atomic(evidence/("release-gate-"+site+".json"),{"passed":True,"site":site,"fresh_ledger_with_copied_registry":"needs_revalidation",
           "certified_write":{"id":created["id"],"state":"draft"},"mismatch":"needs_revalidation",
           "removed_native_field":model+"."+field,"new_ledger_operation_after_change":False,"cached_replay_same_id":True,
           "restored_fingerprint_without_requalification":"needs_revalidation","actual_erp_changed":False})
    print(site,"certified write and release drift PASS")

if __name__=="__main__":
    parser=argparse.ArgumentParser()
    parser.add_argument("site",choices=["odoo-p1","dolibarr-p1"])
    test(parser.parse_args().site)

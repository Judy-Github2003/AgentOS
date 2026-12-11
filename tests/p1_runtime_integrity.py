#!/usr/bin/env python3
"""Offline runtime protocol regression. Every simulated ERP interaction is a local counter."""
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import shutil
import sqlite3
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
LAB = Path.home() / ".local/share/agentos-discovery-lab"

def mock_adapter():
    msg = json.load(sys.stdin)
    tool = msg["tool"]
    if tool == "erp.capabilities":
        print(json.dumps({"ok":True,"result":{"erp_version":"19.0.20261203","tools":["supplier.create"]}}))
        return
    if tool != "supplier.create":
        raise ValueError("The offline fixture implements only supplier.create")
    name = msg["arguments"]["name"]
    allowed = name != "simulated-business-rejection"
    trace = Path(__file__).parent/"mock-calls.jsonl"
    with trace.open("a") as record:
        record.write(json.dumps({"name":name,"operation_id":msg["context"]["operation_id"],
                                 "permitted_local_write":allowed})+"\n")
    if not allowed:
        print(json.dumps({"ok":False,"code":"BUSINESS_RULE","message":"Fixture rejected this write before mutation"}))
        return
    if name == "simulated-incomplete-ok":
        print(json.dumps({"ok":True}))
        return
    if name == "simulated-missing-id":
        print(json.dumps({"ok":True,"result":{"name":name}}))
        return
    # Every successful simulated native mutation gets a fresh local integer.
    assigned = len(trace.read_text().splitlines())
    print(json.dumps({"ok":True,"result":{"id":assigned,"raw_id":assigned,"name":name,
          "standard_id":f"urn:agentos:lab:odoo-p1:Supplier:{assigned}","erp_instance_id":"odoo-p1"}}))
    if name == "simulated-nonzero-after-stdout":
        sys.exit(23)

def main():
    sys.path.insert(0,str(ROOT/"sdk/python"))
    from agentos_p1 import Client
    runtime = Path(os.getenv("AGENTOS_P1_RUNTIME",LAB/"p1-build/runtime/debug/agentos-business-runtime")).resolve(strict=True)
    report = {"utc":datetime.now(timezone.utc).isoformat(),"fixture":"isolated offline counting mock","role":"buyer",
              "erp_connection":False,"runtime_sha256":hashlib.sha256(runtime.read_bytes()).hexdigest()}
    with tempfile.TemporaryDirectory(prefix="agentos-integrity-") as path:
        private = Path(path)
        mock = private/"runtime-counting-mock"
        shutil.copyfile(__file__,mock)
        mock.chmod(0o700)
        trace = private/"mock-calls.jsonl"
        trace.touch(mode=0o600)
        state = private/"ledger"
        env = {**os.environ,"AGENTOS_P1_INSTANCE":"odoo-p1","AGENTOS_P1_ROLE":"buyer",
               "AGENTOS_P1_ADAPTER":str(mock),"AGENTOS_P1_STATE":str(state),"AGENTOS_P1_ENROLLMENT":"1"}
        def counts():
            rows=[json.loads(line) for line in trace.read_text().splitlines()]
            return len(rows),sum(row["permitted_local_write"] for row in rows)
        def ctx(op,key):
            return {"operation_id":op,"idempotency_key":key,"expected_state":"absent"}
        with Client(runtime,env=env) as client:
            def write(name,op,key):
                return client.request("supplier.create",{"name":name},context=ctx(op,key))
            first = write("original supplier","op-a","key-a")
            assert first["ok"] and first["state"]=="CONFIRMED" and first["result"]["id"]==1,first
            mismatch = write("original supplier","op-b","key-a")
            assert not mismatch["ok"] and mismatch["code"]=="operation_conflict" and "result" not in mismatch,mismatch
            assert counts()==(1,1)
            assert write("original supplier","op-a","key-a")==first
            assert counts()==(1,1)
            absent = client.request("operation.status",{"operation_id":"op-b"})
            assert not absent["ok"] and absent["code"]=="not_found",absent
            report["same_key_different_operation"]={"code":mismatch["code"],"foreign_result_returned":False,
                                                    "original_replay_equals_receipt":True,"local_writes":1}
            unknown=[]
            for n,kind in enumerate(["incomplete-ok","missing-id","nonzero-after-stdout"],start=1):
                op=f"unknown-op-{n}"; key=f"unknown-key-{n}"
                before=counts()
                initial=write("simulated-"+kind,op,key)
                assert not initial["ok"] and initial["state"]=="UNKNOWN" and initial["code"]=="unknown", (kind,initial)
                same=write("simulated-"+kind,op,key)
                assert not same["ok"] and same["state"]=="UNKNOWN",same
                stored=client.call("operation.status",{"operation_id":op})
                assert stored["state"]=="UNKNOWN" and "result" not in stored["reply"],stored
                after=counts()
                assert after==(before[0]+1,before[1]+1)
                unknown.append({"case":kind,"initial_state":initial["state"],"replayed_state":same["state"],
                                "persisted_state":stored["state"],"local_write_dispatches":1})
            report["malformed_or_failed_child"]=unknown
            before=counts()
            deny=write("simulated-business-rejection","refused-op","refused-key")
            assert not deny["ok"] and deny["state"]=="FAILED",deny
            assert write("simulated-business-rejection","refused-op","refused-key")==deny
            assert counts()==(before[0]+1,before[1])
            before_gate=counts()
            local_denials=[
                client.request("purchase_order.confirm",{"id":1},context=ctx("wrong-role","wrong-role")),
                client.request("product.create",{"name":"not advertised"},context=ctx("no-cap","no-cap")),
                client.request("supplier.create",{"bad":"wrong field"},context=ctx("bad-shape","bad-shape")),
                write("different supplier","op-a","unique-unused-key"),
            ]
            codes=[v["code"] for v in local_denials]
            assert all(not v["ok"] for v in local_denials) and codes==[
                "forbidden","unsupported","invalid_arguments","operation_conflict"],local_denials
            assert counts()==before_gate
            report["rejections"]={"business_refusal_state":deny["state"],"local_writes_after_business_refusal":0,
                                  "same_key_repeat_extra_dispatches":0,"gateway_codes":codes,"gateway_rejection_dispatches":0}
        db=state/"odoo-p1/runtime.sqlite3"
        with sqlite3.connect(db.as_uri()+"?mode=ro",uri=True) as con:
            states=dict(con.execute("SELECT state,COUNT(*) FROM operations GROUP BY state").fetchall())
            assert states=={"CONFIRMED":1,"FAILED":1,"UNKNOWN":3},states
            assert con.execute("SELECT COUNT(*) FROM operations WHERE id='op-b'").fetchone()==(0,)
        report["persisted_counts"]=states
        report["simulated_dispatches"],report["simulated_writes"]=counts()
    report["passed"]=True
    (ROOT/"docs/discovery/P1/evidence/runtime-integrity.json").write_text(json.dumps(report,indent=2)+"\n")
    print(json.dumps(report,indent=2))
if __name__=="__main__":
    if Path(sys.argv[0]).name=="runtime-counting-mock":
        mock_adapter()
    else:
        main()

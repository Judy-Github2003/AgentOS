#!/usr/bin/env python3
"""Drop an acknowledged ERP write reply and reconcile through a new real gateway process."""
import base64
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import shutil
import sqlite3
import subprocess
import sys
import tempfile
import uuid

LAB = Path.home() / ".local/share/agentos-discovery-lab"
ADAPTER = LAB / "p1-dolibarr/build/debug/agentos-p1-dolibarr"
RUNTIME = LAB / "p1-build/runtime/debug/agentos-business-runtime"

def proxy():
    """Private process boundary only. No credentials, input payloads or output payloads are logged."""
    raw = sys.stdin.buffer.read(300001)
    msg = json.loads(raw)
    result = subprocess.check_output([ADAPTER], input=raw, timeout=20)
    ok = json.loads(result)["ok"]
    drop = msg["tool"] == os.environ.get("DOLIBARR_LOSS_TOOL") and ok
    with Path(os.environ["DOLIBARR_LOSS_TRACE"]).open("a") as trace:
        trace.write(json.dumps({"tool":msg["tool"], "operation":msg["context"].get("operation_id"),
                                "adapter_ok":ok, "dropped":drop})+"\n")
    if not drop:
        sys.stdout.buffer.write(result)

def main():
    import p1_dolibarr as independent
    root = Path(__file__).resolve().parents[1]
    sys.path.insert(0,str(root/"sdk/python"))
    from agentos_p1 import Client
    state = Path(tempfile.mkdtemp(prefix="dolibarr-loss-",dir=LAB/"p1-dolibarr"))
    shim = state/"dolibarr-loss-proxy"
    shutil.copyfile(__file__,shim)
    shim.chmod(0o700)
    trace = state/"calls.jsonl"
    run = "doli-loss-"+uuid.uuid4().hex
    digest = lambda data: hashlib.sha256(data).hexdigest()
    env = dict(os.environ, AGENTOS_P1_INSTANCE="dolibarr-p1", AGENTOS_P1_ADAPTER=str(shim),
               AGENTOS_P1_STATE=str(state), AGENTOS_P1_ENROLLMENT="1", DOLIBARR_LOSS_TRACE=str(trace))
    def bound(role, drop=""):
        return Client(RUNTIME,env=dict(env,AGENTOS_P1_ROLE=role,DOLIBARR_LOSS_TOOL=drop))
    def context(suffix, expected):
        key = run+"-"+suffix
        return {"operation_id":key, "idempotency_key":key, "expected_state":expected}
    with bound("buyer") as client:
        sup,=client.call("supplier.search",{"query":"Juniper P1 Components"})["items"]
        product,=client.call("product.search",{"query":"P1-ALDER-12"})["items"]
        order = client.call("purchase_order.create_draft",{"supplier_id":sup["id"],"lines":[
            {"product_id":product["id"],"quantity":3,"unit_price":18.75,"tax_rate":0}]},context=context("create","absent"))
    oid = order["id"]
    token = "attachment-private-" + uuid.uuid4().hex + "-business-payload"
    body = token.encode()
    encoded = base64.b64encode(body).decode()
    upload = {"order_id":oid,"name":"lost-response.txt","content_base64":encoded}
    checks = []
    for tool,args,role,ct in [
            ("attachment.upload",upload,"buyer",context("attachment","absent")),
            ("purchase_order.confirm",{"id":oid},"approver",context("approval","draft"))]:
        with bound(role,tool) as first:
            pid1 = first._process.pid
            first_reply = first.request(tool,args,context=ct)
            assert first_reply["state"]=="UNKNOWN" and not first_reply["ok"],first_reply
            replay=first.request(tool,args,context=ct)
            assert replay["state"]=="UNKNOWN" and not replay["ok"],replay
            before=first.call("operation.status",{"operation_id":ct["operation_id"]})
            assert before["state"]=="UNKNOWN"
        current=independent.rest(f"supplierorders/{oid}")
        if tool=="attachment.upload":
            file=independent.rest("documents/download",modulepart="supplier_order",original_file=current["ref"]+"/"+upload["name"])
            assert base64.b64decode(file["content"],validate=True)==body
        else:
            assert current["status"]=="2" and independent.sql(oid)[0][1]=="2"
        with bound(role) as second:
            pid2=second._process.pid
            assert pid2!=pid1
            recovered=second.request("operation.reconcile",{"operation_id":ct["operation_id"]})
            assert recovered["ok"] and recovered["state"]=="CONFIRMED",recovered
            after=second.call("operation.status",{"operation_id":ct["operation_id"]})
            assert after["state"]=="CONFIRMED"
            if tool=="attachment.upload":
                assert recovered["result"]["sha256"]==digest(body)
            else:
                assert recovered["result"]["id"]==oid and recovered["result"]["state"]=="approved"
        calls=[json.loads(line) for line in trace.read_text().splitlines()]
        scoped=[row for row in calls if row["operation"]==ct["operation_id"]]
        writes=[row for row in scoped if row["tool"]==tool]
        assert len(writes)==1 and writes[0]["adapter_ok"] and writes[0]["dropped"],scoped
        post=scoped[scoped.index(writes[0])+1:]
        assert [v["tool"] for v in post]==["operation.lookup"] and post[0]["adapter_ok"],post
        checks.append({"tool":tool,"operation_id":ct["operation_id"],"worker_pids":[pid1,pid2],
                       "initial_response":"UNKNOWN","same_key_replay":"UNKNOWN","after_restart":"CONFIRMED",
                       "logical_write_dispatches":len(writes),"post_loss_adapter_calls":[v["tool"] for v in post]})
    db=state/"dolibarr-p1/runtime.sqlite3"
    # Read-only URI also permits verification of the physical DB and any WAL/SHM sidecars.
    with sqlite3.connect(db.resolve().as_uri()+"?mode=ro",uri=True) as con:
        tables=con.execute("SELECT name FROM sqlite_master WHERE type='table'").fetchall()
        stored="\n".join(con.iterdump())
        row=con.execute("SELECT args,reply,state FROM operations WHERE id=?",(checks[0]["operation_id"],)).fetchone()
        assert row and row[2]=="CONFIRMED"
        assert json.loads(row[0])==dict(order_id=oid,name=upload["name"],content_sha256=digest(body))
        assert "content_base64" not in stored and token not in stored and encoded not in stored
        files=list(db.parent.glob(db.name+"*"))
        for f in files:
            data=f.read_bytes()
            assert body not in data and encoded.encode() not in data, f.name
    report={"utc":datetime.now(timezone.utc).isoformat(),"passed":True,"adapter_sha256":digest(ADAPTER.read_bytes()),
            "runtime_sha256":digest(RUNTIME.read_bytes()),"final_order":current["ref"],"order_id":oid,
            "attachment_sha256":digest(body),"recovery_cases":checks,"sql_read_only_verify":True,
            "sqlite_privacy":{"tables":[r[0] for r in tables],"files_checked":[f.name for f in files],
                              "args_content_digest_only":True,"payload_and_base64_absent":True}}
    output = Path(os.environ.get("AGENTOS_P1_LOSS_OUT",root/"docs/discovery/P1/evidence/dolibarr-loss.json"))
    output.write_text(json.dumps(report,indent=2)+"\n")
    print(json.dumps(report,indent=2))
if __name__=="__main__":
    if Path(sys.argv[0]).name=="dolibarr-loss-proxy":
        proxy()
    else:
        main()

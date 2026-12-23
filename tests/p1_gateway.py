"""Integrate official MCP, persistent Python SDK, registry inputs and the two isolated real ERPs."""
import argparse
import asyncio
import base64
import hashlib
import importlib.metadata
import json
import os
from pathlib import Path
import sys
import tempfile
import subprocess
import uuid

from mcp import ClientSession, StdioServerParameters
from mcp.client.stdio import stdio_client

ROOT = Path(__file__).resolve().parents[1]
sys.path[:0]=[str(ROOT/"sdk/python"),str(ROOT/"discovery")]
from agentos_p1 import Client
from p1_inventory import atomic
from p1_registry import digest, live_images

LAB=Path.home()/".local/share/agentos-discovery-lab"
OUT=ROOT/"docs/discovery/P1/evidence"


async def use_mcp(env, name, args):
    parameters=StdioServerParameters(command=env["AGENTOS_P1_RUNTIME"],env=env)
    async with stdio_client(parameters) as io:
        async with ClientSession(*io) as session:
            await session.initialize()
            tools=await session.list_tools()
            names={item.name:item for item in tools.tools}
            assert name in names
            reply=await session.call_tool(name,{"arguments":args})
            assert not reply.isError, (name,reply.structuredContent)
            unavailable=await session.call_tool("document.parse",{"arguments":{}})
            assert unavailable.isError and unavailable.structuredContent["code"]=="unsupported"
            return reply.structuredContent["result"],names


def run(site):
    runtime=str(LAB/"p1-build/runtime/debug/agentos-business-runtime")
    adapter=LAB/("p1-build/odoo/debug/agentos-p1-odoo" if site=="odoo-p1" else "p1-dolibarr/build/debug/agentos-p1-dolibarr")
    main_state=Path(os.environ["AGENTOS_P1_STATE"])
    state=Path(tempfile.mkdtemp(prefix="p1-gateway-",dir=LAB))
    env=dict(os.environ,AGENTOS_P1_INSTANCE=site,AGENTOS_P1_STATE=str(state),
             AGENTOS_P1_ADAPTER=str(adapter),AGENTOS_P1_RUNTIME=runtime,AGENTOS_P1_ROLE="reader")
    env.pop("AGENTOS_P1_ENROLLMENT",None)
    run_id="gw-"+uuid.uuid4().hex[:16]
    covered=set()
    def test(client,tool,args=None,ctx=None):
        r=client.request(tool,args,context=ctx)
        assert r["ok"],(tool,r.get("code"),r.get("message"))
        covered.add(tool)
        return r["result"]
    def context(suffix,expected):
        key=run_id+"-"+suffix
        return {"tenant_id":"lab","erp_instance_id":site,"operation_id":key,"idempotency_key":key,"expected_state":expected}
    def denial(client,name,args,ctx,code):
        r=client.request(name,args,context=ctx)
        assert r["ok"] is False and r["code"].lower()==code,(name,r)
    with Client(runtime,env=env) as reader:
        profile=test(reader,"system.discover")["system_map"]
        assert profile["known_release"] and profile["erp_instance_id"]==site
        assert test(reader,"system.map")["system_map"]["compatibility_fingerprint"]==profile["compatibility_fingerprint"]
        caps=test(reader,"erp.capabilities")
        assert caps["erp_version"]==profile["release_version"]
        assert test(reader,"system.capabilities")["tools"]==caps["tools"]
        denial(reader,"supplier.get",{"id":1},{"role":"approver"},"forbidden")
        denial(reader,"purchase_order.confirm",{"id":1},context("denied","draft"),"forbidden")
        denial(reader,"document.parse",{},None,"unsupported")
        with Client(runtime,env=dict(env,AGENTOS_P1_ROLE="buyer")) as unregistered:
            denial(unregistered,"purchase_order.create_draft",{"supplier_id":1,"lines":[]},context("drift","absent"),"needs_revalidation")
        # A regression-only owner can qualify a new release in a fresh private ledger.
        enroll=dict(env,AGENTOS_P1_ENROLLMENT="1")
        with Client(runtime,env=dict(enroll,AGENTOS_P1_ROLE="buyer")) as buyer, Client(runtime,env=dict(enroll,AGENTOS_P1_ROLE="approver")) as approver:
            if site == "odoo-p1":
                supplier_name,product_name="Gateway "+run_id,"Item "+run_id
                sid=test(buyer,"supplier.create",{"name":supplier_name,"city":"Test City"},context("sup","absent"))["id"]
                pid=test(buyer,"product.create",{"name":product_name},context("prod","absent"))["id"]
                final_state,rate,price,total="purchase",15,10,34.5
            else:
                supplier_name,product_name="Juniper P1 Components","P1-ALDER-12"
                vendor,=test(reader,"supplier.search",{"query":supplier_name})["items"]
                item,=test(reader,"product.search",{"query":product_name})["items"]
                assert vendor["code"]=="P1-SUP-JUNIPER" and item["sku"]==product_name
                sid,pid=vendor["id"],item["id"]
                final_state,rate,price,total="approved",0,18.75,56.25
            mcp_result,tools=asyncio.run(use_mcp(env,"supplier.get",{"id":sid}))
            if site=="dolibarr-p1":
                generated=ROOT/"adapters/dolibarr-p1/generated"
                sys.path.insert(0,str(generated))
                from agentos_dolibarr import DolibarrClient
                with DolibarrClient(runtime,env=env) as typed:
                    assert typed.supplier_get(id=sid)["standard_id"]==mcp_result["standard_id"]
                descriptions=json.loads((generated/"mcp-tools.json").read_text())
                assert all(tools[row["name"]].inputSchema==row["inputSchema"] for row in descriptions["tools"])
            sampled=test(reader,"supplier.get",{"id":sid})
            assert sampled["id"]==sid and sampled["standard_id"]==mcp_result["standard_id"]
            assert site in sampled["standard_id"] and sampled["erp_instance_id"]==site
            for name,query,identity in [("supplier.search",supplier_name,sid),("product.search",product_name,pid)]:
                results=test(reader,name,{"query":query})
                assert any(item["id"]==identity for item in results["items"]),(name,results)
            assert test(reader,"supplier.verify",{"id":sid})["verification_result"]["verification_status"]=="verified"
            assert test(reader,"product.get",{"id":pid})["id"]==pid
            args={"supplier_id":sid,"lines":[{"product_id":pid,"quantity":3,"unit_price":price,"tax_rate":rate}]}
            op=context("order","absent")
            draft=test(buyer,"workflow.execute",{"capability":"purchase_order.create_draft","input":args},op)
            oid=draft["id"]
            assert test(buyer,"purchase_order.create_draft",args,op)["id"]==oid
            denial(buyer,"purchase_order.create_draft",{**args,"lines":[]},op,"idempotency_conflict")
            extra={**args,"lines":[dict(args["lines"][0],unexpected_metadata="discard-me")]}
            denial(buyer,"purchase_order.create_draft",extra,context("metadata","absent"),"invalid_arguments")
            assert test(approver,"purchase_order.confirm",{"id":oid},context("confirm","draft"))["state"]==final_state
            verified=test(reader,"purchase_order.verify",{"id":oid,"expected_state":final_state,"expected_total":total})
            assert verified["id"]==oid and test(reader,"purchase_order.get",{"id":oid})["id"]==oid
            payload=("AgentOS gateway "+run_id).encode()
            content=base64.b64encode(payload).decode()
            file_name=run_id+".txt"
            att=test(buyer,"attachment.upload",{"order_id":oid,"name":file_name,"content_base64":content},context("file","absent"))
            addr={"id":att["id"]} if site=="odoo-p1" else {"order_id":oid,"name":file_name}
            file=test(reader,"attachment.get",addr)
            assert base64.b64decode(file["content_base64"],validate=True)==payload
            check=test(reader,"attachment.verify",{**addr,"content_base64":content})
            assert check["sha256"]==hashlib.sha256(payload).hexdigest()
            if site=="dolibarr-p1":
                atomic(LAB/"p1-dolibarr/private/gateway-shape-fixture.json",
                       {"erp_instance_id":site,"supplier_id":sid,"product_id":pid,
                        "order_id":oid,"attachment_name":file_name})
            opid={"operation_id":op["operation_id"]}
            assert test(buyer,"operation.status",opid)["state"]=="CONFIRMED"
            assert test(buyer,"workflow.status",opid)["state"]=="CONFIRMED"
            assert test(buyer,"workflow.replay",opid)["id"]==oid
            assert test(buyer,"operation.reconcile",opid)["id"]==oid
            assert test(buyer,"workflow.verify",opid)["found"] is True
            denial(reader,"operation.status",opid,None,"not_found")
            page=test(buyer,"event.subscribe",{**opid,"limit":2})
            results=test(buyer,"event.read",{**opid,"after":page["next_cursor"]})
            stages=[x["event_type"] for x in page["events"]+results["events"]]
            assert stages==["CREATED","PENDING","EXECUTING","CONFIRMED"],stages
            assert test(buyer,"event.wait",{**opid,"after":results["next_cursor"],"timeout_ms":50})["events"]==[]
            schemas=tools["attachment.get"].inputSchema["properties"]["arguments"]["required"]
            assert set(schemas)==set(addr)
        last=test(reader,"system.discover")["system_map"]
        if profile["business_schema"]["coverage"]=="complete":
            assert last["compatibility_fingerprint"]==profile["compatibility_fingerprint"]
        profile=last
    assert profile["business_schema"]["coverage"]=="complete"
    subprocess.run(["bash",str(ROOT/"scripts/p1-discovery.sh"),"inventory",site],check=True,stdout=subprocess.DEVNULL)
    assert profile["compatibility_fingerprint"]==json.loads((main_state/site/"discovery.json").read_text())["compatibility_fingerprint"]
    facts={"erp_instance_id":site,"erp_version":caps["erp_version"],"images":live_images(site),
           "compatibility_fingerprint":profile["compatibility_fingerprint"],"adapter_sha256":digest(adapter),
           "runtime_sha256":digest(Path(runtime)),"suite_sha256":digest(Path(__file__)),"runtime_lock_sha256":digest(ROOT/"runtime/Cargo.lock")}
    assert facts["images"]=={k:v["image_id"] for k,v in profile["services"].items()}
    report={"passed":True,"suite_version":"agentos.gateway.regression.v1","deployment":facts,"test_run":run_id,
            "synthetic_order":{"id":oid,"state":final_state,"total":total,"lines":1},"audit_states":stages,
            "attachment":{"bytes":len(payload),"sha256":hashlib.sha256(payload).hexdigest()},
            "mcp_read_id":mcp_result["id"],"mcp_listed":sorted(tools),"sdk_read_id":sampled["id"],
            "exercised":sorted(covered),"advertised":caps["tools"],"unsupported":sorted({"document.parse","document.get_fields","document.correct","document.validate"} | ({"product.create","supplier.create"} if site=="dolibarr-p1" else set())),
            "api":"Odoo 19 JSON-RPC" if site=="odoo-p1" else "Dolibarr v24 REST",
            "dependencies":{"mcp_python":importlib.metadata.version("mcp"),"browser":profile["browser"]["browser"],
                "runtime_lock_sha256":digest(ROOT/"runtime/Cargo.lock"),"adapter_lock_sha256":digest(ROOT/("adapters/"+site+"/Cargo.lock"))},
            "checks":["SDK/MCP identity equality","field checks","role binding","ledger role ownership","missing registry write refusal","same-key replay","changed payload rejection","unsupported capability","event pagination and timeout"]}
    atomic(OUT/("gateway-"+site+".json"),report)
    print(site,run_id,oid,len(covered),"PASS")


if __name__=="__main__":
    parser=argparse.ArgumentParser()
    parser.add_argument("instance",choices=["odoo-p1","dolibarr-p1"])
    run(parser.parse_args().instance)

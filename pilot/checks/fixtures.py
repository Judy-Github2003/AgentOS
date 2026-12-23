"""Create synthetic Odoo entities through the qualified adapter and choose the Dolibarr fixture."""
import base64
import json
import pathlib
import subprocess
import sys
import uuid

run = "v02-" + uuid.uuid4().hex[:10]
root = pathlib.Path(__file__).resolve().parents[2]

def p1(site, role, tool, args, key=None):
    context = {} if key is None else {"operation_id":key,"idempotency_key":key,"expected_state":"absent"}
    request = json.dumps({"tool":tool,"arguments":args,"context":context})
    p = subprocess.run(["bash",root/"pilot/lab/p1-peer.sh",site,role],
                       input=request+"\n",text=True,capture_output=True,check=True)
    result = json.loads(p.stdout)
    if not result["ok"]:
        raise RuntimeError({"tool":tool,"error":result.get("code")})
    return result["result"]

sid = p1("odoo-p1","buyer","supplier.create",{"name":"AgentOS Pilot "+run,"city":"Lab City"},run+"-vendor")["id"]
pid = p1("odoo-p1","buyer","product.create",{"name":"AgentOS Pilot Item "+run},run+"-item")["id"]
ds = p1("dolibarr-p1","reader","supplier.search",{"query":"Juniper P1 Components"})["items"][0]["id"]
dp = p1("dolibarr-p1","reader","product.search",{"query":"P1-ALDER-12"})["items"][0]["id"]

def input_for(site, supplier, product, price, tax, total, suffix):
    key = run + "-" + suffix
    return {"workflow":"purchase-order-create","instance_id":site,"idempotency_key":key,
            "input":{"supplier_id":supplier,"lines":[{"product_id":product,"quantity":3,"unit_price":price,"tax_rate":tax}],
                     "expected_total":total,"attachment_base64":base64.b64encode(("AgentOS pilot evidence "+key).encode()).decode()}}

result = {"odoo":input_for("odoo-p1",sid,pid,10,15,34.5,"codex"),
          "odooDeep":input_for("odoo-p1",sid,pid,10,15,34.5,"dsh"),
          "dolibarr":input_for("dolibarr-p1",ds,dp,18.75,0,56.25,"doli")}
pathlib.Path(sys.argv[1]).write_text(json.dumps(result,indent=2)+"\n")
print({"run":run,"odoo":[sid,pid],"dolibarr":[ds,dp]})

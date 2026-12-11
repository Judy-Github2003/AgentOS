"""Verify fresh pilot orders directly via Odoo XML-RPC and Dolibarr REST using reader identities."""
import base64
import decimal
import hashlib
import json
from pathlib import Path
import sys
import urllib.parse
import urllib.request
import xmlrpc.client

build = Path(sys.argv[1])
lab = Path.home() / ".local/share/agentos-discovery-lab"
fixtures = json.loads((build/"fixtures.json").read_text())
codex = json.loads((build/"evidence/codex.json").read_text())
deepseek = json.loads((build/"evidence/deepseek.json").read_text())
odoo_profile = json.loads((lab/"p1-odoo/private/reader.json").read_text())
api = "http://127.0.0.1:18189/xmlrpc/2/"
odoo_db = "agentos_p1"
uid = xmlrpc.client.ServerProxy(api+"common").authenticate(odoo_db,odoo_profile["login"],odoo_profile["password"],{})
assert type(uid) is int
models = xmlrpc.client.ServerProxy(api+"object")
key = json.loads((lab/"p1-dolibarr/private/roles.json").read_text())["reader"]["key"]
local_only = urllib.request.build_opener(urllib.request.ProxyHandler({}))

def read(model, method, args, kw):
    return models.execute_kw(odoo_db,uid,odoo_profile["password"],model,method,args,kw)

def dol(path, **query):
    suffix = ("?" + urllib.parse.urlencode(query)) if query else ""
    req = urllib.request.Request("http://127.0.0.1:18181/api/index.php/"+path+suffix,headers={"DOLAPIKEY":key})
    with local_only.open(req,timeout=10) as response:
        return json.load(response)

def number(v):
    return decimal.Decimal(str(v)).quantize(decimal.Decimal("0.01"))

def verify(name, row):
    assert row["state"]=="SUCCEEDED", row
    inp = fixtures[name]["input"]
    out = row["output"]
    oid = int(out["order_id"])
    file = out["attachment_name"]
    if row["instance_id"]=="odoo-p1":
        po, = read("purchase.order","read",[[oid]],{"fields":["partner_id","partner_ref","state","amount_total","amount_tax","amount_untaxed","order_line"]})
        assert po["state"]=="purchase" and po["partner_id"][0]==inp["supplier_id"]
        assert read("purchase.order","search_count",[[["partner_ref","=",po["partner_ref"]]]],{})==1
        line, = read("purchase.order.line","read",[po["order_line"]],{"fields":["product_id","product_qty","price_unit"]})
        assert (line["product_id"][0],number(line["product_qty"]),number(line["price_unit"])) == (inp["lines"][0]["product_id"],number(inp["lines"][0]["quantity"]),number(inp["lines"][0]["unit_price"]))
        attachment, = read("ir.attachment","search_read",[[["res_model","=","purchase.order"],["res_id","=",oid],["name","=",file]]],{"fields":["datas","name"]})
        encoded = attachment["datas"]
        fields = [po["amount_untaxed"],po["amount_tax"],po["amount_total"]]
        method = "Odoo official XML-RPC / separate reader"
    else:
        po = dol(f"supplierorders/{oid}")
        assert po["status"]=="2" and int(po["socid"])==inp["supplier_id"]
        assert len(dol("supplierorders",sqlfilters=f"(t.ref_supplier:=:'{po['ref_supplier']}')"))==1
        line, = po["lines"]
        assert (int(line["fk_product"]),number(line["qty"]),number(line["subprice"])) == (inp["lines"][0]["product_id"],number(inp["lines"][0]["quantity"]),number(inp["lines"][0]["unit_price"]))
        att = dol("documents/download",modulepart="supplier_order",original_file=po["ref"]+"/"+file)
        assert att["filename"]==file
        encoded = att["content"]
        fields = [po["total_ht"],po["total_tva"],po["total_ttc"]]
        method = "Dolibarr official REST / separate reader"
    observed = base64.b64decode(encoded,validate=True)
    assert observed==base64.b64decode(inp["attachment_base64"],validate=True)
    assert hashlib.sha256(observed).hexdigest()==out["attachment_sha256"]
    expected_net = sum(number(l["quantity"]*l["unit_price"]) for l in inp["lines"])
    expected_tax = sum(number(l["quantity"]*l["unit_price"]*l["tax_rate"]/100) for l in inp["lines"])
    assert list(map(number,fields))==[expected_net,expected_tax,number(inp["expected_total"])]
    return {"host":row["actor"],"instance_id":row["instance_id"],"task_id":row["task_id"],"order_id":oid,
            "method":method,"state":out["state"],"net":str(expected_net),"tax":str(expected_tax),"total":str(number(fields[2])),
            "bytes":len(observed),"sha256":out["attachment_sha256"],"matching_reference_count":1}

rows = [verify("odoo",codex["task"]),verify("odooDeep",deepseek["results"][0]["task"]),verify("dolibarr",deepseek["results"][1]["task"])]
(build/"evidence/erp-independent.json").write_text(json.dumps(rows,indent=2)+"\n")
print(json.dumps(rows,indent=2))

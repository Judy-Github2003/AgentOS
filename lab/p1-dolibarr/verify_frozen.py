"""Read the sealed UI result via two independent product interfaces. No writes."""
import base64
import datetime as dt
import hashlib
import json
import os
from decimal import Decimal
from pathlib import Path
import subprocess
import urllib.parse
import urllib.request

ROOT = Path(__file__).resolve().parents[2]
BLIND = ROOT / "docs/discovery/P1/blind"
RUN = Path.home() / ".local/share/agentos-discovery-lab/p1-dolibarr"
OUT = ROOT / "docs/discovery/P1/evidence/dolibarr-independent.json"
SUMS = "cc41191d9b2699fe8b7204cc7035b4ad03aae092efb5376da00628db14f1b054"
BASE = "http://127.0.0.1:18181"
OPENER = urllib.request.build_opener(urllib.request.ProxyHandler({}))

def sha(data):
    return hashlib.sha256(data).hexdigest()

def main():
    sums = (BLIND / "SHA256SUMS.txt").read_bytes()
    assert sha(sums) == SUMS
    for line in sums.decode().splitlines():
        digest, filename = line.split(None, 1)
        assert sha((BLIND / filename.strip()).read_bytes()) == digest
    observed = json.loads((BLIND / "field-map.json").read_text())
    screens = {s["name"]: s for s in observed["screens"]}
    ref = screens["approval"]["after"]["reference"]
    receipt = screens["attachments"]["download"]
    key = json.loads((RUN / "private/roles.json").read_text())["reader"]["key"]

    def api(path, **query):
        url = BASE + "/api/index.php/" + path
        if query:
            url += "?" + urllib.parse.urlencode(query)
        with OPENER.open(urllib.request.Request(url, headers={"DOLAPIKEY": key}), timeout=10) as res:
            return json.load(res)

    # Fixed SQL contains only the sealed local fixture's reference.
    assert ref == "PO2612-0001"
    sql = """
SET SESSION TRANSACTION READ ONLY;
START TRANSACTION READ ONLY;
SELECT @@tx_read_only;
SELECT c.rowid,c.ref,c.fk_statut,s.rowid,s.nom,s.code_fournisseur,p.rowid,p.ref,p.label,l.qty,l.subprice,l.tva_tx,
       c.total_ht,c.total_tva,c.total_ttc,l.ref FROM llx_commande_fournisseur c
JOIN llx_commande_fournisseurdet l ON l.fk_commande=c.rowid
JOIN llx_societe s ON s.rowid=c.fk_soc JOIN llx_product p ON p.rowid=l.fk_product WHERE c.ref='PO2612-0001';
COMMIT;
"""
    command = ['docker','compose','exec','-T','db','sh','-c',
               'MYSQL_PWD="$(cat /run/secrets/db)" exec mariadb --batch --raw --skip-column-names -u dolip1 dolip1']
    rows = subprocess.run(command,input=sql,text=True,capture_output=True,cwd=RUN,check=True).stdout.splitlines()
    assert len(rows) == 2 and rows[0] == '1'
    columns = "id ref state supplier_id supplier_name supplier_code product_id product_ref product_name quantity unit_price tax_rate untaxed tax total vendor_sku".split()
    db = dict(zip(columns,rows[1].split("\t"),strict=True))
    po = api("supplierorders/"+db["id"])
    supplier = api("thirdparties/"+db["supplier_id"])
    product = api("products/"+db["product_id"])
    line, = po["lines"]
    assert db['ref']==po['ref']==ref and db['state']==po['status']=='2' and po["socid"]==db["supplier_id"]
    inp = observed["input"]
    assert supplier['name']==db['supplier_name']==inp['supplier']
    assert supplier['code_fournisseur']==db['supplier_code']==inp['supplier_code_observed'] and supplier['fournisseur']=='1'
    assert line['fk_product']==product['id']==db['product_id']
    assert product['ref']==db['product_ref']==inp['product_ref'] and product['label']==db['product_name']==inp['product_name']
    assert line['ref_fourn']==db['vendor_sku']==inp['vendor_sku_observed']
    values = {
        "quantity": (line['qty'],inp['quantity']), "unit_price":(line['subprice'],inp['unit_price_ex_tax']),
        "tax_rate":(line['tva_tx'],inp['tax_percent']), "untaxed":(po['total_ht'],"56.25"),
        "tax":(po['total_tva'],"0"), "total":(po['total_ttc'],"56.25")}
    for field,(rest,ui) in values.items():
        assert Decimal(db[field])==Decimal(rest)==Decimal(ui)
    names = [v["filename"] for v in api("documents",modulepart="supplier_order",id=db["id"])]
    assert receipt["filename"] in names
    download = api("documents/download",modulepart="supplier_order",original_file=ref+"/"+receipt["filename"])
    blob = base64.b64decode(download["content"],validate=True)
    assert download["filename"]==receipt["filename"] and len(blob)==receipt["bytes"] and sha(blob)==receipt["sha256"]
    html = OPENER.open(BASE+"/",timeout=10).read().decode()
    assert '"DOL_VERSION":"24.0.4"' in html and api("status")["success"]["dolibarr_version"]==24
    data = {"time_utc":dt.datetime.now(dt.timezone.utc).isoformat(),"freeze_sha256":SUMS,
            "field_map_sha256":sha((BLIND/"field-map.json").read_bytes()),"erp_version":"24.0.4",
            "rest_major":24,"sql_transaction_read_only":True,"sql_result":db,
            "rest_matches_sql_and_ui":True,"attachment":{"name":download["filename"],"bytes":len(blob),"sha256":sha(blob)},
            "permission":"non-admin API reader; DB session SET SESSION TRANSACTION READ ONLY", "production_approved":False}
    OUT.write_text(json.dumps(data,indent=2,ensure_ascii=False)+"\n")
    print(f"Verified {ref}, {len(values)} numerical fields and {len(blob)} attachment bytes")
if __name__=="__main__":
    main()

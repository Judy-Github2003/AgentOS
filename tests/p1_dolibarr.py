"""Black-box regression of the generated Dolibarr binary; independent REST and read-only SQL."""
import base64
from concurrent.futures import ThreadPoolExecutor
from datetime import datetime, timezone
from decimal import Decimal
import hashlib, json, os, statistics, subprocess, time, uuid
from pathlib import Path
from urllib import request, parse

ROOT=Path(__file__).resolve().parents[1]
RUN=Path.home()/".local/share/agentos-discovery-lab/p1-dolibarr"
BIN=RUN/"build/debug/agentos-p1-dolibarr"
OUT=ROOT/"docs/discovery/P1/evidence/dolibarr-regression.json"
strict_reads=[]
tools_seen=set()
receipts=[]
namespace="dg-"+uuid.uuid4().hex
role_key=(RUN/"private/reader.key").read_text()
opener=request.build_opener(request.ProxyHandler({}))
def rest(path,**query):
    path="http://127.0.0.1:18181/api/index.php/"+path
    if query: path+="?"+parse.urlencode(query)
    return json.load(opener.open(request.Request(path,headers={"DOLAPIKEY":role_key}),timeout=12))
def native(method,path,data,role):
    key=(RUN/"private"/(role+".key")).read_text()
    req=request.Request("http://127.0.0.1:18181/api/index.php/"+path,method=method,data=json.dumps(data).encode(),
                        headers={"DOLAPIKEY":key,"Content-Type":"application/json"})
    return json.load(opener.open(req,timeout=12))
def marker(context):
    encoded=json.dumps(["lab","dolibarr-p1",context["idempotency_key"]],separators=(",",":")).encode()
    return "AGOS-P1-"+hashlib.sha256(encoded).hexdigest()
def ctx(role="reader",k=None,state=None):
    v={"role":role,"tenant_id":"lab","erp_instance_id":"dolibarr-p1"}
    if k:v.update(operation_id=namespace+"-"+k,idempotency_key=namespace+":"+k,expected_state=state or "absent")
    return v
def call(tool,a,c=None,error=None):
    payload=json.dumps(dict(tool=tool,arguments=a,context=c or ctx()))
    result=subprocess.run([BIN],input=payload,text=True,capture_output=True,check=True,timeout=22)
    row=json.loads(result.stdout)
    if error:
        assert not row['ok'] and row['code']==error,(tool,row,error)
        return row["code"]
    assert row['ok'],(tool,row)
    tools_seen.add(tool)
    return row["result"]
def recon(tool,a,c):
    return call("operation.lookup",dict(original_tool=tool,original_arguments=a),c)
def sql(order_id):
    sql=f"""SET SESSION TRANSACTION READ ONLY;
START TRANSACTION READ ONLY;
SELECT @@tx_read_only;
SELECT c.ref,c.fk_statut,c.fk_soc,l.fk_product,l.qty,l.subprice,l.tva_tx,c.total_ttc
FROM llx_commande_fournisseur c JOIN llx_commande_fournisseurdet l ON l.fk_commande=c.rowid WHERE c.rowid={int(order_id)} ORDER BY l.rowid;
COMMIT;"""
    cmd=["docker","compose","exec","-T","db","sh","-c",'MYSQL_PWD="$(cat /run/secrets/db)" exec mariadb -N -B -u dolip1 dolip1']
    out=subprocess.run(cmd,input=sql,text=True,capture_output=True,cwd=RUN,check=True).stdout.splitlines()
    assert out[0]=="1"
    return [v.split("\t") for v in out[1:]]
def exercise(idx,supplier,product):
    q=idx+2
    line=dict(product_id=product,quantity=q,unit_price=18.75,tax_rate=0)
    draft=dict(supplier_id=supplier,lines=[line] if idx==1 else [line,dict(line,quantity=2)])
    total=sum(v["quantity"]*v["unit_price"] for v in draft["lines"])
    dc=ctx("buyer","draft-"+str(idx))
    assert not recon("purchase_order.create_draft",draft,dc)["found"]
    with ThreadPoolExecutor(max_workers=3) as pool:
        created=list(pool.map(lambda _:call("purchase_order.create_draft",draft,dc),range(3)))
    ids={v["id"] for v in created}
    assert len(ids)==1 and all(v["state"]=="draft" and v["amount_total"]==total for v in created)
    oid=ids.pop(); a=dict(id=oid)
    assert recon("purchase_order.create_draft",draft,dc)["result"]["id"]==oid
    call("purchase_order.create_draft",dict(draft,lines=[dict(line,quantity=999)]),dc,"VERIFICATION_FAILED")
    assert call("purchase_order.get",a)["state"]=="draft"
    call("purchase_order.verify",dict(a,expected_total=total+2),error="VERIFICATION_FAILED")
    uf=ctx("buyer","upload-"+str(idx))
    data=(f"AgentOS generated-adapter receipt {namespace} {idx}\n").encode()
    up=dict(order_id=oid,name=f"p1-order-{idx}.txt",content_base64=base64.b64encode(data).decode())
    assert not recon("attachment.upload",up,uf)["found"]
    ar=call("attachment.upload",up,uf)
    assert ar["sha256"]==hashlib.sha256(data).hexdigest()
    assert recon("attachment.upload",up,uf)["result"]["sha256"]==ar["sha256"]
    redacted=dict(order_id=oid,name=up["name"],content_sha256=ar["sha256"])
    assert recon("attachment.upload",redacted,uf)["result"]["verification_status"]=="verified"
    assert not recon("attachment.upload",dict(redacted,content_sha256="0"*64),uf)["found"]
    assert not recon("attachment.upload",up,ctx("buyer","other-upload-"+str(idx)))["found"]
    base={k:up[k] for k in ("order_id","name")}
    assert base64.b64decode(call("attachment.get",base)["content_base64"])==data
    assert call("attachment.verify",up)["verification_status"]=="verified"
    call("attachment.verify",dict(up,content_base64="eg=="),error="VERIFICATION_FAILED")
    cc=ctx("approver","confirm-"+str(idx),"draft")
    call("purchase_order.confirm",a,ctx("buyer","reject-"+str(idx),"draft"),"PERMISSION_DENIED")
    assert not recon("purchase_order.confirm",a,cc)["found"]
    approved=call("purchase_order.confirm",a,cc)
    assert approved["state"]=="approved" and approved["raw_state"]==2
    assert recon("purchase_order.confirm",a,cc)["result"]["id"]==oid
    assert not recon("purchase_order.confirm",a,ctx("approver","other-confirm-"+str(idx),"draft"))["found"]
    assert call("purchase_order.verify",dict(a,expected_state="approved",expected_total=total))["amount_total"]==total
    raw=rest(f"supplierorders/{oid}")
    native=rest("documents/download",modulepart="supplier_order",original_file=raw["ref"]+"/"+up["name"])
    assert base64.b64decode(native["content"],validate=True)==data
    check=sql(oid)
    assert len(check)==len(draft["lines"])
    for row,arg in zip(check,draft["lines"],strict=True):
        assert row[:4]==[raw["ref"],"2",str(supplier),str(product)]
        assert [Decimal(n) for n in row[4:]]==[arg["quantity"],Decimal("18.75"),0,Decimal(str(total))]
    assert len(rest("supplierorders",sqlfilters=f"(t.ref_supplier:=:'{raw['ref_supplier']}')"))==1
    return {"id":oid,"ref":raw["ref"],"lines":len(check),"amount_total":total,"state":"approved","attachment_sha256":ar["sha256"],"sql_read_only":True,"replayed_draft_requests":3,"unique_purchase_orders":1,"approval_attribution":True}
def main():
    start=datetime.now(timezone.utc).isoformat()
    advertised=call("erp.capabilities",{})
    assert advertised["erp_version"]=="24.0.4"
    sup,=call("supplier.search",{"query":"Juniper P1 Components"})["items"]
    product,=call("product.search",{"query":"P1-ALDER-12"})["items"]
    assert call("supplier.get",{"id":sup["id"]})["code"]=="P1-SUP-JUNIPER"
    assert call("supplier.verify",{"id":sup["id"]})["verification_status"]=="verified"
    assert call("product.get",{"id":product["id"]})["name"]=="Alder Calibration Sleeve"
    assert call("product.search",{"query":"absent product"})["items"]==[]
    call("supplier.create",{"name":"unobserved"},ctx("buyer","unobserved"),"UNSUPPORTED")
    call("erp.capabilities",{},dict(ctx(),erp_instance_id="unregistered"),"PERMISSION_DENIED")
    call("purchase_order.create_draft",{},ctx("reader","forbidden"),"PERMISSION_DENIED")
    for idx in [1,2]:
        receipts.append(exercise(idx,sup["id"],product["id"]))
    # Simulate loss after preparation. An independent ERP operator completes approval and uploads identical bytes.
    # Neither readback can be attributed to the lost invocation.
    third=call("purchase_order.create_draft",{"supplier_id":sup["id"],"lines":[
        {"product_id":product["id"],"quantity":1,"unit_price":18.75,"tax_rate":0}]},ctx("buyer","external-draft"))
    path=f"supplierorders/{third['id']}"
    missing_ack=ctx("approver","incomplete-confirm","draft")
    native("PUT",path,{"note_private":"AGOS-CONFIRM-"+marker(missing_ack)},"approver")
    native("POST",path+"/validate",{"idwarehouse":0},"approver")
    native("POST",path+"/approve",{"idwarehouse":0},"approver")
    changed=rest(path)
    assert changed["status"]=="2" and not recon("purchase_order.confirm",{"id":third["id"]},missing_ack)["found"]
    upload={"order_id":third["id"],"name":"external.txt","content_base64":"aGVsbG8="}
    native("POST","documents/upload",{"filename":upload["name"],"modulepart":"supplier_order","ref":changed["ref"],
           "filecontent":upload["content_base64"],"fileencoding":"base64","overwriteifexists":0},"buyer")
    assert not recon("attachment.upload",upload,ctx("buyer","incomplete-upload"))["found"]
    strict=[]
    for _ in range(100):
        t=time.perf_counter()
        row=call("purchase_order.verify",dict(id=receipts[0]["id"],expected_state="approved",expected_total=56.25))
        line,=row["lines"]
        strict.append(row["ref"]==receipts[0]["ref"] and row["supplier_id"]==sup["id"] and line["product_id"]==product["id"] and line["quantity"]==3 and line["unit_price"]==18.75 and line["tax_rate"]==0 and row["amount_tax"]==0 and row["amount_untaxed"]==56.25 and row["amount_total"]==56.25)
        strict_reads.append((time.perf_counter()-t)*1000)
    assert all(strict) and set(advertised["tools"])<=tools_seen
    report=dict(started_utc=start,completed_utc=datetime.now(timezone.utc).isoformat(),passed=True,erp_version="24.0.4",production_approved=False,
                profile_sha256=hashlib.sha256((ROOT/"adapters/dolibarr-p1/verified-profile.json").read_bytes()).hexdigest(),
                generated_rs_sha256=hashlib.sha256((ROOT/"adapters/dolibarr-p1/src/generated.rs").read_bytes()).hexdigest(),backend=str(BIN),
                tools={t:"passed" for t in sorted(tools_seen)},fresh_independent_orders=receipts,strict_reads=len(strict),strict_correct=sum(strict),
                external_completion={"order_ref":changed["ref"],"approval_not_misattributed":True,"identical_external_file_not_misattributed":True},
                single_process_read_ms={"p50":round(statistics.median(strict_reads),3),"p95":round(sorted(strict_reads)[94],3)},
                negatives=["wrong total","wrong bytes","same key different order lines","unrelated approval/upload operation attribution",
                           "reader write denied","buyer confirm denied","wrong instance denied","unverified capability unsupported"])
    OUT.write_text(json.dumps(report,indent=2)+"\n")
    print(json.dumps(report,indent=2))
if __name__=="__main__":
    main()

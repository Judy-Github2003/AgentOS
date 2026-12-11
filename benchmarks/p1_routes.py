"""Cold authenticated supplier read on the single P1 Odoo fixture. One child per sample."""
import argparse
import asyncio
import csv
import io
import json
import math
import os
from pathlib import Path
import resource
import statistics
import subprocess
import sys
import time
from urllib.parse import urlsplit
from urllib.request import ProxyHandler, Request, build_opener

LAB = Path.home() / ".local/share/agentos-discovery-lab"
BROWSER = Path(os.environ["AGENTOS_P1_BROWSER"]) if "AGENTOS_P1_BROWSER" in os.environ else None
ORIGIN = "http://127.0.0.1:18189"
NATIVE_ID = int(os.environ.get("AGENTOS_P1_BENCHMARK_ID", "9"))
RECORD = f"/odoo/res.partner/{NATIVE_ID}"
NAME, CITY = "AgentOS P1 Benchmark Vendor", "P1 Harbor"
CLOCK = time.monotonic_ns


def settings():
    return json.loads((LAB / "p1-odoo/private/reader.json").read_text())


def field_verdict(name, city, mark):
    mark("result_verified")
    return {"name": name, "city": city}


def rpc(opener, service, method, args):
    body = json.dumps({"id":1,"jsonrpc":"2.0","method":"call","params":
                       {"service":service,"method":method,"args":args}}).encode()
    req = Request(ORIGIN + "/jsonrpc",body,{"Content-Type":"application/json"})
    with opener.open(req,timeout=10) as resp:
        return json.load(resp)["result"]


def direct(mark):
    c=settings()
    opener=build_opener(ProxyHandler({}))
    mark("client_initialized")
    uid=rpc(opener,"common","authenticate",["agentos_p1",c["login"],c["password"],{}])
    assert isinstance(uid,int) and uid>0
    mark("authenticated")
    fields=["name","city","supplier_rank"]
    mark("located")
    mark("read_dispatched")
    rows=rpc(opener,"object","execute_kw",["agentos_p1",uid,c["password"],"res.partner","read",[[NATIVE_ID]],{"fields":fields}])
    mark("result_ready")
    row,=rows
    return field_verdict(row["id"]==NATIVE_ID and row["name"]==NAME,row["city"]==CITY,mark)


async def mcp_route(mark):
    from mcp import ClientSession,StdioServerParameters
    from mcp.client.stdio import stdio_client
    params=StdioServerParameters(command=os.environ["AGENTOS_P1_RUNTIME"],env=dict(os.environ))
    async with stdio_client(params) as streams:
        async with ClientSession(*streams) as session:
            await session.initialize()
            mark("client_initialized")
            tools=await session.list_tools()
            assert any(t.name=="supplier.get" for t in tools.tools)
            mark("located")
            mark("read_dispatched")
            result=await session.call_tool("supplier.get",{"arguments":{"id":NATIVE_ID}})
            mark("result_ready")
            assert not result.isError
            row=result.structuredContent["result"]
            return field_verdict(row["id"]==NATIVE_ID and row["name"]==NAME,row["city"]==CITY,mark)


def ocr(page):
    root=BROWSER / "ocr/root/usr"
    env=dict(os.environ,LD_LIBRARY_PATH=str(root/"lib64"),TESSDATA_PREFIX=str(root/"share/tesseract/tessdata"),OMP_THREAD_LIMIT="1")
    data=subprocess.run([str(root/"bin/tesseract"),"stdin","stdout","--psm","11","tsv"],
                        input=page.screenshot(),capture_output=True,timeout=8,check=True,env=env)
    return [r for r in csv.DictReader(io.StringIO(data.stdout.decode()),delimiter="\t") if r["text"].strip()]


def browser_read(route,mark):
    from playwright.sync_api import sync_playwright
    with sync_playwright() as p:
        with p.chromium.launch(chromium_sandbox=True) as browser:
            ctx=browser.new_context(viewport={"width":1280,"height":800},service_workers="block")
            ctx.route("**/*",lambda r:r.continue_() if urlsplit(r.request.url).netloc=="127.0.0.1:18189" else r.abort())
            page=ctx.new_page()
            page.set_default_timeout(9000)
            mark("client_initialized")
            page.goto(ORIGIN+"/web/login?redirect="+RECORD,wait_until="domcontentloaded")
            c=settings()
            if route=="A":
                for _ in range(10):
                    words=ocr(page)
                    if all(any(w["text"]==label and int(w["left"])<620 for w in words) for label in ("Email","Password")):
                        break
                    time.sleep(.15)
                for label,key in [("Email","login"),("Password","password")]:
                    item=next(x for x in words if x["text"]==label and int(x["left"])<620)
                    page.mouse.click(int(item["left"])+35,int(item["top"])+42)
                    page.keyboard.insert_text(c[key])
                mark("login_dispatched")
                page.keyboard.press("Enter")
            else:
                page.locator("input[name=login]").fill(c["login"])
                page.locator("input[name=password]").fill(c["password"])
                mark("login_dispatched")
                page.locator("button[type=submit]").click()
            page.wait_for_url("**"+RECORD,timeout=12000)
            mark("authenticated_and_located")
            if route=="A":
                for _ in range(6):
                    words=ocr(page)
                    text=" ".join(x["text"] for x in words)
                    if "Harbor" in text:break
                    time.sleep(.12)
                mark("result_ready")
                return field_verdict(NAME in text, CITY in text,mark)
            view=page.locator(".o_form_view")
            view.get_by_text(NAME,exact=True).first.wait_for()
            city=view.get_by_text(CITY,exact=True).first
            city.wait_for()
            mark("result_ready")
            return field_verdict(view.get_by_text(NAME,exact=True).first.inner_text().strip()==NAME,city.inner_text().strip()==CITY,mark)


def worker(route):
    start=CLOCK();steps={}
    def mark(name): steps[name]=CLOCK()-start
    fields={"name":False,"city":False};error=None
    try:
        if route=="C":fields=asyncio.run(mcp_route(mark))
        elif route=="D":fields=direct(mark)
        else:fields=browser_read(route,mark)
    except Exception as exc:
        error=type(exc).__name__
    end=CLOCK()
    own,children=[resource.getrusage(w) for w in (resource.RUSAGE_SELF,resource.RUSAGE_CHILDREN)]
    print(json.dumps({"route":route,"elapsed_ns":end-start,"fields":fields,"ok":all(fields.values()),"error_class":error,
        "stages_from_start_ns":steps,"cpu_s":sum(r.ru_utime+r.ru_stime for r in (own,children)),
        "worker_peak_kib":own.ru_maxrss,"max_reaped_child_peak_kib":children.ru_maxrss}))


def run(rounds,out):
    rows=[]
    for i in range(rounds):
        for j in range(4):
            route="ABCD"[(i+j)%4]
            interpreter=BROWSER/"venv/bin/python" if route in "AB" else sys.executable
            completed=subprocess.run([str(interpreter),__file__,"--worker",route],capture_output=True,text=True,timeout=45)
            if completed.returncode:raise RuntimeError("worker failed: "+route)
            result=json.loads(completed.stdout);rows.append(dict(iteration=i,**result))
        out.write_text(json.dumps({"complete":False,"samples":rows},indent=2)+"\n")
    stats={}
    for route in "ABCD":
        sample=[x for x in rows if x["route"]==route]
        measured=sorted(x["elapsed_ns"] for x in sample)
        good=sorted(x["elapsed_ns"] for x in sample if x["ok"])
        def pct(v,p):return round(v[math.ceil(p*len(v))-1]/1e6,3) if v else None
        stats[route]={"n":len(measured),"strict_success":len(good),"correct_fields":sum(sum(s["fields"].values()) for s in sample),
                      "attempt_p50_ms":pct(measured,.5),"attempt_p95_ms":pct(measured,.95),"success_p50_ms":pct(good,.5),"success_p95_ms":pct(good,.95),
                      "median_client_cpu_s":statistics.median(s["cpu_s"] for s in sample)}
    out.write_text(json.dumps({"complete":True,"instance":"odoo-p1","native_id":NATIVE_ID,"name":NAME,"city":CITY,"summary":stats,"samples":rows},indent=2)+"\n")
    print(json.dumps(stats))


if __name__=="__main__":
    parser=argparse.ArgumentParser()
    parser.add_argument("--worker",choices=list("ABCD"));parser.add_argument("--rounds",type=int,default=25)
    parser.add_argument("--out",type=Path)
    args=parser.parse_args()
    if args.worker:worker(args.worker)
    else:run(args.rounds,args.out)

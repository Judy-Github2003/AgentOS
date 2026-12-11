"""Explicitly exercise the reversible stop/start commands on the two P1 projects."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import sys
import time

ROOT=Path(__file__).resolve().parents[1]
sys.path[:0]=[str(ROOT/"sdk/python"),str(ROOT/"discovery")]
from agentos_p1 import Client
from p1_inventory import LAB, SITES, atomic, docker

def containers(project, running):
    cmd=["ps"] if running else ["ps","-a"]
    return sorted(docker(*cmd,"--filter","label=com.docker.compose.project="+project,
                         "--format","{{.Names}}").splitlines())

def services(project):
    return {name:docker("inspect","--format","{{.State.StartedAt}}",name)
            for name in containers(project,True)}

def order(site,oid):
    adapter=LAB/("p1-build/odoo/debug/agentos-p1-odoo" if site=="odoo-p1" else "p1-dolibarr/build/debug/agentos-p1-dolibarr")
    env=dict(os.environ,AGENTOS_P1_ROLE="reader",AGENTOS_P1_INSTANCE=site,AGENTOS_P1_ADAPTER=str(adapter))
    with Client(env["AGENTOS_P1_RUNTIME"],env=env) as c:
        data=c.call("purchase_order.get",{"id":oid})
        return {k:data[k] for k in ("standard_id","erp_instance_id","id","state","amount_total")}

def main():
    evidence=ROOT/"docs/discovery/P1/evidence"
    projects=[cfg[0] for cfg in SITES.values()]
    ids={s:json.loads((evidence/("gateway-"+s+".json")).read_text())["synthetic_order"]["id"] for s in SITES}
    prior={s:order(s,oid) for s,oid in ids.items()}
    p0_before=services("agentos-discovery-lab")
    before={p:services(p) for p in projects}
    assert all(len(v)==2 for v in before.values())
    control=["bash",str(ROOT/"scripts/p1-lab.sh")]
    try:
        subprocess.run(control+["stop"],stdin=subprocess.DEVNULL,check=True,timeout=180)
        assert all(not containers(p,True) and len(containers(p,False))==2 for p in projects)
    finally:
        subprocess.run(control+["start"],stdin=subprocess.DEVNULL,check=True,timeout=250)
    limit=time.monotonic()+90
    while True:
        try:
            after={s:order(s,oid) for s,oid in ids.items()}
            break
        except (OSError,RuntimeError,KeyError):
            if time.monotonic()>limit:raise
            time.sleep(1)
    started={p:services(p) for p in projects}
    assert after==prior and p0_before==services("agentos-discovery-lab")
    for p in projects:
        assert set(started[p])==set(before[p]) and all(v!=before[p][k] for k,v in started[p].items())
    atomic(evidence/"deployment-rollback.json",{"passed":True,"projects":projects,"all_four_stopped_and_restarted":True,
           "before":prior,"after":after,"running_p0_containers_with_unchanged_start_time":len(p0_before)})
    print("Both P1 projects restored, two orders preserved")

if __name__=="__main__":
    parser=argparse.ArgumentParser()
    parser.add_argument("--exercise-p1-restart",action="store_true",required=True)
    parser.parse_args()
    main()

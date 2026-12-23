"""Build a versioned system profile for one of the two explicitly provisioned lab sites."""
import argparse
import hashlib
import json
import os
import platform
import re
import subprocess
import tempfile
import time
from pathlib import Path
from urllib.parse import urlsplit

LAB = Path.home() / ".local/share/agentos-discovery-lab"
SITES = {
    "odoo-p1": ("agentos-p1-odoo", "odoo", "http://127.0.0.1:18189/web/login"),
    "dolibarr-p1": ("agentos-p1-dolibarr", "web", "http://127.0.0.1:18181/"),
}
# These are the two release images whose business regressions are run in P1.
RELEASES = {
    "odoo-p1": ("odoo@sha256:bbd1adfd309c51fe0f37bb5393cd7af7daf4b0618abffefea7809659a33d73a0","19.0.20261203"),
    "dolibarr-p1": ("dolibarr/dolibarr@sha256:8cb93a77d3a5b61be736e27b0161b176cd30bd7246c8a54b3ed2c324dc2baa7d","24.0.4"),
}


def sha(data):
    return hashlib.sha256(data).hexdigest()


def docker(*args):
    env=dict(os.environ,DOCKER_HOST="unix://"+str(LAB/"run/docker.sock"))
    cli=LAB/"tools/usr/bin/docker"
    return subprocess.run([str(cli),*args],env=env,capture_output=True,text=True,timeout=12,check=True).stdout.strip()


def proc_identity(pid):
    base=Path("/proc")/str(pid)
    stat=(base/"stat").read_text().rsplit(")",1)[1].split()
    cgroup=(base/"cgroup").read_text().strip().split("::",1)[-1]
    cg=Path("/sys/fs/cgroup")/cgroup.lstrip("/")
    def attempt(fn):
        try:return fn()
        except (PermissionError,FileNotFoundError):return "unavailable"
    libraries=attempt(lambda: sorted(set(Path(s.split()[-1]).name for s in (base/"maps").read_text().splitlines()
                                         if s.split()[-1].startswith("/") and ".so" in s.split()[-1]))[:75])
    return {"pid":pid,"boot_id_hash":sha(Path("/proc/sys/kernel/random/boot_id").read_bytes()),
            "start_ticks":int(stat[19]),"pid_namespace_inode":attempt(lambda:(base/"ns/pid").stat().st_ino),
            "cgroup_id":attempt(lambda:cg.stat().st_ino),"executable":attempt(lambda:os.readlink(base/"exe")),
            "libraries":libraries,"build_id":"unavailable"}


def inspect_project(project):
    ids=docker("ps","--filter","label=com.docker.compose.project="+project,"--format","{{.ID}}").splitlines()
    if len(ids)!=2:raise ValueError("Expected two running containers in this lab project")
    result={}
    # Select fields on the Docker side. Environment variables are outside this inventory.
    for cid in ids:
        fmt='{{json .Id}}|{{json .Config.Labels}}|{{json .Image}}|{{.State.Pid}}|{{json .NetworkSettings.Ports}}'
        parts=docker("inspect","--format",fmt,cid).split("|")
        ident,labels,image=map(json.loads,parts[:3]);pid=int(parts[3])
        if labels.get("com.docker.compose.project")!=project:raise ValueError("Project scope mismatch")
        service=labels["com.docker.compose.service"]
        ref=json.loads(docker("image","inspect","--format","{{json .RepoDigests}}",image)) or []
        tops=docker("top",cid,"-eo","pid,ppid,comm").splitlines()[1:]
        procs=[]
        for line in tops:
            columns=line.strip().split(None,2)
            if len(columns)==3 and all(x.isdecimal() for x in columns[:2]):
                procs.append({"engine_pid":int(columns[0]),"engine_ppid":int(columns[1]),"name":columns[2]})
        result[service]={"container_id":ident,"image_id":image,"repo_digests":sorted(ref),
            "identity":proc_identity(pid),"process_tree":procs,"ports":json.loads(parts[4])}
    return result


def public_view(url):
    from playwright.sync_api import sync_playwright
    origin=urlsplit(url).netloc
    with sync_playwright() as pw:
        with pw.chromium.launch(chromium_sandbox=True) as browser:
            page=browser.new_page(service_workers="block")
            page.route("**/*",lambda route:route.continue_() if urlsplit(route.request.url).netloc==origin else route.abort())
            paths=set()
            def capture(resp):
                p=urlsplit(resp.url)
                if p.netloc==origin and resp.status==200 and resp.request.resource_type in ("script","stylesheet"):
                    paths.add(p.path)
            page.on("response",capture)
            page.goto(url,wait_until="load",timeout=20000)
            page.locator("input[type=password]").first.wait_for(timeout=10000)
            signals=page.evaluate("""()=>({jquery:window.jQuery?.fn?.jquery||null,
                odoo:typeof window.odoo==='object',react:[...document.querySelectorAll('[id]')].some(el=>Object.keys(el).some(k=>k.startsWith('__reactContainer$'))),
                vue:!!document.querySelector('[data-v-app]'),title:document.title,
                controls:[...document.querySelectorAll('input,button,select')].filter(x=>x.getClientRects().length).map(x=>({tag:x.tagName,type:x.type,name:x.name||null})).slice(0,30)})""")
            return {"path":urlsplit(page.url).path,"origin":origin,"browser":browser.version,
                    "evidence_type":"observed","framework_signals":signals,"asset_paths":sorted(paths)}


def detect(profile):
    signals=profile["browser"]["framework_signals"]
    if signals["odoo"]: frontend="Odoo JS"
    elif signals["jquery"]:frontend="jQuery "+signals["jquery"]
    elif signals["vue"]:frontend="Vue"
    elif signals["react"]:frontend="React"
    else:frontend="unavailable"
    names=[r["name"].lower() for c in profile["services"].values() for r in c["process_tree"]]
    # A PHP module may live inside Apache; account for observed loaded shared objects.
    libs=[v for c in profile["services"].values() if isinstance(c["identity"]["libraries"],list) for v in c["identity"]["libraries"]]
    if any("odoo" in n or "python" in n for n in names):backend="Python/Odoo"
    elif any("php" in n for n in names+libs):backend="PHP"
    elif profile["application_image"].startswith("dolibarr/"):backend="PHP (release image inference)"
    else:backend="unavailable"
    db="PostgreSQL" if any("postgres" in n for n in names) else "MariaDB" if any("mariadb" in n or "mysqld" in n for n in names) else "unavailable"
    return {"backend":backend,"database":db,"frontend_on_observed_page":frontend,
            "selected_observers":["Playwright","CDP","Docker project metadata"],"experiment_scope":"fixed loopback and isolated Compose project",
            "acquisition_limits":{"browser_navigation_timeout_s":20,"docker_call_timeout_s":12,"containers":2,"browser_contexts":1},
            "additional_sources":{"AT-SPI":"dedicated Linux desktop session","eBPF and Uprobe":"owned process diagnostic fixture only",
              "LD_PRELOAD and Frida":"explicit opt-in test executable","CE":"manual laboratory research"}}


def collect(site):
    from p1_business_shape import collect_shape
    project,app,url=SITES[site]
    services=inspect_project(project)
    digests=services[app]["repo_digests"]
    ref,version=RELEASES[site]
    profile={"schema":"agentos.inventory.v1","erp_instance_id":site,"project":project,"host_os":platform.system(),"kernel":platform.release(),
        "services":services,"browser":public_view(url),"application_image":next((r for r in digests if r==ref),next(iter(digests),"unavailable")),
        "release_version":version if ref in digests else "unavailable","known_release":ref in digests,
        "recorded_unix_ns":time.time_ns()}
    profile["system_model"]=detect(profile)
    profile["business_schema"]=collect_shape(site)
    profile["compatibility_fingerprint"]=profile_fingerprint(profile)
    return profile


def profile_fingerprint(profile):
    stable={"images":{k:v["image_id"] for k,v in profile["services"].items()},"controls":profile["browser"]["framework_signals"]["controls"],
            "frontend_paths":profile["browser"]["asset_paths"],"schema":profile["schema"],"version":profile["release_version"],
            "business_schema":profile["business_schema"]}
    return sha(json.dumps(stable,sort_keys=True).encode())


def atomic(path,data):
    path.parent.mkdir(parents=True,exist_ok=True)
    fd,name=tempfile.mkstemp(dir=path.parent)
    try:
        with os.fdopen(fd,"w") as f:
            json.dump(data,f,ensure_ascii=False,indent=2)
            f.write("\n")
            f.flush()
            os.fsync(f.fileno())
        os.replace(name,path)
    finally:
        Path(name).unlink(missing_ok=True)


if __name__=="__main__":
    p=argparse.ArgumentParser()
    p.add_argument("--instance",choices=SITES,required=True)
    p.add_argument("--state",type=Path,required=True)
    p.add_argument("--evidence",type=Path)
    opts=p.parse_args()
    profile=collect(opts.instance)
    atomic(opts.state/opts.instance/"discovery.json",profile)
    if opts.evidence:atomic(opts.evidence,profile)
    print(opts.instance,profile["release_version"],profile["system_model"]["frontend_on_observed_page"],profile["compatibility_fingerprint"])

"""A real Codex App Server tool call chain. No model turn or account, no physical user input."""
import ctypes as ct
from ctypes import wintypes as wt
import hashlib
import json
import os
from pathlib import Path
import queue
import re
import subprocess
import sys
import threading
import time
import traceback

studio, codex, fixture, root = (Path(a).resolve() for a in sys.argv[1:5])
home = root/"CODEX_HOME"
desktop = os.environ["AGENTOS_TEST_DESKTOP"]
assert re.fullmatch("AgentOS-Test-[a-f0-9]{32}", desktop)
assert os.getppid() == int(os.environ["AOS_TEST_PARENT"])
assert Path.cwd().resolve() == root
for name in ["USERPROFILE","APPDATA","LOCALAPPDATA","TEMP","TMP","CODEX_HOME"]:
    assert Path(os.environ[name]).resolve() == root/name
    assert not list((root/name).iterdir())
assert not any(k for k in os.environ if "TOKEN" in k or "KEY" in k)
def digest(p):
    return hashlib.sha256(p.read_bytes()).hexdigest()
# A local consistency check, not a trust anchor for third-party binaries.
# Only use the fresh output directory from Test-Desktop.ps1 in this checkout.
build=json.loads((fixture.parent/"fixture-build.json").read_text(encoding="utf-8"))
source=Path(__file__).resolve().parent
runner=fixture.parent/"Isolated.exe"
assert fixture.name=="Fixture.exe"
for item in (fixture,runner,source/"Fixture.cs",source/"Isolated.cs"):
    if digest(item) != build[item.name]:
        raise RuntimeError("Desktop test build mismatch: "+item.name)

u, k = ct.WinDLL("user32", use_last_error=True), ct.WinDLL("kernel32", use_last_error=True)
def binding(lib,name,result,*args):
    fn = getattr(lib,name)
    fn.argtypes, fn.restype = args,result
    return fn
thread_desktop=binding(u,"GetThreadDesktop",wt.HANDLE,wt.DWORD)
input_desktop=binding(u,"OpenInputDesktop",wt.HANDLE,wt.DWORD,wt.BOOL,wt.DWORD)
desktop_name=binding(u,"GetUserObjectInformationW",wt.BOOL,wt.HANDLE,ct.c_int,ct.c_void_p,wt.DWORD,ct.POINTER(wt.DWORD))
close_desktop=binding(u,"CloseDesktop",wt.BOOL,wt.HANDLE)
owner=binding(u,"GetWindowThreadProcessId",wt.DWORD,wt.HWND,ct.POINTER(wt.DWORD))
image_path=binding(k,"QueryFullProcessImageNameW",wt.BOOL,wt.HANDLE,wt.DWORD,wt.LPWSTR,ct.POINTER(wt.DWORD))
open_pid=binding(k,"OpenProcess",wt.HANDLE,wt.DWORD,wt.BOOL,wt.DWORD)
close_handle=binding(k,"CloseHandle",wt.BOOL,wt.HANDLE)
def identify(h):
    size=wt.DWORD()
    buf=ct.create_unicode_buffer(256)
    assert h and desktop_name(h,2,buf,ct.sizeof(buf),ct.byref(size))
    return buf.value
def guard():
    assert identify(thread_desktop(k.GetCurrentThreadId()))==desktop
    d=input_desktop(0,False,1)
    try:
        assert identify(d)!=desktop
    finally:
        if d: close_desktop(d)
def image(pid):
    p=open_pid(0x1000,False,pid)
    assert p
    try:
        buf=ct.create_unicode_buffer(32768)
        size=wt.DWORD(len(buf))
        assert image_path(p,0,buf,ct.byref(size))
        return Path(buf.value).resolve()
    finally:
        close_handle(p)
guard()
assert image(os.getppid()).name.lower()=="node.exe"
assert image(int(os.environ["AOS_TEST_RUNNER"]))==runner

trace=root/'trace.jsonl'
def log(event,**fields):
    with trace.open('a',encoding='utf-8') as out:
        print(json.dumps(dict(event=event,time_ns=time.perf_counter_ns(),**fields),ensure_ascii=False),file=out)
log("isolation",desktop=desktop,interactive=False,homeEmpty=True,
    scripts={p.name:digest(p) for p in [studio,codex,fixture,Path(__file__),Path(__file__).with_suffix('.cjs')]})
(home/'config.toml').write_text(
    '[mcp_servers.agentos-desktop]\ncommand='+json.dumps(str(studio))+
    '\nargs=["--desktop-agent-mcp"]\nstartup_timeout_sec=15\n',encoding='utf-8')
server=app=None
hwnd=0
q=queue.Queue()
seq=0
tool_calls=[]
def protect():
    guard()
    assert app.poll() is None
    pid=wt.DWORD()
    tid=owner(hwnd,ct.byref(pid))
    assert tid and pid.value==app.pid and image(pid.value)==fixture
    assert identify(thread_desktop(tid))==desktop

def reader():
    for line in server.stdout:
        try:q.put(json.loads(line))
        except ValueError: continue
    q.put(None)
def send(msg):
    server.stdin.write(json.dumps(msg).encode()+b'\n')
    server.stdin.flush()
def rpc(method,**params):
    global seq
    assert method in ("initialize","mcpServerStatus/list","thread/start","mcpServer/tool/call")
    seq+=1
    send(dict(id=seq,method=method,params=params))
    until=time.monotonic()+28
    while time.monotonic()<until:
        r=q.get(timeout=max(.01,until-time.monotonic()))
        if r is None: raise RuntimeError("server EOF")
        if "method" in r and "id" in r:
            send(dict(id=r["id"],error=dict(code=-32601,message="not implemented")))
        if r.get("id")!=seq or "method" in r: continue
        if r.get("error"):
            raise RuntimeError((method,str(r["error"])[:320]))
        return r["result"]
    raise RuntimeError("timeout")
def tool(name,**args):
    protect()
    key='desktop_'+name
    tool_calls.append(key)
    raw=rpc("mcpServer/tool/call",server="agentos-desktop",threadId=thread_id,tool=key,arguments=args)
    data=raw.get("structuredContent")
    if data is None and not raw.get("isError"):
        data=json.loads(raw["content"][0]["text"])
    log("rpc",id=seq,method="mcpServer/tool/call",tool=key,arguments=args,result=data,error=raw.get("isError",False))
    if raw.get("isError"):raise RuntimeError((name,raw['content'][0].get("text","")[:100]))
    protect()
    return data

def ledger():
    return (root/'ledger.txt').read_text(encoding='utf-8').splitlines()
summary=dict(passed=False,desktop=desktop,credentials=False,turns=0,fixtureOnly=True,toolCalls=tool_calls)
try:
    app=subprocess.Popen([str(fixture)],cwd=root,creationflags=subprocess.CREATE_NO_WINDOW,stdin=subprocess.DEVNULL,
                         stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
    end=time.monotonic()+10
    while not hwnd:
        assert app.poll() is None and time.monotonic()<end
        try:hwnd=int((root/"hwnd.txt").read_text('ascii'))
        except (OSError,ValueError):time.sleep(.04)
    protect()
    log("fixture",pid=app.pid,hwnd=hwnd)
    server=subprocess.Popen([str(codex),"app-server"],stdin=subprocess.PIPE,stdout=subprocess.PIPE,
                            stderr=subprocess.DEVNULL,cwd=root,creationflags=subprocess.CREATE_NO_WINDOW)
    threading.Thread(target=reader,daemon=True).start()
    rpc("initialize",clientInfo=dict(name="agentos_check",title="Isolated inventory",version="0.3.7"),
        capabilities={"experimentalApi":True})
    send(dict(method="initialized"))
    reply=rpc("mcpServerStatus/list",limit=100,detail="full")
    machines=[r for r in reply["data"] if r["name"]=="agentos-desktop"]
    assert len(machines)==1
    names=sorted(machines[0]["tools"])
    assert len(names)==23
    log("discovery",tools=names)
    thread_id=rpc("thread/start",cwd=str(root),ephemeral=True)["thread"]["id"]
    assert not tool("status")["bound"]
    matches=tool("windows",app="Fixture",query="隔离验证")
    assert not matches["truncated"] and len(matches["windows"])==1
    found=matches["windows"][0]
    assert found["id"]==hwnd and found["app"]=="Fixture.exe"
    bound=tool("connect",id=hwnd,key=found["key"],allowActions=True)
    session=bound["session"]
    assert bound["allowActions"] and bound["id"]==hwnd
    view=tool("inspect",session=session)
    assert not view["truncated"] and view["id"]==hwnd
    def lookup(label,action):
        n,=[c for c in view["controls"] if c["label"]==label]
        assert n["enabled"] and not n["ambiguous"] and n["action"]==action
        return n["ref"]
    alpha=lookup("Alpha","toggle")
    code="AOS-CODEX-037"
    steps=[dict(ref=lookup("SKU @ Token","fill"),text=code),dict(ref=alpha,desired=True),
           dict(ref=lookup("Finish","invoke"),expect="Receipt")]
    assert tool("preview",session=session,steps=steps)["ready"]
    assert not ledger()
    job=dict(session=session,steps=steps,operation="codex-inventory-037")
    done=tool("batch",**job)
    assert done["status"]=="verified" and not done["replayed"] and not done["businessVerified"]
    assert len(done["steps"])==3 and all(s["outcome"]=="control_verified" for s in done["steps"])
    expected=["SKU:"+str(len(code)),"Alpha:True","Finish"]
    assert ledger()==expected
    assert tool("verify",session=session,ref=alpha,desired=True)["matched"]
    assert not tool("verify",session=session,ref=alpha,desired=False)["matched"]
    assert tool("verify",session=session,label="Receipt")["matched"]
    repeat=tool("batch",**job)
    assert repeat["replayed"] and repeat["status"]=="verified"
    assert ledger()==expected
    assert not tool("stop",session=session)["bound"]
    assert not tool("status")["bound"]
    assert not (home/'auth.json').exists()
    log('independent',ledger=ledger(),skuLength=len(code),replayed=True)
    summary.update(passed=True,tools=len(names),independentLedger=ledger(),replayNoWrite=True,statusAfterStop="unbound")
except Exception:
    summary["failure"]=traceback.format_exc()
finally:
    if server:
        try:server.stdin.close()
        except BrokenPipeError:pass
        try:server.wait(timeout=6)
        except subprocess.TimeoutExpired:server.kill();server.wait(timeout=3)
        summary['codexExit']=server.returncode
    if app and app.poll() is None:
        post=binding(u,"PostMessageW",wt.BOOL,wt.HWND,wt.UINT,wt.WPARAM,wt.LPARAM)
        try:
            protect()
            assert post(hwnd,0x10,0,0)
            app.wait(timeout=3)
        except Exception:
            if app.poll() is None:app.kill();app.wait(timeout=3)
            summary.update(passed=False,cleanupError=True)
        summary["fixtureExit"]=app.returncode
    (root/'summary.json').write_text(json.dumps(summary,ensure_ascii=False,indent=2),encoding='utf8')
    print(json.dumps(summary,ensure_ascii=False))
sys.exit(0 if summary["passed"] else 1)

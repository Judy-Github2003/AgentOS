"""AgentOS live, direct window operations. No model, capture or injected input."""
from __future__ import annotations
import ctypes
import re
from ctypes import wintypes as w
from . import win32

user = ctypes.WinDLL("user32", use_last_error=True)
for func in ["IsIconic", "IsZoomed", "IsWindow", "IsWindowVisible"]:
    getattr(user,func).argtypes = [w.HWND]
user.ShowWindowAsync.argtypes = (w.HWND,ctypes.c_int)
_STYLE = {"最大化":3, "最小化":6, "还原":9, "恢复":9}
_BEFORE = re.compile(r"^(?:请|帮我|请帮我)?\s*(最大化|最小化|还原|恢复)\s*(.{1,100}?)\s*$")
_AFTER = re.compile(r"^(?:请|帮我|请帮我)?(?:把|将)?\s*(.{1,100}?)\s*(最大化|最小化|还原)$")

def parse_window(text):
    match = _BEFORE.fullmatch(text.strip())
    if match: verb, target = match.groups()
    else:
        match = _AFTER.fullmatch(text.strip())
        if not match: return None
        target,verb = match.groups()
    target=target.strip().removesuffix("的窗口").removesuffix("窗口").strip(' “”“"')
    if not target or any(t in target for t in ("然后","并且","，","再把")):return None
    return verb,target

def resolve_window(q, locked=None):
    needle = q.casefold().removesuffix(".exe")
    choices=[]
    windows=win32.list_windows(512)
    if len(windows)>=512:return None
    for hwnd,process,title in windows:
        if locked and hwnd!=locked[0]:continue
        if locked and process.casefold()!=locked[1].casefold():continue
        title=win32.window_title(hwnd).strip()
        name=process.casefold().removesuffix('.exe')
        if needle in (title.casefold(),name): level=2
        elif len(needle)>=2 and needle in title.casefold():level=1
        else:continue
        choices.append((level,hwnd,win32.window_pid(hwnd),process,title))
    if not choices:return None
    highest=max(item[0] for item in choices)
    best=[item[1:] for item in choices if item[0]==highest]
    return best[0] if len(best)==1 else None

def state(hwnd):
    return 6 if user.IsIconic(hwnd) else 3 if user.IsZoomed(hwnd) else 9

def run_window(request, agent, record):
    verb, name=request
    target=resolve_window(name, agent._locked_target)
    if target is None:
        raise ValueError("请用唯一的窗口标题指定已打开的应用")
    h,pid,proc,title=target
    def same():
        return (bool(user.IsWindowVisible(h)) and pid>0 and win32.window_pid(h)==pid
                and win32.window_title(h).strip()==title)
    if agent.s.private_app and proc.casefold().removesuffix('.exe')!=agent.s.private_app.casefold().removesuffix('.exe'):
        raise ValueError("请检查当前限定应用")
    detail=verb+" "+proc.removesuffix(".exe")
    if agent.stop.is_set() or not same():return False
    desired=_STYLE[verb]
    if agent.executor.dry:
        agent.emit("window",{"hwnd":h})
        agent.emit("done",{"text":"已定位 · "+detail+"（未操作）"})
        return True
    dispatched=state(h)!=desired
    if dispatched:
        if agent.stop.is_set() or not same():return False
        user.ShowWindowAsync(h,desired)
        for i in range(200):
            if not same() or state(h)==desired or agent.stop.wait(.004):break
    ok=same() and state(h)==desired
    step={"text":detail,"status":"ok" if ok else "UNKNOWN","raw":verb,"dispatched":dispatched,"method":"win32_window"}
    record["steps"].append(step)
    agent.emit("step",step)
    record["summary"]=detail if ok else "未核实窗口变化，请检查目标应用"
    agent.emit("done" if ok else "error",{"text":record["summary"]})
    return ok

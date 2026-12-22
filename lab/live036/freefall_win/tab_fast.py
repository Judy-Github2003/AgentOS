"""Named-tab commands. Query one window, select a unique accessible tab and re-read state."""
import re
import time
from . import uia, win32
from .window_fast import resolve_window, user

_TAB = re.compile(r"^(?:请|帮我|请帮我)?\s*(?:在|把|将)?\s*(.{1,90}?)\s*(?:中|里)?\s*切换到\s*(?:标签页?|选项卡)?[「“\"]([^」”\"\r\n]{1,200})[」”\"](?:标签页?|选项卡)?[。]?$")

def parse_tab(text):
    m = _TAB.fullmatch(text.strip())
    if m and m[1].strip() and m[2].strip():
        return m[1].strip(), m[2].strip()

_MEMORY = re.compile(r" - (?:内存用量|Memory usage) - [0-9.,]+ [KMGT]?B$", re.ASCII)

def title_matches(actual, requested, process):
    actual = (actual or "").strip()
    if actual == requested:
        return True
    if process.casefold().removesuffix(".exe") != "chrome":
        return False
    # Chromium decorates inactive UIA tabs with a variable memory-use field.
    return _MEMORY.sub("", actual) == requested

def _select(h, pid, proc, title, name, dry, stop, deadline):
    # Single COM worker owns every UIA reference. A timed-out queued job cannot act later.
    u = uia._get()
    if not u.ok:
        raise ValueError("Windows 无障碍接口不可用")
    def valid():
        return (not stop.is_set() and time.monotonic() < deadline and
                user.IsWindowVisible(h) and win32.window_pid(h) == pid)
    if not valid():
        raise ValueError("窗口已变化")
    a = u.auto
    root = a.ElementFromHandle(h)
    tabs = root.FindAll(4, a.CreatePropertyCondition(uia.P_TYPE, 50019))
    if tabs.Length > 512:
        raise ValueError("标签过多，请先缩小范围")
    hits = []
    for i in range(tabs.Length):
        tab = tabs.GetElement(i)
        if title_matches(tab.CurrentName, name, proc):
            hits.append(tab)
    if len(hits) != 1:
        raise ValueError("未找到唯一同名标签，请检查完整标签名")
    tab = hits[0]
    pat = uia._pattern(tab, 10010, u.U.IUIAutomationSelectionItemPattern)
    if not pat or not tab.CurrentIsEnabled:
        raise ValueError("应用未提供可核验的标签切换接口")
    if dry:
        return "preview"
    if pat.CurrentIsSelected and valid():
        return "unchanged"
    # Chrome exposes a native Switch action. Select can block for ~2 s on
    # noninteractive desktops. Use only one of these and read back via UIA.
    legacy = None
    if proc.casefold().removesuffix(".exe") == "chrome" and tab.CurrentProcessId == pid:
        candidate = uia._pattern(tab, 10018, u.U.IUIAutomationLegacyIAccessiblePattern)
        if candidate and (candidate.CurrentDefaultAction or "").strip().casefold() in ("切换","switch"):
            legacy = candidate
    if (not title_matches(tab.CurrentName, name, proc) or win32.window_title(h).strip() != title
            or not valid()):
        raise ValueError("窗口已变化，未切换标签")
    try:
        if legacy is not None:
            legacy.DoDefaultAction()
        else:
            pat.Select()
        while valid() and title_matches(tab.CurrentName, name, proc):
            if pat.CurrentIsSelected:
                return "switched" if legacy is not None else "selected"
            stop.wait(.006)
    except Exception:
        pass
    return "UNKNOWN"

def run_tab(request, agent, record):
    app, name = request
    window = resolve_window(app, agent._locked_target)
    if not window:
        raise ValueError("请指定唯一窗口")
    h, pid, proc, title = window
    if agent.s.private_app and proc.casefold().removesuffix('.exe') != agent.s.private_app.casefold().removesuffix('.exe'):
        raise ValueError("请检查当前限定应用")
    try:
        result = uia._get().run(_select, h, pid, proc, title, name, agent.executor.dry,
                               agent.stop, time.monotonic()+2.2, timeout=2.5)
    except TimeoutError:
        agent.stop.set()
        result = "UNKNOWN"
    except ValueError as e:
        agent.emit("error", {"text":str(e)})
        record["summary"] = str(e)
        return False
    ok = result != "UNKNOWN"
    summary = {"selected":"已切换并核验", "switched":"已切换并核验", "unchanged":"标签已选中", "preview":"已定位，未切换",
               "UNKNOWN":"未能确认标签状态，请检查目标窗口"}[result]
    step = {"text":summary,"raw":"tab","status":"ok" if ok else "UNKNOWN","method":"uia_tab","result":result}
    record["steps"].append(step)
    record["summary"] = summary
    agent.emit("step", step)
    agent.emit("done" if ok else "error", {"text":summary})
    return ok

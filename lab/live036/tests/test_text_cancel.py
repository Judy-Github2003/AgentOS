"""Synthetic cancellation/steering regression. No UI, key injection or model.
Run as an isolated process: python -I -B -X utf8 test_text_cancel.py [engine-root]
"""
import sys
import json
import hashlib
import threading
from pathlib import Path
from types import ModuleType, SimpleNamespace
from unittest.mock import patch


def stub(name, **attrs):
    key = "freefall_win." + name
    m = ModuleType(key)
    m.__dict__.update(attrs)
    return key, m


class Hardware:
    """Record the final intended keys, never send them to Windows."""
    def __init__(self, mode, stop):
        self.stop = stop
        self.mode = mode
        self.dry = False
        self.log = []
        self.releases = 0

    def release_everything(self):
        self.releases += 1

    def press(self, keys):
        # Deliberately do not respect cancellation here: a stale call is a test failure.
        self.log.append("+".join(keys).lower())
        return "ok"


def geometry(*_):
    return SimpleNamespace(width=1024, height=720, left=0, top=0, from_screen=lambda *_:(4,4))


def standins():
    return dict([
        stub("executor", Executor=Hardware, installed_apps=None),
        stub("tab_fast", parse_tab=lambda _:None,run_tab=None),
        stub("window_fast", parse_window=lambda _:None, run_window=None),
        stub("win32",working_monitor=geometry,foreground_window=lambda:7,
             active_app=lambda:("Flow", "Synthetic"),cursor_pos=lambda:(5,6)),
        stub("capture", Frame=geometry),
        stub("uia",focused=lambda:("Edit","",False),StaleTarget=RuntimeError),
        stub("ledger",TaskLedger=None,is_long_task=None,latest_resumable=None,
             run_deterministic_checks=None),
        stub("providers",Demo=None, Msg=None,Provider=None,ProviderError=ValueError,
             lines_from=None,make_provider=None),
        stub("prompt",INTENT_PROMPT="",VERIFY_GATE_PROMPT="",build_context=None,
             build_intent_context=None,system_prompt=None),
        stub("app_notes"),stub("memory")
    ])


def exercise(module, scenario):
    blocked = threading.Event()
    release = threading.Event()
    idle = threading.Event()
    tasks,records,errors,done = [],[],[],[]
    def emit(name, data):
        if name == "task":
            tasks.append(data["added"])
        elif name == "error":
            errors.append(data["text"])
        elif name == "done":
            done.append(data["text"])
        elif name == "idle":
            idle.set()

    def first_read():
        if scenario!="after_send" and not blocked.is_set():
            blocked.set()
            if not release.wait(6):
                raise TimeoutError("blocked read did not finish")
        return "Edit","",False

    module.uia.focused = first_read
    a=module.Agent(module.Settings(provider="local",mode="drive"),emit)
    a._log=lambda _,record:records.append((record["task"],record["ok"]))
    ex=a.executor
    if scenario=="after_send":
        press=ex.press
        def hold_receipt(keys):
            result=press(keys)
            blocked.set()
            if not release.wait(6):
                raise TimeoutError("held receipt did not finish")
            return result
        ex.press=hold_receipt

    def drain():
        assert idle.wait(5), (tasks,errors,records)
        a._thread.join(timeout=2)
        assert not a.busy and not a._thread.is_alive()
        assert not a._replacement and not a._queue
        assert not errors, errors
        assert len(done)==sum(1 for _,ok in records if ok), (done,records)

    try:
        assert a.submit("复制")
        assert blocked.wait(4), (tasks,errors)
        old=a.stop
        old_worker=a._thread
        assert not a.submit("保存"), "busy submission silently accepted"
        assert not a.run_lines(["press ctrl+p"]), "concurrent action"
        assert a.submit("刷新",interrupt=True)
        if scenario=="latest":
            assert a.submit("改成只查看",interrupt=True)
            assert old.is_set()
            assert a.submit("查找",interrupt=True)
            assert a.submit("全选",interrupt=True,force_interrupt=True)
        elif scenario=="stop":
            assert a.submit("全选",interrupt=True,force_interrupt=True)
            a.cancel("停止")
            a.cancel("再次停止")
        elif scenario in ("stop_then_text","after_send"):
            a.cancel("停止")
        elif scenario=="fifo":
            assert a.submit("查找",interrupt=True)
        else:
            raise ValueError(scenario)
        assert ex.log==(["ctrl+c"] if scenario=="after_send" else []) and tasks==["复制"] and old_worker.is_alive()
        assert a._thread is old_worker
        release.set()
        drain()
        old_worker.join(timeout=2)
        assert not old_worker.is_alive()
        if scenario!="fifo":
            assert old.is_set() and records[0][1] is False
        if scenario=="stop_then_text":
            assert ex.log==[] and not done
            idle.clear()
            assert a.submit("查找")
            drain()
            assert old is not a.stop and old.is_set() and not a.stop.is_set()
        at_stop=list(ex.log) if scenario in ("stop","after_send") else None
        if scenario=="after_send":
            assert not done and len(ex.log)==1 and not records[0][1]
        if scenario=="stop":
            assert not done and not ex.log and tasks==["复制"]
            a.observe=lambda:module.Observation(geometry(),[],7,"Flow","Synthetic")
            cancelled=threading.Event()
            cancelled.set()
            assert not a.run_lines(["press ctrl+d"],cancel_event=cancelled)
            assert not ex.log
            assert a.run_lines(["press ctrl+f"],cancel_event=threading.Event())[0]["status"]=="ok"
            assert old.is_set() and a.stop is not old
        expected={
            "latest":(["复制","全选"],["ctrl+a"]),
            "stop":(["复制"],["ctrl+f"]),
            "stop_then_text":(["复制","查找"],["ctrl+f"]),
            "after_send":(["复制"],["ctrl+c"]),
            "fifo":(["复制","刷新","查找"],["ctrl+c","f5","ctrl+f"])}
        assert (tasks,ex.log)==expected[scenario],(tasks,records,ex.log)
        return {"case":scenario,"pass":True,"started":tasks,
                "at_stop":at_stop,"cancel_error_events":list(errors),
                "fresh_live_after_stop":scenario=="stop",
                "done_after_dispatch_cancel":len(done) if scenario=="after_send" else None,
                "dispatch":ex.log,"old_cancelled":old.is_set(),
                "history":records,"old_worker_alive":old_worker.is_alive()}
    finally:
        release.set()
        if a.busy:
            a.cancel()
            a._thread.join(timeout=2)
        a._pool.shutdown(wait=True)


def main():
    if not __debug__:
        raise SystemExit("Assertions required")
    root=Path(sys.argv[1] if len(sys.argv)>1 else Path(__file__).resolve().parents[1]).resolve()
    sys.path.insert(0,str(root))
    with patch.dict(sys.modules,standins()),patch("socket.socket.connect",side_effect=AssertionError("network disabled")):
        from freefall_win import agent as module
        assert Path(module.__file__).resolve()==root/"freefall_win"/"agent.py"
        results=[]
        repeats=12
        for scenario in ("latest","stop","stop_then_text","after_send","fifo"):
            try:
                record=exercise(module,scenario)
                for cycle in range(1,repeats):
                    assert exercise(module,scenario)==record, ("inconsistent replay",cycle)
                record["runs"]=repeats
                results.append(record)
            except Exception as exc:
                import traceback
                results.append({"case":scenario,"pass":False,"error":traceback.format_exc()})
    passed=all(r["pass"] for r in results)
    print(json.dumps({"pass":passed,"checks":results,
                      "agent_sha256":hashlib.sha256(Path(module.__file__).read_bytes()).hexdigest(),
                      "real":["Agent.submit, cancel, _run, _try_instant, _execute, run_lines",
                              "instant/commands parser","SafetyGate","thread scheduling"],
                      "mock":["Windows and focus","executor","model","desktop geometry","log storage"],
                      "physical_input":False,"model_calls":0,"network":False},ensure_ascii=False))
    return 0 if passed else 1


if __name__=="__main__":
    sys.exit(main())

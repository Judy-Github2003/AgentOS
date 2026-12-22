"""AgentOS Studio supervises one Windows assistant over anonymous pipes."""
import os, sys, json, ctypes, threading, signal
from pathlib import Path
from queue import SimpleQueue
from freefall_win import instant, window_fast
from freefall_win.config import Settings
from freefall_win.ui.app import FreefallApp, QApplication, Qt, QTimer, theme, win32
from freefall_win.ui.panel import MODE_LABELS

def emit(**value):
    print("AOS "+json.dumps(value, ensure_ascii=True),flush=True)

def main(mode):
    if mode=="check":
        if not (instant.match("下一个标签",last_scroll=None,now=0) and
                window_fast.parse_window("最大化 浏览器")==("最大化","浏览器")):
            return 1
        emit(ready=True, component="AgentOS Live", upstream="Freefall Win 1.0.0",
             local=True, microphone=False, screen=False, overlay=False)
        return 0
    if mode not in ("settings","panel"):return 2
    mutex=ctypes.WinDLL("kernel32",use_last_error=True)
    mutex.CreateMutexW.restype=ctypes.c_void_p
    handle=mutex.CreateMutexW(None,False,"Local\\AgentOS.Live036")
    if not handle or ctypes.get_last_error()==183:
        emit(ready=False,reason="duplicate")
        return 2
    win32.enable_dpi_awareness()
    app=QApplication(["AgentOS Live"])
    app.setApplicationName("AgentOS Live")
    app.setQuitOnLastWindowClosed(False)
    app.setStyleSheet(theme.QSS)
    app.setWindowIcon(theme.app_icon())
    ff=FreefallApp(app)
    inbox=SimpleQueue()
    def listen():
        # Windows inherited pipe. EOF closes Live even after an abnormal Studio exit.
        try:
            with os.fdopen(os.dup(0),'rb',buffering=0) as pipe:
                while line:=pipe.readline(64):
                    inbox.put(line.decode("ascii").strip())
        finally:
            inbox.put("exit")
    def show(cmd):
        if cmd=="settings":
            if getattr(ff,"_dlg",None) and ff._dlg.isVisible():
                ff._dlg.raise_(); ff._dlg.activateWindow()
            else:ff.open_settings()
        elif cmd=="panel":ff.panel.popup(False)
        elif cmd=="stop":ff._kill()
        elif cmd=="exit":ff.quit()
    last=None
    def tick():
        nonlocal last
        while not inbox.empty():
            cmd=inbox.get()
            show(cmd)
            if cmd=="exit":return
        msg=dict(ready=True, busy=ff.agent.busy, live=bool(ff.live_session and ff.live_session.active),
            mode=dict(MODE_LABELS).get(ff.s.mode,""),provider=ff.s.preset.label,
            key=ff.s.bar_hotkey.title())
        if msg!=last:
            emit(**msg)
            last=msg
    timer=QTimer(interval=65, timeout=tick)
    timer.start()
    show(mode)
    tick()
    threading.Thread(target=listen,daemon=True).start()
    return app.exec()

if __name__=="__main__":
    raise SystemExit(main(sys.argv[1]))

"""Imports and an offscreen GUI test only. No screen, keyboard or microphone input."""
import hashlib, importlib, importlib.metadata, json, os, sys, tempfile
from pathlib import Path
root=Path(sys.executable).parent
def inventory():
    return {f.relative_to(root).as_posix():hashlib.sha256(f.read_bytes()).hexdigest() for f in root.rglob('*') if f.is_file()}
def run():
    assert sys.flags.isolated and sys.dont_write_bytecode
    assert sys.version_info[:3]==(3,13,12) and sys.maxsize>2**32
    before=inventory()
    assert not any('__pycache__' in p or p.endswith('.pyc') for p in before)
    os.environ['QT_QPA_PLATFORM']='offscreen'
    for module in ('httpx','mss','PIL.Image','PIL.ImageDraw','PIL.ImageFont','numpy','websockets.asyncio.client','websockets.asyncio.server','comtypes.client','pythoncom','win32clipboard','win32com.client','sounddevice','uiautomation','PySide6.QtCore','PySide6.QtGui','PySide6.QtWidgets'):
        importlib.import_module(module)
    import httpx
    httpx.Limits(max_keepalive_connections=8,keepalive_expiry=120)
    from PySide6.QtWidgets import QApplication
    app=QApplication([])
    assert app.platformName()=='offscreen'
    app.quit()
    import comtypes.client
    comtypes.client.gen_dir=None
    U=comtypes.client.GetModule('UIAutomationCore.dll')
    assert U.CUIAutomation and U.IUIAutomation
    after=inventory()
    assert before==after,sorted(set(before.items()) ^ set(after.items()))[:4]
    print(json.dumps(dict(result='PASS',python=sys.version,distributions={d.name:d.version for d in importlib.metadata.distributions()},qt='offscreen',UIA=U.__name__,mutations=0,files=len(before),bytes=sum((root/f).stat().st_size for f in before)),indent=2))
if __name__=='__main__':
    with tempfile.TemporaryDirectory(prefix='aos-dep-check-') as tmp:
        os.environ.update(TEMP=tmp,TMP=tmp,LOCALAPPDATA=tmp,APPDATA=tmp)
        run()
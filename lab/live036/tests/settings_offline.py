"""Offline regression for the AgentOS Live provider, settings and voice boundaries.
Run with the embeddable Python, this file, and the standalone lab/live036 root.
No real credential, recorder, display, keyboard or model access.
"""
import ctypes, json, os, sys, pathlib, tempfile, threading, time
from unittest.mock import patch
from pathlib import Path
base = Path(sys.argv[1]).resolve()
sys.path.insert(0, str(base))
os.environ['QT_QPA_PLATFORM']='offscreen'
os.environ['OPENAI_API_KEY']='simulated_env_key'
os.environ['GOOGLE_API_KEY']='simulated_gemini'
os.environ['FREEFALL_API_KEY']='simulated_custom'
temp=tempfile.TemporaryDirectory()
os.environ['AGENTOS_LIVE_HOME']=temp.name
os.environ['FREEFALL_HOME']=str(Path(temp.name)/'old')
from freefall_win import config as c, providers as p, grounder as g, voice as v, win32 as windows
from freefall_win.ui.settings_dialog import SettingsDialog
from PySide6.QtWidgets import QApplication
from PIL import Image
import numpy as np
import httpx
assert Path(c.__file__).parent.parent == base
def nope(*a,**k):
    raise AssertionError('real credential / physical device / network not allowed')
def check(v,name):
    assert v,name
    checks.append(name)
checks=[]
windows.set_autostart=nope
windows.get_autostart=nope
v.list_microphones=lambda:[]
v.open_mic_stream=nope
c._advapi=nope
vault={}
def mock_write(service, key, endpoint=None):
    vault[c._target(service, endpoint)] = c.clean_key(key)
c._read_cred=lambda target:vault.get(target,'')
c.set_key=mock_write
s=c.Settings()
check((s.provider,s.mode,s.workflow_memory,s.stt,s.effective_base_url())==('local','guide',False,'auto',''),'local defaults')
check(c.data_dir()==Path(temp.name) and not (Path(temp.name)/'old').exists(),'separate data directory')
check(not (set(c.PRESETS)&{'demo'}) and not (set(c.STT_CHOICES)&{'sherpa','local'}),'no demo or unbundled speech engines')
check(not any(c.get_key(service) for service in ('openai','custom','gemini')), 'ignore environment credentials')
check(not v.stt_ready(s),'automatic speech stays local without provider')
for plain in ('https://u:p@a.example','https://api.test/v1?key=secret','ftp://site','https://a.example/#x','https://a.example/../escape','https://a.example:99999/v1'):
    try:c.checked_base(plain)
    except ValueError:pass
    else:raise AssertionError(plain)
check(True,'reject inline credentials, query, traversal and invalid bases')
check(c._target("openai").startswith("AgentOS-Live/openai/") and c._target("openai")!=c._target("openai-cu") and not c._target('custom'), 'provider-bound credential targets')
check(c._target("custom","https://api.invalid/v1") not in (c._target("custom","http://api.invalid/v1"),c._target("custom","https://api.invalid/v2"),c._target("custom","https://another.invalid/v1"),c._target("custom_stt","https://api.invalid/v1")),'scheme, host, path and role isolation')
check(c._target("custom","https://API.invalid/v1/")==c._target("custom","https://api.invalid/v1"),'normalize host and trailing slash')
check(c._target('unknown','https://a.invalid')=='','unknown service has no credential target')
check(not c.get_key('custom','https://api.invalid/v2'),'empty credential')
c.set_key('custom','synthetic_main','https://api.invalid/v1')
with c.test_credential('custom','https://api.invalid/v1','transient'):
    check(c.get_key('custom','https://api.invalid/v1')=='transient','in-memory test credential')
    result=[]
    t=threading.Thread(target=lambda:result.append(c.get_key('custom','https://api.invalid/v1')))
    t.start(); t.join(2)
    check(result==['synthetic_main'],'test credential stays in worker thread')
check(c.get_key('custom','https://api.invalid/v1')=='synthetic_main','temporary credential automatically cleared')
check(not c.get_key('custom','https://api.invalid/v2'),'no key for changed endpoint')
check(not c.get_key('custom_stt','https://api.invalid/v1'),'voice credentials independent of model')
check(not p.client_for('https://api.invalid/v1').follow_redirects,'HTTP redirects disabled')
check(not c.connect_direct('wss://api.invalid/v1').process_redirect(RuntimeError('x')).__class__ is str, 'WebSocket redirects disabled')
c.set_key('openai','synthetic_official')
check(v.stt_ready(c.Settings(provider='openai')),'auto transcribe with explicitly selected official provider')
check(not v.stt_ready(c.Settings(provider='openai',base_url='https://other.invalid')),'auto transcription rejects custom main address')
check(not v.stt_ready(s),'no fallback to unrelated stored provider')
assert p.make_provider(c.Settings(provider='openai',base_url='https://another.invalid')).key==''
check(p.make_provider(c.Settings(provider='custom',base_url='https://api.invalid/v1')).key=='synthetic_main','credential bound to exact model API')
hits=[]
def reply(request):
    hits.append(request)
    if request.url.path.endswith("audio/transcriptions"):
        return httpx.Response(200,json={'text':'synthetic'})
    elif request.url.path.endswith("chat/completions"):
        return httpx.Response(200,text='data: {"choices":[{"delta":{"content":"ok"}}]}\n\ndata: [DONE]\n\n')
    raise AssertionError(str(request.url))
for origin in ['https://api.invalid','https://api.openai.com']:
    p._clients[origin]=httpx.Client(transport=httpx.MockTransport(reply))
with patch("socket.socket.connect",nope):
    p.make_provider(s).warmup()
    try:list(p.make_provider(s).stream('',[],threading.Event()))
    except p.ProviderError:pass
    else:raise AssertionError("unexpected local provider fallback")
    from types import SimpleNamespace
    check(g.ground('none',SimpleNamespace(),s)==None and not hits,'local mode no model network')
    pcm=np.zeros(16000,dtype=np.int16);pcm[4000:12000]=1100
    st=c.Settings(provider='custom',base_url='https://api.invalid/v1',stt='custom',stt_base_url='https://api.invalid/voice')
    try:v.transcribe(pcm.tobytes(),st,denoise=False)
    except v.STTError:pass
    else:raise AssertionError('custom STT unexpectedly borrowed main credential')
    check(not hits,'no custom transcription request without separate key')
    c.set_key('custom_stt','synthetic_voice','https://api.invalid/voice')
    check(v.transcribe(pcm.tobytes(),st,denoise=False)=='synthetic' and hits[-1].headers['authorization']=='Bearer synthetic_voice','custom STT synthetic PCM, mock credential')
    fakeframe=SimpleNamespace(image=Image.new('RGB',(40,40)),width=40,height=40,to_screen=lambda x,y:(x,y))
    with patch.object(g,'_call_vision_grounder',return_value='none') as f:
        st.model='ui'
        st.grounder_url='https://api.invalid/v1'
        g.ground('a',fakeframe, st)
        check(f.call_args.args[2]=='','custom grounder cannot borrow main key')
    app=QApplication([])
    check(app.platformName()=='offscreen','Qt offscreen plugin')
    d=SettingsDialog(s)
    check(not hasattr(d,'autostart') and not hasattr(d,'dl_sherpa_btn'),'removed startup and speech downloads')
    check(d.provider.currentData()=='local' and d.mode.currentData()=='guide','settings UI defaults')
    d.provider.setCurrentIndex(d.provider.findData('custom'))
    d.model.setCurrentText('model'); d.base.setText('https://api.invalid/v1')
    d.key.setText('stale')
    d.base.setText('https://api.invalid/v2')
    check(not d.key.text(),'discard typed key after endpoint change')
    d.base.setText('https://api.invalid/v1')
    d.key.setText('Bearer ephemeral')
    snapshot=vault.copy()
    d._test()
    for _ in range(300):
        app.processEvents()
        if d.test_btn.isEnabled(): break
        time.sleep(.01)
    check('已收到' in d.test_out.text() and hits[-1].headers['authorization']=='Bearer ephemeral' and vault==snapshot,'model test does not save or expose input credential')
    d.mode.setCurrentIndex(d.mode.findData('drive'))
    d.live_backend.setCurrentIndex(d.live_backend.findData('openai-realtime'))
    d.stt.setCurrentIndex(d.stt.findData('custom'))
    d.stt_base.setText('https://api.invalid/speech')
    d.stt_key.setText('ephemeral_voice')
    d.grounder_url.setText('https://api.invalid/grounder')
    d.grounder_key.setText('ephemeral_grounder')
    d._save()
    data=(Path(temp.name)/'settings.json').read_text(encoding='utf-8')
    stored=c.Settings.load()
    check('ephemeral' not in data and 'synthetic' not in data,'no secrets in settings JSON')
    check(stored.mode=='drive' and stored.live_backend=='openai-realtime','explicit execution and live mode persist')
    check(c.get_key('custom',stored.base_url)=='ephemeral' and c.get_key('custom_stt',stored.stt_base_url)=='ephemeral_voice' and c.get_key('grounder',stored.grounder_url)=='ephemeral_grounder','three isolated user-entered credentials')
    for provider,live in [('openai','openai-realtime'),('gemini','gemini-live')]:
        d=SettingsDialog(c.Settings())
        d.provider.setCurrentIndex(d.provider.findData(provider))
        d.live_backend.setCurrentIndex(d.live_backend.findData(live))
        d.key.setText('live_'+provider)
        d._save()
        check(c.Settings.load().live_backend==live and c.get_key(provider)=='live_'+provider,'save official '+live+' target')
    d=SettingsDialog(c.Settings())
    d.live_backend.setCurrentIndex(d.live_backend.findData('gemini-live'))
    d._save()
    check('Gemini' in d.issue.text(),'mismatched live provider rejected')
    d.reject()
print(json.dumps(dict(passed=len(checks),checks=checks,synthetic=True,actualNetwork=False,credentialStore='memory mock',qt='offscreen',actualAudio=False),ensure_ascii=True,indent=2))
temp.cleanup()

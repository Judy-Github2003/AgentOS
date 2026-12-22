"""Offline protocol regression. Run as a separate Python process:
python -I -B tests/test_live_protocol.py PATH_TO_ENGINE
The engine root contains freefall_win/live.py. No UI, sockets or hardware.
"""
import asyncio
import base64
import hashlib
import json
from pathlib import Path
import sys
import threading
from types import ModuleType, SimpleNamespace
from unittest.mock import patch


async def wait(check, label):
    for _ in range(500):
        if check():
            return
        await asyncio.sleep(.005)
    raise AssertionError(label)


class Socket:
    def __init__(self):
        self.input = asyncio.Queue()
        self.output = []
        self.received = 0
        self.sent_errors = []

    async def __aenter__(self):
        return self

    async def __aexit__(self, *_):
        pass

    def feed(self, *events):
        for ev in events:
            self.input.put_nowait(json.dumps(ev))

    async def send(self, data):
        self.output.append(json.loads(data))

    async def recv(self):
        value = await self.input.get()
        self.received += 1
        return value

    def outputs(self, call_id):
        return [v['item'] for v in self.output if v.get('item', {}).get('call_id') == call_id]


class Desk:
    def __init__(self):
        self.busy = False
        self.stream = []
        self.task_log = []
        self.interrupt_requested = []
        self.cancelled = []
        self.applied = []
        self._web_state = ''
        self.pause_read = threading.Event()
        self.release_read = threading.Event()
        self.entered = threading.Event()

    def emit(self, name, obj):
        self.stream.append((name, obj))

    def prefetch(self):
        pass

    def cancel(self, reason='cancelled', **_):
        self.cancelled.append(reason)
        self.busy = False

    def observe(self):
        if self.pause_read.is_set():
            self.entered.set()
            self.release_read.wait(4)
        el = SimpleNamespace(id=17, name="核销", role="button")
        return SimpleNamespace(app="test", title="Synthetic", frame=None, elements=[el])

    def run_lines(self, lines, *, task="live", cancel_event=None):
        if cancel_event is not None and cancel_event.is_set():
            return [{"status": "stopped"}]
        self.applied.extend(lines)
        return [{"status":"ok", "cmd":line} for line in lines]

    def submit(self, text, **_):
        self.busy = True
        self.task_log.append(text)
        self.interrupt_requested.append(bool(_.get("interrupt")))
        return True


class Hardware:
    def __init__(self):
        self.open_mics = self.closed_mics = 0
        self.open_streams = self.closed_streams = 0
        self.streaming = False
        self.played = []
        self.frame_reads = 0
        self.mic = None
        self.socket = Socket()
        self.lookups = []
        self.keys = {"openai":"synthetic-only","gemini":"synthetic-only"}
        self.connects = []

    def key(self, provider, endpoint=None):
        self.lookups.append([provider,endpoint])
        return self.keys.get(provider,"")

    def connect(self, url, **kwargs):
        self.connects.append((url.split("?")[0], list(kwargs.get("additional_headers", {}))))
        return self.socket

    def screen(self, **_):
        def start():
            self.open_streams += 1
            self.streaming = True
        def stop():
            if self.streaming:
                self.closed_streams += 1
                self.streaming = False
        def latest(**kwargs):
            self.frame_reads += 1
            return SimpleNamespace(t=123.0, jpeg=lambda quality: b"synthetic-frame")
        return SimpleNamespace(start=start, stop=stop, latest=latest)

    def mic_stream(self, device, rate, size, callback):
        self.mic = callback
        self.open_mics += 1
        def close():
            self.closed_mics += 1
        return SimpleNamespace(stop=lambda:None, close=close)


def module(name, **attrs):
    obj = ModuleType(name)
    obj.__dict__.update(attrs)
    return obj


def stubs(hw):
    # Bind every external dependency before importing the real Live classes.
    # Relative imports for intent_fast and live are deliberately left intact.
    voice = module('freefall_win.voice', MIC_THRESHOLDS={'near':.02}, RATE=16000,
                   Speaker=object, STTError=Exception, SystemAudioMeter=None,
                   analyze_voice_frame=lambda b,rate:(.18, .80, None) if b[0] else (0.,0.,None),
                   denoise_pcm=lambda b,rate:b, open_mic_stream=hw.mic_stream,
                   transcribe=lambda b,settings,**kw:"停止")
    ws = module('websockets')
    ws.asyncio = module('websockets.asyncio')
    ws.asyncio.client = module("websockets.asyncio.client",connect=hw.connect)
    audio = module('sounddevice', RawOutputStream=lambda **kw:SimpleNamespace(
        start=lambda:None,stop=lambda:None,close=lambda:None,write=hw.played.append))
    modules = [voice, module('freefall_win.capture',ScreenStream=hw.screen), module('freefall_win.uia'),
               module("freefall_win.win32"), module('freefall_win.agent',Agent=Desk),
               module('freefall_win.config',Settings=object,get_key=hw.key,connect_direct=lambda *args,**kw:ws.asyncio.client.connect(*args,**kw)),ws,ws.asyncio,ws.asyncio.client,audio,
               module('certifi',where=lambda:None),module('numpy')]
    return {m.__name__:m for m in modules}


class Case:
    def __init__(self, live, backend="openai-realtime", provider="openai"):
        self.hw = Hardware()
        self.live = live
        self.agent = Desk()
        self.transcripts = []
        self.url = "https://custom.invalid/v1" if provider=="custom" else "https://api.openai.com/v1"
        self.s = SimpleNamespace(live_backend=backend,live_model="",provider=provider,mic_device="mock",
            mic_sensitivity="near",block_system_audio=False,aec_enabled=False,
            effective_base_url=lambda:self.url)
        self.ws = self.hw.socket
        self.session = live.make_live(self.s, self.agent, self.transcripts.append)
        self.job = None

    async def __aenter__(self):
        live = self.live
        hw = self.hw
        live.get_key = hw.key
        live.capture.ScreenStream = hw.screen
        live.open_mic_stream = hw.mic_stream
        sys.modules["websockets.asyncio.client"].connect = hw.connect
        sys.modules["sounddevice"].RawOutputStream = lambda **kw:SimpleNamespace(
            start=lambda:None,stop=lambda:None,close=lambda:None,write=hw.played.append)
        return self

    async def start(self):
        self.session.active = True
        if self.s.live_backend == "gemini-live":
            self.ws.feed({"setupComplete":{}})
        else:
            self.ws.feed({"type":"session.created"},{"type":"session.updated"})
        self.job = asyncio.create_task(self.session._run())
        await wait(lambda:self.hw.mic is not None or self.job.done(), "mic startup")
        if self.job.done():
            await self.job
        assert self.hw.mic is not None, str(self.agent.stream)

    async def __aexit__(self, *exc):
        self.session.stop()
        self.agent.release_read.set()
        if self.job:
            await asyncio.wait_for(self.job, 4)
        assert self.hw.open_mics == self.hw.closed_mics
        assert self.hw.open_streams == self.hw.closed_streams
        assert not self.session.active, "session still active"
        assert not any(e[0]=="error" for e in self.agent.stream), str(self.agent.stream)


def call(rid,cid,name,data):
    return {'type':'response.function_call_arguments.done','response_id':rid,
            'call_id':cid, 'name':name,'arguments':json.dumps(data)}


def created(rid):
    return {'type':'response.created','response':{'id':rid,'status':'in_progress'}}


def done(rid,status="completed"):
    return {'type':'response.done','response':{'id':rid,'status':status}}


interruption = {"type":"input_audio_buffer.speech_started"}
speech_end = {"type":"input_audio_buffer.speech_stopped"}
cmd = {'lines':['click @"核销"']}


async def regression(live):
    checks = []
    def add(name, ok, **facts):
        checks.append({"case":name,"pass":bool(ok),**facts})
    async with Case(live) as c:
        await c.start()
        c.hw.mic(b'\x01\x00'*2400)
        await wait(lambda:any(ev.get("type")=="input_audio_buffer.append" for ev in c.ws.output), "missing pcm")
        await wait(lambda:any(n.get("item",{}).get("type")=="message" for n in c.ws.output), "missing frame")
        setup = c.ws.output[0]["session"]
        add("openai_ga",setup.get('type')=='realtime' and 'OpenAI-Beta' not in c.hw.connects[0][1] and
            {t['name'] for t in setup["tools"]}=={"find","say","task","act"})
        s = c.ws
        s.feed(created('read'),{'type':'response.output_audio.delta','response_id':'read',
              'delta':base64.b64encode(b"synthetic-reply").decode()},
              call('read','f','find',{"target":"核销"}),done("read"))
        await wait(lambda:s.outputs("f") and c.hw.played, "missing tool output/audio")
        add("stream_and_find",json.loads(s.outputs("f")[0]['output']).get("id")=="#17" and
            c.hw.played==[b"synthetic-reply"] and c.hw.frame_reads>0)
        s.feed(created("r"),call("r","c","act",cmd),done("r"))
        await wait(lambda:s.outputs("c"),"first action receipt")
        add("one_semantic_action",c.agent.applied==["press #17"],dispatch=list(c.agent.applied))
        s.feed(call("r","c","act",cmd),done("r"), created("r2"),call("r2","c","act",cmd),done("r2"))
        await asyncio.sleep(.12)
        add("duplicate_id_never_reexecutes",len(c.agent.applied)==1,dispatches=len(c.agent.applied))
    add("clean_shutdown",c.hw.closed_mics==1 and c.hw.closed_streams==1)
    async with Case(live) as c:
        await c.start()
        s=c.ws
        s.feed(created("r"),call("r","x","act",cmd),done("r","cancelled"),
               created("r2"),call("r2","y","act",cmd),done("r2","failed"))
        await asyncio.sleep(.15)
        add("cancelled_or_failed_response",not c.agent.applied,old_writes=len(c.agent.applied))
    async with Case(live) as c:
        await c.start()
        s=c.ws
        s.feed(created("old"), call("old","one","act",cmd),interruption,speech_end,
               created("new"),call("old","late","act",cmd),done("old"),
               call("new","fresh","task",{"text":"改成只显示差异"}),done("new"))
        await wait(lambda:s.outputs("fresh"),"new instruction")
        add("barge_in_rejects_late_call",not c.agent.applied and not s.outputs("late") and
            c.agent.task_log==["改成只显示差异"],old_writes=len(c.agent.applied),fresh_tasks=c.agent.task_log)
        add("correction_can_replace_unwinding_task",c.agent.interrupt_requested==[True])
        s.feed(interruption)
        await asyncio.sleep(.12)
        add("barge_in_cancels_running_task",not c.agent.busy,cancelled=len(c.agent.cancelled))
    async with Case(live) as c:
        c.agent.pause_read.set()
        await c.start()
        s=c.ws
        s.feed(created("busy"),call("busy","bc","act",cmd),done("busy"))
        await wait(c.agent.entered.is_set,"blocking observe")
        s.feed(interruption)
        await asyncio.sleep(.16)
        processed=s.received>=6
        c.agent.release_read.set()
        await asyncio.sleep(.17)
        add("barge_in_during_observe",processed and not c.agent.applied,interrupt_read=processed,
            old_writes=len(c.agent.applied))
    async with Case(live) as c:
        c.agent.pause_read.set()
        await c.start()
        s=c.ws
        s.feed(created("busy"),call("busy","b1","act",cmd),call("busy","b2","act",cmd),done("busy"))
        await wait(c.agent.entered.is_set,"stop at blocked observe")
        c.session.stop()
        c.agent.release_read.set()
        await asyncio.sleep(.16)
        add("manual_stop_rejects_waiting_and_pending",not c.agent.applied,old_writes=len(c.agent.applied))
    async with Case(live,"gemini-live","gemini") as c:
        await c.start()
        c.hw.mic(b'\x01\x00'*1600)
        s=c.ws
        s.feed({"toolCall":{"functionCalls":[{"id":"g","name":"find","args":{"target":"核销"}}]}})
        await wait(lambda:any("toolResponse" in v for v in s.output),"gemini response")
        c.agent.pause_read.set()
        s.feed({"toolCall":{"functionCalls":[{"id":"old","name":"act","args":cmd}]}})
        await wait(c.agent.entered.is_set,"gemini blocked observation")
        s.feed({"toolCallCancellation":{"ids":["old"]}},{"serverContent":{"interrupted":True}})
        await asyncio.sleep(.16)
        c.agent.release_read.set()
        await asyncio.sleep(.17)
        add("gemini_interrupted",not c.agent.applied and any("realtimeInput" in v for v in s.output),
            old_writes=len(c.agent.applied))
    async with Case(live,provider="custom") as c:
        # No custom key present. The fake OpenAI key must never reach this endpoint.
        c.session.active=True
        c.job=asyncio.create_task(c.session._run())
        await wait(lambda:c.job.done() or c.hw.connects,"custom key test")
        add("endpoint_isolation",not c.hw.connects and c.hw.lookups==[["custom",c.url]],queries=c.hw.lookups)
        c.agent.stream.clear()
    async with Case(live) as c:
        await c.start()
        c.ws.feed({"type":"error","error":{"code":"model_not_found","message":"synthetic-only"}})
        await wait(c.job.done,"server error cleanup")
        errors=[v['text'] for k,v in c.agent.stream if k=='error']
        add("invalid_model_no_secret",len(errors)==1 and "synthetic-only" not in errors[0]
            and c.hw.closed_mics==1 and not c.session.active)
        c.agent.stream.clear()
    async with Case(live) as c:
        c.ws.feed({"type":"error","error":{"code":"model_not_found","message":"synthetic-only"}})
        c.session.active=True
        c.job=asyncio.create_task(c.session._run())
        await wait(c.job.done,"rejected before capture")
        errors=[v['text'] for k,v in c.agent.stream if k=='error']
        add("refused_setup_no_capture",bool(errors) and not c.hw.open_mics and not c.hw.open_streams,
            open_mics=c.hw.open_mics,open_screens=c.hw.open_streams)
        c.agent.stream.clear()
    async with Case(live) as c:
        await c.start()
        c.agent.run_lines=lambda *_,**kw:[]
        s=c.ws
        s.feed(created("empty"),call("empty","ec","act",cmd),done("empty"))
        await wait(lambda:s.outputs("ec"),"empty execution")
        answer=json.loads(s.outputs("ec")[0]["output"])
        add("no_output_never_success",answer["ok"] is False)
    async with Case(live,backend="vad") as c:
        c.session.start()
        await wait(lambda:c.hw.mic, "VAD mic started")
        for piece in [b'\x02\x00'*800]*7+[b'\x00\x00'*800]*13:
            c.hw.mic(piece)
        await wait(lambda:c.agent.cancelled, "voice stop")
        c.session.stop()
        await asyncio.sleep(.12)
        add("vad_stop",len(c.agent.cancelled)==1 and not c.transcripts)
    return checks


async def loopback(root):
    """Optional integration over a real local WebSocket with test-only credentials."""
    from websockets.asyncio.server import serve
    import os
    from freefall_win import config
    hw,desk=Hardware(),Desk()
    modules=stubs(hw)
    modules={k:v for k,v in modules.items()
             if not k.startswith("websockets") and k not in ("freefall_win.config","certifi","numpy")}
    turns=[]
    finished=asyncio.Event()
    errors=[]
    wire={}
    async def model(socket):
        try:
            assert socket.remote_address[0]=="127.0.0.1"
            assert socket.request.headers.get("Authorization")=="Bearer synthetic-test-field"
            wire['correct_header']=True
            await socket.send(json.dumps({"type":"session.created"}))
            payload=json.loads(await asyncio.wait_for(socket.recv(),2))
            assert payload["type"]=="session.update"
            assert payload["session"]["type"]=="realtime"
            await socket.send(json.dumps({"type":"session.updated"}))
            seen=set()
            while {"audio","frame"}-seen:
                e=json.loads(await asyncio.wait_for(socket.recv(),4))
                if e.get("type")=="input_audio_buffer.append":
                    assert base64.b64decode(e['audio'])==b'\x01\x00'*2400
                    seen.add('audio')
                if e.get('item',{}).get('type')=='message':
                    content=e['item']['content'][0]
                    assert base64.b64decode(content['image_url'].split(",")[-1])==b"synthetic-frame"
                    seen.add('frame')
            wire['payloads']=sorted(seen)
            for e in [created("prior"),call("prior","old","act",{"lines":["press delete"]}),
                      interruption,speech_end,done("prior"),created('fresh'),
                      call("fresh","wanted","act",cmd),done("fresh")]:
                await socket.send(json.dumps(e))
            while True:
                e=json.loads(await asyncio.wait_for(socket.recv(),3))
                if e.get('item',{}).get('type')=='function_call_output':
                    turns.append(e['item']['call_id'])
                    assert json.loads(e['item']['output'])['ok']
                if e.get('type')=='response.create':
                    break
            assert turns==['wanted'] and desk.applied==["press #17"]
        except Exception as exc:
            errors.append(type(exc).__name__)
        finally:
            finished.set()
            await socket.wait_closed()

    with patch.dict(sys.modules,modules),patch.dict(os.environ,{"NO_PROXY":"127.0.0.1","no_proxy":"127.0.0.1"}), \
            patch.object(config,"_read_cred",side_effect=AssertionError("real credential access")):
        from freefall_win import live
        assert Path(live.__file__).resolve()==root/'freefall_win'/'live.py'
        async with serve(model,"127.0.0.1",0) as srv:
            port=srv.sockets[0].getsockname()[1]
            endpoint=f"http://127.0.0.1:{port}/v1"
            settings=config.Settings(provider="custom",base_url=endpoint,
                                     live_backend="openai-realtime",block_system_audio=False)
            with config.test_credential("custom",endpoint,"synthetic-test-field"):
                live_session=live.make_live(settings,desk,lambda _:None)
                live_session.active=True
                work=asyncio.create_task(live_session._run())
                try:
                    await wait(lambda:hw.mic is not None or work.done(),"loopback microphone")
                    assert hw.mic is not None,str(desk.stream)
                    hw.mic(b'\x01\x00'*2400)
                    await asyncio.wait_for(finished.wait(),timeout=6)
                finally:
                    live_session.stop()
                    await asyncio.wait_for(work,timeout=4)
                assert hw.closed_mics==1 and hw.closed_streams==1
                assert not errors,errors
                assert not any(k=="error" for k,_ in desk.stream),str(desk.stream)
    print(json.dumps({"pass":True,"transport":"real WS over 127.0.0.1 only","server":"synthetic peer",
        "credentials":"synthetic credential context; actual lookup disabled",
        "hash":hashlib.sha256(Path(live.__file__).read_bytes()).hexdigest(),
        "real":["freefall_win.live","freefall_win.config","websockets.asyncio"],
        "substitutes":["model","audio","screen","desktop agent"],
        "input":wire,"response_ids":turns,"dispatched":desk.applied,
        "devices":False,"outbound_internet":False}))
    return 0


def main():
    root=Path(sys.argv[1] if len(sys.argv)>1 else Path(__file__).resolve().parents[1]).resolve()
    sys.path.insert(0,str(root))
    if '--loopback' in sys.argv:
        return asyncio.run(loopback(root))
    with asyncio.Runner() as runner, patch.dict(sys.modules,stubs(Hardware())),patch("ssl.create_default_context",return_value=object()), \
            patch("socket.socket.connect",side_effect=AssertionError("no network")):
        from freefall_win import live
        assert Path(live.__file__).resolve()==root/'freefall_win'/'live.py'
        checks=runner.run(regression(live))
    print(json.dumps({"pass":all(x["pass"] for x in checks),"checks":checks,
        "hash":hashlib.sha256(Path(live.__file__).read_bytes()).hexdigest(),
        "real":["live.py sessions, queues, event parsing and routing", "intent_fast.py", "asyncio workers"],
        "substitutes":["WebSocket and TLS", "synthetic media, STT and playback", "credential lookup",
                       "agent observation and actions", "UIA, screen and input devices"],
        "network":False,"desktop_input":False,"hardware_capture":False},ensure_ascii=True))
    return 0 if all(x["pass"] for x in checks) else 1


if __name__=="__main__":
    sys.exit(main())

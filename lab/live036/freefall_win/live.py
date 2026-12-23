"""Live 实时模式（接近 OpenAI Skydive 的全双工语音+看屏体验）：

1. vad             : 免热键持续聆听（兼容任意模型：Meta Muse / OpenAI / Gemini / Claude / 自定义 API / Ollama）
2. gemini-live     : Gemini Live WebSocket 全双工（实时 16kHz 语音输入 + 持续屏幕帧 + 原生工具调用 + 24kHz 语音直出）
3. openai-realtime : OpenAI Realtime WebSocket 全双工（实时 24kHz 语音输入 + 屏幕帧 + 原生工具调用 + 24kHz 语音直出）
"""
from __future__ import annotations

import asyncio
import base64
import json
import queue
import re
import ssl
import threading
import time
from typing import Callable

import certifi
from urllib.parse import urlsplit

from . import capture, uia, win32
from .agent import Agent
from .config import Settings, get_key
from .intent_fast import merge_utterances
from .voice import (MIC_THRESHOLDS, RATE, Speaker, STTError, SystemAudioMeter,
                    analyze_voice_frame, denoise_pcm, open_mic_stream, transcribe)

LIVE_SYSTEM = (
    "You are AgentOS Live, a real-time voice and screen assistant on Windows (like OpenAI Skydive). "
    "You hear the user continuously and see their screen as frames arrive. Keep spoken replies brief and in the user's language.\n"
    "CRITICAL ROUTING RULE:\n"
    "- For ANY multi-step task, opening a website and typing/submitting (e.g. 'open chatgpt.com and type ...'), "
    "or anything requiring accurate UI/Web visual inspection, login handling, or confirmation: "
    "ALWAYS call `task(text)` directly so the full SoM Vision + UIA + Web DOM planner handles it end-to-end.\n"
    "- Use `act(lines)` ONLY for instant 1-step micro-actions (e.g. scroll, press enter, pause, switch tab).\n"
    "Tools:\n"
    "- task(text): delegate desktop/web workflows to the full precision Vision+DOM+UIA planner (handles logins & multi-step automatically).\n"
    "- act(lines): run instant 1-step commands, e.g. web open \"https://chatgpt.com\", press ctrl+l, click @\"Search\", type \"hello\", press enter.\n"
    "- find(target): locate visible UI/Web elements.\n"
    "- say(text): display a short bubble on screen."
)

LIVE_TOOLS = [
    {
        "name": "task",
        "description": "ALWAYS use this for opening websites + typing/submitting, multi-step jobs, login walls, or accurate visual UI work.",
        "parameters": {"type": "object", "properties": {"text": {"type": "string"}}, "required": ["text"]},
    },
    {
        "name": "act",
        "description": "Run instant 1-step commands ONLY (web open \"url\", press ctrl+l, scroll, press enter). Prefer task() for multi-step.",
        "parameters": {
            "type": "object",
            "properties": {"lines": {"type": "array", "items": {"type": "string"}}},
            "required": ["lines"],
        },
    },
    {
        "name": "find",
        "description": "Find visible UI or Web DOM elements on the active window/tab.",
        "parameters": {"type": "object", "properties": {"target": {"type": "string"}}, "required": ["target"]},
    },
    {
        "name": "say",
        "description": "Show a short status bubble on screen.",
        "parameters": {"type": "object", "properties": {"text": {"type": "string"}}, "required": ["text"]},
    },
]

_AT_REF = re.compile(r'@(?:"([^"]+)"|\'([^\']+)\')')
_STOP_WORDS = re.compile(
    r"^(?:停|停下|停止|别动|别点了|先停|暂停|取消|算了|不要了|打住|stop|cancel|abort|wait|pause)[。！!.,，\s]*$",
    re.I,
)
# 无意义语气词、拟声词、单字感叹词（及其叠词）：不触发打断，也不作为任务发送给模型
_FILLER_WORDS = re.compile(
    r"^(?:(?:嗯|啊|哦|喔|噢|呃|额|诶|哎|唉|哇|呀|哈|呵|嘿|喂|咳|嘶|唔|呐|嘛|啦|呢|吧|么|哟|呦|咦|哼|啧|呸|em+)+|"
    r"嗯哼|啊哈|哦哦|哎呀|哎哟|我的天|天哪|好吧|行吧|好的吧|没事|没事儿|没什么|随便|哈哈+|呵呵+|嘿嘿+|"
    r"(?:uh+|um+|erm+|hmm+|hm+|ah+|oh+|eh+|mm+|mhm|huh|wow|oops|yeah|yep|nope|okay|ok|well|haha+)+)"
    r"[。！!？?.,，~～…\s]*$",
    re.I,
)


def is_stop_command(text: str) -> bool:
    return bool(_STOP_WORDS.match((text or "").strip()))


def is_filler_speech(text: str) -> bool:
    t = (text or "").strip()
    if not t:
        return True
    # 去掉所有中英文标点、破折号、横杠、符号和空白后为空（如“—”“--”“…”）
    stripped = re.sub(r"[\s，。！？、,.!?;；:：~～…—–\-－_\"'“”‘’()（）\[\]【】]+", "", t)
    if not stripped:
        return True
    return bool(_FILLER_WORDS.match(t))


_EL_SYNONYMS = {
    "地址栏": ("地址", "address", "omnibox", "url", "search bar", "搜索栏"),
    "address bar": ("地址", "address", "omnibox", "url"),
    "搜索框": ("搜索", "search", "query", "find"),
    "输入框": ("输入", "input", "edit", "textbox", "prompt", "message"),
    "发送": ("send", "submit", "提交"),
}


def find_element(query: str, elements: list[uia.Element]) -> uia.Element | None:
    """在 UIA 元素表中按名称/角色模糊查找最匹配的控件（支持常见中英文控件名同义词）。"""
    q = query.strip().lower()
    if not q or not elements:
        return None
    best = None
    best_score = 0
    tokens = [t for t in re.split(r"[\s,，]+", q) if t]
    syns = _EL_SYNONYMS.get(q, ())
    for e in elements:
        name = e.name.lower()
        role = e.role.lower()
        hay = f"{name} {role}"
        if name == q:
            return e
        score = 0
        if q in name:
            score = 90 - min(40, abs(len(name) - len(q)))
        elif name and name in q:
            score = 70
        elif syns and any(s in hay for s in syns):
            score = 65
        elif tokens:
            hits = sum(1 for t in tokens if t in hay)
            if hits:
                score = int(60 * hits / len(tokens))
        if score > best_score:
            best_score = score
            best = e
    return best if best_score >= 30 else None


def resolve_live_lines(lines: list[str], elements: list[uia.Element], frame: capture.Frame | None) -> list[str]:
    """把 Live 模型写的 `click @"搜索"` 解析为 `press #N` 或截图像素坐标；地址栏找不到时自动降级 Ctrl+L。"""
    out = []
    for line in lines:
        m = _AT_REF.search(line)
        if not m:
            out.append(line)
            continue
        target = m.group(1) or m.group(2) or ""
        el = find_element(target, elements)
        if el is None:
            low_t = target.lower()
            if any(k in low_t for k in ("地址", "address", "url", "omnibox")):
                out.append("press ctrl+l")
                continue
            out.append(f'say "未找到控件：{target}"')
            break  # 找不到目标控件时停止后续依赖焦点的输入/回车，避免在桌面乱打字
        low = line.strip().lower()
        if low.startswith("click ") and frame is not None:
            out.append(f"press #{el.id}")
        elif frame is not None:
            px = frame.from_screen(*el.center)
            if px is not None:
                out.append(_AT_REF.sub(f"{px[0]} {px[1]}", line, count=1))
            else:
                out.append(f"press #{el.id}")
        else:
            out.append(f"press #{el.id}")
    return out


def _execute_tool(name: str, args: dict, agent: Agent, token: threading.Event | None = None) -> dict:
    """统一执行 Live 模型的工具调用，所有动作都走 Agent 的安全门和模式。"""
    if token is not None and token.is_set():
        return {"ok": False, "error": "cancelled"}
    if name == "say":
        txt = str(args.get("text", "")).strip()
        if txt:
            agent.emit("say", {"text": txt})
        return {"ok": True}
    if name == "task":
        txt = str(args.get("text", "")).strip()
        if not txt:
            return {"ok": False, "error": "empty task"}
        if token is not None and token.is_set():
            return {"ok": False, "error": "cancelled"}
        # Agent serializes a correction behind a still-unwinding old turn.
        ok = agent.submit(txt, interrupt=True)
        if ok and token is not None and token.is_set():
            agent.cancel("上一轮指令已失效")
            return {"ok": False, "error": "cancelled"}
        return {"ok": ok, "status": "accepted" if ok else "agent busy"}
    if name == "find":
        q = str(args.get("target", ""))
        ob = agent.observe()
        el = find_element(q, ob.elements)
        web = agent._web_state[:700] if agent._web_state else ""
        if el is None:
            return {"found": False, "app": ob.app, "title": ob.title,
                    "available_ui": [f"#{e.id} {e.role} {e.name}" for e in ob.elements[:20]],
                    "web_state": web}
        return {"found": True, "id": f"#{el.id}", "role": el.role, "name": el.name, "web_state": web}
    if name == "act":
        raw_lines = args.get("lines") or []
        if isinstance(raw_lines, str):
            raw_lines = [raw_lines]
        if not raw_lines or not isinstance(raw_lines, list):
            return {"ok":False, "error":"empty action"}
        ob = agent.observe()
        resolved = resolve_live_lines([str(x) for x in raw_lines], ob.elements, ob.frame)
        if token is not None and token.is_set():
            return {"ok": False, "error":"cancelled"}
        results = agent.run_lines(resolved, task="live", cancel_event=token)
        if token is not None and token.is_set():
            return {"ok": False, "error":"UNKNOWN", "retry":False}
        if not results:
            return {"ok":False, "error":"no action dispatched", "retry":False}
        # 执行后回传最新窗口与 UIA/Web 状态，让 Realtime 模型实时看清结果
        ob2 = agent.observe()
        return {
            "ok": all(r["status"] == "ok" for r in results),
            "results": results,
            "app": ob2.app,
            "title": ob2.title,
            "ui_elements": [f"#{e.id} {e.role} {e.name}" for e in ob2.elements[:15]],
            "web_state": agent._web_state[:700] if agent._web_state else "",
        }
    return {"ok": False, "error": f"unknown tool {name}"}


# ============================================================================
# 音频播放器（用于 Gemini Live / OpenAI Realtime 直出的 24kHz PCM 语音）
# ============================================================================

class _AudioOut:
    def __init__(self, rate: int = 24000):
        self.rate = rate
        self._q: queue.Queue[bytes | None] = queue.Queue()
        self._stop = threading.Event()
        self._stream = None
        self.playing = False

    def start(self):
        import sounddevice as sd
        self._stop.clear()
        self._stream = sd.RawOutputStream(samplerate=self.rate, channels=1, dtype="int16", blocksize=1200)
        self._stream.start()
        threading.Thread(target=self._loop, daemon=True, name="live-audio-out").start()

    def _loop(self):
        while not self._stop.is_set():
            try:
                chunk = self._q.get(timeout=0.1)
            except queue.Empty:
                self.playing = False
                continue
            if chunk is None:
                continue
            self.playing = True
            try:
                if self._stream:
                    self._stream.write(chunk)
            except Exception:
                pass

    def push(self, pcm: bytes):
        if pcm and not self._stop.is_set():
            self._q.put(pcm)

    def clear(self):
        while not self._q.empty():
            try:
                self._q.get_nowait()
            except queue.Empty:
                break

    def stop(self):
        self._stop.set()
        self.clear()
        if self._stream:
            try:
                self._stream.stop()
                self._stream.close()
            except Exception:
                pass
            self._stream = None


# ============================================================================
# 1. 免热键持续聆听（VAD）——兼容任意模型（含 Meta Muse / 自定义 API / Ollama）
# ============================================================================

class VADLiveSession:
    """持续监听真实物理麦克风：
    - 仅接收真实物理麦克风（自动排除立体声混音/虚拟音频）
    - 监测电脑扬声器电平 + 软件自身 TTS 状态，彻底屏蔽电脑外放与自激
    - 300-3400Hz 人声带通 + 近场距离门槛 + 连续 150ms 人声确认，只听近处清晰人声
    - 发送识别前先做频谱降噪"""

    def __init__(self, settings: Settings, agent: Agent, on_transcript: Callable[[str], None],
                 speaker: Speaker | None = None):
        self.s = settings
        self.agent = agent
        self.on_transcript = on_transcript
        self.speaker = speaker
        self._stop = threading.Event()
        self._stream = None
        self.level = 0.0
        self._worker: threading.Thread | None = None
        self.active = False

    def start(self) -> None:
        if self.active or (self._worker and self._worker.is_alive()):
            return
        self._stop = threading.Event()
        self.active = True
        self._worker = threading.Thread(target=self._run, daemon=True, name="live-vad")
        self._worker.start()

    def stop(self) -> None:
        self._stop.set()
        if self.active and self.agent.busy:
            self.agent.cancel("已停止实时聆听")
        self.active = False
        self.level = 0.0
        if self._stream:
            try:
                self._stream.stop()
                self._stream.close()
            except Exception:
                pass
            self._stream = None

    def _run(self) -> None:
        stopped = self._stop
        if stopped.is_set():
            return
        q: queue.Queue[bytes] = queue.Queue()

        try:
            self._stream = open_mic_stream(self.s.mic_device, RATE, 50, q.put)
        except Exception as e:  # noqa: BLE001
            self.agent.emit("error", {"text": f"持续聆听无法打开麦克风：{e}"})
            self.active = False
            return

        meter = SystemAudioMeter() if self.s.block_system_audio else None
        aec = None
        if self.s.aec_enabled:
            from .aec import AdaptiveAEC
            aec = AdaptiveAEC(RATE, use_loopback=True)
            if not aec.start():
                aec = None
        base_thr = MIC_THRESHOLDS.get(self.s.mic_sensitivity, MIC_THRESHOLDS["near"])
        aec_tag = " + AEC回声消除" if aec else ""
        self.agent.emit("state", {"state": "listening", "text": f"近场聆听中（已开启降噪{aec_tag}）"})
        noise_floor = 0.012
        speaking = False
        speech_buf: list[bytes] = []
        pre_buf: list[bytes] = []
        hit_streak = 0
        silence_chunks = 0

        # 输入法式 2.0 秒整句合并缓冲区（本地规则极速合并，0 LLM 延迟）
        buf_lock = threading.Lock()
        pending_parts: list[tuple[int, str]] = []
        turn_id = 0
        sequence = 0

        def in_order():
            return merge_utterances([text for _,text in sorted(pending_parts)])
        last_speech_end = 0.0
        inflight_stt = 0
        MERGE_WINDOW_S = 2.0

        def _flush_if_ready():
            nonlocal pending_parts
            with buf_lock:
                if not pending_parts or speaking or inflight_stt > 0:
                    return
                if time.monotonic() - last_speech_end < MERGE_WINDOW_S:
                    return
                merged = in_order()
                pending_parts = []
            if merged and not stopped.is_set():
                self.on_transcript(merged)

        def _stt_worker(pcm_raw: bytes, ended_at: float, turn: int, order: int):
            nonlocal inflight_stt, last_speech_end, turn_id
            try:
                clean = denoise_pcm(pcm_raw, rate=RATE)
                text = transcribe(clean, self.s, denoise=False)
                if stopped.is_set() or turn != turn_id:
                    return
                if not text or is_filler_speech(text):
                    with buf_lock:
                        if not pending_parts and not self.agent.busy and not speaking:
                            self.agent.emit("state", {"state": "listening", "text": "近场聆听中…"})
                    return
                if is_stop_command(text):
                    with buf_lock:
                        if turn != turn_id or stopped.is_set():
                            return
                        turn_id += 1
                        pending_parts.clear()
                    self.agent.cancel("已按语音停止")
                    self.agent.emit("state", {"state": "paused", "text": "已停止，继续聆听…"})
                    return
                with buf_lock:
                    if turn != turn_id or stopped.is_set():
                        return
                    pending_parts.append((order, text))
                    last_speech_end = max(last_speech_end, ended_at)
                    preview = in_order()
                # 像输入法上屏前预览一样实时展示已组合的内容
                self.agent.emit("state", {"state": "listening", "text": f"🎙 {preview}…"})
            except STTError as e:
                self.agent.emit("error", {"text": str(e)})
            except Exception as e:  # noqa: BLE001
                self.agent.emit("error", {"text": f"识别出错：{e}"})
            finally:
                with buf_lock:
                    inflight_stt -= 1

        try:
            while not self._stop.is_set():
                try:
                    chunk = q.get(timeout=0.08)
                except queue.Empty:
                    _flush_if_ready()
                    continue

                if aec is not None:
                    chunk = aec.process_frame(chunk)

                tts_busy = bool(self.speaker and (self.speaker.speaking or time.monotonic() - self.speaker.last_spoke_at < 0.45))
                sys_peak = max(meter.peak() if meter is not None else 0.0, aec.ref_peak if aec is not None else 0.0)
                v_rms, v_ratio, _spec = analyze_voice_frame(chunk, RATE)
                self.level = 0.6 * self.level + 0.4 * min(1.0, v_rms * 14)

                thr = max(base_thr, noise_floor * 2.5)
                if self.s.block_system_audio and sys_peak > 0.025:
                    factor = (1.35, 0.07) if aec is not None else (1.8, 0.14)
                    thr = max(thr, base_thr * factor[0] + sys_peak * factor[1])
                if tts_busy:
                    thr = max(thr, base_thr * (1.45 if aec is not None else 1.8))

                is_near_voice = (v_rms > thr) and (v_ratio >= 0.35)

                if not speaking:
                    pre_buf.append(chunk)
                    if len(pre_buf) > 8:  # 保留 400ms 开头
                        pre_buf.pop(0)
                    if is_near_voice:
                        hit_streak += 1
                        if hit_streak >= 2:  # 连续 100ms 近场人声立即接续收音
                            if self.speaker and self.speaker.speaking:
                                self.speaker.stop()
                            speaking = True
                            speech_buf = list(pre_buf)
                            silence_chunks = 0
                            hit_streak = 0
                            with buf_lock:
                                preview = in_order() if pending_parts else ""
                            if not self.agent.busy:
                                self.agent.prefetch()
                                self.agent.emit("state", {
                                    "state": "listening",
                                    "text": f"🎙 {preview}（继续听…）" if preview else "正在听你说话…",
                                })
                    else:
                        hit_streak = 0
                        if sys_peak <= 0.025 and not tts_busy:
                            noise_floor = 0.96 * noise_floor + 0.04 * v_rms
                        _flush_if_ready()
                else:
                    speech_buf.append(chunk)
                    if v_rms > thr * 0.55 and v_ratio >= 0.28:
                        silence_chunks = 0
                    else:
                        silence_chunks += 1
                    # 停顿 550ms 送后台非阻塞转写，随后继续等 2.0s 看用户是否接着说下一段
                    if silence_chunks >= 11 or len(speech_buf) >= 360:
                        pcm = b"".join(speech_buf)
                        speaking = False
                        speech_buf = []
                        silence_chunks = 0
                        ended_at = time.monotonic()
                        if len(pcm) >= RATE * 2 * 0.30:
                            with buf_lock:
                                inflight_stt += 1
                                last_speech_end = ended_at
                                sequence += 1
                                turn = turn_id
                            threading.Thread(target=_stt_worker, args=(pcm, ended_at, turn, sequence), daemon=True).start()
        finally:
            if aec is not None:
                aec.stop()
            self.stop()


# ============================================================================
# 2. Gemini Live WebSocket 全双工（实时语音 + 持续屏幕帧 + 工具调用）
# ============================================================================


class _RealtimeSession:
    """One ordered action stream with an invalidation token per speech turn."""

    def __init__(self, settings: Settings, agent: Agent):
        self.s = settings
        self.agent = agent
        self._stop = threading.Event()
        self._turn = threading.Event()
        self._thread: threading.Thread | None = None
        self._playback = None
        self.active = False
        self.level = 0.0

    def start(self) -> None:
        if self.active or (self._thread and self._thread.is_alive()):
            return
        self._stop.clear()
        self._turn = threading.Event()
        self.active = True
        self._thread = threading.Thread(target=self._runner, daemon=True,
                                        name=type(self).__name__)
        self._thread.start()

    def _runner(self):
        try:
            asyncio.run(self._run())
        except Exception:
            self.agent.emit("error", {"text":"实时组件启动失败，请检查依赖及模型配置"})
        finally:
            self.active = False
            self.level = 0.0

    def _interrupt(self, reason: str) -> None:
        # The request in flight may already have dispatched an action. Never replay it.
        self._turn.set()
        if self._playback is not None:
            self._playback.clear()
        self.agent.cancel(reason)
        if not self._stop.is_set():
            self._turn = threading.Event()
            if self._stop.is_set():
                self._turn.set()

    def stop(self) -> None:
        self._stop.set()
        if self.active:
            self._interrupt("已停止实时助手")
        self.active = False
        self.level = 0.0

    async def _handshake(self, ws, *, gemini=False):
        """Never open the microphone or start screen capture for a refused session."""
        deadline = time.monotonic() + 15
        while not self._stop.is_set():
            if time.monotonic() >= deadline:
                raise TimeoutError("实时服务未就绪")
            try:
                event = json.loads(await asyncio.wait_for(ws.recv(), timeout=.4))
            except asyncio.TimeoutError:
                continue
            if "error" in event or event.get("type") == "error":
                raise RuntimeError("实时模型不可用，请核对模型名和账号权限")
            if (gemini and "setupComplete" in event) or (not gemini and event.get("type") == "session.updated"):
                return

    async def _dispatch(self, batches, ws, *, gemini=False):
        # Never block the reader on a desktop action. The worker is serial so two
        # model events cannot interleave input or race an observation.
        while not self._stop.is_set():
            try:
                token, calls = await asyncio.wait_for(batches.get(), timeout=.15)
            except asyncio.TimeoutError:
                continue
            answers = []
            for cid, name, args in calls:
                if token.is_set() or self._stop.is_set():
                    break
                try:
                    if not isinstance(args, dict):
                        result = {"ok":False, "error":"invalid arguments"}
                    else:
                        result = await asyncio.to_thread(_execute_tool, name, args, self.agent, token)
                except Exception:
                    result = {"ok":False, "error":"UNKNOWN", "retry":False}
                if token.is_set() or self._stop.is_set():
                    break
                if gemini:
                    answers.append({"id":cid, "name":name, "response":result})
                else:
                    await ws.send(json.dumps({"type":"conversation.item.create", "item":{
                        "type":"function_call_output", "call_id":cid,
                        "output":json.dumps(result, ensure_ascii=False)}}))
            if token.is_set() or self._stop.is_set() or not calls:
                continue
            if gemini:
                await ws.send(json.dumps({"toolResponse":{"functionResponses":answers}}))
            else:
                await ws.send(json.dumps({"type":"response.create"}))


class GeminiLiveSession(_RealtimeSession):
    DEFAULT_MODEL = "gemini-4-live"

    async def _run(self) -> None:
        from .config import connect_direct as connect

        if self._stop.is_set():
            return
        key = get_key("gemini")
        if not key:
            self.agent.emit("error", {"text": "Gemini Live 需要 Gemini API Key"})
            self.active = False
            return
        model = (self.s.live_model or self.DEFAULT_MODEL).removeprefix("models/")
        url = "wss://generativelanguage.googleapis.com/ws/google.ai.generativelanguage.v1beta.GenerativeService.BidiGenerateContent"
        out = self._playback = _AudioOut(24000)
        screen = capture.ScreenStream(max_edge=1024, fps=1.0)
        mic_q: asyncio.Queue[bytes] = asyncio.Queue(maxsize=32)
        loop = asyncio.get_running_loop()
        meter = SystemAudioMeter() if self.s.block_system_audio else None
        base_thr = MIC_THRESHOLDS.get(self.s.mic_sensitivity, MIC_THRESHOLDS["near"])
        gate_hold = [0.0]

        def mic_cb(b: bytes):
            v_rms, v_ratio, _ = analyze_voice_frame(b, 16000)
            self.level = 0.6 * self.level + 0.4 * min(1.0, v_rms * 12)
            sys_peak = meter.peak() if meter is not None else 0.0
            thr = base_thr * (2.2 if (self.s.block_system_audio and sys_peak > 0.015) else 1.0)
            now = time.monotonic()
            if v_rms > thr and v_ratio >= 0.40:
                gate_hold[0] = now + 0.6
            if not self._stop.is_set() and (not out.playing or (v_rms > thr * 1.8 and v_ratio > .55)):
                payload = b if now <= gate_hold[0] else (b"\x00" * len(b))
                loop.call_soon_threadsafe(lambda p=payload: mic_q.put_nowait(p) if not mic_q.full() else None)

        mic = None
        try:
            self.agent.emit("state", {"state": "thinking", "text": f"正在连接 Gemini Live ({model})…"})
            async with connect(url, ssl=ssl.create_default_context(cafile=certifi.where()), additional_headers={"x-goog-api-key":key}, max_size=16 << 20) as ws:
                setup = {
                    "setup": {
                        "model": f"models/{model}",
                        "generationConfig": {"responseModalities": ["AUDIO"]},
                        "systemInstruction": {"parts": [{"text": LIVE_SYSTEM}]},
                        "tools": [{"functionDeclarations": LIVE_TOOLS}],
                    }
                }
                await ws.send(json.dumps(setup))
                await self._handshake(ws, gemini=True)
                if self._stop.is_set():
                    return
                out.start()
                screen.start()
                mic = open_mic_stream(self.s.mic_device, 16000, 100, mic_cb)
                self.agent.emit("state", {"state": "listening", "text": "Gemini Live 已连接，直接说话"})

                async def send_audio():
                    while not self._stop.is_set():
                        try:
                            pcm = await asyncio.wait_for(mic_q.get(), timeout=0.2)
                            if self._stop.is_set():
                                break
                            await ws.send(json.dumps({
                                "realtimeInput": {"mediaChunks": [{"mimeType": "audio/pcm;rate=16000", "data": base64.b64encode(pcm).decode()}]}
                            }))
                        except asyncio.TimeoutError:
                            continue

                async def send_screen():
                    last_t = 0.0
                    while not self._stop.is_set():
                        f = screen.latest(max_age=2.0)
                        if f is not None and f.t > last_t:
                            last_t = f.t
                            await ws.send(json.dumps({
                                "realtimeInput": {"mediaChunks": [{"mimeType": "image/jpeg", "data": base64.b64encode(f.jpeg(70)).decode()}]}
                            }))
                        await asyncio.sleep(1.0)

                batches = asyncio.Queue(maxsize=32)

                async def recv_loop():
                    seen_ids = set()
                    while not self._stop.is_set():
                        try:
                            raw = await asyncio.wait_for(ws.recv(), timeout=0.5)
                        except asyncio.TimeoutError:
                            continue
                        if self._stop.is_set():
                            break
                        ev = json.loads(raw)
                        sc = ev.get("serverContent") or {}
                        cancellation = ev.get("toolCallCancellation")
                        if sc.get("interrupted") or cancellation:
                            if cancellation:
                                seen_ids.update(cancellation.get("ids") or [])
                            self._interrupt("已打断实时对话")
                            continue
                        for part in (sc.get("modelTurn") or {}).get("parts") or []:
                            inline = part.get("inlineData")
                            if inline and "audio/pcm" in inline.get("mimeType", ""):
                                out.push(base64.b64decode(inline["data"]))
                            elif part.get("text"):
                                self.agent.emit("say", {"text": part["text"]})
                        calls = []
                        for fc in (ev.get("toolCall") or {}).get("functionCalls") or []:
                            cid = fc.get("id")
                            if not cid or cid in seen_ids:
                                continue
                            seen_ids.add(cid)
                            calls.append((cid,fc.get("name",""),fc.get("args")))
                        if calls:
                            batches.put_nowait((self._turn, calls))

                tasks = [asyncio.create_task(send_audio()), asyncio.create_task(send_screen()),
                         asyncio.create_task(recv_loop()), asyncio.create_task(self._dispatch(batches, ws, gemini=True))]
                try:
                    await asyncio.gather(*tasks)
                finally:
                    self._turn.set()
                    for t in tasks:
                        t.cancel()
                    await asyncio.gather(*tasks,return_exceptions=True)
        except Exception as e:  # noqa: BLE001
            if not self._stop.is_set():
                self.agent.emit("error", {"text": "Gemini Live 连接失败，请核对实时模型、账号和网络"})
        finally:
            self._turn.set()
            if self.active and self.agent.busy:
                self.agent.cancel('实时连接已结束')
            if mic:
                try:
                    mic.stop()
                    mic.close()
                except Exception:
                    pass
            screen.stop()
            out.stop()
            self._playback = None
            self.active = False
            self.level = 0.0
            self.agent.emit("state", {"state": "idle"})


# ============================================================================
# 3. OpenAI Realtime WebSocket 全双工（实时 24kHz 语音 + 画面 + 工具调用）
# ============================================================================

class OpenAIRealtimeSession(_RealtimeSession):
    DEFAULT_MODEL = "gpt-realtime-2.1"

    async def _run(self) -> None:
        from urllib.parse import urlencode
        from .config import connect_direct as connect

        if self._stop.is_set():
            return
        provider = self.s.provider
        if provider not in ("openai", "openai-cu", "custom", "qwen"):
            self.agent.emit("error", {"text": "请先选择 OpenAI、通义千问或兼容实时接口的自定义服务"})
            self.active = False
            return
        is_qwen = provider == "qwen"
        model = self.s.live_model or ("qwen3.5-omni-plus-realtime" if is_qwen else self.DEFAULT_MODEL)
        try:
            if is_qwen:
                if model.startswith("qwen3.8-"):
                    self.agent.emit("error", {"text":"千问 3.8 需要专属工作空间域名，请使用通用端点支持的实时模型"})
                    self.active = False
                    return
                ws_base = "wss://dashscope.aliyuncs.com/api-ws/v1"
                key = get_key("qwen")
            else:
                base = (self.s.effective_base_url() or "").strip().rstrip("/")
                p = urlsplit(base)
                local = p.hostname in ("127.0.0.1", "localhost", "::1")
                if (not p.hostname or p.username or p.password or p.query or p.fragment
                        or not (p.scheme=="https" or (local and p.scheme=="http"))):
                    raise ValueError("invalid endpoint")
                ws_base = p._replace(scheme="wss" if p.scheme=="https" else "ws").geturl()
                key = get_key(provider, base)
        except ValueError:
            self.agent.emit("error", {"text":"请核对当前实时服务的 API 地址"})
            self.active = False
            return
        if not key:
            self.agent.emit("error", {"text": "请为当前服务地址设置独立的实时 API Key"})
            self.active = False
            return
        url = ws_base + "/realtime?" + urlencode({"model": model})
        out = self._playback = _AudioOut(24000)
        screen = capture.ScreenStream(max_edge=896, fps=1.5)
        mic_q: asyncio.Queue[bytes] = asyncio.Queue(maxsize=32)
        loop = asyncio.get_running_loop()
        meter = SystemAudioMeter() if self.s.block_system_audio else None
        base_thr = MIC_THRESHOLDS.get(self.s.mic_sensitivity, MIC_THRESHOLDS["near"])
        gate_hold = [0.0]

        def mic_cb(b: bytes):
            v_rms, v_ratio, _ = analyze_voice_frame(b, 16000 if is_qwen else 24000)
            self.level = 0.6 * self.level + 0.4 * min(1.0, v_rms * 12)
            sys_peak = meter.peak() if meter is not None else 0.0
            thr = base_thr * (2.2 if (self.s.block_system_audio and sys_peak > 0.015) else 1.0)
            now = time.monotonic()
            if v_rms > thr and v_ratio >= 0.40:
                gate_hold[0] = now + 0.6
            if not self._stop.is_set() and (not out.playing or (v_rms > thr * 1.8 and v_ratio > .55)):
                payload = b if now <= gate_hold[0] else (b"\x00" * len(b))
                loop.call_soon_threadsafe(lambda p=payload: mic_q.put_nowait(p) if not mic_q.full() else None)

        mic = None
        try:
            self.agent.emit("state", {"state": "thinking", "text": f"正在连接 Realtime 全双工 ({model})…"})
            ssl_ctx = ssl.create_default_context(cafile=certifi.where()) if url.startswith("wss://") else None
            async with connect(url, ssl=ssl_ctx,
                               additional_headers={"Authorization": f"Bearer {key}"},
                               max_size=16 << 20) as ws:
                tools = [{"type":"function", **t} for t in LIVE_TOOLS]
                detection = {"type":"server_vad", "silence_duration_ms":220,"prefix_padding_ms":180}
                session = {"instructions": LIVE_SYSTEM, "tools":tools}
                if is_qwen:
                    session.update(modalities=["audio","text"],input_audio_format="pcm16",
                                   output_audio_format="pcm16",turn_detection=detection)
                else:
                    pcm = {"type":"audio/pcm","rate":24000}
                    session.update(type="realtime",output_modalities=["audio"],audio={
                        "input":{"format":pcm, "turn_detection":{**detection, "create_response":True,
                                                                  "interrupt_response":True}},
                        "output":{"format":pcm}})
                await ws.send(json.dumps({"type":"session.update","session":session}))
                await self._handshake(ws)
                if self._stop.is_set():
                    return
                out.start()
                screen.start()
                mic = open_mic_stream(self.s.mic_device, 16000 if is_qwen else 24000, 100, mic_cb)
                self.agent.emit("state", {"state": "listening", "text": "OpenAI Realtime 已连接，直接说话"})

                turn_has_audio = [False]

                async def send_audio():
                    while not self._stop.is_set():
                        try:
                            pcm = await asyncio.wait_for(mic_q.get(), timeout=0.2)
                            if self._stop.is_set():
                                break
                            await ws.send(json.dumps({"type": "input_audio_buffer.append", "audio": base64.b64encode(pcm).decode()}))
                            turn_has_audio[0] = True
                        except asyncio.TimeoutError:
                            continue

                async def send_screen():
                    last_t = 0.0
                    while not self._stop.is_set():
                        if is_qwen and (not turn_has_audio[0] or out.playing):
                            await asyncio.sleep(0.25)
                            continue
                        f = screen.latest(max_age=3.0)
                        if f is not None and f.t > last_t:
                            last_t = f.t
                            jpg = f.jpeg(60)
                            if is_qwen and len(jpg) > 180_000:
                                jpg = f.jpeg(42)
                            b64 = base64.b64encode(jpg).decode()
                            if is_qwen:
                                if not turn_has_audio[0] or out.playing:
                                    continue
                                await ws.send(json.dumps({
                                    "type": "input_image_buffer.append",
                                    "image": b64,
                                }))
                            else:
                                await ws.send(json.dumps({
                                    "type": "conversation.item.create",
                                    "item": {
                                        "type": "message", "role": "user",
                                        "content": [{"type": "input_image", "image_url": "data:image/jpeg;base64," + b64}],
                                    },
                                }))
                        await asyncio.sleep(1.0 if is_qwen else 0.75)

                batches = asyncio.Queue(maxsize=32)

                async def recv_loop():
                    waiting = {}
                    seen_ids = set()
                    retired = set()
                    speaking = False
                    while not self._stop.is_set():
                        try:
                            raw = await asyncio.wait_for(ws.recv(), timeout=0.5)
                        except asyncio.TimeoutError:
                            continue
                        if self._stop.is_set():
                            break
                        ev = json.loads(raw)
                        kind = ev.get("type", "")
                        response = ev.get("response") or {}
                        rid = ev.get("response_id") or response.get("id") or ""
                        if kind == "input_audio_buffer.speech_started":
                            speaking = True
                            retired.update(waiting)
                            waiting.clear()
                            self._interrupt("已收到新的语音，停止上一轮操作")
                            turn_has_audio[0] = False
                        elif kind in ("input_audio_buffer.committed", "input_audio_buffer.speech_stopped",
                                      "input_audio_buffer.cleared"):
                            speaking = False
                            turn_has_audio[0] = False
                        elif kind == "response.created":
                            turn_has_audio[0] = False
                            if speaking:
                                retired.add(rid)
                            elif rid and rid not in retired:
                                waiting.setdefault(rid, [])
                        elif kind in ("response.audio.delta", "response.output_audio.delta") and ev.get("delta"):
                            if not speaking and rid not in retired and (not rid or rid in waiting):
                                out.push(base64.b64decode(ev["delta"]))
                        elif kind == "response.function_call_arguments.done":
                            cid = ev.get("call_id") or ev.get("item_id")
                            if not cid or cid in seen_ids:
                                continue
                            seen_ids.add(cid)
                            if speaking or rid in retired or rid not in waiting:
                                continue
                            try:
                                args = json.loads(ev.get("arguments") or "{}")
                            except (ValueError, TypeError):
                                args = None
                            # Buffer only the intent. A cancelled or incomplete response
                            # can still contain arguments.done, even after speech_started.
                            waiting.setdefault(rid, []).append((cid, ev.get("name",""), args))
                        elif kind == "response.done":
                            calls = waiting.pop(rid, [])
                            retired.add(rid)
                            if not speaking and calls and response.get("status") == "completed":
                                batches.put_nowait((self._turn, calls))
                        elif kind == "error":
                            err = ev.get("error") or {}
                            code = err.get("code") if isinstance(err, dict) else ""
                            if code in ("model_not_found", "invalid_model"):
                                raise RuntimeError("实时模型不可用，请在设置中核对模型名和账号权限")
                            raise RuntimeError("实时服务拒绝请求，请核对模型和连接设置")

                tasks = [asyncio.create_task(send_audio()), asyncio.create_task(send_screen()),
                         asyncio.create_task(recv_loop()), asyncio.create_task(self._dispatch(batches, ws))]
                try:
                    await asyncio.gather(*tasks)
                finally:
                    self._turn.set()
                    for t in tasks:
                        t.cancel()
                    await asyncio.gather(*tasks,return_exceptions=True)
        except Exception as e:  # noqa: BLE001
            if not self._stop.is_set():
                reason = "实时模型不可用，请核对模型名和账号权限" if "实时模型不可用" in str(e) else "实时服务连接失败，请核对模型、账号和网络"
                self.agent.emit("error", {"text":reason})
        finally:
            self._turn.set()
            if self.active and self.agent.busy:
                self.agent.cancel('实时连接已结束')
            if mic:
                try:
                    mic.stop()
                    mic.close()
                except Exception:
                    pass
            screen.stop()
            out.stop()
            self._playback = None
            self.active = False
            self.level = 0.0
            self.agent.emit("state", {"state": "idle"})


def make_live(settings: Settings, agent: Agent, on_transcript: Callable[[str], None], speaker: Speaker | None = None):
    if settings.live_backend == "gemini-live":
        return GeminiLiveSession(settings, agent)
    if settings.live_backend == "openai-realtime":
        return OpenAIRealtimeSession(settings, agent)
    return VADLiveSession(settings, agent, on_transcript, speaker=speaker)

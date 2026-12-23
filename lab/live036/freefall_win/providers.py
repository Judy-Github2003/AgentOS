"""模型提供方：三种协议覆盖几乎所有模型，全部流式、零 SDK。

- openai    : Chat Completions（OpenAI、Meta Muse、OpenRouter、通义、豆包、Ollama、LM Studio、任意兼容服务）
- anthropic : Messages API
- gemini    : Gemini streamGenerateContent (SSE)
共用长连接（keep-alive）；按住说话时会预热 TLS 连接，模型首字更快。
"""
from __future__ import annotations

import base64
import json
import re
import threading
from dataclasses import dataclass, field
from typing import Iterator

import httpx

from .config import Settings, checked_base, get_key, model_segment


class ProviderError(RuntimeError):
    pass


@dataclass
class Msg:
    role: str                    # user | assistant
    text: str
    images: list[bytes] = field(default_factory=list)  # JPEG
    image_detail: str = "high"   # high | low | auto


_clients: dict[str, httpx.Client] = {}
_clients_lock = threading.Lock()


def client_for(base: str) -> httpx.Client:
    host = re.match(r"^(https?://[^/]+)", base)
    k = host.group(1) if host else base
    with _clients_lock:
        c = _clients.get(k)
        if c is None:
            local = bool(re.match(r"^https?://(127\.0\.0\.1|localhost|\[::1\])(?::\d+)?$", k, re.I))
            c = httpx.Client(follow_redirects=False, timeout=httpx.Timeout(90.0, connect=10.0),
                             trust_env=not local,  # 本机代理/Ollama 不走系统 HTTP 代理，防止被劫持或超时
                             limits=httpx.Limits(max_keepalive_connections=8, keepalive_expiry=120))
            _clients[k] = c
        return c


def _scrub(text: str, key: str) -> str:
    if key:
        text = text.replace(key, "***")
    return re.sub(r"(sk-|AIza)[A-Za-z0-9_\-]{8,}", r"\1***", text)[:400]


def _b64(b: bytes) -> str:
    return base64.b64encode(b).decode("ascii")


class Provider:
    name = "provider"

    def __init__(self, settings: Settings):
        self.s = settings
        self.model = settings.effective_model()
        base = settings.effective_base_url()
        self.base = checked_base(base) if base else ""
        if not self.base or not settings.preset.needs_key:
            self.key = ""
        elif self.base == settings.preset.base_url:
            self.key = get_key(settings.provider)
        else:
            self.key = get_key(settings.provider, self.base)
        self.name = f"{settings.provider}:{self.model}"
        self.dropped: set[str] = set()   # 服务端拒绝过的可选参数，下次不再发送

    def warmup(self) -> None:
        if not self.base or (self.s.preset.needs_key and not self.key):
            return
        try:
            client_for(self.base).head(self.base, timeout=3)
        except Exception:
            pass

    def stream(self, system: str, messages: list[Msg], stop: threading.Event) -> Iterator[str]:
        raise NotImplementedError

    # 通用：带可选参数自动降级的 SSE 请求
    def _sse(self, url: str, headers: dict, body: dict, optional: list[str], stop: threading.Event) -> Iterator[dict]:
        if not self.base or not url.startswith(self.base + "/"):
            raise ProviderError("模型接口与当前配置不匹配")
        for _attempt in range(4):
            if stop.is_set():
                return
            b = {k: v for k, v in body.items() if k not in self.dropped}
            with client_for(url).stream("POST", url, headers=headers, json=b) as r:
                if 300 <= r.status_code < 400:
                    raise ProviderError("模型接口返回重定向，请直接填写最终接口地址")
                if r.status_code >= 400:
                    err = r.read().decode("utf-8", "ignore")
                    bad = next((p for p in optional if p not in self.dropped and p.split(".")[0] in err), None)
                    if r.status_code == 400 and bad:
                        self.dropped.add(bad)
                        continue
                    raise ProviderError(f"{self.name} HTTP {r.status_code}: {_scrub(err, self.key)}")
                for line in r.iter_lines():
                    if stop.is_set():
                        return
                    if not line.startswith("data:"):
                        continue
                    data = line[5:].strip()
                    if data == "[DONE]":
                        return
                    try:
                        yield json.loads(data)
                    except ValueError:
                        continue
                return
        raise ProviderError(f"{self.name}: 请求参数被反复拒绝")


class OpenAIChat(Provider):
    def stream(self, system, messages, stop):
        if not self.key and self.s.preset.needs_key:
            raise ProviderError(f"没有 {self.s.preset.label} 的 API Key，请在设置里填写")
        msgs = [{"role": "system", "content": system}]
        for m in messages:
            if m.images and m.role == "user":
                parts = [{"type": "text", "text": m.text}]
                detail = m.image_detail or "high"
                parts += [{"type": "image_url", "image_url": {"url": "data:image/jpeg;base64," + _b64(i), "detail": detail}}
                          for i in m.images]
                msgs.append({"role": "user", "content": parts})
            else:
                msgs.append({"role": m.role, "content": m.text})
        body = {"model": self.model, "messages": msgs, "stream": True}
        optional = []
        if self.s.provider == "openai":
            body["max_completion_tokens"] = 700
            body["reasoning_effort"] = "low"
            optional = ["reasoning_effort", "max_completion_tokens"]
        else:
            body["max_tokens"] = 650
            body["temperature"] = self.s.temperature
            optional = ["temperature", "max_tokens"]
        headers = {"content-type": "application/json"}
        if self.key:
            headers["authorization"] = f"Bearer {self.key}"
            if self.s.provider in ("custom", "lmstudio", "ollama"):
                headers["x-api-key"] = self.key  # 不少自建代理只认 x-api-key / api-key
                headers["api-key"] = self.key
        if self.s.provider == "openrouter":
            headers["X-Title"] = "AgentOS Live"
        for ev in self._sse(f"{self.base}/chat/completions", headers, body, optional, stop):
            if ev.get("error"):
                raise ProviderError(f"{self.name}: {_scrub(json.dumps(ev['error'], ensure_ascii=False), self.key)}")
            for ch in ev.get("choices") or []:
                t = (ch.get("delta") or {}).get("content")
                if t:
                    yield t


class Anthropic(Provider):
    def stream(self, system, messages, stop):
        if not self.key:
            raise ProviderError("没有 Anthropic 的 API Key，请在设置里填写")
        msgs = []
        for m in messages:
            if m.images and m.role == "user":
                parts = [{"type": "image", "source": {"type": "base64", "media_type": "image/jpeg", "data": _b64(i)}}
                         for i in m.images]
                parts.append({"type": "text", "text": m.text})
                msgs.append({"role": "user", "content": parts})
            else:
                msgs.append({"role": m.role, "content": m.text})
        body = {"model": self.model, "system": system, "messages": msgs, "max_tokens": 1200, "stream": True,
                "temperature": self.s.temperature}
        headers = {"x-api-key": self.key, "anthropic-version": "2023-06-01", "content-type": "application/json"}
        for ev in self._sse(f"{self.base}/messages", headers, body, ["temperature"], stop):
            if ev.get("type") == "error":
                raise ProviderError(f"{self.name}: {_scrub(json.dumps(ev.get('error'), ensure_ascii=False), self.key)}")
            if ev.get("type") == "content_block_delta":
                t = (ev.get("delta") or {}).get("text")
                if t:
                    yield t


class Gemini(Provider):
    def stream(self, system, messages, stop):
        if not self.key:
            raise ProviderError("没有 Gemini 的 API Key，请在设置里填写")
        contents = []
        for m in messages:
            parts = [{"inline_data": {"mime_type": "image/jpeg", "data": _b64(i)}} for i in m.images]
            parts.append({"text": m.text})
            contents.append({"role": "model" if m.role == "assistant" else "user", "parts": parts})
        gen = {"temperature": self.s.temperature, "maxOutputTokens": 1200}
        body = {"systemInstruction": {"parts": [{"text": system}]}, "contents": contents, "generationConfig": gen}
        if "flash" in self.model and "thinkingConfig" not in self.dropped:
            gen["thinkingConfig"] = {"thinkingBudget": 0}
        headers = {"x-goog-api-key": self.key, "content-type": "application/json"}
        url = f"{self.base}/models/{model_segment(self.model)}:streamGenerateContent?alt=sse"
        for _attempt in range(2):
            try:
                for ev in self._sse(url, headers, body, [], stop):
                    if ev.get("error"):
                        raise ProviderError(f"{self.name}: {_scrub(json.dumps(ev['error'], ensure_ascii=False), self.key)}")
                    for cand in ev.get("candidates") or []:
                        for part in (cand.get("content") or {}).get("parts") or []:
                            if part.get("text") and not part.get("thought"):
                                yield part["text"]
                return
            except ProviderError as e:
                if "thinking" in str(e).lower() and "thinkingConfig" in gen:
                    gen.pop("thinkingConfig")
                    self.dropped.add("thinkingConfig")
                    continue
                raise


class LocalCommands(Provider):
    """Local shortcuts run before the model path. There is no network fallback."""

    def stream(self, system, messages, stop):
        raise ProviderError("本机快捷指令无法处理这项任务，请在设置中连接视觉模型。")


class Demo(LocalCommands):
    """Compatibility type for the upstream imports. No scripted actions."""


def make_provider(settings: Settings) -> Provider:
    fmt = settings.effective_format()
    if fmt == "local":
        return LocalCommands(settings)
    if not settings.effective_base_url():
        raise ProviderError("请先设置模型接口地址")
    if fmt == "gemini-cu":
        from .computer_use import GeminiComputerUse
        return GeminiComputerUse(settings)
    if fmt == "openai-cu":
        from .computer_use import OpenAIComputerUse
        return OpenAIComputerUse(settings)
    if fmt == "anthropic-cu":
        from .computer_use import AnthropicComputerUse
        return AnthropicComputerUse(settings)
    if fmt == "anthropic":
        return Anthropic(settings)
    if fmt == "gemini":
        return Gemini(settings)
    return OpenAIChat(settings)


def lines_from(chunks: Iterator[str], on_first_token=None) -> Iterator[str]:
    """把流式文本切成完整的行：每写完一行就立刻交出去执行；首字符到达即触发回调。"""
    buf = ""
    fired = False
    for c in chunks:
        if not fired and c and on_first_token is not None:
            fired = True
            try:
                on_first_token()
            except Exception:
                pass
        buf += c
        while "\n" in buf:
            line, buf = buf.split("\n", 1)
            if line.strip():
                yield line
    if buf.strip():
        yield buf

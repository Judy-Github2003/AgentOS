"""AgentOS Live 用户设置。服务凭据保存在 Windows 凭据管理器，按服务和地址独立查找。"""
from __future__ import annotations

from contextlib import contextmanager
from contextvars import ContextVar
import hashlib
import json
import tempfile
from urllib.parse import unquote, urlsplit, urlunsplit
import os
from dataclasses import asdict, dataclass, field, fields
from pathlib import Path


def data_dir() -> Path:
    d = Path(os.environ.get("AGENTOS_LIVE_HOME") or Path(os.environ.get("LOCALAPPDATA") or Path.home()) / "AgentOS-Live")
    d.mkdir(parents=True, exist_ok=True)
    return d


@dataclass(frozen=True)
class Preset:
    id: str
    label: str
    format: str            # openai | anthropic | gemini | local
    base_url: str
    model: str
    models: tuple[str, ...] = ()
    space: str = "pixels"  # 模型习惯的坐标系：pixels | norm1000
    needs_key: bool = True


PRESETS: dict[str, Preset] = {p.id: p for p in [
    Preset("local", "本机快捷指令", "local", "", "", needs_key=False),
    Preset("openai", "OpenAI", "openai", "https://api.openai.com/v1", "gpt-6-luna",
           ("gpt-6-luna", "gpt-6", "gpt-5.5", "gpt-5.4-mini")),
    Preset("openai-cu", "OpenAI Computer Use", "openai-cu", "https://api.openai.com/v1", "computer-use-preview",
           ("computer-use-preview", "gpt-6-luna", "gpt-5.5")),
    Preset("muse", "Meta Muse", "openai", "https://api.meta.ai/v1", "muse-spark-1.3",
           ("muse-spark-1.3", "muse-spark-1.2", "muse-spark-1.1")),
    Preset("gemini", "Google Gemini", "gemini", "https://generativelanguage.googleapis.com/v1beta",
           "gemini-3.5-flash", ("gemini-3.5-flash", "gemini-3.5-flash-lite", "gemini-3.5-pro", "gemini-3.1-flash-lite"), space="norm1000"),
    Preset("gemini-cu", "Gemini Computer Use", "gemini-cu", "https://generativelanguage.googleapis.com/v1beta",
           "gemini-4-neon", ("gemini-4-neon", "gemini-2.5-computer-use-preview-10-2025"), space="pixels"),
    Preset("anthropic", "Anthropic Claude", "anthropic", "https://api.anthropic.com/v1", "claude-haiku-5.5",
           ("claude-haiku-5.5", "claude-sonnet-5", "claude-opus-5")),
    Preset("anthropic-cu", "Anthropic Computer Use", "anthropic-cu", "https://api.anthropic.com/v1", "claude-sonnet-5",
           ("claude-sonnet-5", "claude-opus-5", "claude-sonnet-4-5-20250929")),
    Preset("openrouter", "OpenRouter", "openai", "https://openrouter.ai/api/v1", "anthropic/claude-haiku-5.5",
           ("anthropic/claude-haiku-5.5", "google/gemini-3.5-flash", "openai/gpt-6-luna",
                                     "meta/muse-spark-1.3", "qwen/qwen3-vl-plus")),
    Preset("qwen", "通义千问 (DashScope)", "openai", "https://dashscope.aliyuncs.com/compatible-mode/v1",
           "qwen3-vl-plus", ("qwen3-vl-plus", "qwen3-vl-flash", "qwen-vl-max-latest")),
    Preset("doubao", "豆包 (火山方舟)", "openai", "https://ark.cn-beijing.volces.com/api/v3",
           "doubao-seed-1-6-vision-250815", ("doubao-seed-1-6-vision-250815",)),
    Preset("ollama", "Ollama (本地)", "openai", "http://localhost:11434/v1", "qwen2.5vl:7b",
           ("qwen2.5vl:7b", "gemma3:12b", "llama3.2-vision"), needs_key=False),
    Preset("lmstudio", "LM Studio (本地)", "openai", "http://localhost:1234/v1", "local-model", needs_key=False),
    Preset("custom", "自定义 API", "openai", "", ""),
]}

LIVE_CHOICES = {
    "vad": "免热键持续聆听（兼容任意模型，含 Muse / 自定义 API）",
    "gemini-live": "Gemini Live 实时语音+看屏（WebSocket 全双工）",
    "openai-realtime": "OpenAI Realtime 实时语音+看屏（WebSocket）",
}

STT_CHOICES = {
    "auto": "自动跟随 OpenAI 或 Gemini",
    "openai": "OpenAI 转写 (gpt-4o-mini-transcribe)",
    "gemini": "Gemini 转写",
    "groq": "Groq Whisper",
    "custom": "自定义 OpenAI 兼容转写",
}

MODES = {
    "dry-run": "演练：只规划和显示，不点击",
    "background": "后台：优先无障碍操作，指针归位",
    "drive": "驾驶：真鼠标真键盘",
    "guide": "引导：只讲解和指示，不操作",
}


@dataclass
class Settings:
    provider: str = "local"
    model: str = ""
    base_url: str = ""
    api_format: str = ""            # 留空 = 预设的格式（自定义时可选 openai/anthropic/gemini）
    coord_space: str = "auto"       # auto | pixels | norm1000
    temperature: float = 0.2
    mode: str = "guide"
    confirmations: bool = True
    full_access: bool = False       # 允许完全访问：跳过所有高风险确认和命令拦截（请仅对可信任务开启）
    input_mode: str = "append"      # append(输入框有内容时默认追加) | replace(清空后放入内容)
    max_turns: int = 25
    long_task_mode: str = "auto"    # auto | always | never
    max_turns_long: int = 120       # 长任务轮次上限
    verify_done: bool = True        # 长任务 done 前是否过独立验证门
    ask_enabled: bool = True        # 是否允许模型向用户提问（关闭则退回 say+blocked）
    task_budget_minutes: int = 30   # 长任务墙钟预算（分钟），超限暂停并汇报部分进度
    image_max: int = 1280
    use_elements: bool = True
    som_overlay: bool = True        # Set-of-Mark：在发给模型的截图副本上画 #N 编号，大幅提升点击准确率
    intent_planning: bool = True    # 执行前先用 AI 理解用户口语并拆解步骤
    verify_actions: bool = True     # 动作发出后核对屏幕变化
    workflow_memory: bool = False    # 自动记忆成功的操作路径，同类任务越用越快
    grounder_url: str = ""          # 独立 Grounding 模型地址（OpenAI 兼容 http:// 或 Dexter ws://；留空=复用主模型两阶段精修）
    grounder_model: str = ""        # 独立 Grounding 模型名（如 UI-TARS-1.5-7B / qwen2.5vl:7b / gemini-3.5-flash-lite）
    grounder_refine: bool = True    # 启用局部 2x 高清放大二次精修坐标
    privacy_apps: str = "1password,keepass,bitwarden"  # 隐私遮罩应用（逗号分隔，截屏前自动涂黑）
    private_app: str = ""           # 单应用 Private 白名单（非空时仅允许查看与操作该应用，不写历史且拒绝跨应用 MCP）
    user_takeover: bool = True      # 驾驶/演练模式下，你一动鼠标键盘就停
    live_backend: str = "vad"       # vad | gemini-live | openai-realtime
    live_model: str = ""            # 留空用默认（gemini-4-live / gpt-realtime-2.1）
    stt: str = "auto"
    stt_model: str = ""
    stt_base_url: str = ""
    mic_device: str = ""            # 留空=自动选择真实物理麦克风（自动排除虚拟回环）
    mic_sensitivity: str = "near"   # very_near(超近场) | near(近场推荐) | normal(标准)
    block_system_audio: bool = True # 电脑播放音频时自动屏蔽外放串音
    aec_enabled: bool = True        # 启用 WASAPI 环回自适应声学回声消除 (NLMS AEC)
    language: str = "zh"            # 语音识别语言提示
    tts: bool = True
    tts_voice: str = ""
    ptt_hotkey: str = "ctrl+win"    # 按住说话
    bar_hotkey: str = "ctrl+shift+space"  # 打开输入框
    disclosure_accepted: bool = False
    onboarding_seen: bool = False   # 是否已看过首次使用引导教程
    system_role: str = "你是我的 Windows 桌面助手，优先理解我的目标并稳妥完成任务。"
    action_rules: str = ("优先在本地已打开的应用中完成任务；确实找不到或无法完成时再使用网页。"
                        "优先通过点击可见界面操作，不要优先用命令启动应用；仅在界面入口不可用时使用 open。")
    extra: dict = field(default_factory=dict)

    # ------------------------------------------------
    @property
    def preset(self) -> Preset:
        return PRESETS.get(self.provider, PRESETS["local"])

    def effective_model(self) -> str:
        return self.model.strip() or self.preset.model

    def effective_base_url(self) -> str:
        if self.preset.id == "local":
            return ""
        return (self.base_url.strip() or self.preset.base_url).rstrip("/")

    def effective_format(self) -> str:
        return "local" if self.preset.id == "local" else self.api_format or self.preset.format

    def effective_space(self) -> str:
        if self.coord_space in ("pixels", "norm1000"):
            return self.coord_space
        fmt = self.effective_format()
        if fmt in ("gemini-cu", "openai-cu", "anthropic-cu"):
            return "pixels"  # 原生 Computer Use 适配器内部已把动作转成截图像素坐标
        if fmt == "gemini" or "gemini" in self.effective_model().lower():
            return "norm1000"
        if "qwen" in self.effective_model().lower() and "vl" in self.effective_model().lower():
            return "norm1000" if "qwen3" in self.effective_model().lower() else "pixels"
        return self.preset.space

    # ------------------------------------------------
    @classmethod
    def load(cls) -> "Settings":
        f = data_dir() / "settings.json"
        s = cls()
        if f.exists():
            try:
                raw = json.loads(f.read_text("utf-8"))
                names = {x.name for x in fields(cls)}
                for k, v in raw.items():
                    if k in names:
                        setattr(s, k, v)
            except Exception:
                pass
        if s.provider not in PRESETS:
            s.provider = "local"
        if s.mode not in MODES:
            s.mode = "guide"
        if s.stt not in STT_CHOICES:
            s.stt = "auto"
        if s.live_backend not in LIVE_CHOICES:
            s.live_backend = "vad"
        return s

    def save(self) -> None:
        f = data_dir() / "settings.json"
        if self.provider not in PRESETS:
            raise ValueError("请重新选择模型提供方")
        for base in (self.base_url, self.stt_base_url):
            if base:
                checked_base(base)
        if self.grounder_url:
            checked_base(self.grounder_url, websocket=True)
        tmp = tempfile.NamedTemporaryFile("w", encoding="utf-8", dir=f.parent, delete=False)
        try:
            with tmp:
                json.dump(asdict(self), tmp, ensure_ascii=False, indent=2)
            os.replace(tmp.name, f)
        finally:
            Path(tmp.name).unlink(missing_ok=True)


# ---------------------------------------------------------------- API Key：凭据管理器（ctypes 直调 advapi32）

_ADDITIONAL_SERVICES = {"custom_stt": "", "groq": "https://api.groq.com/openai/v1", "grounder": ""}
_TEST_KEY: ContextVar[tuple[str, str] | None] = ContextVar("temporary_key", default=None)


def checked_base(base: str, *, websocket: bool = False) -> str:
    """Require a clean API base. Keys belong only in the credential field."""
    base = base.strip()
    urls = ("https", "http", "wss", "ws") if websocket else ("https", "http")
    try:
        u = urlsplit(base)
        port = u.port
        name = u.hostname or ""
    except ValueError:
        raise ValueError("请检查接口地址和端口") from None
    if (u.scheme not in urls or not name or "@" in u.netloc or port == 0
            or any(c in base for c in ("?", "#", "\\"))
            or any(c.isspace() or ord(c) < 32 for c in base)
            or any(p in (".", "..") for p in unquote(u.path).split("/"))):
        raise ValueError("请填写完整接口地址，不要在地址中放入密钥、账号或查询参数")
    return urlunsplit((u.scheme, u.netloc.lower(), u.path.rstrip("/"), "", ""))


def connect_direct(*args, **kwargs):
    """Use the configured WebSocket endpoint without forwarding headers on redirects."""
    from websockets.asyncio.client import connect

    class DirectConnection(connect):
        def process_redirect(self, exc):
            return exc

    return DirectConnection(*args, **kwargs)


def model_segment(name: str) -> str:
    from urllib.parse import quote
    if not name or name in (".", ".."):
        raise ValueError("请填写模型名称")
    return quote(name, safe="")


def _target(provider: str, endpoint: str | None = None) -> str:
    preset = PRESETS.get(provider)
    if provider == "local" or (preset is None and provider not in _ADDITIONAL_SERVICES):
        return ""
    if endpoint is None:
        endpoint = preset.base_url if preset else _ADDITIONAL_SERVICES[provider]
    if not endpoint:
        return ""
    base = checked_base(endpoint, websocket=provider == "grounder")
    digest = hashlib.sha256(base.encode()).hexdigest()
    return f"AgentOS-Live/{provider}/{digest}"


@contextmanager
def test_credential(provider: str, endpoint: str | None, key: str):
    """Pass an unsaved key to one connection test in the current thread only."""
    target = _target(provider, endpoint)
    token = _TEST_KEY.set((target, clean_key(key)) if key and target else None)
    try:
        yield
    finally:
        _TEST_KEY.reset(token)


def _advapi():
    import ctypes
    from ctypes import wintypes

    class CREDENTIAL(ctypes.Structure):
        _fields_ = [("Flags", wintypes.DWORD), ("Type", wintypes.DWORD), ("TargetName", wintypes.LPWSTR),
                    ("Comment", wintypes.LPWSTR), ("LastWritten", wintypes.FILETIME),
                    ("CredentialBlobSize", wintypes.DWORD), ("CredentialBlob", ctypes.POINTER(ctypes.c_ubyte)),
                    ("Persist", wintypes.DWORD), ("AttributeCount", wintypes.DWORD), ("Attributes", ctypes.c_void_p),
                    ("TargetAlias", wintypes.LPWSTR), ("UserName", wintypes.LPWSTR)]

    adv = ctypes.WinDLL("advapi32", use_last_error=True)
    return ctypes, CREDENTIAL, adv


def set_key(provider: str, key: str, endpoint: str | None = None) -> None:
    target = _target(provider, endpoint)
    if not target:
        raise ValueError("请先选择提供方并填写其接口地址")
    key = clean_key(key)
    ctypes, CREDENTIAL, adv = _advapi()
    if not key:
        adv.CredDeleteW(target, 1, 0)
        return
    blob = key.encode("utf-16-le")
    buf = (ctypes.c_ubyte * len(blob)).from_buffer_copy(blob)
    c = CREDENTIAL()
    c.Type = 1  # CRED_TYPE_GENERIC
    c.TargetName = target
    c.UserName = provider
    c.CredentialBlobSize = len(blob)
    c.CredentialBlob = ctypes.cast(buf, ctypes.POINTER(ctypes.c_ubyte))
    c.Persist = 2  # CRED_PERSIST_LOCAL_MACHINE
    if not adv.CredWriteW(ctypes.byref(c), 0):
        raise OSError(ctypes.get_last_error(), "CredWrite 失败")


def _read_cred(target: str) -> str:
    try:
        ctypes, CREDENTIAL, adv = _advapi()
        p = ctypes.POINTER(CREDENTIAL)()
        if not adv.CredReadW(target, 1, 0, ctypes.byref(p)):
            return ""
        try:
            c = p.contents
            return bytes(c.CredentialBlob[:c.CredentialBlobSize]).decode("utf-16-le")
        finally:
            adv.CredFree(p)
    except Exception:
        return ""


def get_key(provider: str, endpoint: str | None = None) -> str:
    target = _target(provider, endpoint)
    if not target:
        return ""
    temporary = _TEST_KEY.get()
    if temporary and temporary[0] == target:
        return temporary[1]
    return clean_key(_read_cred(target))


def has_key(provider: str, endpoint: str | None = None) -> bool:
    return bool(get_key(provider, endpoint))


def clean_key(key: str) -> str:
    """粘贴的 Key 常带空格、换行、引号、零宽字符或 'Bearer ' 前缀，统一清掉。"""
    import re
    k = re.sub(r"[\s\u200b-\u200f\u2060\ufeff]+", "", key or "")
    k = k.strip("\"'“”‘’`")
    if k.lower().startswith("bearer"):
        k = k[6:]
    return k


def mask_key(key: str) -> str:
    if not key:
        return ""
    return "已保存"


def redact_secrets(text: str) -> str:
    """日志脱敏：掩码 sk-/gho_/AIza/Bearer/api_key= 等密钥形态，防止凭据落盘泄露。"""
    import re
    s = str(text or "")
    s = re.sub(r"(?i)(bearer\s+)[A-Za-z0-9\-_.~+/=]{12,}", r"\1***", s)
    s = re.sub(r"\b(sk-|gho_|ghp_|AIza|xox[baprs]-)[A-Za-z0-9\-_]{10,}", r"\1***", s)
    s = re.sub(r"(?i)(api[_-]?key\s*[:=]\s*[\"']?)[^\s\"',;}{]{8,}", r"\1***", s)
    return s

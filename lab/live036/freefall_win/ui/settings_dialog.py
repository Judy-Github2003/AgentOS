"""设置窗口：模型 / 语音 / 行为 / 隐私。API Key 存入 Windows 凭据管理器。"""
from __future__ import annotations

import threading

from PySide6.QtCore import Qt, QTimer, Signal, Slot
from PySide6.QtWidgets import (QCheckBox, QComboBox, QDialog, QDialogButtonBox, QFormLayout, QHBoxLayout, QLabel,
                               QLineEdit, QScrollArea, QProgressBar, QPushButton, QSpinBox, QTabWidget, QVBoxLayout, QWidget, QPlainTextEdit)

from .. import config
from ..config import LIVE_CHOICES, MODES, PRESETS, STT_CHOICES, Settings
from ..executor import installed_apps
from .theme import eye_icon as app_icon_eye

DISCLOSURE = (
    "<b>本机快捷指令</b><br>文字指令在电脑上处理。选择其他模型后，复杂任务会将当前界面截图、控件文字和你的指令发送至所选服务。"
    "<br><br><b>语音</b><br>按住说话和免按键聆听会把语音片段发给识别服务。开启实时语音时，屏幕画面和麦克风音频将持续发送给所选实时服务。"
    "<br><br><b>存储</b><br>密钥按服务和接口地址保存到 Windows 凭据管理器，名称以 AgentOS-Live 开头。测试不会保存输入的密钥。"
    "<br>设置与任务记录保存在本机。请避免在输入内容和操作记录中保留机密信息。"
)


class SettingsDialog(QDialog):
    saved = Signal(object)

    def __init__(self, settings: Settings, parent=None):
        super().__init__(parent)
        self.setWindowTitle("AgentOS Live 设置")
        self.setMinimumWidth(550)
        self.resize(616, 602)
        self.s = settings
        tabs = QTabWidget()
        self._tabs = tabs
        def page(title):
            body = QWidget(objectName="SettingsPage")
            area = QScrollArea()
            area.setWidgetResizable(True)
            area.setFrameShape(QScrollArea.NoFrame)
            area.setWidget(body)
            tabs.addTab(area, title)
            return body

        def hint(text):
            label = QLabel(text, objectName="Muted")
            label.setWordWrap(True)
            label.setTextFormat(Qt.PlainText)
            return label

        # ---------------- 模型
        pm = page("模型")
        f = self._model_form = QFormLayout(pm)
        f.setVerticalSpacing(12)
        self.provider = QComboBox()
        for p in PRESETS.values():
            self.provider.addItem(p.label, p.id)
        self.model = QComboBox(editable=True)
        self.key = QLineEdit(echoMode=QLineEdit.Password)
        eye = self.key.addAction(app_icon_eye(), QLineEdit.TrailingPosition)
        eye.setToolTip("显示/隐藏 Key")
        eye.triggered.connect(lambda: self.key.setEchoMode(
            QLineEdit.Normal if self.key.echoMode() == QLineEdit.Password else QLineEdit.Password))
        self.base = QLineEdit(placeholderText="留空使用默认地址")
        self.fmt = QComboBox()
        for k, lbl in [
            ("", "跟随预设"),
            ("openai", "OpenAI 兼容 (Chat Completions)"),
            ("openai-cu", "OpenAI Computer Use (Responses API)"),
            ("gemini", "Gemini (流式视觉)"),
            ("gemini-cu", "Gemini Computer Use (原生桌面工具)"),
            ("anthropic", "Anthropic Messages"),
            ("anthropic-cu", "Anthropic Computer Use (computer_20250124)"),
        ]:
            self.fmt.addItem(lbl, k)
        self.space = QComboBox()
        for k, lbl in [("auto", "自动"), ("pixels", "截图像素"), ("norm1000", "0-1000 网格（Gemini/Qwen3-VL）")]:
            self.space.addItem(lbl, k)
        self.grounder_url = QLineEdit(placeholderText="可选，留空时使用当前视觉模型")
        self.grounder_model = QLineEdit(placeholderText="可选，留空时使用当前模型名")
        self.grounder_key = QLineEdit(echoMode=QLineEdit.Password)
        self.grounder_refine = QCheckBox("定位控件时放大局部画面进行复核")
        self.test_btn = QPushButton("测试连接")
        self.test_out = QLabel(objectName="Muted")
        self.test_out.setMinimumWidth(10)
        self.test_btn.clicked.connect(self._test)
        f.addRow("服务", self.provider)
        self.service_info = hint("")
        f.addRow("", self.service_info)
        f.addRow("接口地址", self.base)
        f.addRow("模型", self.model)
        f.addRow("API Key", self.key)
        f.addRow("接口协议", self.fmt)
        f.addRow("坐标系", self.space)
        row = QHBoxLayout()
        row.addWidget(self.test_btn)
        row.addWidget(self.test_out, 1)
        self._test_row = QWidget()
        row.setContentsMargins(0, 0, 0, 0)
        self._test_row.setLayout(row)
        f.addRow("", self._test_row)
        f.addRow("定位模型地址", self.grounder_url)
        f.addRow("定位模型名", self.grounder_model)
        f.addRow("定位密钥", self.grounder_key)
        f.addRow("", self.grounder_refine)
        self.mode = QComboBox()
        for k, lbl in MODES.items():
            self.mode.addItem(lbl, k)
        f.insertRow(0, "操作方式", self.mode)


        # ---------------- 语音
        pv = page("语音")
        f2 = self._voice_form = QFormLayout(pv)
        f2.setVerticalSpacing(12)
        pd = page("设备和快捷键")
        device = QFormLayout(pd)
        device.setVerticalSpacing(12)
        self.stt = QComboBox()
        for k, lbl in STT_CHOICES.items():
            self.stt.addItem(lbl, k)
        self.stt_model = QLineEdit(placeholderText="留空使用默认识别模型")
        self.stt_base = QLineEdit(placeholderText="填写语音识别服务地址")
        self.stt_key = QLineEdit(echoMode=QLineEdit.Password)
        self.lang = QComboBox(editable=True)
        for k in ["zh", "en", "ja", "ko", ""]:
            self.lang.addItem(k or "自动", k)
        self.tts = QCheckBox("用系统语音朗读回复（离线）")
        self.voice = QLineEdit(placeholderText="留空使用系统默认语音")
        self.ptt = QLineEdit()
        self.bar = QLineEdit()
        self.mic_device = QComboBox()
        self.mic_device.addItem("自动选择麦克风", "")
        from ..voice import list_microphones
        for _idx, name in list_microphones():
            self.mic_device.addItem(name, name)
        self.mic_sens = QComboBox()
        for k, lbl in [("very_near", "超近场（贴近麦克风，极强抗干扰）"),
                       ("near", "近场（推荐，过滤远处杂音与外放）"),
                       ("normal", "标准（安静环境）")]:
            self.mic_sens.addItem(lbl, k)
        self.block_sys_audio = QCheckBox("屏蔽电脑音频外放（扬声器出声时自动压制串音）")
        self.aec_cb = QCheckBox("启用 WASAPI 环回自适应声学回声消除（AEC，外放时也可说话）")
        self.mic_meter_bar = QProgressBar(minimum=0, maximum=100, value=0, textVisible=False)
        self.mic_meter_bar.setFixedHeight(8)
        self.mic_meter_bar.setStyleSheet("QProgressBar { background: rgba(255,255,255,14); border-radius: 4px; }"
                                         "QProgressBar::chunk { background: #22d3ee; border-radius: 4px; }")
        self.mic_meter_btn = QPushButton("测试麦克风")
        self.mic_meter_btn.setCheckable(True)
        self.mic_meter_btn.toggled.connect(self._toggle_mic_meter)
        self._meter_stream = None
        self._meter_level = 0.0
        self._meter_timer = QTimer(self, interval=40, timeout=lambda: self.mic_meter_bar.setValue(int(self._meter_level * 100)))
        self.live_backend = QComboBox()
        for k, lbl in LIVE_CHOICES.items():
            self.live_backend.addItem(lbl, k)
        self.live_model = QLineEdit(placeholderText="留空使用默认实时模型")
        device.addRow("麦克风", self.mic_device)
        mrow2 = QHBoxLayout()
        mrow2.addWidget(self.mic_meter_btn)
        mrow2.addWidget(self.mic_meter_bar, 1)
        device.addRow("实时电平", mrow2)
        device.addRow("拾音距离", self.mic_sens)
        device.addRow("", self.block_sys_audio)
        device.addRow("", self.aec_cb)
        f2.addRow("实时模式", self.live_backend)
        f2.addRow("实时模型", self.live_model)
        self.live_hint = hint("")
        f2.addRow("", self.live_hint)
        f2.addRow("语音识别", self.stt)
        f2.addRow("识别模型", self.stt_model)
        f2.addRow("识别地址", self.stt_base)
        f2.addRow("识别 Key", self.stt_key)
        self.stt_hint = hint("")
        f2.addRow("", self.stt_hint)
        f2.addRow("语言", self.lang)
        self.stt_test_btn = QPushButton("测试语音识别")
        self.stt_test_out = QLabel(objectName="Muted")
        self.stt_test_out.setMinimumWidth(10)
        self.stt_test_btn.clicked.connect(self._test_stt)
        srow = QHBoxLayout()
        srow.addWidget(self.stt_test_btn)
        srow.addWidget(self.stt_test_out, 1)
        f2.addRow("", srow)
        device.addRow("", self.tts)
        device.addRow("播报音色", self.voice)
        device.addRow("按住说话", self.ptt)
        device.addRow("打开输入框", self.bar)
        device.addRow("", hint("多个按键用 + 连接。"))

        # ---------------- 行为
        pb = page("操作")
        f3 = QFormLayout(pb)
        self.confirm = QCheckBox("发送、删除、支付、输入密码前先问我")
        self.full_access_cb = QCheckBox("允许完全访问（高风险：免确认且放行所有命令，建议仅用于可信任务）")
        self.input_mode = QComboBox()
        for k, lbl in [("append", "追加输入（保留框内已有内容，默认）"), ("replace", "清空后放入（先全选清除再输入）")]:
            self.input_mode.addItem(lbl, k)
        self.takeover = QCheckBox("使用鼠标或键盘接管任务")
        self.elements = QCheckBox("读取当前窗口的控件信息")
        self.som = QCheckBox("在发给模型的截图中标注控件编号")
        self.verify = QCheckBox("执行后核对目标附近的画面变化")
        self.memory_cb = QCheckBox("记住成功的操作路径")
        self.turns = QSpinBox(minimum=1, maximum=100)
        self.img = QSpinBox(minimum=640, maximum=2560, singleStep=128)
        f3.addRow("输入框内容", self.input_mode)
        f3.addRow("", self.confirm)
        f3.addRow("", self.full_access_cb)
        f3.addRow("", self.takeover)
        f3.addRow("", self.elements)
        f3.addRow("", self.som)
        f3.addRow("", self.verify)
        f3.addRow("", self.memory_cb)
        f3.addRow("最大步数", self.turns)
        self.long_mode = QComboBox()
        for k, lbl in [("auto", "自动（短任务极速 / 长任务启用台账与验证门）"),
                       ("always", "总是启用长任务台账"),
                       ("never", "关闭（仅走短任务极速路径）")]:
            self.long_mode.addItem(lbl, k)
        self.long_turns = QSpinBox(minimum=30, maximum=300, singleStep=10)
        self.verify_done_cb = QCheckBox("长任务完成前独立验证门（核对台账与实际状态）")
        self.ask_enabled_cb = QCheckBox("允许长任务遇到歧义时主动暂停提问 (ask)")
        f3.addRow("长任务模式", self.long_mode)
        f3.addRow("长任务上限", self.long_turns)
        f3.addRow("", self.verify_done_cb)
        f3.addRow("", self.ask_enabled_cb)
        f3.addRow("截图长边", self.img)
        self.role_prompt = QPlainTextEdit()
        self.role_prompt.setPlaceholderText("定义助手角色")
        self.role_prompt.setMaximumHeight(72)
        self.action_rules = QPlainTextEdit()
        self.action_rules.setPlaceholderText("每行填写一条规则")
        self.action_rules.setMaximumHeight(96)
        f3.addRow("系统角色", self.role_prompt)
        f3.addRow("操作规则", self.action_rules)
        self.scan_apps_btn = QPushButton("扫描开始菜单应用")
        self.scan_apps_out = QLabel("应用目录首次使用时会自动扫描并缓存")
        self.scan_apps_btn.clicked.connect(self._scan_apps)
        app_row = QHBoxLayout()
        app_row.addWidget(self.scan_apps_btn)
        app_row.addWidget(self.scan_apps_out, 1)
        f3.addRow("本地应用", app_row)

        # ---------------- 隐私
        pp = page("隐私")
        l4 = QVBoxLayout(pp)
        pf = QFormLayout()
        self.privacy_apps = QLineEdit(placeholderText="多个应用名用逗号分隔")
        pf.addRow("隐私遮罩应用", self.privacy_apps)
        pf.addRow("", QLabel("遮盖指定窗口。发送画面前请留意其他可见内容。", objectName="Muted"))
        self.private_app = QLineEdit(placeholderText="填入应用名以限定范围，留空关闭")
        pf.addRow("单应用白名单", self.private_app)
        pf.addRow("", QLabel("设置后按应用名筛选。不会隔离整个桌面。", objectName="Muted"))
        mrow = QHBoxLayout()
        self.clear_mem_btn = QPushButton("清除已学习的操作记忆")
        self.clear_mem_out = QLabel(objectName="Muted")
        self.clear_mem_btn.clicked.connect(self._clear_memory)
        mrow.addWidget(self.clear_mem_btn)
        mrow.addWidget(self.clear_mem_out, 1)
        pf.addRow("操作记忆", mrow)
        l4.addLayout(pf)
        lab = QLabel(DISCLOSURE, wordWrap=True, textFormat=Qt.RichText)
        l4.addWidget(lab)
        l4.addStretch(1)


        lay = QVBoxLayout(self)
        lay.addWidget(tabs)
        self.issue = hint("")
        self.issue.setVisible(False)
        lay.addWidget(self.issue)
        bb = QDialogButtonBox(QDialogButtonBox.Save | QDialogButtonBox.Cancel)
        bb.button(QDialogButtonBox.Save).setText("保存")
        bb.button(QDialogButtonBox.Save).setObjectName("Primary")
        bb.button(QDialogButtonBox.Cancel).setText("取消")
        bb.accepted.connect(self._save)
        bb.rejected.connect(self.reject)
        lay.addWidget(bb)
        self._load()
        self.provider.currentIndexChanged.connect(self._provider_changed)
        self.stt.currentIndexChanged.connect(self._stt_changed)
        self.live_backend.currentIndexChanged.connect(self._live_changed)
        self.base.textChanged.connect(self._endpoint_changed)
        self.stt_base.textChanged.connect(self._stt_endpoint_changed)
        self.grounder_url.textChanged.connect(self._grounder_changed)
        self._refresh_fields()

    # ------------------------------------------------------------
    def _load(self):
        s = self.s
        self.provider.setCurrentIndex(max(0, self.provider.findData(s.provider)))
        self._fill_models()
        if s.model:
            self.model.setCurrentText(s.model)
        self.base.setText(s.base_url)
        self.grounder_url.setText(s.grounder_url)
        self.grounder_model.setText(s.grounder_model)
        self.grounder_refine.setChecked(s.grounder_refine)
        self.fmt.setCurrentIndex(max(0, self.fmt.findData(s.api_format)))
        self.space.setCurrentIndex(max(0, self.space.findData(s.coord_space)))
        self.stt.setCurrentIndex(max(0, self.stt.findData(s.stt)))
        self.mic_device.setCurrentIndex(max(0, self.mic_device.findData(s.mic_device)))
        self.mic_sens.setCurrentIndex(max(0, self.mic_sens.findData(s.mic_sensitivity)))
        self.block_sys_audio.setChecked(s.block_system_audio)
        self.aec_cb.setChecked(s.aec_enabled)
        self.live_backend.setCurrentIndex(max(0, self.live_backend.findData(s.live_backend)))
        self.live_model.setText(s.live_model)
        self.stt_model.setText(s.stt_model)
        self.stt_base.setText(s.stt_base_url)
        i = self.lang.findData(s.language)
        if i >= 0:
            self.lang.setCurrentIndex(i)
        else:
            self.lang.setCurrentText(s.language)
        self.tts.setChecked(s.tts)
        self.voice.setText(s.tts_voice)
        self.ptt.setText(s.ptt_hotkey)
        self.bar.setText(s.bar_hotkey)
        self.mode.setCurrentIndex(max(0, self.mode.findData(s.mode)))
        self.confirm.setChecked(s.confirmations)
        self.full_access_cb.setChecked(s.full_access)
        self.input_mode.setCurrentIndex(max(0, self.input_mode.findData(s.input_mode)))
        self.takeover.setChecked(s.user_takeover)
        self.elements.setChecked(s.use_elements)
        self.som.setChecked(s.som_overlay)
        self.verify.setChecked(s.verify_actions)
        self.memory_cb.setChecked(s.workflow_memory)
        self.privacy_apps.setText(s.privacy_apps)
        self.private_app.setText(s.private_app)
        from .. import memory as _mem, win32 as _w32
        self.clear_mem_out.setText(f"已学习 {len(_mem.load_all())} 条")
        self.turns.setValue(s.max_turns)
        self.long_mode.setCurrentIndex(max(0, self.long_mode.findData(s.long_task_mode)))
        self.long_turns.setValue(s.max_turns_long)
        self.verify_done_cb.setChecked(s.verify_done)
        self.ask_enabled_cb.setChecked(s.ask_enabled)
        self.img.setValue(s.image_max)
        self.role_prompt.setPlainText(s.system_role)
        self.action_rules.setPlainText(s.action_rules)


    def _scan_apps(self):
        self.scan_apps_btn.setEnabled(False)
        self.scan_apps_out.setText("正在扫描…")

        def run():
            try:
                count = len(installed_apps(refresh=True))
                msg = f"已扫描并缓存 {count} 个开始菜单应用"
            except Exception as e:
                msg = f"扫描失败：{e}"
            from PySide6.QtCore import QMetaObject, Q_ARG
            QMetaObject.invokeMethod(self, "_scan_apps_done", Qt.QueuedConnection, Q_ARG(str, msg))

        threading.Thread(target=run, daemon=True).start()

    @Slot(str)
    def _scan_apps_done(self, msg: str):
        self.scan_apps_out.setText(msg)
        self.scan_apps_btn.setEnabled(True)

    def _fill_models(self):
        pid = self.provider.currentData()
        p = PRESETS[pid]
        self.model.clear()
        self.model.addItems(list(p.models) or ([p.model] if p.model else []))
        self.model.setCurrentText(self.s.model if pid == self.s.provider and self.s.model else p.model)
        self.base.setPlaceholderText(p.base_url or "填写兼容服务的完整接口地址")

    def _provider_changed(self):
        self.key.clear()
        self._fill_models()
        self.base.clear()
        self.fmt.setCurrentIndex(0)
        self.stt.setCurrentIndex(0)
        self.stt_key.clear()
        self.live_backend.setCurrentIndex(0)
        self.live_model.clear()
        self.grounder_url.clear()
        self.grounder_model.clear()
        self.grounder_key.clear()
        self._refresh_fields()

    def _stt_changed(self):
        self.stt_key.clear()
        self.stt_base.clear()
        self.stt_model.clear()
        self._refresh_fields()

    def _live_changed(self):
        self.live_model.clear()
        self._refresh_fields()

    def _endpoint_changed(self):
        self.key.clear()
        self.stt_key.clear()
        self._refresh_fields()

    def _stt_endpoint_changed(self):
        self.stt_key.clear()
        self._refresh_fields()

    def _grounder_changed(self):
        self.grounder_key.clear()
        self._refresh_fields()

    def _stt_target(self, s):
        if s.stt == "auto":
            if s.provider not in ("openai", "gemini") or s.effective_base_url() != s.preset.base_url:
                return "", None
            return s.provider, s.preset.base_url
        if s.stt == "custom":
            return "custom_stt", s.stt_base_url
        return s.stt, PRESETS[s.stt].base_url if s.stt in PRESETS else None

    @staticmethod
    def _key_hint(widget, provider, endpoint):
        try:
            saved = bool(provider) and config.has_key(provider, endpoint)
        except ValueError:
            saved = False
        widget.setPlaceholderText("已保存，留空保持不变" if saved else "粘贴此服务的密钥")

    def _refresh_fields(self):
        self.issue.hide()
        s = self._collect()
        p = s.preset
        local = p.id == "local"
        self.test_out.clear()
        self.stt_test_out.clear()
        if local:
            msg = "在本机处理文字快捷指令，无需密钥。切换到视觉模型后可处理更复杂的任务。"
        elif p.id in ("ollama", "lmstudio"):
            msg = "请先启动本地模型服务，选择已安装的视觉模型。"
        elif p.id in ("openai", "gemini"):
            msg = "保存后可在语音页选择实时模式。云端任务将发送指令和屏幕画面到所选服务。"
        else:
            msg = "此服务可接收你的指令和屏幕画面。密钥按服务和地址单独保存。"
        self.service_info.setText(msg)
        for field in (self.model, self.base, self.fmt, self.space, self._test_row,
                      self.grounder_url, self.grounder_model, self.grounder_refine):
            self._model_form.setRowVisible(field, not local)
        self._model_form.setRowVisible(self.key, p.needs_key)
        self.key.setEnabled(p.needs_key)
        if p.needs_key:
            self._key_hint(self.key, s.provider, s.effective_base_url())
        self._model_form.setRowVisible(self.grounder_key, bool(s.grounder_url) and not local)
        if s.grounder_url and not local:
            self._key_hint(self.grounder_key, "grounder", s.grounder_url)
        self._voice_form.setRowVisible(self.live_model, s.live_backend != "vad")
        if s.live_backend == "vad":
            self.live_hint.setText("开启后持续聆听，识别完成后执行指令。下方设置也适用于按住说话。")
        elif s.live_backend == "gemini-live":
            self.live_hint.setText("在模型页选择 Google Gemini，使用官方地址并保存密钥。开启后会发送麦克风音频和屏幕画面。")
        else:
            self.live_hint.setText("在模型页选择 OpenAI、通义千问或自定义实时兼容接口。开启后会发送麦克风音频和屏幕画面。")
        sid, endpoint = self._stt_target(s)
        uses_primary = sid == s.provider and endpoint == s.effective_base_url()
        self._voice_form.setRowVisible(self.stt_base, s.stt == "custom")
        self._voice_form.setRowVisible(self.stt_key, bool(sid) and not uses_primary)
        self._voice_form.setRowVisible(self.stt_model, bool(sid))
        if not sid:
            self.stt_hint.setText("当前模型未关联识别服务。按住说话前请先选择一种识别服务。")
        elif uses_primary:
            self.stt_hint.setText("使用模型页所选服务的官方地址和密钥。")
        else:
            self._key_hint(self.stt_key, sid, endpoint)
            self.stt_hint.setText("语音片段将发送到独立识别服务。请使用该服务的密钥。")

    def _collect(self) -> Settings:
        s = Settings(**{k: getattr(self.s, k) for k in self.s.__dataclass_fields__})
        s.provider = self.provider.currentData()
        s.model = self.model.currentText().strip()
        s.base_url = self.base.text().strip()
        s.grounder_url = self.grounder_url.text().strip()
        s.grounder_model = self.grounder_model.text().strip()
        s.grounder_refine = self.grounder_refine.isChecked()
        s.api_format = self.fmt.currentData()
        s.coord_space = self.space.currentData()
        s.stt = self.stt.currentData()
        s.mic_device = self.mic_device.currentData() or ""
        s.mic_sensitivity = self.mic_sens.currentData() or "near"
        s.block_system_audio = self.block_sys_audio.isChecked()
        s.aec_enabled = self.aec_cb.isChecked()
        s.live_backend = self.live_backend.currentData()
        s.live_model = self.live_model.text().strip()
        s.stt_model = self.stt_model.text().strip()
        s.stt_base_url = self.stt_base.text().strip()
        li = self.lang.findText(self.lang.currentText())
        s.language = self.lang.itemData(li) if li >= 0 else self.lang.currentText().strip()
        s.tts = self.tts.isChecked()
        s.tts_voice = self.voice.text().strip()
        s.ptt_hotkey = self.ptt.text().strip() or "ctrl+win"
        s.bar_hotkey = self.bar.text().strip() or "ctrl+shift+space"
        s.mode = self.mode.currentData()
        s.confirmations = self.confirm.isChecked()
        s.full_access = self.full_access_cb.isChecked()
        s.input_mode = self.input_mode.currentData() or "append"
        s.user_takeover = self.takeover.isChecked()
        s.use_elements = self.elements.isChecked()
        s.som_overlay = self.som.isChecked()
        s.verify_actions = self.verify.isChecked()
        s.workflow_memory = self.memory_cb.isChecked()
        s.privacy_apps = self.privacy_apps.text().strip()
        s.private_app = self.private_app.text().strip()
        s.max_turns = self.turns.value()
        s.long_task_mode = self.long_mode.currentData() or "auto"
        s.max_turns_long = self.long_turns.value()
        s.verify_done = self.verify_done_cb.isChecked()
        s.ask_enabled = self.ask_enabled_cb.isChecked()
        s.image_max = self.img.value()
        s.system_role = self.role_prompt.toPlainText().strip()
        s.action_rules = self.action_rules.toPlainText().strip()
        return s

    def _validate(self, s):
        if not s.effective_base_url() and s.provider != "local":
            raise ValueError("请填写模型接口地址")
        if s.effective_base_url():
            config.checked_base(s.effective_base_url())
        if s.provider == "custom" and not s.model:
            raise ValueError("请填写自定义模型名称")
        if s.grounder_url:
            config.checked_base(s.grounder_url, websocket=True)
        if s.stt == "custom":
            config.checked_base(s.stt_base_url)
        if s.live_backend == "gemini-live":
            if s.provider != "gemini" or s.effective_base_url() != s.preset.base_url:
                raise ValueError("Gemini Live 需要在模型页选择 Google Gemini 的官方地址")
        if s.live_backend == "openai-realtime":
            if s.provider not in ("openai", "openai-cu", "custom", "qwen"):
                raise ValueError("实时语音需要选择 OpenAI、通义千问或自定义实时兼容接口")
            if s.provider != "custom" and s.effective_base_url() != s.preset.base_url:
                raise ValueError("请使用官方地址，或在模型页选择自定义 API")

    def _store_keys(self, s: Settings):
        key = config.clean_key(self.key.text())
        if key and s.preset.needs_key:
            config.set_key(s.provider, key, s.effective_base_url())
        sk = config.clean_key(self.stt_key.text())
        sid, endpoint = self._stt_target(s)
        if sk and sid and (sid, endpoint) != (s.provider, s.effective_base_url()):
            config.set_key(sid, sk, endpoint)
        gk = config.clean_key(self.grounder_key.text())
        if gk and s.grounder_url and s.provider != "local":
            config.set_key("grounder", gk, s.grounder_url)

    def _test(self):
        s = self._collect()
        if s.provider == "local":
            return
        key = config.clean_key(self.key.text())
        self.test_out.setText("正在连接…")
        self.test_btn.setEnabled(False)

        def run():
            from ..providers import Msg, make_provider
            try:
                with config.test_credential(s.provider, s.effective_base_url(), key):
                    provider = make_provider(s)
                    out = "".join(provider.stream('Reply with exactly: done "ok"', [Msg("user", "ping")], threading.Event()))
                msg = "已收到模型回复" if out.strip() else "服务未返回有效内容"
            except Exception:
                msg = "连接失败，请检查模型、地址和密钥"
            from PySide6.QtCore import QMetaObject, Q_ARG
            QMetaObject.invokeMethod(self, "_test_done", Qt.QueuedConnection, Q_ARG(str, msg))

        threading.Thread(target=run, daemon=True).start()

    @Slot(str)
    def _test_done(self, msg: str):
        short = msg if len(msg) <= 90 else msg[:88] + "…"
        self.test_out.setText(short)
        self.test_out.setToolTip(msg)  # 悬停看完整错误
        self.test_out.setTextInteractionFlags(Qt.TextSelectableByMouse)
        self.test_btn.setEnabled(True)

    def _test_stt(self):
        s = self._collect()
        pid, endpoint = self._stt_target(s)
        if not pid:
            self._stt_test_done("请先选择识别服务")
            return
        field = self.key if (pid, endpoint) == (s.provider, s.effective_base_url()) else self.stt_key
        key = config.clean_key(field.text())
        self.stt_test_out.setText("正在发送合成语音…")
        self.stt_test_btn.setEnabled(False)

        def run():
            import os, tempfile, wave
            from ..voice import transcribe
            try:
                import pythoncom, win32com.client
                pythoncom.CoInitialize()
                try:
                    with tempfile.TemporaryDirectory() as folder:
                        tmp = os.path.join(folder, "test.wav")
                        st = win32com.client.Dispatch("SAPI.SpFileStream")
                        fmt = win32com.client.Dispatch("SAPI.SpAudioFormat")
                        fmt.Type = 18
                        st.Format = fmt
                        st.Open(tmp, 3, False)
                        try:
                            sp = win32com.client.Dispatch("SAPI.SpVoice")
                            sp.AudioOutputStream = st
                            sp.Speak("语音服务连接测试")
                        finally:
                            st.Close()
                        with wave.open(tmp, "rb") as w:
                            pcm = w.readframes(w.getnframes())
                finally:
                    pythoncom.CoUninitialize()
                with config.test_credential(pid, endpoint, key):
                    out = transcribe(pcm, s)
                msg = "已收到识别结果" if out else "识别结果为空"
            except Exception:
                msg = "测试失败，请检查系统语音、接口和密钥"
            from PySide6.QtCore import QMetaObject, Q_ARG
            QMetaObject.invokeMethod(self, "_stt_test_done", Qt.QueuedConnection, Q_ARG(str, msg))

        threading.Thread(target=run, daemon=True).start()

    @Slot(str)
    def _stt_test_done(self, msg: str):
        short = msg if len(msg) <= 90 else msg[:88] + "…"
        self.stt_test_out.setText(short)
        self.stt_test_out.setToolTip(msg)
        self.stt_test_out.setTextInteractionFlags(Qt.TextSelectableByMouse)
        self.stt_test_btn.setEnabled(True)

    def _toggle_mic_meter(self, on: bool):
        if on:
            from ..voice import RATE, analyze_voice_frame, open_mic_stream
            self._meter_level = 0.0

            def on_pcm(b: bytes):
                v_rms, _r, _s = analyze_voice_frame(b, RATE)
                self._meter_level = 0.55 * self._meter_level + 0.45 * min(1.0, v_rms * 16)

            try:
                self._meter_stream = open_mic_stream(self.mic_device.currentData() or "", RATE, 50, on_pcm)
                self._meter_timer.start()
                self.mic_meter_btn.setText("停止测试")
            except Exception as e:  # noqa: BLE001
                self.stt_test_out.setText(f"✕ {e}")
                self.mic_meter_btn.setChecked(False)
        else:
            self._meter_timer.stop()
            if self._meter_stream is not None:
                try:
                    self._meter_stream.stop()
                    self._meter_stream.close()
                except Exception:
                    pass
                self._meter_stream = None
            self._meter_level = 0.0
            self.mic_meter_bar.setValue(0)
            self.mic_meter_btn.setText("测试麦克风")

    def closeEvent(self, e):
        self._toggle_mic_meter(False)
        super().closeEvent(e)

    def done(self, result):
        self._toggle_mic_meter(False)
        super().done(result)

    def _clear_memory(self):
        from .. import memory as _mem
        n = _mem.clear()
        self.clear_mem_out.setText(f"已清除 {n} 条")

    def _save(self):
        s = self._collect()
        try:
            self._validate(s)
            self._store_keys(s)
            s.disclosure_accepted = True
            s.save()
        except ValueError as exc:
            self.issue.setText(str(exc))
            self.issue.show()
            return
        except OSError:
            self.issue.setText("保存失败，请检查当前用户的设置目录和 Windows 凭据管理器。")
            self.issue.show()
            return
        self.saved.emit(s)
        self.accept()

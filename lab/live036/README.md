# 实时助手 · Windows 0.3.6

打开 Studio 的「桌面助手」，点「打开指令栏」。首次处于「只指引」，展开后选择「直接操作」。切回要操作的应用，按 Ctrl+Shift+Space 打字并回车。可用「停止任务」或连按两次 Esc 中断。已派发的动作仍可能生效。若结果未确认，请先查目标应用。

- 「最大化 应用名」「还原 窗口标题」等请求走 Win32，按 PID、句柄、标题和实际状态核验。候选不唯一时停止。
- 「应用名 切换到「完整标签名」」要求软件提供无障碍标签和选中状态。Chrome 的原生切换动作按语义识别。其他支持的应用通常使用 SelectionItem。未收到核验结果时不重新切换。
- 本机快捷指令支持滚动、复制、粘贴、输入等。键鼠类派发成功无法保证业务已完成。复杂任务需要在「模型设置」配置支持图片的模型。云端视觉会将任务涉及的屏幕内容、控件、窗口及指令交给所选模型处理。语音单独配置。用户配置位于本机 AgentOS-Live 目录。
- 实时助手与 Studio 原有窗口流程和 MCP 各自独立。Rust 只通过子进程管道管理显示、设置、停止、退出和状态。指令文字由助手本身接收。

## 来源与构建

[Freefall Win 上游和许可证](THIRD_PARTY.md) · [运行时说明](runtime/licenses/Runtime-NOTICE.md)。Rust Studio 配合本包独立 CPython 与 PySide6，保留 Qt 动态库。MCP Console 原有的桌面 MCP 仍可单独运行。构建参考仓库根 README。runtime/rebuild.ps1 按锁文件校验依赖，打包时用 -LiveRuntime 指向输出目录。

在仓库根目录运行以下回归命令，令 $root 指向解压后的版本目录。测试使用合成模型和输入，不接触实际桌面。自检只验证引擎加载及本机解析器。发布包实机指标需另看隔离桌面原始证据。

```powershell
& "$root/AgentOS-Studio.exe" --live-check
$py = "$root/live/python/python.exe"
foreach ($name in 'settings_offline','test_text_cancel','test_live_protocol') {
  & $py -I -B -X utf8 "./lab/live036/tests/$name.py" "$root/live"
  if ($LASTEXITCODE) {throw "Test failed $name"}
}
& $py -I -B -X utf8 ./lab/live036/tests/test_live_protocol.py "$root/live" --loopback
```

tests/host.cjs 需要本仓库的隔离桌面启动器。不要在日常桌面上直接跑应用验收。

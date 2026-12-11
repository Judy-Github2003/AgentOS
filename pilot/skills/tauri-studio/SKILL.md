---
name: tauri-studio
description: 构建与验收 AgentOS Studio 配置界面。
---

# tauri-studio

1. 先执行 npm 锁文件安装，再用 Tauri Release 产物测试真实 IPC。
2. Windows 在源码根目录执行 `npm.cmd --prefix offline/ui ci` 和 `npm.cmd --prefix offline/ui run build`。
3. 从发布目录启动 EXE，打开运行时、MCP、ACP 页面，检查能读到 Debian 数据。

相关路径见 [组件库](../../COMPONENTS.md) 和 [验收说明](../../CONTRACT.md)。

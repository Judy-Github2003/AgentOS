# AgentOS-P0 验收记录

当前状态为进行中。通过仅表示已有可复现的实机结果。

| 验收项 | 当前状态与证据 |
| --- | --- |
| 本机 Fedora 环境 | 通过。Fedora 45 在 WSL2 真实启动，PID 1 为 systemd，官方 Fedora 仓库 HTTPS 返回 200 |
| 美国 Fedora 环境 | 待验证。从美国节点的本机终端检查 Windows KVM 来宾的嵌套虚拟化能力，并确认 Fedora 实际启动 |
| 美国 Codex 安装及能力 | 待执行。需在美国 Fedora 中验证 CLI 版本、独立授权及实际文件读取、命令运行、文件生成 |
| 本机能够通过已有授权连接美国节点 | 通过 RDP 已进入 Windows。2026-12-11 确认 Tailscale 私网节点在线且私网 TCP 3389 可达。私网 TCP 22 拒绝。当前交接由美国节点上的 ChatGPT 或授权工具在本机执行 |
| 双节点 Git 同步 | 待执行，待美国节点使用已授权 GitHub 账户读取本仓库并在本机完成 Fedora 实测后复核 |
| 独立虚拟桌面和 GTK 样例 | 待执行 |
| AT-SPI 控件树、坐标、按钮调用及文本修改 | 待执行 |
| AT-SPI 事件静默监听 | 待执行 |
| 真实 MCP 客户端调用 | 待执行 |
| 虚拟桌面截图 | 待执行 |
| 本机鼠标键盘不受影响 | 待用独立 Linux 测试桌面验证 |
| 测试进程正常回收 | 待执行 |
| 全套可重复部署脚本及证据 | 待执行。Windows 节点只读采集脚本已通过 PowerShell 语法解析。美国节点运行、Fedora 安装脚本及桌面原型证据均待实测 |

后续 Codex 设备授权由用户在官方页面完成。身份验证状态和实际任务调用分开验证。 [OpenAI 无头登录文档](https://learn.chatgpt.com/docs/auth#login-on-headless-devices)

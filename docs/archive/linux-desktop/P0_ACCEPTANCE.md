# AgentOS P0 验收记录

2026-12-11 12:03（中国标准时间），本机 Fedora 45 WSL2 的桌面控制原型完成一次完整复跑。用户反馈美国云机不支持嵌套虚拟化，本阶段改用本机。从美国节点独立启动 Fedora、运行 Codex 及双节点同步的验收仍待环境条件。

本机复跑命令为 `python3 scripts/verify-wsl-p0.py`，退出码为 0。验证基于专用 GTK 测试样例和官方 MCP Python SDK 1.27.1，协商协议版本为 `2025-11-25`。

| 验收项 | 实测结果 |
| --- | --- |
| Fedora WSL2 | Fedora Linux 45 (WSL) 实际启动，x86_64，PID 1 为 systemd；依赖安装脚本复跑成功 |
| 独立虚拟桌面和 GTK | 两个并行实例的 X11、Xauthority、D-Bus 和 AT-SPI 地址各自独立。用另一个实例的 Xauthority 连接第一个实例时被拒绝 |
| 控件读写与语义操作 | 实测可读取窗口和树、检索控件坐标、命中控件、写入并读回 Unicode、调用按钮和复选框、打开及关闭弹窗；下拉可访问性另有实际检查 |
| 独立事件观察 | 收到原生 AT-SPI 文本、状态、控件新增与删除四类事件。客户端停读事件 250 ms 后，能按序号读到这段时间的数据 |
| 无截图的语义路线 | 该阶段调用截图、坐标输入和模型轮询的次数均为 0，坐标命中查询来自 AT-SPI |
| 坐标输入、截图 | 单独测试 X11 点击和键盘输入，读回内容一致；MCP 和桌面截图脚本均生成 1280×800 PNG |
| 真实 MCP 客户端 | 发现 12 个工具，完成 52 次真实调用，验证了跨实例拒绝、等待超时以及 stdio 连接退出 |
| 隔离性 | 第二个实例的文本仍为初始值，收到 0 条来自第一个实例的文本事件。输入限定到独立 Xvfb 和目标 GTK 进程。Windows 实体输入未用外部仪器采样 |
| 进程清理 | 正常停止和注入 GTK 进程 SIGTERM 均已实测。两个实例的 14 个受监督进程全部回收，未报告清理错误 |
| 可重复部署 | 提供 Fedora 安装脚本，以及桌面启动、停止、状态、截图和全链路验收命令 |

## 实际证据

- [MCP 调用全记录](../../evidence/wsl-p0/mcp_calls.json) · [原生 AT-SPI 事件](../../evidence/wsl-p0/events.jsonl)
- [独立 Xvfb 桌面截图](../../evidence/wsl-p0/desktop.png) · [桌面隔离](../../evidence/wsl-p0/desktop-isolation.json)
- [故障回收](../../evidence/wsl-p0/desktop-failure-recovery.json) · [进程与资源](../../evidence/wsl-p0/desktop-processes.json) · [基准说明](BENCHMARK_BASELINE.md)

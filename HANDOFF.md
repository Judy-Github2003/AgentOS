# AgentOS P0 独立桌面控制任务

请在你当前所在的美国云机上，直接完成一个能让 AI **读取桌面控件、操作控件、接收变化事件**的最小原型，并用真实程序和真实 MCP 客户端验收。所有执行都从这台机器的本机终端或已授权的本机工具发起。MCP 使用本机 `stdio`。

## 当前机器与第一步

- 上次实查这台机器是 Windows Server 2025 Datacenter、x86_64、KVM 虚拟机，16 个逻辑处理器、16 GB 内存，C 盘约 50 GB，D 盘约 100 GB。请先复核。美国节点上的 Fedora、WSL2 和嵌套虚拟化尚待实测。
- 先确认你当前是否具备这台机器的终端和文件操作能力。如果需要用户接入能操作本机文件和终端的工具，明确报出这一个阻塞以及最少需要用户完成的动作。环境检测和验收以实际命令输出为准。
- 在 Windows 上，先只读检查 `wsl --version`、`wsl --list --online`、`wsl -l -v` 和虚拟化能力。优先复用能正常启动的 Fedora 45；有条件安装完整桌面时，优先选择 Fedora 45 Workstation，在独立虚拟机里保留现有 Windows。使用 Fedora WSL2 时，以真实启动和 `wsl -l -v` 显示版本 2 为证据。需要更改 Windows 虚拟化功能并重启时，请先向用户说明恢复方式并取得重启授权。若嵌套能力或 Linux 启动失败，记录实际错误，再评估可用的隔离环境。
- 使用 Fedora 官方稳定仓库安装实现所需的少量依赖，优先用已有工具。Fedora 内再确认系统版本、架构和仓库可达性。独立 Xvfb 测试桌面的交付优先于完整 GNOME 桌面。

参考 [Fedora Workstation 下载](https://fedoraproject.org/workstation/download/) · [Fedora WSL 镜像](https://fedoraproject.org/misc/) · [微软 WSL2 虚拟机要求](https://learn.microsoft.com/en-us/windows/wsl/faq#can-i-run-wsl-2-in-a-virtual-machine)。

## 1. 创建独立的 Linux 测试桌面

- 创建一个独立项目目录 `agentos-p0`。用 `Xvfb`（1280×800、24 位色深）、Openbox、独立 D-Bus 会话和 AT-SPI2 运行桌面。为每个实例分配独立的 `DISPLAY`、Xauthority 和 D-Bus 地址。输入、截屏和观察工具显式使用该实例的环境变量，X11 监听限于本机套接字。
- 提供 `desktop-start.sh`、`desktop-stop.sh`、`desktop-status.sh`、`desktop-screenshot.sh`。启动时验证组件就绪，记录本实例进程。停止时按实例回收应用、监听器、窗口管理器、D-Bus 和 Xvfb。重复启动、失败退出、正常停止均要检查进程和套接字。
- 实作可用 Python 3、GTK 3、`python3-pyatspi`、`xdotool` 和官方 MCP Python SDK。Fedora 包名从当前仓库核对，可优先查看 `xorg-x11-server-Xvfb`、`xorg-x11-xauth`、`dbus-daemon`、`at-spi2-core`、`python3-gobject`、`gtk3`、`openbox`、`python3-mcp`，并使用 `xwd` 配合 PNG 转换工具。

## 2. 用 GTK 样例验证控件语义和事件

写一个测试窗口，包含文本框、按钮、下拉框、复选框、状态栏、弹窗，以及能动态新增和删除的控件。给测试控件设置清晰的可访问名称，所有输入使用合成测试数据。

通过 AT-SPI 实际做到以下操作。

1. 枚举窗口和完整控件树，读取控件名称、角色、状态、坐标及尺寸，并用坐标命中对应控件。
2. 读写文本框，直接调用按钮，验证复选框和下拉框状态，识别弹窗及动态控件。
3. 独立监听文本变化、状态变化、控件新增和控件删除，写入有界事件缓冲。每条事件至少有序号、时间戳、应用、窗口、控件、事件类型和来源。可取得时记录变化前后的值。
4. 用实测证明语义验证流程可以在关闭截图依赖、闲置物理鼠标键盘和模型停止轮询期间完成。再单独用虚拟显示做一次坐标点击、输入和 PNG 截图，证明坐标操作入口也可用。

## 3. 交付本机 MCP 原型

用官方 MCP SDK 实现 `stdio` 服务。MCP 工具在显式指定的测试实例内执行，事件监听器独立运行。等待接口要支持有界超时，按事件序号查询变化，并在控制会话结束时回收进程。

| 能力 | 接口 |
| --- | --- |
| 系统与画面 | `system.info`、`desktop.screenshot` |
| 窗口与控件 | `window.list`、`element.tree`、`element.inspect`、`element.position` |
| 语义操作 | `element.invoke`、`element.set_value` |
| 坐标输入 | `input.click`、`input.type` |
| 事件 | `event.read`、`event.wait` |

写一个真实 MCP 客户端测试，用 `stdio` 启动服务并列出工具。通过工具依次枚举窗口、找文本框、写入已知值、读回核对、调用按钮、获取新增控件事件及删除事件、验证超时、保存截图。保存真实客户端调用与响应摘要，并验证脚本退出后对应实例已回收。

## 实际交付

- 源码、安装脚本、四个桌面管理脚本和真实 MCP 客户端测试。每轮运行使用独立的实例目录，便于复现。
- `README.md` 写清运行和验收命令，`ENVIRONMENT_BASELINE.md` 记录实查环境，`ARCHITECTURE.md` 与 `MCP_CONTRACT.md` 记录模块和接口。
- `P0_ACCEPTANCE.md` 逐项记录通过、失败或待验证，以及命令、退出码和证据路径。`BENCHMARK_BASELINE.md` 写明样本量并记录空闲资源占用、读取控件和操作延迟。保存虚拟桌面截图、事件日志和 MCP 调用记录。
- 测试和截屏限于独立 AI 测试桌面。应用账户和授权凭据留在其受保护的存储中。项目文件、日志和截图仅使用合成测试数据。

现在从当前节点的终端能力和 Fedora 实测开始。遇到环境阻塞时，先完成能实际完成的部分，再把具体错误、已验证的结果和唯一需要用户处理的下一步写清楚。

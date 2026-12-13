# AgentOS MCP Console 0.2.7 · CE 实验

在 Studio 的「底层诊断」里点「CE 实验」，再点「运行实验」。四张卡片可以切换轮次。蓝色方块表示留下的位置，空心方块表示本轮排除的位置。界面把位置从 1 开始编号，原始报告和二进制文件从 0 开始计数。

## 如何读懂四轮结果

|轮次|自制计数器|本轮结束后留下的位置数|判断依据|
|---|---:|---:|---|
|首次查找|42|8|64 个数里有 8 个相同，单次匹配还不能确定目标|
|继续筛选|37|3|仅保留上一轮候选中变为 37 的位置|
|锁定候选|51|1|剩下一个可能的位置|
|换值复核|29|1|最后一次换值验证了同一位置|

每个样本有 64 个小端无符号 32 位数。每次换值都安排了额外的相同数字，只从上一轮的候选中筛选才能排除它们。第四轮只用于复核。负例测试会故意改坏最后一轮，并测试把全部命中换到错误位置，二者都必须失败。

点击「打开练习目录」可查看四份 256 字节的 .bin 和一个纯标签 AgentOS.CT。标签里只有编号、描述和组标题。Studio 不接收外部表、路径、进程或任意脚本。每次加载会校验五个文件，修改后需重新运行实验。建议对副本做练习。

## 三项集成的范围

- Windows 检查 PATH 与 Program Files 下的 x64 主程序，并识别本次下载的特定 7.7 下载器。只对文件做元数据或哈希核对。主程序缺失仍显示缺少程序。下载器本身无法证明主程序安装成功。
- Linux 图形界面只在 AgentOS-Research-025 的临时环境中检验 wleeaf 1.3.1 主窗口和配套教程首页的实际绘制。未操作教程后续关卡。
- cescan 运行帮助页和固定 Lua 算术样例。Lua 依据同一生成规则重建 64 个数字的四轮数据，计算交集并校验金额 5563 分。四轮筛选是受控算法练习。没有调用外部进程扫描功能，也没有对 ERP 或游戏做操作。

常规自检独立保留三项许可审核状态。控制台和默认网关的核心逻辑使用 Rust。两个内嵌 Bash 脚本负责固定环境准备和运行，Linux 隔离启动器用 C 连接 Landlock 和 seccomp。准备时按 SHA-256 校验 37 份 Debian 依赖及最终归档。自检仅解包到临时目录。运行环境要求 nobody、cc、dpkg-deb、tar、sha256sum、timeout、xargs 及支持上述隔离接口的 Linux 内核。隔离失败会停止。

依赖归档位于本机 %LOCALAPPDATA%/AgentOS-Discovery-Lab/ce-027/assets。若缺失，展开「运行条件与许可」并点击「准备 Linux 依赖」即可校验或联网准备。既有社区发行包只读复用 research-025/assets/ce-review/cheat-engine-linux_1.3.1_amd64.deb，SHA-256 为 767d0688128ab022d3029b13f22151b76e8677ca76a6244efc3b287f01de0770。依赖按钮不安装发行包。实验结果和自检结果分别位于 diagnostics-027/ce-reports 与 diagnostics-027/reports。

## MCP

默认 Pilot 网关通过 diagnostics.latest 向获准的 Studio、Codex、DeepSeek 身份返回状态。工具只读且不收参数。ceLab 有独立的时间、状态和计数。只有实验时，外层 target 是 ce，常规 results 为空。已有常规报告时，损坏的最新 CE 记录会使 ceLab 缺席，不回退旧的成功报告。网关不返回文件路径、运行细节或自由文本，不启动实验。许可状态继续由常规诊断报告单列。

## 复验

在配置好 Windows Rust 工具链和 Node 的源码根目录运行下列命令。将 $drop 指向已配齐 WebView2Loader.dll 和辅助程序的发行目录，$proof 指向本次测试的新目录。客户端自检会启动专用 WSL。网关测试使用隔离的临时身份和环回 HTTP。

```powershell
npm.cmd ci --prefix offline/ui
npm.cmd run build --prefix offline/ui
cargo build --release --locked --manifest-path offline/studio/Cargo.toml
cargo build --release --locked --manifest-path pilot/gateway/Cargo.toml
cargo test --release --locked --manifest-path offline/studio/Cargo.toml
node.exe pilot/checks/studio.mjs "$drop/AgentOS-Studio.exe" "$proof/studio" --diagnostics-only --ce-lab
& ./pilot/checks/ce-files.ps1 -Directory "$proof/studio/samples"
$env:AGENTOS_TEST_STUDIO_REPORT = "$proof/studio/diagnostics-report.json"
$env:AGENTOS_TEST_CE_REPORT = "$proof/studio/ce-report.json"
cargo test --release --locked --manifest-path pilot/gateway/Cargo.toml -- --nocapture
```

## 上游资料

[官方 CE 下载](https://www.cheatengine.org/downloads.php) · [官方 CE FAQ](https://www.cheatengine.org/faq.php) · [社区发行包](https://github.com/wleeaf/cheat-engine-linux/releases/tag/v1.3.1) · [官方 7.5 的表格式](https://github.com/cheat-engine/cheat-engine/blob/59930b596dabbd83e37191e4a58e72f09a9beb75/Cheat%20Engine/OpenSave.pas#L385-L419) · [组标题序列化](https://github.com/cheat-engine/cheat-engine/blob/59930b596dabbd83e37191e4a58e72f09a9beb75/Cheat%20Engine/MemoryRecordUnit.pas#L1955-L1963)

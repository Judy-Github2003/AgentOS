# 复现 AgentOS 0.2.8

本次使用 Windows x64、Rust 1.100.1、stable-x86_64-pc-windows-gnullvm、LLVM MinGW、Node 24、PowerShell 7 与 WebView2。Rust 与 Node 依赖使用各自锁文件。

1. 在 offline/ui 依次运行 npm ci 和 npm run build。单独复验前端脚本所需的 jsdom 安装方法见 tests/tool-center.cjs 开头。
2. 在 adapters/kanboard-028 运行 cargo test --locked，再运行 cargo build --release --locked。将 agentos-kanboard.exe、verify-row.cjs 放在本地实验目录的 bin 下。SQLite 校验端使用标准安装路径的 Node.js 24。
3. 在 offline/studio 下运行 cargo test --release --locked，然后 cargo build --release --locked。此轮发布使用 CARGO_PROFILE_RELEASE_OPT_LEVEL=1、CARGO_PROFILE_RELEASE_DEBUG=0 和 CARGO_PROFILE_RELEASE_STRIP=debuginfo。运行时 AgentOS-Studio.exe 和 WebView2Loader.dll 应在同一目录。原有客户端模块仍使用旧发行目录内校验过的 agentos.exe、agentosd.exe、agentos-pilotd.exe、agentos-acp-generator.exe、mall 和 licenses。不要覆盖旧版。
4. 在独立 Windows 实验账户中，目录 %LOCALAPPDATA%/AgentOS-Discovery-Lab/integration-028 简称实验目录。准备 PHP 和 Kanboard 的组合脚本为 prepare.ps1，已经建立的实例会拒绝重建。运行启动看板实验.cmd 后通过 healthcheck.php 核实服务。business.mjs 只应在新合成实例或指定新操作号时执行一次。业务日期和项目内容均不依赖真实系统。
5. 浏览器、合约、平台探针分别按对应 README 安装到实验目录 browser、contracts、platform。将 browser/status.mjs、runtime.mjs 和 extension 文件夹复制到本机 browser/live 以供前端实调。在新的环境完成对应合成验收后，再按同样的证据流程生成入口指纹。不要用改哈希的方式跳过校验。原始证据及其摘要随源码保留，跨机器重建可能更改二进制摘要。
6. 完整集成测试需要本机的合成项目、原始两条合成任务、可用 MCP 和一个空闲的 18286 端口。在 offline/studio 运行 cargo test --release --locked isolated_checks -- --ignored --nocapture --test-threads=1。仅选择这个用例，避免启动历史的其他发行版实验。它会在临时目录下测试路径、只读设置、实调、独占启动和停止。窗口验收使用 uiqa/run.ps1，默认从实验目录 studio-build/release 取编译件。
7. 工具管理只允许受控预览服务的本窗口句柄启动和停止。已知扩展或可执行程序的文件哈希变化后，受控测试会报告版本不匹配。其他可配置的命令行工具仅在用户点测试时运行其版本或帮助参数，选择路径时请使用受信任的程序。

Kanboard 包 SHA-256 为 67ee2e7c365b0493a48d0c5d1fb00b20277be3bffe7c878f2462af742561669e。PHP 8.3.37 NTS x64 包 SHA-256 为 38808a798485e1c0938dfcce7e942131415fc6c7834f83a5a85a4c4edb5539d6。服务固定为回环 18285，Rust 预览为 18286。第三方源码及运行时不捆绑在 Studio 发行包中。

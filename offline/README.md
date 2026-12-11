# AgentOS Studio / Debian Core

本目录包含离线实验交付的源码。终端用户入口见 [QUICKSTART.md](QUICKSTART.md)。

## 构建

在具备 Rust、SQLite 开发库、rootless Docker、Python、gpgv 和 Debian 软件源访问能力的 Linux 构建机上运行。Cargo 离线构建前须联网取好锁文件指定的 crate。构建机可以访问网络，客户环境通过本地签名包导入。

```sh
bash offline/build/acquire.sh "$BUILD_CACHE/debian"
bash offline/build/build-payloads.sh "$BUILD_CACHE"
bash offline/build/rootfs.sh "$BUILD_CACHE" "$OUT/install"
python3 offline/build/package_inventory.py "$BUILD_CACHE/debian" "$OUT/install/metadata"
```

Windows 上执行 `npm ci` 和 `npm run build`（工作目录 `offline/ui`），再以 Rust release 模式分别构建 `offline/host/Cargo.toml` 及 `offline/studio/Cargo.toml`。本次 Studio 使用 Rust 1.100.1 Windows gnullvm 与 llvm-mingw 20261202，host 使用 Windows GNU target。将三个 EXE 以及 Studio 输出目录的 WebView2Loader.dll 放在 `install/windows`。升级包中的 `linux/agentos-core` 取自 `payload/0.1.1`。

`offline/build/sign_bundle.py DIRECTORY KIND VERSION --key KEYFILE` 使用独立存储的 32 字节 Ed25519 私钥签署文件清单。Windows 客户端信任的原始公钥位于 `host/lab-public-key.hex`。新的构建身份需要先更新公钥并重建 Windows 客户端。实验私钥不进入源码或交付包。

## 实现范围

Rust 实现 Linux Core、stdio 桥、Windows 管理命令、Tauri 宿主。React/TypeScript 提供 Studio 界面。Rust 更新程序负责 Debian 内的版本切换和 SQLite 快照，Windows Rust 管理端先校验签名。Python 用于构建和 SDK。agentosd.exe 按操作启动，常驻服务与模块管理待后续实现。Core 当前的业务读写为本地日志。已编译的 P1 ERP Runtime 单独存放，未配置 ERP 凭据。

`checks/mcp-smoke.mjs` 从 Windows 拉起实际 CLI，协商 MCP，验证幂等写入、冲突拒绝和记录读回。参数依次为 CLI 的路径、操作 ID、write 或 read、预期版本。

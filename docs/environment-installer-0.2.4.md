# AgentOS 0.2.4 工具链安装器

Studio 的「环境与组件」先按 Windows 或选定 WSL 发行版扫描。根据组件或用途生成安装计划后，可以检查版本、来源、许可、依赖、权限、下载体积和相关事务。点击确认后才执行安装。计划只可批准一次，15 分钟后过期。安装结果可在历史和环境快照查看。

## Windows 管理工具

Windows x64 的版本锁在 [installers.json](../offline/studio/environment/installers.json)。固定制品对应 Clang/LLVM-MinGW、Rust/Cargo/Rustup、CMake、MinGit、CPython、Node/npm、pnpm、Temurin JDK、Maven 和可选 Frida Python 库。MinGW 提供 C 和 C++，独立复验会编译、运行仓库自有的最小程序。Rust 复验使用固定的 Windows GNU LLVM 目标和同一 MinGW 链接器。此模式提供 GNU ABI 工具链，要求 MSVC ABI 的项目需要独立安装其工具。

文件写到当前用户的 AgentOS 专用版本目录，保留原有系统和用户工具的 PATH。Rustup 使用专用 CARGO_HOME、RUSTUP_HOME，隔离 venv 中的 Frida 只检查库导入与版本。第三方许可按版本锁记录。LLVM-MinGW 所含的 LLVM、MinGW-w64 和其他组件还应查阅实际发行归档随附的许可证。Windows 安装记录包含发布前后的版本复验、退出码和受限日志。已验证的 0.2.3 JDK、Maven、Node 路径可以只读复用。

### 制品核验

- GitHub 项目使用固定的官方发布资产、资产大小和发布 SHA-256。CMake 的 SHA-256 同时来自 Kitware 的发布校验文件。
- CPython 来自 Python Software Foundation 的官方 NuGet 包。记录 SHA-256 前独立比对了 NuGet 目录给出的 SHA-512 和文件大小。[Python Windows 文档](https://docs.python.org/3.13/using/windows.html#the-nuget-org-packages)
- Rustup 按操作系统分别固定启动程序；Rust 编译器版本共享固定官方发行清单。Rustup 的下载机制核验工具链发行清单中记录的组件哈希。[Rustup 下载说明](https://rust-lang.github.io/rustup/installation/other.html)
- Frida Python wheel 使用 PyPI 版本元数据中的 SHA-256，只安装到专用 venv。[Frida 版本元数据](https://pypi.org/pypi/frida/17.5.1/json)

## WSL 软件仓库

Debian 使用 APT，Fedora 使用 DNF。版本随选定发行版的签名仓库解析，并在审批时固定事务和版本。审批后重新解析，事务变化时要求重新查看。软件包适配器拒绝移除、升级和替换既有包的预览，仓库和软件包验证保留在系统包管理器。安装后用包管理器记录和本地版本命令复验。Distro 工具偏好目标系统的安全更新仓库。已安装的系统包由发行版自行管理。

对于非 root 的发行版默认用户，只有当该用户已经具备可用的 sudo 授权才执行审批的事务。控制台不获取密码。没有仓库索引或包不适用于目标发行版时，需在该发行版按官方说明刷新元数据后再预览。其他 WSL 用户发行版继续接受扫描。Docker Desktop 内部发行版不会被用作安装目标。

Linux Rustup 使用仓库中经过校验的 curl 与 CA 证书，以及独立用户版本目录。安装程序和工具链清单均在下载后核验，失败的暂存目录自动清理。包管理器事务可能触发发行版维护钩子，因此没有自动整事务回滚。高级研究工具安装与内核、接口、权限诊断分开。CE 和 Docker daemon 保持人工处理。

## 可重复测试

Windows 工具链包含不会修改环境的单元测试，覆盖安装依赖顺序、取消未批准的计划、Windows 路径校验、APT/DNF 版本事务，以及 WSL 混合编码输出。请在仓库的 Windows Rust 构建环境运行。

    cargo test --release --locked --manifest-path offline/studio/Cargo.toml installer::

另有一个默认忽略的联网安装验收。运行前选择本轮单独创建的 Windows 用户级管理范围或确切的 Debian/Fedora 测试发行版。运行会执行经过计划审批的实际安装，输出原始计划和回执。

    $env:AGENTOS_024_INSTALL_SMOKE = 'debian'
    cargo test --release --locked --manifest-path offline/studio/Cargo.toml installer::live_acceptance::toolchain_install_live -- --exact --ignored --nocapture

已定义的验收范围为 windows、windows-extra、debian、debian-build、fedora 和 linux-rustup。其他目标名称一律不参与实装测试。

Windows Frida 验证可运行 [自有进程测试](../pilot/checks/frida-owned-smoke.py)。测试脚本自行启动和关闭一个 Python 进程，只附加到该进程并核对固定消息。

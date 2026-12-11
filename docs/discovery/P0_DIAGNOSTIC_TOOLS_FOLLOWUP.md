# Frida 与 Cheat Engine 的自有样例实测

2026-12-11，Fedora 45 WSL2，普通用户 UID 1000。两个测试均使用可审查的 Rust 样例。测试目标和预期字段在运行前已确定。

## D · Frida Gum

从上游 Linux x86_64 devkit 静态链接 Gum 17.31.1，通过其 C ABI 在自有程序内运行。连续五次新进程各枚举到六个模块，找到本程序。对固定 Rust 函数输入 2、4、7，每次得到三次入口及 7、13、22 三个返回值，读到自有区域内 24 个预期字节。解除 hook 后再次调用，计数保持原值。程序拒绝额外参数。[样例](../../probes/owned-diagnostics/gum_self.rs) · [逐轮回执及构建摘要](evidence/frida-gum-embedded.json) · [上游版本](https://github.com/frida/frida/releases/tag/17.31.1) · [Gum API](https://frida.re/docs/gum-api/)

复现时下载相同 devkit，核对回执中的 SHA-256，解包后以该目录作为 rustc 的原生库路径。使用 x86_64 Linux glibc 工具链，以 `--edition 2024 -D warnings -C force-frame-pointers=yes` 编译样例，并链接系统的 m、resolv、atomic、dl、rt 与 pthread。运行生成的无参样例，退出码 0 表示所有断言通过。这个结果支持在自有可插桩程序中选用 Gum。Stalker、外部附着和第三方应用的运行代价需要独立证据。

## E · Cheat Engine Linux 社区实现

实际运行 wleeaf/cheat-engine-linux 1.3.1 上游 AppImage 自带的 `cescan` 与 `libcecore`，采用命令行。自有 Rust 子进程公布一页 4096 字节合成数据，并对当前测试父进程作进程级许可。系统 Yama 设置始终为 1。目标只接受自行更新和结束两种指令。外部工具只读这一页。[Rust 样例](../../probes/owned-diagnostics/ce_page.rs) · [上游版本和制品](https://github.com/wleeaf/cheat-engine-linux/releases/tag/v1.3.1)

| 外部检查 | 实测页内偏移（字节） |
| --- | --- |
| 唯一字符串、整数、连续双字段结构 | 64、128、128 |
| 指向该整数的指针存储位置 | 192 |
| 不存在的标记 | 0 个匹配 |
| 应用自行更新后的原整数、新整数、未改邻字段 | 0 个匹配、128、132 |

八项实测全部符合预期，外部写入次数为 0。证据使用相对偏移以支持跨 ASLR 运行复核。数据变化位置已经验证，写指令归属和访问断点尚未进行运行时验证。官方 Cheat Engine 桌面 GUI 及第三方 MCP 均未用于这组实验。商业选型维持独立工具评估，产品的默认适配层为 Rust。[八项原始回执](evidence/cheat-engine-owned-page.json) · [上游与许可区分](P0_LICENSE_AUDIT.md)

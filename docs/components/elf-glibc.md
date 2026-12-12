# ELF / glibc / readelf / objdump

手册版本 0.2.4。

## 用途与边界

检查拥有或获准调试的 ELF 文件架构、Build ID、链接解释器和符号来源。PE 或 Mach-O 文件使用对应格式工具。

## 支持范围与安装版本

Linux 常见 ELF。运行时实际 glibc 版本查 getconf；被分析文件版本需单独记录。

binutils 由选中的 Linux 发行版计划固定版本；glibc 随发行版维护，避免单独替换系统动态链接器。

## 前置检查与权限

保存样例 SHA-256 与构建 ID；区分 strip 后的符号缺失、动态符号和所有符号。普通文件读取权限即可。

## 最小可运行示例

    readelf -h /bin/true
    readelf -l /bin/true
    readelf -n /bin/true
    objdump -f /bin/true

## 预期结果与排查

输出 ELF class、机器架构和段。Build ID 或解释器可能缺失。读取失败时检查文件格式、是否能读取及工具架构。

## 性能与安全

常规静态读取开销主要取决于文件大小。对未知来源目标先做静态读取，使用 readelf 解读解释器。

## 许可证与再分发

GNU binutils 与 glibc 包的许可证分别从发行版版权文件读取；glibc 部分以 LGPL 条款发布，保留包自带通知。

## AgentOS 集成

Guest Probe 记录 glibc、readelf 和 objdump。进一步检查 [Uprobe](uprobe.md) 或 [动态装载器](ld-preload.md)。

## 证据状态

**source-reviewed**。命令依据 GNU 文档与 Guest Probe 源码复核；各发行版精确版本与样例输出从实机快照读取。

[上游文档](https://sourceware.org/binutils/docs/binutils/readelf.html) · [补充上游资料](https://www.man7.org/linux/man-pages/man8/ld.so.8.html)

# LD_PRELOAD / 动态链接装载

手册版本 0.2.4。

## 用途与边界

确认自有、普通权限的动态 ELF 是否通过预期装载器启动。先判定 ELF 类型与解释器，再决定是否运行仓库的专用样例。

## 支持范围与安装版本

Linux glibc 环境。静态 ELF 与不同 libc 另行检查；记录实际 ABI。

依赖 glibc 和本机 C 编译器，按发行版包锁定。测试范围限定在一次性样例目录。

## 前置检查与权限

核对文件为自己编译的样例。检查解释器、普通启动基线与当前 UID。避免在已有业务进程施加环境变量。

## 最小可运行示例

    getconf GNU_LIBC_VERSION
    readelf -l ./sample | grep -E 'INTERP|interpreter'
    ./sample

## 预期结果与排查

看到 glibc 版本、解释器与样例正常输出。要验证装载行为时，运行环境页对应自有样例并对比普通输出与库标记；不匹配则留诊断记录。

## 性能与安全

同一普通样例跑加载前后的多轮计时。装载器状态只在自有样例作用域使用，系统装载配置保持原样。

## 许可证与再分发

glibc 和样例依赖以实际软件包许可为准。

## AgentOS 集成

环境管理把 glibc 静态诊断和自有动态 ELF 比较分开；[Guest Probe](../../offline/studio/environment/guest-probe.sh)。

## 证据状态

**source-reviewed**。自有样例代码已检查；最终动态装载结果仅以本轮原始探测回执为准。

[上游文档](https://www.man7.org/linux/man-pages/man8/ld.so.8.html) · [补充上游资料](https://sourceware.org/binutils/docs/binutils/readelf.html)

# C / C++ / ABI

手册版本 0.2.4。

## 用途与边界

编译原生小样、C 库和 Rust FFI，核对符号导出、数据布局和内存归属。已有纯 Rust 接口时保留 Rust 实现。

## 支持范围与安装版本

Windows 与 Linux 的 ABI 分开记录。Windows x64 有对应调用约定；Linux 例子需要实际 C/C++ 工具链。

Linux 使用目标发行版的固定包。Windows 使用已批准的编译器计划。C++ 对外 FFI 暴露显式 extern C 接口。

## 前置检查与权限

记录编译器 target、C Runtime、结构体对齐、语言链接方式和分配释放责任。先在全新样例目录验证。

## 最小可运行示例

    printf '%s\n' '#include <stdio.h>' 'int main(void) { puts("agentos-abi-ok"); }' > sample.c
    cc -Wall -Wextra sample.c -o sample
    ./sample

## 预期结果与排查

输出 agentos-abi-ok。找不到标准头时检查工具链 Sysroot。链接符号缺失时分别检查导出名、架构和目标 ABI。

## 性能与安全

记录编译耗时与运行时开销；跨边界分配与复杂对象序列化单独测量。仅运行自己编译的样例。

## 许可证与再分发

按 GCC、Clang 或 MSVC 产物及各链接运行库的许可证记录分发条件。

## AgentOS 集成

Build 和 Discovery 检查 C 编译器；[Clang / CMake](clang-llvm-cmake.md) 继续验证链接。

## 证据状态

**locally-tested**。Windows x64 的 Clang 23.1.7 将 C 生成的对象与 C++ 主程序链接，样例输出 agentos-c-and-cpp-42。上方 POSIX 命令按 Linux 目标复测。

[上游文档](https://learn.microsoft.com/en-us/cpp/build/x64-calling-convention) · [补充上游资料](https://clang.llvm.org/docs/CommandGuide/clang.html)

# Clang / LLVM / CMake

手册版本 0.2.4。

## 用途与边界

定位从配置、生成、编译到链接的失败层。适用于原生 Adapter、样例构建和发现工具。

## 支持范围与安装版本

Windows / Linux。按实际 CPU、Sysroot 和目标 ABI 固定版本。Windows Generator 使用 LLVM MinGW 20261202 工具链。

目标环境用发行版包或通过已批准的便携安装器。将 Clang、LLVM、CMake、生成器和链接器分别锁定。

## 前置检查与权限

检测 clang --version、CMake 生成器和链接器路径。查看 CMakeCache.txt 后决定是否换一个新的构建目录。

## 最小可运行示例

    clang --version
    cmake --version
    cmake --help

## 预期结果与排查

两个版本命令成功并列出 CMake 支持的生成器。配置时找不到预期生成器则核对其实际可执行文件和架构。

## 性能与安全

不同生成器和优化配置的耗时分别比较；将第三方 CMake 脚本视为构建代码，仅使用审阅过的工程。

## 许可证与再分发

LLVM 系列常用 Apache-2.0 WITH LLVM-exception；CMake 声明 BSD-3-Clause。以所交付包的 NOTICE / LICENSE 为准。

## AgentOS 集成

Build 档案全链路报告 CMake、LLVM 和编译器；Windows 版本从 [安装锁](../../offline/studio/environment/installers.json) 读取。

## 证据状态

**locally-tested**。Windows LLVM 链接实际生成 0.2.4 ACP Generator。CMake 项目配置、跨架构和 Linux 版本另验。

[上游文档](https://clang.llvm.org/docs/CommandGuide/clang.html) · [补充上游资料](https://cmake.org/cmake/help/latest/guide/tutorial/index.html)

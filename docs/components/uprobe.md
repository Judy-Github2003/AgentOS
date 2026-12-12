# Uprobe / Uretprobe

手册版本 0.2.4。

## 用途与边界

定位自有动态 ELF 中准备验证的函数、架构和 Build ID。需要统计入口或返回时，先选已知调用次数的独立本地样例。

## 支持范围与安装版本

Linux 启动内核且 tracefs 可访问，普通与 WSL 内核状态分别记录。编译优化、内联和符号表影响定位。

优先用内核现有接口与发行版 binutils。探测条目单独展示，保留内核现有权限和会话状态。

## 前置检查与权限

确认样例属于实验室，保存文件哈希、Build ID 和符号表。只读取 uprobe_events 的可见性，按执行身份记录权限。

## 最小可运行示例

    readelf -n -Ws ./sample
    objdump -f ./sample
    if test -r /sys/kernel/tracing/uprobe_events; then printf '%s\n' 'uprobe interface readable'; fi

## 预期结果与排查

若样例由上一手册编译，工具输出文件元数据。接口可读只表示当前能查看。缺符号时核对静态或动态表、内联与编译选项。

## 性能与安全

进入运行测试时单独统计样例调用数和事件丢弃率。当前文档示例属于静态检查，作用域只包含拥有的已知文件。

## 许可证与再分发

Uprobe 由 Linux 内核提供，用户工具遵循自己的包许可证。

## AgentOS 集成

Discovery 文档记录接口可见性与独立样例试验分级。 [自有样例诊断 Skill](../../skills/0.2.4/uprobe-debugging/SKILL.md)

## 证据状态

**source-reviewed**。只读元数据和接口检查有源码路径；0.2.4 手册没有入口/返回探针实测回执。

[上游文档](https://www.kernel.org/doc/html/latest/trace/uprobetracer.html) · [补充上游资料](https://sourceware.org/binutils/docs/binutils/readelf.html)

# Cheat Engine / Linux 社区实现 / cescan

手册版本 0.2.4。

## 用途与边界

区分 Cheat Engine 上游发布、Linux 社区实现和单独的 cescan CLI。此处用文件与包元数据确认身份。

## 支持范围与安装版本

Windows 和 Linux 的发布方、版本、架构、许可证各自记载。可执行文件名只作为查找线索。

此项走手工来源与许可审查，产品包保持独立。研究环境具备批准后，按发布物的原始条款处理。

## 前置检查与权限

Windows 记录供应商文件版本和签名状态。Linux 记录包归属、版本来源与 SHA-256。采集需要能读到确切路径。

## 最小可运行示例

    Get-Command cheatengine-x86_64.exe -ErrorAction SilentlyContinue
    Get-Command cescan.exe -ErrorAction SilentlyContinue

## 预期结果与排查

有命中时记录路径，补充实际签名和包元数据。无输出记为当前 PATH 未命中，安装目录探测另列。内存观测需独立业务读回。

## 性能与安全

身份探查仅访问指定文件；任何后续观测限定到使用者拥有的样例和事先固定的标记值。系统防护设置保持原样。

## 许可证与再分发

官方发布条款与第三方项目条款独立，cescan 的许可证来自其确切仓库及提交。 [社区项目](https://github.com/wleeaf/cheat-engine-linux)

## AgentOS 集成

Discovery 档案单列三者。 [内存研究 Skill](../../skills/0.2.4/memory-research/SKILL.md)

## 证据状态

**source-reviewed**。只复核身份目录与官方条款，无本轮 CE/cescan 进程内观测。

[上游文档](https://www.cheatengine.org/faq.php)

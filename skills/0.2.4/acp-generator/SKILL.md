---
name: acp-generator
description: "把经授权的冻结观察转换成 AgentOS ACP 草案、MCP Schema、Rust 骨架与审阅包。"
---

# 从冻结证据生成 ACP

## 前置检查

确认目标组件、证据清单哈希、脱敏审阅、独立核验计划和源码/API 复核授权。 [Generator 使用说明](../../../pilot/acp-generator/README.md)

## 执行与复验

1. 运行 acp.discovery.validate 与 acp.discovery.import，确认每个证据条目与原冻结 SHA-256。
2. 运行 acp.draft.generate，检查证据状态、工具输入约束、目标兼容性及版本元数据。用独立临时 target-dir 构建生成骨架。
3. 分别审阅业务含义、权限、幂等、数据范围、破坏性操作和独立核验。组织公钥可信时，用 acp.package.verify 验签。签名包保留草案状态，部署由单独的业务验收流程完成。

## 交付证据

草案摘要、兼容矩阵、MCP Schema 摘要、骨架测试、六项审阅、签名回执和实际核验范围。

## 停止条件

证据不完整、来源或许可不明、目标未经授权、审阅拒绝或没有发布用可信公钥时，保留草案及发现。

---
name: mall-reliability
description: "在 AgentOS 的独立合成 Mall 环境用 Codex 和 DeepSeek 进行多轮次、并发和故障恢复验收。"
---

# Mall ACP 可靠性专项

## 前置检查

确认专用 WSL、Docker socket、实验数据根和 MCP Profile；校对模拟支付开关和 SELECT-only 验证账户。留已有数据只读基线。

## 执行与复验

1. 使用独立 run ID 和 idempotency key，分别以真实 Codex 与 DeepSeek Harness 跑最少 10 次。每个 Host 的命令、工具列表、Schema 和身份随证据保存。 [Campaign 脚本](../../../pilot/checks/mall-campaign.mjs)
2. 单独跑原键重放、并发同键与不同键和跨 Host 归属，随后在专用实验实例执行每个关键阶段的丢回应、Gateway/Runtime 重启和恢复。 [故障脚本](../../../pilot/checks/mall-campaign-faults.mjs)
3. 独立 SQL 核对订单、库存、支付、运单、收货和时间顺序。UNKNOWN 先对照账本和只读业务值，再按原键恢复或保留不确定结论。 [验证说明](../../../pilot/checks/mall-verify.md)

## 交付证据

每笔 run/Host、所有实际响应及 SQL 回执、故障阶段与状态、各样本分母、重复副作用和 P50/P95。

## 停止条件

实例或账号与专用范围不一致、模拟支付配置无法确认、UNKNOWN 缺独立可验证结果时，保留状态中断后续写入。

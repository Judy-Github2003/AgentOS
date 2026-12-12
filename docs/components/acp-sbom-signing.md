# ACP / SBOM / 签名

手册版本 0.2.4。

## 用途与边界

将冻结观察转成受控 ACP 草案、Schema、Rust 骨架、核验器与清单。适用已授权、具备独立验收证据的系统。

## 支持范围与安装版本

0.2.4 Rust CLI 在 Windows x64 实测，v1 包格式按外部可信 Ed25519 公钥复验。

从 Cargo.lock 构建 CLI。审批后由组织托管签名种子，公钥单独分发。发布件报告声明清单的覆盖范围。

## 前置检查与权限

核对冻结清单 SHA-256、目标构建、许可、数据脱敏标记和人工审阅身份。保留原证据目录。

## 最小可运行示例

    agentos-acp-generator acp.discovery.validate pilot/acp-generator/examples/inventory.system.json pilot/acp-generator/examples/inventory-evidence
    agentos-acp-generator acp.discovery.import pilot/acp-generator/examples/inventory.system.json pilot/acp-generator/examples/inventory-evidence inventory-intake
    agentos-acp-generator acp.draft.generate inventory-intake inventory-draft

## 预期结果与排查

校验单一合成冻结文件后生成禁用草案与 SHA256SUMS。遇到哈希不符、非预期文件或已存在输出路径时保留现状并诊断。

## 性能与安全

较大证据包记录总字节数、文件数与校验耗时。签名绑定审阅和精确产物，运行态发布仍需独立业务验收。

## 许可证与再分发

声明清单与 SPDX 格式的发布 SBOM 分开写明覆盖范围；签名材料和开源许可分别存档。

## AgentOS 集成

[Generator](../../pilot/acp-generator/README.md) 记录使用、审阅、签名和外部可信公钥；同轮提供真实 Mall 草案。

## 证据状态

**locally-tested**。0.2.4 Windows Generator 8 项测试。Mall 104 文件实测、两次生成摘要一致、4 契约同基线；合成库存签名与拒错钥匙实测。

[上游文档](https://spdx.org/rdf/ontology/spdx-2-3/) · [补充上游资料](https://www.rfc-editor.org/rfc/rfc8032)

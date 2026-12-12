# 通用 ACP Generator

Rust CLI 把经过授权和脱敏的冻结观察转换为可审阅的 ACP 草案。输入是工程人员整理的结构化系统规格和已经封存的证据目录。规格引用已观察的页面对象、业务实体、状态与后续获准复核的接口。生成过程读取本地文件并校验 SHA-256，保持原始证据字节。

## 构建与试用

在仓库根目录执行。

    cargo build --release --locked --manifest-path pilot/acp-generator/Cargo.toml
    cargo test --release --locked --manifest-path pilot/acp-generator/Cargo.toml

将生成的 agentos-acp-generator 加入终端 PATH，或用它的绝对路径替换下列命令。在 Windows 上程序后缀为 .exe。把示例输出放入独立目录，保留原证据目录。每个目标目录或文件名应尚未创建。

    agentos-acp-generator acp.discovery.validate pilot/acp-generator/examples/inventory.system.json pilot/acp-generator/examples/inventory-evidence
    agentos-acp-generator acp.discovery.import pilot/acp-generator/examples/inventory.system.json pilot/acp-generator/examples/inventory-evidence inventory-intake
    agentos-acp-generator acp.draft.generate inventory-intake inventory-draft
    cargo test --locked --manifest-path inventory-draft/adapter/Cargo.toml --target-dir inventory-qa-target

Mall 示例使用 [mall-023.system.json](examples/mall-023.system.json) 和已交付的 0.2.3 目录下 evidence/browser-discovery。生成的四项工具契约可以与 0.2.3 mall/acp/tools.json 作结构化 JSON 比对。规格里三段提交为引用基线。新的运行态 Mall ACP 使用各自独立的部署、适配器与验收回执。

## 输入与产物

- **冻结证据与系统规格**。证据目录使用 SHA256SUMS.txt 等清单文件，每行是 SHA-256、两个空格和相对路径。系统规格固定清单本身的 SHA-256。逐项记录截图、AX、DOM、脱敏网络元数据和人工观察。redactionReviewed 由证据负责人复核后声明。用户提供的项目文件只作为数据读入，完整性校验不会执行其中的脚本。
- **实体和工作流映射**。operations 记录状态迁移、候选接口、权限、幂等约束和独立复验计划。workflows 用操作 ID 表示顺序，entities 确定各自身份字段。指定 VERIFIED 时，必须引用清单内独立回执。生成清单保留 referenceStatus 的 OBSERVED、MAPPED、IMPLEMENTED、TESTED、VERIFIED、UNSUPPORTED 和 UNKNOWN。生成实现始终标为 SKELETON_ONLY。
- **草案目录**。manifest.yaml 使用 YAML 1.2 支持的 JSON 表示。tools.json 和 schemas 提供 MCP 工具契约，workflows 提供映射和观察，adapter、tests、verifier 提供可编译 Rust 骨架与冻结样例。独立核验器接口接收目标版本和操作引用，初始实现返回 NotImplemented。
- **迁移和来源**。compatibility.json 记录目标范围、精确参考构建、接口 Schema SHA-256、模块及迁移信息。LICENSES 和 SBOM 保存规格声明的来源和许可，以及生成骨架的直接依赖情况。生成器自己的 Rust 依赖锁在 Cargo.lock。完整目标应用的发布用 SBOM 由其维护方交付。

输入清单应包含目录中的所有文件。读取依赖包时拒绝路径穿越、文件链接、替代数据流、同名大小写冲突及超限文件。目录输出出现 INCOMPLETE 标记时，应将现场用于诊断，并使用新的输出目录重试。

## 审阅与签名

审阅人复制 [审阅表模板](examples/review.template.json)，填入对草案 SHA256SUMS 的 SHA-256、审阅人、UTC 时间和六项具体理由。通过签名流程需要每项为 approved。保留 rejected 审阅回执表示需要重新审阅。签名输入是组织另行提供、通过权限控制的 32 字节 Ed25519 种子，文件内容为 64 个十六进制字符。可信公钥由签名方单独分发，验证端需要从可信渠道取得它。

    agentos-acp-generator acp.draft.review inventory-draft review-decisions.json inventory-review.json
    agentos-acp-generator acp.package.key-public signing-seed.key publisher-public.txt
    agentos-acp-generator acp.package.build inventory-draft inventory-review.json signing-seed.key inventory-package
    agentos-acp-generator acp.package.verify inventory-package publisher-public.txt

签名绑定全部包文件、精确草案和六项评审。签名包标记为 REVIEWED_DRAFT_NOT_ACTIVATED。适配器实现、隔离执行、独立业务核验和激活审批在发布阶段进行。模板升级后重新生成、测试和审阅。既有 v1 签名包使用其外部可信公钥和已签清单核验完整性。

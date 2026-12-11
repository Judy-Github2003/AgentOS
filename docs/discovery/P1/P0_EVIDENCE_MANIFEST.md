# P0 证据冻结与复用清单

基线提交 `6524e4638470c876a6dbc90f34cfc61f9ae5374e`，共 123 个 Git blob。表中 SHA-256 按原始 blob 字节计算。独立运行本脚本可以核对版本和完整性；重建历史业务实例需要数据库、账号及相应权限。时间未单独记录的文件标注报告日或关联日。

## P0 到 P1 的复用

| P0 材料 | P1 使用方式 |
| --- | --- |
| 已冻结的联系人读取 MCP、Cargo.lock、协议说明 | 保留旧入口和契约，用新版本业务网关扩展。 |
| Odoo 采购 UI 冻结、JSON-RPC 和只读 SQL 回执 | 用于规定业务断言与原记录保护。原采购 UI 驱动不在 Git 基线中。 |
| Fedora rootless Compose 配置 | 沿用隔离惯例，Dolibarr 使用独立项目、端口、数据卷及账号。 |
| 五类探针夹具与回执 | 复用明确来源的元数据与阴性对照。原始工具、驱动和私有依赖须另行满足。 |
| 四路线基准、独立比较与分位数 | 作为已知同任务基线。各路线原始操作驱动的归档完整度不同。 |
| Dolibarr 的 P0 客户卡 | 仅作为已知范围，P1 采购盲测独立建库并在冻结后核验。 |
| 既有桌面、AT-SPI 与 MCP stdio | 旧代码留在原入口；P1 另行测试兼容和业务能力。 |

## 原始路径与 SHA-256

| 路径 | SHA-256 | 所属测试或材料 | 测试时间 | 测试结果或用途 | 独立复现条件 |
| --- | --- | --- | --- | --- | --- |
| `.gitattributes` | 9e3d3e19072ce7733b6b4c64db752e033ef5070e5210f9f55ede3aef8af54a3b | 原型工程与测试 | 无单文件运行时刻 | 基线代码、配置或测试输入 | 运行条件见原型 README 与验收记录 |
| `.gitignore` | 1a718818a808a5bb6282c9caf75d09ec8a096347e342538a12ef211c94e1a808 | 原型工程与测试 | 无单文件运行时刻 | 基线代码、配置或测试输入 | 运行条件见原型 README 与验收记录 |
| `ARCHITECTURE.md` | 4a8fc924b34c2ac843b59773b171c573873e2555fba1bfd303b37cf85d825ff6 | AgentOS-P0 架构 | 见报告内日期 | 研究、说明或验收汇总 | 按引用回执分项核对 |
| `BENCHMARK_BASELINE.md` | e94ec8915845b8cb38f9c2e6275269a275f61dc7b19522ed15a40edab90191bb | AgentOS P0 本机 WSL2 基准 | 见报告内日期 | 研究、说明或验收汇总 | 按引用回执分项核对 |
| `ENVIRONMENT_BASELINE.md` | 82f20aaf6ff8b5102fe2f1c4905d9caa4a5a95b7a799b58a6f9d07ae03cfe023 | AgentOS-P0 双节点环境基线 | 见报告内日期 | 研究、说明或验收汇总 | 按引用回执分项核对 |
| `HANDOFF.md` | 5247af1b8298c98ca4cedf45d17b1351c28dfed92ee85c9dcd629cedd2319e18 | AgentOS P0 独立桌面控制任务 | 见报告内日期 | 研究、说明或验收汇总 | 按引用回执分项核对 |
| `MCP_CONTRACT.md` | f24eaaae7dd1ffc223a8e56051b337abacd47e47c4d9afbba536e3fffe19e1f1 | AgentOS-P0 MCP 接口契约 | 见报告内日期 | 研究、说明或验收汇总 | 按引用回执分项核对 |
| `NEXT_TASKS.md` | 18e85ccc3f367fc979545e4efbbed7ae236aaa628f75e7af8a349e34cbcbf82e | AgentOS P0 后续任务 | 见报告内日期 | 研究、说明或验收汇总 | 按引用回执分项核对 |
| `P0_ACCEPTANCE.md` | 8edfca48843c45be0e354ab089c85ff11b71acc445b01f019e2e5912bd3c4d73 | AgentOS P0 验收记录 | 见报告内日期 | 研究、说明或验收汇总 | 按引用回执分项核对 |
| `README.md` | fec9ee04be68a5c523c04e7d9af742bb16fa308c9c0efa79cae21e0e6acd9462 | AgentOS P0 | 见报告内日期 | 研究、说明或验收汇总 | 按引用回执分项核对 |
| `adapters/atspi_backend.py` | 2967be2779e798b9785d6eadf111a6f955b07f362fd7f0fd6c3a2d9a5a0a29b5 | 原型工程与测试 | 无单文件运行时刻 | 基线代码、配置或测试输入 | 运行条件见原型 README 与验收记录 |
| `adapters/gtk_sample.py` | 05becdc61cc4638f310f5d0a4191693c807aa36eb64a5673454c5006526ebc4d | 原型工程与测试 | 无单文件运行时刻 | 基线代码、配置或测试输入 | 运行条件见原型 README 与验收记录 |
| `adapters/odoo-lab/Cargo.lock` | 7dd0e3a4e0fc61bdfec99146e2cb4b574d3233d637611b427e868ba1aec77b8e | Rust 单记录 MCP | 关联 2026-12-11 | 构建输入，已有 MCP 回执 | 需实验库与私有凭据 |
| `adapters/odoo-lab/Cargo.toml` | dc7ea236d6cd36b0c9204f3dd6fee44871b486c34081aa0a8c8951edd9d6c684 | Rust 单记录 MCP | 关联 2026-12-11 | 构建输入，已有 MCP 回执 | 需实验库与私有凭据 |
| `adapters/odoo-lab/README.md` | 713b6bcaa1eb0511bf68c7ae56ccbcdc747c14754ca06153157419c7c1e86bf8 | Odoo 实验联系人 · Rust MCP | 见报告内日期 | 研究、说明或验收汇总 | 按引用回执分项核对 |
| `adapters/odoo-lab/src/main.rs` | f83f392b426e8419aa39e2def46ab0d1e9a003dc52352e473a3a5a40c8e9e3a5 | Rust 单记录 MCP | 关联 2026-12-11 | 构建输入，已有 MCP 回执 | 需实验库与私有凭据 |
| `benchmarks/measure-p0.py` | fb7d828a31fc355e8e0908acbcaa37f057398c82537fbd6c32ea5365f7cf883b | 原型工程与测试 | 无单文件运行时刻 | 基线代码、配置或测试输入 | 运行条件见原型 README 与验收记录 |
| `desktop/supervisor.py` | e63e3ce8c2d9fe95e3804032833ad6872b2e8cba26ac1ebac2d256827f431bff | 原型工程与测试 | 无单文件运行时刻 | 基线代码、配置或测试输入 | 运行条件见原型 README 与验收记录 |
| `docs/AgentOS-P0-任务书.md` | 338a41eadb0e0273caddee223eeefec8b0b4102cc4676a7a45d297a9fd712f4e | AgentOS-P0：中美双节点研发环境搭建任务书 | 见报告内日期 | 研究、说明或验收汇总 | 按引用回执分项核对 |
| `docs/EXECUTION_RECORD.md` | 81ab25b3798f79121d8aafc1479d24bd639d5c33d4b078980fd7daebf7fc3da3 | AgentOS-P0 项目执行记录 | 见报告内日期 | 研究、说明或验收汇总 | 按引用回执分项核对 |
| `docs/discovery/NEXT_PHASE_PROPOSAL.md` | c11f451ef55a4837f0653799195d816f539451aee25f6b06fae1f8a206536190 | 下一阶段最值得投入的三项工作 | 见报告内日期 | 研究、说明或验收汇总 | 按引用回执分项核对 |
| `docs/discovery/P0_ACCEPTANCE.md` | 7f626b8cfce8b3a0761d99bb4e2c28e260923490aae57e894534aa7fe102d4ca | AgentOS Discovery Lab · P0 验收 | 见报告内日期 | 研究、说明或验收汇总 | 按引用回执分项核对 |
| `docs/discovery/P0_ANDROID_DEVICE_FOLLOWUP.md` | ccf1d77e1b504e2c66fb554e179dddf3fea076165275a8a138e936083d5aa42a | Android 实机 WebView 验收 | 见报告内日期 | 研究、说明或验收汇总 | 按引用回执分项核对 |
| `docs/discovery/P0_BEHAVIOR_TIMELINE.md` | 0d0b9795b8168d670588e63191e5b1f31e6d6fcc7e2c6119b38f7baea2d4e766 | 行为时间线 | 见报告内日期 | 研究、说明或验收汇总 | 按引用回执分项核对 |
| `docs/discovery/P0_COLD_ROUTES.md` | 64651b6320a99379610838da53b63fedd0753236be858d6111a4a0986f690bb5 | 同一 Odoo 联系人的四路线冷启动对照 | 见报告内日期 | 研究、说明或验收汇总 | 按引用回执分项核对 |
| `docs/discovery/P0_COMPONENT_MATRIX.md` | 7b5ab7ca30ea4aa10b5dab29378154699f6c535712fe4e0342b94ba595469db9 | P0 桌面、浏览器与 Rust 组件矩阵 | 见报告内日期 | 研究、说明或验收汇总 | 按引用回执分项核对 |
| `docs/discovery/P0_COMPONENT_RESEARCH.md` | 03843e615731f53750d101daf14e8861007adf6c605144d683f5f6b4623bbb97 | Discovery P0 · 技术路线与组件选型 | 见报告内日期 | 研究、说明或验收汇总 | 按引用回执分项核对 |
| `docs/discovery/P0_CROSS_ENGINE_FOLLOWUP.md` | 1668ff27b59461ad6c2836333baeb7e46a288eb2ce73f5d8534c2cac4292118b | Fedora 对 Windows Docker Desktop 进程的可见性 | 见报告内日期 | 研究、说明或验收汇总 | 按引用回执分项核对 |
| `docs/discovery/P0_DIAGNOSTIC_TOOLS_FOLLOWUP.md` | f7ced6913f276efb1a06b46467432aa062b8d0afb61eb6187f5da98e8895ab2e | Frida 与 Cheat Engine 的自有样例实测 | 见报告内日期 | 研究、说明或验收汇总 | 按引用回执分项核对 |
| `docs/discovery/P0_DISCOVERY_ACCURACY.md` | 7da0f8869588de6ef2f2b1354f8265c31066161941c59a8df46271e83f60b753 | Odoo 黑盒发现的独立核验 | 见报告内日期 | 研究、说明或验收汇总 | 按引用回执分项核对 |
| `docs/discovery/P0_DOCKER_INVENTORY.md` | b2e721ba6a8196c09de55c800df7538dc4037ae7a60b427214e9575025e75810 | P0 Docker 盘点 | 见报告内日期 | 研究、说明或验收汇总 | 按引用回执分项核对 |
| `docs/discovery/P0_EBPF_CAPABILITY.md` | a13c196f9b722c626ce31ce65078146a15ef5bd7347ffbe0c12f29e4d5ddbb70 | Fedora WSL2 的 eBPF 能力盘点 | 见报告内日期 | 研究、说明或验收汇总 | 按引用回执分项核对 |
| `docs/discovery/P0_ENVIRONMENT_BASELINE.md` | 54a6bc4da49ed3f32e890f255f2bd2532c9c89ee513fc621ff002231e9b7e381 | 第一阶段 · 本机环境 | 见报告内日期 | 研究、说明或验收汇总 | 按引用回执分项核对 |
| `docs/discovery/P0_ERP_LAB.md` | 8baec89132a140e516d26d1f5064d299855cfbbd1cb0aa52047ec73b5c7e6369 | 独立 Odoo 实验室 | 见报告内日期 | 研究、说明或验收汇总 | 按引用回执分项核对 |
| `docs/discovery/P0_HETEROGENEOUS_FOLLOWUP.md` | 74367ea9daabe06f091aeca6d9d26ed4e07c25a3acd03a9e02b54a3bf7c757ca | 异构 ERP 业务读取复验 | 见报告内日期 | 研究、说明或验收汇总 | 按引用回执分项核对 |
| `docs/discovery/P0_KERNEL_FOLLOWUP.md` | 1226aa10b88e7089cf33c09fdfc92e47b11dd24519f1cc5a07a7530ed2383db0 | Fedora 内核观测复验 | 见报告内日期 | 研究、说明或验收汇总 | 按引用回执分项核对 |
| `docs/discovery/P0_LICENSE_AUDIT.md` | e4c71f77c770f97ba8ff6ea74934a553a0fc3c172db6e17d2d84536063a8ff40 | P0 内核与诊断组件许可证核查 | 见报告内日期 | 研究、说明或验收汇总 | 按引用回执分项核对 |
| `docs/discovery/P0_LOADER_FOLLOWUP.md` | cc3a8c1c42340bfd2072ddd5b594710c9fad8e0e2b9bcc2746a5fdd307481a9d | 专用样例的四种 libc ABI 装载复验 | 见报告内日期 | 研究、说明或验收汇总 | 按引用回执分项核对 |
| `docs/discovery/P0_PERFORMANCE.md` | 0e51ea29e6f2d840cb67413fd786a75b35b716d1383aae90538e1cce1a90f367 | P0 性能记录 | 见报告内日期 | 研究、说明或验收汇总 | 按引用回执分项核对 |
| `docs/discovery/P0_PROBE_RESULTS.md` | 82b47f064b84bb93204bf75ea8d63be210f41102339b8b9b9f297bcce88110de | P0 自有测试探针结果 | 见报告内日期 | 研究、说明或验收汇总 | 按引用回执分项核对 |
| `docs/discovery/P0_PROCUREMENT_FOLLOWUP.md` | 565b15005fbc47ed379538343ba22e26abcc3aa30ced8fc99e853715588d8ef9 | Odoo 采购闭环与独立复核 | 见报告内日期 | 研究、说明或验收汇总 | 按引用回执分项核对 |
| `docs/discovery/P0_REACT_FOLLOWUP.md` | 2693820c0b1cd64ea36a9c75b3dea4551cf446e93bcfefab136bc0225d5f0077 | InvenTree React 库存业务实测 | 见报告内日期 | 研究、说明或验收汇总 | 按引用回执分项核对 |
| `docs/discovery/P0_REPOSITORY_BASELINE.md` | fe9734c794c3f0318e0941c11151a03bf234f3759f1c87fa406e7a89aea93a91 | 第一阶段 · AgentOS 代码基线 | 见报告内日期 | 研究、说明或验收汇总 | 按引用回执分项核对 |
| `docs/discovery/P0_SYSTEM_DISCOVERY.md` | 54a32fa2edf125117cc775db3c948e4d2f50d62095bb5367a9adafcf7bc65c1d | 黑盒探索记录 | 见报告内日期 | 研究、说明或验收汇总 | 按引用回执分项核对 |
| `docs/discovery/evidence/android-authenticated-contact.json` | 860cf9a380a86f6f058b44d66a3f1223ab22c7b8baed327a4a572eca7b897e8a | android-authenticated-contact | 2026-12-11T15:00:02+08:00 | Android 17 已登录并显示 ID 6 合成联系人、城市 | 需已授权实体机和现场步骤 |
| `docs/discovery/evidence/android-contact-screen.png` | 176f310de88a2b05804f12350098dffe1baedb88f8659ecbd1a2f5863cfa44ba | android-contact-screen | 2026-12-11（报告日） | 实体机裁片记录名称和城市 | 需已授权实体机和现场步骤 |
| `docs/discovery/evidence/android-device-outcome.json` | 932ffbf04729b54ce71c52377702534982ac6fd7f97923db4ce85f3e48a5be23 | android-device-outcome | 2026-12-11T06:55:51.479601+00:00 | 第一轮人工确认登录页，清理手机测试壳 | 需已授权实体机和现场步骤 |
| `docs/discovery/evidence/android-device-setup.json` | 014cb8d50ce694a5cd2b1f2b2f1e7f46d9c1f14f072677d9a07b157e6fe0cba6 | android-device-setup | 2026-12-11T06:54:12.437499+00:00 | 测试机由系统 WebView 提供渲染 | 需已授权实体机和现场步骤 |
| `docs/discovery/evidence/cheat-engine-owned-page.json` | 1d183f780bfe11acc312182f87b5f0158c636074d548f173ae733f67673a8493 | cheat-engine-owned-page | 2026-12-11T06:50:55.770784+00:00 | 社区 CLI 在自有一页内存八项检查通过 | 可复核回执，精确重跑需对应环境或外部驱动 |
| `docs/discovery/evidence/cold-routes.json` | 95acaa8aaa9741e2716bc98ef5a3599803f96a6f038566c092acaf7be20b0553 | cold-routes | 2026-12-11T07:02:52.386923+00:00 | 四路各 20 次，严格正确 A/B/C/D=0/20/20/20 | 可复核回执，精确重跑需对应环境或外部驱动 |
| `docs/discovery/evidence/cross-engine-followup.json` | 8c8c6b2719700a25ddef3b47fae087b2d32256d0853cf2c92cd582c39b0dc15c | cross-engine-followup | 2026-12-11（报告日） | Desktop 容器 exec/getppid/exit=1/7/1，Fedora 本地 PID 不可用 | 可复核回执，精确重跑需对应环境或外部驱动 |
| `docs/discovery/evidence/desktop-engine-followup.json` | 1189eec47e8aef2dc4038fd051c2e596126b882546d057d6c2000069bb309c1f | desktop-engine-followup | 2026-12-11T14:47:09.0368867+08:00 | 清点时容器、镜像、卷及 Compose 项目均为零 | 可复核回执，精确重跑需对应环境或外部驱动 |
| `docs/discovery/evidence/frida-gum-embedded.json` | 309e93f13e19b051a5e1155abfbb2f06a5a4ba88370a0f726fcca2498c80077b | frida-gum-embedded | 2026-12-11T06:51:06.732992+00:00 | 五轮自有进程观测成功 | 可复核回执，精确重跑需对应环境或外部驱动 |
| `docs/discovery/evidence/hetero-compose-review.json` | c0ef818d06c3afd3062d0406f44a164045caaffab2323f48a229748e8563f672 | hetero-compose-review | 2026-12-11（报告日） | 三个新增 ERP 项目配置经启动前复核 | 可复核回执，精确重跑需对应环境或外部驱动 |
| `docs/discovery/evidence/hetero-erpnext-compose.json` | 6bcb4d5a0626b900be5de28b463ae3abef00da456b102a86892a100f1a98c37e | hetero-erpnext-compose | 2026-12-11（报告日） | ERPNext 独立项目配置已复核 | 可复核回执，精确重跑需对应环境或外部驱动 |
| `docs/discovery/evidence/hetero-erpnext-independent.json` | b163d4dd3fe31809b7f9f4068e2691f26027cb82bbbaa87127329c5d0d3fedc8 | hetero-erpnext-independent | 2026-12-11T07:02:44.384496+00:00 | 官方文档 API 对照合成 BOM 的部件数量 4 | 可复核回执，精确重跑需对应环境或外部驱动 |
| `docs/discovery/evidence/hetero-erpnext-vue-frozen.json` | f7cc466eb766d835dbc293e21344be6de2d038af2c1a4cd64a442c93a6cf23e1 | hetero-erpnext-vue-frozen | 2026-12-11T07:02:44.239561+00:00 | Vue BOM 元件页面已冻结，树接口返回 200 | 可复核回执，精确重跑需对应环境或外部驱动 |
| `docs/discovery/evidence/hetero-go-api.json` | 98bffca9d8f8209e7cdcfca49b0745b31e86936a9c399f09afc296910c229291 | hetero-go-api | 2026-12-11T06:57:14.189516+00:00 | 总账业务 API 返回冻结的编码与名称 | 可复核回执，精确重跑需对应环境或外部驱动 |
| `docs/discovery/evidence/hetero-independent.json` | 132d404dfb8650bc1245bd818e752f61aa60486312dc4c85b1881fe4fce7b56e | hetero-independent | 2026-12-11T06:53:00.981893+00:00 | PHP/Java/Go 三个业务键与独立来源吻合 | 可复核回执，精确重跑需对应环境或外部驱动 |
| `docs/discovery/evidence/hetero-stack.json` | 03fcfd886599aa9a1a65df9f251daad5e40120ff75548397c9fcbda273d7974e | hetero-stack | 2026-12-11（报告日） | Go/Svelte 供应链与发布镜像证据已记录 | 可复核回执，精确重跑需对应环境或外部驱动 |
| `docs/discovery/evidence/hetero-stopped.json` | bffec20e106c694bbcd48c9bf64753433bab4712a11804ddf40e321ea1a67e20 | hetero-stopped | 2026-12-11T07:03:31.536185+00:00 | 四个补测项目的 18 个容器停止，9 个卷保留 | 可复核回执，精确重跑需对应环境或外部驱动 |
| `docs/discovery/evidence/hetero-ui-frozen.json` | 4856120e82dae24c28d5b2f044ed661c1c76f1ec1a9f5310d91aefbfab5916a5 | hetero-ui-frozen | 2026-12-11T06:53:00.689605+00:00 | 三个合成或官方演示记录经 UI 复读并冻结 | 可复核回执，精确重跑需对应环境或外部驱动 |
| `docs/discovery/evidence/kernel-followup.json` | fa0400dd305040322a8d6d66b180fa99903c5d212d15ee77426da0494fdce22d | kernel-followup | 2026-12-11（报告日） | 真实内核事件 111/111，帧指针构建入口/返回 9/9 对 | 可复核回执，精确重跑需对应环境或外部驱动 |
| `docs/discovery/evidence/lab-containers.json` | e62e1b6243972591dfe726a60c33f2aee49fe4c6c9943bea75c9a9447160f620 | lab-containers | 2026-12-11T06:29:13.850855+00:00 | 核心 Odoo 与 PostgreSQL 容器身份和版本已记录 | 可复核回执，精确重跑需对应环境或外部驱动 |
| `docs/discovery/evidence/loader-followup.json` | 2c06fd8d77a527c5d27a7a80eebf5b1cde26e38081cf109df56432d3b6eb3b19 | loader-followup | 2026-12-11（报告日） | 四线程四 ABI，基线、启用、恢复三组均通过 | 可复核回执，精确重跑需对应环境或外部驱动 |
| `docs/discovery/evidence/odoo-blackbox-frozen.json` | 0f31d9ca1ca6f5a5203d364e2cae5c965d42b5627a7235a5fc0666b50d60b743 | odoo-blackbox-frozen | 2026-12-11T14:32:16.639526+08:00 | 新建与修改联系人后冻结 UI 观察 | 可复核回执，精确重跑需对应环境或外部驱动 |
| `docs/discovery/evidence/odoo-browser-read.json` | 4a1482ccf044db00e153285b22bcc0018b5c6065d9171ec2b5ceaf9889729f72 | odoo-browser-read | 2026-12-11（报告日） | 同一详情页 30 次结构化热读 | 可复核回执，精确重跑需对应环境或外部驱动 |
| `docs/discovery/evidence/odoo-cgroup-windows.json` | f5bae8ad2c522a286638c4e66c75802babd9e86550c2ebb8057dbc8cf748d76a | odoo-cgroup-windows | 2026-12-11（报告日） | 按业务区间记录专用容器 cgroup 计数 | 可复核回执，精确重跑需对应环境或外部驱动 |
| `docs/discovery/evidence/odoo-independent.json` | 03fdd7298ad1c68032222d83fe2e72c966cfc4b52b55034a7f26ec8a037be27b | odoo-independent | 2026-12-11（报告日） | 只读 SQL 核对唯一联系人及城市 | 可复核回执，精确重跑需对应环境或外部驱动 |
| `docs/discovery/evidence/odoo-ocr-read.json` | 861f4aef394ece70b9ae39a6854da4c5dfd6429b85220689c8dc7d1373df690d | odoo-ocr-read | 2026-12-11（报告日） | 30 次热读均未同时正确识读两个字段 | 可复核回执，精确重跑需对应环境或外部驱动 |
| `docs/discovery/evidence/official-api-read.json` | 01214ee0d50f20f61d8d9b5b75e6a153048e9214c217094bbd28327d11b9e09f | official-api-read | 2026-12-11（报告日） | 正式 API 热读 30 次正确 | 可复核回执，精确重跑需对应环境或外部驱动 |
| `docs/discovery/evidence/procurement-bench.json` | 0a791ae13c64436b59eb4d3816135a0da68487b8a753bf16cb793346832c97e2 | procurement-bench | 2026-12-11（报告日） | 采购单与附件读回含恢复，B/D 各 20 次通过 | 可复核回执，精确重跑需对应环境或外部驱动 |
| `docs/discovery/evidence/procurement-official-api.json` | f7419c98510ded03c1dfd51a7c9e23e9026d67582f4b53224419391438184e3d | procurement-official-api | 2026-12-11T06:52:32.562452+00:00 | 两笔单据、价税与附件摘要吻合 | 可复核回执，精确重跑需对应环境或外部驱动 |
| `docs/discovery/evidence/procurement-sql-readonly.json` | 9bb561ae9291d0d6b686b509931ed1a99fe7152ed525444ba9252f38857c5fae | procurement-sql-readonly | 2026-12-11（报告日） | 只读事务核对两单、商品行与附件元数据 | 可复核回执，精确重跑需对应环境或外部驱动 |
| `docs/discovery/evidence/procurement-ui-events.json` | 6dc1a14bc9e6dc90713830e55f56cfbf7b63446480c26df61eb960dfbb5bb294 | procurement-ui-events | 2026-12-11（报告日） | 固定业务键的 UI 采购操作和时间线 | 可复核回执，精确重跑需对应环境或外部驱动 |
| `docs/discovery/evidence/procurement-ui-frozen.json` | 90a2ff10d50fa876163c19bee1f053e40de2953f4b8b7cbe504dddef30fb6906 | procurement-ui-frozen | 2026-12-11T06:52:11.989788+00:00 | 两张确认采购单和附件的界面预期已冻结 | 可复核回执，精确重跑需对应环境或外部驱动 |
| `docs/discovery/evidence/react-inventory.json` | 647b60c51ebac2682a16891861bd8701f6e29832577f3e365006f6bb721f650f | react-inventory | 2026-12-11T07:05:27.334474+00:00 | 桌面和平板实测物料一致，手机视口显示产品提示 | 可复核回执，精确重跑需对应环境或外部驱动 |
| `docs/discovery/evidence/ringbuf-selftest.json` | 458dd1941ac031ce261c81dcc53e3e68f8ac70ae5c2cc9e38fb76ed015b1eaf2 | ringbuf-selftest | 2026-12-11T14:38:14+08:00 | 自有固定标记在内核测试运行中交付一次 | 自有样例源码可构建，需相同内核与授权 |
| `docs/discovery/evidence/rust-dependency-licenses.json` | 8643752b04c5f49b2abee00f72849f8f371614f9acb0f4c17d7a241be2f2023d | rust-dependency-licenses | 2026-12-11（报告日） | 冻结 Rust 构建依赖许可声明 | 可复核回执，精确重跑需对应环境或外部驱动 |
| `docs/discovery/evidence/rust-mcp-read.json` | 274264d99cfc176515e9e95d4166642851fae3032a7f6b306aa489c5003da194 | rust-mcp-read | 2026-12-11（报告日） | 正式 MCP 客户端核对只读工具，30 次热读通过 | 源码与官方客户端步骤齐备，需已初始化的实验实例 |
| `docs/discovery/evidence/synthetic-browser.json` | 5f0b6f4d1b78538a23bdd25acbe872a9159d7e9e6f8af9a2667cdf6ed7839c0e | synthetic-browser | 2026-12-11（报告日） | 沙箱桌面与触屏模拟的合成表单读回通过 | 可复核回执，精确重跑需对应环境或外部驱动 |
| `docs/discovery/systems/ODOO_DISCOVERY.md` | 13ae6c1857f4b938b0085843732e1bed4a98e30f138c9dbbd36948695d3701db | Odoo Community 19 实验系统说明书 | 见报告内日期 | 研究、说明或验收汇总 | 按引用回执分项核对 |
| `docs/evidence/local-fedora45-wsl2.txt` | fb403c51a97bb968998282192878870ed3aab65f5560addc444cf4d8e1951372 | 原型工程与测试 | 无单文件运行时刻 | 基线代码、配置或测试输入 | 运行条件见原型 README 与验收记录 |
| `docs/evidence/wsl-p0/benchmark.json` | 96c024def73af24edd6cfed41947ad19d6d88c775f7e639524f8925a8b68023c | 原型工程与测试 | 无单文件运行时刻 | 基线代码、配置或测试输入 | 运行条件见原型 README 与验收记录 |
| `docs/evidence/wsl-p0/desktop-cli.png` | ea0b3f889e30f43bcc23e20fa93eba9e58641a64fc1f2a331351649514563636 | 原型工程与测试 | 无单文件运行时刻 | 基线代码、配置或测试输入 | 运行条件见原型 README 与验收记录 |
| `docs/evidence/wsl-p0/desktop-failure-recovery.json` | 825a4379cd5dbdf209fa58b4ea5254af03b85bf4f90f9e4ad879374f20b53891 | 原型工程与测试 | 无单文件运行时刻 | 基线代码、配置或测试输入 | 运行条件见原型 README 与验收记录 |
| `docs/evidence/wsl-p0/desktop-isolation.json` | c5024a9de765e7d88f9c2ff661f5f2f4cb8d456948ec2e87c359977898afbb0f | 原型工程与测试 | 无单文件运行时刻 | 基线代码、配置或测试输入 | 运行条件见原型 README 与验收记录 |
| `docs/evidence/wsl-p0/desktop-processes.json` | b5e5d44a628b63e45ff16fdf629e0247fdca13f73ea585e136cc9ba38fcd36de | 原型工程与测试 | 无单文件运行时刻 | 基线代码、配置或测试输入 | 运行条件见原型 README 与验收记录 |
| `docs/evidence/wsl-p0/desktop.png` | fe5bb20e7b2e122808f1616f667e45e31977e0fd0306f88c521f26411bd1fe33 | 原型工程与测试 | 无单文件运行时刻 | 基线代码、配置或测试输入 | 运行条件见原型 README 与验收记录 |
| `docs/evidence/wsl-p0/events.jsonl` | e0eaef3a3d4f3f53fea9033541c674d3ac0bd801cd12a1f0e49fede116dcd6c4 | 原型工程与测试 | 无单文件运行时刻 | 基线代码、配置或测试输入 | 运行条件见原型 README 与验收记录 |
| `docs/evidence/wsl-p0/mcp_calls.json` | f93e44b8758553ee05d3306ba457437790d840b278f34b94d62d694679aca571 | 原型工程与测试 | 无单文件运行时刻 | 基线代码、配置或测试输入 | 运行条件见原型 README 与验收记录 |
| `lab/compose.yaml` | e08e1633c8cacc2e3b07ff10826e54d4622b1a809f9bb0dfeb03a4209847cbfd | 独立 ERP 实验环境 | 关联 2026-12-11 | 部署输入 | 需固定镜像、私有初始化和测试数据 |
| `lab/heterogeneous/dolibarr.yaml` | 5f5fc222a7db8c59352f9f57fb6c7bee932edd89dbdbc5a3b0c79b6a96126de9 | 独立 ERP 实验环境 | 关联 2026-12-11 | 部署输入 | 需固定镜像、私有初始化和测试数据 |
| `lab/heterogeneous/erpnext.yaml` | f2e92bc4bd6eee785583937c7e5ed0f655c76ebc17d78930d6dc13ffabf8f38f | 独立 ERP 实验环境 | 关联 2026-12-11 | 部署输入 | 需固定镜像、私有初始化和测试数据 |
| `lab/heterogeneous/go-nginx.conf` | 095a68b8d73e1314c610190a1689fd1b89c3bc116cd77832f4706810dd7d30f2 | 独立 ERP 实验环境 | 关联 2026-12-11 | 部署输入 | 需固定镜像、私有初始化和测试数据 |
| `lab/heterogeneous/goeasyerp.yaml` | eebc86e7a1f93e9281f033d095d8918bfe849d413f2e49610f550cad273692ae | 独立 ERP 实验环境 | 关联 2026-12-11 | 部署输入 | 需固定镜像、私有初始化和测试数据 |
| `lab/heterogeneous/ofbiz.yaml` | 94e280d6f1ef89c10ff690dc242590f3c0961acedcae48fabf743f14a42415f8 | 独立 ERP 实验环境 | 关联 2026-12-11 | 部署输入 | 需固定镜像、私有初始化和测试数据 |
| `lab/postgres-init.sql` | 5c293bc828ed30b6e6e678472c4c81521d36cd53c03fbb403cfe4a6fbef7a264 | 独立 ERP 实验环境 | 关联 2026-12-11 | 部署输入 | 需固定镜像、私有初始化和测试数据 |
| `lab/react-inventory/compose.yaml` | f3f7311e999bf0cce79e4719342cd753bdcbad997aa4873342b197e9892e7df2 | 独立 ERP 实验环境 | 关联 2026-12-11 | 部署输入 | 需固定镜像、私有初始化和测试数据 |
| `lab/react-inventory/static-proxy.conf` | 8c7e12b82baaa60d2212f8082c7077df27578c0e3adc3410dab11182fd58901c | 独立 ERP 实验环境 | 关联 2026-12-11 | 部署输入 | 需固定镜像、私有初始化和测试数据 |
| `mcp/agentos_server.py` | 06c757d583759ed88e6c81cb46a5dbd48be73fc058f7cd76f0855012d36c07e1 | 原型工程与测试 | 无单文件运行时刻 | 基线代码、配置或测试输入 | 运行条件见原型 README 与验收记录 |
| `observer/atspi_events.py` | 4213bd8f518dba4edc3de89bfe7a77c5bb604e92d3275f15b59c28b3929f36c9 | 原型工程与测试 | 无单文件运行时刻 | 基线代码、配置或测试输入 | 运行条件见原型 README 与验收记录 |
| `probes/evidence/self_fixture.jsonl` | 056654c90819817f55250db9086324f5fc2ee9e5a23f9010081af475d737d09d | 自有程序自报 | 2026-12-11（报告日） | 样例事件流 | 有对应 Rust 源码 |
| `probes/lab_cgroup_sample.rs` | 33439d14af6b0c45dd52239ec61c833170d6a910de9f90ad6babd30e62eb105d | 自有探针 | 关联 2026-12-11 | 夹具或诊断源码 | 需匹配 ABI、工具链与权限 |
| `probes/loader/caller.c` | c77ea8126a7a52e301e981a466eec11140e7058147213b623114bc14d10bbf4c | 自有探针 | 关联 2026-12-11 | 夹具或诊断源码 | 需匹配 ABI、工具链与权限 |
| `probes/loader/fixture_value.rs` | e4a3b97fcbad5dd8d3c0c7d284cfd47a6860869c7a8c1a7e0e750cf7620ab07d | 自有探针 | 关联 2026-12-11 | 夹具或诊断源码 | 需匹配 ABI、工具链与权限 |
| `probes/owned-diagnostics/ce_page.rs` | 5207fc6b84bc684a3bd5edd5f266ec3d2f6dd7425cd44eae197ffa295343b0ae | 自有探针 | 关联 2026-12-11 | 夹具或诊断源码 | 需匹配 ABI、工具链与权限 |
| `probes/owned-diagnostics/gum_self.rs` | 984a26be4882f1d88d95ef4b99fa64b1a01619abe6bb1c459f5ec5ba34fc7d71 | 自有探针 | 关联 2026-12-11 | 夹具或诊断源码 | 需匹配 ABI、工具链与权限 |
| `probes/owned-loader/fixture.map` | 96020791051c57f5aa6907b316c26e5fe68e9779b66d6de27a1f45a409782cd3 | 自有探针 | 关联 2026-12-11 | 夹具或诊断源码 | 需匹配 ABI、工具链与权限 |
| `probes/owned-loader/fixture.rs` | 53711b3cc55605c2446439a4d66bc47c07d50abac29f7775994a3473604e577d | 自有探针 | 关联 2026-12-11 | 夹具或诊断源码 | 需匹配 ABI、工具链与权限 |
| `probes/owned-loader/fixture_abi.c` | f6eee316e99bd2ecf0d33cf70e5f6a8020a535f753094e484fdac9ab6e5fe893 | 自有探针 | 关联 2026-12-11 | 夹具或诊断源码 | 需匹配 ABI、工具链与权限 |
| `probes/owned-loader/fixture_dso.c` | 415479a4745d54fcb6334a02c4860c6a6c74bb854b2aae24b0dc243f811c346f | 自有探针 | 关联 2026-12-11 | 夹具或诊断源码 | 需匹配 ABI、工具链与权限 |
| `probes/ringbuf-capability.rs` | 7da51de2121c25d0ac527224594533afa598b7f61e2c569e9b1bf47fae183a0a | 自有探针 | 关联 2026-12-11 | 夹具或诊断源码 | 需匹配 ABI、工具链与权限 |
| `probes/ringbuf-selftest.rs` | faa1f2a0d3d3d0eeb8a9a72bde34d06a724fe3131192453d8c4456ee69d92e32 | 自有探针 | 关联 2026-12-11 | 夹具或诊断源码 | 需匹配 ABI、工具链与权限 |
| `probes/self_fixture.rs` | 984a4b4ce5f5ba6498684132ad6ccc0130db4252d71aa3945472b2fec2b81be0 | 自有探针 | 关联 2026-12-11 | 夹具或诊断源码 | 需匹配 ABI、工具链与权限 |
| `scripts/desktop-screenshot.sh` | b83326d7a5cc5b6c7a37126f913fb58c0a1e59330ebaeee60840b3d1df531515 | 原型工程与测试 | 无单文件运行时刻 | 基线代码、配置或测试输入 | 运行条件见原型 README 与验收记录 |
| `scripts/desktop-start.sh` | c258d588aafd44efb71eca38a3b9093cdc1aabeae2f970989a44ca12f2c9eb79 | 原型工程与测试 | 无单文件运行时刻 | 基线代码、配置或测试输入 | 运行条件见原型 README 与验收记录 |
| `scripts/desktop-status.sh` | 50db520bd8d176ede7aaa1015dae184b3885125a4350a80ebfdf0edb6ad2febd | 原型工程与测试 | 无单文件运行时刻 | 基线代码、配置或测试输入 | 运行条件见原型 README 与验收记录 |
| `scripts/desktop-stop.sh` | c67d49c4cb30a44e12d04fca4d37aaba621b4b8dca71bb865ebba8d92bea6217 | 原型工程与测试 | 无单文件运行时刻 | 基线代码、配置或测试输入 | 运行条件见原型 README 与验收记录 |
| `scripts/inspect-windows-node.ps1` | 6b9e50e1cdfd636d2eb7e3fb308d2b79bb91f84ea456eb805f23c3a4b8591c98 | 原型工程与测试 | 无单文件运行时刻 | 基线代码、配置或测试输入 | 运行条件见原型 README 与验收记录 |
| `scripts/install-fedora-p0.sh` | d02629a54ac58a44677c27f5ea4338f419b6c3443a44d8194c2509e973147ce9 | 原型工程与测试 | 无单文件运行时刻 | 基线代码、配置或测试输入 | 运行条件见原型 README 与验收记录 |
| `scripts/verify-wsl-p0.py` | 551d38bc42dba9a7295dbbb5b995dbe4208705573ae954557ec0768d67d55e11 | 原型工程与测试 | 无单文件运行时刻 | 基线代码、配置或测试输入 | 运行条件见原型 README 与验收记录 |
| `tests/mcp_smoke.py` | 100742d066cd08d905dc41cc5b15fda4dc00df603c15664a62e5f014bf93ae87 | 原型工程与测试 | 无单文件运行时刻 | 基线代码、配置或测试输入 | 运行条件见原型 README 与验收记录 |

# 版本绑定、回归和回滚

[已实测] 实验注册表按实例绑定应用和数据库镜像 ID、ERP 发布版本、前端资源与控件指纹、API、依赖锁文件、运行二进制和回归套件。每项能力带状态与来源回执。Odoo 19.0.20261203 注册 15 项后端能力，Dolibarr 24.0.4 注册 13 项，均包含 `erp.capabilities`。[Odoo 注册表](evidence/registry-odoo-p1.json) · [Dolibarr 注册表](evidence/registry-dolibarr-p1.json)

| 状态 | 含义 |
| --- | --- |
| observed | 已观察到页面、工具声明或对象 |
| correlated | 不同来源经业务标识或进程身份关联 |
| hypothesized | 存在解释，仍需可区分的实验 |
| verified | 对此固定部署有通过的业务回归 |
| needs_revalidation | 发布、前端指纹或证据不匹配，挡住新写并要求重新核验 |
| deprecated | 能力已撤回，保留既有证据和版本记录 |
| production_approved | 留给正式生产审批；P1 的两个实例均无此授权 |

## 检测及复验

- 常规启动器重新采集前端控件和资源。对每个新写请求额外检查当前镜像、文件和回归指纹；长连接中的前端快照最多复用五分钟。ERP 适配器还核对发布版本。客户端应将目前已注册的能力和实际操作结果结合使用。
- 发生漂移时先检查应用接口及字段，对新版本更新明确的版本映射，重新生成当前能力描述并用独立测试库执行回归。`scripts/p1-qualify.sh` 编译三个业务组件、实跑订单及异常路径，再为已核验的版本生成实验注册表。
- 在私有快照中移除已观察的订单金额字段后，两套实例都拒绝新的写操作。原成功键仍可重放，恢复字段后仍需重新登记。将原注册表与全新空账本配对也会拒绝写入。测试保留实际 ERP 镜像，真实版本升级留给后续演练。Odoo 的字段结构来自官方模型元数据，Dolibarr 的类型来自实际 REST 响应。[门控回归脚本](../../../tests/p1_release.py)

[已实测] P0 源码、接口和证据可在基线提交 `6524e46` 中复核。P1 使用独立的 `agentos.p1.v1` 服务。旧 Desktop MCP 在专用虚拟显示器上列出 12 项工具，`system.info` 返回 `agentos.p0.v1`，退出后专用进程数为零。旧 Odoo Rust MCP 在原实例查到冻结联系人。[桌面契约](evidence/p0-desktop-compatibility.json) · [旧 Odoo](evidence/p0-compatibility.json) · [123 个原始 Git blob](P0_EVIDENCE_MANIFEST.md)

回滚本次实验服务使用 `bash scripts/p1-lab.sh stop`，恢复使用 `bash scripts/p1-lab.sh start`。两个 P1 项目的四个容器实际完成停启，原审批订单的标准 ID、状态和金额均可读回，两个 P0 容器的启动时间相同。命名卷与私有 SQLite 均保留。代码回滚可在另外的工作树签出已审版本、编译并重做资格验证。正式业务记录的撤销需单独业务流程。[两套实例停启](evidence/deployment-rollback.json) · [Odoo 账本恢复](evidence/odoo-restart.json)

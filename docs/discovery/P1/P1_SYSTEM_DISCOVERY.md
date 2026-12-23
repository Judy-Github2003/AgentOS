# 两套 ERP 的系统发现与能力生成

[已实测] `system.discover` 在当前绑定实例上重新采集画像。`system.map` 读取最近的成功快照。整个采集只接受两个预配置实例名。输入没有任意地址、容器名、进程或探针参数。

| 层次 | Odoo | Dolibarr |
| --- | --- | --- |
| 应用发布版本 | 19.0.20261203，匹配固定 OCI 发布摘要和现场 RPC 版本 | 24.0.4，匹配固定 OCI 发布摘要、登录页和现场 REST 版本 |
| 已观察前端 | Odoo JS、登录表单控件和同源静态资源 | jQuery 3.6.4、登录控件、PHP 页面及同源资源 |
| 服务与存储 | 独立 `odoo`、`db` 两个服务，PostgreSQL | 独立 `web`、`db` 两个服务，MariaDB |
| 浏览入口 | Fedora loopback 18189 | Fedora loopback 18181 |

[Odoo 原始画像](evidence/inventory-odoo.json) · [Dolibarr 原始画像](evidence/inventory-dolibarr.json)

## 从观察到可调用能力

1. 采集器按 Compose 项目标记取正在运行的服务、镜像、端口、进程树及可读的运行库。没有权限的字段保留 `unavailable`。已知固定镜像可提供推断依据，画像保留推断来源。
2. Playwright 读取同源登录表单与前端信号，选择 Playwright、CDP 和 Docker 元数据。Linux 桌面和专用诊断程序使用独立观察实验，生命周期和资源限制见事件报告。Java、Go、Vue、React 与 H5 在本轮没有独立的采购验收记录。
3. 单变量实验在独立合成供应商上改变城市并恢复，两次重复。业务 ID、未改变的三个字段、官方 API、只读 SQL、浏览器 DOM 及网络业务读回组成对照；文件写入没有直接观测。[单变量回执](evidence/field-experiment.json)
4. Dolibarr 黑盒探索先冻结可见控件、字段与流程。另一执行者再用官方 REST 和只读 SQL 校准原生字段及权限；生成器检查冻结哈希与已验证版本后，生成工具分派、字段映射、MCP 描述和 Python 外观。HTTP 传输、会计核验与幂等语义由受审代码实现。[独立核验](evidence/dolibarr-independent.json) · [生成器](../../../adapters/dolibarr-p1/generate.py)
5. 普通 reader 在 Odoo 用官方 fields_get 读取 6 个模型的 57 个字段，在 Dolibarr 从官方 REST 读出 5 类对象的 29 个字段及传输类型。两次采集逐项一致。指纹包含这些字段结构、应用及数据库镜像和前端控件、资源。集成套件运行真实业务并生成回执，注册后可自动生成每个实例的说明书。[Odoo 字段](evidence/business-shape-odoo.json) · [Dolibarr 字段](evidence/business-shape-dolibarr.json) · [版本规则](P1_COMPATIBILITY.md)

[代码分析推断] 该流程可以在另一个获授权的测试 ERP 上复用业务建模和验证方法。[待验证] 全新产品上的人工建模成本、覆盖率、方法错误率，以及从任意页面直接合成可用适配器的成功率。本次盲测包含人工定义的业务任务及经复核的原生 API 映射。

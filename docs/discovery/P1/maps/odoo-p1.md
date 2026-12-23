# odoo-p1 实验实例说明书

本文件由已验证实例画像生成。ERP 发布版本为 19.0.20261203，API 为 Odoo 19 JSON-RPC。
部署指纹为 `41c05ede624b9e2ce8ce5cb4637a27be6f2efbffda934e703d8082c27297e592`。生产批准为 false。

## 已实测的系统组件

- 前端为 Odoo JS，入口为 `127.0.0.1:18189/web/login`。
- 后端识别结果为 Python/Odoo，数据库为 PostgreSQL。
- 选用观察器为 Playwright, CDP, Docker project metadata。
- 原生业务结构采样覆盖为 complete。

| Compose 服务 | 镜像内容 ID | 进程树样本数 |
| --- | --- | ---: |
| db | `sha256:76500a7555b1f245546af93974bb208366013cf537fa3038f0bdd493efe0c612` | 13 |
| odoo | `sha256:1fb589af0952ae7809eed51717384d6dfea2920b0cefabd8d7e4809567bb84fc` | 1 |

## 本发布的业务工具

| 工具 | 资格 |
| --- | --- |
| `attachment.get` | verified |
| `attachment.upload` | verified |
| `attachment.verify` | verified |
| `erp.capabilities` | verified |
| `product.create` | verified |
| `product.get` | verified |
| `product.search` | verified |
| `purchase_order.confirm` | verified |
| `purchase_order.create_draft` | verified |
| `purchase_order.get` | verified |
| `purchase_order.verify` | verified |
| `supplier.create` | verified |
| `supplier.get` | verified |
| `supplier.search` | verified |
| `supplier.verify` | verified |

已明确不支持的能力包括 `document.correct`, `document.get_fields`, `document.parse`, `document.validate`。

原始资料见[账户绑定下的集成回执](../evidence/gateway-odoo-p1.json)和[版本注册表](../evidence/registry-odoo-p1.json)。

# dolibarr-p1 实验实例说明书

本文件由已验证实例画像生成。ERP 发布版本为 24.0.4，API 为 Dolibarr v24 REST。
部署指纹为 `752984b0f9c4efaf92c45ff315bd3e3f945c0af02409df2195746786008ffd61`。生产批准为 false。

## 已实测的系统组件

- 前端为 jQuery 3.6.4，入口为 `127.0.0.1:18181/`。
- 后端识别结果为 PHP，数据库为 MariaDB。
- 选用观察器为 Playwright, CDP, Docker project metadata。
- 原生业务结构采样覆盖为 complete。

| Compose 服务 | 镜像内容 ID | 进程树样本数 |
| --- | --- | ---: |
| db | `sha256:d7d3f42ec59a7c3650c2037ffa4989c16c7f75790b4fd6ed47f76e407bab801d` | 1 |
| web | `sha256:07569bd99e845cb24b4aed4ec2f06eac4c05dcbe305744e14bb0d28679960a40` | 11 |

## 本发布的业务工具

| 工具 | 资格 |
| --- | --- |
| `attachment.get` | verified |
| `attachment.upload` | verified |
| `attachment.verify` | verified |
| `erp.capabilities` | verified |
| `product.get` | verified |
| `product.search` | verified |
| `purchase_order.confirm` | verified |
| `purchase_order.create_draft` | verified |
| `purchase_order.get` | verified |
| `purchase_order.verify` | verified |
| `supplier.get` | verified |
| `supplier.search` | verified |
| `supplier.verify` | verified |

已明确不支持的能力包括 `document.correct`, `document.get_fields`, `document.parse`, `document.validate`, `product.create`, `supplier.create`。

原始资料见[账户绑定下的集成回执](../evidence/gateway-dolibarr-p1.json)和[版本注册表](../evidence/registry-dolibarr-p1.json)。

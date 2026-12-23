# InvenTree React 库存业务实测

2026-12-11，Fedora 45 WSL2 上运行官方 InvenTree 1.7.5 库存管理系统、API 570 与它随版本提供的 React Web 客户端。采用现有私有无根 Docker 和 SQLite，单独使用 Compose 项目 `agentos-p0-react-inventory`，仅对主机回环发布 18147。这个样本验证库存物料页面。采购整单在独立的 Odoo 中另行验证。[Compose 清单](../../lab/react-inventory/compose.yaml) · [静态资源代理](../../lab/react-inventory/static-proxy.conf) · [官方发版](https://docs.inventree.org/en/latest/releases/release_notes/) · [前端说明](https://docs.inventree.org/en/stable/develop/react-frontend/)

实验账号通过官方 API 在空结果上创建测试物料。单独的浏览器会话使用产品登录表单，再打开物料详情。在桌面 1280×800 和触屏平板模拟 1024×844 上，界面均显示名称 `AgentOS React Lab Spacer`、内部料号 `AGOS-REACT-001` 和合成描述。页面实际挂载一个 React 根节点，两种布局的物料详情 API 均返回 200。最后用 SQLite 只读连接核对唯一行的主键 1、名称、料号、描述和可采购属性。[API、两种布局和独立数据库回执](evidence/react-inventory.json) · [上游物料 API](https://docs.inventree.org/en/stable/api/schema/part/)

390×844 触屏手机视口显示产品提示 “Mobile viewport detected”，引导用户使用原生应用，页面上登录输入框数为 0。该宽度的 InvenTree Web 物料详情没有通过。Android 实机登录和详情页截图来自 Odoo。[实机对照](P0_ANDROID_DEVICE_FOLLOWUP.md)

发行标签的 package.json 声明 React 与 React DOM 范围均为 `^19.2.7`。实际镜像中带 React DOM 与 DevTools 特征的主 bundle 含版本字串 `19.3.1`。报告保留清单范围、制品观察和业务页挂载三个口径。[发行清单](https://raw.githubusercontent.com/inventree/InvenTree/1.7.5/src/frontend/package.json) · [制品与浏览器回执](evidence/react-inventory.json)

## 本机复验

专用目录在 Fedora 的 `/home/agentos/.local/share/agentos-discovery-lab/react-inventory`。镜像固定摘要，独立数据卷保存 SQLite、应用配置和静态文件。本次通用更新入口停留在重装 Python 包，已核对镜像依赖无冲突，改用上游 `invoke migrate` 和 `invoke static` 完成初始化。初建的测试账号缺少产品用户 profile，已为该账号补建关联记录后重新登录并核验。两个容器均已停止，两个数据卷保留。复启本次已有数据集可在 Fedora 的实验用户下执行：

```sh
. ~/.local/share/agentos-discovery-lab/lab-env.sh
cd ~/.local/share/agentos-discovery-lab/react-inventory
docker compose start
```

浏览器入口为 `http://127.0.0.1:18147/web/login`。此实验验证单用户同步库存读取，未测工作队列、并发容量或该产品的原生手机应用。

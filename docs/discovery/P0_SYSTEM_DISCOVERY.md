# 黑盒探索记录

> 后续采购实验从业务界面独立冻结了两笔单据，再以官方接口和只读数据库复核。实体 Android 已验证系统 WebView 到达 Odoo 登录页。[采购实验](P0_PROCUREMENT_FOLLOWUP.md) · [实机记录](P0_ANDROID_DEVICE_FOLLOWUP.md)

**第一轮结论**　Fedora WSL2 上的 Linux Chromium 使用 Odoo 的正常界面，在专用库 `agentos_lab` 新建一条合成联系人并修改城市。关闭上下文后，桌面和模拟触屏各自重新登录，从搜索结果打开详情，均读回同一名称和城市。黑盒结果已于 2026-12-11 14:32:16（北京时间）冻结，供第二轮独立核对。

## 实际 Odoo、合成联系人

目标仅为本机 `http://127.0.0.1:18069`。首次访问通过数据库管理界面创建专用库和管理员，保持演示数据关闭，在 Apps 里对 Contacts 执行 Activate。数据库管理、应用启用和业务写入分别留痕。本轮使用普通浏览器界面、控件及经过脱敏的 HTTP 元数据；没有查阅 ERP 源码、数据库、API 文档、日志或请求正文。

| 黑盒发现 | 实际观察及边界 |
|---|---|
| 页面与入口 | 登录后可从 Home Menu 进入 Contacts。桌面可见 New、searchbox、Search Name、List View、Kanban View。新建表单可见名称、City、Save manually，以及 Sales & Purchase 等页签。 |
| 查询、创建与更新 | 以 `AgentOS P0 Vendor 20261211` 作精确业务键，第一次按名称筛选后看见明确空态。通过 New 创建联系人，随后将空的 City 改为 `P0 Harbor`。两个保存动作均有 UI 状态变化和 HTTP 200 记录。名称中的 Vendor 是测试标识，此实验验证联系人记录，尚未验证供应商财务身份。 |
| 独立读回与重复保护 | 再次运行时找到一条匹配记录，跳过创建和城市写入。新的桌面上下文重新登录，查到唯一结果并点进表单读回两个字段。搜索标签本身也显示业务键，计数仅限列表结果行或看板卡片。 |
| 移动 H5 | 390 × 844、可触摸的独立 Chromium 上下文重新登录。实际布局宽 390 CSS 像素、1 个触点。桌面搜索按钮的名称在移动布局缺失，第一次定位超时。通过带放大镜图标的唯一可见按钮打开搜索，选择 Search Name，触摸结果卡片，再次读回相同名称和城市。验证范围为真实 Odoo 页面加 Chromium 设备模拟。 |
| 网络与接口 | 界面搜索、打开记录和保存时分别观测到 `res.partner/web_search_read`、`res.partner/web_read`、`res.partner/web_save` 的路径后缀与成功响应。只保留路径、方法、状态及单调时间。其版本契约、权限模型、正式接口支持程度有待独立核实。 |
| 尚未覆盖 | 没有验证商品、采购订单、附件、跨用户权限、宿主文件 I/O 或函数调用。UI 证据不足以证明后端编程语言、数据库结构或容器内具体 PID，不能据此计算整套 ERP 的自动化覆盖率。 |

**冻结依据**　Fedora 本机文件 `/home/agentos/agentos-p0-browser.XsMhit/odoo_blackbox_frozen.json` 为 0400、17,453 字节，SHA-256 为 `0f31d9ca1ca6f5a5203d364e2cae5c965d42b5627a7235a5fc0666b50d60b743`。其中有业务步骤、初次失败和调整结果、92 条过滤后的 HTTP 元数据，以及读操作基准原始样本。专库实验账号的私有凭据文件不属于冻结证据或仓库交付。[冻结证据副本](evidence/odoo-blackbox-frozen.json)

## 独立合成页面对照

| 目标 | 访问方式 | 已证实 | 范围 |
|---|---|---|---|
| 临时回环 HTTP 合成供应商表单 | Fedora 普通用户的 Playwright 1.66.0、Chromium Headless Shell 160.0.8195.19 | 角色定位标题和按钮，标签定位文本框，读前状态为空，提交后再次打开全新浏览器上下文可以读回固定合成值 | 单页、内存保存、只允许回环来源。业务字段及文案是测试夹具自带的数据。 |
| 合成 H5 表单 | 390 × 844 CSS 像素的移动设备模拟，触摸能力启用 | 浏览器报告 1 个触点。点击改用触摸，写入与在新上下文读回成功。页面带 viewport meta 时布局宽 390；去除该 meta 后为 980 | 属于 Linux Chromium 设备模拟。实际手机、WebView 和 Odoo 移动表单单列验证。 |

两项实验均以 Linux 账号 `agentos`（UID 1000）运行。显式要求 Chromium 启用沙箱，浏览器参数未见 `--no-sandbox`。本次桌面实验的渲染器显示 `Seccomp=2`、`NoNewPrivs=1`、`CapEff=0`，内核列出三级 PID 命名空间。

## 证据位置

本机 Fedora 私有目录 `/home/agentos/agentos-p0-browser.XsMhit` 内的 `fixture_results.json` 为桌面断言与提交前后 ARIA 快照；`fixture_h5_results.json` 为窄屏验证和 60 条耗时样本；`fixture_h5_legacy_results.json` 记录未配置移动 viewport 的对照。综合时间线见 [行为时间线](P0_BEHAVIOR_TIMELINE.md)。

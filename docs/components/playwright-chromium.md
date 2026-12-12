# Playwright / Chromium / CDP

手册版本 0.2.4。

## 用途与边界

使用独立浏览器上下文复验网页工作流、截图、DOM 和无障碍树。最终业务状态用独立只读核验。

## 支持范围与安装版本

Windows 与 Linux 的浏览器组件各自锁定。0.2.3 Mall 在 Windows 使用 Playwright 1.57.0、Chromium Headless Shell 143.0.7499.4 revision 1200。Windows Chromium 哈希保存在已验收证据。

用固定 Playwright 依赖和匹配 Chromium 产物。Linux 的共享库按发行版计划安装，Browser Pack 与用户浏览器目录分开。

## 前置检查与权限

查看当前工作区 lockfile、浏览器目录、依赖和 CJK 字体，选择角色或标签定位。保留网页样例白名单。

## 最小可运行示例

    node -e "console.log(require('playwright/package.json').version)"
    node node_modules/playwright/cli.js --version

## 预期结果与排查

在已有匹配依赖的 Browser Pack npm 目录得到对应版本；缺浏览器时复查修订号和下载哈希。DOM 成功后再查业务读回。

## 性能与安全

记录浏览器冷启动、页面操作和业务整单时间。证据导出控制 URL 参数、凭据、请求体与业务数据范围。

## 许可证与再分发

Playwright Apache-2.0；Chromium Headless Shell 带 BSD-3-Clause 与第三方通知，以签出包和锁为准。

## AgentOS 集成

Browser 或 Mall 档案复验 Browser Pack 和 Chromium；[部署说明](../../lab/third-party/macrozheng-mall/README.md)。

## 证据状态

**locally-tested**。0.2.3 独立商城盲测与取证通过，记录为已验收基线。Linux 桌面和其他版本需逐项复验。

[上游文档](https://playwright.dev/docs/browsers) · [补充上游资料](https://chromedevtools.github.io/devtools-protocol/)

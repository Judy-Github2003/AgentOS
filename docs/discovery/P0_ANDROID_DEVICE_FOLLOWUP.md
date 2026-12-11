# Android 实机 WebView 验收

**第二轮已验证登录后的合成联系人。** 现场用户用专用临时实验账号正常登录 Odoo，打开联系人 ID 6，授权截取当前屏幕。采集前确认前台窗口及恢复的 Activity 均为专用 WebView Shell。原始屏幕为 1236 × 2664，裁片可直接辨认公司名称 `AgentOS P0 Vendor 20261211` 和地址 `P0 Harbor`。Odoo 官方 API 和只读 SQL 曾对同一记录独立核验。Tesseract 两种布局模式均将 P0 识为 PO。这次验证覆盖实体设备上的登录和指定详情页读回，搜索列表中选中记录和附件下载属于桌面实验。[实机业务截图](evidence/android-contact-screen.png) · [采集与清理回执](evidence/android-authenticated-contact.json) · [独立业务记录](evidence/procurement-official-api.json)

核验后已停用临时账号、轮换密码、删除其临时凭据文件，移除第二轮的 USB 映射与测试壳。系统 WebView 的提供方和版本复查与测试前一致。

## 第一轮登录页

2026-12-11，现场用户在 USB 连接的 MLY-AN00 测试机上打开专用 Chromium System WebView Shell，确认看到了独立 Odoo 的登录页。取得这条结果时，专用壳进程正在运行。实机覆盖到登录页可达并能渲染。登录后的鉴权、供应商搜索、触摸打开记录以及附件操作尚无实机结果。[设备安装记录](evidence/android-device-setup.json) · [现场观察与清理记录](evidence/android-device-outcome.json)

| 项目 | 实测结果 |
|---|---|
| 系统 | Android 17，API 37，arm64-v8a |
| 渲染提供方 | com.google.android.webview 160.0.8195.6 |
| 测试壳 | org.chromium.webview_shell，versionCode 1，versionName 9999.0.9999.9999 |
| 来源 | Chromium 官方 Android 快照 1769483，档案内 SystemWebViewShell.apk，4,952,570 字节 |
| 安装包 SHA-256 | `10076b0875ad66370c1add16a77f91aa526aa0b2ad031524fff16f854e667a5f` |
| 回环路径 | 手机 tcp:18069 经 USB 反向映射至主机 tcp:18069 |

设备初始未安装该壳，单端口映射亦为空。通过官方快照 ZIP 的范围读取仅取出测试 APK，安装后保留系统原有 WebView。自动审批拒绝了通过 ADB 启动该 Activity 并加载链接的操作，现场用户在手机端打开了测试壳和登录页。Odoo 项目在同一时间窗内记录到 `GET /web/login` 返回 200，期间桌面浏览器也请求了相同端点，日志无法独立区分这两类客户端。[Chromium 测试壳说明](https://chromium.googlesource.com/chromium/src/+/HEAD/android_webview/docs/webview-shell.md)

确认登录页后，已卸载本次安装的测试壳、移除本次建立的反向映射，并读回确认测试包与 tcp:18069 映射均已消失。清理后系统 WebView 仍为 com.google.android.webview 160.0.8195.6。

---
name: browser-runtime
description: 在 Debian 试点验收固定版本 Chromium 与 Playwright。
---

# browser-runtime

1. 按 Browser Pack 安装说明核对来源和版本，以普通用户运行并隔离临时 Profile。
2. Debian 试点运行 `node pilot/browser/check.mjs <证据目录>`，Node 和 Chromium 路径见安装说明。
3. 比较上传下载的原始字节，通过 CDP 核对中文实际字体并检查两个 Profile 的 localStorage 隔离。

相关路径见 [组件库](../../COMPONENTS.md) 和 [验收说明](../../CONTRACT.md)。

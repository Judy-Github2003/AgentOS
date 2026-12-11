---
name: offline-rootfs
description: 查找未来可复用的 Debian 镜像来源与签名材料。
---

# offline-rootfs

1. 阅读 `offline/base.lock`、`offline/build/` 与试点 SBOM。0.2 使用联网构建和集成验收。
2. Linux 只读执行 `sha256sum <载荷>` 并与已签名清单比较。
3. 将源版本、许可证和摘要记录到清单。离线部署与客户机断网测试属于后续版本。

相关路径见 [组件库](../../COMPONENTS.md) 和 [验收说明](../../CONTRACT.md)。

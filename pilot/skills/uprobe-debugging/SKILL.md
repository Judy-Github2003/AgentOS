---
name: uprobe-debugging
description: 核对自有 ELF 符号和 P0 用户态诊断证据。
---

# uprobe-debugging

1. 使用自有样本，先确认二进制格式、版本和符号表。
2. Linux 只读执行 `readelf -h -s ./owned-fixture`。
3. 记录样本摘要和符号是否存在。符号裁剪或只读环境时据实标注。

相关路径见 [组件库](../../COMPONENTS.md) 和 [验收说明](../../CONTRACT.md)。

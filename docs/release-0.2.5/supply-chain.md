# 0.2.5 构建身份与签名

## 源码与 Git Bundle

发布使用指定的 Git 提交和 tag。源码 ZIP 便于阅读和构建。Git Bundle 包含发布分支和 tag，可在独立目录检出并重算 commit 和 tree SHA。发行时记录干净工作树、构建时间、Rust 目标及锁文件摘要。复验使用 Git 内置 bundle verify 和全新克隆。 [Git bundle 文档](https://git-scm.com/docs/git-bundle)

## Windows Authenticode

正常次序为构建 EXE，按组织批准的证书进行签名，然后重算二进制摘要，再构建并审核 ACP。脚本 pilot/checks/authenticode-025.ps1 默认只读取文件签名状态和 SHA-256。组织批准证书时，显式传入当前用户证书库中的证书指纹、Windows SDK SignTool 路径和批准的 HTTPS 时间戳服务。脚本使用 SHA-256，执行 SignTool verify /pa，并检查返回的签名状态、证书指纹与时间戳。PFX 或私钥文件不进入发布目录。无获批证书的工程构建记录 NotSigned。 [Microsoft SignTool 文档](https://learn.microsoft.com/en-us/windows/win32/seccrypto/signtool)

## 独立 ACP 审核与激活

MCP 生成器从冻结证据生成处于 DRAFT 的骨架。初始运行态资格验证只开放固定的 Mall 0.2.5 隔离实验范围。候选制品在签名前绑定实际 Adapter、三仓库提交、精确兼容性、工具权限、只读核验器哈希和真实结果。八项审核决定都要绑定草案和候选摘要。独立提供 Ed25519 可信公钥后，Gateway 才可以验证并激活。测试密钥只用于本机隔离验收。停用和回滚修改本地激活指针，并重新核对签名和实际 Adapter 摘要。

测试复现脚本是 pilot/checks/acp-release-gate-025.ps1。独立平台范围为本机 18767 的 Gateway 与本轮 18867／18868 的 Mall。正式生产环境需由负责组织另行提供可信签名和审批。

发布逐文件 SHA 清单使用独立签名域。可用生成器的 release.manifest.verify 命令，传入 SHA256SUMS.txt、清单签名和预先确认的发布公钥。

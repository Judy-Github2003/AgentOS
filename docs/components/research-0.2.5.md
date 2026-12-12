# 高级组件 0.2.5 使用与分发

[自有夹具复验步骤](../../pilot/checks/research-025/README.md) 随源码交付。验收包中的《高级组件验收》与 SHA-256 清单记录了实际内核、发行版、Build ID、偏移、原始事件、期望计数及退出码。

## 能力判定

| 能力 | 需要的证据 |
| --- | --- |
| eBPF 系统调用 | 内核配置和当前权限分别记录。BTF、tracefs、BPF 程序加载各自检查。 |
| Uprobe 与 Uretprobe | 文件和函数只能选本轮编译的夹具。针对进程的动态 PMU 是独立于 tracefs 的入口。实际收到事件后确认结果。 |
| LD_PRELOAD | 进程局部加载，比较调用前后的计数、返回值和线程局部 `errno`。 |
| Frida Gum | 使用针对此程序自身的 Gum Interceptor，重复附加和分离，验证回调和退出。Gum SDK 与测试链接制品持有各自的输入与输出哈希。 |
| CE 和 cescan | Windows 官方版本、Linux 社区 GUI、社区 CLI 分开归属。只验源码及制品来源和授权，商用再分发状态按制品审核。 |

## CE 发布边界

官方 Windows 公布的 7.5 源码提交 `59930b596dabbd83e37191e4a58e72f09a9beb75` 与当前官网 7.7 二进制是两条独立来源。GitHub 发布条目没有二进制附件，已查看的源码树没有覆盖全部项目的许可证文件。AgentOS 保持 `LICENSE_REVIEW_REQUIRED`。 [官方源码](https://github.com/cheat-engine/cheat-engine/tree/59930b596dabbd83e37191e4a58e72f09a9beb75) · [官方下载页](https://cheatengine.org/downloads.php)

社区 `v1.3.1` 的固定提交为 `bec9e036ca00c83c92bcd2d5a1e0462620c7dcf9`。社区 GUI 和 `cescan` CLI 都包含于可验证的 amd64 Debian 制品。当来源不明时，应独立确认同名 `cescan` 二进制的 SHA-256 及发布归属。社区 MIT 授权覆盖仓库自身代码，制品依赖按 Qt、Keystone、libdw、Capstone、Lua 和其他实际链接关系核对。制品整体再分发继续保持 `LICENSE_REVIEW_REQUIRED`。 [社区许可](https://github.com/wleeaf/cheat-engine-linux/blob/bec9e036ca00c83c92bcd2d5a1e0462620c7dcf9/LICENSE) · [社区制品](https://github.com/wleeaf/cheat-engine-linux/releases/tag/v1.3.1) · [固定 RPM 声明](https://github.com/wleeaf/cheat-engine-linux/blob/bec9e036ca00c83c92bcd2d5a1e0462620c7dcf9/packaging/rpm/cheat-engine-linux.spec) · [Qt 授权](https://doc.qt.io/qt-6/licensing.html)

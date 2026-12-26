# 0.2.5 高级组件自有夹具

这组检查仅针对当前试验创建的 ELF 或进程，输出原始记录和可复算的输入摘要。三组脚本可在新建 Debian 13 x86-64 WSL2 或等效自有 Linux 环境中运行。

## 运行

工作目录建议位于研究环境自己的磁盘。准备 GCC、binutils、GNU coreutils 和 Bash。创建空的证据输出目录。Gum 检查需要官方 `frida-gum-devkit-17.5.1-linux-x86_64.tar.xz`。脚本会先核对锁定 SHA-256。 [Frida 17.5.1 发布](https://github.com/frida/frida/releases/tag/17.5.1)

```bash
bash pilot/checks/research-025/check-uprobes.sh /path/to/new-evidence
bash pilot/checks/research-025/check-frida-gum.sh /path/to/new-evidence /path/to/frida-gum-devkit-17.5.1-linux-x86_64.tar.xz
bash pilot/checks/research-025/check-ld-preload.sh /path/to/new-evidence
```

Uprobe 检查有两个相互独立的夹具执行。子进程在所有工作线程就绪后等待父进程，父进程核对同名 ELF 的文件身份和线程归属才设置采样。采样按线程绑定，入口和返回事件只对这次启动的夹具开启。退出码 77 表示动态 PMU 接口或其操作不可用，诊断过程保留原始错误。若环境策略禁止该方法，同一夹具可在明确授权的专用 VM 中复验。 [Linux 动态探针 PMU 接口](https://man7.org/linux/man-pages/man2/perf_event_open.2.html)

Frida Gum 检查使用本地链接的 API，回调只附加到当前程序自己的固定函数地址。三个 attach/detach 循环测量主动分离，另一个独立进程以 hook 仍启用的状态退出。LD_PRELOAD 检查使用四工作线程和自有动态库，进程退出后自动解除作用域。

## 核验基准

- Uprobe 与 Uretprobe 的单线程计数各 12，多线程计数各 48，每线程返回寄存器值与计算结果一致。预期丢失为 0。
- Gum 的正常退出路径支持 3 次反复挂接，每轮 8 次进入和 8 次返回，分离后无新增回调。带 hook 退出路径预期退出码 0。
- LD_PRELOAD 的 128 次调用前后分别检查有无包装计数与返回值、`errno` 等价性。
- CE 审核保留项目来源及精确标签、源文档哈希和已验 Debian 制品元数据，具体许可边界见 [高级组件验收说明](../../../docs/components/research-0.2.5.md)。

## 在另一台机器复核已有记录

`audit-owned.rs` 只读取文件，无须管理员权限。它不启动探针，也不连接目标机器。请先核对交付清单的 SHA-256，再在源码根目录编译。参数是**单次**测试的结果目录。

```sh
rustc --edition=2024 -D warnings pilot/checks/research-025/audit-owned.rs -o audit-owned
./audit-owned /path/to/evidence/admin
```

目录应有 `uprobe-serial.log`、`uprobe-parallel.log`、`owned-elf-provenance.txt` 和两份原始退出码。外层运行器分别将 `check-uprobes.sh` 和 `offline/studio/environment/ebpf-array.c` 对应程序的实际退出码记录到 `uprobe.exit`、`ebpf-array.exit`。不要补写缺失的回执。缺失、权限失败或结果不符的实验不计通过。

校验器检查 ELF 符号偏移、线程归属、序号、时间顺序、每次调用的参数与返回值、丢失计数及回收回执。单线程和四线程记录各在内存中生成 12 份错误副本，全部拒绝后才报告通过。原始文件不会改动。它能验证日志内部是否一致，不能证明来源真实性。临时 eBPF 数组仅核对测试程序的自检退出码，不代表验证过挂载的 eBPF 程序。

# Windows UIA 接口预留

窗口身份使用进程 ID、进程创建时间、可执行文件摘要、窗口句柄和生命周期编号。控件身份使用窗口身份、Provider 会话和 UIA Runtime ID。控件模型记录类型、Automation ID、可访问名称、边界、可用状态和焦点状态。Rust 契约见 [windows-uia-interface.rs](windows-uia-interface.rs)。

自有样例计划使用一个新建窗口，放入具有固定 Automation ID 的按钮和静态标签。先校验进程启用时间与窗口所属进程，再通过 UI Automation 枚举该窗口内的控件。重复关闭和打开窗口，检查旧身份失效。测试仅保存样例元数据，动作、截图、坐标输入和剪贴板留在各自的授权接口草案中。0.2.5 交付 Rust 接口与可编译性复验。

实际实现可通过 Windows SDK 的 UI Automation COM 和 Microsoft 的 Rust windows 绑定访问。系统接口随 Windows 提供，windows 绑定需纳入 Cargo 锁和许可证清单。 [UI Automation 概览](https://learn.microsoft.com/en-us/windows/win32/winauto/entry-uiauto-win32) · [Microsoft windows-rs](https://github.com/microsoft/windows-rs)

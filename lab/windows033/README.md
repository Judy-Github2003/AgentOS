# Windows 本机 COM 对照试验

本实验在 Windows 上的 PowerShell 7.4 或更高版本中创建仅本次测试使用的 ADODB.Recordset，操作合成库存 KIT42。数据保存在测试目录，不连接外部数据库、不打开 Office 或 PAD。这里验证的是 Windows COM 与合成业务规则，不能据此判断 Power Automate 桌面流是否获准或已经执行。

从仓库根目录运行，默认输出到当前用户临时目录下的 AgentOS-COM。可用 -OutputDirectory 指定新结果的父目录，每次使用独立的随机目录。

~~~powershell
pwsh.exe -NoProfile -NonInteractive -File .\lab\windows033\Test-WindowsCom.ps1
~~~

| 请求 | 预期结果 |
| --- | --- |
| R1、R2 | 查到 12 件，预留 3 件并核验 |
| R3、R4 | 同操作号同参数重放判重，改数量重放判冲突 |
| R5 | 库存不足，拒绝 10 件预留 |
| R6 | 预留 2 件后模拟回执丢失，读账核实已提交 |
| R7 | 模拟请求丢失，缺少回执与账目，保留 UNKNOWN，不重发 |
| R8 | 查到 7 件，与账目一致 |

每次请求都用独立的 .NET XML 解析器检查已落盘的 receipts.xml，释放 COM 对象后再核对两条记录的操作号、请求号、SKU 和数量。receipt.json 记录结果、故障注入、计数及账本摘要。失败时脚本以错误退出。

验证限于单进程内的串行合成请求。读回和写入使用不同实现，但共享同一测试账本。未验证生产系统、并发或重启后的恢复能力。

# 本地 Python SDK

[已实测] `agentos_p1.Client` 使用持久 JSONL 子进程。每个客户端持有一个 Rust Runtime，以锁保护同一连接上的请求与响应顺序。每个写入的键及角色在 Runtime 内核验。客户端不承担 ERP 写入逻辑。[源码与安装配置](../../../sdk/python/) · [两端集成脚本](../../../tests/p1_gateway.py)

在 Fedora 的实验 shell 中设置 `AGENTOS_P1_RUNTIME`、`AGENTOS_P1_ADAPTER`、`AGENTOS_P1_STATE`、`AGENTOS_P1_INSTANCE` 和 `AGENTOS_P1_ROLE`。本机安装目录和启动示例见执行记录。可通过 `PYTHONPATH=sdk/python` 从工作树使用，也可将 `sdk/python` 安装到本地 Python 环境。

```python
import os
from agentos_p1 import Client

with Client(os.environ["AGENTOS_P1_RUNTIME"]) as client:
    caps = client.call("erp.capabilities")
    card = client.call("supplier.get", {"id": 1})
    print(caps["erp_instance_id"], card["standard_id"])
```

`call` 成功时返回业务对象，业务错误抛出 `BusinessError`。调用方可通过异常的 `response` 读取机器码。`request` 返回完整封装，便于检查 `state` 及 `operation_id`。进程断开时以原操作 ID 启动同一绑定查询，恢复信息来自持久账本。

[已实测] Dolibarr 生成的 `DolibarrClient` 提供具名 Python 方法，继承同一个 Client。在额外加入 `adapters/dolibarr-p1/generated` 到 PYTHONPATH 后，可使用 `from agentos_dolibarr import DolibarrClient`。例如 `supplier_get(id=1)` 与 MCP 返回相同实例作用域内的业务 ID。生成外观使用 Python 3.10 及以上的类型注解。[生成模块](../../../adapters/dolibarr-p1/generated/agentos_dolibarr.py)

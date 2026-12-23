"""Render the validated instance inventory and capability registry as a field guide."""
import argparse
import json
import os
from pathlib import Path
from p1_inventory import SITES, atomic

def render(site):
    state=Path(os.environ["AGENTOS_P1_STATE"])/site
    inventory=json.loads((state/"discovery.json").read_text())
    release=json.loads((state/"registry.json").read_text())
    assert inventory["compatibility_fingerprint"]==release["deployment"]["compatibility_fingerprint"]
    assert release["status"]=="verified"
    system=inventory["system_model"]
    lines=[f"# {site} 实验实例说明书","",
           f"本文件由已验证实例画像生成。ERP 发布版本为 {inventory['release_version']}，API 为 {release['api_version']}。",
           f"部署指纹为 `{inventory['compatibility_fingerprint']}`。生产批准为 false。","",
           "## 已实测的系统组件","",
           f"- 前端为 {system['frontend_on_observed_page']}，入口为 `{inventory['browser']['origin']}{inventory['browser']['path']}`。",
           f"- 后端识别结果为 {system['backend']}，数据库为 {system['database']}。",
           f"- 选用观察器为 {', '.join(system['selected_observers'])}。",
           f"- 原生业务结构采样覆盖为 {inventory['business_schema']['coverage']}。","",
           "| Compose 服务 | 镜像内容 ID | 进程树样本数 |","| --- | --- | ---: |"]
    for service,data in sorted(inventory["services"].items()):
        lines.append(f"| {service} | `{data['image_id']}` | {len(data['process_tree'])} |")
    lines+=["","## 本发布的业务工具","","| 工具 | 资格 |","| --- | --- |"]
    for c in release["capabilities"]:
        lines.append(f"| `{c['tool']}` | {c['status']} |")
    lines+=["","已明确不支持的能力包括 "+", ".join(f"`{t}`" for t in release["unsupported"])+"。",
            "",f"原始资料见[账户绑定下的集成回执](../evidence/gateway-{site}.json)和[版本注册表](../evidence/registry-{site}.json)。"]
    out=Path(__file__).resolve().parents[1]/"docs/discovery/P1/maps"/(site+".md")
    out.parent.mkdir(parents=True,exist_ok=True)
    out.write_text("\n".join(lines)+"\n",encoding="utf-8")
    atomic(out.parents[1]/"evidence"/("inventory-"+site.removesuffix("-p1")+".json"),inventory)

if __name__=="__main__":
    p=argparse.ArgumentParser()
    p.add_argument("site",choices=SITES)
    render(p.parse_args().site)

"""Emit ephemeral lab reader credentials only into the receiving browser process's stdin."""
import json
from pathlib import Path
import sys

build=Path(sys.argv[1])
lab=Path.home()/".local/share/agentos-discovery-lab"
c=json.loads((build/"evidence/codex.json").read_text())["task"]["output"]
d=json.loads((build/"evidence/deepseek.json").read_text())["results"][1]["task"]["output"]
o=json.loads((lab/"p1-odoo/private/reader.json").read_text())
dv=json.loads((lab/"p1-dolibarr/private/roles.json").read_text())["reader"]
print(json.dumps({
    "odoo":{"login":o["login"],"password":o["password"],"login_url":"http://127.0.0.1:18189/web/login",
            "record_url":"http://127.0.0.1:18189/odoo/purchase/"+str(c["order_id"]),"reference":c["order"]["name"]},
    "dolibarr":{"login":"p1reader","password":dv["password"],"login_url":"http://127.0.0.1:18181/",
                "record_url":"http://127.0.0.1:18181/fourn/commande/card.php?id="+str(d["order_id"]),"reference":d["order"]["ref"]}
}))

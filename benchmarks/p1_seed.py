"""Resolve or create the single Odoo timing sample after qualifying this lab release."""
import os
from pathlib import Path
import sys
sys.path.insert(0,str(Path(__file__).resolve().parents[1]/"sdk/python"))
from agentos_p1 import Client

def main():
    if os.environ["AGENTOS_P1_INSTANCE"] != "odoo-p1":
        raise ValueError("Select the Odoo P1 deployment")
    name="AgentOS P1 Benchmark Vendor"
    city="P1 Harbor"
    with Client(os.environ["AGENTOS_P1_RUNTIME"],env=dict(os.environ,AGENTOS_P1_ROLE="buyer")) as client:
        rows=client.call("supplier.search",{"query":name})["items"]
        if len(rows)>1:
            raise ValueError("Benchmark identity is ambiguous")
        if not rows:
            ctx={"operation_id":"benchmark-vendor-v1","idempotency_key":"benchmark-vendor-v1","expected_state":"absent"}
            row=client.call("supplier.create",{"name":name,"city":city},context=ctx)
        else:
            row=rows[0]
        actual=client.call("supplier.verify",{"id":row["id"]})
        if (actual["name"],actual["city"])!=(name,city):
            raise ValueError("Benchmark fields do not match")
        print(row["id"])

if __name__=="__main__":
    main()

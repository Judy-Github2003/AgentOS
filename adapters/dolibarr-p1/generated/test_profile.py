"""Generated UI-profile regression, executed through the shared SDK and Rust gateway."""
import os
from agentos_dolibarr import DolibarrClient

def main():
    with DolibarrClient(os.environ["AGENTOS_P1_RUNTIME"]) as client:
        caps = client.erp_capabilities()
        assert caps["erp_version"] == '24.0.4'
        supplier, = client.supplier_search(query='Juniper P1 Components')["items"]
        assert client.supplier_verify(id=supplier["id"])["code"] == 'P1-SUP-JUNIPER'
        product, = client.product_search(query='P1-ALDER-12')["items"]
        assert client.product_get(id=product["id"])["name"] == 'Alder Calibration Sleeve'
    print("Generated regression passed via shared Rust runtime")

if __name__ == "__main__":
    main()

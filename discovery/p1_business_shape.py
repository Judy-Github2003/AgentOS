"""Fingerprint native business fields on the two fixed P1 labs using ordinary reader accounts.

Odoo needs Purchase and its reader without sample rows. Dolibarr first uses the
frozen blind order. Fresh installations can use the private gateway qualification
locator written after checking its approved order, matching supplier and product,
and linked attachment. Sampled values and document bodies stay out of the shape.
"""

import argparse
import datetime as dt
import hashlib
import json
import os
import stat
from pathlib import Path
import re
from urllib.error import HTTPError
from urllib.request import HTTPRedirectHandler, ProxyHandler, Request, build_opener
import xmlrpc.client

LAB = Path.home() / ".local/share/agentos-discovery-lab"
ODOO = "http://127.0.0.1:18189/xmlrpc/2/"
DOL = "http://127.0.0.1:18181"
ODOO_FIELDS = {
    "res.partner": "id name ref city supplier_rank customer_rank is_company create_date write_date",
    "product.product": "id name default_code purchase_ok type uom_id create_date write_date",
    "purchase.order": "id name partner_ref origin state partner_id amount_total amount_tax amount_untaxed currency_id order_line create_date write_date",
    "purchase.order.line": "id order_id product_id product_qty product_uom_id price_unit price_subtotal price_total tax_ids create_date write_date",
    "ir.attachment": "id name description res_model res_id type datas file_size checksum create_date write_date",
    "account.tax": "id name type_tax_use amount_type amount",
}
DOL_FIELDS = {
    "thirdparties": "id name code_fournisseur fournisseur",
    "products": "id ref label status_buy",
    "supplierorders": "id ref ref_supplier socid status total_ht total_tva total_ttc lines note_private",
    "supplierorders.lines": "id fk_product qty subprice tva_tx total_ht total_ttc",
    "documents": "filename ref size date",
}


class NoRedirect(HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        return None


class LocalRpc(xmlrpc.client.Transport):
    def make_connection(self, host):
        connection = super().make_connection(host)
        connection.timeout = 5
        return connection


def odoo_shape():
    profile = json.loads((LAB / "p1-odoo/private/reader.json").read_text())
    common = xmlrpc.client.ServerProxy(ODOO + "common", transport=LocalRpc())
    version = common.version()["server_version"].replace("-", ".")
    database = "agentos_p1"
    uid = common.authenticate(database, profile["login"], profile["password"], {})
    if not uid:
        raise RuntimeError("Odoo reader not authenticated")
    client = xmlrpc.client.ServerProxy(ODOO + "object", transport=LocalRpc())
    models = {}
    for model, fields in ODOO_FIELDS.items():
        names = fields.split()
        try:
            available = client.execute_kw(
                database,
                uid,
                profile["password"],
                model,
                "fields_get",
                [names],
                {"attributes": ["type", "relation", "required", "readonly"]},
            )
        except xmlrpc.client.Fault:
            models[model] = {"status": "unavailable_model_or_permission", "fields": {}}
            continue
        observed = {}
        for name in names:
            if name in available:
                metadata = available[name]
                observed[name] = {
                    k: metadata[k]
                    for k in ("type", "relation", "required", "readonly")
                    if k in metadata
                }
        missing = sorted(set(names) - set(observed))
        models[model] = {
            "status": "missing_fields" if missing else "observed",
            "fields": observed,
            "missing": missing,
        }
    return version, "official common.version and fields_get", models


def json_kind(value):
    if value is None:
        return "null"
    return {
        bool: "boolean",
        str: "string",
        int: "integer",
        float: "number",
        dict: "object",
        list: "array",
    }[type(value)]


def rest_shape(model, row):
    if row is None:
        return {"status": "missing_fixture_or_module", "fields": {}}
    if not isinstance(row, dict):
        return {"status": "unexpected_response_shape", "fields": {}}
    names = DOL_FIELDS[model].split()
    observed = {name: {"type": json_kind(row[name])} for name in names if name in row}
    missing = sorted(set(names) - set(observed))
    return {
        "status": "missing_fields" if missing else "observed",
        "fields": observed,
        "missing": missing,
    }


FROZEN = {
    "erp_instance_id": "dolibarr-p1",
    "supplier_id": 1,
    "product_id": 1,
    "order_id": 1,
    "attachment_name": "juniper-receipt.txt",
}
LOCATOR = LAB / "p1-dolibarr/private/gateway-shape-fixture.json"


def gateway_locator(path):
    try:
        fd = os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK)
    except FileNotFoundError:
        return None
    with os.fdopen(fd, "rb") as stream:
        attrs = os.fstat(stream.fileno())
        if (
            not stat.S_ISREG(attrs.st_mode)
            or attrs.st_mode & 0o077
            or attrs.st_uid != os.getuid()
        ):
            raise ValueError(
                "Gateway shape locator must be a private file owned by this user"
            )
        data = stream.read(2049)
    if len(data) > 2048:
        raise ValueError("Gateway shape locator is oversized")
    loc = json.loads(data)
    if (
        not isinstance(loc, dict)
        or set(loc) != set(FROZEN)
        or loc["erp_instance_id"] != "dolibarr-p1"
    ):
        raise ValueError("Invalid gateway shape locator identity")
    if any(
        type(loc[k]) is not int or not 0 < loc[k] <= 2147483647
        for k in ("supplier_id", "product_id", "order_id")
    ):
        raise ValueError("Invalid gateway fixture native ID")
    if not isinstance(loc["attachment_name"], str) or not re.fullmatch(
        r"gw-[A-Za-z0-9][A-Za-z0-9-]{0,79}\.txt", loc["attachment_name"]
    ):
        raise ValueError("Invalid gateway fixture attachment name")
    return loc


def matches(row, **fields):
    return isinstance(row, dict) and all(
        str(row.get(k)) == str(v) for k, v in fields.items()
    )


def read_fixtures(get, loc, frozen):
    sid, pid, oid = (loc[k] for k in ("supplier_id", "product_id", "order_id"))
    supplier = get(f"thirdparties/{sid}", optional=True)
    product = get(f"products/{pid}", optional=True)
    order = get(f"supplierorders/{oid}", optional=True)
    if not matches(supplier, id=sid, code_fournisseur="P1-SUP-JUNIPER", fournisseur=1):
        supplier = None
    if not matches(product, id=pid, ref="P1-ALDER-12", status_buy=1):
        product = None
    name = loc["attachment_name"]
    if frozen:
        reference = {"ref": "PO2612-0001"}
    else:
        # The gateway qualification suite uses the filename stem as its run ID.
        packed = json.dumps(
            ["lab", "dolibarr-p1", name[:-4] + "-order"], separators=(",", ":")
        )
        reference = {
            "ref_supplier": "AGOS-P1-" + hashlib.sha256(packed.encode()).hexdigest()
        }
    if not matches(order, id=oid, socid=sid, status=2, **reference) or not isinstance(
        order.get("ref"), str
    ):
        order = None
    line, attachment = None, None
    if order is not None:
        lines = order.get("lines")
        if isinstance(lines, list):
            line = next((r for r in lines if matches(r, fk_product=pid)), None)
        files = get(f"documents?modulepart=supplier_order&id={oid}", optional=True)
        if isinstance(files, list):
            attachment = next(
                (
                    f
                    for f in files
                    if matches(f, filename=name, level1name=order["ref"])
                ),
                None,
            )
    return {
        "thirdparties": supplier,
        "products": product,
        "supplierorders": order,
        "supplierorders.lines": line,
        "documents": attachment,
    }


def fixture_models(get, locator_path):
    rows = read_fixtures(get, FROZEN, frozen=True)
    if any(row is None for row in rows.values()):
        loc = gateway_locator(locator_path)
        if loc is not None:
            rows = read_fixtures(get, loc, frozen=False)
    return {model: rest_shape(model, row) for model, row in rows.items()}


def dolibarr_shape():
    key = (LAB / "p1-dolibarr/private/reader.key").read_text().strip()
    opener = build_opener(ProxyHandler({}), NoRedirect())

    def get(resource, optional=False):
        req = Request(DOL + "/api/index.php/" + resource, headers={"DOLAPIKEY": key})
        try:
            with opener.open(req, timeout=5) as resp:
                payload = resp.read(1_048_577)
        except HTTPError as e:
            if optional and e.code == 404:
                return None
            raise RuntimeError(f"Dolibarr reader received HTTP {e.code}") from None
        if len(payload) > 1_048_576:
            raise ValueError("API response exceeds metadata collector limit")
        return json.loads(payload)

    major = get("status")["success"]["dolibarr_version"]
    with opener.open(DOL + "/", timeout=5) as resp:
        page = resp.read(500_000)
    release = re.search(rb'"DOL_VERSION"\s*:\s*"([0-9]+\.[0-9]+\.[0-9]+)"', page)
    if not release or release[1].decode().split(".")[0] != str(major):
        raise RuntimeError(
            "Dolibarr full release and official API major could not be matched"
        )
    version = release[1].decode()
    models = fixture_models(get, LOCATOR)
    return (
        version,
        "official REST JSON wire types, API major and public login release",
        models,
    )


def collect_shape(site):
    if site == "odoo-p1":
        version, method, models = odoo_shape()
    elif site == "dolibarr-p1":
        version, method, models = dolibarr_shape()
    else:
        raise ValueError("Unknown laboratory instance")
    return {
        "schema": "agentos.p1.business-shape.v1",
        "erp_instance_id": site,
        "erp_version": version,
        "method": method,
        "coverage": "complete"
        if all(r["status"] == "observed" for r in models.values())
        else "partial",
        "models": models,
    }


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("site", choices=["odoo-p1", "dolibarr-p1"])
    parser.add_argument("--out", required=True, type=Path)
    args = parser.parse_args()
    shape = collect_shape(args.site)
    second = collect_shape(args.site)
    if second != shape:
        raise RuntimeError("Repeated metadata observations differ")
    digest = hashlib.sha256(
        json.dumps(shape, sort_keys=True, separators=(",", ":")).encode()
    ).hexdigest()
    receipt = {
        "utc": dt.datetime.now(dt.timezone.utc).isoformat(),
        "repeat_identical": True,
        "shape_sha256": digest,
        "digest_encoding": "UTF-8 sorted compact JSON",
        "shape": shape,
    }
    args.out.write_text(json.dumps(receipt, indent=2, sort_keys=True) + "\n")
    print(
        args.site,
        shape["coverage"],
        sum(len(m["fields"]) for m in shape["models"].values()),
        digest,
    )


if __name__ == "__main__":
    main()

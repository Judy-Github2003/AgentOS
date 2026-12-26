"""AgentOS 0.5.4. Isolated loopback calendar adapter. No redirects or ambient proxies."""
import base64
import datetime as dt
import http.client
import json
import os
import pathlib
import re
from mcp.server.fastmcp import FastMCP

calendar = FastMCP("agentos-calendar-054")
SAFE = re.compile(r"[A-Za-z0-9][A-Za-z0-9._-]{0,47}\Z")
COLLECTION = "/aos054/visits/"


def dav(method, item, body=None, headers=None):
    port = int(os.environ["AOS_DAV_PORT"])
    if not 1024 <= port <= 65535:
        raise ValueError("loopback test port required")
    user_pass = "aos054:" + os.environ["AOS_DAV_SECRET"]
    auth = base64.b64encode(user_pass.encode()).decode()
    conn = http.client.HTTPConnection("127.0.0.1", port, timeout=5)
    try:
        conn.request(method, COLLECTION + item, body=body,
                     headers={"Authorization": "Basic " + auth, **(headers or {})})
        res = conn.getresponse()
        return res.status, res.read(16384)
    finally:
        conn.close()


def appointment(key, title, day):
    if not (SAFE.fullmatch(key) and re.fullmatch(r"[A-Za-z0-9 ._-]{1,48}", title)):
        raise ValueError("Use a synthetic identifier and a simple short title")
    date = dt.datetime.strptime(day, "%Y-%m-%d").date()
    stamp = dt.datetime.now(dt.UTC).strftime("%Y%m%dT%H%M%SZ")
    lines = ["BEGIN:VCALENDAR", "VERSION:2.0", "PRODID:-//AgentOS//Lab054//EN",
             "BEGIN:VEVENT", f"UID:{key}", f"DTSTAMP:{stamp}",
             f"DTSTART;VALUE=DATE:{date:%Y%m%d}", f"SUMMARY:{title}",
             "END:VEVENT", "END:VCALENDAR", ""]
    return "\r\n".join(lines).encode()


@calendar.tool(structured_output=True)
def calendar_schedule(operation: str, key: str, title: str, day: str, execute: bool = False) -> dict[str, object]:
    """Preview or create one all-day appointment in the isolated events calendar. Never overwrite."""
    body = appointment(key, title, day)
    if not SAFE.fullmatch(operation):
        raise ValueError("operation")
    if not execute:
        return dict(status="PREVIEW", sent=False, condition="If-None-Match: *", day=day,
                    title=title, key=key, permission="calendar write")
    root = pathlib.Path(os.environ["AOS_DAV_JOURNAL"])
    path = root / (operation + ".json")
    intent = [key, title, day]
    try:
        with path.open("x", encoding="utf-8") as file:
            json.dump(dict(intent=intent, status="UNKNOWN"), file)
            file.flush()
            os.fsync(file.fileno())
    except FileExistsError:
        try:
            prior = json.loads(path.read_text(encoding="utf-8"))
            status = prior["status"] if prior["intent"] == intent else "CONFLICT"
        except (OSError, ValueError, KeyError):
            status = "UNKNOWN"
        return dict(status=status, duplicate=True, sent=False)
    try:
        code, _ = dav("PUT", key + ".ics", body,
                      {"Content-Type": "text/calendar; charset=utf-8", "If-None-Match": "*"})
    except (OSError, http.client.HTTPException):
        return dict(status="UNKNOWN", sent=None)
    status = "ACK" if code == 201 else "REJECTED" if code == 412 else "UNKNOWN"
    result = dict(status=status, code=code, sent=True)
    try:
        temp = path.with_suffix(".temp")
        with temp.open("x", encoding="utf-8") as file:
            json.dump(dict(intent=intent, **result), file)
            file.flush()
            os.fsync(file.fileno())
        temp.replace(path)
    except OSError:
        return dict(status="UNKNOWN", code=code, sent=True)
    return result


@calendar.tool(structured_output=True)
def calendar_read(key: str) -> dict[str, object]:
    """Read UID, date and summary of one simple synthetic calendar appointment."""
    if not SAFE.fullmatch(key):
        raise ValueError("key")
    code, raw = dav("GET", key + ".ics")
    if code != 200:
        return dict(status="ABSENT" if code == 404 else "UNKNOWN", code=code)
    lines = raw.decode().splitlines()

    def one(prop):
        values = [s.partition(":")[2] for s in lines
                  if s.partition(":")[0].partition(";")[0] == prop]
        if len(values) != 1:
            raise ValueError(prop)
        return values[0]

    if one("UID") != key:
        return dict(status="UNKNOWN", code=code)
    return dict(status="ACK", code=code, key=key, title=one("SUMMARY"), day=one("DTSTART"))


if __name__ == "__main__":
    calendar.run(transport="stdio")

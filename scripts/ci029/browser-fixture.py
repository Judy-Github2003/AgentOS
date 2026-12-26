"""Loopback-only synthetic stock dispatch website for Test-Browser-Spaces.py.
Run in a dedicated test directory. All writes go into that directory's browser.sqlite.
"""
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import parse_qs, urlsplit
import json
import os
import re
import sqlite3

HOST, PORT = '127.0.0.1', 18742
ORIGIN = f'http://{HOST}:{PORT}'
DB = Path.cwd() / 'browser.sqlite'
SCHEMA = '''
CREATE TABLE IF NOT EXISTS orders (
    operation TEXT PRIMARY KEY, run TEXT NOT NULL, lane TEXT NOT NULL, owner TEXT NOT NULL,
    item TEXT NOT NULL, region TEXT NOT NULL, units INTEGER NOT NULL, receipt TEXT UNIQUE NOT NULL
);
CREATE TABLE IF NOT EXISTS attempts (
    event INTEGER PRIMARY KEY, operation TEXT NOT NULL, request TEXT NOT NULL, run TEXT NOT NULL,
    lane TEXT NOT NULL, owner TEXT NOT NULL, item TEXT NOT NULL, region TEXT NOT NULL,
    units INTEGER NOT NULL, outcome TEXT NOT NULL
);
'''
PAGE = """<!doctype html>
<html lang="en"><head><meta charset="utf-8"><title>Stock dispatch</title>
<link rel="icon" href="data:,"></head>
<body><main>
<h1>Stock dispatch</h1>
<p id="session"></p>
<p>Available stock per order is 8 units. Preview will not change stock.</p>
<form id="dispatch">
<label for="product">Product</label>
<input id="product" aria-label="Product" type="text" maxlength="32" autocomplete="off">
<label for="quantity">Quantity</label>
<input id="quantity" aria-label="Quantity" type="text" inputmode="numeric" maxlength="2">
<label for="region">Region</label>
<select id="region" aria-label="Region">
<option value="">Choose region</option>
<option value="East">East</option><option value="West">West</option></select>
<button type="button" id="preview">Preview</button>
</form>
<div id="state" role="status"></div><div id="actions"></div>
</main>
<script>
const page=__PAGE__, byId=id=>document.getElementById(id);
const owner=localStorage.getItem('dispatch-owner') || page.lane;
localStorage.setItem('dispatch-owner',owner);
byId('session').textContent='Workspace '+owner+' Run '+page.run;
const state=byId('state'),actions=byId('actions');
let round=0;
function action(label, callback) {
  const b=document.createElement('button');
  b.type='button';b.textContent=label;b.onclick=callback;actions.replaceChildren(b);
}
function preview() {
  const item=byId('product').value, units=byId('quantity').value, region=byId('region').value;
  if(!item || !units || !region) {state.textContent='Incomplete';return;}
  const operation=page.run+'-'+page.lane+'-'+(++round);
  const body={...page,owner,operation,item,units,region};
  state.textContent='Preview '+operation+' '+item+' '+units+' '+region;
  // Replacing a real node invalidates previous handles even when the label stays the same.
  const old=byId('product'),fresh=old.cloneNode(true);fresh.value=item;old.replaceWith(fresh);
  action('Submit',()=>submit(body,1));
}
async function submit(body,number) {
  actions.replaceChildren();
  state.textContent='Pending '+body.operation;
  try {
    const response=await fetch('/dispatch',{method:'POST',headers:{'Content-Type':'application/json'},
      body:JSON.stringify({...body,request:body.operation+'-q'+number})});
    const result=await response.json();
    state.textContent=result.outcome+' '+body.operation+' '+result.receipt;
    if(result.outcome==='ACCEPTED') action('Duplicate',()=>submit(body,2));
  } catch (_) {state.textContent='UNKNOWN '+body.operation;}
}
byId('preview').onclick=preview;
byId('dispatch').onsubmit=e=>e.preventDefault();
byId('dispatch').oninput=()=>{state.textContent='Draft';actions.replaceChildren();};
</script></body></html>"""


def dispatch(data):
    run, lane, owner, item, units, region, operation, request = (
        data[key] for key in ('run', 'lane', 'owner', 'item', 'units', 'region', 'operation', 'request'))
    if not (re.fullmatch('[0-9a-f]{16}', run) and lane in ('A', 'B') and owner == lane
            and re.fullmatch('[A-Za-z0-9-]{1,32}', item) and re.fullmatch('[1-9][0-9]?', units)
            and region in ('East', 'West') and re.fullmatch(run + '-' + lane + '-[1-9]', operation)
            and request in (operation + '-q1', operation + '-q2')):
        raise ValueError('Bad dispatch')
    units = int(units)
    row = (operation, run, lane, owner, item, region, units)
    receipt = ''
    db = sqlite3.connect(DB, timeout=10)
    try:
        with db:
            db.execute('BEGIN IMMEDIATE')
            old = db.execute('SELECT * FROM orders WHERE operation=?', (operation,)).fetchone()
            if old:
                outcome = 'DUPLICATE' if old[:-1] == row else 'CONFLICT'
                receipt = old[-1]
            elif units > 8:
                outcome = 'REJECTED'
            else:
                # This synthetic SKU deterministically loses its acknowledgement after commit.
                outcome = 'LOST_ACK' if item == 'Parcel-B' else 'ACCEPTED'
                receipt = 'R-' + operation
                db.execute('INSERT INTO orders VALUES (?,?,?,?,?,?,?,?)', row + (receipt,))
            db.execute('INSERT INTO attempts(operation,request,run,lane,owner,item,region,units,outcome)'
                       ' VALUES(?,?,?,?,?,?,?,?,?)', (operation, request, *row[1:], outcome))
    finally:
        db.close()
    return outcome, receipt


class Site(BaseHTTPRequestHandler):
    def log_message(self, fmt, *args):
        pass

    def send_bytes(self, status, body, kind):
        self.send_response(status)
        self.send_header('Content-Type', kind)
        self.send_header('Cache-Control', 'no-store')
        self.send_header('Content-Security-Policy',
                         "default-src 'none'; connect-src 'self'; script-src 'unsafe-inline'; img-src data:")
        self.send_header('Content-Length', str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self):
        url = urlsplit(self.path)
        if self.headers.get('Host') != ORIGIN[7:] or url.path != '/':
            return self.send_error(404)
        q = parse_qs(url.query)
        run, lane = q.get('run', [''])[0], q.get('lane', [''])[0]
        if not (re.fullmatch('[0-9a-f]{16}', run) and lane in ('A', 'B')):
            return self.send_error(400)
        html = PAGE.replace('__PAGE__', json.dumps(dict(run=run, lane=lane)))
        self.send_bytes(200, html.encode(), 'text/html; charset=utf-8')

    def do_POST(self):
        if (self.path != '/dispatch' or self.headers.get('Origin') != ORIGIN
                or self.headers.get('Host') != ORIGIN[7:] or self.headers.get_content_type() != 'application/json'):
            return self.send_error(403)
        try:
            size = int(self.headers.get('Content-Length', '0'))
            if not 0 < size <= 1024:
                raise ValueError('length')
            outcome, receipt = dispatch(json.loads(self.rfile.read(size)))
        except (ValueError, TypeError, KeyError):
            return self.send_error(400)
        if outcome == 'LOST_ACK':
            self.close_connection = True  # No response after durable commit. Never retry a POST here.
            return
        status = {'ACCEPTED': 201, 'DUPLICATE': 200, 'REJECTED': 422, 'CONFLICT': 409}[outcome]
        self.send_bytes(status, json.dumps(dict(outcome=outcome, receipt=receipt)).encode(), 'application/json')


if __name__ == '__main__':
    os.umask(0o077)
    if DB.is_symlink():
        raise SystemExit('Refusing symlink')
    with ThreadingHTTPServer((HOST, PORT), Site) as server:
        conn = sqlite3.connect(DB)
        conn.executescript(SCHEMA)
        conn.close()
        print('READY', ORIGIN, DB.name, flush=True)
        server.serve_forever()

"""Opt-in integration check against a registered Fedora test node. No credentials in files."""
import argparse
import concurrent.futures
import getpass
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import threading
import time

class Remote:
    def __init__(self, args, service, password):
        self.service = service
        cmd = [str(args.studio), '--remote-mcp', args.id, service]
        if password:
            cmd.append('--auth-stdin')
        self.p = subprocess.Popen(cmd, stdin=subprocess.PIPE, stdout=subprocess.PIPE)
        self.timeout = threading.Timer(80, self.p.kill)
        self.timeout.start()
        self.seq = 0
        self.frames = []
        self.instance = None
        if password:
            self.send(dict(password=password))

    def send(self, frame):
        self.p.stdin.write((json.dumps(frame, ensure_ascii=False)+'\n').encode())
        self.p.stdin.flush()

    def request(self, method, **params):
        request = dict(jsonrpc='2.0', method=method, params=params)
        if not method.startswith('notifications/'):
            self.seq += 1
            request['id'] = self.seq
        if self.service == 'openapi' and 'arguments' in params:
            # Do not persist caller-supplied source documents in the request trace.
            safe = dict(params['arguments'])
            safe.pop('input',None)
            self.frames.append(dict(request,params=dict(params,arguments=safe)))
        else:
            self.frames.append(request)
        self.send(request)
        if 'id' not in request:
            return
        line = self.p.stdout.readline(4 * 1024 * 1024)
        if not line.endswith(b'\n'):
            raise RuntimeError(f'{self.service}: missing JSON response')
        reply = json.loads(line)
        self.frames.append(reply)
        assert reply['id'] == self.seq
        return reply['result']

    def init(self):
        result = self.request('initialize', protocolVersion='2025-06-18', capabilities={},
                              clientInfo={'name':'agentos-fedora-integration','version':'0.4.0'})
        self.request('notifications/initialized')
        self.server = result['serverInfo']
        tools = self.request('tools/list')['tools']
        if self.service != 'openapi':
            ids = {t['inputSchema']['properties']['instance_id']['const'] for t in tools}
            self.instance, = ids
            assert not ({t['name'] for t in tools} & {'input.type','input.click','desktop.screenshot'})
            other = self.request('tools/call',name='window.list',arguments={'instance_id':'wrong-session'})
            assert other['isError']
        return self

    def call(self, name, **arguments):
        if self.instance:
            arguments['instance_id'] = self.instance
        r = self.request('tools/call', name=name, arguments=arguments)
        if r.get('isError'):
            raise RuntimeError(f'{self.service}: {name} rejected')
        doc = r['structuredContent']
        if self.instance:
            assert doc['instance_id'] == self.instance
            return doc['data']
        return doc

    def close(self):
        try:
            self.p.stdin.close()
            assert self.p.wait(timeout=16) == 0
        finally:
            self.timeout.cancel()
            if self.p.poll() is None:
                self.p.kill()
                self.p.wait()

def flatten(n):
    yield n
    for c in n.get('children', []):
        yield from flatten(c)

def run(args,password):
    def task(service, work):
        server = Remote(args, service, password)
        try:
            return work(server.init())
        finally:
            try:
                server.close()
            finally:
                (args.output/(service+'.json')).write_text(json.dumps(server.frames,ensure_ascii=False),encoding='utf-8')
    def discover(r):
        source = args.spec or Path(__file__).resolve().parents[2]/'docs'/'inventory.openapi.json'
        raw = source.read_bytes()
        assert 0<len(raw)<=2*1024*1024
        spec = json.loads(raw)
        digest = hashlib.sha256(raw).hexdigest()
        declared = {(method.upper(),path) for path,methods in spec['paths'].items()
                    for method in methods if method in ('get','head','options','post','put','patch','delete','trace')}
        rows = []
        pages = 0
        while True:
            catalog = r.call('discover_openapi', input=raw.decode('utf-8'),offset=len(rows),limit=50)
            assert catalog['sourceSha256']==digest
            assert catalog['executionAllowed'] is False
            rows.extend(catalog['operations'])
            pages += 1
            if 'nextOffset' not in catalog:
                break
            assert catalog['nextOffset']==len(rows) and catalog['operations'] and pages<40
        assert len(rows)==len(declared)==catalog['total']
        assert {(row['method'],row['path']) for row in rows}==declared
        selected = {}
        for row in rows:
            selected.setdefault(row['method'],row)
        actions = []
        for row in selected.values():
            detail = r.call('describe_operation', input=raw.decode('utf-8'),operationId=row['id'])['operation']
            assert detail == row
            actions.append((detail['id'],detail['method'],detail['path']))
        assert actions
        counts = {method:sum(r['method']==method for r in rows) for method in selected}
        report=dict(sha256=digest,paths=len(spec['paths']),operations=len(rows),pages=pages,methods=counts,
                    requiredAuth=sum(r['authState']=='required' for r in rows),
                    verifiedDetails=len(actions),executedBusinessCalls=0)
        (args.output/'inventory.json').write_text(json.dumps(report,indent=2),encoding='utf-8')
        return actions
    actions = task('openapi',discover)
    barrier = threading.Barrier(2,timeout=25)
    def app(r):
        win, = r.call('window.list',include_hidden=True)['windows']
        tree = r.call('element.tree',window_id=win['window_id'],max_depth=32,max_nodes=1024)
        assert not tree['truncated']
        nodes = list(flatten(tree['root']))
        def read(field):
            return r.call('element.inspect',element_id=field['element_id'])['element']
        barrier.wait()
        if r.service == 'editor':
            field, = [n for n in nodes if 'multi-line' in n['states'] and 'EditableText' in n['capabilities']]
            assert read(field)['text'] == ''
            text = '已发现的接口 · 仅供核对\n'+'\n'.join(' '.join(entry) for entry in actions)
            ack = r.call('element.set_value',element_id=field['element_id'],value=text)
            assert ack['after'] == text and read(field)['text'] == text
            return dict(session=r.instance,verifiedRows=len(actions),saved=False)
        fields = [n for n in nodes if n['role']=='text']
        assert fields and not any(read(n)['text'].strip() for n in fields)
        keys = '26×31='
        for key in keys:
            btn, = [n for n in nodes if n['role']=='button' and n['name']==key]
            action, = [a for a in read(btn)['actions'] if a['name']=='click']
            assert r.call('element.invoke',element_id=btn['element_id'],action_id=action['action_id'])['accepted']
        for _ in range(5):
            time.sleep(.25)
            if str(26*31) in [read(n)['text'].strip() for n in fields]:
                return dict(session=r.instance,expression=keys,readback=26*31)
        raise RuntimeError('UNKNOWN: no verified result, do not repeat actions')
    with concurrent.futures.ThreadPoolExecutor(max_workers=2) as pool:
        a,b = list(pool.map(lambda s: task(s,app), ['calculator','editor']))
    assert a['session']!=b['session']
    print(json.dumps(dict(actions=actions,calculator=a,editor=b,verified=True),ensure_ascii=False))

if __name__ == '__main__':
    if not __debug__:
        raise SystemExit('Run without -O')
    ap=argparse.ArgumentParser()
    ap.add_argument('studio',type=Path)
    ap.add_argument('id')
    ap.add_argument('output',type=Path)
    ap.add_argument('--spec',type=Path,help='Authorized, sanitized OpenAPI/Swagger JSON; output contains declared operations.')
    ap.add_argument('--prompt',action='store_true')
    args=ap.parse_args()
    args.output.mkdir(parents=True,exist_ok=False)
    run(args,getpass.getpass('Fedora SSH password: ') if args.prompt else None)

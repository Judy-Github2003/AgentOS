"""AgentOS 0.4.1/0.4.2 end-to-end test. Requires an idle, dedicated test deployment.

Windows: Test-Workspaces.py AgentOS-Studio.exe NODE_ID NEW_OUTPUT --prompt
Fedora:  Test-Workspaces.py /path/bin/agentos-spaces local NEW_OUTPUT --local
Replay:  Test-Workspaces.py --audit OUTPUT NODE_ROOT/logs/lan-sessions.jsonl
Defaults to a synthetic document. --spec sends an authorized, sanitized local
OpenAPI/Swagger JSON file to the selected test node. No business API is called.
"""
import argparse
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
import contextlib
import getpass
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import threading
import time
import warnings

ROOT_TOOLS = {'workspace.' + op for op in ('open', 'list', 'tools', 'call', 'close', 'status')}
DESKTOP = {'system.info', 'window.list', 'element.tree', 'element.inspect', 'element.invoke'}
PROFILES = {'editor': DESKTOP | {'element.set_value'}, 'calculator': DESKTOP,
            'openapi': {'discover_openapi', 'describe_operation'}}


def save(path, data):
    path.write_text(json.dumps(data, ensure_ascii=False, indent=2) + '\n', encoding='utf-8')


def check(condition, message):
    if not condition:
        raise RuntimeError(message)


class Agent:
    """One connection per agent. The control stream is deliberately separate from auth."""

    def __init__(self, args, name):
        self.path = args.output / (name + '.json')
        self.cmd = [str(args.studio.resolve())]
        if not args.local:
            self.cmd += ['--remote-mcp', args.id, 'workspaces']
            if args.prompt:
                self.cmd += ['--auth-stdin']
        self.name = name
        self.frames = []
        self.rejected = {}
        self.seq = 0
        self.p = None

    def connect(self, secret):
        self.p = subprocess.Popen(self.cmd, stdin=subprocess.PIPE, stdout=subprocess.PIPE)
        self.deadline = threading.Timer(210, self.p.kill)
        self.deadline.daemon = True
        self.deadline.start()
        if secret:
            self.write({'password': secret})
        reply = self.rpc('initialize', protocolVersion='2025-06-18', capabilities={},
                         clientInfo={'name': 'agentos-e2e-' + self.name, 'version': '0.4.1'})
        check(reply['serverInfo']['version'] in ('0.4.1','0.4.2','0.4.6'), 'unexpected workspace version')
        self.rpc('notifications/initialized')
        tools = self.rpc('tools/list')['tools']
        check(len(tools) == 6 and {t['name'] for t in tools} == ROOT_TOOLS, 'workspace tools')

    def disconnect(self):
        if self.p is None:
            return
        child, self.p = self.p, None
        try:
            child.stdin.close()
            check(child.wait(timeout=35) == 0, self.name + ': nonzero stdio exit')
        finally:
            self.deadline.cancel()
            if child.poll() is None:
                child.kill()
                child.wait()
            child.stdout.close()
            save(self.path, self.frames)

    def write(self, data):
        self.p.stdin.write((json.dumps(data, ensure_ascii=False) + '\n').encode())
        self.p.stdin.flush()

    def rpc(self, method, **params):
        frame = dict(jsonrpc='2.0', method=method, params=params)
        if not method.startswith('notifications/'):
            self.seq += 1
            frame['id'] = self.seq
        if params.get('arguments', {}).get('tool') == 'discover_openapi':
            # Keep request identity and pagination in traces, not the source document.
            args = params['arguments'].copy()
            args['arguments'] = args['arguments'].copy()
            raw = args['arguments'].pop('input')
            self.frames.append(dict(frame, params=dict(params, arguments=args),
                                    sourceSha256=hashlib.sha256(raw.encode()).hexdigest()))
        else:
            self.frames.append(frame)
        self.write(frame)
        if 'id' not in frame:
            return
        for _ in range(32):
            line = self.p.stdout.readline(4 * 1024 * 1024)
            check(line.endswith(b'\n'), f'{self.name}: missing or oversized response to {method}')
            data = json.loads(line)
            self.frames.append(data)
            check(data.get('jsonrpc') == '2.0', 'unexpected JSON-RPC version')
            if 'id' not in data and data.get('method', '').startswith('notifications/'):
                continue
            check(data.get('id') == self.seq and 'result' in data and 'error' not in data,
                  f'{self.name}: incorrect response for {self.seq}')
            return data['result']
        raise RuntimeError('notification budget exceeded')

    def mcp(self, op, reject=None, **arguments):
        reply = self.rpc('tools/call', name='workspace.' + op, arguments=arguments)
        if reject:
            check(reply.get('isError') is True, f'{self.name}: expected rejection of {reject}')
            code = reply['content'][0]['text']
            expected = {'capacity': 'CAPACITY_FULL', 'openConflict': 'REQUEST_CONFLICT',
                        'writeConflict': 'REQUEST_CONFLICT'}.get(reject, 'WORKSPACE_NOT_FOUND')
            check(code == expected, f'{self.name}: expected {expected} for {reject}')
            self.rejected[reject] = code[:128]
            return
        check(not reply.get('isError'), f'{self.name}: {op} rejected, see frame {self.seq}')
        return reply['structuredContent']

    def owned(self, expected):
        rows = self.mcp('list')['workspaces']
        check([row['workspace_id'] for row in rows] == expected, self.name + ': ownership')

    def open(self, profile, token='open-main'):
        item = self.mcp('open', profile=profile, request_id=token)
        self.wid = item['workspace_id']
        self.instance = item.get('instance_id')
        check(self.wid and item['profile'] == profile, 'invalid workspace')
        tools = self.mcp('tools', workspace_id=self.wid)['tools']
        check(tools == item['tools'] and len(tools) == len(PROFILES[profile])
              and {t['name'] for t in tools} == PROFILES[profile], 'unexpected profile tools')
        if profile != 'openapi':
            check(self.instance and all(t['inputSchema']['properties']['instance_id']['const']
                                        == self.instance for t in tools), 'wrong desktop instance')
        else:
            check(self.instance is None, 'OpenAPI must be stateless')
        self.owned([self.wid])

    def call(self, tool, request_id=None, reject=None, **args):
        if self.instance:
            args['instance_id'] = self.instance
        result = self.mcp('call', reject=reject, workspace_id=self.wid, tool=tool,
                          arguments=args, request_id=request_id or f'call-{self.seq + 1}')
        if reject or self.instance is None:
            return result
        check(result['instance_id'] == self.instance, 'downstream result came from another instance')
        return result['data']

    def close(self):
        rec = self.mcp('close', workspace_id=self.wid)
        check(rec['closed'] is True and rec['workspace_id'] == self.wid
              and rec['cleanup'] == 'verified', self.name + ': cleanup unverified')
        self.owned([])
        return rec

    def count(self, expected):
        status = self.mcp('status')
        check(status['version'] in ('0.4.1','0.4.2','0.4.6') and status['capacity'] == 4
              and status['active'] == expected and status['available'] == 4 - expected,
              f'{self.name}: expected {expected} active workspaces, got {status["active"]}')
        return status


def nodes(tree):
    yield tree
    for child in tree.get('children', []):
        yield from nodes(child)


def controls(agent):
    window, = agent.call('window.list', include_hidden=True)['windows']
    tree = agent.call('element.tree', window_id=window['window_id'], max_depth=32, max_nodes=1024)
    check(not tree['truncated'], 'incomplete accessibility tree')
    return list(nodes(tree['root']))


def inspect(agent, el):
    return agent.call('element.inspect', element_id=el['element_id'])['element']


def edit(agent, text):
    field, = [n for n in controls(agent)
              if 'multi-line' in n['states'] and 'EditableText' in n['capabilities']]
    check(inspect(agent, field)['text'] == '', 'expected an empty editor')
    ack = agent.call('element.set_value', request_id='update-note',
                     element_id=field['element_id'], value=text)
    check(ack['after'] == text, 'UNKNOWN: editor acknowledgement mismatch')
    return field


def calculate(agent):
    elements = controls(agent)
    fields = [n for n in elements if n['role'] == 'text']
    check(fields and not any(inspect(agent, n)['text'].strip() for n in fields), 'calculator state')
    for index, key in enumerate('26×31='):
        btn, = [n for n in elements if n['role'] == 'button' and n['name'] == key]
        action, = [a for a in inspect(agent, btn)['actions'] if a['name'] == 'click']
        params = dict(request_id=f'key-{index}', element_id=btn['element_id'],
                      action_id=action['action_id'])
        ack = agent.call('element.invoke', **params)
        check(ack['accepted'], 'UNKNOWN: key acknowledgement')
        # Only replay an already acknowledged request. Repeating the actual first key
        # would evaluate 226 × 31 instead of 26 × 31. Never retry a lost write.
        if index == 0:
            check(ack == agent.call('element.invoke', **params), 'replay response changed')
    for _ in range(8):
        time.sleep(.2)
        if str(26 * 31) in [inspect(agent, n)['text'].strip() for n in fields]:
            return dict(expression='26×31=', readback=806, duplicateFirstKeySuppressed=True)
    raise RuntimeError('UNKNOWN: no calculator readback, actions were not repeated')


def discover(agent, raw):
    digest = hashlib.sha256(raw).hexdigest()
    doc = json.loads(raw)
    expected = {}
    for path, item in doc['paths'].items():
        if not path.startswith('/'):
            continue
        for verb, op in item.items():
            if verb not in ('get', 'head', 'options', 'post', 'put', 'patch', 'delete', 'trace'):
                continue
            rules = op.get('security', doc.get('security'))
            state = ('unspecified' if rules is None else 'none' if not any(rules)
                     else 'required' if all(rules) else 'optional')
            method = verb.upper()
            expected[method, path] = (op.get('operationId') or f'{method} {path}', state)
    check(0 < len(expected) <= 2000, 'unsupported operation count')
    matched, pages = {}, 0
    while True:
        result = agent.call('discover_openapi', input=raw.decode(), offset=len(matched), limit=50)
        rows = result['operations']
        pages += 1
        check(result['sourceSha256'] == digest and result['executionAllowed'] is False
              and 0 < len(rows) <= 50 and result['total'] == len(expected), 'discovery contract mismatch')
        for row in rows:
            key = row['method'], row['path']
            check(key not in matched, 'duplicate operation across pages')
            matched[key] = (row['id'], row['authState'])
        if 'nextOffset' not in result:
            break
        check(result['nextOffset'] == len(matched) < len(expected), 'invalid discovery cursor')
    check(matched == expected, 'source and discovery disagree on method, path, operation ID or authentication')
    methods = Counter(method for method, _ in matched)
    auth = Counter(state for _, state in matched.values())
    return dict(sha256=digest, paths=len({path for _, path in matched}), operations=len(matched),
                pages=pages, methods=dict(sorted(methods.items())), requiredAuth=auth['required'],
                authStates=dict(sorted(auth.items())), executedBusinessCalls=0)


def run(args, secret, report):
    source = args.spec or Path(__file__).resolve().parents[2] / 'docs' / 'inventory.openapi.json'
    with source.open('rb') as infile:
        raw = infile.read(2 * 1024 * 1024 + 1)
    check(0 < len(raw) <= 2 * 1024 * 1024, 'document must be between 1 byte and 2 MiB')
    clients = [Agent(args, name) for name in ('first', 'second', 'calculator', 'inventory')]
    a, b, c, d = clients
    report['rejections'] = {agent.name: agent.rejected for agent in clients}
    with contextlib.ExitStack() as stack, ThreadPoolExecutor(max_workers=4) as pool:
        for agent in clients:
            stack.callback(agent.disconnect)
        list(pool.map(lambda r: r.connect(secret), clients))
        report['initial'] = a.count(0)
        list(pool.map(lambda pair: pair[0].open(pair[1]),
                      [(a, 'editor'), (b, 'editor'), (c, 'calculator')]))
        report['desktop'] = d.count(3)
        report['instances'] = {r.name: r.instance for r in (a, b, c)}
        report['workspaceIds'] = {r.name: r.wid for r in (a, b, c)}
        check(len(set(report['instances'].values())) == 3, 'desktop instance collision')
        # Same open token on unrelated connections must not alias.
        other = a.mcp('open', profile='editor', request_id='open-main')
        check((other['workspace_id'], other['instance_id']) == (a.wid, a.instance), 'duplicate open')
        a.mcp('open', profile='calculator', request_id='open-main', reject='openConflict')
        d.owned([])
        d.open('openapi')
        catalog = report['inventory'] = discover(d, raw)
        report['full'] = d.count(4)
        check(len({r.wid for r in clients}) == 4, 'workspace id collision')
        for r in clients:
            r.owned([r.wid])
        d.mcp('open', profile='openapi', request_id='fifth', reject='capacity')
        d.count(4)
        a.mcp('tools', workspace_id=b.wid, reject='foreignTools')
        a.mcp('call', workspace_id=b.wid, tool='window.list', arguments={'instance_id': b.instance},
              request_id='wrong-owner', reject='foreignCall')
        a.mcp('close', workspace_id=b.wid, reject='foreignClose')
        b.owned([b.wid])
        by_method = ' · '.join(f'{verb} {n}' for verb, n in catalog['methods'].items())
        auth = catalog['authStates']
        expected = [f"接口清单 · {catalog['paths']} 条路径，{catalog['operations']} 项操作\n{by_method}",
                    f"认证要求 · {catalog['requiredAuth']} 项必须认证\n"
                    f"可选 {auth.get('optional',0)} · 无需认证 {auth.get('none',0)} · 未声明 {auth.get('unspecified',0)}"]
        f1, f2, f3 = pool.submit(edit, a, expected[0]), pool.submit(edit, b, expected[1]), pool.submit(calculate, c)
        fields = [f1.result(), f2.result()]
        report['calculator'] = f3.result()
        a.call('element.set_value', request_id='update-note', reject='writeConflict',
               element_id=fields[0]['element_id'], value='不应写入')
        check([inspect(r, f)['text'] for r, f in zip((a, b), fields)] == expected,
              'UNKNOWN: independent editor readback mismatch')
        report['independentReadbacks'] = 2
        # End B's transport without workspace.close. Other workspaces must survive.
        b.disconnect()
        report['afterEOF'] = a.count(3)
        check(inspect(a, fields[0])['text'] == expected[0], 'unrelated editor changed')
        report['closed'] = [d.close()]
        report['remaining'] = c.count(2)
        d.mcp('tools', workspace_id=d.wid, reject='closedWorkspace')
        prior = d.wid
        d.open('openapi', 'replacement')
        check(d.wid != prior, 'reused workspace id')
        check(discover(d, raw) == catalog, 'reopened workspace unusable')
        report['reallocated'] = a.count(3)
        report['closed'].extend([d.close(), c.close(), a.close()])
        report['final'] = a.count(0)
    report['outcome'] = 'PASS'


def audit(folder, receipts):
    """Read-only reconciliation. Do not infer cleanup from the transport exit code."""
    report = json.loads((folder / 'summary.json').read_text(encoding='utf-8-sig'))
    check(report['outcome'] == 'PASS', 'live checks did not complete')
    rows = [json.loads(line) for line in receipts.read_text(encoding='utf-8-sig').splitlines() if line]
    verified = {}
    for agent, profile in [('first', 'editor'), ('second', 'editor'), ('calculator', 'calculator')]:
        frames = json.loads((folder / (agent + '.json')).read_text(encoding='utf-8'))
        pending = None
        opened = None
        seen = set()
        for frame in frames:
            check(frame['jsonrpc'] == '2.0', 'malformed JSON-RPC frame')
            if 'id' not in frame:
                check(frame['method'].startswith('notifications/'), 'unrecognized notification')
                continue
            if 'method' in frame:
                check(pending is None and frame['id'] not in seen, 'ambiguous or duplicate RPC')
                pending = frame
                seen.add(frame['id'])
                continue
            check(pending and pending['id'] == frame['id'], 'response belongs to another request')
            req, pending = pending, None
            if req['method'] != 'tools/call' or frame['result'].get('isError'):
                continue
            op, args = req['params']['name'], req['params']['arguments']
            content = frame['result']['structuredContent']
            check(op in ROOT_TOOLS, 'unexpected operation')
            if op == 'workspace.open':
                identity = (content['workspace_id'], content['instance_id'])
                check(content['profile'] == profile and opened in (None, identity), 'profile collision')
                opened = identity
            elif op in ('workspace.tools', 'workspace.call', 'workspace.close'):
                check(opened and args['workspace_id'] == opened[0], 'foreign workspace accepted')
                if op == 'workspace.call':
                    check(args['tool'] in PROFILES[profile]
                          and args['arguments']['instance_id'] == opened[1] == content['instance_id'],
                          'desktop instance mismatch')
        check(pending is None and opened and opened[1] == report['instances'][agent],
              'incomplete or unpaired session')
        matches = [r for r in rows if r.get('id') == opened[1] or r.get('workspace_id') == opened[0]]
        check(len(matches) == 1, agent + ': missing or ambiguous cleanup receipt')
        row, = matches
        check(row['profile'] == profile and row['id'] == opened[1] and row['workspace_id'] == opened[0]
              and row['state'] == 'stopped' and row['supervisorExited'] is True and row['removed'] is True,
              agent + ': incomplete cleanup')
        verified[agent] = row
    check(len({r['workspace_id'] for r in verified.values()}) == 3
          and len({r['id'] for r in verified.values()}) == 3, 'identity collision')
    print(json.dumps({'desktopCleanup': verified, 'outcome': 'PASS'}, ensure_ascii=False))


def main():
    if sys.argv[1:2] == ['--audit']:
        ap = argparse.ArgumentParser(description='Verify existing traces against node receipts.')
        ap.add_argument('output', type=Path)
        ap.add_argument('receipts', type=Path)
        args = ap.parse_args(sys.argv[2:])
        return audit(args.output, args.receipts)
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('studio', type=Path)
    parser.add_argument('id')
    parser.add_argument('output', type=Path)
    parser.add_argument('--spec', type=Path, help='Authorized, sanitized local OpenAPI/Swagger JSON')
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument('--prompt', action='store_true')
    mode.add_argument('--local', action='store_true')
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=False)
    warnings.simplefilter('error', getpass.GetPassWarning)
    secret = getpass.getpass('Fedora SSH password: ') if args.prompt else None
    check(not args.prompt or secret, 'missing credential')
    report = {'outcome': 'UNKNOWN'}
    try:
        run(args, secret, report)
    finally:
        save(args.output / 'summary.json', report)
    print(json.dumps(report, ensure_ascii=False))


if __name__ == '__main__':
    main()

"""AgentOS browser acceptance. Test fixture on the Fedora loopback only.

Test-Browser-Spaces.py EXE NODE NEW_OUTPUT [--local | --prompt]
Test-Browser-Spaces.py --audit OUTPUT browser.sqlite NODE/logs/lan-sessions.jsonl
"""
import argparse
from concurrent.futures import ThreadPoolExecutor
from contextlib import ExitStack
import getpass
import json
from pathlib import Path
import secrets
import sqlite3
import subprocess
import sys
import threading
import time
import warnings

ORIGIN = 'http://127.0.0.1:18742'
TOOLS = {'browser.' + t for t in ('open', 'observe', 'fill', 'select', 'invoke', 'learn', 'resolve')}
VERSION = '0.4.6'
DENIALS = {'origin':'ORIGIN_DENIED', 'stale':'STALE_REF', 'foreign':'WORKSPACE_NOT_FOUND'}


def check(ok, msg):
    if not ok:
        raise RuntimeError(msg)


def save(path, data):
    path.write_text(json.dumps(data, indent=2, ensure_ascii=False) + '\n', encoding='utf-8')


def load(path):
    return json.loads(path.read_text(encoding='utf-8-sig'))


class Client:
    def __init__(self, args, lane, run):
        self.path = args.output / (lane + '.json')
        self.cmd = [str(args.studio.resolve())]
        if not args.local:
            self.cmd += ['--remote-mcp', args.id, 'workspaces']
            if args.prompt:
                self.cmd += ['--auth-stdin']
        self.run, self.lane = run, lane
        self.seq, self.frames, self.denials = 0, [], {}
        self.child = None

    def connect(self, secret):
        self.child = subprocess.Popen(self.cmd, stdin=subprocess.PIPE, stdout=subprocess.PIPE)
        self.timer = threading.Timer(240, self.child.kill)
        self.timer.daemon = True
        self.timer.start()
        if secret:
            self.write({'password': secret})  # separate first frame, never traced
        hi = self.rpc('initialize', protocolVersion='2025-06-18', capabilities={},
                      clientInfo={'name': 'agentos-browser-e2e', 'version': VERSION})
        check(hi['serverInfo']['name'] == 'agentos-spaces'
              and hi['serverInfo']['version'] == VERSION, 'workspace server')
        self.rpc('notifications/initialized')
        names = {row['name'] for row in self.rpc('tools/list')['tools']}
        check(names == {'workspace.'+n for n in ('open','list','status','call','tools','close')}, 'catalogue')

    def disconnect(self):
        if self.child is None:
            return
        p, self.child = self.child, None
        try:
            p.stdin.close()
            check(p.wait(timeout=40) == 0, 'unexpected exit ' + self.lane)
        finally:
            self.timer.cancel()
            if p.poll() is None:
                p.kill()
                p.wait()
            p.stdout.close()
            save(self.path, self.frames)

    def write(self, frame):
        self.child.stdin.write((json.dumps(frame, ensure_ascii=False)+'\n').encode())
        self.child.stdin.flush()

    def rpc(self, method, **params):
        frame = dict(jsonrpc='2.0', method=method, params=params)
        if not method.startswith('notifications/'):
            self.seq += 1
            frame['id'] = self.seq
        self.frames.append(frame)
        self.write(frame)
        if 'id' not in frame:
            return
        for _ in range(32):
            raw = self.child.stdout.readline(4*1024*1024)
            check(raw.endswith(b'\n'), 'missing response in ' + self.lane)
            reply = json.loads(raw)
            self.frames.append(reply)
            check(reply['jsonrpc'] == '2.0', 'protocol')
            if 'id' not in reply and reply.get('method', '').startswith('notifications/'):
                continue
            check(reply['id']==self.seq and 'result' in reply and 'error' not in reply, 'unpaired response')
            return reply['result']
        raise RuntimeError('notification overflow')

    def mcp(self, name, reject=None, **args):
        result = self.rpc('tools/call', name='workspace.'+name, arguments=args)
        if reject:
            check(result.get('isError') is True, f'{self.lane}: expected rejection {reject}')
            code = result['content'][0]['text']
            check(code == DENIALS[reject], f'{self.lane}: incorrect rejection for {reject}')
            self.denials[reject] = code[:128]
            return
        check(not result.get('isError'), f'{self.lane}: {name} failed at frame {self.seq}, see trace')
        return result['structuredContent']

    def start(self):
        ws = self.mcp('open', profile='browser', request_id='start')
        self.wid, self.instance = ws['workspace_id'], ws['instance_id']
        tools = self.mcp('tools', workspace_id=self.wid)['tools']
        check(ws['profile'] == 'browser' and self.instance.startswith('web-') and ws['tools']==tools,
              'browser instance')
        check(len(tools)==7 and {t['name'] for t in tools}==TOOLS and
              all(t['inputSchema']['properties']['instance_id']['const']==self.instance
                  and 'instance_id' in t['inputSchema']['required'] for t in tools), 'browser tool schema')
        check([s['workspace_id'] for s in self.mcp('list')['workspaces']]==[self.wid], 'foreign list entry')
        self.call('open', url=ORIGIN+f'/?run={self.run}&lane={self.lane}')
        self.observe('Workspace '+self.lane+' Run '+self.run)

    def call(self, tool, reject=None, **args):
        result = self.mcp('call', reject=reject, workspace_id=self.wid, tool='browser.'+tool,
                          arguments=dict(instance_id=self.instance, **args),
                          request_id=f'{self.run}-{self.lane}-rpc{self.seq+1}')
        if not reject:
            check(result['instance_id']==self.instance, 'cross-instance response')
            return result['data']

    def observe(self, phrase=''):
        end = time.monotonic()+10
        while True:
            result = self.call('observe')
            text = ' '.join(result['text'].split())
            if phrase in text:
                return result
            if time.monotonic() >= end:
                raise RuntimeError(f'{self.lane}: UNKNOWN: expected {phrase}; never replay the write')
            time.sleep(0.12)  # observe is read-only; writes are never retried

    def ref(self, name):
        controls = self.observe()['controls']
        refs = [c['ref'] for c in controls if c.get('name', '').strip().rstrip(':')==name]
        check(len(refs)==1, f'{self.lane}: missing or ambiguous {name}')
        return refs[0]

    def submit(self, round_no, item, amount, region, expected):
        operation = f'{self.run}-{self.lane}-{round_no}'
        product = self.ref('Product')
        self.call('fill', ref=product, value=item)
        self.call('fill', ref=self.ref('Quantity'), value=str(amount))
        self.call('select', ref=self.ref('Region'), value=region)
        self.call('invoke', ref=self.ref('Preview'))
        self.observe(f'Preview {operation} {item} {amount} {region}')
        if round_no==1:
            self.call('fill', ref=product, value='Invalid', reject='stale')
        self.call('invoke', ref=self.ref('Submit'))
        self.observe(expected+' '+operation)
        if expected=='ACCEPTED':
            # An explicit new HTTP request, same operation, only after a verified success.
            self.call('invoke', ref=self.ref('Duplicate'))
            self.observe(f'DUPLICATE {operation} R-{operation}')

    def exercise(self):
        if self.lane=='A':
            self.submit(1, 'Parcel-A', 3, 'East', 'ACCEPTED')
        else:
            self.submit(1, 'Too-Many', 9, 'West', 'REJECTED')
            self.submit(2, 'Parcel-B', 2, 'West', 'UNKNOWN')
        # Same server, distinct origin. Never send the negative test to a third party.
        self.call('open', url=f'http://localhost:18742/?run={self.run}&lane={self.lane}', reject='origin')

    def report(self):
        return dict(workspace_id=self.wid, instance_id=self.instance, denials=self.denials)


def exercise(args, secret, report):
    a,b = clients = [Client(args, name, report['run']) for name in 'AB']
    with ExitStack() as stack, ThreadPoolExecutor(max_workers=2) as pool:
        for agent in clients:
            stack.callback(agent.disconnect)
        list(pool.map(lambda c:c.connect(secret), clients))
        report['initial']=a.mcp('status')
        check(report['initial']['available']>=2, 'two free slots required')
        list(pool.map(lambda c:c.start(), clients))
        check(a.wid!=b.wid and a.instance!=b.instance, 'instance collision')
        report['concurrent']=a.mcp('status')
        check(report['concurrent']['active']>=2, 'missing active workspaces')
        for own,other in ((a,b),(b,a)):
            own.mcp('tools', workspace_id=other.wid, reject='foreign')
            own.observe('Workspace '+own.lane+' Run '+report['run'])
        list(pool.map(lambda c:c.exercise(), clients))
        report['agents']={c.lane:c.report() for c in clients}
        b.disconnect()  # EOF cleanup, checked against independent session receipt
        close=a.mcp('close',workspace_id=a.wid)
        check(close['closed'] is True and close['cleanup']=='verified' and close['workspace_id']==a.wid,
              'unverified cleanup')
        report['final']=a.mcp('status')
        check(report['initial']['active']==report['final']['active'], 'slot not reclaimed')
    report['lostAcknowledgement']='UNKNOWN'
    report['outcome']='MCP_VERIFIED'


def audit_trace(folder, report, agent, receipts):
    run=report['run']
    summary=report['agents'][agent]
    wid, instance=summary['workspace_id'], summary['instance_id']
    pending=None
    opened=closed=False
    observed=[]
    denied={}
    handles={}
    calls=[]
    request_ids=set()
    seen=set()
    for msg in load(folder/(agent+'.json')):
        check(msg['jsonrpc']=='2.0', 'protocol')
        if 'id' not in msg:
            check(msg['method'].startswith('notifications/'), 'unknown notification')
            continue
        if 'method' in msg:
            check(pending is None and msg['id'] not in seen, 'ambiguous request')
            seen.add(msg['id'])
            pending=msg
            continue
        check(pending and pending['id']==msg['id'] and 'result' in msg, 'uncorrelated response')
        req,pending=pending,None
        if req['method']!='tools/call':
            continue
        name=req['params']['name']
        params=req['params']['arguments']
        result=msg['result']
        if name=='workspace.open':
            data=result['structuredContent']
            check(not opened and params['profile']==data['profile']=='browser' and
                  data['instance_id']==instance and data['workspace_id']==wid, 'open mismatch')
            opened=True
        elif name=='workspace.tools' and result.get('isError'):
            check(params['workspace_id']==report['agents']['B' if agent=='A' else 'A']['workspace_id'],
                  'invalid foreign control')
            denied['foreign']=result['content'][0]['text'][:128]
        elif name=='workspace.close':
            check(params['workspace_id']==wid and result['structuredContent']['cleanup']=='verified'
                  and agent=='A' and not closed, 'unexpected close')
            closed=True
        elif name=='workspace.call':
            args=params['arguments']
            tool=params['tool']
            check(opened and not closed and params['workspace_id']==wid and tool in TOOLS and
                  args['instance_id']==instance and params['request_id'] not in request_ids,'scope or duplicate')
            request_ids.add(params['request_id'])
            if result.get('isError'):
                check(tool in ('browser.fill','browser.open'), 'unexpected failure')
                code='origin' if tool=='browser.open' else 'stale'
                check(code not in denied, 'duplicate failure')
                denied[code]=result['content'][0]['text'][:128]
                continue
            content=result['structuredContent']
            check(content['instance_id']==instance, 'response identity mismatch')
            if tool=='browser.open':
                check(args['url']==ORIGIN+f'/?run={run}&lane={agent}', 'navigation mismatch')
            elif tool=='browser.observe':
                data=content['data']
                handles={c['ref']: c.get('name','').strip().rstrip(':') for c in data['controls']}
                observed.append(' '.join(data['text'].split()))
            elif tool=='browser.invoke':
                calls.append(handles[args['ref']])
    check(pending is None and opened and closed==(agent=='A'), 'incomplete session')
    check(denied==DENIALS and denied==summary['denials'], 'negative controls')
    check(calls==(['Preview','Submit','Duplicate'] if agent=='A' else ['Preview','Submit']*2),
          'missing or repeated write')
    outcomes=['ACCEPTED','DUPLICATE'] if agent=='A' else ['REJECTED','UNKNOWN']
    for i,outcome in enumerate(outcomes):
        num=1 if agent=='A' else i+1
        check(any(f'{outcome} {run}-{agent}-{num}' in s for s in observed), 'readback mismatch')
    matching=[r for r in receipts if r.get('workspace_id')==wid or r.get('id')==instance]
    check(len(matching)==1,'missing or duplicate cleanup')
    row,=matching
    check(row['workspace_id']==wid and row['id']==instance and row['profile']=='browser'
          and row['state']=='stopped' and row['supervisorExited'] is True and row['removed'] is True,
          'cleanup mismatch')
    return row


def audit(folder, database, sessions):
    report=load(folder/'summary.json')
    check(report['outcome']=='MCP_VERIFIED' and report['lostAcknowledgement']=='UNKNOWN',
          'live checks not complete')
    run=report['run']
    rows=[json.loads(line) for line in sessions.read_text(encoding='utf-8-sig').splitlines() if line]
    receipts=[audit_trace(folder,report,lane,rows) for lane in 'AB']
    check(receipts[0]['id']!=receipts[1]['id'] and
          receipts[0]['workspace_id']!=receipts[1]['workspace_id'], 'ID collision')
    db=sqlite3.connect(database.resolve(strict=True).as_uri()+'?mode=ro',uri=True)
    try:
        db.execute('PRAGMA query_only=ON')
        db.execute('BEGIN')
        orders=db.execute('SELECT operation,lane,owner,item,region,units,receipt FROM orders '
                          'WHERE run=? ORDER BY operation',(run,)).fetchall()
        attempts=db.execute('SELECT operation,request,lane,owner,item,region,units,outcome FROM attempts '
                            'WHERE run=? ORDER BY lane,event',(run,)).fetchall()
    finally:
        db.close()
    a,b,c=run+'-A-1',run+'-B-1',run+'-B-2'
    check(attempts==[(a,a+'-q1','A','A','Parcel-A','East',3,'ACCEPTED'),
                     (a,a+'-q2','A','A','Parcel-A','East',3,'DUPLICATE'),
                     (b,b+'-q1','B','B','Too-Many','West',9,'REJECTED'),
                     (c,c+'-q1','B','B','Parcel-B','West',2,'LOST_ACK')], 'unexpected HTTP writes')
    check(orders==[(a,'A','A','Parcel-A','East',3,'R-'+a),
                   (c,'B','B','Parcel-B','West',2,'R-'+c)],'ledger mismatch')
    print(json.dumps(dict(outcome='PASS',run=run,attempts=attempts,orders=orders,cleanup=receipts,
                          lostAcknowledgement=dict(operation=c,client='UNKNOWN',ledger='COMMITTED',retries=0))))


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    if sys.argv[1:2]==['--audit']:
        parser.add_argument('folder',type=Path)
        parser.add_argument('database',type=Path)
        parser.add_argument('sessions',type=Path)
        args=parser.parse_args(sys.argv[2:])
        return audit(args.folder,args.database,args.sessions)
    parser.add_argument('studio',type=Path)
    parser.add_argument('id')
    parser.add_argument('output',type=Path)
    mode=parser.add_mutually_exclusive_group()
    mode.add_argument('--local',action='store_true')
    mode.add_argument('--prompt',action='store_true')
    args=parser.parse_args()
    args.output.mkdir(parents=True,exist_ok=False)
    warnings.simplefilter('error',getpass.GetPassWarning)
    secret=getpass.getpass('Fedora SSH password: ') if args.prompt else None
    check(not args.prompt or secret,'missing credential')
    report=dict(run=secrets.token_hex(8),outcome='UNKNOWN')
    try:
        exercise(args,secret,report)
    finally:
        save(args.output/'summary.json',report)
    print(json.dumps(report,ensure_ascii=False))


if __name__=='__main__':
    main()

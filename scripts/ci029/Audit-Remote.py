"""Reconcile Test-Remote.py traces with the Fedora node's independent shutdown receipts."""
from collections import Counter
from pathlib import Path
import argparse
import json

def audit(folder, receipts):
    if not __debug__:
        raise RuntimeError('Assertions must be enabled')
    report = {}
    for service in ('openapi', 'calculator', 'editor'):
        frames = json.loads((folder/(service+'.json')).read_text(encoding='utf-8'))
        ids = set()
        calls = Counter()
        instance = None
        rejected = 0
        pending = None
        for frame in frames:
            assert frame['jsonrpc'] == '2.0'
            if 'method' in frame:
                assert pending is None
                if frame['method'] == 'notifications/initialized':
                    continue
                assert frame['id'] not in ids
                ids.add(frame['id'])
                pending = frame
                continue
            assert pending and pending['id'] == frame['id']
            request, pending = pending, None
            result = frame['result']
            if request['method'] == 'initialize':
                assert result['serverInfo']['version'] == '0.4.0'
            elif request['method'] == 'tools/list':
                tools = result['tools']
                assert len(tools) == {'openapi':2,'calculator':5,'editor':6}[service]
                if service != 'openapi':
                    instance, = {tool['inputSchema']['properties']['instance_id']['const'] for tool in tools}
            elif request['method'] == 'tools/call':
                name = request['params']['name']
                args = request['params']['arguments']
                if args.get('instance_id') == 'wrong-session':
                    assert name == 'window.list' and result.get('isError')
                    rejected += 1
                    continue
                assert not result.get('isError')
                doc = result['structuredContent']
                calls[name] += 1
                if service != 'openapi':
                    assert instance and args['instance_id'] == doc['instance_id'] == instance
                else:
                    assert doc['executionAllowed'] is False
        assert pending is None
        assert not set(calls).intersection({'input.click','input.type','desktop.screenshot'})
        if service != 'openapi':
            assert rejected == 1
            receipt, = [row for row in receipts if row['id']==instance]
            assert receipt['state']=='stopped' and receipt['supervisorExited'] and receipt['removed']
            assert receipt['profile']==service
            assert calls['element.set_value']==(1 if service=='editor' else 0)
            assert calls['element.invoke']==(6 if service=='calculator' else 0)
        report[service] = {'session':instance, 'calls':dict(calls), 'wrongIdRejected':rejected}
    assert report['calculator']['session'] != report['editor']['session']
    return report

if __name__ == '__main__':
    ap=argparse.ArgumentParser()
    ap.add_argument('folder',type=Path)
    ap.add_argument('sessions',type=Path)
    args=ap.parse_args()
    rows=[json.loads(line) for line in args.sessions.read_text(encoding='utf-8').splitlines()]
    print(json.dumps(audit(args.folder,rows),indent=2))

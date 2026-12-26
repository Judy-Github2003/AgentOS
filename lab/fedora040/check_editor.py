"""Start a fresh isolated editor and verify one synthetic write, its readback, and cleanup."""
from pathlib import Path
import json
import subprocess
import sys
import time

BASE = Path(__file__).resolve().parent


def nodes(root):
    yield root
    for el in root.get('children', []):
        yield from nodes(el)


def run():
    trace = []
    child = subprocess.Popen([str(BASE/'desktop-mcp.sh'), 'editor'], cwd=BASE,
                             stdin=subprocess.PIPE, stdout=subprocess.PIPE)
    instance = None

    def request(method, params):
        msg = {'jsonrpc': '2.0', 'method': method, 'params': params}
        if method != 'notifications/initialized':
            msg['id'] = len(trace) + 1
        trace.append(msg)
        child.stdin.write((json.dumps(msg)+'\n').encode())
        child.stdin.flush()
        if 'id' not in msg:
            return
        while True:
            line = child.stdout.readline()
            if not line:
                raise RuntimeError('stdio closed')
            reply = json.loads(line)
            trace.append(reply)
            if 'id' in reply:
                assert reply['id'] == msg['id'] and 'result' in reply, reply
                return reply['result']

    def call(name, **kw):
        reply = request('tools/call', {'name': name, 'arguments': {'instance_id': instance, **kw}})
        if reply.get('isError'):
            raise RuntimeError(reply['structuredContent']['error'])
        data = reply['structuredContent']
        assert data['instance_id'] == instance
        return data['data']

    try:
        init = request('initialize', dict(protocolVersion='2025-06-18', capabilities={},
                                          clientInfo={'name': 'agentos-editor-test', 'version': '1'}))
        request('notifications/initialized', {})
        tools = request('tools/list', {})['tools']
        assert {t['name'] for t in tools} == {'system.info', 'window.list', 'element.tree', 'element.inspect',
                                               'element.invoke', 'element.set_value'}
        instance, = {t['inputSchema']['properties']['instance_id']['const'] for t in tools}
        assert instance.startswith('edit-')
        print('server', init['serverInfo'], 'session', instance)
        call('system.info')
        windows = call('window.list', include_hidden=True)['windows']
        fields = []
        for w in windows:
            tree = call('element.tree', window_id=w['window_id'], max_depth=32, max_nodes=1024)
            assert not tree['truncated']
            fields.extend(n for n in nodes(tree['root']) if 'EditableText' in n['capabilities']
                          and 'multi-line' in n['states'])
        print('windows', len(windows), 'document fields', len(fields))
        field, = fields
        args = {'element_id': field['element_id']}
        assert call('element.inspect', **args)['element']['text'] == ''
        sample = 'AgentOS · Fedora\n文本编辑器 ' + instance
        result = call('element.set_value', value=sample, **args)
        assert result['after'] == sample
        time.sleep(.2)
        value = call('element.inspect', **args)['element']['text']
        assert value == sample
        print('verified editor write and separate read', repr(value))
    finally:
        child.stdin.close()
        try:
            status = child.wait(timeout=16)
        except subprocess.TimeoutExpired:
            child.terminate()
            status = child.wait(timeout=16)
        trace_file = BASE/'logs'/f'check-{instance or "startup"}.json'
        trace_file.write_text(json.dumps(trace, ensure_ascii=False, indent=2), encoding='utf-8')
        print('stdio exit', status, 'trace', trace_file.name)
    assert status == 0
    sessions = map(json.loads, (BASE/'logs/lan-sessions.jsonl').read_text().splitlines())
    record, = (s for s in sessions if s['id'] == instance)
    assert record['state'] == 'stopped' and record['supervisorExited'] and record['removed']
    print('verified cleanup')


if __name__ == '__main__':
    if not __debug__:
        sys.exit('Remove Python optimization flags to run assertions.')
    run()

"""One MCP stream, one isolated desktop. No commands or session paths provided by the client."""
import asyncio
import contextlib
import importlib.util
import json
import os
from pathlib import Path
import shutil
import signal
import sys
import tempfile
import time

from app_profiles import APPLICATIONS

HERE = Path(__file__).resolve().parent
SHARED = {
    'system.info': 'Read the private session. Use the instance_id constant advertised by these tools.',
    'window.list': 'List windows of the application opened for this session.',
    'element.tree': 'Read the private application accessibility tree. Use max_depth=32 for nested GTK controls.',
    'element.inspect': 'Read a control and its semantic actions by its discovered ID.',
    'element.invoke': 'Invoke one advertised semantic action. Read back the result before taking another action.',
}


def configure(module, state):
    descriptions = SHARED.copy()
    if state['profile'] == 'editor':
        descriptions['element.set_value'] = 'Replace accessible text in this isolated editor and verify the value.'
    for name in list(module.TOOLS):
        if name not in descriptions:
            del module.TOOLS[name]
            del module.VALIDATORS[name]
            continue
        tool = module.TOOLS[name]
        tool.description = descriptions[name]
        schema = tool.inputSchema
        schema['properties']['instance_id'] = {'type': 'string', 'const': state['instance_id']}
        if name == 'element.inspect':
            schema.pop('oneOf')
            schema['properties'] = {k: schema['properties'][k] for k in ('instance_id', 'element_id')}
            schema['required'] = ['instance_id', 'element_id']
        module.VALIDATORS[name] = module.Draft202012Validator(schema)
    if module.TOOLS.keys() != descriptions.keys():
        raise RuntimeError('Unexpected upstream tool catalogue')


def serve(path):
    spec = importlib.util.spec_from_file_location('fedora_stdio', HERE/'runtime/mcp/agentos_server.py')
    mcp = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mcp)
    state = mcp.load_manifest(path)
    mcp.bind_environment(state)
    configure(mcp, state)
    asyncio.run(mcp.serve(state))


def isolated_env(folder, profile):
    for name in ('DISPLAY', 'WAYLAND_DISPLAY', 'WAYLAND_SOCKET', 'XAUTHORITY', 'XDG_RUNTIME_DIR',
                 'DBUS_SESSION_BUS_ADDRESS', 'AT_SPI_BUS_ADDRESS', 'SSH_AUTH_SOCK', 'LANGUAGE'):
        os.environ.pop(name, None)
    home = folder / 'home'
    home.mkdir(mode=0o700)
    os.environ.update(AOS_DESKTOP_PROFILE=profile, AOS_LAUNCHER_PID=str(os.getpid()),
                      AGENTOS_STATE_DIR=str(folder), HOME=str(home), LC_ALL='C.UTF-8')
    for name in ('CONFIG', 'CACHE', 'DATA', 'STATE'):
        os.environ['XDG_' + name + '_HOME'] = str(home/name.lower())


def shutdown(_number, _frame):
    raise KeyboardInterrupt


def run(profile):
    from desktop import supervisor
    os.umask(0o077)
    if not os.access(APPLICATIONS[profile], os.X_OK):
        raise RuntimeError('Missing executable: ' + APPLICATIONS[profile])
    folder = Path(tempfile.mkdtemp(prefix='a4.', dir='/tmp'))
    instance = ('calc-' if profile == 'calculator' else 'edit-') + os.urandom(4).hex()
    location = folder / instance
    owner = os.environ.pop("AGENTOS_WORKSPACE_ID", None)
    isolated_env(folder, profile)
    for sig in (signal.SIGTERM, signal.SIGHUP):
        signal.signal(sig, shutdown)
    try:
        with contextlib.redirect_stdout(None):
            supervisor.start(location)
        serve(supervisor.manifest_for(location))
    finally:
        for sig in (signal.SIGTERM, signal.SIGHUP, signal.SIGINT):
            signal.signal(sig, signal.SIG_IGN)
        supervisor.stop(location)
        manifest = supervisor.load_manifest(location)
        if manifest:
            if manifest['instance_id'] != instance or supervisor.supervised_live(manifest):
                raise RuntimeError('Session ownership or shutdown verification failed.')
            group = manifest['supervisor_pid']
            if not supervisor.wait_until(lambda: not supervisor.group_members(group), time.monotonic()+3):
                raise RuntimeError('Private desktop process group still active.')
            phase = manifest['phase']
        else:
            phase = 'not-started'
        if folder.resolve() != folder or folder.stat().st_uid != os.getuid():
            raise RuntimeError('Private directory ownership changed.')
        shutil.rmtree(folder)
        record = dict(id=instance, profile=profile, state=phase, supervisorExited=True,
                      removed=not folder.exists())
        if owner:
            record['workspace_id'] = owner
        with (HERE/'logs/lan-sessions.jsonl').open('a', encoding='utf-8') as log:
            log.write(json.dumps(record)+'\n')


if __name__ == '__main__':
    if len(sys.argv) != 2 or sys.argv[1] not in APPLICATIONS:
        raise SystemExit('Expected calculator or editor.')
    try:
        run(sys.argv[1])
    except KeyboardInterrupt:
        raise SystemExit(130)

"""AT-SPI selection is bound to the exact executable, PID, process group and birth tick."""
from pathlib import Path

APPLICATIONS = {
    'calculator': '/usr/bin/gnome-calculator',
    'editor': '/usr/bin/gnome-text-editor',
}


def owned_pid(state, proc=Path('/proc')):
    try:
        pid = state['pids']['gtk']
        group = state['supervisor_pid']
        if type(pid) is not int or pid < 1 or type(group) is not int or group < 1:
            return None
        process = proc / str(pid)
        fields = (process/'stat').read_text().rsplit(') ', 1)[1].split()
        if fields[0] in ('Z', 'X') or int(fields[2]) != group:
            return None
        if int(fields[19]) != state['process_start_ticks']['gtk']:
            return None
        if not (process/'exe').samefile(APPLICATIONS[state['profile']]):
            return None
        return pid
    except (KeyError, OSError, IndexError, TypeError, ValueError):
        return None


def attached_windows(backend, children, error):
    pid = owned_pid(backend.state)
    if not pid:
        raise error('OUT_OF_SCOPE', 'The launched application is no longer available.')
    desktop = backend.pyatspi.Registry.getDesktop(0)
    if desktop is None:
        raise error('BACKEND_UNAVAILABLE', 'Private AT-SPI registry unavailable.')
    desktop.clear_cache()
    matches = []
    for app in children(desktop):
        if app.get_process_id() != pid:
            continue
        windows = [w for w in children(app) if w.get_process_id() == pid]
        if windows:
            matches.append((app, windows))
    if len(matches) > 1:
        raise error('OUT_OF_SCOPE', 'Ambiguous AT-SPI applications for the owned PID.')
    return matches[0] if matches else (None, [])


def application_ready(backend, nodes):
    for _, elements in nodes:
        for el in elements:
            if backend.state['profile'] == 'calculator':
                if el.get_role_name() == 'button' and el.get_name() == '=':
                    return True
            elif 'EditableText' in backend.interfaces(el) and 'multi-line' in backend.states(el):
                return True
    return False

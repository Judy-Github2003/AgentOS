"""Build an app-aware overlay from the pinned Linux AgentOS P0 Python modules."""
import argparse
from pathlib import Path
import os
import tempfile

HERE = Path(__file__).resolve().parent
FILES = ('desktop/supervisor.py', 'adapters/atspi_backend.py',
         'observer/atspi_events.py', 'mcp/agentos_server.py')


def replace(text, old, new):
    if text.count(old) != 1:
        raise ValueError(f'Unexpected upstream source, need exactly one {old!r}')
    return text.replace(old, new)


def adapt(source):
    data = {name: (source / name).read_text(encoding='utf-8') for name in FILES}
    supervisor, backend, observer, server = FILES
    text = data[supervisor]
    # The prepared 0.3.7 Fedora tree already has the explicit registry.
    if 'self.spawn("atspi_registry"' not in text:
        marker = '        self.spawn("openbox", ["openbox"], environment)'
        text = replace(text, marker, '''        def registry_owned():
            return dbus_call(
                atspi_bus, "org.freedesktop.DBus", "/org/freedesktop/DBus",
                "org.freedesktop.DBus.NameHasOwner", "org.a11y.atspi.Registry",
                environment=environment,
            ) == "(true,)"
        if not registry_owned():
            self.spawn("atspi_registry", ["/usr/libexec/at-spi2-registryd"], environment)
            self.ready(registry_owned, "the private AT-SPI registry")

''' + marker)
    text = replace(text, '        self.spawn("gtk", [sys.executable, str(REPO / "adapters" / "gtk_sample.py")], environment)',
                   '''        from app_profiles import APPLICATIONS
        profile = os.environ["AOS_DESKTOP_PROFILE"]
        self.manifest["profile"] = profile
        self.spawn("gtk", [APPLICATIONS[profile]], environment)''')
    text = replace(text, '        GDK_BACKEND="x11",', '        GDK_BACKEND="x11", GTK_A11Y="atspi", GSK_RENDERER="cairo",')
    text = replace(text, '    def check_children(self):', '''    def check_children(self):
        if os.getppid() != int(os.environ["AOS_LAUNCHER_PID"]):
            raise InterruptedError("launcher exited")''')
    data[supervisor] = text
    text = data[backend]
    start = text.index('    def demo(self):')
    end = text.index('    def windows(self):', start)
    data[backend] = text[:start] + '''    def demo(self):
        from app_profiles import attached_windows
        return attached_windows(self, children, ToolError)

''' + text[end:]
    text = replace(data[observer], '                if any(node.get_name() == "Demo Text" for _, elements in nodes for node in elements):',
                   '''                from app_profiles import application_ready
                if application_ready(self.backend, nodes):''')
    data[observer] = text.replace('The GTK sample', 'The requested private application')
    data[server] = replace(data[server], 'Server("agentos-p0", version="0.1.0")',
                           'Server("agentos-fedora-desktop", version="0.4.0")')
    for name, content in data.items():
        compile(content, name, 'exec')
    return data


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('base', type=Path, help='Existing Fedora runtime containing env.sh')
    parser.add_argument('--source', type=Path, help='Repository root (default BASE/src)')
    args = parser.parse_args()
    os.umask(0o077)
    base = args.base.resolve(strict=True)
    if not (base/'env.sh').is_file():
        parser.error('The base must provide env.sh')
    data = adapt(args.source or base/'src')
    target = HERE/'runtime'
    if target.exists() and not (target/'agentos-040-base').is_file():
        parser.error('Refusing to write to an unrelated runtime directory')
    target.mkdir(exist_ok=True)
    (HERE/'logs').mkdir(exist_ok=True)
    data['agentos-040-base'] = str(base) + '\n'
    for relative, text in data.items():
        path = target / relative
        path.parent.mkdir(parents=True, exist_ok=True)
        with tempfile.NamedTemporaryFile('w', dir=path.parent, encoding='utf-8', newline='\n', delete=False) as f:
            f.write(text)
        os.replace(f.name, path)
    (HERE/'desktop-mcp.sh').chmod(0o700)
    print('AgentOS Fedora overlay ready:', HERE)


if __name__ == '__main__':
    main()

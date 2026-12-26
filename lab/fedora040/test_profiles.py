"""Offline tests. No SSH server, desktop, or Python MCP installation required."""
from pathlib import Path
from types import SimpleNamespace as Item
import tempfile
import unittest
from unittest.mock import patch

import app_profiles as profiles
import prepare
import run_desktop


class ProfileTests(unittest.TestCase):
    def test_overlay(self):
        src = Path(__file__).resolve().parents[2]
        files = prepare.adapt(src)
        self.assertEqual(len(files), 4)
        self.assertEqual(files['desktop/supervisor.py'].count('self.spawn("atspi_registry"'), 1)
        self.assertNotIn('gtk_sample.py', files['desktop/supervisor.py'])
        self.assertNotIn('Demo Text', files['observer/atspi_events.py'])
        self.assertNotIn('app.get_name() != APP_NAME', files['adapters/atspi_backend.py'])

    def test_unknown_source(self):
        with self.assertRaises(ValueError):
            prepare.replace('BB', 'B', 'one')

    def test_missing_pid(self):
        self.assertIsNone(profiles.owned_pid({}))

    def test_process_identity(self):
        with tempfile.TemporaryDirectory(dir=Path(__file__).parent) as d:
            proc = Path(d)
            app = proc/'123'
            app.mkdir()
            (app/'exe').touch()
            # After the final ) /proc/PID/stat has state, ppid, pgrp, ..., starttime.
            (app/'stat').write_text('123 (x ) y) S 7 9 ' + '0 '*16 + '33\n')
            state = dict(profile='editor', pids={'gtk': 123}, supervisor_pid=9, process_start_ticks={'gtk': 33})
            with patch.dict(profiles.APPLICATIONS, editor=str(app/'exe')):
                self.assertEqual(profiles.owned_pid(state, proc), 123)
                self.assertIsNone(profiles.owned_pid(dict(state, supervisor_pid=8), proc))
                self.assertIsNone(profiles.owned_pid(dict(state, process_start_ticks={'gtk': 34}), proc))
                self.assertIsNone(profiles.owned_pid(dict(state, profile='unlisted'), proc))
            with patch.dict(profiles.APPLICATIONS, editor=str(app/'stat')):
                self.assertIsNone(profiles.owned_pid(state, proc))

    @patch.object(profiles, 'owned_pid', return_value=123)
    def test_windows_for_current_instance_only(self, _):
        owned = Item(get_process_id=lambda: 123)
        other = Item(get_process_id=lambda: 124)
        app = Item(get_process_id=lambda: 123, children=[other,owned])
        desk = Item(clear_cache=lambda: None, children=[app, other])
        registry = Item(getDesktop=lambda _: desk)
        backend = Item(state={}, pyatspi=Item(Registry=registry))
        self.assertEqual(profiles.attached_windows(backend, lambda n: n.children, ValueError), (app,[owned]))
        desk.children.append(app)
        with self.assertRaises(ValueError):
            profiles.attached_windows(backend, lambda n: n.children, ValueError)

    def test_tool_schemas(self):
        for profile in profiles.APPLICATIONS:
            names = list(run_desktop.SHARED) + ['element.set_value', 'desktop.screenshot', 'input.type']
            tools = {name: Item(inputSchema={'properties': {'instance_id': {}, 'element_id': {}, 'point': {}},
                                              'oneOf': []}) for name in names}
            module = Item(TOOLS=tools, VALIDATORS=dict.fromkeys(names), Draft202012Validator=lambda s:s)
            run_desktop.configure(module, dict(instance_id='local', profile=profile))
            self.assertEqual(set(module.TOOLS), set(module.VALIDATORS))
            self.assertEqual('element.set_value' in module.TOOLS, profile=='editor')
            self.assertNotIn('input.type', module.TOOLS)
            self.assertNotIn('desktop.screenshot', module.TOOLS)
            self.assertNotIn('point', module.VALIDATORS['element.inspect']['properties'])
            self.assertTrue(all(s['properties']['instance_id']['const']=='local'
                                for s in module.VALIDATORS.values()))


if __name__ == '__main__':
    unittest.main()

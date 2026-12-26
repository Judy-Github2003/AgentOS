"""No desktop interaction. Test geometry, changed views and single-turn gates."""
from pathlib import Path
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import Mock, patch

from PIL import Image
import portal
import agentos_live as live


class Geometry(unittest.TestCase):
    def test_us_layout(self):
        self.assertEqual([portal.KEYS[k] for k in "wb8. "], [17, 48, 9, 52, 57])
        self.assertEqual(len(portal.KEYS), 38)

    def test_stale_sample_is_never_reused(self):
        instance = object.__new__(portal.Portal)
        instance.live = Mock()
        instance.sample = object()
        instance.ready = Mock()
        instance.ready.__enter__ = Mock()
        instance.ready.__exit__ = Mock(return_value=False)
        instance.ready.wait_for.return_value = False
        instance.seq = 3
        with self.assertRaisesRegex(RuntimeError, "stalled"):
            instance.latest()

    def test_scale(self):
        x, y = portal.project(319, 239, (640, 480), (1280, 960))
        self.assertEqual((639, 479), (x, y))
        for x, y in [(-1, 0), (20, -1), (640, 0), (0, 480)]:
            with self.assertRaises(ValueError):
                portal.project(x, y, (640, 480), (1280, 960))

    def test_changed_view(self):
        original = Image.new("RGB", (640, 480), "white")
        self.assertTrue(portal.same_view(original, original.copy()))
        self.assertFalse(portal.same_view(original, original.resize((641, 480))))
        popup = original.copy()
        popup.paste("black", (75, 75, 310, 180))
        self.assertFalse(portal.same_view(original, popup))

    def test_reference_consumed_on_mismatch(self):
        instance = object.__new__(portal.Portal)
        instance.ref = "one"
        instance.when = portal.time.monotonic()
        instance.review = Image.new("RGB", (20, 30), "white")
        instance.latest = lambda: Image.new("RGB", (20, 30), "black")
        with self.assertRaises(RuntimeError):
            instance.guard("one")
        with self.assertRaises(ValueError):
            instance.guard("one")
        instance.ref = "two"
        instance.when -= 120
        with self.assertRaises(ValueError):
            instance.guard("two")


class Actions(unittest.TestCase):
    def setUp(self):
        self.stub = Mock()
        self.options = SimpleNamespace(title="selected", marker="wbtest000",
                                       message="wbtest000 simple check", thread="synthetic")
        self.status = {"state": "READY"}
        state = patch.multiple(live, portal=self.stub, check=lambda: self.status,
                               opts=self.options, keyboard="evdev", tried=set(), draft_started=False, draft=False, attempted=False)
        state.start()
        self.addCleanup(state.stop)

    def test_wrong_title_and_existing_work(self):
        with self.assertRaises(ValueError):
            live.compose("ref", "other", self.options.marker)
        for state in ("BUSY", "UNKNOWN", "DUPLICATE", "REPLIED", "WAITING"):
            self.status["state"] = state
            with self.assertRaises(ValueError):
                live.compose("ref", "selected", self.options.marker)
        self.stub.type_line.assert_not_called()

    def test_send_only_after_correlated_prefix(self):
        live.keyboard = None
        with self.assertRaises(ValueError):
            live.compose("r1", "selected", self.options.marker)
        with self.assertRaises(ValueError):
            live.prefix("r1", "selected", False)
        live.prefix("r2", "selected", True)
        self.stub.type_line.assert_called_once_with("r2", self.options.marker, "evdev")
        with self.assertRaises(ValueError):
            live.prefix("r3", "selected", True)
        with self.assertRaises(ValueError):
            live.compose("r4", "selected", "other " + self.options.marker)
        live.compose("r5", "selected", self.options.marker)
        self.stub.type_line.assert_called_with("r5", " simple check", "evdev")

    def test_wrong_draft_and_partial_typing(self):
        self.stub.type_line.side_effect = RuntimeError("interrupted")
        with self.assertRaises(RuntimeError):
            live.compose("r1", "selected", self.options.marker)
        with self.assertRaises(ValueError):
            live.compose("r1", "selected", self.options.marker)
        with self.assertRaises(ValueError):
            live.submit("r2", "selected", "other")
        with self.assertRaises(ValueError):
            live.submit("r2", "selected", self.options.message)
        self.stub.enter.assert_not_called()

    def test_title_line_and_state_must_still_match(self):
        live.compose("r1", "selected", self.options.marker)
        for name, line in (("selected", "altered"), ("other", self.options.message)):
            with self.assertRaises(ValueError):
                live.submit("r2", name, line)
        self.status["state"] = "BUSY"
        with self.assertRaises(ValueError):
            live.submit("r3", "selected", self.options.message)
        self.stub.enter.assert_not_called()

    def test_unknown_does_not_replay(self):
        with tempfile.TemporaryDirectory() as tmp, patch.object(live, "Path", lambda name: Path(tmp)/name):
            live.compose("r1", "selected", self.options.marker)
            self.stub.enter.side_effect = RuntimeError("disconnected after keydown")
            with self.assertRaises(RuntimeError):
                live.submit("r2", "selected", self.options.message)
            with self.assertRaises(ValueError):
                live.submit("r3", "selected", self.options.message)
            self.stub.enter.assert_called_once()
            self.assertTrue((Path(tmp)/"sent-wbtest000").is_file())


if __name__ == "__main__":
    unittest.main()

"""Synthetic in-memory rollouts only. No session files or desktop required."""
from io import StringIO
import json
from pathlib import Path
import unittest
from unittest.mock import patch

if __package__:
    from .receipt import inspect_turn
else:
    from receipt import inspect_turn


THREAD = "synthetic-thread"
CWD = "/synthetic/work"
PATH = Path(f"rollout-{THREAD}.jsonl")
MARKER = "aB123456"
META = {"type": "session_meta", "payload": {"id": THREAD, "cwd": CWD}}


def event(name, turn="A"):
    return {"type": "event_msg", "payload": {"type": name, "turn_id": turn}}


def message(role, text=MARKER, phase=None, **extra):
    kind = "input_text" if role == "user" else "output_text"
    return {"type": "response_item", "payload": {
        "type": "message", "role": role, "phase": phase,
        "content": [{"type": kind, "text": text}], **extra,
    }}


START = event("task_started")
USER = message("user", MARKER + " " + MARKER)
ANSWER = message("assistant", "收到 " + MARKER, "final_answer")


class ReceiptTests(unittest.TestCase):
    def read(self, *records, header=META, tail=""):
        text = "".join(json.dumps(r) + "\n" for r in (header, *records)) + tail
        with patch.object(Path, "open", return_value=StringIO(text)) as opened:
            result = inspect_turn(PATH, THREAD, CWD, MARKER)
            opened.assert_called_once_with("r", encoding="utf-8")
        return json.loads(json.dumps(result))

    def test_identity_before_inspection(self):
        with patch.object(Path, "open") as opened:
            with self.assertRaises(ValueError):
                inspect_turn("other.jsonl", THREAD, CWD, MARKER)
            for marker in ("short", "a" * 33, "1234567中", "1234567_"):
                with self.assertRaises(ValueError):
                    inspect_turn(PATH, THREAD, CWD, marker)
            opened.assert_not_called()
        for header in (START, dict(META, payload=dict(META["payload"], id="other")),
                       dict(META, payload=dict(META["payload"], cwd=CWD + "/"))):
            with self.assertRaises(ValueError):
                self.read(USER, ANSWER, header=header)
        with self.assertRaises(ValueError):
            self.read(USER, ANSWER, tail="{")

    def test_idle_and_active(self):
        self.assertEqual(self.read(ANSWER), {"state": "READY", "user_count": 0})
        self.assertEqual(self.read(START), {"state": "BUSY", "user_count": 0})
        self.assertEqual(self.read(START, event("task_complete", "B"))["state"], "BUSY")
        for name in ("task_complete", "turn_aborted"):
            self.assertEqual(self.read(START, event(name))["state"], "READY")

    def test_only_marked_user_messages_count(self):
        echo = {"type": "event_msg", "payload": {"type": "user_message", "message": MARKER}}
        self.assertEqual(self.read(echo, message("developer"), ANSWER, START, USER,
                                   message("assistant", MARKER, "commentary")),
                         {"state": "WAITING", "user_count": 1})
        self.assertEqual(self.read(USER, ANSWER, USER, ANSWER),
                         {"state": "DUPLICATE", "user_count": 2})

    def test_other_turns_never_leak(self):
        for boundary in (message("user", "unrelated"), event("task_started", "B"),
                         event("turn_aborted"), event("task_complete"),
                         {"type": "turn_context", "payload": {"turn_id": "B"}},
                         message("assistant", "other text", "final_answer"),
                         message("assistant", MARKER, "final_answer", turn_id="B")):
            with self.subTest(boundary=boundary):
                self.assertEqual(self.read(START, USER, boundary, ANSWER),
                                 {"state": "UNKNOWN", "user_count": 1})

    def test_only_output_text_of_matching_final(self):
        result = self.read(START, USER, message("assistant", "private", "commentary"),
                           ANSWER, event("task_complete"), message("user", "next"), ANSWER)
        self.assertEqual(result, {"state": "REPLIED", "user_count": 1, "reply": "收到 " + MARKER})
        hidden = message("assistant", phase="final_answer",
                         content=[{"type": "input_text", "text": MARKER}])
        self.assertNotIn("reply", self.read(USER, hidden))
        answer = message("assistant", "字" * 740 + MARKER, "final_answer")
        limited = self.read(USER, answer)
        self.assertIn(MARKER, limited["reply"])
        self.assertEqual(len(limited["reply"]), 700)


if __name__ == "__main__":
    unittest.main()

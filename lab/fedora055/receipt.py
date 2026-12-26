"""Read-only reconciliation of one marked exchange in a pinned Codex rollout."""
import json
from pathlib import Path
import re


def _record(line):
    try:
        record = json.loads(line)
    except ValueError:
        raise ValueError("Invalid or incomplete rollout record") from None
    if not isinstance(record, dict) or not isinstance(record.get("payload"), dict):
        raise ValueError("Invalid rollout record")
    return record["type"] if isinstance(record.get("type"), str) else None, record["payload"]


def _text(message, kind):
    parts = message.get("content")
    if not isinstance(parts, list) or any(not isinstance(p, dict) for p in parts):
        raise ValueError("Invalid message content")
    texts = [p.get("text") for p in parts if p.get("type") == kind]
    if any(not isinstance(t, str) for t in texts):
        raise ValueError("Invalid text block")
    return "".join(texts)


def inspect_turn(path, thread_id, cwd, marker):
    """Return only the count, state and, if proven, a bounded matching final answer."""
    path = Path(path)
    if not isinstance(thread_id, str) or not thread_id or not path.name.endswith(thread_id + ".jsonl"):
        raise ValueError("Unexpected rollout filename")
    if not isinstance(cwd, str) or not cwd:
        raise ValueError("Expected a working directory")
    if not isinstance(marker, str) or not re.fullmatch(r"[A-Za-z0-9]{8,32}", marker):
        raise ValueError("Invalid marker")

    count = 0
    active = []
    waiting = False
    reply = None
    turn = None
    with path.open("r", encoding="utf-8") as source:
        kind, meta = _record(source.readline())
        if kind != "session_meta" or meta.get("id") != thread_id or meta.get("cwd") != cwd:
            raise ValueError("Unexpected session identity")
        for line in source:
            kind, item = _record(line)
            event = item.get("type")
            turn_id = item.get("turn_id")
            if kind == "session_meta":
                raise ValueError("Repeated session header")
            if kind == "event_msg":
                if event == "task_started":
                    waiting = False
                    active.append(turn_id)
                elif event in ("task_complete", "turn_aborted"):
                    if active and (turn_id is None or active[-1] is None):
                        active.pop()
                    elif turn_id in active:
                        active.remove(turn_id)
                    if turn is None or turn_id in (None, turn):
                        waiting = False
                continue
            if kind == "turn_context" and waiting and turn_id is not None:
                if turn is None:
                    turn = turn_id
                elif turn_id != turn:
                    waiting = False
            if kind != "response_item" or event != "message":
                continue
            if item.get("role") == "user":
                waiting = False
                if marker in _text(item, "input_text"):
                    count += 1
                    turn = active[-1] if active else None
                    waiting = turn is None or turn_id in (None, turn)
                    if turn is None:
                        turn = turn_id
            elif waiting and item.get("role") == "assistant" and item.get("phase") == "final_answer":
                waiting = False
                text = _text(item, "output_text")
                if marker in text and (turn is None or turn_id in (None, turn)):
                    # Keep the marker even if it is near the end of a long answer.
                    start = max(0, text.index(marker) + len(marker) - 700)
                    reply = text[start:start + 700]

    if count > 1:
        return {"state": "DUPLICATE", "user_count": count}
    if reply is not None:
        return {"state": "REPLIED", "user_count": count, "reply": reply}
    if count:
        return {"state": "WAITING" if waiting else "UNKNOWN", "user_count": count}
    return {"state": "BUSY" if active else "READY", "user_count": 0}

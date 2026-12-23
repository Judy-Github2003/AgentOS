"""Local AgentOS P1 business API. The configured Rust runtime owns all writes."""
import json
import os
import subprocess
import threading


class BusinessError(RuntimeError):
    def __init__(self, response):
        self.response = response
        super().__init__(f"{response.get('code')}: {response.get('message')}")


class Client:
    """A client binds to one administrator-configured lab instance and role."""
    def __init__(self, executable, *, env=None):
        self._process = subprocess.Popen(
            [os.fspath(executable), "--jsonl"], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
            text=True, encoding="utf-8", env=env, bufsize=1,
        )
        self._lock = threading.Lock()

    def request(self, tool, arguments=None, *, context=None):
        message = {"tool": tool, "arguments": arguments or {}, "context": context or {}}
        with self._lock:
            self._process.stdin.write(json.dumps(message, separators=(",", ":")) + "\n")
            self._process.stdin.flush()
            line = self._process.stdout.readline()
        if not line:
            raise ConnectionError("Runtime disconnected. Check operation.status before any write retry.")
        return json.loads(line)

    def call(self, tool, arguments=None, *, context=None):
        response = self.request(tool, arguments, context=context)
        if not response.get("ok"):
            raise BusinessError(response)
        return response["result"]

    def close(self):
        with self._lock:
            if not self._process.stdin.closed:
                self._process.stdin.close()
            try:
                self._process.wait(timeout=30)
            except subprocess.TimeoutExpired:
                self._process.kill()
                self._process.wait()
            self._process.stdout.close()

    def __enter__(self):
        return self

    def __exit__(self, *exc):
        self.close()

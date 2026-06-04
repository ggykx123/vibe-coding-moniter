import json
import tempfile
import threading
import unittest
import unittest.mock
from pathlib import Path
from urllib.error import HTTPError
from urllib.request import Request, urlopen

from server.codex_monitor_server.daemon import MonitorHTTPServer, MonitorHandler
from server.codex_monitor_server.state import MonitorState, StateStore, Status


class HTTPDaemonTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.store = StateStore(Path(self.tmp.name) / "status.json")
        self.server = MonitorHTTPServer(("127.0.0.1", 0), MonitorHandler, store=self.store, write_token="secret")
        self.thread = threading.Thread(target=self.server.serve_forever, daemon=True)
        self.thread.start()
        host, port = self.server.server_address
        self.base_url = f"http://{host}:{port}"

    def tearDown(self):
        self.server.shutdown()
        self.server.server_close()
        self.thread.join(timeout=2)
        self.tmp.cleanup()

    def test_status_endpoint_returns_json(self):
        with urlopen(f"{self.base_url}/status", timeout=2) as resp:
            payload = json.loads(resp.read().decode("utf-8"))

        self.assertEqual(resp.status, 200)
        self.assertEqual(payload["state"], 0)
        self.assertEqual(payload["state_name"], "IDLE")

    def test_post_event_requires_token(self):
        body = json.dumps({"event": "turn.started"}).encode("utf-8")
        req = Request(f"{self.base_url}/event", data=body, method="POST")
        req.add_header("Content-Type", "application/json")

        with self.assertRaises(HTTPError) as ctx:
            urlopen(req, timeout=2)

        self.assertEqual(ctx.exception.code, 401)

    def test_post_event_updates_status(self):
        body = json.dumps({"event": "turn.started", "task_id": "abc"}).encode("utf-8")
        req = Request(f"{self.base_url}/event", data=body, method="POST")
        req.add_header("Content-Type", "application/json")
        req.add_header("X-Codex-Monitor-Token", "secret")

        with urlopen(req, timeout=2) as resp:
            payload = json.loads(resp.read().decode("utf-8"))

        self.assertEqual(resp.status, 200)
        self.assertEqual(payload["state"], 1)
        self.assertEqual(payload["task_id"], "abc")


class ProcessDetectHTTPDaemonTest(unittest.TestCase):
    def test_status_endpoint_uses_process_detect_when_enabled(self):
        with tempfile.TemporaryDirectory() as tmp:
            store = StateStore(Path(tmp) / "status.json")
            server = MonitorHTTPServer(("127.0.0.1", 0), MonitorHandler, store=store, process_detect=True)
            server.store.update(MonitorState.ERROR, message="state file should not be used")
            server.process_detect = True
            thread = threading.Thread(target=server.serve_forever, daemon=True)
            thread.start()
            host, port = server.server_address
            try:
                with unittest.mock.patch(
                    "server.codex_monitor_server.daemon.detect_status",
                    return_value=Status(MonitorState.WORKING, 123, task_id="pid:1", message="detected"),
                ):
                    with urlopen(f"http://{host}:{port}/status", timeout=2) as resp:
                        payload = json.loads(resp.read().decode("utf-8"))
            finally:
                server.shutdown()
                server.server_close()
                thread.join(timeout=2)

        self.assertEqual(payload["state"], 1)
        self.assertEqual(payload["state_name"], "WORKING")
        self.assertEqual(payload["task_id"], "pid:1")


if __name__ == "__main__":
    unittest.main()

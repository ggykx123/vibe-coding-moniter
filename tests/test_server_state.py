import json
import tempfile
import unittest
from pathlib import Path

from server.codex_monitor_server.state import MonitorState, StateStore, parse_state, state_from_event


class StateStoreTest(unittest.TestCase):
    def test_read_missing_file_creates_idle_status(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "status.json"
            store = StateStore(path)

            status = store.read()

            self.assertEqual(status.state, MonitorState.IDLE)
            self.assertTrue(path.exists())

    def test_update_writes_protocol_payload(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "status.json"
            store = StateStore(path)

            status = store.update(MonitorState.WORKING, task_id="t1", message="started")

            payload = json.loads(path.read_text(encoding="utf-8"))
            self.assertEqual(status.state, MonitorState.WORKING)
            self.assertEqual(payload["state"], 1)
            self.assertEqual(payload["state_name"], "WORKING")
            self.assertEqual(payload["timestamp"], payload["updated_at"])
            self.assertEqual(payload["task_id"], "t1")

    def test_parse_state_accepts_names_numbers_and_events(self):
        self.assertEqual(parse_state("idle"), MonitorState.IDLE)
        self.assertEqual(parse_state("waiting-input"), MonitorState.WAITING_INPUT)
        self.assertEqual(parse_state("2"), MonitorState.WAITING_INPUT)
        self.assertEqual(state_from_event("turn.started"), MonitorState.WORKING)
        self.assertEqual(state_from_event("turn.completed"), MonitorState.IDLE)


if __name__ == "__main__":
    unittest.main()

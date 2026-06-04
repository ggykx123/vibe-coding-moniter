import unittest
import tempfile
import unittest.mock
from pathlib import Path

from server.codex_monitor_server.detect import (
    CodexProcess,
    aggregate_lights,
    aggregate_state,
    detect_open_sessions,
    infer_session_from_log,
    is_codex_process,
    parse_iso_timestamp,
    parse_ps_line,
)
from server.codex_monitor_server.state import MonitorState


class DetectTest(unittest.TestCase):
    def test_parse_ps_line(self):
        line = "123 1 Sl codex /usr/bin/codex --foo"

        process = parse_ps_line(line)

        self.assertIsNotNone(process)
        self.assertEqual(process.pid, 123)
        self.assertEqual(process.ppid, 1)
        self.assertEqual(process.command, "codex")
        self.assertEqual(process.args, "/usr/bin/codex --foo")

    def test_is_codex_process_detects_codex_cli(self):
        process = CodexProcess(
            pid=123,
            ppid=1,
            stat="Sl",
            command="codex",
            args="/opt/codex/bin/codex",
        )

        self.assertTrue(is_codex_process(process))

    def test_is_codex_process_ignores_monitor_server(self):
        process = CodexProcess(
            pid=123,
            ppid=1,
            stat="S",
            command="python3",
            args="-m server.codex_monitor_server serve",
        )

        self.assertFalse(is_codex_process(process))

    def test_is_codex_process_accepts_codex_sandbox_even_if_command_mentions_monitor(self):
        process = CodexProcess(
            pid=1,
            ppid=0,
            stat="Ss",
            command="3",
            args="bwrap --argv0 codex-linux-sandbox -- /opt/bin/codex python3 -m server.codex_monitor_server detect",
        )

        self.assertTrue(is_codex_process(process))

    def test_parse_iso_timestamp_accepts_nanoseconds(self):
        self.assertEqual(parse_iso_timestamp("2026-06-03T09:55:02.729123456Z"), 1780480502)

    def test_infer_session_from_log_completed(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            session = root / "rollout-2026-06-03T00-00-00-thread-1.jsonl"
            session.write_text(
                "\n".join(
                    [
                        '{"timestamp":"2026-06-03T09:00:00.000Z","type":"session_meta","payload":{"id":"thread-1","cwd":"/work"}}',
                        '{"timestamp":"2026-06-03T09:01:00.000Z","type":"event_msg","payload":{"type":"task_complete"}}',
                    ]
                )
                + "\n",
                encoding="utf-8",
            )

            result = infer_session_from_log("thread-1", pid=11, sessions_root=root)

        self.assertEqual(result.state, "completed")
        self.assertEqual(result.cwd, "/work")
        self.assertEqual(result.pid, 11)

    def test_infer_session_from_log_later_activity_overrides_completed(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            session = root / "rollout-thread-2.jsonl"
            session.write_text(
                "\n".join(
                    [
                        '{"timestamp":"2026-06-03T09:00:00.000Z","type":"session_meta","payload":{"id":"thread-2","cwd":"/work"}}',
                        '{"timestamp":"2026-06-03T09:01:00.000Z","type":"event_msg","payload":{"type":"task_complete"}}',
                        '{"timestamp":"2026-06-03T09:02:00.000Z","type":"event_msg","payload":{"type":"user_message"}}',
                    ]
                )
                + "\n",
                encoding="utf-8",
            )

            result = infer_session_from_log("thread-2", pid=12, sessions_root=root)

        self.assertEqual(result.state, "running")
        self.assertEqual(result.last_event, "user_message")

    def test_aggregate_lights_allows_multiple_lights(self):
        class Session:
            def __init__(self, state):
                self.state = state

        lights = aggregate_lights([Session("running"), Session("completed"), Session("stopped")])

        self.assertEqual(lights, {"green": True, "red": True, "yellow": True})
        self.assertEqual(aggregate_state(lights), MonitorState.ERROR)

    def test_detect_open_sessions_ignores_processes_without_thread_id(self):
        processes = [
            CodexProcess(1, 0, "S", "codex", "codex", "thread-a"),
            CodexProcess(2, 0, "S", "codex", "codex", ""),
        ]

        class Session:
            def __init__(self, thread_id):
                self.thread_id = thread_id
                self.updated_at = 1

        with unittest.mock.patch("server.codex_monitor_server.detect.detect_codex_processes", return_value=processes):
            with unittest.mock.patch(
                "server.codex_monitor_server.detect.infer_session_from_log",
                side_effect=lambda thread_id, pid: Session(thread_id),
            ):
                sessions = detect_open_sessions()

        self.assertEqual(len(sessions), 1)
        self.assertEqual(sessions[0].thread_id, "thread-a")


if __name__ == "__main__":
    unittest.main()

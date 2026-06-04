import unittest

from client.codex_monitor_client import ClientStatus, format_status


class ClientTest(unittest.TestCase):
    def test_client_maps_legacy_working_status_to_green_light(self):
        status = ClientStatus(
            {
                "state": 1,
                "state_name": "WORKING",
                "updated_at": 1780480593,
                "task_id": "pid:1",
                "message": "detected codex process count=1 command=codex",
                "stale_after": 600,
            }
        )

        self.assertEqual(status.state_name, "WORKING")
        self.assertEqual(status.lights_label, "GREEN")
        self.assertIn("state=WORKING(1)", format_status(status))
        self.assertIn("lights=GREEN", format_status(status))

    def test_client_displays_multi_light_payload(self):
        status = ClientStatus(
            {
                "state": 3,
                "state_name": "ERROR",
                "updated_at": 1780480593,
                "lights": {"green": True, "red": True, "yellow": True},
                "sessions": [{"thread_id": "a"}, {"thread_id": "b"}],
            }
        )

        rendered = format_status(status)

        self.assertEqual(status.lights_label, "GREEN+RED+YELLOW")
        self.assertIn("lights=GREEN+RED+YELLOW", rendered)
        self.assertIn("sessions=2", rendered)


if __name__ == "__main__":
    unittest.main()

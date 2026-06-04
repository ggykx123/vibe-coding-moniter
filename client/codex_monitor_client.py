#!/usr/bin/env python3
from __future__ import annotations

import argparse
import json
import sys
import time
from dataclasses import dataclass
from typing import Any
from urllib.error import HTTPError, URLError
from urllib.request import urlopen


STATE_LABELS = {
    0: ("IDLE", "OFF", "无打开的 Codex session"),
    1: ("WORKING", "GREEN", "Codex session 运行中"),
    2: ("WAITING_INPUT", "YELLOW", "有 Codex session 已完成"),
    3: ("ERROR", "RED_BLINK", "Codex 或服务端异常"),
    4: ("INIT", "YELLOW_BLINK", "状态初始化中"),
}


@dataclass(frozen=True)
class ClientStatus:
    raw: dict[str, Any]

    @property
    def state(self) -> int:
        return int(self.raw.get("state", 3))

    @property
    def state_name(self) -> str:
        fallback = STATE_LABELS.get(self.state, ("UNKNOWN", "", ""))[0]
        return str(self.raw.get("state_name", fallback))

    @property
    def led(self) -> str:
        return STATE_LABELS.get(self.state, ("UNKNOWN", "RED_BLINK", ""))[1]

    @property
    def lights(self) -> dict[str, bool]:
        lights = self.raw.get("lights")
        if isinstance(lights, dict):
            return {
                "green": bool(lights.get("green")),
                "red": bool(lights.get("red")),
                "yellow": bool(lights.get("yellow")),
            }
        return {
            "green": self.led.startswith("GREEN"),
            "red": self.led.startswith("RED"),
            "yellow": self.led.startswith("YELLOW"),
        }

    @property
    def lights_label(self) -> str:
        active = []
        if self.lights["green"]:
            active.append("GREEN")
        if self.lights["red"]:
            active.append("RED")
        if self.lights["yellow"]:
            active.append("YELLOW")
        return "+".join(active) if active else "OFF"

    @property
    def session_count(self) -> int:
        sessions = self.raw.get("sessions")
        if isinstance(sessions, list):
            return len(sessions)
        return int(self.raw.get("session_count", 0))

    @property
    def description(self) -> str:
        return STATE_LABELS.get(self.state, ("UNKNOWN", "RED_BLINK", "未知状态"))[2]

    @property
    def updated_at(self) -> int:
        return int(self.raw.get("updated_at", self.raw.get("timestamp", 0)))

    @property
    def stale_after(self) -> int:
        return int(self.raw.get("stale_after", 600))

    @property
    def age(self) -> int | None:
        if self.updated_at <= 0:
            return None
        return max(0, int(time.time()) - self.updated_at)

    @property
    def stale(self) -> bool:
        age = self.age
        return age is not None and age > self.stale_after


def fetch_status(url: str, timeout: float) -> ClientStatus:
    with urlopen(url, timeout=timeout) as resp:
        body = resp.read().decode("utf-8")
    payload = json.loads(body)
    if not isinstance(payload, dict):
        raise ValueError("server returned non-object JSON")
    return ClientStatus(payload)


def format_status(status: ClientStatus, *, raw: bool = False) -> str:
    if raw:
        return json.dumps(status.raw, ensure_ascii=False, sort_keys=True)
    age = "unknown" if status.age is None else f"{status.age}s"
    stale = " stale" if status.stale else ""
    task_id = str(status.raw.get("task_id", ""))
    message = str(status.raw.get("message", ""))
    fields = [
        time.strftime("%Y-%m-%d %H:%M:%S"),
        f"state={status.state_name}({status.state})",
        f"lights={status.lights_label}",
        f"sessions={status.session_count}",
        f"age={age}{stale}",
        f"task_id={task_id or '-'}",
        f"message={message or '-'}",
        status.description,
    ]
    return " | ".join(fields)


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(description="Simple client for Codex monitor server")
    parser.add_argument("--url", default="http://127.0.0.1:5005/status")
    parser.add_argument("--interval", type=float, default=2.0)
    parser.add_argument("--timeout", type=float, default=3.0)
    parser.add_argument("--once", action="store_true")
    parser.add_argument("--raw", action="store_true")
    return parser


def main(argv: list[str] | None = None) -> int:
    args = build_parser().parse_args(argv)
    while True:
        try:
            status = fetch_status(args.url, args.timeout)
            print(format_status(status, raw=args.raw), flush=True)
        except (HTTPError, URLError, TimeoutError, json.JSONDecodeError, ValueError) as exc:
            print(f"{time.strftime('%Y-%m-%d %H:%M:%S')} | state=ERROR | lights=RED | error={exc}", file=sys.stderr)
            if args.once:
                return 1
        if args.once:
            return 0
        time.sleep(args.interval)


if __name__ == "__main__":
    raise SystemExit(main())

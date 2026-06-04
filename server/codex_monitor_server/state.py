from __future__ import annotations

import json
import os
import tempfile
import time
from dataclasses import dataclass
from enum import IntEnum
from pathlib import Path
from typing import Any


PROTOCOL_VERSION = 1
DEFAULT_STALE_AFTER = 600


class MonitorState(IntEnum):
    IDLE = 0
    WORKING = 1
    WAITING_INPUT = 2
    ERROR = 3
    INIT = 4


STATE_NAMES = {
    MonitorState.IDLE: "IDLE",
    MonitorState.WORKING: "WORKING",
    MonitorState.WAITING_INPUT: "WAITING_INPUT",
    MonitorState.ERROR: "ERROR",
    MonitorState.INIT: "INIT",
}


EVENT_STATE_MAP = {
    "idle": MonitorState.IDLE,
    "working": MonitorState.WORKING,
    "waiting": MonitorState.WAITING_INPUT,
    "waiting_input": MonitorState.WAITING_INPUT,
    "error": MonitorState.ERROR,
    "init": MonitorState.INIT,
    "turn.started": MonitorState.WORKING,
    "turn.completed": MonitorState.IDLE,
    "turn.failed": MonitorState.ERROR,
    "turn.error": MonitorState.ERROR,
    "input.required": MonitorState.WAITING_INPUT,
    "waiting_input.started": MonitorState.WAITING_INPUT,
}


@dataclass(frozen=True)
class Status:
    state: MonitorState
    updated_at: int
    task_id: str = ""
    message: str = ""
    stale_after: int = DEFAULT_STALE_AFTER
    lights: dict[str, bool] | None = None
    sessions: list[dict[str, Any]] | None = None

    @property
    def state_name(self) -> str:
        return STATE_NAMES[self.state]

    def to_payload(self) -> dict[str, Any]:
        payload = {
            "version": PROTOCOL_VERSION,
            "state": int(self.state),
            "state_name": self.state_name,
            "updated_at": self.updated_at,
            "timestamp": self.updated_at,
            "task_id": self.task_id,
            "message": self.message,
            "stale_after": self.stale_after,
        }
        if self.lights is not None:
            payload["lights"] = self.lights
        if self.sessions is not None:
            payload["sessions"] = self.sessions
            payload["session_count"] = len(self.sessions)
        return payload


def default_state_path() -> Path:
    value = os.environ.get("CODEX_MONITOR_STATE_FILE")
    if value:
        return Path(value).expanduser()
    return Path.home() / ".local" / "state" / "codex-monitor" / "status.json"


def parse_state(value: Any) -> MonitorState:
    if isinstance(value, MonitorState):
        return value
    if isinstance(value, int):
        return MonitorState(value)
    if isinstance(value, str):
        key = value.strip().lower().replace("-", "_")
        if key.isdigit():
            return MonitorState(int(key))
        if key in EVENT_STATE_MAP:
            return EVENT_STATE_MAP[key]
    raise ValueError(f"unknown monitor state: {value!r}")


def state_from_event(event: str) -> MonitorState:
    return parse_state(event)


def initial_status() -> Status:
    return Status(
        state=MonitorState.IDLE,
        updated_at=int(time.time()),
        message="server initialized",
    )


def status_from_payload(payload: dict[str, Any]) -> Status:
    updated_at = payload.get("updated_at", payload.get("timestamp"))
    if updated_at is None:
        updated_at = int(time.time())
    stale_after = int(payload.get("stale_after", DEFAULT_STALE_AFTER))
    return Status(
        state=parse_state(payload.get("state", payload.get("state_name", "idle"))),
        updated_at=int(updated_at),
        task_id=str(payload.get("task_id", "")),
        message=str(payload.get("message", "")),
        stale_after=stale_after,
        lights=payload.get("lights") if isinstance(payload.get("lights"), dict) else None,
        sessions=payload.get("sessions") if isinstance(payload.get("sessions"), list) else None,
    )


class StateStore:
    def __init__(self, path: Path | None = None) -> None:
        self.path = path or default_state_path()

    def read(self) -> Status:
        try:
            with self.path.open("r", encoding="utf-8") as fp:
                payload = json.load(fp)
            return status_from_payload(payload)
        except FileNotFoundError:
            status = initial_status()
            self.write(status)
            return status
        except (json.JSONDecodeError, OSError, ValueError) as exc:
            return Status(
                state=MonitorState.ERROR,
                updated_at=int(time.time()),
                message=f"state file error: {exc}",
            )

    def write(self, status: Status) -> None:
        self.path.parent.mkdir(parents=True, exist_ok=True)
        fd, tmp_name = tempfile.mkstemp(
            prefix=f".{self.path.name}.",
            suffix=".tmp",
            dir=str(self.path.parent),
            text=True,
        )
        try:
            with os.fdopen(fd, "w", encoding="utf-8") as fp:
                json.dump(status.to_payload(), fp, separators=(",", ":"))
                fp.write("\n")
                fp.flush()
                os.fsync(fp.fileno())
            os.replace(tmp_name, self.path)
        finally:
            try:
                os.unlink(tmp_name)
            except FileNotFoundError:
                pass

    def update(
        self,
        state: MonitorState,
        *,
        task_id: str = "",
        message: str = "",
        stale_after: int = DEFAULT_STALE_AFTER,
        updated_at: int | None = None,
        lights: dict[str, bool] | None = None,
        sessions: list[dict[str, Any]] | None = None,
    ) -> Status:
        status = Status(
            state=state,
            updated_at=updated_at or int(time.time()),
            task_id=task_id,
            message=message,
            stale_after=stale_after,
            lights=lights,
            sessions=sessions,
        )
        self.write(status)
        return status

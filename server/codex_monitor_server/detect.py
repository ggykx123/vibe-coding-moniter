from __future__ import annotations

import json
import os
import re
import subprocess
import time
from dataclasses import dataclass
from datetime import datetime
from pathlib import Path
from typing import Any

from .state import DEFAULT_STALE_AFTER, MonitorState, Status


EXCLUDE_MARKERS = (
    "codex_monitor_server",
    "test_http_daemon",
    "test_server_state",
)


@dataclass(frozen=True)
class CodexProcess:
    pid: int
    ppid: int
    stat: str
    command: str
    args: str
    thread_id: str = ""


def scan_codex_thread_processes() -> list[CodexProcess]:
    processes: list[CodexProcess] = []
    current_pid = os.getpid()
    for proc_dir in Path("/proc").iterdir():
        if not proc_dir.name.isdigit():
            continue
        pid = int(proc_dir.name)
        if pid == current_pid:
            continue
        thread_id = read_codex_thread_id(pid)
        if not thread_id:
            continue
        command = read_proc_text(proc_dir / "comm").strip() or "unknown"
        args = read_cmdline(pid)
        processes.append(CodexProcess(pid=pid, ppid=0, stat="", command=command, args=args, thread_id=thread_id))
    return processes


def detect_codex_processes() -> list[CodexProcess]:
    thread_processes = scan_codex_thread_processes()
    if thread_processes:
        return thread_processes

    proc = subprocess.run(
        ["ps", "-eo", "pid=,ppid=,stat=,comm=,args="],
        check=False,
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.DEVNULL,
    )
    if proc.returncode != 0:
        return []
    current_pid = os.getpid()
    processes: list[CodexProcess] = []
    for line in proc.stdout.splitlines():
        item = parse_ps_line(line)
        if item is None:
            continue
        if item.pid == current_pid:
            continue
        if is_codex_process(item):
            thread_id = read_codex_thread_id(item.pid)
            if thread_id:
                item = CodexProcess(
                    pid=item.pid,
                    ppid=item.ppid,
                    stat=item.stat,
                    command=item.command,
                    args=item.args,
                    thread_id=thread_id,
                )
                processes.append(item)
    return processes


def read_proc_text(path: Path) -> str:
    try:
        return path.read_text(encoding="utf-8", errors="replace")
    except OSError:
        return ""


def read_cmdline(pid: int) -> str:
    try:
        raw = Path(f"/proc/{pid}/cmdline").read_bytes()
    except OSError:
        return ""
    return " ".join(part.decode("utf-8", errors="replace") for part in raw.split(b"\0") if part)


def parse_ps_line(line: str) -> CodexProcess | None:
    parts = line.strip().split(None, 4)
    if len(parts) < 5:
        return None
    try:
        pid = int(parts[0])
        ppid = int(parts[1])
    except ValueError:
        return None
    return CodexProcess(
        pid=pid,
        ppid=ppid,
        stat=parts[2],
        command=parts[3],
        args=parts[4],
    )


def read_codex_thread_id(pid: int) -> str:
    try:
        raw = Path(f"/proc/{pid}/environ").read_bytes()
    except OSError:
        return ""
    for item in raw.split(b"\0"):
        if item.startswith(b"CODEX_THREAD_ID="):
            return item.split(b"=", 1)[1].decode("utf-8", errors="replace")
    return ""


def is_codex_process(process: CodexProcess) -> bool:
    haystack = f"{process.command} {process.args}".lower()
    if "codex" not in haystack:
        return False
    if "codex-linux-sandbox" in haystack:
        return True
    if process.command.lower().startswith("codex"):
        return True
    if "/bin/codex" in haystack or "/codex-" in haystack:
        return True
    if process.command.lower() in {"python", "python3"} and any(marker in haystack for marker in EXCLUDE_MARKERS):
        return False
    return True


@dataclass(frozen=True)
class CodexSession:
    thread_id: str
    state: str
    pid: int | None
    cwd: str
    session_file: str
    updated_at: int
    last_event: str
    message: str

    def to_payload(self) -> dict[str, Any]:
        return {
            "thread_id": self.thread_id,
            "state": self.state,
            "pid": self.pid,
            "cwd": self.cwd,
            "session_file": self.session_file,
            "updated_at": self.updated_at,
            "last_event": self.last_event,
            "message": self.message,
        }


def default_sessions_root() -> Path:
    return Path(os.environ.get("CODEX_MONITOR_SESSIONS_ROOT", "~/.codex/sessions")).expanduser()


def find_session_file(thread_id: str, sessions_root: Path | None = None) -> Path | None:
    root = sessions_root or default_sessions_root()
    if not thread_id or not root.exists():
        return None
    matches = sorted(root.rglob(f"*{thread_id}.jsonl"))
    if not matches:
        matches = sorted(root.rglob(f"*{thread_id}*.jsonl"))
    return matches[-1] if matches else None


def parse_iso_timestamp(value: str) -> int:
    if not value:
        return int(time.time())
    # Codex logs use UTC ISO timestamps with Z and sometimes nanoseconds.
    match = re.match(r"(\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2})(?:\.(\d+))?Z", value)
    if not match:
        return int(time.time())
    frac = (match.group(2) or "0")[:6].ljust(6, "0")
    normalized = f"{match.group(1)}.{frac}+00:00"
    return int(datetime.fromisoformat(normalized).timestamp())


def infer_session_from_log(
    thread_id: str,
    *,
    pid: int | None = None,
    sessions_root: Path | None = None,
) -> CodexSession:
    path = find_session_file(thread_id, sessions_root)
    if path is None:
        now = int(time.time())
        return CodexSession(
            thread_id=thread_id,
            state="running",
            pid=pid,
            cwd="",
            session_file="",
            updated_at=now,
            last_event="process",
            message="session process is open but log file was not found",
        )

    cwd = ""
    updated_at = int(path.stat().st_mtime)
    state = "running"
    last_event = "process"
    message = "session process is open"
    try:
        with path.open("r", encoding="utf-8") as fp:
            for line in fp:
                try:
                    event = json.loads(line)
                except json.JSONDecodeError:
                    continue
                updated_at = parse_iso_timestamp(str(event.get("timestamp", "")))
                event_type = str(event.get("type", ""))
                payload = event.get("payload") if isinstance(event.get("payload"), dict) else {}
                payload_type = str(payload.get("type", ""))
                if event_type == "session_meta":
                    cwd = str(payload.get("cwd", ""))
                if payload_type == "task_complete":
                    state = "completed"
                    last_event = payload_type
                    message = "task completed"
                elif payload_type == "turn_aborted":
                    state = "stopped"
                    last_event = payload_type
                    message = str(payload.get("reason", "turn aborted"))
                elif payload_type in {"error", "turn_failed", "task_failed"}:
                    state = "error"
                    last_event = payload_type
                    message = payload_type
                elif payload_type in {"task_started", "user_message", "function_call", "function_call_output", "agent_message"}:
                    state = "running"
                    last_event = payload_type
                    message = "session active"
    except OSError as exc:
        state = "error"
        last_event = "read_error"
        message = f"failed to read session log: {exc}"

    return CodexSession(
        thread_id=thread_id,
        state=state,
        pid=pid,
        cwd=cwd,
        session_file=str(path),
        updated_at=updated_at,
        last_event=last_event,
        message=message,
    )


def detect_open_sessions() -> list[CodexSession]:
    sessions_by_thread: dict[str, CodexSession] = {}
    for process in detect_codex_processes():
        if not process.thread_id:
            continue
        sessions_by_thread[process.thread_id] = infer_session_from_log(process.thread_id, pid=process.pid)
    sessions = list(sessions_by_thread.values())
    sessions.sort(key=lambda item: (item.updated_at, item.thread_id), reverse=True)
    return sessions


def aggregate_lights(sessions: list[CodexSession]) -> dict[str, bool]:
    return {
        "green": any(session.state == "running" for session in sessions),
        "red": any(session.state in {"stopped", "error"} for session in sessions),
        "yellow": any(session.state == "completed" for session in sessions),
    }


def aggregate_state(lights: dict[str, bool]) -> MonitorState:
    # Compatibility state for legacy one-light clients. New clients should use lights.
    if lights["red"]:
        return MonitorState.ERROR
    if lights["green"]:
        return MonitorState.WORKING
    if lights["yellow"]:
        return MonitorState.WAITING_INPUT
    return MonitorState.IDLE


def detect_status() -> Status:
    sessions = detect_open_sessions()
    if sessions:
        lights = aggregate_lights(sessions)
        state = aggregate_state(lights)
        return Status(
            state=state,
            updated_at=int(time.time()),
            task_id=sessions[0].thread_id,
            message=(
                f"open_sessions={len(sessions)} green={int(lights['green'])} "
                f"red={int(lights['red'])} yellow={int(lights['yellow'])}"
            ),
            stale_after=DEFAULT_STALE_AFTER,
            lights=lights,
            sessions=[session.to_payload() for session in sessions],
        )
    return Status(
        state=MonitorState.IDLE,
        updated_at=int(time.time()),
        message="no open codex session detected",
        stale_after=DEFAULT_STALE_AFTER,
        lights={"green": False, "red": False, "yellow": False},
        sessions=[],
    )

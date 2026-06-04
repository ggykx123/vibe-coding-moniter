from __future__ import annotations

import argparse
import json
import os
import subprocess
import sys
from pathlib import Path

from .daemon import serve
from .detect import detect_status
from .state import DEFAULT_STALE_AFTER, StateStore, parse_state, state_from_event


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(prog="codex-monitor", description="Codex monitor server tools")
    parser.add_argument("--state-file", type=Path, default=None)
    sub = parser.add_subparsers(dest="command", required=True)

    serve_parser = sub.add_parser("serve", help="run the HTTP daemon")
    serve_parser.add_argument("--host", default=os.environ.get("CODEX_MONITOR_HOST", "0.0.0.0"))
    serve_parser.add_argument("--port", type=int, default=int(os.environ.get("CODEX_MONITOR_PORT", "5005")))
    serve_parser.add_argument("--write-token", default=os.environ.get("CODEX_MONITOR_TOKEN", ""))
    serve_parser.add_argument("--process-detect", action="store_true")
    serve_parser.add_argument("--log-level", default=os.environ.get("CODEX_MONITOR_LOG_LEVEL", "INFO"))

    status_parser = sub.add_parser("status", help="print current status JSON")
    status_parser.add_argument("--pretty", action="store_true")

    detect_parser = sub.add_parser("detect", help="detect current Codex state from local process table")
    detect_parser.add_argument("--pretty", action="store_true")

    set_parser = sub.add_parser("set", help="set a monitor state")
    set_parser.add_argument("state", help="idle, working, waiting_input, error, init, or 0-4")
    set_parser.add_argument("--task-id", default="")
    set_parser.add_argument("--message", default="")
    set_parser.add_argument("--stale-after", type=int, default=DEFAULT_STALE_AFTER)

    event_parser = sub.add_parser("event", help="record a monitor event")
    event_parser.add_argument("event", help="turn.started, turn.completed, input.required, etc.")
    event_parser.add_argument("--task-id", default="")
    event_parser.add_argument("--message", default="")
    event_parser.add_argument("--stale-after", type=int, default=DEFAULT_STALE_AFTER)

    run_parser = sub.add_parser("run", help="wrap a command and expose its status")
    run_parser.add_argument("--task-id", default="")
    run_parser.add_argument("--message", default="")
    run_parser.add_argument("cmd", nargs=argparse.REMAINDER)

    return parser


def main(argv: list[str] | None = None) -> int:
    parser = build_parser()
    args = parser.parse_args(argv)
    if args.command == "serve":
        serve(_serve_args(args))
        return 0

    store = StateStore(args.state_file)
    if args.command == "status":
        payload = store.read().to_payload()
        print(json.dumps(payload, ensure_ascii=False, indent=2 if args.pretty else None))
        return 0

    if args.command == "detect":
        payload = detect_status().to_payload()
        print(json.dumps(payload, ensure_ascii=False, indent=2 if args.pretty else None))
        return 0

    if args.command == "set":
        status = store.update(
            parse_state(args.state),
            task_id=args.task_id,
            message=args.message,
            stale_after=args.stale_after,
        )
        print(json.dumps(status.to_payload(), ensure_ascii=False))
        return 0

    if args.command == "event":
        status = store.update(
            state_from_event(args.event),
            task_id=args.task_id,
            message=args.message or args.event,
            stale_after=args.stale_after,
        )
        print(json.dumps(status.to_payload(), ensure_ascii=False))
        return 0

    if args.command == "run":
        return run_wrapped_command(store, args.cmd, args.task_id, args.message)

    parser.error("unknown command")
    return 2


def run_wrapped_command(store: StateStore, cmd: list[str], task_id: str, message: str) -> int:
    if cmd and cmd[0] == "--":
        cmd = cmd[1:]
    if not cmd:
        raise SystemExit("run requires a command after --")
    label = task_id or " ".join(cmd[:3])
    store.update(parse_state("working"), task_id=label, message=message or "command started")
    proc = subprocess.run(cmd, check=False)
    if proc.returncode == 0:
        store.update(parse_state("idle"), task_id=label, message="command completed")
    else:
        store.update(parse_state("error"), task_id=label, message=f"command failed: {proc.returncode}")
    return proc.returncode


def _serve_args(args: argparse.Namespace) -> list[str]:
    result = [
        "--host",
        args.host,
        "--port",
        str(args.port),
        "--log-level",
        args.log_level,
    ]
    if args.write_token:
        result.extend(["--write-token", args.write_token])
    if args.process_detect:
        result.append("--process-detect")
    if args.state_file is not None:
        result.extend(["--state-file", os.fspath(args.state_file)])
    return result


if __name__ == "__main__":
    raise SystemExit(main())

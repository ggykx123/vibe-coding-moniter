from __future__ import annotations

import argparse
import json
import logging
import os
from http import HTTPStatus
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from typing import Any
from urllib.parse import urlparse

from .detect import detect_status
from .state import DEFAULT_STALE_AFTER, StateStore, parse_state, state_from_event


LOG = logging.getLogger("codex-monitor-server")


class MonitorHTTPServer(ThreadingHTTPServer):
    def __init__(
        self,
        server_address: tuple[str, int],
        RequestHandlerClass: type[BaseHTTPRequestHandler],
        *,
        store: StateStore,
        write_token: str = "",
        process_detect: bool = False,
    ) -> None:
        super().__init__(server_address, RequestHandlerClass)
        self.store = store
        self.write_token = write_token
        self.process_detect = process_detect


class MonitorHandler(BaseHTTPRequestHandler):
    server: MonitorHTTPServer

    def do_GET(self) -> None:
        path = urlparse(self.path).path
        if path == "/status":
            status = detect_status() if self.server.process_detect else self.server.store.read()
            self._write_json(HTTPStatus.OK, status.to_payload())
            return
        if path == "/health":
            self._write_json(HTTPStatus.OK, {"ok": True})
            return
        self._write_json(HTTPStatus.NOT_FOUND, {"error": "not found"})

    def do_POST(self) -> None:
        path = urlparse(self.path).path
        if path not in {"/event", "/state"}:
            self._write_json(HTTPStatus.NOT_FOUND, {"error": "not found"})
            return
        if not self._authorized():
            self._write_json(HTTPStatus.UNAUTHORIZED, {"error": "unauthorized"})
            return
        try:
            payload = self._read_json()
            status = self._status_from_request(path, payload)
        except ValueError as exc:
            self._write_json(HTTPStatus.BAD_REQUEST, {"error": str(exc)})
            return
        LOG.info("state=%s task_id=%s message=%s", status.state_name, status.task_id, status.message)
        self._write_json(HTTPStatus.OK, status.to_payload())

    def log_message(self, fmt: str, *args: Any) -> None:
        LOG.info("%s - %s", self.client_address[0], fmt % args)

    def _authorized(self) -> bool:
        token = self.server.write_token
        if not token:
            return True
        return self.headers.get("X-Codex-Monitor-Token") == token

    def _read_json(self) -> dict[str, Any]:
        raw_length = self.headers.get("Content-Length", "0")
        try:
            length = int(raw_length)
        except ValueError as exc:
            raise ValueError("invalid Content-Length") from exc
        if length <= 0:
            raise ValueError("empty request body")
        if length > 64 * 1024:
            raise ValueError("request body too large")
        raw = self.rfile.read(length)
        try:
            payload = json.loads(raw.decode("utf-8"))
        except json.JSONDecodeError as exc:
            raise ValueError(f"invalid JSON: {exc}") from exc
        if not isinstance(payload, dict):
            raise ValueError("request body must be a JSON object")
        return payload

    def _status_from_request(self, path: str, payload: dict[str, Any]):
        if path == "/event":
            state = state_from_event(str(payload.get("event", "")))
        else:
            state = parse_state(payload.get("state", payload.get("state_name", "")))
        return self.server.store.update(
            state,
            task_id=str(payload.get("task_id", "")),
            message=str(payload.get("message", "")),
            stale_after=int(payload.get("stale_after", DEFAULT_STALE_AFTER)),
        )

    def _write_json(self, status: HTTPStatus, payload: dict[str, Any]) -> None:
        body = json.dumps(payload, ensure_ascii=False, separators=(",", ":")).encode("utf-8")
        self.send_response(status)
        self.send_header("Content-Type", "application/json; charset=utf-8")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)


def build_arg_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(description="Codex monitor HTTP daemon")
    parser.add_argument("--host", default=os.environ.get("CODEX_MONITOR_HOST", "0.0.0.0"))
    parser.add_argument("--port", type=int, default=int(os.environ.get("CODEX_MONITOR_PORT", "5005")))
    parser.add_argument("--state-file", type=Path, default=None)
    parser.add_argument("--write-token", default=os.environ.get("CODEX_MONITOR_TOKEN", ""))
    parser.add_argument(
        "--process-detect",
        action="store_true",
        default=os.environ.get("CODEX_MONITOR_PROCESS_DETECT", "").lower() in {"1", "true", "yes", "on"},
        help="detect Codex state from local process table instead of only reading the state file",
    )
    parser.add_argument("--log-level", default=os.environ.get("CODEX_MONITOR_LOG_LEVEL", "INFO"))
    return parser


def serve(argv: list[str] | None = None) -> None:
    args = build_arg_parser().parse_args(argv)
    logging.basicConfig(level=args.log_level.upper(), format="%(asctime)s %(levelname)s %(message)s")
    store = StateStore(args.state_file)
    store.read()
    httpd = MonitorHTTPServer(
        (args.host, args.port),
        MonitorHandler,
        store=store,
        write_token=args.write_token,
        process_detect=args.process_detect,
    )
    LOG.info("serving /status on http://%s:%s process_detect=%s", args.host, args.port, args.process_detect)
    httpd.serve_forever()


if __name__ == "__main__":
    serve()

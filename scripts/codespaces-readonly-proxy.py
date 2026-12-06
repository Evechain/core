#!/usr/bin/env python3
"""Temporary GET-only proxy for the disposable Evechain Beta Codespace.

Only GET requests to the local Node 1 API are proxied. Node API ports 8080-8083
must remain unforwarded. This is not a production RPC gateway.
"""
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.error import HTTPError, URLError
from urllib.parse import unquote, urlsplit
from urllib.request import Request, urlopen
import json
import os

UPSTREAM = os.environ.get("EVECHAIN_PROXY_UPSTREAM", "http://127.0.0.1:8080").rstrip("/")
HOST = os.environ.get("EVECHAIN_PROXY_HOST", "0.0.0.0")
PORT = int(os.environ.get("EVECHAIN_PROXY_PORT", "8088"))
MAX_RESPONSE_BYTES = 8 * 1024 * 1024
DENIED_PREFIXES = (
    "/v1/admin",
    "/v1/backup",
    "/v1/nodes/connect",
    "/v1/participants/challenge",
)

def json_bytes(value):
    return json.dumps(value, separators=(",", ":")).encode("utf-8")

class ReadOnlyHandler(BaseHTTPRequestHandler):
    server_version = "EvechainCodespacesReadOnly/1.0"

    def _reply(self, status, body, content_type="application/json"):
        self.send_response(status)
        self.send_header("Content-Type", content_type)
        self.send_header("Cache-Control", "no-store")
        self.send_header("X-Content-Type-Options", "nosniff")
        self.send_header("X-Frame-Options", "DENY")
        self.send_header("X-Robots-Tag", "noindex, nofollow")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self):
        parsed = urlsplit(self.path)
        path = unquote(parsed.path)
        segments = path.split("/")

        # The upstream is fixed to loopback. Never accept absolute URLs,
        # traversal segments, encoded separators or backslashes in a path.
        if (
            parsed.scheme
            or parsed.netloc
            or not path.startswith("/")
            or chr(92) in path
            or any(segment in (".", "..") for segment in segments)
            or "//" in path
        ):
            self._reply(400, json_bytes({"error": "Invalid request path"}))
            return

        is_health = path in ("/healthz", "/readyz")
        is_public_api = path.startswith("/v1/")
        is_denied = any(
            path == prefix or path.startswith(prefix + "/")
            for prefix in DENIED_PREFIXES
        )
        if not (is_health or is_public_api) or is_denied:
            self._reply(404, json_bytes({
                "error": "Route is not exposed by the read-only lab proxy"
            }))
            return

        upstream_url = UPSTREAM + path
        if parsed.query:
            upstream_url += "?" + parsed.query

        request = Request(
            upstream_url,
            headers={"Accept": self.headers.get("Accept", "application/json")},
            method="GET",
        )

        try:
            with urlopen(request, timeout=15) as response:
                body = response.read(MAX_RESPONSE_BYTES + 1)
                status = response.status
                content_type = response.headers.get(
                    "Content-Type", "application/json"
                )
        except HTTPError as error:
            body = error.read(MAX_RESPONSE_BYTES + 1)
            status = error.code
            content_type = error.headers.get(
                "Content-Type", "application/json"
            )
        except (URLError, TimeoutError, OSError) as error:
            self._reply(502, json_bytes({
                "error": "Local Evechain node API is unavailable",
                "detail": str(error)[:300],
            }))
            return

        if len(body) > MAX_RESPONSE_BYTES:
            self._reply(502, json_bytes({
                "error": "Upstream response exceeded the lab proxy limit"
            }))
            return

        self._reply(status, body, content_type)

    def _method_not_allowed(self):
        body = json_bytes({
            "error": "This temporary public endpoint is GET-only"
        })
        self.send_response(405)
        self.send_header("Allow", "GET")
        self.send_header("Content-Type", "application/json")
        self.send_header("Cache-Control", "no-store")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_POST(self):
        self._method_not_allowed()

    def do_PUT(self):
        self._method_not_allowed()

    def do_PATCH(self):
        self._method_not_allowed()

    def do_DELETE(self):
        self._method_not_allowed()

    def do_OPTIONS(self):
        self._method_not_allowed()

    def log_message(self, fmt, *args):
        # Do not log query strings or request contents.
        print("read-only proxy request", self.command,
              self.path.split("?", 1)[0])

class ThreadingReadOnlyServer(ThreadingHTTPServer):
    daemon_threads = True
    allow_reuse_address = True

if __name__ == "__main__":
    server = ThreadingReadOnlyServer((HOST, PORT), ReadOnlyHandler)
    print(f"Evechain read-only lab proxy listening on {HOST}:{PORT}")
    print(f"Fixed upstream: {UPSTREAM}")
    server.serve_forever()

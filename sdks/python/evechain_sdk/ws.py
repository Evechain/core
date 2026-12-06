"""RFC 6455 subscriber for Evechain event streams.

HTTPS endpoints are upgraded over a certificate-verified TLS connection. The
reader validates the WebSocket handshake and bounds frame/message allocations.
"""

import base64
import hashlib
import hmac
import json
import logging
import os
import socket
import ssl
import struct
import threading
import urllib.parse
from typing import Any, Callable, Dict, Optional

_MAX_MESSAGE_BYTES = 4 * 1024 * 1024
_WEBSOCKET_GUID = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11"
_LOGGER = logging.getLogger(__name__)


def _read_exact(reader: Any, size: int) -> bytes:
    chunks = bytearray()
    while len(chunks) < size:
        chunk = reader.read(size - len(chunks))
        if not chunk:
            raise ConnectionError("WebSocket peer closed the connection")
        chunks.extend(chunk)
    return bytes(chunks)


def _send_client_frame(sock: socket.socket, opcode: int, payload: bytes) -> None:
    if opcode >= 0x8 and len(payload) > 125:
        raise ValueError("WebSocket control frame exceeds 125-byte limit")
    mask = os.urandom(4)
    first = 0x80 | opcode
    size = len(payload)
    if size < 126:
        header = bytes((first, 0x80 | size))
    elif size <= 0xFFFF:
        header = bytes((first, 0x80 | 126)) + struct.pack("!H", size)
    else:
        header = bytes((first, 0x80 | 127)) + struct.pack("!Q", size)
    masked = bytes(value ^ mask[index % 4] for index, value in enumerate(payload))
    sock.sendall(header + mask + masked)


def _read_server_frame(reader: Any) -> tuple[bool, int, bytes]:
    first, second = _read_exact(reader, 2)
    if first & 0x70:
        raise ValueError("WebSocket frame uses unsupported extension bits")
    if second & 0x80:
        raise ValueError("server WebSocket frames must not be masked")
    fin = bool(first & 0x80)
    opcode = first & 0x0F
    length = second & 0x7F
    if length == 126:
        length = struct.unpack("!H", _read_exact(reader, 2))[0]
    elif length == 127:
        length = struct.unpack("!Q", _read_exact(reader, 8))[0]
        if length & (1 << 63):
            raise ValueError("invalid WebSocket 64-bit payload length")
    if length > _MAX_MESSAGE_BYTES:
        raise ValueError(f"WebSocket frame exceeds {_MAX_MESSAGE_BYTES}-byte limit")
    if opcode >= 0x8 and (not fin or length > 125):
        raise ValueError("invalid fragmented or oversized WebSocket control frame")
    return fin, opcode, _read_exact(reader, length)


def _validate_upgrade(reader: Any, key: str) -> None:
    status = reader.readline(8192)
    if not status:
        raise ConnectionError("Evechain endpoint closed during WebSocket handshake")
    parts = status.decode("ascii", errors="replace").strip().split(" ", 2)
    if len(parts) < 2 or parts[1] != "101":
        raise ConnectionError(f"Evechain endpoint rejected WebSocket upgrade: {status.decode(errors='replace').strip()}")
    headers: Dict[str, str] = {}
    while True:
        line = reader.readline(8192)
        if not line:
            raise ConnectionError("incomplete WebSocket upgrade response")
        if line in (b"\r\n", b"\n"):
            break
        try:
            name, value = line.decode("latin-1").split(":", 1)
        except ValueError as error:
            raise ConnectionError("malformed WebSocket upgrade response header") from error
        normalized = name.strip().lower()
        value = value.strip()
        if normalized in headers:
            headers[normalized] += "," + value
        else:
            headers[normalized] = value

    expected_accept = base64.b64encode(
        hashlib.sha1((key + _WEBSOCKET_GUID).encode("ascii")).digest()
    ).decode("ascii")
    connection_tokens = {part.strip().lower() for part in headers.get("connection", "").split(",")}
    if (
        headers.get("upgrade", "").lower() != "websocket"
        or "upgrade" not in connection_tokens
        or not hmac.compare_digest(headers.get("sec-websocket-accept", ""), expected_accept)
    ):
        raise ConnectionError("Evechain endpoint returned an invalid WebSocket upgrade response")


def _verified_tls_context(context: Optional[ssl.SSLContext] = None) -> ssl.SSLContext:
    """Return a certificate-verifying TLS 1.2+ context.

    Do not use create_default_context here: its protocol floor is not explicit
    enough for the security policy enforced by this client.
    """
    if context is None:
        tls_context = ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
        tls_context.minimum_version = ssl.TLSVersion.TLSv1_2
        tls_context.verify_mode = ssl.CERT_REQUIRED
        tls_context.check_hostname = True
        tls_context.load_default_certs()
        return tls_context

    if context.minimum_version < ssl.TLSVersion.TLSv1_2:
        raise ValueError("custom WebSocket TLS context must require TLS 1.2 or newer")
    if context.verify_mode != ssl.CERT_REQUIRED or not context.check_hostname:
        raise ValueError(
            "custom WebSocket TLS context must verify certificates and hostnames"
        )
    return context


def subscribe_events_thread(
    base_url: str,
    on_event: Callable[[Dict[str, Any]], None],
    *,
    on_error: Optional[Callable[[Exception], None]] = None,
    ssl_context: Optional[ssl.SSLContext] = None,
) -> threading.Thread:
    parsed = urllib.parse.urlsplit(base_url)
    if parsed.scheme not in ("http", "https") or not parsed.hostname:
        raise ValueError("Evechain API URL must use http:// or https:// and include a host")
    if parsed.username is not None or parsed.password is not None:
        raise ValueError("Evechain API URL must not contain embedded credentials")
    if not callable(on_event):
        raise TypeError("on_event must be callable")
    host = parsed.hostname
    port = parsed.port or (443 if parsed.scheme == "https" else 80)
    base_path = parsed.path.rstrip("/")
    request_path = base_path + "/v1/ws"
    if parsed.query:
        request_path += "?" + parsed.query
    host_header = parsed.netloc or host

    def _run() -> None:
        sock: Optional[socket.socket] = None
        reader = None
        try:
            sock = socket.create_connection((host, port), timeout=10)
            if parsed.scheme == "https":
                context = _verified_tls_context(ssl_context)
                sock = context.wrap_socket(sock, server_hostname=host)

            key = base64.b64encode(os.urandom(16)).decode("ascii")
            request = (
                f"GET {request_path} HTTP/1.1\r\n"
                f"Host: {host_header}\r\n"
                "Upgrade: websocket\r\n"
                "Connection: Upgrade\r\n"
                f"Sec-WebSocket-Key: {key}\r\n"
                "Sec-WebSocket-Version: 13\r\n\r\n"
            )
            sock.sendall(request.encode("ascii"))
            reader = sock.makefile("rb")
            _validate_upgrade(reader, key)
            sock.settimeout(None)

            fragmented = bytearray()
            fragmented_opcode = 0
            while True:
                fin, opcode, payload = _read_server_frame(reader)
                if opcode == 0x8:
                    _send_client_frame(sock, 0x8, payload)
                    break
                if opcode == 0x9:
                    _send_client_frame(sock, 0xA, payload)
                    continue
                if opcode == 0xA:
                    continue
                if opcode in (0x1, 0x2):
                    if fragmented_opcode:
                        raise ValueError("received a new WebSocket data frame before the previous message completed")
                    if fin:
                        message = payload
                        message_opcode = opcode
                    else:
                        fragmented_opcode = opcode
                        fragmented.extend(payload)
                        continue
                elif opcode == 0x0:
                    if not fragmented_opcode:
                        raise ValueError("received unexpected WebSocket continuation frame")
                    if len(fragmented) + len(payload) > _MAX_MESSAGE_BYTES:
                        raise ValueError(f"fragmented WebSocket message exceeds {_MAX_MESSAGE_BYTES}-byte limit")
                    fragmented.extend(payload)
                    if not fin:
                        continue
                    message = bytes(fragmented)
                    message_opcode = fragmented_opcode
                    fragmented.clear()
                    fragmented_opcode = 0
                else:
                    raise ValueError(f"unsupported WebSocket opcode 0x{opcode:x}")

                if message_opcode == 0x1:
                    try:
                        event = json.loads(message.decode("utf-8"))
                    except (UnicodeDecodeError, json.JSONDecodeError):
                        continue
                    if isinstance(event, dict):
                        on_event(event)
        except Exception as error:
            if on_error is not None:
                on_error(error)
            else:
                # Keep failures visible to callers that only retain the Thread.
                raise
        finally:
            if reader is not None:
                try:
                    reader.close()
                except OSError:
                    _LOGGER.debug("failed to close WebSocket reader cleanly", exc_info=True)
            if sock is not None:
                try:
                    sock.close()
                except OSError:
                    _LOGGER.debug("failed to close WebSocket socket cleanly", exc_info=True)

    thread = threading.Thread(target=_run, daemon=True, name="evechain-websocket-events")
    thread.start()
    return thread

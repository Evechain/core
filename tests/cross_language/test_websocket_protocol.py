import base64
import hashlib
import io
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "sdks" / "python"))

from evechain_sdk.canonical import canonical_json_bytes
from evechain_sdk.ws import _read_server_frame, _validate_upgrade, _verified_tls_context


class WebSocketProtocolTests(unittest.TestCase):
    def test_valid_upgrade_response_is_accepted(self):
        key = "dGhlIHNhbXBsZSBub25jZQ=="
        accept = base64.b64encode(
            hashlib.sha1((key + "258EAFA5-E914-47DA-95CA-C5AB0DC85B11").encode("ascii")).digest()
        ).decode("ascii")
        response = (
            "HTTP/1.1 101 Switching Protocols\r\n"
            "Upgrade: websocket\r\n"
            "Connection: keep-alive, Upgrade\r\n"
            f"Sec-WebSocket-Accept: {accept}\r\n\r\n"
        ).encode("ascii")
        _validate_upgrade(io.BytesIO(response), key)

    def test_upgrade_rejects_wrong_accept_key(self):
        response = (
            "HTTP/1.1 101 Switching Protocols\r\n"
            "Upgrade: websocket\r\n"
            "Connection: Upgrade\r\n"
            "Sec-WebSocket-Accept: invalid\r\n\r\n"
        ).encode("ascii")
        with self.assertRaises(ConnectionError):
            _validate_upgrade(io.BytesIO(response), "dGhlIHNhbXBsZSBub25jZQ==")

    def test_upgrade_rejects_non_switching_protocol_status(self):
        response = b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n"
        with self.assertRaises(ConnectionError):
            _validate_upgrade(io.BytesIO(response), "key")

    def test_reads_unmasked_text_frame(self):
        payload = b'{"event_type":"COMMITTED"}'
        frame = bytes((0x81, len(payload))) + payload
        fin, opcode, decoded = _read_server_frame(io.BytesIO(frame))
        self.assertTrue(fin)
        self.assertEqual(opcode, 0x1)
        self.assertEqual(decoded, payload)

    def test_python_canonical_json_preserves_u128_integer(self):
        max_u128 = 340282366920938463463374607431768211455
        self.assertEqual(
            canonical_json_bytes({"amount": max_u128}),
            b'{"amount":340282366920938463463374607431768211455}',
        )

    def test_default_tls_context_requires_tls_1_2_or_newer(self):
        from evechain_sdk.ws import _verified_tls_context

        context = _verified_tls_context()
        self.assertGreaterEqual(
            context.minimum_version,
            __import__("ssl").TLSVersion.TLSv1_2,
        )

    def test_supplied_tls_context_is_strengthened_to_tls_1_2(self):
        import ssl
        from evechain_sdk.ws import _verified_tls_context

        supplied = ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
        supplied.minimum_version = ssl.TLSVersion.TLSv1
        secured = _verified_tls_context(supplied)
        self.assertIs(secured, supplied)
        self.assertGreaterEqual(secured.minimum_version, ssl.TLSVersion.TLSv1_2)

    def test_default_tls_context_requires_tls12_and_certificate_validation(self):
        context = _verified_tls_context()
        self.assertGreaterEqual(context.minimum_version, ssl.TLSVersion.TLSv1_2)
        self.assertEqual(context.verify_mode, ssl.CERT_REQUIRED)
        self.assertTrue(context.check_hostname)

    def test_custom_tls_context_cannot_downgrade_or_disable_verification(self):
        weak_version = ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
        weak_version.minimum_version = ssl.TLSVersion.TLSv1
        with self.assertRaisesRegex(ValueError, "TLS 1.2"):
            _verified_tls_context(weak_version)

        weak_verification = ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
        weak_verification.check_hostname = False
        weak_verification.verify_mode = ssl.CERT_NONE
        with self.assertRaisesRegex(ValueError, "verify certificates"):
            _verified_tls_context(weak_verification)

    def test_rejects_masked_server_frame(self):
        with self.assertRaises(ValueError):
            _read_server_frame(io.BytesIO(bytes((0x81, 0x80))))


if __name__ == "__main__":
    unittest.main()

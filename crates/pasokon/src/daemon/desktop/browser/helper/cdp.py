import base64
import json
import os
import socket
import struct
import time
from urllib.parse import urlparse

MAX_MESSAGE = 8 * 1024 * 1024

class CdpError(Exception):
    pass
class CdpTimeout(CdpError):
    pass
class CdpClosed(CdpError):
    pass
class CdpTooLarge(CdpError):
    pass


class Cdp:
    def __init__(self, url, timeout=5.0):
        self.raw = bytearray()
        self.sock = None
        self.next_id = 1
        self._connect(url, timeout)

    def _connect(self, url, timeout):
        parsed = urlparse(url)
        if parsed.scheme != "ws" or not parsed.hostname:
            raise CdpClosed()
        port = parsed.port or 80
        deadline = time.monotonic() + timeout
        try:
            self.sock = socket.create_connection((parsed.hostname, port), timeout)
        except Exception:
            raise CdpClosed()
        path = parsed.path or "/"
        if parsed.query:
            path += "?" + parsed.query
        key = base64.b64encode(os.urandom(16)).decode("ascii")
        request = (
            "GET %s HTTP/1.1\r\n"
            "Host: %s:%d\r\n"
            "Upgrade: websocket\r\n"
            "Connection: Upgrade\r\n"
            "Sec-WebSocket-Key: %s\r\n"
            "Sec-WebSocket-Version: 13\r\n\r\n"
            % (path, parsed.hostname, port, key)
        )
        self.sock.sendall(request.encode("ascii"))
        try:
            while b"\r\n\r\n" not in self.raw:
                if len(self.raw) > 16384:
                    raise CdpClosed()
                self._recv_more(deadline)
            end = self.raw.index(b"\r\n\r\n")
            head = bytes(self.raw[:end])
            del self.raw[:end + 4]
        except CdpTimeout:
            raise CdpClosed()
        if not head.startswith(b"HTTP/1.1 101"):
            raise CdpClosed()

    def _recv_more(self, deadline):
        remaining = deadline - time.monotonic()
        if remaining <= 0:
            raise CdpTimeout()
        try:
            self.sock.settimeout(remaining)
            chunk = self.sock.recv(65536)
        except socket.timeout:
            raise CdpTimeout()
        except OSError:
            raise CdpClosed()
        if not chunk:
            raise CdpClosed()
        self.raw.extend(chunk)

    def _take(self, count, deadline):
        while len(self.raw) < count:
            self._recv_more(deadline)
        out = bytes(self.raw[:count])
        del self.raw[:count]
        return out

    def _frame(self, opcode, payload):
        size = len(payload)
        head = bytearray([0x80 | opcode])
        if size < 126:
            head.append(0x80 | size)
        elif size < 65536:
            head.append(0x80 | 126)
            head.extend(struct.pack("!H", size))
        else:
            head.append(0x80 | 127)
            head.extend(struct.pack("!Q", size))
        mask = os.urandom(4)
        head.extend(mask)
        body = bytearray(payload)
        for index in range(size):
            body[index] ^= mask[index & 3]
        return bytes(head) + bytes(body)

    def _send(self, opcode, payload):
        try:
            self.sock.sendall(self._frame(opcode, payload))
        except OSError:
            raise CdpClosed()

    def _read_frame(self, deadline):
        first, second = self._take(2, deadline)
        fin = bool(first & 0x80)
        opcode = first & 0x0F
        masked = bool(second & 0x80)
        size = second & 0x7F
        if size == 126:
            size = struct.unpack("!H", self._take(2, deadline))[0]
        elif size == 127:
            size = struct.unpack("!Q", self._take(8, deadline))[0]
        if size > MAX_MESSAGE:
            raise CdpTooLarge()
        mask = self._take(4, deadline) if masked else None
        data = self._take(size, deadline) if size else b""
        if mask is not None:
            data = bytes(
                byte ^ mask[index & 3]
                for index, byte in enumerate(data)
            )
        return fin, opcode, data

    def _read_message(self, deadline):
        parts = []
        active = None
        total = 0
        while True:
            fin, opcode, data = self._read_frame(deadline)
            if opcode == 8:
                try:
                    self._send(8, data)
                except CdpError:
                    pass
                raise CdpClosed()
            if opcode == 9:
                self._send(10, data)
                continue
            if opcode == 10:
                continue
            if opcode in (1, 2):
                parts = [data]
                active = opcode
                total = len(data)
            elif opcode == 0 and active is not None:
                parts.append(data)
                total += len(data)
            else:
                raise CdpClosed()
            if total > MAX_MESSAGE:
                raise CdpTooLarge()
            if not fin:
                continue
            if active != 1:
                raise CdpClosed()
            try:
                value = json.loads(b"".join(parts).decode("utf-8"))
            except Exception:
                raise CdpError()
            return clean_data(value)

    def _encode(self, message):
        text = json.dumps(
            message,
            separators=(",", ":"),
            ensure_ascii=False,
        )
        return self._frame(1, text.encode("utf-8"))

    def _next_id(self):
        message_id = self.next_id
        self.next_id += 1
        return message_id

    def call(self, method, params=None, timeout=5.0):
        message_id = self._next_id()
        message = {"id": message_id, "method": method}
        if params is not None:
            message["params"] = params
        try:
            self.sock.sendall(self._encode(message))
        except OSError:
            raise CdpClosed()
        deadline = time.monotonic() + timeout
        while True:
            reply = self._read_message(deadline)
            if not isinstance(reply, dict) or reply.get("id") != message_id:
                continue
            if "error" in reply:
                raise CdpError()
            result = reply.get("result", {})
            return result if isinstance(result, dict) else {}

    def call_all(self, commands, timeout=5.0):
        if not commands:
            return []
        ids = []
        chunks = []
        for method, params in commands:
            message_id = self._next_id()
            ids.append(message_id)
            chunks.append(
                self._encode({
                    "id": message_id,
                    "method": method,
                    "params": params,
                })
            )
        try:
            self.sock.sendall(b"".join(chunks))
        except OSError:
            raise CdpClosed()
        deadline = time.monotonic() + timeout
        done = {}
        while len(done) < len(ids):
            reply = self._read_message(deadline)
            if not isinstance(reply, dict):
                continue
            message_id = reply.get("id")
            if message_id not in ids:
                continue
            if "error" in reply:
                raise CdpError()
            result = reply.get("result", {})
            done[message_id] = result if isinstance(result, dict) else {}
        return [done[message_id] for message_id in ids]

    def close(self):
        if self.sock is not None:
            try:
                self.sock.sendall(self._frame(8, b""))
            except Exception:
                pass
            try:
                self.sock.close()
            except Exception:
                pass
            self.sock = None

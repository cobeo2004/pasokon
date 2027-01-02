import http.client
import json
import ssl
import sys
import time


def main():
    request = json.loads(sys.stdin.read())
    https = bool(request["https"])
    host = request["host"]
    port = int(request["port"])
    path = request["path"]
    seconds = float(request["seconds"])
    context = None
    if https:
        context = ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
        context.check_hostname = False
        context.verify_mode = ssl.CERT_NONE
    deadline = time.monotonic() + seconds
    first = True
    while True:
        if not first and time.monotonic() >= deadline:
            sys.stdout.write('{"ready":false}\n')
            return
        first = False
        ready = False
        try:
            if https:
                connection = http.client.HTTPSConnection(
                    host, port, timeout=5, context=context
                )
            else:
                connection = http.client.HTTPConnection(host, port, timeout=5)
            try:
                connection.request("GET", path)
                response = connection.getresponse()
                ready = response.status < 500
                response.close()
            finally:
                connection.close()
        except Exception:
            ready = False
        if ready:
            sys.stdout.write('{"ready":true}\n')
            return
        remaining = deadline - time.monotonic()
        if remaining <= 0:
            sys.stdout.write('{"ready":false}\n')
            return
        time.sleep(min(0.5, remaining))


if __name__ == "__main__":
    main()

#!/usr/bin/env python3
"""What a page server shows a stranger, with OGP_PUBLIC_VIEW on and off, and
how it holds up under wrong passwords. Starts throwaway servers from a built
binary; stdlib only.

    python3 tests/server/public-view.py target/debug/og-paper
"""
import base64
import os
import socket
import struct
import subprocess
import sys
import tempfile
import threading
import time
import urllib.error
import urllib.parse
import urllib.request

BIN = os.path.abspath(sys.argv[1])


class NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, *a):
        return None


web = urllib.request.build_opener(NoRedirect)


def http(port, path, form=None, headers={}):
    data = urllib.parse.urlencode(form).encode() if form else None
    req = urllib.request.Request(f"http://127.0.0.1:{port}{path}", data, headers)
    try:
        r = web.open(req, timeout=20)
    except urllib.error.HTTPError as e:
        r = e
    return r.status, dict(r.headers), r.read().decode()


def ask_view(port):
    """One WebSocket message, `OG-PAPER:VIEW?`, and its answer."""
    s = socket.create_connection(("127.0.0.1", port), timeout=10)
    key = base64.b64encode(os.urandom(16)).decode()
    s.sendall(
        f"GET / HTTP/1.1\r\nHost: x\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n"
        f"Sec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n\r\n".encode()
    )
    f = s.makefile("rb")
    while f.readline().strip():
        pass
    msg, mask = b"OG-PAPER:VIEW?", os.urandom(4)
    body = bytes(b ^ mask[i % 4] for i, b in enumerate(msg))
    s.sendall(struct.pack("BB", 0x82, 0x80 | len(msg)) + mask + body)
    n = f.read(2)[1] & 127
    out = f.read(n)
    s.close()
    return out


def serve(setting):
    d = tempfile.mkdtemp(prefix="ogp-view-")
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        port = s.getsockname()[1]
    env = dict(os.environ, HOME=d)
    env.pop("OGP_PUBLIC_VIEW", None)
    env.pop("OGP_SERVER_KEY", None)
    if setting is not None:
        env["OGP_PUBLIC_VIEW"] = setting
    p = subprocess.Popen(
        [BIN, "--serve-dir", f"{d}/pages", "--port", str(port)],
        env=env,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )
    running.append(p)
    for _ in range(100):
        try:
            http(port, "/health")
            return port, open(f"{d}/pages/server.key").read().strip()
        except OSError:
            time.sleep(0.1)
    raise SystemExit("the server did not start")


def check(ok, what):
    print(("ok   " if ok else "FAIL ") + what)
    if not ok:
        sys.exit(1)


running = []
try:
    port, key = serve(None)
    home = http(port, "/")[2]
    check("/?k=v" in home and "First page" in home, "default: the home page shows the view link and names")
    check(ask_view(port).startswith(b"OG-PAPER:VIEW v"), "default: VIEW? gives the view key")

    port, key = serve("off")
    home = http(port, "/")[2]
    check(
        "k=v" not in home and "k%3Dv" not in home and "First page" not in home,
        "off: the home page shows a stranger neither",
    )
    check(ask_view(port) == b"OG-PAPER:VIEW-OFF", "off: VIEW? gives nothing")
    home = http(port, f"/?k={key}")[2]
    check("/?k=v" in home and "First page" in home, "off: the server key shows both")

    # Strangers behind the proxy try passwords for admin.
    def wrong(ip):
        form = {"user": "admin", "password": "nope"}
        return http(port, "/login", form, {"CF-Connecting-IP": ip})[2]

    for _ in range(5):
        wrong("203.0.113.7")
    check("Too many" in wrong("203.0.113.7"), "five wrong passwords lock that address out")
    stop = time.time() + 4

    def hammer(ip):
        while time.time() < stop:
            wrong(ip)

    threads = [threading.Thread(target=hammer, args=(f"198.51.100.{i}",)) for i in range(8)]
    for t in threads:
        t.start()
    slowest = 0
    while time.time() < stop - 0.5:
        t0 = time.time()
        http(port, "/")
        ask_view(port)
        slowest = max(slowest, time.time() - t0)
        time.sleep(0.05)
    print(f"     slowest answer to others meanwhile: {slowest * 1000:.0f} ms")
    for t in threads:
        t.join()
    form = {"user": "admin", "password": "password", "next": "/"}
    status, headers, _ = http(port, "/login", form, {"CF-Connecting-IP": "192.0.2.1"})
    check(status == 303, "the real person still signs in")
    cookie = {"Cookie": headers["Set-Cookie"].split(";")[0]}
    home = http(port, "/", headers=cookie)[2]
    check("/?k=v" in home and "First page" in home, "off: signed in, the home page shows both")
    headers = http(port, "/console", headers=cookie)[1]
    check(headers.get("Location") == "/console/password", "a temporary password only leads to changing it")
finally:
    for p in running:
        p.terminate()

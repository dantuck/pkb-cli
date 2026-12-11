"""A stand-in for the GitHub an old `kb update` talks to (spec 0004, T11).

`kb update` asks api.github.com for the latest release over HTTPS, and tells `uv` or `pipx` to install
`git+https://github.com/<repo>@<tag>`. The first is answered here: a proxy that terminates TLS for
api.github.com with a certificate of its own, and tunnels everything else (PyPI, for build tools)
straight through. The second is a git setting that sends the URL to a local clone."""
import json
import os
import select
import socket
import socketserver
import ssl
import subprocess
import tempfile
import threading

CONFIG = """[req]
distinguished_name = dn
x509_extensions = v3
prompt = no
[dn]
CN = api.github.com
[v3]
subjectAltName = DNS:api.github.com
basicConstraints = critical, CA:TRUE
keyUsage = critical, keyCertSign, digitalSignature, keyEncipherment
subjectKeyIdentifier = hash
"""


def system_bundle():
    """The certificates the machine trusts, for everything that isn't api.github.com."""
    paths = [ssl.get_default_verify_paths().cafile, "/etc/ssl/cert.pem", "/etc/ssl/certs/ca-certificates.crt"]
    try:
        import certifi
        paths.insert(0, certifi.where())
    except ImportError:
        pass
    for path in paths:
        if path and os.path.isfile(path):
            with open(path, encoding="utf-8") as f:
                return f.read()
    return ""


class FakeGitHub:
    """`latest` is the tag the "latest release" has."""

    def __init__(self, latest):
        self.latest = latest
        self.dir = tempfile.mkdtemp(prefix="fakegithub.")
        self.key, self.cert, self.bundle = (os.path.join(self.dir, n) for n in ("key.pem", "cert.pem", "bundle.pem"))
        config = os.path.join(self.dir, "openssl.cnf")
        with open(config, "w") as f:
            f.write(CONFIG)
        subprocess.run(["openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "2", "-config", config,
                        "-keyout", self.key, "-out", self.cert], check=True, capture_output=True)
        with open(self.cert, encoding="utf-8") as f, open(self.bundle, "w", encoding="utf-8") as out:
            out.write(f.read() + "\n" + system_bundle())
        self.context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        self.context.load_cert_chain(self.cert, self.key)
        self.requests = []
        self.closing = False
        outer = self

        class Handler(socketserver.BaseRequestHandler):
            def handle(self):
                try:
                    outer.handle(self.request)
                except OSError:  # a client that doesn't trust our certificate, or hangs up
                    pass

        class Server(socketserver.ThreadingTCPServer):
            daemon_threads = True
            allow_reuse_address = True

        self.server = Server(("127.0.0.1", 0), Handler)
        self.port = self.server.server_address[1]
        threading.Thread(target=self.server.serve_forever, daemon=True).start()

    def env(self):
        """What makes an `urllib`, `uv` or `pip` in a child process come here."""
        url = f"http://127.0.0.1:{self.port}"
        return {"HTTPS_PROXY": url, "https_proxy": url, "SSL_CERT_FILE": self.bundle,
                "REQUESTS_CA_BUNDLE": self.bundle, "CURL_CA_BUNDLE": self.bundle}

    def close(self):
        self.closing = True
        self.server.shutdown()
        self.server.server_close()

    def handle(self, conn):
        head = b""
        while b"\r\n\r\n" not in head:
            chunk = conn.recv(4096)
            if not chunk:
                return
            head += chunk
        method, target, _ = head.split(b"\r\n", 1)[0].decode().split(" ", 2)
        if method != "CONNECT":
            conn.sendall(b"HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\n\r\n")
            return
        host, _, port = target.partition(":")
        if host == "api.github.com":
            conn.sendall(b"HTTP/1.1 200 Connection established\r\n\r\n")
            self.answer(self.context.wrap_socket(conn, server_side=True))
            return
        try:
            upstream = socket.create_connection((host, int(port or 443)), timeout=30)
        except OSError:
            conn.sendall(b"HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\n\r\n")
            return
        conn.sendall(b"HTTP/1.1 200 Connection established\r\n\r\n")
        with upstream:
            while not self.closing:
                ready, _, _ = select.select([conn, upstream], [], [], 1)
                if not ready:
                    continue
                for side in ready:
                    data = side.recv(65536)
                    if not data:
                        return
                    (upstream if side is conn else conn).sendall(data)

    def answer(self, tls):
        try:
            head = b""
            while b"\r\n\r\n" not in head:
                chunk = tls.recv(4096)
                if not chunk:
                    return
                head += chunk
            path = head.split(b"\r\n", 1)[0].decode().split(" ")[1]
            self.requests.append(path)
            if path.endswith("/releases/latest"):
                body, status = json.dumps({"tag_name": self.latest, "assets": []}).encode(), "200 OK"
            else:
                body, status = b"{}", "404 Not Found"
            tls.sendall(f"HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {len(body)}\r\n"
                        "Connection: close\r\n\r\n".encode() + body)
        except (ssl.SSLError, OSError):
            pass
        finally:
            tls.close()

"""HTTPS loopback fixture for the AppKit account dialogs. Never install a test CA."""

import base64
import hashlib
import json
import ssl
import subprocess
import threading
import traceback
from contextlib import contextmanager
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import parse_qs, urlsplit

PERSONAL = "local-test-pat-" + "a" * 4096


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def reply(self, obj, status=200):
        data = json.dumps(obj, ensure_ascii=False).encode()
        self.send_response(status)
        self.send_header(
            "Content-Type",
            "application/vnd.git-lfs+json" if "/info/lfs/" in self.path else "application/json",
        )
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def dispatch(self, body):
        server = self.server
        path = urlsplit(self.path)
        base = server.base
        server.calls.append((self.command, path.path))
        if hasattr(server, "routes"):
            expected, response = server.routes[self.command, self.path]
            assert self.headers.get("Authorization") == server.expected_auth
            if self.command == "POST":
                assert self.headers.get("Content-Type") == "application/json"
                assert json.loads(body) == expected
            return self.reply(response, 201 if self.command == "POST" else 200)
        if path.path == "/git/oauth/token":
            fields = parse_qs(body)
            assert fields["client_id"] == ["local-client"]
            assert fields["client_secret"] == ["local-only-secret"]
            if fields["grant_type"] == ["authorization_code"]:
                assert fields["code"] == ["local+code"]
                assert fields["redirect_uri"] == ["http://127.0.0.1:48763/gitaa/oauth"]
                digest = hashlib.sha256(fields["code_verifier"][0].encode()).digest()
                server.challenge = base64.urlsafe_b64encode(digest).decode().rstrip("=")
                return self.reply(
                    {"access_token": "first", "refresh_token": "refresh-1", "expires_in": 1}
                )
            assert fields["grant_type"] == ["refresh_token"]
            assert fields["refresh_token"] == ["refresh-1"]
            return self.reply(
                {"access_token": "second", "refresh_token": "refresh-2", "expires_in": 3600}
            )
        if self.headers.get("PRIVATE-TOKEN") == PERSONAL:
            server.auth.append("personal")
        elif self.headers.get("Authorization") == "Bearer second":
            server.auth.append("oauth")
        elif self.headers.get("PRIVATE-TOKEN") == "local-other":
            server.auth.append("other")
            assert path.path == "/git/api/v4/projects"
            return self.reply(
                [{"path_with_namespace": "other/repo", "http_url_to_repo": base + "/other/repo.git"}]
            )
        elif self.headers.get("PRIVATE-TOKEN") == "local-expired":
            return self.reply({"message": "invalid access local-expired"}, 401)
        else:
            raise AssertionError("Unexpected or missing authorization")
        assert path.path.startswith("/git/api/v4/")
        resource = path.path[len("/git/api/v4") :]
        if self.command == "GET":
            if resource == "/groups":
                return self.reply([{"full_path": "team/sub"}])
            if resource == "/groups/team%2Fsub":
                return self.reply({"id": 23})
            params = parse_qs(path.query)
            assert params["per_page"] == ["100"]
            if resource == "/projects":
                assert params["membership"] == ["true"]
                return self.reply(
                    [{"path_with_namespace": "user/home", "http_url_to_repo": base + "/user/home.git"}]
                )
            if resource == "/groups/team%2Fsub/projects":
                assert params["include_subgroups"] == ["true"]
                if params["page"] == ["1"]:
                    return self.reply(
                        [
                            {
                                "path_with_namespace": f"team/sub/tool-{i:03d}",
                                "http_url_to_repo": base + f"/team/sub/tool-{i:03d}.git",
                            }
                            for i in range(100)
                        ]
                    )
                assert params["page"] == ["2"]
                return self.reply(
                    [
                        {
                            "path_with_namespace": "team/sub/中文",
                            "http_url_to_repo": base + "/team/sub/tool.git?token=discard",
                        },
                        {
                            "path_with_namespace": "team/sub/foreign",
                            "http_url_to_repo": "https://other.invalid/repo.git",
                        },
                    ]
                )
        assert self.headers.get("Content-Type") == "application/json"
        payload = json.loads(body)
        if resource == "/projects/team%2Fsub%2Ftool/merge_requests":
            assert payload == {
                "title": "本地请求",
                "description": '路径 "工具"\n第二行',
                "source_branch": "topic",
                "target_branch": "main",
            }
            return self.reply({"web_url": base + "/team/sub/tool/-/merge_requests/2"}, 201)
        if resource == "/projects":
            assert payload == {
                "name": "new-repo",
                "description": "测试仓库",
                "visibility": "private",
                "namespace_id": 23,
            }
            return self.reply({"web_url": base + "/team/sub/new-repo"}, 201)
        raise AssertionError(f"Unexpected {self.command} {path.path}")

    def lfs_locks(self, body):
        server = self.server
        expected = "Basic " + base64.b64encode(server.login.encode()).decode()
        if self.headers.get("Authorization") != expected:
            self.send_response(401)
            self.send_header("WWW-Authenticate", 'Basic realm="local-lfs"')
            self.send_header("Lfs-Authenticate", 'Basic realm="local-lfs"')
            self.send_header("Content-Length", "0")
            self.end_headers()
            return
        route = urlsplit(self.path).path.removeprefix("/git/team/sub/tool.git/info/lfs/")
        server.calls.append((self.command, route))
        if self.command == "GET" and route == "locks":
            return self.reply({"locks": [server.lock] if server.lock else []})
        payload = json.loads(body)
        if route == "locks":
            assert not server.lock and payload["path"] == server.lock_file
            server.lock = {
                "id": "17",
                "path": payload["path"],
                "owner": {"name": "tester"},
                "locked_at": "2026-04-13T15:00:00Z",
            }
            return self.reply({"lock": server.lock}, 201)
        if route == "locks/17/unlock":
            assert server.lock and not payload.get("force")
            lock = server.lock
            server.lock = None
            return self.reply({"lock": lock})
        raise AssertionError(route)

    def git_backend(self, body):
        # Allow only one disposable bare repository and the three Smart HTTP routes.
        server = self.server
        url = urlsplit(self.path)
        suffix = url.path.removeprefix("/git/team/sub/tool.git/")
        assert suffix in ("info/refs", "git-receive-pack", "git-upload-pack")
        scheme = self.headers.get("Authorization", "")
        expected = "Basic " + base64.b64encode(server.login.encode()).decode()
        if scheme != expected:
            self.send_response(401)
            self.send_header("WWW-Authenticate", 'Basic realm="local test"')
            self.send_header("Content-Length", "0")
            self.end_headers()
            return
        server.git_calls.append(suffix)
        cgi = {
            "PATH": "/usr/bin:/bin",
            "GIT_CONFIG_GLOBAL": "/dev/null",
            "GIT_CONFIG_NOSYSTEM": "1",
            "GIT_PROJECT_ROOT": str(server.bare.parent),
            "GIT_HTTP_EXPORT_ALL": "1",
            "PATH_INFO": "/" + server.bare.name + "/" + suffix,
            "REQUEST_METHOD": self.command,
            "REMOTE_USER": "local",
            "REMOTE_ADDR": "127.0.0.1",
            "QUERY_STRING": url.query,
            "CONTENT_TYPE": self.headers.get("Content-Type", ""),
            "CONTENT_LENGTH": str(len(body)),
        }
        result = subprocess.run(
            ["/usr/bin/git", "http-backend"],
            input=body,
            capture_output=True,
            cwd=server.bare.parent,
            env=cgi,
            check=True,
            timeout=12,
        )
        header, data = result.stdout.split(b"\r\n\r\n", 1)
        self.send_response(200)
        for field in header.decode().splitlines():
            name, value = field.split(":", 1)
            assert name != "Status", field
            if name.lower() != "content-length":
                self.send_header(name, value.strip())
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def do_GET(self):
        try:
            body = self.rfile.read(int(self.headers.get("Content-Length", "0")))
            if self.path.startswith("/git/team/sub/tool.git/info/lfs/locks") and hasattr(
                self.server, "lock_file"
            ):
                return self.lfs_locks(body)
            if self.path.startswith("/git/team/sub/tool.git/") and hasattr(self.server, "bare"):
                return self.git_backend(body)
            self.dispatch(body.decode())
        except (AssertionError, ValueError, KeyError, TypeError, OSError, subprocess.SubprocessError):
            self.server.errors.append(traceback.format_exc())
            self.reply({"message": "local provider assertion failed"}, 500)

    do_POST = do_GET


@contextmanager
def local_provider(path):
    path.mkdir()
    cert, key = path / "loopback.pem", path / "server.key"
    conf = path / "server.conf"
    conf.write_text("""[req]
distinguished_name = name
x509_extensions = local
prompt = no
[name]
CN = 127.0.0.1
[local]
subjectAltName = IP:127.0.0.1
basicConstraints = critical,CA:TRUE
keyUsage = critical,digitalSignature,keyEncipherment,keyCertSign
extendedKeyUsage = serverAuth
""")
    subprocess.run(
        [
            "/usr/bin/openssl",
            "req",
            "-newkey",
            "rsa:2048",
            "-x509",
            "-sha256",
            "-nodes",
            "-days",
            "1",
            "-config",
            conf,
            "-keyout",
            key,
            "-out",
            cert,
        ],
        check=True,
        capture_output=True,
    )
    context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    context.load_cert_chain(cert, key)
    with ThreadingHTTPServer(("127.0.0.1", 0), Handler) as server:
        server.socket = context.wrap_socket(server.socket, server_side=True)
        server.base = f"https://127.0.0.1:{server.server_port}/git"
        server.env = {"CURL_CA_BUNDLE": str(cert), "NO_PROXY": "127.0.0.1", "no_proxy": "127.0.0.1"}
        server.env.update({"GIT_SSL_CAINFO": str(cert), "GIT_ALLOW_PROTOCOL": "file:https"})
        server.git_calls = []
        server.errors, server.auth, server.calls = [], [], []
        worker = threading.Thread(target=server.serve_forever, daemon=True)
        worker.start()
        try:
            yield server
        finally:
            server.shutdown()
            worker.join(timeout=4)
            assert not server.errors, server.errors


@contextmanager
def test_tunnel(server):
    """CONNECT endpoint wired to the same loopback test fixture, with no other destinations."""
    import select
    import socket

    class Tunnel(BaseHTTPRequestHandler):
        def log_message(self, *args):
            pass

        def do_CONNECT(self):
            if self.path != f"127.0.0.1:{server.server_port}":
                self.send_error(403)
                return
            with socket.create_connection(("127.0.0.1", server.server_port), timeout=5) as upstream:
                self.server.calls.append(self.path)
                self.send_response_only(200, "Connection established")
                self.end_headers()
                try:
                    while True:
                        sockets = (upstream, self.connection)
                        ready, _, _ = select.select(sockets, [], [], 5)
                        if not ready:
                            return
                        for source in ready:
                            data = source.recv(65536)
                            if not data:
                                return
                            peer = self.connection if source is upstream else upstream
                            peer.sendall(data)
                except (ConnectionError, TimeoutError):
                    pass

    with ThreadingHTTPServer(("127.0.0.1", 0), Tunnel) as proxy:
        proxy.calls = []
        proxy.address = f"http://127.0.0.1:{proxy.server_port}"
        worker = threading.Thread(target=proxy.serve_forever, daemon=True)
        worker.start()
        try:
            yield proxy
        finally:
            proxy.shutdown()
            worker.join(timeout=4)

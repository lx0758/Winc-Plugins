#!/usr/bin/env python3
"""End-to-end test for the winc-sftp plugin using a mock Winc JSON-RPC host.

Requirements:
  python3, paramiko, pyftpdlib (optional for FTP/FTPS tests), openssl (FTPS cert)
  The plugin binary must exist at .winc-bin/winc-sftp (cargo build --release).

Run:
  PYTHONPATH=/tmp/opencode/testlibs python3 tests/integration_test.py
"""

import base64
import json
import os
import queue
import shutil
import socket
import ssl
import stat
import subprocess
import sys
import tempfile
import threading
import time
import traceback
from pathlib import Path

import paramiko
from paramiko import (
    AUTH_FAILED,
    AUTH_SUCCESSFUL,
    OPEN_FAILED_ADMINISTRATIVELY_PROHIBITED,
    OPEN_SUCCEEDED,
    SFTP_OK,
    SFTPHandle,
    SFTPServer,
    SFTPServerInterface,
    SFTPAttributes,
)

PLUGIN_BIN = Path(__file__).resolve().parent.parent / ".winc-bin" / "winc-sftp"


# ---------------------------------------------------------------------------
# Paramiko SFTP server backed by a local directory
# ---------------------------------------------------------------------------


def safe_join(root: str, remote_path: str) -> str:
    parts = [p for p in remote_path.replace("\\", "/").split("/") if p not in ("", ".")]
    if any(p == ".." for p in parts):
        raise FileNotFoundError(remote_path)
    return os.path.join(root, *parts)


class LocalSftpHandle(SFTPHandle):
    def __init__(self, fd):
        super().__init__(0)
        self.fd = fd

    def read(self, offset, length):
        try:
            return os.pread(self.fd, length, offset)
        except OSError as err:
            return paramiko.SFTP_FAILURE

    def write(self, offset, data):
        try:
            os.pwrite(self.fd, data, offset)
            return SFTP_OK
        except OSError:
            return paramiko.SFTP_FAILURE

    def close(self):
        try:
            os.close(self.fd)
        except OSError:
            pass
        return SFTP_OK

    def stat(self):
        try:
            return SFTPAttributes.from_stat(os.fstat(self.fd))
        except OSError:
            return paramiko.SFTP_FAILURE

    def chattr(self, attr):
        return SFTP_OK


class LocalSftpInterface(SFTPServerInterface):
    def __init__(self, server, root):
        super().__init__(server)
        self.root = root

    def _path(self, path):
        return safe_join(self.root, path)

    def canonicalize(self, path):
        out = path.replace("\\", "/")
        if not out.startswith("/"):
            out = "/" + out
        norm = os.path.normpath(out)
        if not norm.startswith("/"):
            norm = "/" + norm
        return norm

    def list_folder(self, path):
        try:
            local = self._path(path)
            entries = []
            for name in os.listdir(local):
                full = os.path.join(local, name)
                attr = SFTPAttributes.from_stat(os.lstat(full))
                attr.filename = name
                entries.append(attr)
            return entries
        except FileNotFoundError:
            return paramiko.SFTP_NO_SUCH_FILE
        except OSError:
            return paramiko.SFTP_PERMISSION_DENIED

    def stat(self, path):
        try:
            return SFTPAttributes.from_stat(os.stat(self._path(path)))
        except FileNotFoundError:
            return paramiko.SFTP_NO_SUCH_FILE
        except OSError:
            return paramiko.SFTP_FAILURE

    def lstat(self, path):
        try:
            return SFTPAttributes.from_stat(os.lstat(self._path(path)))
        except FileNotFoundError:
            return paramiko.SFTP_NO_SUCH_FILE
        except OSError:
            return paramiko.SFTP_FAILURE

    def open(self, path, flags, attr):
        local = self._path(path)
        mode = 0o666
        if attr is not None and getattr(attr, "st_mode", None) is not None:
            mode = attr.st_mode & 0o7777
        try:
            fd = os.open(local, flags, mode)
            return LocalSftpHandle(fd)
        except FileNotFoundError:
            return paramiko.SFTP_NO_SUCH_FILE
        except PermissionError:
            return paramiko.SFTP_PERMISSION_DENIED
        except OSError:
            return paramiko.SFTP_FAILURE

    def remove(self, path):
        try:
            os.unlink(self._path(path))
            return SFTP_OK
        except FileNotFoundError:
            return paramiko.SFTP_NO_SUCH_FILE
        except OSError:
            return paramiko.SFTP_PERMISSION_DENIED

    def rename(self, oldpath, newpath):
        try:
            os.rename(self._path(oldpath), self._path(newpath))
            return SFTP_OK
        except FileNotFoundError:
            return paramiko.SFTP_NO_SUCH_FILE
        except OSError:
            return paramiko.SFTP_FAILURE

    def posix_rename(self, oldpath, newpath):
        try:
            os.replace(self._path(oldpath), self._path(newpath))
            return SFTP_OK
        except FileNotFoundError:
            return paramiko.SFTP_NO_SUCH_FILE
        except OSError:
            return paramiko.SFTP_FAILURE

    def mkdir(self, path, attr):
        try:
            mode = 0o777
            if attr is not None and getattr(attr, "st_mode", None) is not None:
                mode = attr.st_mode & 0o7777
            os.mkdir(self._path(path), mode)
            return SFTP_OK
        except FileExistsError:
            return paramiko.SFTP_FAILURE
        except OSError:
            return paramiko.SFTP_PERMISSION_DENIED

    def rmdir(self, path):
        try:
            os.rmdir(self._path(path))
            return SFTP_OK
        except FileNotFoundError:
            return paramiko.SFTP_NO_SUCH_FILE
        except OSError:
            return paramiko.SFTP_FAILURE

    def chattr(self, path, attr):
        try:
            local = self._path(path)
            if getattr(attr, "st_mode", None) is not None:
                os.chmod(local, attr.st_mode & 0o7777)
            atime = getattr(attr, "st_atime", None)
            mtime = getattr(attr, "st_mtime", None)
            if atime is not None or mtime is not None:
                st = os.stat(local)
                os.utime(local, (atime if atime is not None else st.st_atime,
                                 mtime if mtime is not None else st.st_mtime))
            return SFTP_OK
        except FileNotFoundError:
            return paramiko.SFTP_NO_SUCH_FILE
        except OSError:
            return paramiko.SFTP_FAILURE

    def readlink(self, path):
        try:
            return os.readlink(self._path(path))
        except FileNotFoundError:
            return paramiko.SFTP_NO_SUCH_FILE
        except OSError:
            return paramiko.SFTP_FAILURE

    def symlink(self, target_path, path):
        try:
            os.symlink(target_path, self._path(path))
            return SFTP_OK
        except FileExistsError:
            return paramiko.SFTP_FAILURE
        except OSError:
            return paramiko.SFTP_FAILURE


class SftpServer:
    def __init__(self, root, username="tester", password="secret", pubkey_b64=None):
        self.root = root
        self.username = username
        self.password = password
        self.pubkey_b64 = pubkey_b64
        self.host_key = paramiko.RSAKey.generate(2048)
        self.sock = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
        self.sock.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        self.sock.bind(("127.0.0.1", 0))
        self.sock.listen(16)
        self.port = self.sock.getsockname()[1]
        self._stop = False
        self.transports = []
        self.thread = threading.Thread(target=self._accept_loop, daemon=True)
        self.thread.start()

    def _accept_loop(self):
        while not self._stop:
            try:
                conn, _ = self.sock.accept()
            except OSError:
                break
            threading.Thread(target=self._handle, args=(conn,), daemon=True).start()

    def _handle(self, conn):
        outer = self

        class ServerInterface(paramiko.ServerInterface):
            def check_auth_password(self, username, password):
                if username == outer.username and password == outer.password:
                    return AUTH_SUCCESSFUL
                return AUTH_FAILED

            def check_auth_publickey(self, username, key):
                if username == outer.username and outer.pubkey_b64 and key.get_base64() == outer.pubkey_b64:
                    return AUTH_SUCCESSFUL
                return AUTH_FAILED

            def get_allowed_auths(self, username):
                return "password,publickey"

            def check_channel_request(self, kind, chanid):
                if kind == "session":
                    return OPEN_SUCCEEDED
                return OPEN_FAILED_ADMINISTRATIVELY_PROHIBITED

        try:
            transport = paramiko.Transport(conn)
            transport.add_server_key(self.host_key)
            transport.set_subsystem_handler("sftp", SFTPServer, LocalSftpInterface, root=self.root)
            transport.start_server(server=ServerInterface())
            self.transports.append(transport)
        except Exception:
            traceback.print_exc()
            try:
                conn.close()
            except OSError:
                pass

    def stop(self):
        self._stop = True
        try:
            self.sock.close()
        except OSError:
            pass
        for t in self.transports:
            try:
                t.close()
            except Exception:
                pass


# ---------------------------------------------------------------------------
# FTP / FTPS server using pyftpdlib
# ---------------------------------------------------------------------------


class FtpTestServer:
    def __init__(self, root, tls=False, control_only=False):
        from pyftpdlib.authorizers import DummyAuthorizer
        from pyftpdlib.handlers import FTPHandler, TLS_FTPHandler
        from pyftpdlib.servers import FTPServer

        self.root = root
        self.tls = tls
        auth = DummyAuthorizer()
        auth.add_user("tester", "secret", root, perm="elradfmwMT")
        handler_cls = TLS_FTPHandler if tls else FTPHandler
        if tls:
            cert = os.path.join(os.path.dirname(root), "ftps_cert.pem")
            key = os.path.join(os.path.dirname(root), "ftps_key.pem")
            if not os.path.exists(cert):
                subprocess.run(
                    [
                        "openssl", "req", "-x509", "-newkey", "rsa:2048",
                        "-keyout", key, "-out", cert, "-days", "1", "-nodes",
                        "-subj", "/CN=localhost",
                    ],
                    check=True,
                    capture_output=True,
                )
            handler_cls.certfile = cert
            handler_cls.keyfile = key
            handler_cls.tls_control_required = False
            handler_cls.tls_data_required = False
        handler_cls.authorizer = auth
        handler_cls.passive_ports = range(51000, 51200)
        self.server = FTPServer(("127.0.0.1", 0), handler_cls)
        self.port = self.server.socket.getsockname()[1]
        self.thread = threading.Thread(target=self.server.serve_forever, daemon=True)
        self.thread.start()

    def stop(self):
        try:
            self.server.close_all()
        except Exception:
            pass


# ---------------------------------------------------------------------------
# Mock Winc host speaking JSON-RPC over stdin/stdout
# ---------------------------------------------------------------------------


class MockHost:
    def __init__(self, workspace, settings=None, locale="en-US"):
        self.workspace = str(workspace)
        self.settings = settings or {}
        self.locale = locale
        self.proc = None
        self.events = []
        self.event_cv = threading.Condition()
        self.write_lock = threading.Lock()
        self.unsaved = {}
        self.choose_paths = []
        self.input_answers = []
        self.pick_answers = []
        self.requests_seen = []
        self.status = {}
        self.notices = []
        self.renders = {}
        self.opened = []
        self.diffs = []
        self.terminals = []
        self.show_pages = []
        self.watch_patterns = None
        self.watch_requests = []
        self._closed = False

    def start(self):
        self.proc = subprocess.Popen(
            [str(PLUGIN_BIN)],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            cwd=str(PLUGIN_BIN.parent.parent),
        )
        threading.Thread(target=self._reader, daemon=True).start()
        threading.Thread(target=self._stderr_reader, daemon=True).start()
        self.notify(
            "winc/initialize",
            {
                "protocol": 1,
                "version": "0.4.0",
                "capabilities": {"revision": 48, "limits": {"messageOther": 1 << 20}, "requests": ["winc/showPage"]},
                "plugin": "liux.sftp",
                "locale": self.locale,
                "settings": self.settings,
                "workspace": {"path": self.workspace, "remote": None},
                "folders": [],
                "window": 1,
                "appearance": {"dark": True},
            },
        )

    def _stderr_reader(self):
        for line in self.proc.stderr:
            text = line.decode(errors="replace").rstrip()
            if text:
                if os.environ.get("SFTP_TEST_VERBOSE"):
                    print("[plugin stderr]", text)

    def _reader(self):
        stream = self.proc.stdout
        while True:
            headers = {}
            while True:
                line = stream.readline()
                if not line:
                    return
                if line in (b"\r\n", b"\n"):
                    break
                k, _, v = line.decode().partition(":")
                headers[k.strip().lower()] = v.strip()
            length = int(headers.get("content-length", "0"))
            body = stream.read(length)
            if not body:
                return
            msg = json.loads(body.decode())
            if "method" in msg and "id" in msg:
                self._handle_request(msg)
            else:
                self._record(msg.get("method"), msg.get("params") or {})

    def _write(self, msg):
        if self._closed or not self.proc or not self.proc.stdin or self.proc.stdin.closed:
            return
        body = json.dumps(msg).encode()
        data = f"Content-Length: {len(body)}\r\n\r\n".encode() + body
        with self.write_lock:
            try:
                self.proc.stdin.write(data)
                self.proc.stdin.flush()
            except (BrokenPipeError, OSError, ValueError):
                self._closed = True

    def notify(self, method, params):
        self._write({"jsonrpc": "2.0", "method": method, "params": params})

    def respond(self, mid, result=None, error=None):
        msg = {"jsonrpc": "2.0", "id": mid}
        if error is not None:
            msg["error"] = {"code": error[0], "message": error[1]}
        else:
            msg["result"] = result
        self._write(msg)

    def _record(self, method, params):
        event = {"method": method, "params": params}
        with self.event_cv:
            self.events.append(event)
            if method == "winc/notify":
                self.notices.append(params)
            elif method == "winc/setStatus":
                sid = params.get("id")
                if params.get("text") is None:
                    self.status.pop(sid, None)
                else:
                    self.status[sid] = params.get("text")
            elif method == "winc/render":
                page = params.get("page")
                self.renders[page] = params
            elif method == "winc/openFile":
                self.opened.append(params)
            self.event_cv.notify_all()

    def wait_for(self, pred, timeout=20.0, start=0):
        deadline = time.time() + timeout
        idx = start
        while True:
            with self.event_cv:
                while idx < len(self.events):
                    ev = self.events[idx]
                    idx += 1
                    if pred(ev):
                        return ev, idx
                remaining = deadline - time.time()
                if remaining <= 0:
                    raise TimeoutError(
                        f"timeout waiting for event; last events: "
                        + json.dumps(self.events[-8:], ensure_ascii=False)[:2000]
                    )
                self.event_cv.wait(min(remaining, 0.2))

    def wait_notice(self, substring=None, error=None, timeout=20.0, start=0):
        def pred(ev):
            if ev["method"] != "winc/notify":
                return False
            p = ev["params"]
            is_err = p.get("level") == "error"
            if error is not None and is_err != error:
                return False
            if substring is not None and substring not in p.get("message", ""):
                return False
            return True

        return self.wait_for(pred, timeout=timeout, start=start)

    def _handle_request(self, msg):
        mid = msg["id"]
        method = msg["method"]
        params = msg.get("params") or {}
        self.requests_seen.append((method, params))

        def fail(code=-32007, text="failed"):
            self.respond(mid, error=(code, text))

        try:
            if method == "winc/readFile":
                path = params.get("path")
                unsaved = bool(params.get("unsaved"))
                if unsaved and path in self.unsaved:
                    self.respond(mid, {"text": self.unsaved[path]})
                    return
                if not path or not os.path.exists(path):
                    fail()
                    return
                with open(path, "rb") as f:
                    data = f.read()
                total = len(data)
                if params.get("range"):
                    offset = int(params.get("offset", 0))
                    length = int(params.get("length", 512 * 1024))
                    chunk = data[offset:offset + length]
                    self.respond(mid, {
                        "base64": base64.b64encode(chunk).decode(),
                        "length": total,
                        "changed": False,
                    })
                    return
                if params.get("offset") is not None:
                    offset = int(params.get("offset", 0))
                    length = int(params.get("length", len(data)))
                    chunk = data[offset:offset + length]
                    self.respond(mid, {"base64": base64.b64encode(chunk).decode()})
                    return
                try:
                    self.respond(mid, {"text": data.decode("utf-8")})
                except UnicodeDecodeError:
                    self.respond(mid, {"base64": base64.b64encode(data).decode()})
                return
            if method == "winc/writeFile":
                path = params.get("path")
                if not path:
                    fail(-32602, "path required")
                    return
                if "base64" in params:
                    data = base64.b64decode(params["base64"])
                elif "text" in params:
                    data = params["text"].encode()
                else:
                    fail(-32602, "base64 or text required")
                    return
                os.makedirs(os.path.dirname(path), exist_ok=True)
                if params.get("offset") is not None and os.path.exists(path):
                    offset = int(params["offset"])
                    with open(path, "r+b") as f:
                        f.seek(offset)
                        f.write(data)
                else:
                    with open(path, "wb") as f:
                        f.write(data)
                self.respond(mid, None)
                return
            if method == "winc/watchFiles":
                self.watch_patterns = params.get("patterns")
                self.watch_requests.append(params.get("patterns"))
                self.respond(mid, {})
                return
            if method == "winc/notify":
                # notifications have no id; ignore
                return
            if method == "winc/showInput":
                answer = self.input_answers.pop(0) if self.input_answers else "answer"
                self.respond(mid, {"value": answer})
                return
            if method == "winc/showPick":
                idx = self.pick_answers.pop(0) if self.pick_answers else 0
                self.respond(mid, {"index": idx})
                return
            if method == "winc/chooseFile":
                paths = list(self.choose_paths)
                self.choose_paths.clear()
                self.respond(mid, {"paths": paths})
                return
            if method == "winc/openFile":
                self.opened.append(params)
                self.respond(mid, True)
                return
            if method == "winc/showDiff":
                self.diffs.append(params)
                self.respond(mid, True)
                return
            if method == "winc/openTerminal":
                self.terminals.append(params)
                self.respond(mid, {"id": 1})
                return
            if method == "winc/showPage":
                self.show_pages.append(params)
                self.respond(mid, True)
                return
            if method == "winc/run":
                argv = params.get("argv") or []
                cwd = (params.get("cwd") or {}).get("path") or self.workspace
                proc = subprocess.run(
                    argv, cwd=cwd, capture_output=True, timeout=int(params.get("timeout", 60))
                )
                self.respond(mid, {
                    "code": proc.returncode,
                    "stdout": proc.stdout.decode(errors="replace"),
                    "stderr": proc.stderr.decode(errors="replace"),
                    "stdoutTruncated": False,
                    "stderrTruncated": False,
                    "timedOut": False,
                })
                return
            fail(-32601, f"method not found: {method}")
        except Exception as exc:
            traceback.print_exc()
            try:
                fail(-32007, str(exc))
            except Exception:
                pass

    def stop(self):
        if self.proc:
            try:
                self.notify("winc/exit", {})
            except Exception:
                pass
            try:
                self.proc.stdin.close()
            except Exception:
                pass
            try:
                self.proc.wait(timeout=5)
            except Exception:
                self.proc.kill()

    # Convenience helpers -------------------------------------------------
    def action(self, action, context=None):
        self.notify("winc/action", {"action": action, "context": context or {}})
        return len(self.events)


def write_config(workspace, config):
    path = os.path.join(workspace, ".winc", "sftp.json")
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w") as f:
        json.dump(config, f, indent=2)
    return path


def make_workspace():
    root = tempfile.mkdtemp(prefix="winc-sftp-test-")
    workspace = os.path.join(root, "workspace")
    remote = os.path.join(root, "remote")
    os.makedirs(workspace)
    os.makedirs(remote)
    return root, workspace, remote


def find_row_for_text(nodes, needle):
    for node in nodes:
        if isinstance(node, dict):
            children = node.get("children") or []
            texts = []
            for child in children:
                if isinstance(child, dict) and child.get("type") == "text":
                    texts.append(child.get("text", ""))
            if any(needle in t for t in texts) and node.get("type") == "box":
                return node
            found = find_row_for_text(children, needle)
            if found:
                return found
        elif isinstance(node, list):
            found = find_row_for_text(node, needle)
            if found:
                return found
    return None


def find_tree(nodes):
    if isinstance(nodes, dict):
        if nodes.get("type") == "tree" and nodes.get("id") == "remote-tree":
            return nodes
        for v in nodes.values():
            found = find_tree(v)
            if found:
                return found
    elif isinstance(nodes, list):
        for v in nodes:
            found = find_tree(v)
            if found:
                return found
    return None


def find_tree_item(nodes, needle):
    tree = find_tree(nodes)
    if not tree:
        return None

    def walk(items):
        for item in items:
            if isinstance(item, dict):
                if needle in str(item.get("text", "")) and not str(item.get("id", "")).startswith("__sftp_"):
                    return item
                found = walk(item.get("items") or [])
                if found:
                    return found
        return None

    return walk(tree.get("items") or [])


def collect_ids(nodes, out=None):
    if out is None:
        out = []
    if isinstance(nodes, dict):
        if isinstance(nodes.get("id"), str):
            out.append(nodes["id"])
        for v in nodes.values():
            collect_ids(v, out)
    elif isinstance(nodes, list):
        for v in nodes:
            collect_ids(v, out)
    return out


# ---------------------------------------------------------------------------
# Tests
# ---------------------------------------------------------------------------


def test_sftp_flow():
    print("== SFTP flow ==")
    root, workspace, remote = make_workspace()
    os.makedirs(os.path.join(remote, "sub"))
    key = paramiko.RSAKey.generate(2048)
    key_path_local = os.path.join(workspace, "id_rsa")
    key.write_private_key_file(key_path_local)
    sftp = SftpServer(remote, pubkey_b64=key.get_base64())
    host = MockHost(workspace, settings={"debug": True})
    try:
        config = {
            "name": "test-sftp",
            "host": "127.0.0.1",
            "port": sftp.port,
            "username": "tester",
            "password": "secret",
            "remotePath": "/",
            "uploadOnSave": True,
            "useTempFile": False,
            "openSsh": False,
            "downloadOnOpen": True,
            "concurrency": 2,
            "ignore": [".git/", "*.log"],
            "watcher": {"files": "dist/*.txt", "autoUpload": True, "autoDelete": True},
            "syncOption": {"delete": True},
        }
        write_config(workspace, config)
        host.start()
        time.sleep(0.8)

        # test connection
        start = len(host.events)
        host.action("test-connection", {"path": workspace, "remote": None})
        ev, _ = host.wait_notice(error=False, timeout=20, start=start)
        assert "connected" in ev["params"]["message"].lower(), ev
        print("  test-connection OK:", ev["params"]["message"])

        # active file + upload with unsaved overlay
        local_file = os.path.join(workspace, "hello.txt")
        with open(local_file, "w") as f:
            f.write("disk-content")
        host.notify("winc/activeEditorChanged", {"path": local_file, "remote": None})
        time.sleep(0.2)
        host.unsaved[local_file] = "unsaved-latest"
        start = len(host.events)
        host.action("upload-active-file")
        host.wait_notice(error=False, timeout=20, start=start)
        remote_file = os.path.join(remote, "hello.txt")
        with open(remote_file) as f:
            content = f.read()
        assert content == "unsaved-latest", content
        print("  upload-active-file (unsaved buffer) OK")

        # save auto upload (excluding unsaved overlay)
        host.unsaved.pop(local_file, None)
        with open(local_file, "w") as f:
            f.write("saved-content")
        start = len(host.events)
        host.notify("winc/documentSaved", {
            "path": local_file, "remote": None, "document": 1, "revision": 2, "language": "plaintext",
        })
        deadline = time.time() + 15
        while time.time() < deadline:
            with open(remote_file) as f:
                if f.read() == "saved-content":
                    break
            time.sleep(0.1)
        else:
            raise AssertionError("save auto-upload did not update remote file")
        print("  upload on save OK")

        # download active file overwrites local
        with open(remote_file, "w") as f:
            f.write("remote-content")
        with open(local_file, "w") as f:
            f.write("old-local")
        start = len(host.events)
        host.action("download-active-file", {"path": local_file, "remote": None})
        host.wait_notice(error=False, timeout=20, start=start)
        with open(local_file) as f:
            assert f.read() == "remote-content"
        print("  download-active-file OK")

        # ignored file not uploaded
        log_file = os.path.join(workspace, "skip.log")
        with open(log_file, "w") as f:
            f.write("ignored")
        host.notify("winc/activeEditorChanged", {"path": log_file, "remote": None})
        time.sleep(0.2)
        start = len(host.events)
        host.action("upload-active-file")
        host.wait_notice(error=False, timeout=20, start=start)
        assert not os.path.exists(os.path.join(remote, "skip.log"))
        print("  ignore rule OK")

        # watcher registration + filesChanged auto upload/delete
        deadline = time.time() + 10
        while time.time() < deadline and host.watch_patterns is None:
            time.sleep(0.1)
        assert "dist/*.txt" in (host.watch_patterns or []), host.watch_patterns
        assert ".winc/.sftp-keepalive" in (host.watch_patterns or []), host.watch_patterns
        os.makedirs(os.path.join(workspace, "dist"), exist_ok=True)
        watch_file = os.path.join(workspace, "dist", "app.txt")
        with open(watch_file, "w") as f:
            f.write("watched-v1")
        host.notify("winc/filesChanged", {
            "files": [{"path": watch_file, "remote": None}], "rescan": False,
        })
        remote_watch = os.path.join(remote, "dist", "app.txt")
        deadline = time.time() + 15
        while time.time() < deadline:
            if os.path.exists(remote_watch) and open(remote_watch).read() == "watched-v1":
                break
            time.sleep(0.1)
        else:
            raise AssertionError("watcher auto upload failed")
        os.remove(watch_file)
        host.notify("winc/filesChanged", {
            "files": [{"path": watch_file, "remote": None}], "rescan": False,
        })
        deadline = time.time() + 15
        while time.time() < deadline and os.path.exists(remote_watch):
            time.sleep(0.1)
        assert not os.path.exists(remote_watch), "watcher auto delete failed"
        print("  watcher auto upload/delete OK")

        # key auth via another config (password removed)
        config2 = dict(config)
        config2.pop("password")
        config2["privateKeyPath"] = "id_rsa"
        cfg_path = write_config(workspace, config2)
        start = len(host.events)
        host.notify("winc/documentSaved", {
            "path": cfg_path, "remote": None, "document": 99, "revision": 1, "language": "json",
        })
        time.sleep(0.5)
        host.action("test-connection", {"path": workspace, "remote": None})
        time.sleep(0.5)
        ev, _ = host.wait_notice(error=False, timeout=20, start=start)
        assert "connected" in ev["params"]["message"].lower(), ev
        print("  private key auth OK")

        # remote explorer page render + interactions
        host.notify("winc/pageOpened", {"page": "remote", "tab": 7})
        ev, idx = host.wait_for(lambda e: e["method"] == "winc/render" and e["params"].get("page") == "remote", timeout=15)
        time.sleep(0.8)
        # wait for root listing to appear
        deadline = time.time() + 15
        while time.time() < deadline:
            nodes = host.renders.get("remote", {}).get("nodes", [])
            if "hello.txt" in json.dumps(nodes):
                break
            time.sleep(0.2)
        else:
            raise AssertionError("remote explorer did not list hello.txt: " + json.dumps(host.renders.get("remote", {}))[:2000])
        nodes = host.renders["remote"]["nodes"]
        tree = find_tree(nodes)
        assert tree is not None, json.dumps(nodes)[:2000]
        hello = find_tree_item(nodes, "hello.txt")
        assert hello is not None and hello.get("id") == "/hello.txt", hello
        # select a tree item -> footer action bar appears
        start = len(host.events)
        host.notify("winc/click", {
            "page": "remote", "tab": 7, "id": "remote-tree", "item": hello["id"],
        })
        host.notify("winc/change", {
            "page": "remote", "tab": 7, "id": "remote-tree", "property": "selected", "value": hello["id"],
        })
        host.wait_for(lambda e: e["method"] == "winc/render" and e["params"].get("page") == "remote", timeout=10, start=start)
        time.sleep(0.3)
        nodes2 = host.renders["remote"]["nodes"]
        ids2 = collect_ids(nodes2)
        for needed in ("ft-sel-download", "ft-sel-open", "ft-sel-diff", "ft-sel-delete"):
            assert needed in ids2, ids2
        print("  remote explorer tree/select OK")

        # click delete -> inline confirm -> confirm delete
        start = len(host.events)
        host.notify("winc/change", {
            "page": "remote", "tab": 7, "id": "remote-tree", "property": "selected", "value": "/hello.txt",
        })
        host.notify("winc/click", {"page": "remote", "tab": 7, "id": "ft-sel-delete"})
        host.wait_for(lambda e: e["method"] == "winc/render" and e["params"].get("page") == "remote", timeout=10, start=start)
        time.sleep(0.3)
        assert "ft-confirm-delete" in collect_ids(host.renders["remote"]["nodes"])
        start = len(host.events)
        host.notify("winc/click", {"page": "remote", "tab": 7, "id": "ft-confirm-delete"})
        host.wait_notice(error=False, timeout=15, start=start)
        deadline = time.time() + 10
        while time.time() < deadline and os.path.exists(remote_file):
            time.sleep(0.1)
        assert not os.path.exists(remote_file)
        # list must refresh and remove the deleted row without manual refresh
        deadline = time.time() + 10
        while time.time() < deadline:
            if find_tree_item(host.renders.get("remote", {}).get("nodes", []), "hello.txt") is None:
                break
            time.sleep(0.1)
        assert find_tree_item(host.renders.get("remote", {}).get("nodes", []), "hello.txt") is None, "deleted row still rendered"
        # busy/disabled state must have been cleared after completion
        finished_nodes = host.renders.get("remote", {}).get("nodes", [])
        assert "正在删除" not in json.dumps(finished_nodes, ensure_ascii=False)
        print("  remote delete (inline confirm + list refresh) OK")

        # sync local -> remote with delete confirmation (showPick default 0)
        with open(os.path.join(remote, "extra-remote.txt"), "w") as f:
            f.write("extra")
        sync_local = os.path.join(workspace, "synced.txt")
        with open(sync_local, "w") as f:
            f.write("sync-me")
        start = len(host.events)
        host.action("sync-local-to-remote")
        ev, _ = host.wait_notice(error=False, timeout=30, start=start)
        assert "sync" in ev["params"]["message"].lower(), ev
        assert open(os.path.join(remote, "synced.txt")).read() == "sync-me"
        assert not os.path.exists(os.path.join(remote, "extra-remote.txt"))
        print("  sync local->remote + delete confirm OK")

        # upload Git changed files
        env = dict(os.environ)
        env.update({"GIT_AUTHOR_NAME": "Test", "GIT_AUTHOR_EMAIL": "t@example.com",
                    "GIT_COMMITTER_NAME": "Test", "GIT_COMMITTER_EMAIL": "t@example.com"})
        subprocess.run(["git", "init", "-q"], cwd=workspace, check=True, env=env)
        subprocess.run(["git", "add", "-A"], cwd=workspace, check=True, env=env)
        subprocess.run(["git", "commit", "-qm", "base"], cwd=workspace, check=True, env=env)
        git_mod = os.path.join(workspace, "git-mod.txt")
        with open(git_mod, "w") as f:
            f.write("v1")
        subprocess.run(["git", "add", "git-mod.txt"], cwd=workspace, check=True, env=env)
        subprocess.run(["git", "commit", "-qm", "add"], cwd=workspace, check=True, env=env)
        with open(git_mod, "w") as f:
            f.write("v2")
        with open(os.path.join(workspace, "git-new.txt"), "w") as f:
            f.write("new-file")
        start = len(host.events)
        host.action("upload-changed-files")
        ev, _ = host.wait_notice(error=False, timeout=20, start=start)
        assert "2" in ev["params"]["message"] or "done" in ev["params"]["message"], ev
        assert open(os.path.join(remote, "git-mod.txt")).read() == "v2"
        assert open(os.path.join(remote, "git-new.txt")).read() == "new-file"
        print("  upload git changed files OK")

        # manual upload picked file to remote folder via drop
        dropped = os.path.join(root, "dropped.txt")
        with open(dropped, "w") as f:
            f.write("dropped-data")
        start = len(host.events)
        host.notify("winc/drop", {
            "page": "remote", "tab": 7, "id": "dropzone", "paths": [dropped], "folders": [],
        })
        host.wait_notice(error=False, timeout=20, start=start)
        assert open(os.path.join(remote, "dropped.txt")).read() == "dropped-data"
        print("  drag/drop upload OK")

        # actions page render + click triggers action
        host.notify("winc/pageOpened", {"page": "actions", "tab": 8})
        start = len(host.events)
        host.wait_for(lambda e: e["method"] == "winc/render" and e["params"].get("page") == "actions", timeout=10, start=start)
        time.sleep(0.2)
        ids = collect_ids(host.renders["actions"]["nodes"])
        assert "act-config" in ids and "act-toggle-auto-upload" in ids, ids
        assert "act-set-profile" not in ids and "act-test-connection" not in ids
        start = len(host.events)
        host.notify("winc/click", {"page": "actions", "tab": 8, "id": "act-toggle-auto-upload"})
        ev, _ = host.wait_notice(error=False, timeout=20, start=start)
        assert "auto upload" in ev["params"]["message"].lower()
        print("  actions page OK")

        # SFTP Config action opens/creates config through openFile notification
        before_open = len(host.opened)
        start = len(host.events)
        host.notify("winc/click", {"page": "actions", "tab": 8, "id": "act-config"})
        host.wait_notice(error=False, timeout=15, start=start)
        deadline = time.time() + 10
        while time.time() < deadline and len(host.opened) == before_open:
            time.sleep(0.1)
        assert len(host.opened) > before_open, "openFile notification not sent by config action"
        assert host.opened[-1].get("path", "").endswith("sftp.json")
        print("  config action openFile notification OK")

        # status click opens the remote explorer via winc/showPage
        before_pages = len(host.show_pages)
        start = len(host.events)
        host.notify("winc/statusClicked", {"id": "sftp"})
        deadline = time.time() + 10
        while time.time() < deadline and len(host.show_pages) == before_pages:
            time.sleep(0.1)
        assert len(host.show_pages) > before_pages, "showPage not called on status click"
        assert host.show_pages[-1].get("page") == "remote"
        print("  status click opens remote explorer OK")

        # log page
        host.notify("winc/pageOpened", {"page": "log", "tab": 9})
        start = len(host.events)
        host.wait_for(lambda e: e["method"] == "winc/render" and e["params"].get("page") == "log", timeout=10, start=start)
        time.sleep(0.2)
        assert "log-root" in collect_ids(host.renders["log"]["nodes"])
        log_text = json.dumps(host.renders["log"]["nodes"], ensure_ascii=False)
        assert "uploaded hello.txt -> /hello.txt" in log_text, log_text[:1500]
        assert "downloaded /hello.txt -> hello.txt" in log_text, log_text[:1500]
        print("  log page (with transfer debug records) OK")

        # open remote file (guide: set plugin setting downloadWhenOpenInRemoteExplorer false -> edit in local)
        # write remote file then trigger open via remote explorer row open button
        target_remote = os.path.join(remote, "open-me.txt")
        with open(target_remote, "w") as f:
            f.write("opened-remote")
        host.notify("winc/click", {"page": "remote", "tab": 7, "id": "tb-refresh"})
        deadline = time.time() + 10
        while time.time() < deadline:
            item = find_tree_item(host.renders.get("remote", {}).get("nodes", []), "open-me.txt")
            if item:
                break
            time.sleep(0.2)
        assert item, "open-me.txt not rendered"
        start = len(host.events)
        host.notify("winc/change", {
            "page": "remote", "tab": 7, "id": "remote-tree", "property": "selected", "value": item["id"],
        })
        host.wait_for(lambda e: e["method"] == "winc/render" and e["params"].get("page") == "remote", timeout=10, start=start)
        time.sleep(0.2)
        assert "ft-sel-open" in collect_ids(host.renders["remote"]["nodes"])
        before_open = len(host.opened)
        start = len(host.events)
        host.notify("winc/click", {"page": "remote", "tab": 7, "id": "ft-sel-open"})
        deadline = time.time() + 15
        while time.time() < deadline and len(host.opened) == before_open:
            time.sleep(0.1)
        assert len(host.opened) > before_open, "openFile was not requested"
        opened_path = host.opened[-1]["path"]
        assert host.opened[-1].get("readOnly") is True, host.opened[-1]
        assert not opened_path.startswith(workspace), opened_path
        assert os.path.exists(opened_path) and open(opened_path).read() == "opened-remote"
        print("  open remote file OK (read-only local cache):", opened_path)
        # editing the cache file uploads back to the original remote path
        with open(opened_path, "w") as f:
            f.write("edited-cache")
        start = len(host.events)
        host.notify("winc/documentSaved", {
            "path": opened_path, "remote": None, "document": 2, "revision": 9, "language": "plaintext",
        })
        deadline = time.time() + 15
        while time.time() < deadline:
            if open(target_remote).read() == "edited-cache":
                break
            time.sleep(0.1)
        else:
            raise AssertionError("cache upload-back failed")
        print("  cache file upload-back OK")

        # diff button
        item = find_tree_item(host.renders.get("remote", {}).get("nodes", []), "dropped.txt")
        assert item, "dropped.txt item not rendered"
        start = len(host.events)
        host.notify("winc/change", {
            "page": "remote", "tab": 7, "id": "remote-tree", "property": "selected", "value": item["id"],
        })
        host.wait_for(lambda e: e["method"] == "winc/render" and e["params"].get("page") == "remote", timeout=10, start=start)
        time.sleep(0.2)
        assert "ft-sel-diff" in collect_ids(host.renders["remote"]["nodes"])
        start = len(host.events)
        host.notify("winc/click", {"page": "remote", "tab": 7, "id": "ft-sel-diff"})
        deadline = time.time() + 15
        while time.time() < deadline and not host.diffs:
            time.sleep(0.1)
        assert host.diffs, "showDiff was not requested"
        print("  diff remote file OK")

        # chmod/times via config? check remote file mtime matches local roughly
        print("  SFTP flow passed")
        return host
    finally:
        host.stop()
        sftp.stop()
        shutil.rmtree(root, ignore_errors=True)


def test_ftp_flow(tls=False, control_only=False):
    label = "FTPS" if tls else "FTP"
    if control_only:
        label = "FTPS-control-only"
    print(f"== {label} flow ==")
    root, workspace, remote = make_workspace()
    channel_root = os.path.join(root, "ftp_root")
    os.makedirs(channel_root, exist_ok=True)
    server = FtpTestServer(channel_root, tls=tls, control_only=control_only)
    host = MockHost(workspace)
    try:
        config = {
            "name": label.lower(),
            "protocol": "ftp",
            "host": "127.0.0.1",
            "port": server.port,
            "username": "tester",
            "password": "secret",
            "remotePath": "/",
            "uploadOnSave": False,
            "concurrency": 4,
        }
        if tls:
            config["secure"] = True
            config["secureOptions"] = {"rejectUnauthorized": False}
        write_config(workspace, config)
        host.start()
        time.sleep(0.8)
        start = len(host.events)
        host.action("test-connection", {"path": workspace, "remote": None})
        ev, _ = host.wait_notice(error=False, timeout=20, start=start)
        assert "connected" in ev["params"]["message"].lower(), ev
        print(f"  {label} test-connection OK")

        local_file = os.path.join(workspace, "ftp-upload.txt")
        with open(local_file, "w") as f:
            f.write("ftp-content")
        host.notify("winc/activeEditorChanged", {"path": local_file, "remote": None})
        time.sleep(0.2)
        start = len(host.events)
        host.action("upload-active-file")
        host.wait_notice(error=False, timeout=20, start=start)
        target = os.path.join(channel_root, "ftp-upload.txt")
        assert open(target).read() == "ftp-content"
        print(f"  {label} upload OK")

        # download
        with open(target, "w") as f:
            f.write("ftp-download")
        start = len(host.events)
        host.action("download-active-file", {"path": local_file, "remote": None})
        host.wait_notice(error=False, timeout=20, start=start)
        assert open(local_file).read() == "ftp-download"
        print(f"  {label} download OK")

        # folder upload (FTP serial)
        os.makedirs(os.path.join(workspace, "dir1", "nested"))
        with open(os.path.join(workspace, "dir1", "a.txt"), "w") as f:
            f.write("A")
        with open(os.path.join(workspace, "dir1", "nested", "b.txt"), "w") as f:
            f.write("B")
        start = len(host.events)
        host.action("upload-folder", {"path": os.path.join(workspace, "dir1"), "remote": None})
        host.wait_notice(error=False, timeout=20, start=start)
        assert open(os.path.join(channel_root, "dir1", "nested", "b.txt")).read() == "B"
        print(f"  {label} folder upload OK")

        print(f"  {label} flow passed")
    finally:
        host.stop()
        server.stop()
        shutil.rmtree(root, ignore_errors=True)


def test_context_root_mapping():
    """Uploading the context directory itself must map its contents to remotePath."""
    print("== Context root mapping ==")
    root, workspace, remote = make_workspace()
    sub = os.path.join(workspace, "sub")
    os.makedirs(os.path.join(sub, "nested"))
    with open(os.path.join(sub, "a.txt"), "w") as f:
        f.write("A")
    with open(os.path.join(sub, "nested", "b.txt"), "w") as f:
        f.write("B")
    os.makedirs(os.path.join(remote, "existing"))
    sftp = SftpServer(remote)
    host = MockHost(workspace, locale="zh-CN")
    try:
        config = {
            "name": "ctx-root",
            "host": "127.0.0.1",
            "port": sftp.port,
            "username": "tester",
            "password": "secret",
            "remotePath": "/",
            "context": "./sub/",
            "uploadOnSave": False,
        }
        write_config(workspace, config)
        host.start()
        time.sleep(0.8)
        start = len(host.events)
        host.action("upload-folder", {"path": sub, "remote": None})
        host.wait_notice(error=False, timeout=20, start=start)
        assert open(os.path.join(remote, "a.txt")).read() == "A"
        assert open(os.path.join(remote, "nested", "b.txt")).read() == "B"
        assert not os.path.exists(os.path.join(remote, "sub")), "context dir itself was uploaded as subdirectory"
        print("  context root contents -> remote root OK")
        # status bar is a persistent work-state indicator; returns to idle
        deadline = time.time() + 5
        while time.time() < deadline and "空闲" not in host.status.get("sftp", ""):
            time.sleep(0.1)
        assert "空闲" in host.status.get("sftp", ""), host.status
        print("  idle status indicator OK")

        # unmatched path: concise Chinese hint, technical detail only in log page
        unmatched = os.path.join(workspace, "outside")
        os.makedirs(unmatched)
        with open(os.path.join(unmatched, "x.txt"), "w") as f:
            f.write("X")
        start = len(host.events)
        host.action("upload-folder", {"path": unmatched, "remote": None})
        ev, _ = host.wait_for(
            lambda e: e["method"] == "winc/notify"
            and "不在已配置的 context 范围内" in e["params"].get("message", ""),
            timeout=15,
            start=start,
        )
        assert ev["params"].get("level") != "error", ev
        host.notify("winc/pageOpened", {"page": "log", "tab": 3})
        time.sleep(0.3)
        log_nodes = json.dumps(host.renders.get("log", {}), ensure_ascii=False)
        assert "no configuration context matches" in log_nodes, log_nodes[:1500]
        print("  unmatched context hint + technical log OK")
    finally:
        host.stop()
        sftp.stop()
        shutil.rmtree(root, ignore_errors=True)


def test_multi_context_git_scope_and_actions():
    """Multi-config: project-level traverses all contexts; folder actions target one config."""
    print("== Multi-context Git scope and config actions ==")
    root, workspace, remote = make_workspace()
    for name in ("a", "b", "l"):
        os.makedirs(os.path.join(workspace, name))
    os.makedirs(os.path.join(remote, "a"))
    os.makedirs(os.path.join(remote, "b"))
    for name in ("a", "b"):
        with open(os.path.join(workspace, name, f"base-{name}.txt"), "w") as f:
            f.write("base")
    env = dict(os.environ)
    env.update({
        "GIT_AUTHOR_NAME": "Test", "GIT_AUTHOR_EMAIL": "t@example.com",
        "GIT_COMMITTER_NAME": "Test", "GIT_COMMITTER_EMAIL": "t@example.com",
    })
    # Repo root is the parent of the opened workspace (workspace is a subfolder).
    subprocess.run(["git", "init", "-q"], cwd=root, check=True, env=env)
    subprocess.run(["git", "add", "-A"], cwd=root, check=True, env=env)
    subprocess.run(["git", "commit", "-qm", "base"], cwd=root, check=True, env=env)
    sftp = SftpServer(remote)
    host = MockHost(workspace, locale="zh-CN")
    try:
        config = [
            {
                "name": "A", "host": "127.0.0.1", "port": sftp.port,
                "username": "tester", "password": "secret",
                "remotePath": "/a", "context": "./a/", "uploadOnSave": False,
            },
            {
                "name": "B", "host": "127.0.0.1", "port": sftp.port,
                "username": "tester", "password": "secret",
                "remotePath": "/b", "context": "./b/", "uploadOnSave": False,
            },
            {
                "name": "L", "protocol": "local",
                "remotePath": "/tmp", "context": "./l/", "uploadOnSave": False,
            },
        ]
        write_config(workspace, config)
        host.start()
        time.sleep(0.8)
        with open(os.path.join(workspace, "a", "change-a.txt"), "w") as f:
            f.write("A-change")
        with open(os.path.join(workspace, "b", "change-b.txt"), "w") as f:
            f.write("B-change")

        # Folder menu action: only the clicked config's local directory is checked.
        a_path = os.path.join(workspace, "a")
        start = len(host.events)
        host.action("upload-changed-files", {"path": a_path, "remote": None})
        host.wait_notice(error=False, timeout=20, start=start)
        deadline = time.time() + 10
        while time.time() < deadline and not os.path.exists(os.path.join(remote, "a", "change-a.txt")):
            time.sleep(0.1)
        assert os.path.exists(os.path.join(remote, "a", "change-a.txt"))
        assert not os.path.exists(os.path.join(remote, "b", "change-b.txt")), "folder-scoped git upload leaked to config B"
        print("  folder-scoped upload changed files OK")

        # Project menu action (context path = workspace root): traverse all configs.
        start = len(host.events)
        host.action("upload-changed-files", {"path": workspace, "remote": None})
        host.wait_notice(error=False, timeout=20, start=start)
        deadline = time.time() + 10
        while time.time() < deadline and not os.path.exists(os.path.join(remote, "b", "change-b.txt")):
            time.sleep(0.1)
        assert os.path.exists(os.path.join(remote, "b", "change-b.txt"))
        print("  project-scoped upload changed files traverses configs OK")

        # Config folder action opens remote explorer targeted at that config.
        b_path = os.path.join(workspace, "b")
        before_pages = len(host.show_pages)
        start = len(host.events)
        host.action("open-remote-explorer", {"path": b_path, "remote": None})
        deadline = time.time() + 10
        while time.time() < deadline and len(host.show_pages) == before_pages:
            time.sleep(0.1)
        assert len(host.show_pages) > before_pages and host.show_pages[-1].get("page") == "remote"
        deadline = time.time() + 10
        while time.time() < deadline:
            remote_nodes = json.dumps(host.renders.get("remote", {}).get("nodes", []), ensure_ascii=False)
            if '"/b"' in remote_nodes or "/b" in remote_nodes:
                break
            time.sleep(0.1)
        assert "/b" in json.dumps(host.renders.get("remote", {}).get("nodes", []), ensure_ascii=False)
        print("  open remote explorer targets clicked config OK")

        # Open SSH terminal uses the clicked SFTP config.
        before_terms = len(host.terminals)
        host.action("open-ssh-terminal", {"path": b_path, "remote": None})
        deadline = time.time() + 10
        while time.time() < deadline and len(host.terminals) == before_terms:
            time.sleep(0.1)
        assert len(host.terminals) > before_terms
        assert host.terminals[-1]["argv"][0] == "ssh"
        print("  open SSH terminal uses clicked SFTP config OK")

        # Non-SFTP config gets a localized error notification.
        l_path = os.path.join(workspace, "l")
        start = len(host.events)
        host.action("open-ssh-terminal", {"path": l_path, "remote": None})
        ev, _ = host.wait_notice(error=True, timeout=10, start=start)
        assert "不是 SFTP 协议" in ev["params"]["message"], ev
        print("  open SSH terminal non-SFTP hint OK")
    finally:
        host.stop()
        sftp.stop()
        shutil.rmtree(root, ignore_errors=True)


def test_remote_workspace_disabled():
    """Winc SSH remote workspaces: hide status, reject actions, show local-only notice."""
    print("== Remote workspace disabled ==")
    root, workspace, remote = make_workspace()
    sftp = SftpServer(remote)
    host = MockHost(workspace, locale="zh-CN")
    try:
        write_config(workspace, {
            "name": "local", "host": "127.0.0.1", "port": sftp.port,
            "username": "tester", "password": "secret",
            "remotePath": "/", "uploadOnSave": False,
        })
        host.start()
        deadline = time.time() + 10
        while time.time() < deadline and "sftp" not in host.status:
            time.sleep(0.1)
        assert "sftp" in host.status, host.status
        print("  local workspace status present OK")

        # Switch to an SSH remote workspace (Winc uses {path: null, remote: {...}}).
        start = len(host.events)
        host.notify("winc/workspaceChanged", {
            "path": None, "remote": {"host": "ssh-host", "path": "/srv/app"},
        })
        deadline = time.time() + 10
        while time.time() < deadline and "sftp" in host.status:
            time.sleep(0.1)
        assert "sftp" not in host.status, host.status
        print("  remote workspace hides status OK")

        # Actions are rejected with a localized notice.
        start = len(host.events)
        host.action("config", {"path": workspace, "remote": None})
        ev, _ = host.wait_notice(error=True, timeout=10, start=start)
        assert "仅支持本地工作区" in ev["params"]["message"], ev
        print("  remote workspace rejects actions OK")

        # Restored/opened pages only show the local-only notice.
        host.notify("winc/pageOpened", {"page": "remote", "tab": 7})
        deadline = time.time() + 10
        while time.time() < deadline:
            nodes = host.renders.get("remote", {}).get("nodes", [])
            if "仅支持本地工作区" in json.dumps(nodes, ensure_ascii=False):
                break
            time.sleep(0.1)
        assert "仅支持本地工作区" in json.dumps(host.renders.get("remote", {}).get("nodes", []), ensure_ascii=False)
        print("  remote workspace page notice OK")
    finally:
        host.stop()
        sftp.stop()
        shutil.rmtree(root, ignore_errors=True)


def main():
    if not PLUGIN_BIN.exists():
        print(f"plugin binary not found: {PLUGIN_BIN}", file=sys.stderr)
        return 2
    try:
        test_sftp_flow()
        test_context_root_mapping()
        test_multi_context_git_scope_and_actions()
        test_remote_workspace_disabled()
        try:
            test_ftp_flow(tls=False)
        except ImportError as exc:
            print("skip FTP tests (pyftpdlib missing):", exc)
            return 0
        test_ftp_flow(tls=True)
        test_ftp_flow(tls=True, control_only=True)
    except Exception:
        traceback.print_exc()
        return 1
    print("ALL TESTS PASSED")
    return 0


if __name__ == "__main__":
    sys.exit(main())

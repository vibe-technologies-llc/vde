#!/usr/bin/env python3
import hashlib
import json
import os
import queue
import shutil
import subprocess
import sys
import tempfile
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer


class ComputerRunner:
    def __init__(self, binary_path, work_dir):
        self.binary_path = binary_path
        self.work_dir = work_dir
        self.lock = threading.Lock()
        self.proc = None
        self.lines = queue.Queue()
        self.history = []
        self.keep_file = os.path.join(work_dir, "keep.bin")
        self.into_dir = os.path.join(work_dir, "into")
        self.source_dir = os.path.join(work_dir, "source")
        self.port = 23833
        self.name = "Studio"
        self.code_lives = 300
        self.place = "10.0.2.2"
        os.makedirs(self.into_dir, exist_ok=True)
        os.makedirs(self.source_dir, exist_ok=True)

    def _reader(self, proc):
        for raw in proc.stdout:
            line = raw.rstrip("\r\n")
            with self.lock:
                self.history.append(line)
            self.lines.put(line)

    def stop(self):
        with self.lock:
            proc = self.proc
            self.proc = None
        if proc is not None and proc.poll() is None:
            try:
                proc.stdin.write("quit\n")
                proc.stdin.flush()
            except Exception:
                pass
            try:
                proc.wait(timeout=3)
            except subprocess.TimeoutExpired:
                proc.kill()
                proc.wait(timeout=3)

    def kill_hard(self):
        with self.lock:
            proc = self.proc
            self.proc = None
        if proc is not None and proc.poll() is None:
            proc.kill()
            proc.wait(timeout=3)

    def start(self, fresh=True, name="Studio", port=23833, code_lives=300, place="10.0.2.2"):
        self.stop()
        if fresh:
            if os.path.exists(self.keep_file):
                os.remove(self.keep_file)
            shutil.rmtree(self.into_dir, ignore_errors=True)
            os.makedirs(self.into_dir, exist_ok=True)
        self.name = name
        self.port = port
        self.code_lives = code_lives
        self.place = place
        self._drain_queue()
        args = [
            self.binary_path,
            "--name",
            name,
            "--port",
            str(port),
            "--keep",
            self.keep_file,
            "--into",
            self.into_dir,
            "--code-lives",
            str(code_lives),
        ]
        if place:
            args.extend(["--place", place])
        proc = subprocess.Popen(
            args,
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            text=True,
            bufsize=1,
        )
        with self.lock:
            self.proc = proc
        thread = threading.Thread(target=self._reader, args=(proc,), daemon=True)
        thread.start()
        ready = self.wait_for("ready ", 15.0)
        return {"ready": ready, "port": self.port, "intoDir": self.into_dir}

    def kill_and_restart(self):
        self.kill_hard()
        time.sleep(0.3)
        return self.start(
            fresh=False,
            name=self.name,
            port=self.port,
            code_lives=self.code_lives,
            place=self.place,
        )

    def _drain_queue(self):
        while True:
            try:
                self.lines.get_nowait()
            except queue.Empty:
                break

    def order(self, line):
        with self.lock:
            proc = self.proc
        if proc is None or proc.poll() is not None:
            raise RuntimeError("a-computer is not running")
        proc.stdin.write(line + "\n")
        proc.stdin.flush()

    def wait_for(self, prefix, timeout_sec=20.0):
        deadline = time.monotonic() + timeout_sec
        while True:
            remaining = deadline - time.monotonic()
            if remaining <= 0:
                with self.lock:
                    tail = self.history[-25:]
                raise TimeoutError(f"timed out waiting for '{prefix}', recent={tail}")
            try:
                line = self.lines.get(timeout=min(0.25, remaining))
            except queue.Empty:
                continue
            if line.startswith(prefix):
                return line[len(prefix):]

    def make_large_file(self, name, size_mb):
        path = os.path.join(self.source_dir, os.path.basename(name))
        total = int(size_mb) * 1024 * 1024
        chunk_size = 1024 * 1024
        hasher = hashlib.sha256()
        with open(path, "wb") as handle:
            written = 0
            block_idx = 0
            while written < total:
                take = min(chunk_size, total - written)
                pattern = bytes([(block_idx * 31 + i) & 0xFF for i in range(4096)])
                buf = (pattern * (take // 4096 + 1))[:take]
                handle.write(buf)
                hasher.update(buf)
                written += take
                block_idx += 1
        return {"path": path, "size": total, "sha256": hasher.hexdigest()}

    def verify_arrived(self, name, expected_sha256):
        path = os.path.join(self.into_dir, os.path.basename(name))
        if not os.path.exists(path):
            return {"ok": False, "exists": False, "files": os.listdir(self.into_dir)}
        hasher = hashlib.sha256()
        size = 0
        with open(path, "rb") as handle:
            while True:
                chunk = handle.read(1024 * 1024)
                if not chunk:
                    break
                hasher.update(chunk)
                size += len(chunk)
        digest = hasher.hexdigest()
        return {
            "ok": digest == expected_sha256,
            "exists": True,
            "size": size,
            "sha256": digest,
        }


def make_handler(runner):
    class Handler(BaseHTTPRequestHandler):
        def log_message(self, format, *args):
            return

        def _send(self, code, payload):
            body = json.dumps(payload).encode("utf-8")
            self.send_response(code)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

        def do_POST(self):
            length = int(self.headers.get("Content-Length", "0"))
            raw = self.rfile.read(length) if length > 0 else b"{}"
            data = json.loads(raw.decode("utf-8") or "{}")
            try:
                if self.path == "/start":
                    res = runner.start(
                        fresh=data.get("fresh", True),
                        name=data.get("name", "Studio"),
                        port=int(data.get("port", 23833)),
                        code_lives=int(data.get("codeLives", 300)),
                        place=data.get("place", "10.0.2.2"),
                    )
                    self._send(200, res)
                elif self.path == "/stop":
                    runner.stop()
                    self._send(200, {"ok": True})
                elif self.path == "/kill_and_restart":
                    res = runner.kill_and_restart()
                    self._send(200, res)
                elif self.path == "/order":
                    runner.order(data["line"])
                    self._send(200, {"ok": True})
                elif self.path == "/wait":
                    value = runner.wait_for(
                        data["prefix"],
                        float(data.get("timeoutSec", 20.0)),
                    )
                    self._send(200, {"value": value})
                elif self.path == "/drain":
                    runner._drain_queue()
                    self._send(200, {"ok": True})
                elif self.path == "/make_large_file":
                    res = runner.make_large_file(data["name"], data["sizeMb"])
                    self._send(200, res)
                elif self.path == "/verify_arrived":
                    res = runner.verify_arrived(data["name"], data["expectedSha256"])
                    self._send(200, res)
                else:
                    self._send(404, {"error": "not found"})
            except Exception as exc:
                self._send(500, {"error": str(exc)})

    return Handler


def main():
    binary = sys.argv[1]
    control_port = int(sys.argv[2]) if len(sys.argv) > 2 else 23834
    work_dir = sys.argv[3] if len(sys.argv) > 3 else tempfile.mkdtemp(prefix="vde-acomp-")
    os.makedirs(work_dir, exist_ok=True)
    runner = ComputerRunner(binary, work_dir)
    server = ThreadingHTTPServer(("127.0.0.1", control_port), make_handler(runner))
    print(f"harness ready on 127.0.0.1:{control_port}", flush=True)
    try:
        server.serve_forever()
    except KeyboardInterrupt:
        pass
    finally:
        runner.stop()
        server.server_close()


if __name__ == "__main__":
    main()

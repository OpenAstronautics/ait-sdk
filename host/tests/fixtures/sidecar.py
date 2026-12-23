"""Synthetic readiness fixture. It opens no ports and reads no app data."""
import json
import os
import subprocess
import sys
import time


def receive():
    return json.loads(sys.stdin.buffer.readline())


def send(value):
    sys.stdout.write(json.dumps(value, separators=(",", ":")) + "\n")
    sys.stdout.flush()


mode = sys.argv[1]
if not os.path.samefile(os.getcwd(), os.path.dirname(os.path.realpath(__file__))):
    raise SystemExit(37)
if mode == "silent":
    time.sleep(60)
    raise SystemExit(0)
if mode == "grandchild":
    time.sleep(60)
    raise SystemExit(0)
if mode == "crash":
    sys.stdin.buffer.readline()
    os._exit(23)
if mode == "oversized":
    sys.stdout.buffer.write(b"x" * 100000)
    sys.stdout.buffer.flush()
    sys.stdin.buffer.read()
    raise SystemExit(0)

if mode in ("aitc", "aitc-drain", "aitc-wrong", "descendant"):
    request = receive()
    if request != {"protocol": 1, "version": "0.3.0-rc.1",
                   "editor": "synthetic-editor", "observer": "synthetic-observer"}:
        raise SystemExit(31)
    if mode == "descendant":
        child = subprocess.Popen(
            [sys.executable, "-I", "-B", __file__, "grandchild"],
            stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL, close_fds=True,
            creationflags=subprocess.CREATE_NO_WINDOW,
        )
        send({"root_pid": os.getpid(), "child_pid": child.pid})
    else:
        send({"protocol": 1, "version": ("wrong" if mode == "aitc-wrong" else "0.3.0-rc.1"),
              "edition": "engineering", "pid": os.getpid(), "port": 18123,
              "project_id": None, "source": "synthetic"})
    if mode == "aitc-drain":
        sys.stdout.buffer.write(b"status-log" * 20000)
        sys.stdout.buffer.flush()
        if sys.stdin.buffer.readline() != b"quit\n":
            raise SystemExit(36)
elif mode == "sc":
    if receive() != {"op": "start", "version": "0.13.0-rc.7", "protocol": 1, "directory": None}:
        raise SystemExit(32)
    send({"legacy": True})
    if receive() != {"op": "legacy", "accept": False}:
        raise SystemExit(33)
    send({"version": "0.13.0-rc.7", "protocol": 1, "port": 18124,
          "key": "a" * 43, "workspace": "b" * 64})
    operation = receive()
    if operation == {"op": "finish"}:
        send({"stored": True})
        raise SystemExit(0)
    if operation != {"op": "ping"}:
        raise SystemExit(34)
    send({"ok": True})
else:
    raise SystemExit(35)

sys.stdin.buffer.read()

#!/usr/bin/env python3
"""Control the live Blender through the BlenderMCP addon socket (port 9876).

The addon executes `execute_code` in Blender's main thread, returns stdout,
and can save a viewport screenshot to disk. This is the interactive loop:
code -> screenshot -> inspect -> code.

    python bridge.py ping
    python bridge.py scene
    python bridge.py code "import bpy; print(len(bpy.data.objects))"
    python bridge.py shot /tmp/view.png
    python bridge.py file script.py
"""
import json
import socket
import sys
import time

HOST = "127.0.0.1"
PORT = int(__import__("os").environ.get("BLENDER_MCP_PORT", "9876"))


class Blender:
    def __init__(self, host=HOST, port=PORT, timeout=60):
        self.host, self.port, self.timeout = host, port, timeout

    def call(self, kind, params=None, timeout=None):
        s = socket.create_connection((self.host, self.port), 5)
        s.settimeout(timeout or self.timeout)
        s.sendall(json.dumps({"type": kind, "params": params or {}}).encode())
        buf = b""
        try:
            while True:
                chunk = s.recv(65536)
                if not chunk:
                    break
                buf += chunk
                try:
                    return json.loads(buf)
                except json.JSONDecodeError:
                    continue
        finally:
            s.close()
        raise RuntimeError("empty response")

    def ping(self):
        return self.call("ping")

    def scene(self):
        return self.call("get_scene_info")

    def code(self, source, timeout=None):
        return self.call("execute_code", {"code": source}, timeout=timeout)

    def shot(self, path, max_size=1200):
        return self.call("get_viewport_screenshot", {"filepath": path, "max_size": max_size})

    def save(self, path):
        return self.code(f"import bpy; bpy.ops.wm.save_as_mainfile(filepath={path!r}); print('saved')")

    def open(self, path):
        return self.code(f"import bpy; bpy.ops.wm.open_mainfile(filepath={path!r}); print('opened')")


def main():
    b = Blender()
    if len(sys.argv) < 2:
        print("usage: bridge.py ping|scene|shot <path>|code <src>|file <path>")
        return
    cmd = sys.argv[1]
    if cmd == "ping":
        print(json.dumps(b.ping(), indent=1))
    elif cmd == "scene":
        print(json.dumps(b.scene(), indent=1))
    elif cmd == "shot":
        print(json.dumps(b.shot(sys.argv[2]), indent=1))
    elif cmd == "code":
        r = b.code(sys.argv[2])
        print(json.dumps(r, indent=1))
    elif cmd == "file":
        src = open(sys.argv[2]).read()
        r = b.code(src)
        print(json.dumps(r, indent=1))
    else:
        print("unknown", cmd)


if __name__ == "__main__":
    main()

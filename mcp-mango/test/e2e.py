import base64
import json
import os
import subprocess
import sys
import time

RT = os.environ["E2E_RUNTIME"]
MANGO_PID = int(os.environ["E2E_MANGO_PID"])
MMSG = os.environ["E2E_MMSG"]
FOOT_A = os.environ["E2E_FOOT_A"]
FOOT_B = os.environ["E2E_FOOT_B"]
WORK = os.environ["E2E_WORK"]


class MCP:
    def __init__(self, binary):
        env = dict(os.environ)
        env["MANGO_AGENT_SOCKET"] = os.path.join(RT, "mango-agent.sock")
        env["XDG_RUNTIME_DIR"] = RT
        env["WAYLAND_DISPLAY"] = "wayland-0"
        self.p = subprocess.Popen([binary], stdin=subprocess.PIPE,
                                  stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                                  text=True, bufsize=1, env=env)
        self.seq = 0
        self.call("initialize", {})

    def call(self, method, params=None):
        self.seq += 1
        req = {"jsonrpc": "2.0", "id": self.seq, "method": method}
        if params is not None:
            req["params"] = params
        self.p.stdin.write(json.dumps(req) + "\n")
        self.p.stdin.flush()
        line = self.p.stdout.readline()
        if not line:
            err = self.p.stderr.read()
            raise RuntimeError("MCP died: " + err)
        return json.loads(line)

    def tool(self, name, **args):
        d = self.call("tools/call", {"name": name, "arguments": args})
        return d["result"]

    def close(self):
        try:
            self.p.stdin.close()
        except Exception:
            pass
        self.p.terminate()


def mmsg(*args):
    env = dict(os.environ)
    env["MANGO_INSTANCE_SIGNATURE"] = os.path.join(RT, "mango-%d.sock" % MANGO_PID)
    subprocess.run([MMSG] + list(args), env=env, check=True, stdout=subprocess.DEVNULL)


def windows(mcp):
    return json.loads(mcp.tool("list_windows")["content"][0]["text"])["windows"]


def wait_until(pred, timeout=5.0):
    end = time.time() + timeout
    while time.time() < end:
        v = pred()
        if v:
            return v
        time.sleep(0.1)
    return None


def pixel(path, x, y):
    out = subprocess.check_output(["convert", path, "-format",
                                   "%%[pixel:p{%d,%d}]" % (x, y), "info:"])
    return out.decode().strip()


def check(cond, msg):
    if not cond:
        print("FAIL:", msg)
        sys.exit(1)
    print("ok:", msg)


def main():
    mcp = MCP(os.environ["E2E_MCP"])
    ws = wait_until(lambda: (windows(mcp) if len(windows(mcp)) >= 2 else None), 10)
    check(ws is not None, "two windows are present")
    a = [w for w in ws if w["appid"] == "footA"][0]
    b = [w for w in ws if w["appid"] == "footB"][0]
    check(a["id"] != b["id"], "distinct window ids")

    check("error" not in mcp.tool("window_action", id=a["id"], action="focus"),
          "focus footA")
    check("error" not in mcp.tool("type_text", text="e2e typing", window_id=a["id"]),
          "type_text via MCP")
    check("error" not in mcp.tool("press_keys", keys="Return", window_id=a["id"]),
          "press Return via MCP")
    got = wait_until(lambda: os.path.exists(FOOT_A) and "e2e typing" in open(FOOT_A).read(), 5)
    check(bool(got), "typed text arrived in footA")

    check("error" not in mcp.tool("window_action", id=b["id"], action="move", x=800, y=400,
                                  clamp=False),
          "move footB")
    check("error" not in mcp.tool("window_action", id=b["id"], action="resize",
                                  width=400, height=300), "resize footB")
    b2 = [w for w in windows(mcp) if w["id"] == b["id"]][0]
    check(b2["x"] == 800 and b2["y"] == 400, "footB moved to 800,400")
    check(b2["width"] == 400 and b2["height"] == 300, "footB resized to 400x300")
    time.sleep(1.0)

    check("error" not in mcp.tool("mouse_click", button="left", action_type="click",
                                  x=a["x"] + a["width"] // 2, y=a["y"] + a["height"] // 2),
          "mouse_click on footA")
    st = json.loads(mcp.tool("desktop_state")["content"][0]["text"])
    check(st["focused_id"] == a["id"], "mouse click focused footA")

    mmsg("dispatch", "toggle_agent_lock", "client,%d" % b["id"])
    lock = json.loads(mcp.tool("get_lock_status")["content"][0]["text"])
    check(any(x["id"] == b["id"] for x in lock["locked"]), "footB is locked")

    r = mcp.tool("window_action", id=b["id"], action="focus")
    check(r.get("isError") and "ERR_AGENT_LOCKED" in r["content"][0]["text"],
          "focus on locked window rejected")
    r = mcp.tool("window_action", id=b["id"], action="move", x=100, y=100)
    check(r.get("isError") and "ERR_AGENT_LOCKED" in r["content"][0]["text"],
          "move on locked window rejected")
    r = mcp.tool("type_text", text="x", window_id=b["id"])
    check(r.get("isError") and "ERR_AGENT_LOCKED" in r["content"][0]["text"],
          "keyboard on locked window rejected")
    r = mcp.tool("capture_screen", window_id=b["id"])
    check(r.get("isError") and "ERR_AGENT_LOCKED" in r["content"][0]["text"],
          "capture of locked window rejected")

    cap = mcp.tool("capture_screen", mode="full", max_width=640, format="jpeg", quality=80)
    check(not cap.get("isError"), "full capture succeeds")
    data = base64.b64decode([c for c in cap["content"] if c["type"] == "image"][0]["data"])
    path = os.path.join(WORK, "full.jpg")
    with open(path, "wb") as f:
        f.write(data)
    meta = json.loads([c for c in cap["content"] if c["type"] == "text"][0]["text"])
    sx = meta["width"] / 1280.0
    sy = meta["height"] / 720.0
    px = pixel(path, int((b2["x"] + b2["width"] // 2) * sx), int((b2["y"] + b2["height"] // 2) * sy))
    check(px in ("srgb(0,0,0)", "gray(0)"), "locked window is black in capture: " + px)
    px2 = pixel(path, int((a["x"] + a["width"] // 2) * sx), int((a["y"] + a["height"] // 2) * sy))
    check(px2 not in ("srgb(0,0,0)", "gray(0)"), "unlocked window is visible: " + px2)

    mmsg("dispatch", "toggle_agent_lock", "client,%d" % b["id"])
    lock = json.loads(mcp.tool("get_lock_status")["content"][0]["text"])
    check(not any(x["id"] == b["id"] for x in lock["locked"]), "footB unlocked by the human")

    rss = int(subprocess.check_output(["ps", "-o", "rss=", "-p", str(MANGO_PID)]).decode().strip())
    check(rss < 300 * 1024, "compositor RSS is %d KiB (<300 MiB)" % rss)
    print("PASS")
    mcp.close()


if __name__ == "__main__":
    main()

"""The terminal section against made-up S-term windows: `terminal.py HOST`."""
import asyncio, json, os, subprocess, sys, tempfile, time
from websockets.asyncio.client import connect
from websockets.exceptions import ConnectionClosed

host, port = os.path.abspath(sys.argv[1]), 18991
d = tempfile.mkdtemp(); os.mkfifo(d + "/ctl"); windows = d + "/s-term/windows"; os.makedirs(windows); os.makedirs(d + "/bin")
env = dict(os.environ, S_VIEWER_FAKE_LOG=d + "/log", S_VIEWER_FAKE_CTL=d + "/ctl", XDG_CONFIG_HOME=d, XDG_RUNTIME_DIR=d, HOME=d, PATH=d + "/bin:/usr/bin:/bin", DBUS_SESSION_BUS_ADDRESS="unix:path=/nonexistent")
n = [0, 0]


def check(name, ok, detail=""):
    n[0] += 1; n[1] += bool(ok)
    print("PASS" if ok else "FAIL", name, "" if ok else detail, flush=True)


class Window:
    """An S-term window, as `peers.rs` and `phone.rs` there answer. `kind`: ready, off, or old (hangs up on what it doesn't know)."""

    def __init__(s, pid, kind="ready", panes=()):
        s.pid, s.kind, s.panes, s.got, s.w = pid, kind, list(panes), [], None

    async def listen(s):
        s.server = await asyncio.start_unix_server(s.serve, f"{windows}/{s.pid}.sock"); return s

    async def serve(s, r, w):
        s.w = w; hello = await r.readline()
        if s.kind == "old" or hello != b"phone\n":
            return w.close()
        if s.kind == "off":
            s.send({"is": "off"}); return w.close()
        s.send({"is": "ready", "v": 1}); s.list()
        while l := await r.readline():
            s.got.append(json.loads(l))
        w.close()

    def send(s, m): s.w.write((json.dumps({"t": "term", **m}) + "\n").encode())
    def list(s): s.send({"is": "panes", "panes": s.panes, "folders": [{"dir": "/p", "name": "p"}]})
    def gone(s):
        s.server.close()  # (which takes the socket's file along since Python 3.13)
        if os.path.exists(f"{windows}/{s.pid}.sock"): os.remove(f"{windows}/{s.pid}.sock")
    def said(s, what): return [m for m in s.got if m.get("do") == what]


class Phone:
    async def sign_in(s, **auth):
        s.ws = await connect(f"ws://127.0.0.1:{port}"); await s.ws.send(json.dumps({"t": "auth", "name": "test", "only": "term", **auth})); return await s.take()

    async def take(s, t=5):
        try: m = await asyncio.wait_for(s.ws.recv(), t)
        except (asyncio.TimeoutError, ConnectionClosed): return None
        return json.loads(m) if isinstance(m, str) else {"picture": len(m)}

    async def until(s, ok, t=8):
        end = time.time() + t
        while time.time() < end:
            m = await s.take(max(0.05, end - time.time()))
            if m is not None and ok(m): return m
        return None

    async def say(s, **m): await s.ws.send(json.dumps({"t": "term", **m}))


def pane(pid, i, **more): return {"pane": f"{pid}:{i}", "name": f"pane {i}", **more}
def names(m): return [p["pane"] for p in m["panes"]]
async def settle(): await asyncio.sleep(0.25)


async def main():
    p = Phone()
    # ---- the PIN: a network isn't trusted with a shell, though the screen needs none
    m = await p.sign_in(); check("the terminal takes the PIN", m and m["t"] == "err" and "PIN" in m["msg"], m)
    pin = json.load(open(d + "/s-viewer/config.json"))["pin"]
    check("which the host made", subprocess.run([host, "--show-pin"], env=env, capture_output=True, text=True).stdout.strip() == pin)
    m = await p.sign_in(pin="0" if pin != "0" else "1"); check("a wrong one", m == {"t": "err", "msg": "wrong PIN"}, m)
    ws = await connect(f"ws://127.0.0.1:{port}"); await ws.send(json.dumps({"t": "auth"})); m = json.loads(await ws.recv())
    check("the screen still needs none, and nothing in its greeting changed", list(m) == ["t", "w", "h", "name", "version"], m); await ws.close()
    calls = open(d + "/log").read()

    # ---- no S-term
    m = await p.sign_in(pin=pin); check("signed in", m["t"] == "hello" and m["term"] == 1, m)
    m = await p.until(lambda m: m.get("is") == "panes"); check("S-term isn't installed", m["state"] == "missing" and m["panes"] == [], m)
    await p.say(do="new"); m = await p.until(lambda m: m.get("is") == "error"); check("and a new terminal says so", "isn't installed" in m["msg"], m)
    await p.ws.send('{"t":"ping","ts":7}'); check("pong", await p.until(lambda m: m.get("t") == "pong") == {"t": "pong", "ts": 7})

    # ---- windows that can't, and one that crashed
    old = await Window(101, "old").listen(); m = await p.until(lambda m: m.get("is") == "panes"); check("an older S-term", m["state"] == "old", m)
    await p.say(do="new"); m = await p.until(lambda m: m.get("is") == "error"); check("says to restart it", "older version" in m["msg"], m)
    off = await Window(102, "off").listen(); m = await p.until(lambda m: m.get("is") == "panes"); check("turned off", m["state"] == "off", m)
    await p.say(do="new"); m = await p.until(lambda m: m.get("is") == "error"); check("says where to turn it on", "Panes in S-viewer" in m["msg"], m)
    import socket as so; dead = so.socket(so.AF_UNIX); dead.bind(f"{windows}/103.sock"); dead.close()

    # ---- two windows
    a = await Window(201, panes=[pane(201, 1), pane(201, 2)]).listen(); b = await Window(202, panes=[pane(202, 1)]).listen()
    m = await p.until(lambda m: m.get("is") == "panes" and len(m["panes"]) == 3)
    check("one list of all windows", m and m["state"] == "ok" and names(m) == ["201:1", "201:2", "202:1"] and m["folders"] == [{"dir": "/p", "name": "p"}], m)
    a.panes[0]["state"] = "blocked"; a.list(); m = await p.until(lambda m: m.get("is") == "panes"); check("which follows them", m["panes"][0]["state"] == "blocked", m)

    # ---- the open pane
    await p.say(do="open", pane="201:2", cols=44, rows=30); await settle(); check("open goes to its window", a.said("open") == [{"t": "term", "do": "open", "pane": "201:2", "cols": 44, "rows": 30}] and not b.got, (a.got, b.got))
    a.send({"is": "screen", "pane": "201:2", "n": 1, "lines": [[0, 0, ["ñ€😀"]]]}); m = await p.until(lambda m: m.get("is") == "screen"); check("its screen comes back", m["lines"] == [[0, 0, ["ñ€😀"]]], m)
    b.send({"is": "screen", "pane": "202:1", "n": 1, "lines": []}); check("another's doesn't", await p.until(lambda m: m.get("is") == "screen", 0.5) is None)
    await p.say(do="say", text="two\nlines"); await p.say(do="ack", n=1); await settle(); check("what is typed", a.said("say") == [{"t": "term", "do": "say", "text": "two\nlines"}] and a.said("ack"), a.got)
    await p.say(do="answer", pane="202:1", pick=0, menu={}); await settle(); check("an answer goes to the pane that asks", b.said("answer") and not a.said("answer"), b.got)
    await p.say(do="open", pane="202:1", cols=44, rows=30); await settle(); check("another window's pane closes the first", a.said("close") and b.said("open"), a.got)
    await p.say(do="new", cwd="/p"); await settle(); check("a new one opens where the phone is", b.said("new") == [{"t": "term", "do": "new", "cwd": "/p"}] and not a.said("new"), b.got)
    await p.say(do="open", pane="999:1"); check("a pane that isn't there", (await p.until(lambda m: m.get("is") == "gone"))["pane"] == "999:1")
    await p.say(do="open", pane="202:1"); await settle(); b.gone(); b.w.close()
    check("its window closed", await p.until(lambda m: m.get("is") == "gone") is not None); m = await p.until(lambda m: m.get("is") == "panes"); check("and its panes went", names(m) == ["201:1", "201:2"], m)
    await p.ws.close(); await settle(); check("the window hears that the phone went", a.w.is_closing())
    check("no screen was captured for any of it", open(d + "/log").read() == calls, open(d + "/log").read()[len(calls):])

    # ---- S-term isn't running: the host starts it, and its first shell is the new one
    for w in (a, old, off): w.gone()
    os.makedirs(d + "/proj")
    open(d + "/bin/s-term", "w").write(f"#!/bin/sh\npwd > {d}/started\nsleep 3\n"); os.chmod(d + "/bin/s-term", 0o755)
    await p.sign_in(pin=pin); m = await p.until(lambda m: m.get("is") == "panes"); check("closed", m["state"] == "closed", m)
    await p.say(do="new", cwd=d + "/proj", run="claude"); await asyncio.sleep(1.5); check("the host starts it, in the folder", os.path.exists(d + "/started") and open(d + "/started").read().strip() == os.path.realpath(d + "/proj"))
    c = await Window(301, panes=[pane(301, 1)]).listen(); m = await p.until(lambda m: m.get("is") == "opened"); check("its first shell is the new one", m and m["pane"] == "301:1", m)
    await settle(); check("with what it should run", c.said("say") == [{"do": "say", "text": "claude"}] and not c.said("new"), c.got)
    await p.ws.close()


h = subprocess.Popen([host, "--backend", "fake", "--bind", "127.0.0.1", "--port", str(port), "--no-discovery"], env=env, stdout=open(d + "/out", "w"), stderr=subprocess.STDOUT)
try:
    time.sleep(1); asyncio.run(asyncio.wait_for(main(), 60))
finally:
    h.terminate(); h.wait(10)
    if n[0] != n[1] or n[0] < 30: print(open(d + "/out").read())
print(f"{n[1]} of {n[0]}"); sys.exit(n[0] != n[1])

"""Claude's tool (`sebviewer-host --mcp`) against a host with the made-up screen: `claude_tool.py HOST`."""
import asyncio, base64, io, json, os, subprocess, sys, tempfile, threading, time, queue, socket
from PIL import Image
host = sys.argv[1]; d = tempfile.mkdtemp(); os.mkfifo(d + "/ctl")
env = dict(os.environ, SEBVIEWER_FAKE_LOG=d + "/log", SEBVIEWER_FAKE_CTL=d + "/ctl", XDG_CONFIG_HOME=d, XDG_RUNTIME_DIR=d, DBUS_SESSION_BUS_ADDRESS="unix:path=/nonexistent")
n = [0, 0]
def check(name, ok, detail=""):
    n[0] += 1; n[1] += bool(ok); print("PASS" if ok else "FAIL", name, detail if not ok else "")
class Mcp:
    def __init__(s):
        s.p = subprocess.Popen([host, "--mcp", "--port", "18990"], env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True); s.q = queue.Queue(); s.id = 0
        threading.Thread(target=lambda: [s.q.put(json.loads(l)) for l in s.p.stdout], daemon=True).start()
    def send(s, method, params=None, note=False):
        m = {"jsonrpc": "2.0", "method": method, "params": params or {}}
        if not note: s.id += 1; m["id"] = s.id
        s.p.stdin.write(json.dumps(m) + "\n"); s.p.stdin.flush(); return s.id
    def ask(s, method, params=None, t=15): s.send(method, params); return s.q.get(timeout=t)
    def tool(s, name, **a): return s.ask("tools/call", {"name": name, "arguments": a})["result"]
def calls(since=0): return [c for c in map(json.loads, open(d + "/log")) if "call" in c][since:]
def size(r): return Image.open(io.BytesIO(base64.b64decode(r["content"][1]["data"]))).size
m = Mcp()
r = m.ask("initialize", {"protocolVersion": "2025-06-18"}); check("initialize", r["result"]["protocolVersion"] == "2025-06-18" and "tools" in r["result"]["capabilities"], r)
m.send("notifications/initialized", note=True)
check("two tools", [t["name"] for t in m.ask("tools/list")["result"]["tools"]] == ["look", "act"])
r = m.tool("look"); check("says so when the host isn't running", r.get("isError") and "isn't running" in r["content"][0]["text"], r)
h = subprocess.Popen([host, "--backend", "fake", "--bind", "127.0.0.1", "--port", "18990", "--no-discovery"], env=env, stdout=open(d + "/out", "w"), stderr=subprocess.STDOUT); time.sleep(1)
try:
    sock = d + "/sebviewer-18990.sock"; check("socket only for the user", oct(os.stat(sock).st_mode)[-3:] == "600")
    t = time.time(); r = m.tool("look"); check("look", not r.get("isError") and size(r) == (1280, 800), str(r)[:200]); print("     look took %.0f ms" % ((time.time() - t) * 1000))
    r = m.tool("look", region=[0, 0, 640, 400]); check("look closer", abs(size(r)[0] - 801) < 3, size(r))
    k = len(calls()); t = time.time()
    r = m.tool("act", steps=[{"do": "click", "x": 640, "y": 400, "times": 2}, {"do": "key", "keys": "ctrl+l"}, {"do": "type", "text": "ñ€😀"}, {"do": "scroll", "x": 0, "y": 0, "dy": 3}, {"do": "drag", "x": 100, "y": 100, "to_x": 200, "to_y": 150}])
    print("     act took %.0f ms" % ((time.time() - t) * 1000)); c = [{a: b for a, b in x.items() if a != "ts"} for x in calls(k)]
    flat = [(x["call"], x.get("b", x.get("name", x.get("text"))), x.get("down")) for x in c if x["call"] != "pointer_move"]
    want = [("pointer_button", 1, True), ("pointer_button", 1, False)] * 2 + [("key", "Control_L", True), ("key", "l", True), ("key", "l", False), ("key", "Control_L", False), ("type_text", "ñ€😀", None), ("scroll", None, None), ("pointer_button", 1, True), ("pointer_button", 1, False)]
    check("steps in order", flat == want, flat); check("says what it did", "Did 5 of 5" in r["content"][0]["text"], r["content"][0])
    mv = [x for x in c if x["call"] == "pointer_move"]; check("click lands in the middle", abs(mv[0]["x"] - 800.1) < 1 and abs(mv[0]["y"] - 500.1) < 1, mv[0])
    k = len(calls()); r = m.tool("act", steps=[{"do": "key", "keys": "a"}, {"do": "key", "keys": "ctrl+nokey"}]); check("a wrong step does nothing at all", r.get("isError") and "step 2" in r["content"][0]["text"] and len(calls(k)) == 0, r)
    r = m.tool("act", steps=[]); check("no steps", r.get("isError")); r = m.tool("act"); check("steps missing", r.get("isError"))
    check("unknown tool", "error" in m.ask("tools/call", {"name": "x"})); check("unknown method", "error" in m.ask("resources/list"))
    # cancelled half way: what was held is let go, the rest isn't done, and no answer comes
    k = len(calls()); i = m.send("tools/call", {"name": "act", "arguments": {"steps": [{"do": "key", "keys": "a"}, {"do": "wait", "seconds": 3}, {"do": "key", "keys": "b"}]}})
    time.sleep(1); m.send("notifications/cancelled", {"requestId": i}, note=True); time.sleep(3)
    check("stop stops it", [x["name"] for x in calls(k)] == ["a", "a"] and m.q.empty(), calls(k))
    k = len(calls()); i = m.send("tools/call", {"name": "act", "arguments": {"steps": [{"do": "drag", "x": 0, "y": 0, "to_x": 600, "to_y": 600}]}}); time.sleep(.15); m.send("notifications/cancelled", {"requestId": i}, note=True); time.sleep(.6)
    b = [x["down"] for x in calls(k) if x["call"] == "pointer_button"]; check("a stopped drag lets go", b == [True, False], b)
    # the phone takes over
    import websockets
    async def phone():
        async with websockets.connect("ws://127.0.0.1:18990/") as ws:
            await ws.send('{"t":"auth"}'); await asyncio.sleep(.5)
            loop = asyncio.get_running_loop(); f = loop.run_in_executor(None, lambda: m.tool("act", steps=[{"do": "key", "keys": "a"}, {"do": "wait", "seconds": 1}, {"do": "key", "keys": "b"}]))
            await asyncio.sleep(.5); await ws.send('{"t":"move","x":0.5,"y":0.5}'); r = await f
            check("stops when the user touches the phone", "Stopped after 2 of 3" in r["content"][0]["text"], r["content"][0])
    asyncio.run(phone())
    r = m.tool("look"); check("still works afterwards", not r.get("isError"))
    s = socket.socket(socket.AF_UNIX); s.connect(sock); s.sendall(b"nonsense\n"); check("nonsense on the socket", b"not JSON" in s.recv(999))
    h.terminate(); h.wait(8); check("socket gone after the host", not os.path.exists(sock) and h.returncode == 0, h.returncode)
    r = m.tool("look"); check("and says so", r.get("isError") and "isn't running" in r["content"][0]["text"])
    m.p.stdin.close(); check("ends with its input", m.p.wait(3) == 0)
finally: h.kill()
print(n[1], "of", n[0], "passed")
sys.exit(n[0] != n[1])

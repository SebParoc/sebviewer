#!/usr/bin/env python3
"""Record the host's protocol behaviour, and replay recordings against any host.

    harness.py record [--host CMD] [--out DIR] [NAME...]     run scenarios.py, write recordings/
    harness.py replay [--host CMD] [--out DIR] [NAME...]     compare a host with recordings/
    harness.py show NAME                                     print a recording's canonical form

CMD is the host command line without options (default: the Python host through
launch_python_host.py).  The harness adds `--backend fake --bind 127.0.0.1 --port P
--no-discovery` and the scenario's own options.  See README.md for the fake
backend contract and the comparison rules.
"""

from __future__ import annotations

import argparse
import asyncio
import difflib
import hashlib
import io
import json
import math
import os
import re
import shlex
import signal
import socket
import struct
import subprocess
import sys
import tempfile
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

from websockets.asyncio.client import connect
from websockets.exceptions import ConnectionClosed

HERE = Path(__file__).resolve().parent
RECORDINGS = HERE / "recordings"
TEST_PC = "test-pc"  # what recordings hold instead of the name of the PC that made them
DEFAULT_HOST = f"{shlex.quote(sys.executable)} {shlex.quote(str(HERE / 'launch_python_host.py'))}"
LONG = 1000  # strings longer than this are stored as {"len", "sha256"}
HOSTNAME = socket.gethostname()


# ---------------------------------------------------------------- helpers
def config_dir(host_cmd: list[str]) -> str:
    """The Python host is from when this was called SebViewer, and keeps its settings there."""
    return "sebviewer" if any("launch_python_host" in a for a in host_cmd) else "s-viewer"


def both_names(env: dict) -> dict:
    """The variables under the old name too, for the Python host."""
    return env | {k.replace("S_VIEWER_", "SEBVIEWER_", 1): v for k, v in env.items() if k.startswith("S_VIEWER_")}


def digest(v):
    if isinstance(v, str) and len(v) > LONG:
        return {"len": len(v), "sha256": hashlib.sha256(v.encode("utf-8", "surrogatepass")).hexdigest()}
    if isinstance(v, dict):
        return {k: digest(x) for k, x in v.items()}
    if isinstance(v, list):
        return [digest(x) for x in v]
    return v


def jpeg_size(b: bytes):
    if b[:2] != b"\xff\xd8":
        return None
    i = 2
    while i + 4 <= len(b):
        if b[i] != 0xFF:
            return None
        m = b[i + 1]
        if m == 0xFF:
            i += 1
            continue
        if m == 0x01 or 0xD0 <= m <= 0xD8:
            i += 2
            continue
        ln = struct.unpack(">H", b[i + 2:i + 4])[0]
        if 0xC0 <= m <= 0xCF and m not in (0xC4, 0xC8, 0xCC):
            h, w = struct.unpack(">HH", b[i + 5:i + 9])
            return w, h
        i += 2 + ln
    return None


def frame_gen(b: bytes, capture_w):
    """Read the fake screen's 8-cell generation marker back from a frame (needs Pillow)."""
    try:
        from PIL import Image
    except ImportError:
        return None
    try:
        img = Image.open(io.BytesIO(b)).convert("L")
    except Exception:  # noqa: BLE001
        return None
    s = img.width / capture_w if capture_w else 1.0
    g = 0
    for i in range(8):
        x, y = min(img.width - 1, int((i * 100 + 50) * s)), min(img.height - 1, int(50 * s))
        g = (g << 1) | (1 if img.getpixel((x, y)) > 128 else 0)
    return g


def text_fill(spec: dict) -> str:
    """prefix + char * n + suffix, exactly spec['total_bytes'] UTF-8 bytes long."""
    pre, suf, ch = spec["prefix"], spec["suffix"], spec.get("char", "x")
    n = spec["total_bytes"] - len(pre.encode()) - len(suf.encode())
    assert n >= 0 and len(ch.encode()) == 1
    return pre + ch * n + suf


class Placeholders:
    def __init__(self, version: str, hostname: str = HOSTNAME) -> None:
        self.version, self.hostname = version, hostname

    def value(self, v):
        if isinstance(v, str):
            if v == self.hostname:
                return "<<HOSTNAME>>"
            if v == self.version:
                return "<<VERSION>>"
            return v
        if isinstance(v, dict):
            return {k: self.value(x) for k, x in v.items()}
        if isinstance(v, list):
            return [self.value(x) for x in v]
        return v

    def text(self, s: str) -> str:
        s = s.replace("SebViewer", "S-viewer")
        s = s.replace(f"S-viewer host {self.version} on {self.hostname}",
                      "S-viewer host <<VERSION>> on <<HOSTNAME>>")
        return re.sub(rf"^{re.escape(self.version)}$", "<<VERSION>>", s, flags=re.M)


def round_floats(v):
    if isinstance(v, float):
        if math.isnan(v):
            return "NaN"
        if math.isinf(v):
            return "Infinity" if v > 0 else "-Infinity"
        return round(v, 3)
    if isinstance(v, dict):
        return {k: round_floats(x) for k, x in v.items()}
    if isinstance(v, list):
        return [round_floats(x) for x in v]
    return v


def canon(v) -> str:
    return json.dumps(round_floats(v), sort_keys=True, ensure_ascii=False, separators=(",", ":"))


# ------------------------------------------------------------------ client
class Client:
    def __init__(self, run: "Run", name: str) -> None:
        self.run, self.name = run, name
        self.events: list[dict] = []
        self.ws = None
        self.auto_ack = True
        self.cursor = 0
        self.capture_w = None
        self.dropped = False
        self.silenced = False
        self.reader: asyncio.Task | None = None
        self.done = asyncio.Event()

    def add(self, ev: dict) -> None:
        ev["t"] = round(self.run.now(), 4)
        self.events.append(ev)

    async def open(self, port: int, auto_ack: bool, headers: dict | None = None) -> None:
        self.auto_ack = auto_ack
        try:
            self.ws = await connect(
                f"ws://127.0.0.1:{port}/", compression="deflate", max_size=None, ping_interval=None,
                open_timeout=5, close_timeout=3, user_agent_header="okhttp/4.12.0",
                additional_headers={"Accept-Encoding": "gzip", **(headers or {})})
        except Exception as exc:  # noqa: BLE001
            status = getattr(getattr(exc, "response", None), "status_code", None)
            self.add({"k": "refused", "error": type(exc).__name__, "status": status})
            self.done.set()
            return
        ext = self.ws.response.headers.get("Sec-WebSocket-Extensions")
        self.add({"k": "open", "ext": ext})
        self.reader = asyncio.create_task(self._read())

    async def _read(self) -> None:
        try:
            async for m in self.ws:
                if isinstance(m, bytes):
                    size = jpeg_size(m)
                    self.add({"k": "frame", "w": size[0] if size else None, "h": size[1] if size else None,
                              "gen": frame_gen(m, self.capture_w), "bytes": len(m)})
                    if self.auto_ack and not self.silenced:
                        await self.ws.send('{"t":"ack"}')
                else:
                    try:
                        obj = json.loads(m)
                        if isinstance(obj, dict) and obj.get("t") in ("hello", "size"):
                            self.capture_w = obj.get("w")
                    except ValueError:
                        pass
                    self.add({"k": "text", "data": m})
        except ConnectionClosed:
            pass
        except Exception as exc:  # noqa: BLE001
            self.add({"k": "error", "error": type(exc).__name__})
        finally:
            if self.dropped:
                self.add({"k": "dropped"})
            else:
                rcvd = self.ws.protocol.close_rcvd
                self.add({"k": "close", "code": rcvd.code if rcvd else None,
                          "reason": rcvd.reason if rcvd else None})
            self.done.set()


# --------------------------------------------------------------------- run
class Run:
    """One scenario against one host process."""

    def __init__(self, sc: dict, host_cmd: list[str], port: int, outdir: Path, ph: Placeholders):
        self.sc, self.host_cmd, self.port, self.outdir, self.ph = sc, host_cmd, port, outdir, ph
        self.clients: dict[str, Client] = {}
        self.waits: list[dict] = []
        self.step_times: list[float] = []
        self.step_ends: list[float] = []
        self.backend_cursor = 0
        self.ctl_id = 0
        self.t0 = time.monotonic()
        self.proc: subprocess.Popen | None = None
        self.exit = None

    def now(self) -> float:
        return time.monotonic() - self.t0

    # ------------------------------------------------------------ backend
    def backend(self) -> list[dict]:
        try:
            text = (self.outdir / "calls.jsonl").read_text(encoding="utf-8")
        except OSError:
            return []
        out = []
        for line in text.split("\n")[:-1]:  # complete lines only: the host may be writing one
            if line.strip():
                out.append(json.loads(line))
        return out

    async def ctl(self, cmd: dict) -> bool:
        self.ctl_id += 1
        cmd = dict(cmd, id=self.ctl_id)
        fd = os.open(self.outdir / "ctl", os.O_WRONLY | os.O_NONBLOCK)
        try:
            os.write(fd, (json.dumps(cmd) + "\n").encode())
        finally:
            os.close(fd)
        deadline = time.monotonic() + 5
        while time.monotonic() < deadline:
            if any(e.get("ctl") == cmd["ctl"] and e.get("id") == cmd["id"] for e in self.backend()):
                return True
            await asyncio.sleep(0.01)
        return False

    async def settle(self, quiet=0.3, limit=5.0) -> None:
        last, since = len(self.backend()), time.monotonic()
        deadline = time.monotonic() + limit
        while time.monotonic() < deadline:
            await asyncio.sleep(0.05)
            n = len(self.backend())
            if n != last:
                last, since = n, time.monotonic()
            elif time.monotonic() - since >= quiet:
                return

    # -------------------------------------------------------------- host
    def start_host(self) -> None:
        cfg_home = self.outdir / "config"
        cfg_dir = cfg_home / config_dir(self.host_cmd)
        cfg_dir.mkdir(parents=True, exist_ok=True)
        if "config" in self.sc:
            (cfg_dir / "config.json").write_text(json.dumps(self.sc["config"]))
        ctl = self.outdir / "ctl"
        if not ctl.exists():
            os.mkfifo(ctl)
        env = {k: v for k, v in os.environ.items()
               if not k.startswith(("S_VIEWER_", "SEBVIEWER_"))}
        env.update({"S_VIEWER_FAKE_LOG": str(self.outdir / "calls.jsonl"),
                    "S_VIEWER_FAKE_CTL": str(ctl), "XDG_CONFIG_HOME": str(cfg_home),
                    "PYTHONDONTWRITEBYTECODE": "1", "PYTHONUNBUFFERED": "1"})
        env.update(self.sc.get("env", {}))
        env = both_names(env)
        args = self.host_cmd + ["--backend", "fake", "--bind", "127.0.0.1", "--port", str(self.port),
                                "--no-discovery"] + self.sc.get("args", [])
        (self.outdir / "cmd.txt").write_text(shlex.join(args) + "\n")
        self.proc = subprocess.Popen(args, env=env, stdin=subprocess.DEVNULL,
                                     stdout=open(self.outdir / "stdout.txt", "wb"),
                                     stderr=open(self.outdir / "stderr.txt", "wb"),
                                     start_new_session=True)

    async def wait_ready(self) -> bool:
        deadline = time.monotonic() + 20
        while time.monotonic() < deadline:
            if self.proc.poll() is not None:
                return False
            try:
                with socket.create_connection(("127.0.0.1", self.port), timeout=0.5):
                    return True  # a bare TCP connect and close, as the app's "online" check does
            except OSError:
                await asyncio.sleep(0.05)
        return False

    def stop_host(self) -> None:
        if self.proc is None:
            return
        if self.proc.poll() is None:
            self.proc.send_signal(signal.SIGINT)
            try:
                self.proc.wait(8)
            except subprocess.TimeoutExpired:
                self.proc.kill()
                self.proc.wait()
        self.exit = self.proc.returncode

    # ------------------------------------------------------------- steps
    async def step(self, i: int, st: dict) -> None:
        do = st["do"]
        c = self.clients.get(st.get("c", ""))
        if do == "connect":
            c = self.clients[st["c"]] = Client(self, st["c"])
            await c.open(self.port, st.get("auto_ack", True), st.get("headers"))
        elif do == "tcp":
            with socket.create_connection(("127.0.0.1", self.port), timeout=2):
                pass
        elif do == "send":
            if "json" in st:
                data = json.dumps(st["json"], ensure_ascii=False, separators=(",", ":"))
            elif "text" in st:
                data = st["text"]
            elif "fill" in st:
                data = text_fill(st["fill"])
            elif "binary_hex" in st:
                data = bytes.fromhex(st["binary_hex"])
            else:
                data = st["binary_text"].encode()
            try:
                await c.ws.send(data)
            except ConnectionClosed:
                pass  # whether the host's close arrived first is a race: not part of the result
        elif do == "ack":
            for _ in range(st.get("n", 1)):
                await c.ws.send('{"t":"ack"}')
        elif do == "auto_ack":
            c.auto_ack = bool(st["on"])
        elif do == "wait":
            ok = await self.wait(c, st)
            self.waits.append({"step": i, "ok": ok})
        elif do == "wait_backend":
            ok = await self.wait_backend(st)
            self.waits.append({"step": i, "ok": ok})
        elif do == "sleep":
            await asyncio.sleep(st["s"])
        elif do == "settle":
            await self.settle()
        elif do == "ctl":
            ok = await self.ctl(st["cmd"])
            if not ok:
                self.waits.append({"step": i, "ctl": "no ack"})
        elif do == "drop":
            sock = c.ws.transport.get_extra_info("socket")
            sock.setsockopt(socket.SOL_SOCKET, socket.SO_LINGER, struct.pack("ii", 1, 0))
            c.dropped = True
            c.ws.transport.abort()
            await asyncio.wait_for(c.done.wait(), 3)
        elif do == "silence":
            c.silenced = True
            c.ws.transport.pause_reading()
        elif do == "close":
            try:
                await asyncio.wait_for(c.ws.close(st.get("code", 1000), st.get("reason", "")), 5)
            except Exception:  # noqa: BLE001
                pass
            await asyncio.wait_for(c.done.wait(), 5)
        elif do == "sigint":
            self.proc.send_signal(signal.SIGINT)
        elif do == "signal":
            self.proc.send_signal(getattr(signal, "SIG" + st["sig"]))
        elif do == "wait_exit":
            deadline = time.monotonic() + st.get("timeout", 8)
            while self.proc.poll() is None and time.monotonic() < deadline:
                await asyncio.sleep(0.05)
            self.waits.append({"step": i, "ok": self.proc.poll() is not None})
        else:
            raise ValueError(f"unknown step {do!r}")

    async def wait(self, c: Client, st: dict) -> bool:
        deadline = time.monotonic() + st.get("timeout", 5)
        want = st["until"]
        need = st.get("n", 1)
        while True:
            seen = 0
            for idx in range(c.cursor, len(c.events)):
                ev = c.events[idx]
                hit = False
                if want == "frames":
                    hit = ev["k"] == "frame"
                elif want == "close":
                    hit = ev["k"] in ("close", "dropped")
                elif want == "text":
                    hit = ev["k"] == "text" and (st.get("t") is None or _t_of(ev["data"]) == st["t"])
                if hit:
                    seen += 1
                    if seen >= need:
                        c.cursor = idx + 1
                        return True
            if time.monotonic() >= deadline or (c.done.is_set() and want != "close"):
                return False
            await asyncio.sleep(0.01)

    async def wait_backend(self, st: dict) -> bool:
        deadline = time.monotonic() + st.get("timeout", 5)
        while time.monotonic() < deadline:
            log = self.backend()
            for idx in range(self.backend_cursor, len(log)):
                if all(log[idx].get(k) == v for k, v in st["match"].items()):
                    self.backend_cursor = idx + 1
                    return True
            await asyncio.sleep(0.02)
        return False

    async def execute(self) -> dict:
        self.outdir.mkdir(parents=True, exist_ok=True)
        for f in ["calls.jsonl", "ctl"] + [f"config/{config_dir(self.host_cmd)}/{n}" for n in ("config.json", "config.tmp")]:
            try:
                (self.outdir / f).unlink()
            except FileNotFoundError:
                pass
        self.start_host()
        ready = await self.wait_ready()
        if ready:
            for i, st in enumerate(self.sc["steps"]):
                self.step_times.append(self.now())
                await self.step(i, st)
                self.step_ends.append(self.now())
            for c in self.clients.values():
                if not c.done.is_set():
                    if c.silenced:
                        c.dropped = True
                        c.ws.transport.abort()
                    else:
                        try:
                            await asyncio.wait_for(c.ws.close(1000, "bye"), 5)
                        except Exception:  # noqa: BLE001
                            pass
                    try:
                        await asyncio.wait_for(c.done.wait(), 5)
                    except asyncio.TimeoutError:
                        pass
            if self.proc.poll() is None:
                await self.settle()
        self.stop_host()
        return self.observe(ready)

    def observe(self, ready: bool) -> dict:
        obs = {"ready": ready, "exit": self.exit, "waits": self.waits,
               "clients": {n: [dict(e) for e in c.events] for n, c in self.clients.items()},
               "backend": [digest({k: v for k, v in e.items() if k != "ts"}) for e in self.backend()],
               "step_times": [round(t, 4) for t in self.step_times],
               "step_ends": [round(t, 4) for t in self.step_ends]}
        for evs in obs["clients"].values():
            for e in evs:
                if e["k"] == "text":
                    e["data"] = digest(e["data"])
        if self.sc.get("banner"):
            obs["banner"] = banner(self.ph.text((self.outdir / "stdout.txt").read_text(errors="replace")))
        return obs


def _t_of(data):
    try:
        v = json.loads(data)
        return v.get("t") if isinstance(v, dict) else None
    except (ValueError, TypeError):
        return None


def banner(stdout: str) -> list[str]:
    """The banner with the machine's own address lines replaced by one placeholder."""
    lines = stdout.splitlines()
    out, skipping = [], False
    for ln in lines:
        if ln.startswith("  On this network:"):
            out.append(ln)
            out.append("<<ADDRESSES>>")
            skipping = True
            continue
        if skipping and ln.startswith("  Open the S-viewer app"):
            skipping = False
        ln = re.sub(r"^  Port: \d+$", "  Port: <<PORT>>", ln)
        if not skipping:
            out.append(ln)
    return out


# --------------------------------------------------------------- cli runs
def run_cli(sc: dict, host_cmd: list[str], outdir: Path, ph: Placeholders) -> dict:
    outdir.mkdir(parents=True, exist_ok=True)
    cfg_home = outdir / "config"
    cfg_dir = cfg_home / config_dir(host_cmd)
    if cfg_dir.exists():
        for f in cfg_dir.iterdir():
            f.unlink()
    cfg_dir.mkdir(parents=True, exist_ok=True)
    if "config" in sc:
        (cfg_dir / "config.json").write_text(json.dumps(sc["config"]))
    pins: dict[str, str] = {}

    def norm(s: str) -> str:
        def sub(m):
            return pins.setdefault(m.group(0), f"<<PIN{len(pins) + 1}>>")
        return re.sub(r"(?<!\d)\d{6}(?!\d)", sub, ph.text(s))

    results = []
    for r in sc["runs"]:
        env = {k: v for k, v in os.environ.items()
               if not k.startswith(("S_VIEWER_", "SEBVIEWER_"))}
        env.update({"XDG_CONFIG_HOME": str(cfg_home), "PYTHONDONTWRITEBYTECODE": "1",
                    "S_VIEWER_FAKE_LOG": str(outdir / "calls.jsonl")})
        env.update(r.get("env", {}))
        env = both_names(env)
        p = subprocess.run(host_cmd + ["--backend", "fake"] + r["args"], env=env, capture_output=True,
                           text=True, timeout=30, stdin=subprocess.DEVNULL)
        res = {"exit": p.returncode, "stdout": norm(p.stdout)}
        if "stderr_has" in r:
            res["stderr_has"] = {s: s in p.stderr for s in r["stderr_has"]}
        f = cfg_dir / "config.json"
        if f.exists():
            res["config"] = json.loads(norm(f.read_text()))
            res["config_mode"] = oct(f.stat().st_mode & 0o777)
        else:
            res["config"] = None
        results.append(res)
    return {"runs": results}


# ------------------------------------------------------------ comparison
def collapse_moves(log: list[dict]) -> list[dict]:
    out = []
    for e in log:
        if e.get("call") == "pointer_move" and out and out[-1].get("call") == "pointer_move":
            out[-1] = e
        else:
            out.append(e)
    return out


def is_release(e: dict) -> bool:
    return e.get("call") in ("pointer_button", "key") and e.get("down") is False


def unorder_releases(log: list[dict]) -> list[dict]:
    """After a `mark` with unordered=true, the run of releases is compared as a set."""
    out, i = [], 0
    while i < len(log):
        e = log[i]
        out.append(e)
        i += 1
        if e.get("ctl") == "mark" and e.get("unordered"):
            j = i
            while j < len(log) and is_release(log[j]):
                j += 1
            out.extend(sorted(log[i:j], key=canon))
            i = j
    return out


def canonical(sc: dict, obs: dict, ph: Placeholders) -> dict[str, list[str]]:
    if sc.get("kind") == "cli":
        return {"cli": [canon(r) for r in obs["runs"]]}
    sections: dict[str, list[str]] = {"host": [f"ready={obs['ready']} exit={obs['exit']}"]}
    sections["waits"] = [canon(w) for w in obs["waits"]]
    presence = sc.get("frames") == "presence"
    gens = sc.get("gens", True)
    for name, evs in sorted(obs["clients"].items()):
        lines: list[str] = []
        for e in evs:
            k = e["k"]
            if k == "open":
                line = "open"
            elif k == "text":
                d = e["data"]
                try:
                    line = "text " + canon(ph.value(json.loads(d))) if isinstance(d, str) else "text " + canon(d)
                except ValueError:
                    line = "text-raw " + json.dumps(d)
            elif k == "frame":
                line = f"frame {e['w']}x{e['h']}" + (f" gen={e['gen']}" if gens else "")
                if presence:
                    line += " (1 or more)"
                    if lines and lines[-1] == line:
                        continue
            elif k == "close":
                reason = e["reason"] if e["code"] in (1000, 1001, None) else "*"
                line = f"close code={e['code']} reason={json.dumps(reason)}"
            elif k == "refused":
                line = f"refused status={e.get('status')}"
            else:
                line = k
            lines.append(line)
        sections[f"client {name}"] = lines
    log = unorder_releases(collapse_moves([ph.value(e) for e in obs["backend"]]))
    sections["backend"] = [canon(e) for e in log]
    if "banner" in obs:
        sections["banner"] = obs["banner"]
    return sections


def run_checks(sc: dict, obs: dict) -> list[str]:
    """Timing and other properties; each returns a failure text or nothing."""
    fails = []
    if sc.get("kind") == "cli":
        return fails

    def event(c, sel):
        kind, n = sel
        evs = [e for e in obs["clients"].get(c, [])
               if (e["k"] == kind) or (kind.startswith("text:") and e["k"] == "text"
                                         and _t_of(e["data"]) == kind[5:])]
        return evs[n] if -len(evs) <= n < len(evs) else None

    ids = {st.get("id"): i for i, st in enumerate(sc.get("steps", [])) if st.get("id")}

    def step_ix(ref):
        return ids[ref] if isinstance(ref, str) else ref

    for ch in sc.get("checks", []):
        ch = dict(ch)
        for key in ("step", "from_step", "to_step"):
            if key in ch:
                ch[key] = step_ix(ch[key])
        typ, val = ch["check"], None
        if typ == "gap":
            a, b = event(ch["c"], ch["from"]), event(ch.get("c2", ch["c"]), ch["to"])
            val = None if a is None or b is None else b["t"] - a["t"]
        elif typ == "since_step":
            e = event(ch["c"], ch["event"])
            st = ch["step"]
            val = None if e is None or st >= len(obs["step_times"]) else e["t"] - obs["step_times"][st]
        elif typ == "step_duration":
            st = ch["step"]
            val = None if st >= len(obs["step_ends"]) else obs["step_ends"][st] - obs["step_times"][st]
        elif typ == "count":
            lo = obs["step_times"][ch["from_step"]] if ch["from_step"] < len(obs["step_times"]) else 1e9
            hi = obs["step_times"][ch["to_step"]] if ch["to_step"] < len(obs["step_times"]) else 1e9
            val = sum(1 for e in obs["clients"].get(ch["c"], []) if e["k"] == ch["kind"] and lo <= e["t"] < hi)
        elif typ == "gen_delta":
            a, b = event(ch["c"], ["frame", ch["a"]]), event(ch["c"], ["frame", ch["b"]])
            val = None if a is None or b is None or a["gen"] is None or b["gen"] is None \
                else (b["gen"] - a["gen"]) % 256
        if val is None or ("min" in ch and val < ch["min"]) or ("max" in ch and val > ch["max"]):
            fails.append(f"check {canon(ch)} measured {val!r}")
    return fails


def show_diff(expected: dict, actual: dict) -> list[str]:
    out = []
    for sec in sorted(set(expected) | set(actual)):
        e, a = expected.get(sec, []), actual.get(sec, [])
        if e != a:
            out.append(f"  [{sec}]")
            for ln in difflib.unified_diff(e, a, "recorded", "this host", lineterm="", n=2):
                out.append("    " + ln)
    return out


# ------------------------------------------------------------------ main
def host_version(host_cmd: list[str]) -> str:
    p = subprocess.run(host_cmd + ["--backend", "fake", "--version"], capture_output=True, text=True, timeout=30,
                       env=dict(os.environ, PYTHONDONTWRITEBYTECODE="1"))
    return (p.stdout.strip().split() or ["?"])[-1]


async def run_one(sc: dict, host_cmd, port, outdir, ph) -> dict:
    if sc.get("kind") == "cli":
        return run_cli(sc, host_cmd, outdir, ph)
    return await Run(sc, host_cmd, port, outdir, ph).execute()


def port_free(p: int) -> bool:
    with socket.socket() as s:
        try:
            s.bind(("127.0.0.1", p))
            return True
        except OSError:
            return False


def neutral(v):
    """The same value without the name of this PC: the recordings are public."""
    if isinstance(v, str):
        return TEST_PC if v == HOSTNAME else v.replace(json.dumps(HOSTNAME), json.dumps(TEST_PC))
    if isinstance(v, dict):
        return {k: neutral(x) for k, x in v.items()}
    return [neutral(x) for x in v] if isinstance(v, list) else v


def load_recordings(names, which: str) -> list[dict]:
    """The Python host's recordings; for the Rust host, its own ones replace those of the same name."""
    files = {f.name: f for f in RECORDINGS.glob("*.json")}
    if which == "rust":
        files.update({f.name: f for f in (RECORDINGS / "rust").glob("*.json")})
    recs = [json.loads(f.read_text()) for _, f in sorted(files.items())]
    if names:
        recs = [r for r in recs if r["name"] in names]
    return recs


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("mode", choices=["record", "replay", "show"])
    ap.add_argument("names", nargs="*")
    ap.add_argument("--host", default=DEFAULT_HOST, help="host command line (default: the Python host)")
    ap.add_argument("--set", default="python", choices=["python", "rust"],
                    help="rust: with recordings/rust, where the Rust host differs on purpose")
    ap.add_argument("--out", default=None, help="directory for run logs")
    ap.add_argument("--port-base", type=int, default=17800)
    ap.add_argument("--ports", type=int, default=100)
    ap.add_argument("-j", "--jobs", type=int, default=8, help="scenarios run at the same time")
    ap.add_argument("--skip-slow", action="store_true")
    ap.add_argument("--skip", action="append", default=[], help="recording to leave out (repeatable)")
    args = ap.parse_args()

    host_cmd = shlex.split(args.host)
    out = Path(args.out) if args.out else Path(tempfile.mkdtemp(prefix="s-viewer-protocol-"))

    if args.mode == "show":
        for rec in load_recordings(args.names, args.set):
            if rec.get("kind") == "mdns":
                continue
            rw = rec["recorded_with"]
            for sec, lines in canonical(rec, rec["observed"], Placeholders(rw["version"], rw["hostname"])).items():
                print(f"[{sec}]")
                for ln in lines:
                    print("  " + ln)
        return 0

    version = host_version(host_cmd)
    ph = Placeholders(version)
    if args.mode == "record":
        sys.path.insert(0, str(HERE))
        import scenarios
        known = scenarios.SCENARIOS if args.set == "python" else scenarios.RUST
        todo = [s for s in known if not args.names or s["name"] in args.names]
    else:
        todo = load_recordings(args.names, args.set)
    todo = [s for s in todo if s["name"] not in args.skip and not (args.skip_slow and s.get("slow"))
            and s.get("kind") != "mdns"]  # reference data only, see mdns_reference.py

    target = RECORDINGS if args.set == "python" else RECORDINGS / args.set
    target.mkdir(parents=True, exist_ok=True)
    failed = 0
    ports = iter([p for p in range(args.port_base, args.port_base + args.ports) if port_free(p)])
    jobs = []
    for sc in todo:
        port = next(ports, None)
        if port is None:
            raise SystemExit("not enough free ports in range: raise --ports")
        jobs.append((sc, port))

    def job(item):
        sc, port = item
        t = time.monotonic()
        return sc, asyncio.run(run_one(sc, host_cmd, port, out / sc["name"], ph)), time.monotonic() - t

    for sc, obs, took in ThreadPoolExecutor(max(1, args.jobs)).map(job, jobs):
        fails = run_checks(sc, obs)
        if args.mode == "record":
            rec = {k: v for k, v in sc.items()}
            rec["recorded_with"] = {"host": Path(host_cmd[-1]).name, "version": version,
                                    "hostname": TEST_PC}
            rec["observed"] = neutral(obs)
            (target / f"{sc['name']}.json").write_text(
                json.dumps(rec, indent=1, ensure_ascii=False) + "\n")
            status = "RECORDED" if not fails else "RECORDED-CHECKS-FAIL"
            diff = []
        else:
            rw = sc["recorded_with"]
            diff = show_diff(canonical(sc, sc["observed"], Placeholders(rw["version"], rw["hostname"])),
                             canonical(sc, obs, ph))
            status = "PASS" if not diff and not fails else "FAIL"
        if fails or diff:
            failed += 1
        print(f"{status:8} {sc['name']:32} {took:5.1f}s  ({out / sc['name']})", flush=True)
        for ln in diff:
            print(ln)
        for f in fails:
            print("    " + f)
    print(f"{len(todo) - failed} of {len(todo)} {'recorded' if args.mode == 'record' else 'passed'}"
          f"; logs in {out}")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())

"""A deterministic, cheap stand-in for a capture/input backend (see README.md).

It draws a small fake screen that changes only when the harness says so or when
input moves the fake pointer, logs every backend call as one JSON line, and takes
commands from the harness on a FIFO.  It needs no display, D-Bus or PipeWire.
"""

from __future__ import annotations

import json
import math
import os
import threading
import time

from PIL import Image, ImageDraw

from sebviewer_host.backends.base import Backend

DEFAULT_W, DEFAULT_H = 1600, 1000
BACKGROUND = (32, 64, 96)
CELL = 100  # the generation marker: 8 cells of CELL x CELL in the top-left corner
POINTER = 10  # red square, top-left corner at the pointer position
START_ERROR = "fake capture refused to start"


class FakeBackend(Backend):
    def __init__(self, log_path: str, ctl_path: str | None) -> None:
        self.width, self.height = DEFAULT_W, DEFAULT_H
        self._lock = threading.Lock()  # screen state
        self._log_lock = threading.Lock()
        self._log = open(log_path, "a", encoding="utf-8", buffering=1)
        self._t0 = time.monotonic()
        self._alive = False
        self._fail_start = False
        self._animate = False
        self._gen = 0
        self._pointer = (0.0, 0.0)
        self._image: Image.Image | None = None
        if ctl_path:
            fd = os.open(ctl_path, os.O_RDWR)  # RDWR: never blocks, never sees EOF
            threading.Thread(target=self._control, args=(fd,), name="fake-ctl", daemon=True).start()

    # ------------------------------------------------------------------ log
    def _write(self, entry: dict) -> None:
        entry["ts"] = round(time.monotonic() - self._t0, 4)
        line = json.dumps(entry, ensure_ascii=False, sort_keys=True)
        with self._log_lock:
            self._log.write(line + "\n")
            self._log.flush()

    def _call(self, name: str, /, **args) -> None:
        for k, v in args.items():  # JSON has no NaN/Infinity: log them as strings
            if isinstance(v, float) and not math.isfinite(v):
                args[k] = "NaN" if math.isnan(v) else ("Infinity" if v > 0 else "-Infinity")
        self._write({"call": name, **args})

    # -------------------------------------------------------------- screen
    def _render(self) -> Image.Image:
        img = Image.new("RGB", (self.width, self.height), BACKGROUND)
        d = ImageDraw.Draw(img)
        for i in range(8):
            bit = (self._gen >> (7 - i)) & 1
            colour = (255, 255, 255) if bit else (0, 0, 0)
            d.rectangle([i * CELL, 0, i * CELL + CELL - 1, CELL - 1], fill=colour)
        x, y = self._pointer
        if math.isfinite(x) and math.isfinite(y):  # a NaN pointer is logged, not drawn
            px = min(max(int(x), 0), self.width - 1)
            py = min(max(int(y), 0), self.height - 1)
            d.rectangle([px, py, px + POINTER - 1, py + POINTER - 1], fill=(255, 0, 0))
        return img

    def _changed(self) -> None:
        self._image = None

    # ------------------------------------------------------------- backend
    def start(self) -> None:
        self._call("start")
        if self._fail_start:
            raise RuntimeError(START_ERROR)
        self._alive = True

    def stop(self) -> None:
        self._call("stop")
        self._alive = False

    @property
    def alive(self) -> bool:
        return self._alive

    def grab(self):
        with self._lock:
            if not self._alive:
                return None
            if self._animate:
                self._gen = (self._gen + 1) % 256
                self._image = None
            if self._image is None:
                self._image = self._render()
            return self._image

    def pointer_move(self, x: float, y: float) -> None:
        self._call("pointer_move", x=x, y=y)
        with self._lock:
            self._pointer = (x, y)
            self._changed()

    def pointer_button(self, button: int, down: bool) -> None:
        self._call("pointer_button", b=button, down=down)

    def scroll(self, dx: int, dy: int) -> None:
        self._call("scroll", dx=dx, dy=dy)

    def key(self, name: str, down: bool) -> None:
        self._call("key", name=name, down=down)

    def type_text(self, text: str) -> None:
        self._call("type_text", text=text)

    def release_all(self) -> None:
        self._call("release_all")

    def set_clipboard(self, text: str) -> None:
        self._call("set_clipboard", text=text)

    # ------------------------------------------------------------- control
    def _control(self, fd: int) -> None:
        buf = b""
        while True:
            chunk = os.read(fd, 65536)
            if not chunk:
                time.sleep(0.01)
                continue
            buf += chunk
            while b"\n" in buf:
                line, buf = buf.split(b"\n", 1)
                if line.strip():
                    self._command(json.loads(line))

    def _command(self, cmd: dict) -> None:
        op = cmd["ctl"]
        if op == "paint":
            with self._lock:
                self._gen = (self._gen + 1) % 256
                self._changed()
        elif op == "animate":
            with self._lock:
                self._animate = bool(cmd["on"])
        elif op == "die":
            with self._lock:
                self._alive = False
        elif op == "revive":
            with self._lock:
                self._alive = True
                self._changed()
        elif op == "fail_start":
            self._fail_start = bool(cmd["on"])
        elif op == "resize":
            with self._lock:
                self.width, self.height = int(cmd["w"]), int(cmd["h"])
                self._changed()
        elif op == "clipboard":
            pass  # logged first (below), so the log shows it before any echo
        elif op == "mark":
            pass
        else:
            raise ValueError(f"unknown control command {op!r}")
        self._write(dict(cmd))  # the acknowledgement the harness waits for
        if op == "clipboard" and self.on_clipboard is not None:
            self.on_clipboard(cmd["text"])

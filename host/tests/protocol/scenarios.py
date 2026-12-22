"""The scenarios `harness.py record` runs.  Each becomes recordings/NAME.json.

Steps and checks are described in README.md.  Keep scenarios independent: each
one gets a fresh host process, config directory and fake backend.
"""

PHONE = "Pixel 8"


def connect(c="a", auto_ack=True):
    return {"do": "connect", "c": c, "auto_ack": auto_ack}


def send(c, obj):
    return {"do": "send", "c": c, "json": obj}


def raw(c, text):
    return {"do": "send", "c": c, "text": text}


def wait_text(c, t=None, timeout=5):
    return {"do": "wait", "c": c, "until": "text", "t": t, "timeout": timeout}


def wait_frames(c, n=1, timeout=5):
    return {"do": "wait", "c": c, "until": "frames", "n": n, "timeout": timeout}


def wait_close(c, timeout=5):
    return {"do": "wait", "c": c, "until": "close", "timeout": timeout}


def ctl(**cmd):
    return {"do": "ctl", "cmd": cmd}


def sleep(s):
    return {"do": "sleep", "s": s}


SETTLE = {"do": "settle"}


def auth(c="a", pin="", name=PHONE):
    return send(c, {"t": "auth", "pin": pin, "name": name})


def signin(c="a", pin="", auto_ack=True):
    """What the app does: connect, auth, then hello, size and the first frame arrive."""
    return [connect(c, auto_ack), auth(c, pin), wait_text(c, "hello"), wait_frames(c, 1)]


def inputs(c, msgs):
    """Send each message and let the input worker finish, so moves are not coalesced."""
    out = []
    for m in msgs:
        out += [send(c, m) if not isinstance(m, str) else raw(c, m), SETTLE]
    return out


def lab(step, ident):
    """Name a step so that checks can refer to it."""
    return dict(step, id=ident)


def mark(label, unordered=False):
    return ctl(ctl="mark", label=label, unordered=unordered)


S = []


def scenario(name, note, steps, **kw):
    S.append(dict(name=name, note=note, kind="server", steps=steps, **kw))


# ------------------------------------------------------------------ sign-in
scenario("auth_no_pin", "No PIN configured: any auth is accepted (pin ignored, name optional); "
         "hello, then size, then the first frame. Banner says no PIN.",
         signin("a") + [connect("b"), send("b", {"t": "auth"}), wait_text("b", "hello"), wait_frames("b"),
                        connect("c"), send("c", {"t": "auth", "pin": "999999", "name": "x" * 60}),
                        wait_text("c", "hello"), wait_frames("c")],
         banner=True, tags=["phone"])

scenario("auth_pin_right", "--pin 1234 and the right PIN: hello and frames. Banner shows the PIN.",
         signin("a", "1234"), args=["--pin", "1234"], banner=True, tags=["phone"])

scenario("auth_pin_wrong", "Wrong PIN, and no pin field at all: err 'wrong PIN' then a normal close.",
         [connect("a"), auth("a", "0000"), wait_close("a"),
          connect("b"), send("b", {"t": "auth", "name": PHONE}), wait_close("b")],
         args=["--pin", "1234"], tags=["phone"])

scenario("auth_pin_number", "The PIN as a JSON number is compared as str(): accepted.",
         [connect("a"), send("a", {"t": "auth", "pin": 1234, "name": PHONE}), wait_text("a", "hello"),
          wait_frames("a")], args=["--pin", "1234"])

scenario("auth_pin_nonascii", "BUG: a non-ASCII PIN makes hmac.compare_digest raise; the handler dies, "
         "the client gets close 1011 and no 'wrong PIN', and the failure is not counted for lockout.",
         [connect("a"), auth("a", "12é4"), wait_close("a")], args=["--pin", "1234"], tags=["bug"])

scenario("auth_lockout", "5 wrong PINs from one address within 30 s lock it out: the 6th attempt, even with "
         "the right PIN, gets 'too many attempts, wait 30 s'. 30 s after the first failure it works again.",
         [s for i in range(5) for s in (connect(f"w{i}"), auth(f"w{i}", "0000"), wait_close(f"w{i}"))]
         + [connect("locked"), auth("locked", "1234"), wait_close("locked"),
            sleep(25.0), connect("still"), auth("still", "1234"), wait_close("still"),
            sleep(5.5), connect("ok"), auth("ok", "1234"), wait_text("ok", "hello"), wait_frames("ok")],
         args=["--pin", "1234"], slow=True, tags=["phone"],
         checks=[{"check": "gap", "c": "w0", "from": ["open", 0], "c2": "ok", "to": ["text:hello", 0],
                  "min": 30.0, "max": 33.0}])

scenario("auth_timeout", "A client that sends nothing is closed (1000) 10 s after the handshake.",
         [lab(connect("a"), "open"), wait_close("a", timeout=15)], slow=True,
         checks=[{"check": "since_step", "step": "open", "c": "a", "event": ["close", 0], "min": 9.5, "max": 10.8}])

scenario("first_not_auth", "A first message that is valid JSON but not auth: closed (1000), nothing sent.",
         [connect("a"), send("a", {"t": "move", "x": 0.5, "y": 0.5}), wait_close("a")])

scenario("first_not_json", "A first message that is not JSON: closed (1000).",
         [connect("a"), raw("a", "hello"), wait_close("a")])

scenario("first_not_object", "BUG: a first message that is JSON but not an object ([1], \"auth\", 5, null) "
         "raises AttributeError in the handler: close 1011 (internal error) instead of a normal close.",
         [connect("a"), raw("a", "[1]"), wait_close("a"), connect("b"), raw("b", '"auth"'), wait_close("b"),
          connect("c"), raw("c", "null"), wait_close("c")], tags=["bug"])

scenario("first_binary_json", "Incidental: a binary first message holding auth JSON is accepted like text.",
         [connect("a"), {"do": "send", "c": "a", "binary_text": '{"t":"auth","pin":"","name":"bin"}'},
          wait_text("a", "hello"), wait_frames("a")])

scenario("first_binary_garbage", "A binary first message that is not JSON: closed (1000).",
         [connect("a"), {"do": "send", "c": "a", "binary_hex": "00ff10"}, wait_close("a")])

scenario("ping_before_auth", "BUG (phone race): the app's 2 s ping can be queued before the socket opens and "
         "OkHttp then sends it before auth. The host closes (1000) without a word; the app shows "
         "'Disconnected'.",
         [connect("a"), send("a", {"t": "ping", "ts": 1734190000000}), auth("a"), wait_close("a")],
         tags=["bug", "phone"])

scenario("origin_refused", "A handshake with an Origin header comes from a web page: 403, before any message. "
         "The app never sends one.",
         [{"do": "connect", "c": "a", "auto_ack": True, "headers": {"Origin": "http://evil.example"}},
          {"do": "connect", "c": "b", "auto_ack": True, "headers": {"Origin": "null"}}] + signin("c"))

# -------------------------------------------------------------- frame flow
scenario("hello_and_first_frames", "hello, size, first frame; then a 0.35 s pause before the second frame "
         "even when the screen changes at once (for app versions <= 0.8.0).",
         signin("a") + [ctl(ctl="paint"), wait_frames("a"), ctl(ctl="paint"), wait_frames("a")],
         tags=["phone"],
         checks=[{"check": "gap", "c": "a", "from": ["frame", 0], "to": ["frame", 1], "min": 0.33, "max": 0.6},
                 {"check": "gap", "c": "a", "from": ["frame", 1], "to": ["frame", 2], "min": 0.0, "max": 0.3}])

scenario("frames_only_on_change", "No frame while the screen is still; exactly one per change.",
         signin("a") + [sleep(1.5), ctl(ctl="paint"), wait_frames("a"), sleep(1.5), ctl(ctl="paint"),
                        wait_frames("a"), sleep(1.0)], tags=["phone"])

scenario("cfg_values", "cfg clamping: w 800 -> 800 px frames; w 100 -> 320; w 99999 -> 4096 (no downscale "
         "of 1600); q 5 -> 10 gives no new frame by itself; fps 0 -> 1 and 1000 -> 60 (frame counts under "
         "animation). Settings outlive the client: the next one gets 1600 px frames.",
         signin("a") + [
             send("a", {"t": "cfg", "fps": 30, "q": 80, "w": 800}), wait_frames("a"),
             send("a", {"t": "cfg", "w": 100}), wait_frames("a"),
             send("a", {"t": "cfg", "w": 99999}), wait_frames("a"),
             send("a", {"t": "cfg", "q": 5}), sleep(1.0), ctl(ctl="paint"), wait_frames("a"),
             send("a", {"t": "cfg", "fps": 0}), sleep(1.2), ctl(ctl="animate", on=True),
             lab(sleep(3.0), "slow"), lab(ctl(ctl="animate", on=False), "slow_end"), sleep(1.2),
             send("a", {"t": "cfg", "fps": 1000}), sleep(0.2), ctl(ctl="animate", on=True),
             lab(sleep(1.0), "fast"), lab(ctl(ctl="animate", on=False), "fast_end"), sleep(0.5),
             {"do": "close", "c": "a"}] + signin("b"),
         frames="presence", gens=False,
         checks=[{"check": "count", "c": "a", "kind": "frame", "from_step": "slow", "to_step": "slow_end",
                  "min": 2, "max": 4},
                 {"check": "count", "c": "a", "kind": "frame", "from_step": "fast", "to_step": "fast_end",
                  "min": 25, "max": 62}])

scenario("cfg_bad_values", "cfg is applied field by field (fps, q, w) and stops at the first bad one: "
         "w after a bad fps or q is not applied. Strings that int()/float() accept work; true is 1.",
         signin("a") + [
             send("a", {"t": "cfg", "fps": "abc", "w": 640}), sleep(0.6),
             send("a", {"t": "cfg", "w": "640"}), wait_frames("a"),
             send("a", {"t": "cfg", "q": "x", "w": 800}), sleep(0.6),
             send("a", {"t": "cfg", "w": 640.9}), sleep(0.6),
             send("a", {"t": "cfg", "w": None}), sleep(0.6),
             send("a", {"t": "cfg", "w": True}), wait_frames("a"),
             raw("a", '{"t":"cfg","fps":NaN,"w":NaN}'), sleep(0.6),
             send("a", {"t": "cfg", "w": 1280}), wait_frames("a"), sleep(0.5)])

# -------------------------------------------------------------------- input
scenario("move_and_buttons", "move maps 0..1 to 0..w-1 / 0..h-1 with clamping; btn moves first when x,y "
         "are given; b defaults to 1 and d to true.",
         signin("a") + inputs("a", [
             {"t": "move", "x": 0.5, "y": 0.5}, {"t": "move", "x": -1, "y": 2},
             {"t": "move", "x": "0.25", "y": 0.75}, {"t": "move", "x": 0.3},
             {"t": "btn", "b": 1, "d": True, "x": 0.1, "y": 0.2}, {"t": "btn", "b": 1, "d": False},
             {"t": "btn", "b": 3, "d": True, "x": 1, "y": 1}, {"t": "btn", "b": 3, "d": False, "x": 1, "y": 1},
             {"t": "btn", "b": 2, "d": True}, {"t": "btn", "b": 2, "d": False}, {"t": "btn"},
             {"t": "btn", "d": False}]), frames="presence", tags=["phone"])

scenario("click_n", "click: optional move, then n press/release pairs; n clamped to 1..3 after int().",
         signin("a") + inputs("a", [
             {"t": "click", "b": 1, "x": 0.5, "y": 0.5}, {"t": "click", "b": 1, "x": 0.5, "y": 0.5, "n": 2},
             {"t": "click", "b": 3, "x": 0.2, "y": 0.2, "n": 3}, {"t": "click", "n": 0},
             {"t": "click", "n": -4}, {"t": "click", "n": 10}, {"t": "click", "n": 2.9},
             {"t": "click", "n": "2"}, {"t": "click", "b": 2}]), frames="presence", tags=["phone"])

scenario("btn_bad_values", "Partial effects: btn with a bad b still moves; bad x moves nothing and presses "
         "nothing; d='false' presses (bool of a non-empty string); b=7 reaches the backend and is held.",
         signin("a") + inputs("a", [
             {"t": "btn", "b": "x", "d": True, "x": 0.5, "y": 0.5}, {"t": "btn", "b": 1, "d": True, "x": "abc",
                                                                     "y": 0.5},
             {"t": "btn", "b": 1, "d": "false"}, {"t": "btn", "b": 7, "d": True},
             {"t": "click", "b": 1, "x": 0.6, "y": 0.6, "n": "x"}])
         + [mark("close", unordered=True), {"do": "close", "c": "a"}, SETTLE], frames="presence", tags=["bug"])

scenario("scroll_values", "scroll(int(dx), int(dy)), one backend call, even for 0,0.",
         signin("a") + inputs("a", [
             {"t": "scroll", "dx": 0, "dy": 1}, {"t": "scroll", "dx": -2, "dy": 0}, {"t": "scroll"},
             {"t": "scroll", "dy": 1.7}, {"t": "scroll", "dy": "3"}, {"t": "scroll", "dy": "1.5"},
             {"t": "scroll", "dy": True}, {"t": "scroll", "dy": None}, {"t": "scroll", "dy": 10 ** 12}]),
         tags=["phone"])

scenario("key_with_and_without_d", "key without d: press and release; with d: that edge only (held keys are "
         "tracked); empty or missing k: nothing; any other name is passed to the backend as is.",
         signin("a") + inputs("a", [
             {"t": "key", "k": "Return"}, {"t": "key", "k": "a"}, {"t": "key", "k": "Control_L", "d": True},
             {"t": "key", "k": "c"}, {"t": "key", "k": "Control_L", "d": False}, {"t": "key", "k": ""},
             {"t": "key"}, {"t": "key", "k": 5}, {"t": "key", "k": "No_Such_Key"}, {"t": "key", "k": "é"},
             {"t": "key", "k": "Shift_L", "d": 0}, {"t": "key", "k": "Alt_L", "d": None},
             {"t": "key", "k": "XF86AudioRaiseVolume"}, {"t": "key", "k": "F12"}]), tags=["phone"])

scenario("key_d_string", "BUG: d='false' is a press (bool of a non-empty string); the key stays held until "
         "the client leaves.",
         signin("a") + inputs("a", [{"t": "key", "k": "Shift_L", "d": "false"}])
         + [mark("close", unordered=True), {"do": "close", "c": "a"}, SETTLE], tags=["bug"])

scenario("text_unicode", "text goes to the backend unchanged: accents, emoji, newline, tab; empty: nothing; "
         "a number is str()-ed.",
         signin("a") + inputs("a", [
             {"t": "text", "s": "héllo wörld ñ"}, {"t": "text", "s": "\U0001F600 ok"},
             {"t": "text", "s": "line1\nline2"}, {"t": "text", "s": "a\tb"}, {"t": "text", "s": ""},
             {"t": "text"}, {"t": "text", "s": 123}, {"t": "text", "s": "x" * 2000}]), tags=["phone"])

scenario("text_null", "BUG: text with s=null types the four letters 'None'.",
         signin("a") + inputs("a", [{"t": "text", "s": None}]), tags=["bug"])

scenario("clip_to_pc", "clip puts text on the PC clipboard; empty: nothing.",
         signin("a") + inputs("a", [
             {"t": "clip", "s": "copied text"}, {"t": "clip", "s": ""},
             {"t": "clip", "s": "café \U0001F600\nsecond line\ttab"}, {"t": "clip", "s": 5}]),
         tags=["phone"])

scenario("clip_null", "BUG: clip with s=null puts 'None' on the PC clipboard.",
         signin("a") + inputs("a", [{"t": "clip", "s": None}]), tags=["bug"])

scenario("clip_from_pc", "A PC clipboard change goes to every signed-in client as clip; with no client it "
         "is dropped, not kept for the next one.",
         [ctl(ctl="clipboard", text="before anyone")] + signin("a") + signin("b")
         + [ctl(ctl="clipboard", text="from pc ñ \U0001F600\nline 2"), wait_text("a", "clip"),
            wait_text("b", "clip"), sleep(0.3)], tags=["phone"])

scenario("ping_pong", "ping is answered with pong echoing ts as given (any JSON value, null if missing).",
         signin("a") + [send("a", {"t": "ping", "ts": 1734190000000}), wait_text("a", "pong"),
                        send("a", {"t": "ping"}), wait_text("a", "pong"),
                        send("a", {"t": "ping", "ts": "abc"}), wait_text("a", "pong"),
                        send("a", {"t": "ping", "ts": 1.5}), wait_text("a", "pong"),
                        send("a", {"t": "ping", "ts": {"a": [1, 2]}}), wait_text("a", "pong")],
         tags=["phone"])

scenario("bad_messages_after_auth", "After sign-in, unknown types, non-objects, non-JSON and binary are "
         "ignored; the connection stays up (a ping still gets its pong).",
         signin("a") + [send("a", {"t": "nope", "x": 1}), send("a", {"x": 1}), raw("a", "[1,2]"),
                        raw("a", '"str"'), raw("a", "42"), raw("a", "null"), raw("a", "{"),
                        {"do": "send", "c": "a", "binary_hex": "0001020304"},
                        send("a", {"t": "auth", "pin": "x"}), SETTLE,
                        send("a", {"t": "ping", "ts": 7}), wait_text("a", "pong")])

scenario("nan_coordinates", "BUG: x=NaN passes clamping and reaches the backend as NaN; Infinity clamps.",
         signin("a") + inputs("a", ['{"t":"move","x":NaN,"y":0.5}', '{"t":"move","x":Infinity,"y":-Infinity}',
                                    '{"t":"click","b":1,"x":0.5,"y":NaN}']),
         frames="presence", tags=["bug"])

scenario("message_exactly_1mib", "A 1 MiB (1048576-byte) text message is accepted.",
         signin("a") + [{"do": "send", "c": "a", "fill": {"prefix": '{"t":"clip","s":"', "suffix": '"}',
                                                          "total_bytes": 1 << 20}}, SETTLE,
                        send("a", {"t": "ping", "ts": 1}), wait_text("a", "pong")])

scenario("message_over_1mib", "One byte more closes the connection (1009); held keys are released. "
         "The app sends a phone clipboard this big as one clip message.",
         signin("a") + inputs("a", [{"t": "key", "k": "Shift_L", "d": True}])
         + [mark("too big", unordered=True),
            {"do": "send", "c": "a", "fill": {"prefix": '{"t":"clip","s":"', "suffix": '"}',
                                              "total_bytes": (1 << 20) + 1}},
            wait_close("a"), SETTLE], tags=["phone"])

# ------------------------------------------------------------ several clients
scenario("two_clients", "Two clients share one capture and one set of settings: both get every frame; b's "
         "cfg changes a's frames too; a leaving doesn't stop b; release_all only when the last one leaves; "
         "settings outlive both.",
         signin("a") + signin("b") + [
             ctl(ctl="paint"), wait_frames("a"), wait_frames("b"),
             send("b", {"t": "cfg", "w": 640}), wait_frames("a"), wait_frames("b"),
             {"do": "close", "c": "a"}, SETTLE, ctl(ctl="paint"), wait_frames("b"),
             {"do": "close", "c": "b"}, SETTLE] + signin("c"), tags=["phone"])

scenario("slow_client", "A client that never acks gets 2 frames, then the host waits 3 s per frame; "
         "after each wait it sends the frame it picked BEFORE waiting (stale, BUG) and then a fresh one.",
         signin("a", auto_ack=False) + [send("a", {"t": "cfg", "fps": 5}), ctl(ctl="animate", on=True),
                                        sleep(8.0), lab(ctl(ctl="animate", on=False), "end")],
         gens=False,
         checks=[{"check": "count", "c": "a", "kind": "frame", "from_step": 0, "to_step": "end", "min": 6, "max": 6},
                 {"check": "gap", "c": "a", "from": ["frame", 1], "to": ["frame", 2], "min": 2.9, "max": 3.4},
                 {"check": "gap", "c": "a", "from": ["frame", 2], "to": ["frame", 3], "min": 0.0, "max": 0.25},
                 {"check": "gen_delta", "c": "a", "a": 1, "b": 2, "min": 0, "max": 3},
                 {"check": "gen_delta", "c": "a", "a": 2, "b": 3, "min": 10, "max": 20}],
         tags=["bug"])

scenario("slow_and_fast_clients", "A slow client does not slow down a fast one.",
         signin("slow", auto_ack=False) + signin("fast") + [
             send("fast", {"t": "cfg", "fps": 10}), ctl(ctl="animate", on=True), lab(sleep(2.5), "run"),
             lab(ctl(ctl="animate", on=False), "end")],
         frames="presence", gens=False,
         checks=[{"check": "count", "c": "fast", "kind": "frame", "from_step": "run", "to_step": "end",
                  "min": 18, "max": 27},
                 {"check": "count", "c": "slow", "kind": "frame", "from_step": "run", "to_step": "end",
                  "min": 0, "max": 2}])

# ---------------------------------------------------------------- disconnect
HOLD = [{"t": "key", "k": "Control_L", "d": True}, {"t": "key", "k": "Shift_L", "d": True},
        {"t": "btn", "b": 1, "d": True, "x": 0.5, "y": 0.5}, {"t": "btn", "b": 3, "d": True}]

scenario("vanish_with_held", "TCP reset with keys and buttons held: the host releases that client's held "
         "buttons and keys, then release_all (last client).",
         signin("a") + inputs("a", HOLD) + [mark("drop", unordered=True), {"do": "drop", "c": "a"}, SETTLE],
         frames="presence", tags=["phone"])

scenario("clean_close_with_held", "Same as vanish_with_held with a clean close (1000 'bye', as the app's "
         "Disconnect does), while another client stays: held releases but no release_all until b leaves.",
         signin("a") + signin("b") + inputs("a", HOLD)
         + [mark("close a", unordered=True), {"do": "close", "c": "a", "code": 1000, "reason": "bye"}, SETTLE,
            mark("close b"), {"do": "close", "c": "b", "code": 1000, "reason": "bye"}, SETTLE],
         frames="presence", tags=["phone"])

scenario("silent_client_held", "A client that goes silent (no FIN, no RST, no pongs: a phone leaving Wi-Fi) "
         "keeps its keys held until the keepalive gives up, 40 to 50 s later (BUG).",
         signin("a") + inputs("a", HOLD[:2]) + [
             mark("silent", unordered=True), {"do": "silence", "c": "a"},
             lab({"do": "wait_backend", "match": {"call": "release_all"}, "timeout": 60}, "wait")],
         slow=True, frames="presence", tags=["bug"],
         checks=[{"check": "step_duration", "step": "wait", "min": 36.0, "max": 53.0}])

scenario("shutdown_sigint", "Ctrl+C (SIGINT) with a client holding a key: the client is closed, the key "
         "released, the backend stopped, exit status 0.",
         signin("a") + inputs("a", [{"t": "key", "k": "Shift_L", "d": True}])
         + [mark("sigint", unordered=True), {"do": "sigint"}, wait_close("a", timeout=8),
            {"do": "wait_exit", "timeout": 8}], tags=["phone"])

scenario("shutdown_sigterm", "BUG: SIGTERM (systemctl --user stop, logout) kills the Python host at once: no "
         "close frame, held keys are not released, the backend is not stopped; exit status -15.",
         signin("a") + inputs("a", [{"t": "key", "k": "Shift_L", "d": True}])
         + [{"do": "signal", "sig": "TERM"}, wait_close("a", timeout=8), {"do": "wait_exit", "timeout": 8}],
         tags=["bug"])

# ------------------------------------------------------------------ capture
scenario("capture_dies_while_connected", "BUG: the capture dies (as after a suspend): connected clients get "
         "no message and no frames, the picture freezes, input still goes to the dead backend, nothing "
         "restarts it while they stay.",
         signin("a") + [ctl(ctl="die"), ctl(ctl="paint"), sleep(1.5),
                        send("a", {"t": "key", "k": "a"}), SETTLE,
                        send("a", {"t": "ping", "ts": 1}), wait_text("a", "pong"), sleep(1.0)],
         tags=["bug", "phone"])

scenario("capture_dies_new_client", "After the capture died, the next sign-in restarts it (stop, start) and "
         "frames resume for everyone, the old client too.",
         signin("a") + [ctl(ctl="die"), ctl(ctl="paint"), sleep(1.0)] + signin("b")
         + [wait_frames("a"), sleep(0.5)], tags=["phone"])

scenario("capture_restart_fails", "If restarting the capture fails, that sign-in gets "
         "'screen capture failed: <reason>' and a normal close; the next one tries again.",
         signin("a") + [ctl(ctl="die"), ctl(ctl="fail_start", on=True), connect("b"), auth("b"),
                        wait_close("b"), ctl(ctl="fail_start", on=False)] + signin("c")
         + [wait_frames("a"), sleep(0.5)], tags=["phone"])

scenario("screen_resize", "A screen size change: size (capture size) is sent before the next frame; "
         "pointer mapping and hello follow the new size.",
         signin("a") + [ctl(ctl="resize", w=1920, h=1200), wait_text("a", "size"), wait_frames("a")]
         + inputs("a", [{"t": "move", "x": 1, "y": 1}])
         + [ctl(ctl="resize", w=1000, h=800), wait_text("a", "size"), wait_frames("a")] + signin("b"),
         frames="presence", tags=["phone"])


# ---------------------------------------------------------------- command line
def cli(name, note, runs, **kw):
    S.append(dict(name=name, note=note, kind="cli", runs=runs, **kw))


cli("cli_version", "--version prints the version alone and exits 0.", [{"args": ["--version"]}])

cli("cli_bad_pin", "A PIN shorter than 4 digits or not all digits: message on stderr, exit 2.",
    [{"args": ["--pin", "12"], "stderr_has": ["PIN must be at least 4 digits"]},
     {"args": ["--pin", "12ab"], "stderr_has": ["PIN must be at least 4 digits"]}])

cli("cli_show_pin", "--show-pin creates a 6-digit PIN in config.json (0600) on first use and prints it; "
    "with --pin it prints that instead and saves nothing new.",
    [{"args": ["--show-pin"]}, {"args": ["--show-pin"]}, {"args": ["--show-pin", "--pin", "4321"]}])

cli("cli_new_pin", "--new-pin replaces the saved PIN and prints 'New PIN: <pin>'; other keys stay.",
    [{"args": ["--new-pin"]}, {"args": ["--show-pin"]}],
    config={"pin": "111111", "portal_restore_token": "tok"})

scenario("cli_require_pin_config", "--require-pin uses the PIN saved in config.json (a JSON number works).",
         [connect("a"), auth("a", "4321"), wait_text("a", "hello"), wait_frames("a"),
          connect("b"), auth("b", "1234"), wait_close("b")],
         args=["--require-pin"], config={"pin": 4321}, banner=True)

scenario("cli_require_pin_env", "SEBVIEWER_REQUIRE_PIN=1 does the same as --require-pin.",
         [connect("a"), auth("a", "4321"), wait_text("a", "hello"), wait_frames("a")],
         env={"SEBVIEWER_REQUIRE_PIN": "1"}, config={"pin": "4321"}, banner=True)

SCENARIOS = S

# ------------------------------------------------ where the Rust host differs
# These are recorded from the Rust host into recordings/rust and replace the recordings of the same
# name when it is tested. README.md lists the reasons.
S = []
_python = {s["name"]: s for s in SCENARIOS}


def fixed(name, note, **changes):
    """The same scenario with another expected answer."""
    S.append(dict({k: v for k, v in _python[name].items() if k != "tags"}, note=note, **changes))


fixed("auth_pin_nonascii", "A PIN with other characters is a wrong PIN like any other.")
fixed("first_not_object", "A first message that is no sign-in: a normal close, not an internal error.")
fixed("ping_before_auth", "Pings (and acks) before auth are skipped, so the app's early ping does no harm.",
      steps=[connect("a"), send("a", {"t": "ping", "ts": 1734190000000}), auth("a"), wait_text("a", "hello"),
             wait_frames("a")])
fixed("text_null", "null is no text: nothing is typed (Python typed 'None').")
fixed("clip_null", "null is no text: the clipboard stays as it is (Python set it to 'None').")
fixed("nan_coordinates", "NaN is not JSON: the message is ignored.")
fixed("scroll_values", "Like Python, but at most 50 steps at once.")
fixed("slow_client", "A client that never acks gets 2 frames every 3 s, and they show the screen as it is then.",
      checks=[c for c in _python["slow_client"]["checks"] if c["check"] != "gen_delta"]
      + [{"check": "gen_delta", "c": "a", "a": 1, "b": 2, "min": 10, "max": 20},
         {"check": "gen_delta", "c": "a", "a": 2, "b": 3, "min": 0, "max": 3}])
fixed("shutdown_sigterm", "SIGTERM ends the host like Ctrl+C: keys released, close 1001, exit status 0.")
fixed("capture_dies_while_connected", "The capture dies while a client is connected: it is restarted by itself.",
      steps=signin("a") + [ctl(ctl="die"), ctl(ctl="paint"), send("a", {"t": "key", "k": "a"}), SETTLE,
                           send("a", {"t": "ping", "ts": 1}), wait_text("a", "pong"), wait_frames("a"),
                           sleep(0.5)])
scenario("capture_restart_retried", "If that restart fails, it is tried again a little later.",
         signin("a") + [ctl(ctl="die"), ctl(ctl="paint"), ctl(ctl="fail_start", on=True), sleep(2.5),
                        ctl(ctl="fail_start", on=False), wait_frames("a", timeout=10), sleep(0.5)])
scenario("text_while_shift_held", "A Bluetooth keyboard on the phone sends Shift and the finished text: Shift is let "
         "go while the text is typed.",
         signin("a") + inputs("a", [{"t": "key", "k": "Shift_L", "d": True}, {"t": "text", "s": "A!"},
                                    {"t": "key", "k": "Shift_L", "d": False}, {"t": "text", "s": "b"}]))
scenario("silent_app_releases_keys", "The app pings every 2 s. When it goes silent, its held keys are let go after "
         "about 6 s, not only when the connection is given up.",
         signin("a") + inputs("a", [{"t": "ping", "ts": 1}, {"t": "key", "k": "Shift_L", "d": True}])
         + [mark("silent", unordered=True), {"do": "silence", "c": "a"},
            lab({"do": "wait_backend", "match": {"call": "key", "name": "Shift_L", "down": False},
                 "timeout": 15}, "wait")],
         frames="presence", checks=[{"check": "step_duration", "step": "wait", "min": 5.0, "max": 8.5}])

RUST = S

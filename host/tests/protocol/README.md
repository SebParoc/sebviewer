# Protocol recordings

These pin down how the host answers the phone app, so that another host (the Rust one) can be
shown to answer the same way. Each file in `recordings/` is one scenario: what a client sent, what
the host answered, which calls reached the capture/input backend, and how the connection ended.
They were recorded from the Python host with a fake backend, and are replayed against any host that
implements the same fake backend (below). `PROTOCOL.md` at the repository root explains the
protocol itself; this file explains the harness.

| File | What |
| --- | --- |
| `harness.py` | records scenarios and replays recordings (Python 3.10+, `websockets` >= 13; Pillow optional, used to read the frame marker) |
| `scenarios.py` | the scenarios `record` runs; the recordings are self-contained, `replay` does not read this |
| `fake_backend.py` | the fake backend for the Python host |
| `launch_python_host.py` | runs the Python host with the fake backend, without changing the host's code |
| `recordings/*.json` | one recording per scenario |

```bash
PY=/path/to/venv/bin/python            # needs websockets (and Pillow for the frame marker)
$PY harness.py replay --out RUNDIR                                   # every recording, Python host
$PY harness.py replay --set rust --host target/fake/release/s-viewer-host --out RUNDIR   # the Rust host
$PY harness.py replay --skip-slow auth_pin_wrong two_clients          # a few, without the slow ones
$PY harness.py record --out RUNDIR [NAME...]                          # (re)record from scenarios.py
$PY harness.py record --set rust --host ... [NAME...]                  # the Rust host's own recordings
$PY harness.py show NAME                                               # what a recording expects
```

The Rust host has the fake backend only with `cargo build --release --features fake --target-dir target/fake`.
Eight scenarios run at a time (`-j`), about a minute for all of them. Recordings say `test-pc` where
the name of the PC was.

## Where the Rust host differs on purpose

`--set rust` uses `recordings/rust/NAME.json` instead of the Python one of the same name:

| Recording | Rust host | Why |
| --- | --- | --- |
| `ping_before_auth` | pings and acks before `auth` are skipped | the app's 2 s ping can overtake its `auth`; the phone then showed "Disconnected" |
| `capture_dies_while_connected`, `capture_restart_retried` | the capture restarts by itself, again and again if it must | the phone kept a frozen picture until someone signed in anew |
| `slow_client` | the picture is chosen after the wait for an ack | it was up to 3 s old |
| `silent_app_releases_keys` | held keys are let go 6 s after the app's last word | they stayed down for up to 50 s |
| `text_while_shift_held` | Shift is let go while a text is typed | GNOME typed "a1" for "A!" from a Bluetooth keyboard |
| `shutdown_sigterm` | like Ctrl+C | logout left keys down and the phone without a goodbye |
| `scroll_values` | at most 50 steps at once | 100,000 steps froze the desktop for 0.7 s |
| `text_null`, `clip_null` | ignored | typed "None" |
| `nan_coordinates` | ignored | not JSON |
| `auth_pin_nonascii`, `first_not_object` | "wrong PIN", and a normal close | internal error |

Each scenario starts a fresh host on 127.0.0.1, a port of its own from 17800 on (`--port-base`, `--ports`),
with a private `XDG_CONFIG_HOME` under RUNDIR/NAME, and leaves there `cmd.txt`, `stdout.txt`,
`stderr.txt`, `calls.jsonl` (the backend log) and `config/`. `replay` prints `PASS`/`FAIL` per
recording with a diff, and exits 1 if anything failed. Scenarios marked `slow` (lockout 31 s, auth
timeout 10 s, silent client 40 s) are left out by `--skip-slow`.

Recordings tagged `bug` record behaviour of the Python host that `PROTOCOL.md` calls a bug. A new
host that fixes it will fail that recording on purpose: leave it out with `--skip NAME` and say so.

## The fake backend: what a host must implement

A host under test takes the hidden option **`--backend fake`** and then behaves exactly as with a real
backend, except that the screen and the input sink are this fake. Nothing else changes: same
options, same banner, same protocol. The harness always runs

    HOST --backend fake --bind 127.0.0.1 --port PORT --no-discovery [scenario options]

with these environment variables:

| Variable | Meaning |
| --- | --- |
| `S_VIEWER_FAKE_LOG` | path of the call log to append to (JSON lines, below). Required with `--backend fake`. |
| `S_VIEWER_FAKE_CTL` | path of a FIFO the harness has created; the fake reads control commands from it. Open it read-write (`O_RDWR`), so opening never blocks and the fake never sees end-of-file. |
| `XDG_CONFIG_HOME` | a private directory: the host must take `config.json` from `$XDG_CONFIG_HOME/s-viewer/` |

The Python host is from when this was called SebViewer: for it the harness uses the old folder and the old names
(`SEBVIEWER_…`), and reads its banner with the new one.

The Python host's `--backend` choices do not include `fake`; `launch_python_host.py` takes it out of
the command line and replaces `sebviewer_host.backends.create_backend`. A host started with
`--backend fake` must not touch any display, D-Bus or PipeWire.

### Lifecycle

The fake starts **dead** and comes alive in `start()`. The host calls `start()` at launch (the Python
host does so for every backend but x11), and on each sign-in while the backend is not alive it calls
`stop()` and then `start()` (that is what the recordings show; a host must do the same calls in the
same order). On SIGINT the host stops the backend once (`stop`).

### The screen

- Size 1600×1000 at start (so the default 1280 max width downscales it), changed only by `resize`.
- Background RGB (32, 64, 96).
- A generation counter `gen` (0–255, starts at 0) drawn as 8 cells in the top-left corner: cell `i`
  (0–7) covers x = 100·i … 100·i+99, y = 0 … 99, white (255,255,255) if bit `7-i` of `gen` is set,
  black (0,0,0) otherwise. The harness reads it back from the JPEG at the cell centres, scaled by
  frame width / capture width, threshold 128 on luma.
- The pointer: a 10×10 red (255,0,0) square whose top-left corner is the last `pointer_move` position
  (truncated to int, clamped into the screen); not drawn while a coordinate is not finite. Start (0,0).
- `grab()` returns nothing while the fake is dead. While `animate` is on, every grab first adds 1 to
  `gen` (mod 256), so every capture tick is a new picture. Otherwise the picture changes only on
  `paint`, `resize`, `revive` and pointer moves.

### The call log

One JSON object per line, UTF-8, appended and flushed at the time of the call (from whichever thread
makes it). Every line has `ts` (seconds since the fake was created, for people; never compared).
Non-finite floats are written as the strings `"NaN"`, `"Infinity"`, `"-Infinity"`.

| Backend call | Line |
| --- | --- |
| `start()` | `{"call":"start"}` (logged before a simulated failure) |
| `stop()` | `{"call":"stop"}` |
| `pointer_move(x, y)` | `{"call":"pointer_move","x":799.5,"y":499.5}` (capture pixels, floats) |
| `pointer_button(b, down)` | `{"call":"pointer_button","b":1,"down":true}` (any int b, as the host passes it) |
| `scroll(dx, dy)` | `{"call":"scroll","dx":0,"dy":1}` |
| `key(name, down)` | `{"call":"key","name":"Return","down":true}` (the name exactly as the host passes it) |
| `type_text(s)` | `{"call":"type_text","text":"héllo"}` |
| `set_clipboard(s)` | `{"call":"set_clipboard","text":"..."}` |
| `release_all()` | `{"call":"release_all"}` |
| a control command | the command itself, e.g. `{"ctl":"paint","id":3}`: its acknowledgement |

Screen grabs are not logged.

### Control commands

One JSON object per line on the FIFO. Each carries an `id` from the harness. The fake applies the
command, then writes the command object itself (with `id`) to the call log; the harness waits for that
line before it goes on, so the log shows where each command fell among the host's calls.

| Command | Effect |
| --- | --- |
| `{"ctl":"paint"}` | `gen += 1`: one new picture |
| `{"ctl":"animate","on":true}` | while on, every grab is a new picture (see above) |
| `{"ctl":"die"}` | the capture dies, as after a suspend: `alive` false, grabs return nothing. Input calls still go to the fake and are logged. |
| `{"ctl":"revive"}` | alive again without a restart (not used by the recordings yet) |
| `{"ctl":"fail_start","on":true}` | while on, `start()` logs `start` then fails with the message `fake capture refused to start` |
| `{"ctl":"resize","w":1920,"h":1200}` | the screen becomes w×h; the next grab has the new size |
| `{"ctl":"clipboard","text":"..."}` | the PC clipboard changed: log the command, then hand `text` to the host's clipboard callback (the Python host's `on_clipboard`), from the fake's own thread |
| `{"ctl":"mark","label":"...","unordered":true}` | nothing; only logged. A marker for the comparison (below). |

## Steps

A recording's `steps` are run in order by the harness. Clients are named (`"c": "a"`). Every client
connects to `ws://127.0.0.1:PORT/` like the app does (User-Agent `okhttp/4.12.0`, offers
permessage-deflate, no Origin header) and, unless `auto_ack` is false, sends `{"t":"ack"}` for every
binary frame as soon as it arrives, like the app.

| Step | Does |
| --- | --- |
| `connect` | open a WebSocket (`auto_ack`, default true) |
| `send` | send `json` (compact, UTF-8 unescaped, as org.json does), `text` (exactly), `fill` (a text of exactly `total_bytes` UTF-8 bytes: prefix + `x`… + suffix), `binary_hex` or `binary_text` (a binary frame) |
| `ack` | send `n` acks |
| `wait` | wait (`timeout` s) until the client has received, after the previous wait: a text with `"t"` = `t` (`until: text`), `n` frames (`until: frames`), or the end of the connection (`until: close`). The result (ok / timed out) is part of the recording. |
| `wait_backend` | wait until a call log line has all the key/values of `match` |
| `settle` | wait until the call log has not grown for 0.3 s (at most 5 s) |
| `ctl` | send a control command and wait for its acknowledgement |
| `sleep` | `s` seconds |
| `drop` | reset the TCP connection (SO_LINGER 0, close): no close frame, as a phone that vanishes |
| `silence` | stop reading and writing, leave the TCP connection open (no pongs): a phone gone out of range |
| `close` | a clean close with `code` and `reason` |
| `sigint`, `signal`, `wait_exit` | SIGINT, or the signal `sig` (e.g. `TERM`), to the host; wait for it to exit |

After the steps the harness closes the clients still open (1000, "bye"), waits for the call log to
settle and sends SIGINT. Steps may carry an `id`, so that checks can name them.

`kind: "cli"` recordings run the host command once per entry of `runs` (with `--backend fake` and
the given `args`, in one private config directory, `config` written first if given) and record the exit
status, stdout, whether stderr contains the given texts, and `config.json` afterwards with its mode.

## What is compared

`replay` turns the recording and the new run into the same canonical lines and diffs them:

- **Text messages**: parsed as JSON and compared as values: key order and white space are ignored
  (the app parses with org.json), strings exactly, numbers by value after rounding floats to 3
  decimals, and `true`/`1`/`1.0`/`null` all differ. The local host name and the host's version
  (from `HOST --backend fake --version`) are replaced by `<<HOSTNAME>>` and `<<VERSION>>` on both
  sides. Text that is not JSON is compared exactly. The raw text is kept in the recording.
- **Frames**: one line per frame with its JPEG dimensions and the generation marker, in order with
  the text messages. Scenarios with `"frames": "presence"` (where pointer moves or animation make the
  count depend on timing) collapse each run of identical frame lines into one; `"gens": false` leaves
  the marker out. Frame counts that matter are checked by `checks` instead.
- **End of the connection**: close code exactly; the reason only for codes 1000 and 1001 (other
  reasons are library texts); `code=None` means the TCP connection ended without a close frame.
- **Backend calls**: the call log without `ts`, in order, exactly, with floats rounded to 3 decimals
  (1/1000 pixel), except that (a) a run of consecutive `pointer_move` calls compares by its last one,
  as a host may drop stale moves when input arrives faster than it applies it, and (b) right after a
  `mark` with `unordered: true`, the run of releases (`pointer_button`/`key` with `down: false`) is
  compared in any order: the order in which held keys and buttons are let go on a disconnect is not
  defined. `release_all` is not part of that run.
- **Waits**: each wait's result (reached or timed out).
- **Banner** (scenarios with `"banner": true`): stdout up to the last `=====` line, with the lines
  listing this machine's addresses (and Tailscale) replaced by `<<ADDRESSES>>`.
- **The host**: started and listening, and its exit status after SIGINT.
- **`checks`**: timing and counts, measured on each run, never compared with the recorded times:
  `gap` (between two events, by kind and index, e.g. `["frame", 1]`, `["text:hello", 0]`, `["open", 0]`),
  `since_step` (event time after a step began), `step_duration`, `count` (events of a kind between two
  steps), `gen_delta` (marker difference between two frames). Each has `min`/`max` bounds wide enough for
  a loaded machine (`slot build` runs at nice 19).

Recorded times (`t`, seconds since the scenario started) are in the files for people reading them.

## Not recorded

- mDNS: announcing needs a real network (`--no-discovery` is mandatory here). `PROTOCOL.md` describes it
  from the code.
- `--install-service`, `--uninstall-service`, `--reset-permissions`: they write outside the config
  directory or need a portal.
- The real backends: key names to keysyms, evdev button codes, scroll axes, clipboard echo suppression.
  Those need `night screen` and a real compositor.

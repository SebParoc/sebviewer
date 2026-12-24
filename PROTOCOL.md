# S-viewer host protocol

The app has two kinds of connections: one for the PC's screen (sections 1 to 12), and one for its
terminals, which is [the last section here](#the-terminal-since-011).

What follows describes the screen's as the Python host 0.1.0 speaks it, with the names of then: up to
0.10 S-viewer was called SebViewer. Since 0.11 the program is `s-viewer-host`, its settings are in
`~/.config/s-viewer`, and its environment variables begin with `S_VIEWER_`. The announcement on the
network is still `_sebviewer._tcp`, which the apps out there look for.

The Rust host in `host/src/` speaks the same protocol. Where it differs on purpose, and why, is in
[host/tests/protocol/README.md](host/tests/protocol/README.md#where-the-rust-host-differs-on-purpose).

Since 0.10 the Rust host fits the pictures to the link (`host/src/link.rs`):

- `cfg` is the most it sends. When acks show that the link is slower, pictures have a lower quality
  or fewer pixels while the screen changes, and one better picture follows 1.2 s after the last change.
- `auth` may have `"any_size": true`: this app keeps the user's zoom when a picture has another size
  than the one before (same proportions, rounded to whole pixels). Without it the width changes
  rarely: down once after 3 s of a link that is too slow, up at most every 20 s.
- With a long round trip, up to 6 pictures are under way instead of 2.
- A client that has acked before is waited for (up to 20 s) instead of getting more pictures after
  3 s; one that never acks still gets two every 3 s.

This pins down what the Python host in `host/sebviewer_host/` does on the wire, on the command line and
on the LAN, so that another host (the Rust `s-viewer-host`) can be proven to answer the released phone
app the same way. Everything here was read from the code at commit `a94b400` and, where a recording is
named, observed by replaying it against the Python host with the fake backend (see
[Recordings](#recordings-and-how-to-replay)).

Marks used on every rule:

- **[phone]**: the released app (`android/`, OkHttp 4.12.0, org.json) depends on it. The text says what
  breaks if a host does it differently.
- **[incidental]**: the Python host does it, the app does not look. A new host may differ; the recordings
  still show the old behaviour so any difference is a decision, not an accident.
- **BUG**: the old host's behaviour is wrong. It is recorded so the difference is visible, not as a
  requirement. What the phone (or a hostile client) sees is given.

File references are `path:line` from the repo root. Short names: `server.py` =
`host/sebviewer_host/server.py`, `main.py`, `config.py`, `discovery.py`, `keys.py` likewise under
`host/sebviewer_host/`; `wayland.py`, `mutter.py`, `x11.py` under `host/sebviewer_host/backends/`;
`RemoteClient.kt`, `RemoteActivity.kt`, `RemoteScreenView.kt`, `KeyboardInputView.kt`, `Keys.kt`,
`HostDiscovery.kt`, `ConnectActivity.kt` under `android/app/src/main/java/com/sebparoc/sebviewer/`.

---

## 1. Transport

| Rule | Mark | Source |
|---|---|---|
| Plain WebSocket (RFC 6455) over TCP, no TLS. The phone dials `ws://HOST:PORT/` (IPv6 literals bracketed). | [phone] | `RemoteClient.kt:48` |
| Default port 7788 (`--port`, env `SEBVIEWER_PORT`). The phone's default is also 7788. | [phone] the app pre-fills 7788 | `main.py:27`, `RemoteActivity.kt:45`, `ConnectActivity.kt:170` |
| Listen address `--bind`, default `0.0.0.0` (IPv4 only, all interfaces). | [incidental] | `main.py:28`, `server.py:107` |
| The request path and query are ignored: any path upgrades. | [incidental] (the phone always uses `/`) | `server.py:107` (no `process_request`) |
| The `Origin` header is not checked: a request with `Origin: http://evil.example` upgrades (probe below). **BUG (security)**: a web page open in a browser on the PC or LAN can connect and, with no PIN (the default), control the PC. OkHttp sends no `Origin` header, so refusing any request that carries one keeps the phone working. | BUG | `server.py:107` |
| Handshake reply: `101 Switching Protocols`, `Upgrade: websocket`, `Connection: Upgrade`, `Sec-WebSocket-Accept`, `Server: Python/3.15 websockets/17.4`, `Date`. No `Sec-WebSocket-Extensions`. | [phone] for the RFC parts (OkHttp checks `Upgrade`, `Connection`, `Sec-WebSocket-Accept`); `Server` [incidental] | probe below |
| OkHttp 4.12 always offers `Sec-WebSocket-Extensions: permessage-deflate`; the host declines it (`compression=None`), so every frame is uncompressed. A new host may accept it (OkHttp implements it) but then must handle compressed client frames. | [incidental] | `server.py:107`; OkHttp `RealWebSocket.kt` `connect()` |
| A non-upgrade HTTP request gets `426 Upgrade Required`. | [incidental] | probe below |
| A bare TCP connect then close, with no HTTP at all, is tolerated quietly (one INFO line `connection closed`). The phone does exactly this every time it lists saved PCs: `Socket().connect(addr, 2000)` then close, to show "online". A host that crashed, logged an error per probe, or counted it as a failed sign-in would misbehave. | [phone] | `ConnectActivity.kt:140`; probe below |
| Incoming message limit `max_size = 1 MiB` (1 048 576 bytes of payload). Larger: the host fails the connection with close code **1009** and a library reason (`frame with N bytes exceeds limit of 1048576 bytes`). Exactly 1 MiB is accepted. See clipboard, section 9, for the consequence. | [incidental] limit value; see BUG in 9 | `server.py:108`; `recordings/message_over_1mib.json`, `recordings/message_exactly_1mib.json` |
| Keepalive: the host sends a WebSocket ping every 20 s and fails the connection (close **1011** `keepalive ping timeout`) if no pong arrives within 20 s. OkHttp answers pings automatically and sends its own every 20 s (`pingInterval(20, SECONDS)`), failing the socket if its previous ping got no pong. A host must answer pings (every WebSocket library does). | [phone] answering pings; [incidental] the host's own pings | `server.py:108`; `RemoteClient.kt:32-36`; websockets `asyncio/connection.py:830-850` |
| A dead peer that sends nothing (phone left the Wi-Fi) is noticed only by that keepalive: after 20 s + up to 20 s. Until then held keys and buttons stay down (section 7). | BUG (see 7) | `server.py:108`; `recordings/silent_client_held.json` |
| Server-sent text frames are JSON objects; binary frames are JPEG images. Text is always valid UTF-8. | [phone] | `server.py:229-232`, `283`; `RemoteClient.kt:57-77` |
| JSON formatting: Python `json.dumps` defaults, i.e. `{"t": "size", "w": 1600, "h": 1000}` (a space after `:` and `,`) and `ensure_ascii=True` (every non-ASCII character escaped as `\uXXXX`, astral characters as a surrogate pair `😀`). org.json parses any formatting and decodes the escapes, so compact JSON with raw UTF-8 is equally fine for the phone. | [incidental] formatting; [phone] valid JSON | `server.py:130`, `208`, `229`, `281`, `339`; `recordings/clip_from_pc.json` |
| Close: when the host ends a connection it sends a close frame **1000** with an empty reason (`await ws.close()`), except as noted (1009 too big, 1011 handler crash or keepalive). The phone ignores the code and reason: `onClosing` answers `close(1000)` and `onClosed` reports "Disconnected". The phone itself ends a session with close `1000` reason `bye` (leaving the screen, or before each reconnect). | [incidental] codes; [phone] that the socket ends | `server.py:202-215`; `RemoteClient.kt:84-91`, `118-123`; `RemoteActivity.kt:149-152` |

### What the phone sends during the handshake (OkHttp 4.12.0)

`GET / HTTP/1.1`, `Host`, `Connection: Upgrade`, `Upgrade: websocket`, `Sec-WebSocket-Key`,
`Sec-WebSocket-Version: 13`, `Sec-WebSocket-Extensions: permessage-deflate`, `Accept-Encoding: gzip`,
`User-Agent: okhttp/4.12.0`. No `Origin`, no `Sec-WebSocket-Protocol`, no cookies.
Source: [OkHttp `RealWebSocket.kt` at `parent-4.12.0`](https://github.com/square/okhttp/blob/parent-4.12.0/okhttp/src/main/kotlin/okhttp3/internal/ws/RealWebSocket.kt)
(`connect()` sets the five WebSocket headers); `Host`, `Accept-Encoding` and `User-Agent` come from
OkHttp's `BridgeInterceptor`. (The latter two were not observed on the wire tonight; they are OkHttp's
documented defaults.)

---

## 2. Sign-in

Sequence (`server.py:196-234`):

1. The first message must arrive within **10 s** of the upgrade, else the host closes (1000, no `err`).
   [incidental] (the phone sends `auth` from `onOpen`, `RemoteClient.kt:51-55`). `recordings/auth_timeout.json`
2. It is decoded with `json.loads`. Text or **binary** frames are both accepted: a binary first message
   that holds UTF-8 JSON is a valid `auth` [incidental] (`recordings/first_binary_json.json`); binary that is
   not JSON is closed like bad text (`recordings/first_binary_garbage.json`). Not JSON: close 1000, no `err`
   (`recordings/first_not_json.json`).
3. **BUG**: if the JSON is not an object (`[1,2]`, `"auth"`, `5`, `null`), `msg.get` raises
   `AttributeError` outside any `try` (`server.py:204`); the websockets library logs
   `connection handler failed` with a traceback and closes with **1011**. The phone never sends this;
   a hostile client gets a log line per attempt. `recordings/first_not_object.json`
4. If `t` is not `"auth"`: close 1000, no `err` (`server.py:204-206`). `recordings/first_not_auth.json`.
   This includes `{"t":"ping"}`, see the race below.
5. With a PIN configured (section 12), the per-address lockout is checked **before** the PIN:
   if the address has **5** failures in the last **30 s** (sliding window, `time.monotonic`,
   `server.py:190-194`), the host sends `{"t": "err", "msg": "too many attempts, wait 30 s"}` and closes,
   even when this attempt's PIN is right. A refused attempt during lockout does not add a failure, so the
   address is let in again 30 s after its oldest counted failure. Address = the TCP peer IP
   (`server.py:184-188`), so every client behind one NAT shares a counter. Without a PIN there is no lockout.
   [phone]: the text must contain `attempts` (see the table below). `recordings/auth_lockout.json`
6. PIN check: `hmac.compare_digest(str(msg.get("pin", "")), pin)` (`server.py:211`). `str()` coercion: a JSON
   number `1234` matches PIN `"1234"` [incidental] (`recordings/auth_pin_number.json`); missing `pin` is `""`;
   `null` becomes `"None"`. On mismatch the failure is recorded, a WARNING `Rejected connection from IP (bad PIN)`
   is logged, `{"t": "err", "msg": "wrong PIN"}` is sent and the socket closed (1000).
   [phone] text must contain `PIN`. `recordings/auth_pin_wrong.json`, `recordings/auth_pin_right.json`
   - **BUG**: `compare_digest` raises `TypeError` for a non-ASCII `str` (`"12é4"`), unhandled, close 1011, no
     `err`, no failure counted (so it also bypasses the lockout count). The phone's PIN field is
     `numberPassword` (`android/app/src/main/res/layout/activity_connect.xml:224`) so it sends digits only;
     a hostile client gets a traceback in the log. `recordings/auth_pin_nonascii.json`
   - Without a PIN configured, `pin` is ignored whatever it holds (`recordings/auth_no_pin.json`).
7. The capture is (re)started if `backend.alive` is false: `stop()` then `start()` in a thread
   (`server.py:112-123`). If that raises, the host sends
   `{"t": "err", "msg": "screen capture failed: <exception text>"}` and closes (1000).
   `recordings/capture_restart_fails.json`
8. The client is registered with `name = str(msg.get("name", "?"))[:40]` (used only in log lines)
   [incidental], and the host sends
   `{"t": "hello", "w": <capture width>, "h": <capture height>, "name": <socket.gethostname()>, "version": "0.1.0"}`
   (`server.py:229-232`). `recordings/hello_and_first_frames.json`
9. The capture loop starts if it is not running, and this client's frame sender starts (section 5).

### What the phone does with each sign-in answer

| Host sends | Phone (`RemoteClient.kt:57-91`, `RemoteActivity.kt:488-542`) | Mark |
|---|---|---|
| `hello` | Needs `w` and `h` coercible to int (`getInt`; a missing or non-numeric one throws, the message is dropped and the phone never counts as connected). `name` optional (`optString("name","PC")`), shown in the status pill and saved in the PC list (`SavedHosts.remember`). `version` is not read. On `hello` the phone marks itself connected, resets its reconnect counter, and immediately sends a `cfg` (section 4). | [phone] `hello` with int `w`,`h`; [incidental] `version` |
| `err` with `msg` containing `PIN` (any case) or `attempts` | Fatal: toast with the text, back to the connect screen, no retry (`RemoteActivity.kt:513-516`, `537-542`). | [phone] exact substrings |
| any other `err` (e.g. `screen capture failed: ...`) | `lost()`: before the first `hello` this also ends the screen with the text; after a successful session it retries up to 5 times, 1.5 s x attempt apart (`RemoteActivity.kt:523-535`). | [phone] |
| close without `err` | `onClosed` -> `lost("Disconnected")`, same retry logic. | [phone] |
| TCP drop / failure | `onFailure` -> `onError(exception message)` -> `lost(...)`. | [phone] |

Exact `err` texts (all three are the complete set the host can send):

| Text | When | Source |
|---|---|---|
| `wrong PIN` | PIN mismatch | `server.py:214` |
| `too many attempts, wait 30 s` | locked out | `server.py:208` |
| `screen capture failed: <str(exc)>` | capture (re)start raised at sign-in | `server.py:222` |

### BUG (phone and host together): a `ping` can arrive before `auth`

`RemoteActivity` sends `{"t":"ping","ts":<ms>}` every 2 s, the first 1 s after the screen opens, through
whatever `RemoteClient` exists (`RemoteActivity.kt:64-69`, `131-133`, `412-414`). `connect()` creates the
socket immediately but `auth` is only sent from `onOpen` (`RemoteClient.kt:51-55`). OkHttp 4.12 queues
messages sent before the socket is open and, once connected, schedules the writer for them *before*
calling `onOpen` (`initReaderAndWriter`: "Send messages that were enqueued before we were connected",
then `listener.onOpen`; [RealWebSocket.kt](https://github.com/square/okhttp/blob/parent-4.12.0/okhttp/src/main/kotlin/okhttp3/internal/ws/RealWebSocket.kt)).
So whenever a ping tick falls inside the TCP + upgrade time (a slow first connect, or any of the automatic
reconnects, which keep the 2 s ping timer running), the host's first message is `ping`, the host closes
(`server.py:204-206`), and the phone shows "Disconnected" (first connect: back to the list; reconnect: one
of its 5 attempts is spent). The chance per connect is roughly handshake time / 2 s: small on a LAN,
real over Tailscale or mobile data. `recordings/ping_before_auth.json` shows the host side.
**Recommendation**: the new host ignores `ping` (and `ack`) messages that arrive before `auth` instead of
closing, and still requires `auth` within 10 s. That fixes the flake without changing the app.

---

## 3. Messages, phone to host (after sign-in)

General handling (`server.py:237-247`, `329-387`):

- Binary frames from the client are ignored [incidental] (`server.py:239-240`).
- Each text frame is `json.loads`-ed and dispatched; **any exception** (not JSON, not an object, bad
  field type) is caught, logged at DEBUG, and the rest of that message is skipped (`server.py:241-244`).
  Effects already queued before the failing field **stay applied** (partial effects, see `btn`, `click`, `cfg`).
  `recordings/bad_messages_after_auth.json`
- Python's `json.loads` accepts the non-standard literals `NaN`, `Infinity`, `-Infinity` [incidental].
- An unknown `t` (or a missing one) is counted in the per-client statistics line and otherwise ignored
  [incidental] (`server.py:332-333`).
- Input is not applied on the network thread: every backend call is queued to **one** worker thread and
  applied strictly in order (`server.py:91-96`, `295-312`). Pointer moves from `move` messages are
  coalesced: only the newest pending `move` is applied when the worker is behind (`server.py:314-320`);
  moves implied by `btn`/`click` are never coalesced. [phone]-relevant: order of press/release must be kept,
  or keys stick (`wayland.py:378-385`).
- Coordinates: `x`,`y` are normalised 0..1 over the captured screen. The host clamps them to [0,1] and
  maps to `x * max(1, width-1)`, `y * max(1, height-1)` capture pixels as floats (`server.py:322-327`).
  `float()` coercion: numbers, numeric strings (`"0.5"`), `true`/`false` work; other strings make the
  message fail. A pair is used only when both `x` and `y` are present. The phone sends doubles via
  org.json, which writes whole values without a fraction (`1.0` goes out as `1`, `0.0` as `0`), so a host
  **must accept integer JSON** for `x`,`y` [phone] (Android `org.json.JSONObject.numberToString`).
  - **BUG**: `NaN` survives the clamp (`max(nan, 0.0)` is `nan`) and reaches the backend as a NaN pixel
    coordinate (Mutter's `NotifyPointerMotionAbsolute`). The phone cannot send NaN (org.json refuses it);
    a hostile client can. `recordings/nan_coordinates.json`. `Infinity` clamps to 1, `-Infinity` to 0.

| `t` | Fields (type, default) | Host behaviour | Phone sends | Mark |
|---|---|---|---|---|
| `ack` | none | One per received binary frame. `unacked = max(0, unacked-1)`, wakes the sender (section 5). Extra acks are harmless. | After **every** binary frame, even one it failed to decode (`RemoteClient.kt:72-77`). | [phone] |
| `ping` | `ts` (any JSON, default `null`) | Answered with `{"t": "pong", "ts": <ts echoed unchanged>}`; the pong is sent after the message is processed, from the reader loop, so it is ordered after anything that loop sent before (`server.py:338-339`, `245-247`). Missing `ts` echoes `null`. | Every 2 s, `ts` = `System.currentTimeMillis()` (`RemoteActivity.kt:64-69`). Reads `optLong("ts")` from the pong to show latency (`RemoteActivity.kt:470-472`). | [phone] the echo; latency display breaks without it. `recordings/ping_pong.json` |
| `move` | `x`,`y` (number) | Coalesced pointer move to the mapped pixel; nothing if either is missing. | Throttled to one per 16 ms (`RemoteScreenView.kt:146-151`). | [phone] `recordings/move_and_buttons.json` |
| `btn` | `b` (int, default 1), `d` (bool, default `true`), `x`,`y` optional | If `x`,`y` present: a pointer move first (not coalesced). Then `pointer_button(int(b), bool(d))`. Tracks the button as held (`d` true) or released for this client. No clamping of `b`; backends ignore numbers other than 1, 2, 3 (`wayland.py:51`, `396-399`). **Partial effect**: a bad `b` (e.g. `"x"`) after a valid `x`,`y` leaves the move applied and no button. `bool()` coercion: `"false"` is true (see `key`). | Mouse/drag: `b` 1/2/3, `d`, `x`,`y` always (`RemoteActivity.kt:555-557`). | [phone] `recordings/move_and_buttons.json`, `recordings/btn_bad_values.json` |
| `click` | `b` (int, default 1), `n` (int, default 1), `x`,`y` optional | Optional move, then `n` press+release pairs, `n` clamped to 1..3 (`0`, negatives -> 1; `10` -> 3; `2.7` -> 2; `"2"` -> 2). Does not touch the held set. **Partial effect**: a bad `n` leaves the move applied and no click. | `b` 1 or 3, `x`,`y`; **never `n`** (a double click is two `click`s) (`RemoteActivity.kt:549-553`). | [phone] for `b`,`x`,`y`; `n` [incidental] `recordings/click_n.json` |
| `scroll` | `dx`,`dy` (int, default 0) | One `scroll(int(dx), int(dy))` call, also for `0,0`. `+dy` = down, `+dx` = right. `int()` truncates floats (`1.7` -> 1), takes numeric strings (`"3"`), fails on `"1.5"`. No clamping: huge values reach the backend (Mutter's D-Bus `i` overflows and the call is dropped with a warning). | Whole steps from two-finger drags and mouse wheels (`RemoteActivity.kt:564-566`, `RemoteScreenView.kt:179-197`, `320-328`). | [phone] `recordings/scroll_values.json` |
| `key` | `k` (string, default `""`), `d` (bool, optional) | `name = str(k)`; empty -> ignored (`null` becomes the name `None`, which no backend knows, so nothing happens; a number `5` becomes the key `5`). With `d`: one `key(name, bool(d))` and the held set updated. Without `d`: press then release. Names: section 10. `bool()` coercion: **BUG** `"false"` (any non-empty string) is a press, `0`/`null`/`false` a release; the phone only sends JSON booleans. | Buttons and IME keys without `d`; modifier toggles and hardware modifiers with `d` true/false; Ctrl+C/V as `Control_L` d:true, `c` (no d), `Control_L` d:false (`RemoteActivity.kt:171-176`, `261-277`, `307-329`). | [phone] `recordings/key_with_and_without_d.json`, `recordings/key_d_string.json` |
| `text` | `s` (string, default `""`) | `str(s)`; empty -> ignored; else `type_text(s)` (backends type it character by character, section 10). **BUG**: `null` becomes the string `"None"` and is typed; a number is typed as digits. | Runs of typed characters without newlines (the IME view sends `Return` keys for `\n`, `KeyboardInputView.kt:76-80`), hardware-keyboard characters one at a time (`RemoteActivity.kt:323-325`). May contain any Unicode, including emoji (surrogate pairs in UTF-16, one code point to the host). | [phone] `recordings/text_unicode.json`, `recordings/text_null.json` |
| `clip` | `s` (string, default `""`) | `str(s)`; empty -> ignored; else `set_clipboard(s)` (section 9). **BUG**: `null` sets the PC clipboard to `"None"`. | On window focus and before Paste / mouse-forward (`RemoteActivity.kt:342-363`). | [phone] `recordings/clip_to_pc.json`, `recordings/clip_null.json` |
| `cfg` | `fps` (number), `q` (int), `w` (int), each optional | Applied in this order, each only if present: `fps = clamp(float, 1, 60)`; `quality = clamp(int, 10, 95)`; `max_width = clamp(int, 320, 4096)`. **Global**: shared by all clients and kept after the client leaves, until the host restarts or a `cfg` changes it (`server.py:380-387`, `81`). **Partial effect**: a bad `q` leaves an earlier `fps` applied and skips `w`. `fps: NaN` -> 1 (the clamp swallows it); `q`/`w` NaN or infinite -> the message fails from that field on. `int()` truncates (`q: 50.9` -> 50). | Right after every `hello` and when the user picks a quality: Smooth `w:1280,q:50,fps:25`; Balanced `w:1280,q:60,fps:20` (default); Sharp `w:1920,q:75,fps:15`; Saver `w:960,q:40,fps:10` (`RemoteActivity.kt:400-409`, `496`). | [phone] values and clamping; [incidental] partial effects. `recordings/cfg_values.json`, `recordings/cfg_bad_values.json` |
| anything else | | Counted, ignored. | never | [incidental] `recordings/bad_messages_after_auth.json` |

`auth` after sign-in is just an unknown-to-the-loop message: ignored.

---

## 4. Messages, host to phone

| Message | When | Phone use | Mark |
|---|---|---|---|
| `{"t": "hello", "w": W, "h": H, "name": hostname, "version": "0.1.0"}` | Once, after a good `auth` (section 2). `W`,`H` = capture size (not the frame size). | Status pill `name · W×H`, saved PC name, triggers `cfg`. | [phone] |
| `{"t": "err", "msg": text}` | Sign-in only (three texts, section 2), always followed by close. | Fatal or retry by substring. | [phone] |
| `{"t": "size", "w": W, "h": H}` | Before this client's first frame and before any frame whose capture size differs from the last one sent to this client (`server.py:280-282`). Capture size, not frame size. | Stored for the status text only (`RemoteActivity.kt:500-502`). The view maps touches with the **bitmap's** own size (`RemoteScreenView.kt:87-94`, `135-136`), so frames drive layout, not `size`. | [incidental] for layout; keep it, it is cheap and old apps may show it. `recordings/hello_and_first_frames.json`, `recordings/screen_resize.json` |
| `{"t": "pong", "ts": ts}` | Answer to `ping`. | Latency in the status pill. | [phone] |
| `{"t": "clip", "s": text}` | The PC clipboard changed (backend callback), sent to **every** signed-in client (`server.py:126-139`). | Puts it on the phone clipboard and shows "copied" (`RemoteActivity.kt:375-382`). | [phone] `recordings/clip_from_pc.json` |
| binary | A JPEG frame (section 5). | `BitmapFactory.decodeByteArray` into an RGB_565 bitmap (reusing 3 pooled bitmaps); then `ack`; a frame that does not decode is still acked and silently dropped (`RemoteClient.kt:72-112`). | [phone] JPEG baseline that Android decodes; one `ack` per frame |

Unknown `t` values and text that is not JSON are dropped by the phone with a log line
(`RemoteClient.kt:58-69`), so a new host can add message types without breaking the app [phone].

---

## 5. Frames

Capture loop (one for the host, `server.py:142-165`) and one sender per client (`server.py:266-292`).

| Rule | Mark | Source / recording |
|---|---|---|
| The capture loop runs while at least one client is signed in, at most `fps` grabs per second (`sleep(1/max(1,fps) - elapsed)`). | [incidental] | `server.py:147`, `161-163` |
| Each grab: if wider than `max_width`, resized to `max_width` x `round(h*max_width/w)` (min 1) with **bilinear** filtering; JPEG-encoded with Pillow at `quality` (baseline, 4:2:0 by Pillow's default, no EXIF). With defaults a 1600x1000 screen goes out as 1280x800. | [phone] JPEG; [incidental] filter and subsampling | `server.py:167-181`; `recordings/hello_and_first_frames.json` |
| **Frames only on change**: a grab whose downscaled pixels are byte-identical to the previous encoded one is not sent. A still screen sends nothing (no keep-alive frames). Changing only `q` therefore does not resend the current picture; changing `w` does (the pixels differ). | [incidental] but load-bearing for bandwidth | `server.py:176-178`; `recordings/frames_only_on_change.json`, `recordings/cfg_values.json` |
| One shared latest frame; each client's sender waits for a newer sequence number than it last sent, so a slow client skips frames, it never queues them. | [phone]-relevant (latency) | `server.py:156-160`, `270-272` |
| Flow control: at most **2** frames unacked per client. With 2 outstanding the sender waits for an `ack` up to **3 s**; on timeout it forgets the count (`unacked = 0`), counts an ack timeout, and sends anyway. | [phone] (the app acks every frame; without a limit a slow link builds a queue) | `server.py:44`, `273-279`; `recordings/slow_client.json`, `recordings/slow_and_fast_clients.json` |
| **BUG**: the frame to send is picked *before* the ack wait, so after a wait (any wait: a slow link, or the 3 s timeout) the host first sends that older frame and only on the next loop the newest. On a link where acks are the bottleneck every frame is one step stale, and after a 3 s timeout the phone gets a 3 s old picture followed immediately by the current one. | BUG | `server.py:270-283`; `recordings/slow_client.json` |
| `size` goes out before the first frame and whenever the capture size changes (section 4). | [incidental] | `server.py:280-282` |
| After a client's **first** frame the sender pauses **0.35 s**. Reason (comment in code): app versions <= 0.8.0 fade the "Connecting" overlay over 200 ms and restarted the fade on every frame; at a steady frame rate it never finished and the invisible overlay swallowed all input. The current app makes the hide idempotent (`RemoteActivity.kt:441-454`, commit `c0e9de1`), but older installed apps still need the gap. | [phone] for old app versions; keep it | `server.py:287-292`; `recordings/hello_and_first_frames.json` |
| No frame is sent while the capture is dead (`grab()` returns `None`), and no message says so (section 8). | BUG | `server.py:150-155`, `wayland.py:370-372` |
| A frame with a decode error is not possible from Pillow; if one reached the phone it would be acked and dropped. | [phone] | `RemoteClient.kt:72-77` |

---

## 6. Several clients

| Rule | Mark | Recording |
|---|---|---|
| Any number may sign in at once; each gets its own `hello`, `size` and frames from the same shared capture. | [incidental] (one phone is the normal case) | `recordings/two_clients.json` |
| Stream settings (`cfg`) are global: the last `cfg` from any client applies to all, and they persist after that client leaves. Since every phone sends `cfg` on `hello`, the most recently connected phone's quality wins. | [incidental]; arguably a BUG for two phones | `recordings/two_clients.json` |
| Input from all clients goes to the one backend, in arrival order. | [incidental] | |
| Each client has its own unacked count and sender: a client that never acks does not slow the others. | [phone]-relevant | `recordings/slow_and_fast_clients.json` |
| PC clipboard changes go to every client. | [incidental] | `recordings/clip_from_pc.json` |
| One client leaving does not stop the others' frames; the capture loop stops only when the last one leaves. | [phone]-relevant | `recordings/two_clients.json` |

---

## 7. Disconnect

On any end of a signed-in connection (close frame, TCP reset, keepalive timeout, too-big message)
(`server.py:248-264`):

1. The client's frame sender is cancelled and the client removed.
2. For **this client only**: every button it holds down (from `btn` with `d` true) gets
   `pointer_button(b, False)`, then every key it holds (from `key` with `d` true) gets `key(name, False)`.
   The held sets are Python sets, so the order **within** each group is not defined (ints happen to come
   out sorted; key names follow string hash order, which changes per process). [phone]: a modifier toggled
   on in the app's panel (`RemoteActivity.kt:172-177`) or a hardware Shift held while Wi-Fi drops must be
   released. `recordings/vanish_with_held.json`, `recordings/clean_close_with_held.json`
3. If no client is left: `release_all()`: the Mutter and portal backends release every keysym and button
   they still track as pressed (`mutter.py:187-194`, `wayland.py:413-421`), whoever pressed it. The X11
   backend has no `release_all` (the base class no-op, `backends/base.py:56-57`), so on X11 only step 2
   happens. [phone]
4. The backend itself keeps running (no `stop()`); the next sign-in reuses it.

Notes:

- The held sets are per client, the backend is shared: if two clients both hold `Shift_L`, the first one
  leaving releases it for the other too [incidental].
- **BUG**: a phone that disappears without a TCP reset or close (left the Wi-Fi, phone asleep, NAT
  timeout) is detected only by the keepalive, 20-40 s later (section 1). Until then its held keys and
  buttons stay down on the PC: a held key auto-repeats, a held button keeps dragging.
  `recordings/silent_client_held.json`
- Log line on every disconnect: `NAME disconnected after Ns: frames sent F, acked A, ack timeouts T, input {...}`
  [incidental] (`server.py:254-256`).

---

## 8. Capture dying and coming back

The capture can end under the host (screen locked by suspend, the compositor closing the remote-desktop
session, a monitor change): the backend's `alive` goes false (`wayland.py:310-312`, `mutter.py:119-122`).

| Rule | Mark | Recording |
|---|---|---|
| **BUG**: connected clients are not told and not disconnected. `grab()` returns `None`, so no more frames; pings are still answered, so the phone shows a live latency over a frozen picture. Input is still forwarded to the dead backend (Mutter/portal calls fail with a logged warning). The user must disconnect and reconnect by hand. | BUG | `recordings/capture_dies_while_connected.json` |
| The capture restarts only when a client signs in: `alive` false -> `stop()` then `start()` (`server.py:112-123`, `219`). Frames then resume for every client, including the ones that were frozen. | [incidental] mechanism; [phone] that reconnecting brings the picture back | `recordings/capture_dies_new_client.json` |
| If the restart raises: `err` `screen capture failed: <text>` and close; the next sign-in tries again. | [phone] (the text must not contain `PIN` or `attempts`, else the app gives up instead of retrying) | `recordings/capture_restart_fails.json` |
| A capture size change (resolution, rotation) shows up as frames of a new size, preceded by `size`; `hello` for later clients reports the new size; pointer mapping uses the new size. | [phone] (frames of a new size re-fit the view, `RemoteScreenView.kt:87-94`) | `recordings/screen_resize.json` |

---

## 9. Clipboard

| Rule | Mark | Source |
|---|---|---|
| Phone -> PC: `clip` with non-empty `s` calls the backend's `set_clipboard(s)` (in the input order). Mutter and portal backends offer it as `text/plain;charset=utf-8`, `text/plain`, `UTF8_STRING`, `TEXT`, `STRING`, truncated to 1 MiB of UTF-8; X11 pipes it to `xclip`/`xsel`. | [phone] | `server.py:340-343`; `wayland.py:41-42`, `219-226`; `mutter.py:197-203`; `x11.py:109-117` |
| PC -> phone: the backend calls `on_clipboard(text)` from its own thread when another program owns a new text selection; the server broadcasts `{"t": "clip", "s": text}` to all signed-in clients. With no client connected the change is dropped (not sent later). | [phone] | `server.py:126-139`; `recordings/clip_from_pc.json` |
| Echo suppression is the backend's job: the portal/Mutter backends skip owner changes where the session is the owner, and texts equal to the last one set from the phone. The phone also skips re-sending a text it just received (`RemoteActivity.kt:342-348`). | [phone] (without it the two clipboards ping-pong) | `wayland.py:264`, `283`; `mutter.py:213` |
| Text is escaped by `ensure_ascii` (section 1); the phone decodes `\uXXXX` and surrogate pairs. | [incidental] escaping | `server.py:130` |
| **BUG**: a phone clipboard of more than about 1 MiB (UTF-8 bytes plus 18 bytes of JSON) exceeds `max_size`; the host drops the connection with 1009. The phone reconnects (if it was connected before) and does not resend the same text, so the copy is silently lost and the user sees a "reconnecting" flash. | BUG | `server.py:108`; `RemoteActivity.kt:342-348`; `recordings/message_over_1mib.json` |
| PC -> phone texts are read up to 1 MiB (`MAX_CLIP`); after `ensure_ascii` the message can be up to ~6 MiB. OkHttp has no incoming size limit for uncompressed messages. | [incidental] | `wayland.py:42`, `296-303` |

---

## 10. Key names and text

The phone sends X11 keysym **names** (`keys.py:1-5`). The host passes names through to the backend; the
backend resolves them (`wayland.py:423-428`, `x11.py:92-104`). Unknown names are ignored by the backend
(logged at DEBUG), they are not an error on the wire.

Names the backends know (`keys.py:8-39`), with X11 keysym values:

| Name | Keysym | Name | Keysym |
|---|---|---|---|
| `space` | 0x20 | `Shift_L` | 0xFFE1 |
| `Return` | 0xFF0D | `Control_L` | 0xFFE3 |
| `BackSpace` | 0xFF08 | `Alt_L` | 0xFFE9 |
| `Tab` | 0xFF09 | `Super_L` | 0xFFEB |
| `Escape` | 0xFF1B | `Caps_Lock` | 0xFFE5 |
| `Delete` | 0xFFFF | `Print` | 0xFF61 |
| `Insert` | 0xFF63 | `Menu` | 0xFF67 |
| `Home` | 0xFF50 | `XF86AudioLowerVolume` | 0x1008FF11 |
| `End` | 0xFF57 | `XF86AudioMute` | 0x1008FF12 |
| `Page_Up` | 0xFF55 | `XF86AudioRaiseVolume` | 0x1008FF13 |
| `Page_Down` | 0xFF56 | `XF86AudioPlay` | 0x1008FF14 |
| `Left` | 0xFF51 | `XF86AudioPrev` | 0x1008FF16 |
| `Up` | 0xFF52 | `XF86AudioNext` | 0x1008FF17 |
| `Right` | 0xFF53 | `F1` .. `F12` | 0xFFBE .. 0xFFC9 |
| `Down` | 0xFF54 | | |

Plus any **single character** (`len(name) == 1`): `\n` -> Return, `\t` -> Tab, U+0020..U+00FF -> the
Latin-1 keysym equal to the code point, anything else -> `0x01000000 | codepoint` (the X11 Unicode
keysym range) (`keys.py:42-59`). The Mutter and portal backends send keysyms
(`NotifyKeyboardKeysym`), so the compositor picks the keycode for the active layout.

What the phone sends [phone]: every name above except `XF86AudioMute`, `space` comes only from hardware
keyboards; the panel's `F1`..`F12`; `Control_L`/`Alt_L`/`Shift_L`/`Super_L` with `d` from the modifier
toggles and hardware modifiers; single lowercase characters for hardware Ctrl/Alt/Meta combos
(`event.displayLabel.lowercaseChar()`, `RemoteActivity.kt:319-321`) and `c`/`v` for copy/paste
(`RemoteActivity.kt:283-295`); `Left`/`Right`/`BackSpace`/`Return`/`Delete`/`Up`/`Down`/`Tab`/`Escape` from the
IME view (`KeyboardInputView.kt:66-85`, `108-121`). Right-hand modifiers are sent as the left ones
(`Keys.kt:24-31`).

`text` (`type_text`): the Mutter/portal backends press and release the keysym of every code point in
order (`wayland.py:430-434`): `\n` as Return, `\t` as Tab, accents via Latin-1 or Unicode keysyms, emoji
as `0x01000000 | cp` (whether the compositor can type those depends on its keymap handling). X11 uses
`pynput`'s `type()` (`x11.py:106-107`). The host does not split or normalise the string; it reaches the
backend exactly as decoded from JSON. `recordings/text_unicode.json`

---

## 11. mDNS / DNS-SD announcement

Off with `--no-discovery`; otherwise (`discovery.py:46-124`, `main.py:151`, `155-156`):

| Rule | Mark | Source |
|---|---|---|
| Service type `_sebviewer._tcp.local.`; the phone browses `_sebviewer._tcp.` with Android NSD. | [phone] | `discovery.py:13`; `HostDiscovery.kt:151`, `63` |
| Instance name: the hostname with every character dropped that is not `str.isalnum()` (Unicode letters and digits count) or one of `-`, `_`, space; cut to 40 characters; `sebviewer` if that leaves nothing. Full name `<safe>._sebviewer._tcp.local.` | [phone] (the phone keys its list on it and shows it when TXT `name` is missing) | `discovery.py:97-100`; `HostDiscovery.kt:85-88`, `57` |
| SRV target (`server`): `<safe with spaces replaced by ->.local.`; port = `--port`. | [phone] port; [incidental] target name | `discovery.py:101-104` |
| TXT: `name=<raw hostname>` and `ver=1`, in that order. The phone shows TXT `name` (bytes decoded as UTF-8), falling back to the instance name; `ver` is not read. | [phone] `name`; [incidental] `ver` | `discovery.py:103`; `HostDiscovery.kt:85` |
| A records: every IPv4 address of every interface except `lo`, Tailscale's `100.64.0.0/10`, and interfaces whose name starts with `docker`, `br-`, `veth`, `virbr`, `tailscale`, `tun`, `wg`. No IPv6. | [phone]: the phone (Android 14+) takes the address on its own subnet, else the first non-Tailscale IPv4, else the first; older Android takes the resolver's single host address | `discovery.py:14`, `18-43`, `101`; `HostDiscovery.kt:80-84`, `102-108` |
| Addresses are re-checked every 10 s; on change the service is updated (`update_service`); with no address left it is unregistered (WARNING `no LAN address, not advertising until there is one`) and registered again when one appears. | [phone] (DHCP / Wi-Fi changes while the host runs) | `discovery.py:15`, `77-112` |
| Registration uses python-zeroconf defaults (`allow_name_change=False`): a name clash with another host on the LAN raises; at start that disables discovery with a WARNING `discovery disabled: ...`, during refresh it logs `discovery refresh failed: ...` and retries in 10 s. | [incidental] | `discovery.py:68-82` |
| On exit the service is unregistered (goodbye packets) and zeroconf closed. | [incidental] | `discovery.py:114-124`, `main.py:160-162` |

`recordings/mdns_announcement.json` holds the `ServiceInfo` the host builds for a few hostnames, captured
without any network traffic.

---

## 12. Command line, banner, environment

`sebviewer-host [options]` (`main.py:24-47`). Options are processed in this order: `--install-service`,
`--uninstall-service`, `--reset-permissions`, `--new-pin`, `--show-pin`, then the server (`main.py:109-127`).

| Option | Default | Effect |
|---|---|---|
| `--port N` | env `SEBVIEWER_PORT`, else 7788 | listen port; also written into the service unit. A non-integer env value crashes at start (traceback). |
| `--bind ADDR` | `0.0.0.0` | listen address |
| `--pin PIN` | none | require this PIN (implies `--require-pin`); not saved |
| `--require-pin` | off | require the PIN saved in config.json (created, 6 random digits, if missing). Also on when env `SEBVIEWER_REQUIRE_PIN` is set to any non-empty value. |
| `--fps F` | 20 | initial stream fps (float, **not clamped** at start; `cfg` clamps later) |
| `--quality Q` | 60 | initial JPEG quality (not clamped at start) |
| `--max-width W` | 1280 | initial downscale width (not clamped; `0` disables downscaling) |
| `--backend {auto,wayland,x11}` | auto | auto = wayland if `XDG_SESSION_TYPE=wayland`, or no session type and `WAYLAND_DISPLAY` set; else x11. wayland = Mutter's API if `org.gnome.Mutter.RemoteDesktop` is on the session bus and env `SEBVIEWER_BACKEND` is not `portal`, else the portal (`backends/__init__.py:9-31`). |
| `--no-discovery` | off | no mDNS |
| `--reset-permissions` | | removes `portal_restore_token` from config.json, prints `Screen-share permission forgotten.`, exit 0 |
| `--show-pin` | | prints `--pin` if given, else the saved PIN (creating and saving one if missing), exit 0. No 4-digit check. |
| `--new-pin` | | replaces the saved PIN, prints `New PIN: NNNNNN`, exit 0 |
| `--install-service` | | writes `~/.config/systemd/user/sebviewer-host.service` (`ExecStart=<argv0 resolved> --port N`, `Restart=on-failure`, `RestartSec=5`, `WantedBy=graphical-session.target`), runs `systemctl --user daemon-reload` and `enable --now`, prints `Installed <path>\nCheck it with: systemctl --user status sebviewer-host.service` (`main.py:50-71`). Note it uses `Path.home()`, not `XDG_CONFIG_HOME`. |
| `--uninstall-service` | | `disable --now`, deletes the unit, reload, prints `Service removed` |
| `-v`, `--verbose` | | log level DEBUG (all loggers, websockets included) |
| `--version` | | prints `0.1.0` to stdout, exit 0 (argparse) |
| `-h`, `--help` | | argparse help, exit 0 |

PIN rule: when a PIN is required it must be all digits and at least 4 long, else
`PIN must be at least 4 digits` on stderr and exit **2** (`main.py:128-133`). This check runs before the
backend is created. `recordings/cli_bad_pin.json`

Start-up: the backend is created and started before the banner (so a Wayland dialog shows at launch).
If `start()` fails (non-x11): ERROR `Could not start screen capture: ...` and
`Tip: run again and accept the screen-share dialog, or use --backend x11.`, exit **1** (`main.py:135-147`).

Banner, on stdout, flushed (`main.py:84-102`), exactly:

```
========================================================
  SebViewer host 0.1.0 on <hostname>
========================================================
  PIN : <pin>                                        (or)  PIN : not required (run with --require-pin to enable)
  Port: <port>
  On this network:
    <addr padded to 16> (<iface>)                     (one line per LAN IPv4, same filter as mDNS)
  From anywhere (phone needs the Tailscale app, same account):     (only if `tailscale status --json` shows Self online with an IPv4)
    <MagicDNS name without trailing dot>                            (only if non-empty)
    <tailscale IPv4>
  From other networks: install Tailscale on PC and phone (tailscale.com/download)   (instead, when no Tailscale)
  Open the SebViewer app, pick this PC (or type an address) and connect.
========================================================
```

(56 `=`; the parenthesised notes are not printed.) Then the log line `Config file: <path>`. Logs go to
stderr as `%(asctime)s %(levelname)s %(name)s: %(message)s`. All [incidental] for the phone; the user
reads the PIN and addresses here.

Environment: `SEBVIEWER_PORT`, `SEBVIEWER_REQUIRE_PIN`, `SEBVIEWER_BACKEND=portal`, `XDG_CONFIG_HOME`,
`XDG_SESSION_TYPE`, `WAYLAND_DISPLAY`, and the session D-Bus / PipeWire of the user session.

`recordings/cli_version.json`, `recordings/cli_show_pin.json`, `recordings/cli_new_pin.json`,
`recordings/cli_require_pin_config.json`

### config.json

`$XDG_CONFIG_HOME/sebviewer/config.json`, default `~/.config/sebviewer/config.json` (`config.py:10-11`).

| Key | Type | Written by | Read by |
|---|---|---|---|
| `pin` | string of digits (a JSON number also works: `str()` on read) | `--new-pin`, `--show-pin` / `--require-pin` when missing (6 digits from `secrets`) | `--require-pin`, `SEBVIEWER_REQUIRE_PIN`, `--show-pin` |
| `portal_restore_token` | string | the portal backend after a grant | the portal backend; removed by `--reset-permissions` or when it grants no keyboard/mouse |

Unknown keys are kept on rewrite. Writes are atomic: `config.tmp` is written (indent 2), chmod 0600, then
renamed over `config.json` (`config.py:22-28`). An unreadable or invalid file reads as `{}` (`config.py:14-19`);
a valid JSON file that is not an object crashes the code that reads it [incidental].

### Shutdown

| Signal | Behaviour | Mark |
|---|---|---|
| SIGINT (Ctrl+C) | `asyncio.run` cancels `serve()`; leaving `async with serve(...)` closes every open connection with **1001** (going away, websockets `asyncio/server.py:290-350`, `463-470`), so each client's held keys are released (section 7); then mDNS is unregistered and `backend.stop()` runs (releases what the backend still holds, ends the remote-desktop session); exit 0 (`main.py:154-164`). | [incidental] `recordings/shutdown_sigint.json` |
| SIGTERM (`systemctl --user stop`, logout) | Python's default: the process dies at once, **no** `backend.stop()`, no mDNS goodbye. The compositor drops the D-Bus session when the process dies. | BUG (minor): held keys rely on the compositor's cleanup |

---

## Recordings and how to replay

`host/tests/protocol/recordings/*.json` hold, for each scenario above, what the client sent, what the host
answered (text exactly, binary frames as count and JPEG size, in order), the fake backend's calls in
order, how the connection ended, and the timing bounds that are checked. The fake backend, its command
line and control channel, the comparison rules and the replay command are specified in
[`host/tests/protocol/README.md`](host/tests/protocol/README.md); the same recordings replay against any
host that implements `--backend fake`.

## Probe notes (library facts checked tonight, websockets 17.4, Python 3.15)

- Handshake as OkHttp sends it (with `permessage-deflate` offered, an `Origin: http://evil.example` and
  path `/anything?x=1`) against the real `Server` class: `HTTP/1.1 101 Switching Protocols`, headers
  `Upgrade: websocket`, `Connection: Upgrade`, `Sec-WebSocket-Accept: ...`, `Server: Python/3.15 websockets/17.4`,
  `Date`; no extensions header.
- Plain `GET /` without upgrade: `HTTP/1.1 426 Upgrade Required`.
- Bare TCP connect + close: only `INFO websockets.server: connection closed`.
- First message `hello` (not JSON): close 1000. `[1,2]` and `"auth"`: close 1011, log
  `ERROR websockets.server: connection handler failed` + `AttributeError: 'list' object has no attribute 'get'`.
- Binary first message `{"t":"auth"}`: signed in, `hello` + `size` + frame
  (`{"t": "hello", "w": 1600, "h": 1000, "name": "fedora", "version": "0.1.0"}`, `{"t": "size", "w": 1600, "h": 1000}`, 16628-byte JPEG).
- With `--pin 1234`: `{"t":"auth","pin":1234}` (a JSON number) signs in; `"pin":"12é4"` closes 1011 with
  `TypeError: comparing strings with non-ASCII characters is not supported` in the log and no `err`.
- A text message of exactly 1 048 576 bytes (`clip`) is accepted (`set_clipboard` got 1 048 557 characters);
  1 048 577 bytes: close `1009 (message too big) frame with 1048577 bytes exceeds limit of 1048576 bytes`.
- Library source: handler exception -> `close(CloseCode.INTERNAL_ERROR)` via `__aexit__`
  (`websockets/asyncio/connection.py:213-222`, `asyncio/server.py:761-764`); too big ->
  `fail(CloseCode.MESSAGE_TOO_BIG, str(exc))` (`websockets/protocol.py:627-629`) with
  `frame with N bytes exceeds limit of 1048576 bytes` (`websockets/exceptions.py:484-494`); keepalive ->
  `fail(CloseCode.INTERNAL_ERROR, "keepalive ping timeout")` (`websockets/asyncio/connection.py:846-850`).
  These paths are under `~/.local/lib/python3.15/site-packages/websockets/` (the venv has system and user
  site-packages enabled, so that is the copy the host imports).

---

## The terminal (since 0.11)

The panes of S-term on the PC, as text. A connection is for this from its first message on:

```
{"t":"auth", "only":"term", "pin":"1234", "name":"Pixel 7"}
```

It gets no pictures, the capture isn't started for it, and it can't move the mouse. The answer is a
`hello` with `"term":1` and without a size; a host from before 0.11 answers with a plain one.

**The PIN.** A terminal takes the PIN also where the host runs without `--require-pin`, because it can
do anything the user can. Then the host makes one if there is none yet (`s-viewer-host --show-pin`).
Only a phone that came to one of this PC's own Tailscale addresses needs none: that network is the
user's own devices. Without a PIN the answer is `err` with `PIN needed for the terminal`, which counts
as no failed try; a wrong one is as in section 2.

Every message after that has `"t":"term"`, but for `ping` and `pong`, which are as in sections 3 and 4.
What the phone wants is in `do`, what the PC says in `is`. A pane is known by `"PID:N"`: the process of
its S-term window, and a number there.

### Phone to PC

| `do` | with | |
|---|---|---|
| `open` | `pane`, `cols`, `rows` | Show this pane, instead of the one before. It gets this size (20 to 300 by 4 to 200) while it is shown |
| `close` | | Show none. The pane has its window's size again |
| `size` | `cols`, `rows` | The phone was turned, or the text has another size |
| `ack` | `n` | A `screen` has arrived. No more than two are sent ahead |
| `back` | `epoch`, `from`, `to` | Older lines, from one number up to (not with) another. At most 400 come, the last of them |
| `type` | `text` | As if typed, without Enter |
| `say` | `text` | A line, or several as one text, and Enter |
| `paste` | `text` | As a paste, without Enter |
| `key` | `key`, `mods` | `Enter`, `Escape`, `Tab`, `Backspace`, `Delete`, `ArrowUp`…, `Home`, `End`, `PageUp`, `PageDown`, `F1`…, or one character. `mods` adds up 1 Shift, 2 Alt, 4 Ctrl |
| `wheel` | `lines`, `col`, `row` | Up, or down below 0. For a program with `wheel` |
| `tap` | `col`, `row` | A click. For a program with `tap` |
| `answer` | `pane`, `menu`, `pick` | Picks an answer of an agent's question. `menu` has the `options` and `question` that were shown: if the agent asks something else by now, nothing is picked and an `error` says so |
| `new` | `cwd`, `run` | Opens a pane in a folder and runs something in it; both may be missing. Starts S-term if it isn't running |

### PC to phone

`panes`, at the start and whenever something in it changes:

```
{"t":"term", "is":"panes", "state":"ok", "folders":[{"dir":"/home/me/site", "name":"site", "branch":"main"}],
 "panes":[{"pane":"4711:3", "name":"Fix the login", "dir":"/home/me/site/src", "place":"site", "root":"/home/me/site", "branch":"main", "in":"src",
           "tool":"claude", "hue":["#bb9af7","#7c4fc4"], "state":"blocked", "since":1766600000, "unseen":true, "msg":"May I run npm test?",
           "menu":{"options":["1. Yes","2. No"], "question":["Do you want to proceed?"], "labels":["Yes","No"]}},
          {"pane":"4711:4", "name":"Shell", "dir":"/home/me/site", …, "ran":"make", "runs":false, "code":2, "since":1766590000}]}
```

- `state` is `ok`, or why there are none: `closed` (S-term isn't running), `missing` (not installed),
  `old` (an S-term that can't do this yet), `off` (*Panes in S-viewer* is off in its settings).
- `folders` are good ones for a `new` pane.
- An agent has `tool` (`claude`, `codex`, `agy`), its colour on a dark and a light ground, and `state`:
  `idle`, `working`, `done`, `blocked`, `error`, or null when it says nothing.
- A shell has the line it runs or ran last, whether it still `runs`, and how it ended.

`screen`, for the open pane, when it changes:

```
{"t":"term", "is":"screen", "pane":"4711:4", "n":17, "epoch":3, "cols":48, "rows":36, "top":812, "first":0, "from":810,
 "cursor":[815,2,"bar"], "alt":false, "wheel":false, "tap":false, "held":true, "lines":[…]}
```

- **Lines have numbers** that stay with them as they move up. `top` is the screen's first line, `first`
  the oldest one there is. Only lines that changed are sent. From `from` on the phone then has them all;
  those between the last screen's `top` and `from` went by unsent, and what it has of them is old.
- **`epoch`** says which count that is. With another one everything from before is void: the size
  changed (long lines break elsewhere), or a full-screen program came or went.
- `alt`: a full-screen program. `wheel`, `tap`: it takes those. `cursor` (line, column, `block`, `bar` or
  `line`) is null when hidden. `held` is false once the pane was used at the PC and has its size there;
  anything the phone does with it, or `size`, takes it back.

A line is `[number, goes on in the next one (0 or 1), run, run, …]`, without blanks at its end. A run is
`[text]`, or `[text, colour, ground, style]`, or `[text, colour, ground, style, columns]` where a
character doesn't take one column. Colours: -1 is the theme's, 0 to 255 the terminal's palette, and from
`1<<24` on `0xRRGGBB`. Style adds up 1 bold, 2 faint, 4 italic, 8 underlined, 16 colours swapped, 32
struck out.

| `is` | with | |
|---|---|---|
| `back` | `pane`, `epoch`, `from`, `to`, `first`, `lines` | The older lines asked for. For an epoch that is over nothing comes |
| `opened` | `pane` | The `new` pane |
| `gone` | `pane` | The open one was closed (or isn't there) |
| `error` | `msg` | In words for the user |

When the connection is lost, the pane keeps the phone's size for a minute, for a phone that changes
networks.

### S-term's side

The host connects to each S-term window on `$XDG_RUNTIME_DIR/s-term/windows/PID.sock` and sends the
line `phone`. The answer is `{"t":"term","is":"ready","v":1,…}`, or `"is":"off"` and the end; an S-term
that can't do this yet just hangs up. From then on both sides send the messages above, a line each. The host
makes one list of all windows' panes (which is where `state` comes from), and passes the rest on to the
window it is for.

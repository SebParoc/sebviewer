# NIGHT.md — sebviewer, 14–15 December 2026

The working log of the overnight session. Read with GOALS.md (what we are going for) and
`~/overnight/RULES.md` + `~/overnight/prompts/sebviewer.md` (the rules and the first brief).
Times are from `date` (Peru, -05).

## Baseline (round 0, 18:40–19:00)
- Repo: Python host (`host/sebviewer_host`, ~1,700 lines, **no tests**, no linter config) + Kotlin app
  (`android/`). CI only builds the APK and the wheel.
- The Python host runs on the hidden screen (`night screen`): Mutter backend, `hello` 1920×1200, frames of
  ~21 KB at 1280×800 (`out/scratch/first.jpg`), no dialog. Banner lists LAN and Tailscale addresses.
- Phone app: `gradle assembleRelease lintRelease` — see the log entry below when it finishes.
- Environment set up: private venv `out/venv` (websockets 17.4, Pillow 12.3, zeroconf, mss); build packages
  installed (see `~/overnight/SYSTEM.md`); skill `rust-async-patterns` (wshobson/agents, 23.5K installs) read
  and added.

## Backlog
Ranked by what it is worth to the user; GOALS.md decides the order once it exists.
- [ ] PROTOCOL.md + recordings of the old host with a fake backend (protocol-tester, running)
- [ ] Capture path: PipeWire direct vs GStreamer, measured (rust-systems-engineer, running)
- [x] Security review (19:45, `out/security/threat-model.md`, probes in `out/security/probe/`). Measured on the
      old host: a handshake with `Origin: http://example.invalid` or `null` gets 101 + hello (browser pages can
      sign in); OkHttp 4.12 never sends Origin (RealWebSocket.kt:158-162, BridgeInterceptor.kt) → **rule: 403
      for any handshake carrying `Origin` or `Sec-WebSocket-Origin`**. Also measured: 100,000 scroll steps block
      Mutter 701 ms (+72 MB): scroll unbounded (server.py:364); 1.19 ms per typed char → a 1 MiB `text` types for
      ~21 min and survives disconnect; `--install-service` drops `--require-pin` (main.py:61); damaged
      config.json silently replaced (PIN + token lost); Fedora Workstation firewall zone lets 1025–65535 in.
- [ ] New host sign-in (security R1–R4, R7, R8): Origin 403; scroll ±50, text ≤65,536 chars; queued input of a
      client dropped on disconnect; pre-auth limits (10 s, 4 KiB, 32 pending/4 per addr, 8 clients, 1 MiB WS
      limits); lockout per IPv4 / IPv6 /64, 5 → 30 s doubling to 15 min, global cap for never-seen addresses,
      table ≤1,024; every refusal text contains "PIN" or "attempts" (the app's fatal test); config writes 0600 +
      fsync + rename, unparsable config kept as `.bad-<time>`; service unit keeps the flags.
- [ ] Owner's decision branch: PIN on by default (R6) + no-PIN only from private/link-local/Tailscale (R5).
- [ ] Old host one-liner: `serve(..., origins=[None])` refuses browser origins (verified by the security probe).
- [ ] Rust host core: server, sign-in, frames with ack window, input queue in order, clients, config, CLI,
      banner — replays every recording
- [ ] Mutter backend in Rust; then portal; then X11
- [ ] mDNS announcement identical to the old one
- [ ] Old host, seen while reading (to check, then fix in the new host):
  - capture that dies while a phone is connected (suspend, share ended) is only restarted when a *new*
    client connects: the phone keeps a frozen picture and input goes nowhere (`server.py` `_handle` →
    `_ensure_backend` only at sign-in)
  - **SHOWN 19:25: text loses characters on GNOME.** Through the old host's Mutter backend into
    gnome-text-editor (US layout): "Señor café ñandú à è ü ß € — “quotes” 😀 日本" arrived as
    "eor caf and quotes"; "Hello World ABC abc 123 !@#$%^&*()" as "ello World ABC…" (all else intact).
    Two bugs: every character with no key on the layout is silently dropped (accents, ñ, €, quotes, emoji,
    CJK), and the first key event of a session is lost. Pictures: `out/pictures/old-host-typing-*.jpg`.
    Scripts: `out/scratch/text.sh`, `text.py`. For a Spanish Gboard user this loses text every day.
  - stream settings (`cfg`) are global: one phone on Data saver changes every client
  - the last frame of an earlier session is sent to a new client before a fresh one
- [ ] Numbers old vs new: change→frame latency, idle and video CPU/RSS, start-up, slow and lossy link
- [ ] install.sh migration from the Python install; release workflow for x86-64 + aarch64; README
- [ ] H.264 negotiated at sign-in (stretch)

## Decisions
- 18:44 Installed the build packages the prompt names (+ `turbojpeg-devel`, `python3-evdev`) with weak deps
  off: 21 packages, nothing removed. Logged in SYSTEM.md.
- 18:55 Fake-backend contract and recordings live in `host/tests/protocol/` and are written in Python, so the
  same scenarios replay against both hosts; the Rust host will grow a hidden `--backend fake`.

## Log
- 18:40 Round 0 started: 17 h 19 min left, pace even (2–3 agents).
- 18:52 Started protocol-tester (PROTOCOL.md + recordings), rust-systems-engineer (capture spike), security-engineer (audit).
- 19:02 The security audit was stopped by the model's safeguards (its brief asked for a working attack page). Refused = answered: no attack demo tonight. Restarted narrower and defensive: what OkHttp's handshake sends, a raw handshake with/without `Origin` against the old host as the before picture, and the sign-in hardening design for the new host.
- 19:45 Security review back (see backlog). 19:47 Started remote-desktop-engineer on typing: first-key loss, dropped non-layout characters, layouts es/de/it, input design for the Rust host.

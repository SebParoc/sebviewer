# S-viewer

Your Linux PC on your Android phone: its screen, TeamViewer-style, and its terminals, made for the
phone. Two parts:

| Part | What it is | Get it |
|------|-----------|--------|
| **Android app** | Shows the PC's screen and sends taps, gestures and keys; shows S-term's terminals as text | Download `S-viewer-x.y.z.apk` from the [latest release](https://github.com/SebParoc/s-viewer/releases/latest) |
| **Linux host** | One small program that captures the screen and carries out the input (GNOME, other Wayland desktops, X11) | One-line installer below |

## Quick start

**On the PC**

```bash
curl -fsSL https://github.com/SebParoc/s-viewer/releases/latest/download/install-host.sh | bash
s-viewer-host
```

On GNOME the host uses Mutter's own remote desktop interface, so no dialog ever appears and the
PC can be controlled unattended, even after a suspend. On other Wayland desktops the first start
pops up the "share your screen" dialog: pick your monitor, allow remote interaction, press *Share*,
and it is remembered.
The host then prints something like:

```
  PIN : not required (run with --require-pin to enable)
  Port: 7788
  On this network:
    192.168.1.79     (wlp87s0f0)
  From anywhere (phone needs the Tailscale app, same account):
    100.67.200.39
```

**On the phone**

1. Install the APK from the [releases page](https://github.com/SebParoc/s-viewer/releases/latest)
   (Android asks once to allow installs from your browser / GitHub app).
2. Open S-viewer. PCs on the same Wi-Fi show up automatically; tap one, or type an address.
3. Tap **Screen** or **Terminal**. If you started the host with `--require-pin`, enter the PIN it
   printed; the terminal asks for it also without that ([why](#who-may-use-the-terminal)).

It was called SebViewer up to 0.10. The app updates in place and keeps your PCs, the host keeps your
PIN, and the `sebviewer-host` command still works after an update.

### From anywhere, not just the same Wi-Fi

Use [Tailscale](https://tailscale.com): a free private network between your own devices that
works from any Wi-Fi or mobile network, in any country, with no port forwarding. Traffic between
phone and PC is encrypted end to end (WireGuard), which matters because S-viewer itself speaks
plain WebSocket.

1. PC: `sudo dnf install tailscale && sudo tailscale up` (or the package for your distro), sign in.
2. Phone: install the Tailscale app from the Play Store and sign in with the **same account**.
   Leave the Tailscale VPN switched on.
3. `s-viewer-host` prints the PC's Tailscale name and address under *From anywhere*, e.g.
   `fedora-1.tail3a04e7.ts.net` / `100.67.200.39`. Type either one in the app and connect.
   After the first successful connection the PC stays in the list, so later it is one tap.

Tips for mobile data: pick *Data saver* or *Smooth* under *More* in the control panel. If the network
switches (Wi-Fi to 4G, tunnel, etc.) the app reconnects by itself a few times.

Do not forward port 7788 on your router instead; the PIN is the only protection on the
WebSocket, which is fine on a LAN or VPN but not on the open internet.

## Using the app

| Gesture | Action |
|---------|--------|
| Tap | Left click |
| Two quick taps | Double click |
| Long press | Right click |
| Two-finger tap | Right click |
| One finger drag | Move the pointer (hover) |
| Two-finger drag | Scroll |
| Pinch | Zoom in/out |
| Three-finger drag | Pan while zoomed |

The round button in the corner opens the control panel:

- **Keyboard** shows the phone keyboard (Gboard glide typing, voice input and autocorrect all
  work); everything you type goes to the PC. The picture keeps its size and moves, so the place you
  last touched stays in sight above the keyboard.
- **Trackpad** moves the pointer relative to your finger, like a laptop touchpad; a ring
  shows where the pointer is, and a zoomed picture follows it.
- **Drag** makes a one-finger drag hold the left button (move windows, select text).
- **Ctrl / Alt / Shift / Win**: tap one and the next key or click gets it; hold it down to lock it
  until you tap it again.
- Arrows, Esc, Tab, Enter, Backspace, Del, Home/End, PgUp/PgDn, volume and play/pause. **Fn** swaps
  them for F1-F12 and Print. Arrows, Backspace and the like repeat while held.
- **Paste** sends your phone's clipboard to the PC and presses Ctrl+V. Copying on the PC also
  puts the text on your phone's clipboard automatically, and vice versa when you return to the app.
- **Fit** resets the zoom.
- **More** has the picture presets (resolution and frame rate; use *Data saver* over mobile data),
  the gestures, and **Disconnect**.

The home screen lists PCs found on the Wi-Fi and PCs you connected to before, with a live
online/offline check; tap one to connect, hold it to see its address or forget it. The palette button
at the top changes the colours.

Bluetooth/USB keyboards attached to the phone also work, including Ctrl/Alt shortcuts.

A Bluetooth/USB mouse works like on the PC: the pointer follows it, dragging selects, right and
middle click and both wheels work. Its side buttons copy (back, Ctrl+C) and paste (forward,
Ctrl+V; the phone's clipboard is sent first if it has something new).

## The terminal

The terminals of [S-term](https://github.com/SebParoc/s-term) on your PC, as text the size of your
phone instead of a small picture of the screen. They are the same ones: start something at the desk,
look at it on the train, answer there, and go on at the desk. Everything runs on the PC, also while
its screen is locked.

- **The list** has what is open, by project: what each shell runs or how its last command ended, and
  what each agent (Claude, Codex) is at. A question an agent asks has its answers as buttons.
  *New terminal* opens a shell, Claude or Codex in a folder of your choice. If S-term isn't running,
  that starts it.
- **Writing**: write a line with all your keyboard can do (glide typing, dictation) and send it. For a
  shell nothing is corrected and Enter sends; for an agent it is a message, and the button sends.
  Tab completes what you wrote so far. Ctrl and Alt hold for the next key.
- **The keyboard button** at the left sends each key at once instead: for passwords, `vim`, `htop`. In
  a full-screen program that is how it starts.
- **Reading**: scroll with a finger, pinch for the text size (the terminal gets the columns that fit),
  hold to select, tap an address to open it. One like `localhost:3000` opens at the PC's address.
- While you use a terminal on the phone it has the phone's size. Type in it at the PC, or click its
  note there, and it has the window's again.

It needs an S-term from December 2026 or later, with *Panes in S-viewer* on (Settings › Terminal; it is
on from the start).

### Who may use the terminal

A terminal can do anything you can, so it is guarded more than the screen: it takes the PIN even
where the host needs none, except from your own devices on Tailscale. `s-viewer-host --show-pin`
prints the PIN; the phone asks for it once and keeps it.

## Host options

```
s-viewer-host --help
s-viewer-host --install-service     # start automatically at login (systemd user unit), with the
                                     # other options you give, e.g. --require-pin --fps 30
s-viewer-host --require-pin         # ask the phone for a PIN for the screen too (off by default)
s-viewer-host --show-pin            # print the PIN, --new-pin rotates it
s-viewer-host --reset-permissions   # ask the Wayland screen-share question again
s-viewer-host --backend x11         # force the X11 backend
s-viewer-host --fps 30 --quality 70 --max-width 1920
```

Config lives in `~/.config/s-viewer/config.json` (PIN and the Wayland restore token).
With `--require-pin`, five wrong PINs in a row lock that address out for 30 seconds, then longer
each time. Without it, anyone who can reach the port controls the PC, so keep the host on a trusted
LAN or Tailscale only. Web pages can't connect either way.

Clipboard sync is text only. It needs GNOME, a desktop with the Clipboard portal (recent KDE), or
`xclip` on X11 (there only from phone to PC). What a password manager copies stays on the PC.

On GNOME every character can be typed: accents, ñ, €, emoji. On other desktops only those on the
PC's keyboard layout (X11 has no such limit).

### Slow connections

The host measures how fast pictures reach the phone. When the link can't carry what you chose under
*Quality*, it sends lighter pictures while the screen moves and a sharper one once it is still. It
never sends more than you chose, so *Data saver* stays that small.

### Claude on your PC

Claude can look at the screen and use the mouse and keyboard through the running host, so you can
write or dictate "close the video and open my notes" from your phone. In Claude Code on the PC:

```
claude mcp add --scope user s-viewer -- s-viewer-host --mcp
```

- Each time Claude looks, a picture of the whole screen goes to Anthropic, with whatever is open.
- It is told to ask before it sends, buys, deletes, installs or closes unsaved work. That is an
  instruction, not a lock: Claude Code's own permission prompts are the lock, so think before you
  choose "always allow" for `act`.
- Touching the screen in the app stops what Claude is doing. So does stopping the host.
- It can't see or do anything while the PC is locked.
- Only programs of your own user on the PC can reach it, never the network.

### Requirements (host)

- PipeWire, which every current desktop has
- Wayland: GNOME, or a desktop with the RemoteDesktop portal (KDE Plasma)
- The ready-made program runs on x86-64 and ARM64 with Fedora 40, Ubuntu 24.04, Debian 13 or newer.
  Elsewhere build it with `cargo install --path host` (needs the PipeWire and libjpeg-turbo
  3 headers, and clang)

## Development

```
host/      the Linux host, in Rust: `cargo build --release` (see host/README.md)
android/   Gradle project, `gradle assembleRelease` (JDK 17, Android SDK 35)
```

Releases are built by GitHub Actions: push a tag like `v0.2.0` and the workflow builds the signed
APK and the host for x86-64 and ARM64 and attaches them to a GitHub release.

### Protocol

WebSocket on port 7788. The client sends `{"t":"auth","pin":"…"}`, then JSON input events
(`move`, `click`, `btn`, `scroll`, `key`, `text`, `cfg`) with pointer coordinates normalised to
0..1. The host streams JPEG frames as binary messages and expects an `{"t":"ack"}` per frame
(two frames in flight, a few more on a link with a long round trip), which also tells it how much
the link carries. With `"only":"term"` in `auth` it is about S-term's terminals instead, as text in
JSON. All of it is in [PROTOCOL.md](PROTOCOL.md).

## License

MIT

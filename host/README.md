# s-viewer-host

Linux side of [S-viewer](https://github.com/SebParoc/s-viewer): streams your screen to the
Android app and carries out the mouse and keyboard input it sends back.

```bash
curl -fsSL https://github.com/SebParoc/s-viewer/releases/latest/download/install-host.sh | bash
s-viewer-host            # prints your addresses
```

| Where | How |
| --- | --- |
| GNOME (Wayland) | Mutter's own remote desktop interface; no dialog, types any character |
| KDE and others (Wayland) | desktop portal; asks once which screen to share |
| X11 | XTEST and GetImage; `xclip` or `xsel` for the clipboard |

The app's terminal section shows the panes of [S-term](https://github.com/SebParoc/s-term): the host
finds S-term's windows by their sockets and passes on what they and the phone say (`src/term.rs`).

`s-viewer-host --mcp` gives Claude the screen of a running host (`src/claude.rs`, `src/mcp.rs`).

`src/` is the host. `sebviewer_host/` is the earlier Python one, kept for comparison;
`tests/protocol` runs the same conversations against both.

```bash
cargo build --release          # needs the PipeWire and libjpeg-turbo 3 headers, and clang
cargo test
cargo build --release --features fake --target-dir target/fake
python tests/protocol/harness.py replay --set rust --host target/fake/release/s-viewer-host
python tests/claude_tool.py target/fake/release/s-viewer-host
python tests/terminal.py target/fake/release/s-viewer-host
```

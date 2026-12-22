# gaVNC — Rust VNC Viewer for Windows

A fast, tabbed VNC Viewer built with `eframe` (`egui`), `tokio`, and `vnc-rs`.

## Features
- **Multi-Session Tabs** with live connection status badges and quick reconnect
- **Connection History & Aliases** with **Tiles** (last-screen preview thumbnails) or **Table** view, sorting (Last Connected, Most Frequent, Alias, Host), and Favorites
- **Address & Password Autocomplete** backed by **Windows Credential Manager** (`keyring`)
- **Bidirectional Clipboard Sharing** + **Paste as Keystrokes** for lock screens
- **Special Keys & Keyboard Grab** (`Ctrl+Alt+Del`, `Alt+Tab`, `Win`, sticky modifiers)
- **Scaling Modes** (Fit to Window, 1:1 Native, Stretch) and **Fullscreen** (`F11`)
- **View-Only Mode**, **Quality Presets**, **Screenshot Capture**, and **Connection HUD**

## Build & Run (Windows)
```powershell
cargo run --release
# Or launch directly into a host or saved alias:
cargo run --release -- 192.168.1.50:5900
```

## License
Licensed under the [MIT License](LICENSE) — © 2026 Łukasz Gawron.

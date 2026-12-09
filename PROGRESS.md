# Progress

## Milestone 1: Skeleton

**Built**
- Cargo project `genz`, Rust 1.100.1 (2024 edition).
- `src/main.rs`: full-screen borderless window (`GenZWindow`, an NSWindow subclass that can take keyboard focus), one `WKWebView` filling it, Dock and menu bar hidden while the app is in front.
- `src/config.rs`: reads `~/.config/genz/config.toml`. A missing file gives defaults; a broken file prints a warning and gives defaults.
- `config.example.toml`: sample config.

**Tested**
- `cargo build`, `cargo clippy --all-targets`: no warnings.
- `cargo test`: 3 config tests (empty file, `home_url` read, broken TOML is an error).
- Launched the release build in the background: the process starts and stays up.
- Live screen checks (screenshot, typing, copy/paste, Cmd+Tab, Cmd+Q, config change): **pending**.
  macOS denied `screencapture` and `osascript` keystrokes until the Claude app has Screen Recording and Accessibility permission.

**Changes from SPEC.md**
- Added a hidden menu bar with Quit (`Cmd+Q`) and Edit (undo, redo, cut, copy, paste, select all). Without it, a borderless full-screen app can't be quit, and copy/paste never reach the web view. Milestone 8 replaces it with the real shortcut layer.

**Memory cost**
- `objc2`, `objc2-foundation`, `objc2-app-kit`, `objc2-web-kit`: thin bindings to frameworks macOS already loads; about nothing extra at run time.
- `serde`, `toml`: parse the config once at startup; a few KB.
- Release binary: 677 KB. No background tasks.

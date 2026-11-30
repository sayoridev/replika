# REPLIKA

A fast, keyboard-first, rofi-inspired application launcher and command palette for Windows 10/11, written in Rust with a restrained retro-futuristic UI inspired by *SIGNALIS*.

## Goals
- Minimal RAM usage and ~0% CPU usage while idle
- Instant startup and low-latency fuzzy search
- Native Windows integration (system tray, global hotkey, user-level autostart)
- Built-in Settings and Log Viewer

## Build & Verify
```powershell
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo build --release
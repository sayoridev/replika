# REPLIKA

A fast, keyboard-first, `rofi`-inspired application launcher for Windows built in Rust (`edition = "2024"`), using `eframe`/`egui` (`glow`) and native Win32 APIs (`windows-sys`, `global-hotkey`, `tray-icon`) with a *SIGNALIS*-inspired dark/crimson interface.

## Development & Verification

```powershell
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo build --release
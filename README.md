# REPLIKA

A fast, keyboard-first, `rofi`-inspired application launcher for Windows built in Rust (`edition = "2024"`), using `eframe`/`egui` (`glow`) and native Win32 APIs (`windows-sys`, `global-hotkey`, `tray-icon`) with a *SIGNALIS*-inspired dark/crimson interface.

## Features

- **Start Menu & Shortcut Indexing**: Discovers `.lnk` and `.url` entries while filtering out uninstallers, documentation shortcuts, and system directories.
- **Fuzzy + Frecency Ranking**: Combines exact/prefix/substring/acronym matching with persistent TSV launch history (`history.tsv`) so frequently and recently used apps rise to the top.
- **Quick Commands**:
  - **Inline Calculator**: Evaluates arithmetic expressions (`2 + 3 * 4`, `(150 * 0.22) + 10`, or explicit `= ...`) with operator precedence and copies the result to the clipboard on `Enter`.
  - **Web Search Prefixes**: Supports `g `, `gh `, `yt `, and `ddg ` to open searches directly in the default browser.
- **Background Resident Mode**:
  - Global hotkey (`Alt+Space`, with `Ctrl+Alt+Space` fallback if busy) to toggle visibility from anywhere.
  - `Esc` or launching an item/URL hides the window while keeping the background process alive.
  - System tray icon with left-click toggle and a custom *SIGNALIS*-styled context menu (`OPEN` and `TERMINATE // QUIT`) on right-click.

## Development & Verification

```powershell
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo build --release
# QWEN.md — REPLIKA Technical Knowledge Base

## 1. Project Purpose & Non-Goals
**Purpose:** REPLIKA is a fast, keyboard-first, rofi-inspired application launcher and command palette for Windows 10/11, written entirely in Rust with a restrained, retro-futuristic SIGNALIS-inspired UI.

**Non-Goals:**
- No browser engine, WebView, Electron, or Tauri.
- No full-disk background indexing daemon.
- No heavy animations, GPU shaders, or telemetry.

## 2. Architecture Decisions & Rationale
- **UI Framework:** `egui` + `eframe` (`glow` OpenGL backend) — event-driven repainting (~0% idle CPU), easy custom styling, MIT/Apache-2.0.
- **Concurrency:** Native `std::thread` + `crossbeam-channel` instead of `tokio` to minimize binary size and startup latency.
- **Search Engine:** `nucleo-matcher` for low-latency fuzzy/substring matching.
- **Configuration:** TOML (`serde` + `toml`) stored in `%APPDATA%\replika\config.toml`.
- **Typography:** IBM Plex Mono (SIL Open Font License 1.1), loaded from user-configurable path with optional Cargo feature for embedding.

## 3. Planned Rust Crates & License Analysis
| Crate | Purpose | License |
| :--- | :--- | :--- |
| `eframe` / `egui` | Desktop UI & rendering | MIT / Apache-2.0 |
| `crossbeam-channel` | Worker thread communication | MIT / Apache-2.0 |
| `nucleo-matcher` | Fuzzy search matching | MPL-2.0 |
| `tray-icon` | Windows system tray | MIT / Apache-2.0 |
| `global-hotkey` | Win32 global hotkeys | MIT / Apache-2.0 |
| `winreg` | HKCU autostart registry key | MIT |
| `serde` / `toml` | Configuration persistence | MIT / Apache-2.0 |
| `tracing` / `tracing-subscriber` | Structured logging | MIT |

## 4. Windows Integration Strategy
- **Global Shortcut:** Win32 `RegisterHotKey` (event-driven, zero polling).
- **Tray Icon:** Native Win32 notification area icon with menu (Open, Settings, Logs, Autostart, Quit).
- **Autostart:** `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` (user-level, no UAC required).
- **Process Launching:** Detached process spawning via `std::process::Command` / Win32 `ShellExecuteW`.

## 5. Performance Requirements & Measurements
- **Targets:** Idle CPU ~0%, Idle RAM < 25 MB, Cold startup < 150 ms, Search latency < 10 ms.
- **Actual Measurements:** *Pending Phase 1 implementation.*

## 6. Logging Design
- Rolling log files in `%LOCALAPPDATA%\replika\logs\` with configurable max size and retention.
- In-memory ring buffer feeding the in-app Log Viewer (filter by level, search, copy, open folder, confirm-to-clear).

## 7. Build, Test & Release Workflow
- `cargo fmt --check`
- `cargo clippy --all-targets -- -D warnings`
- `cargo test`
- `cargo build --release`

## 8. Git Branching Strategy
- Primary branch: `main`
- Feature branches: `feat/<name>`, `fix/<name>`, `docs/<topic>`, `chore/<task>`
- Conventional Commits required.

## 9. Known Issues & Future Improvements
- *None yet (Phase 0).*
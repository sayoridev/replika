# ARCHITECTURE.md — REPLIKA Technical Knowledge Base

## 1. Project Purpose & Non-Goals
**Purpose:** REPLIKA is a fast, keyboard-first, rofi-inspired application launcher and command palette for Windows 10/11, written entirely in Rust by **meoowchan** with a restrained, retro-futuristic *SIGNALIS*-inspired UI.

**Non-Goals:**
- No browser engine, WebView, Electron, or Tauri.
- No full-disk background indexing daemon or file-system watcher threads.
- No heavy async runtimes (`tokio`), serialization frameworks (`serde`), or GPU shader pipelines.

## 2. Architecture Decisions & Rationale
- **UI Framework:** `egui` + `eframe` 0.31 (`glow` OpenGL backend with `default_fonts` only) — event-driven repainting, zero-allocation virtualized list rendering (`ScrollArea::show_rows`), and custom *SIGNALIS* dark/crimson monospace styling.
- **Concurrency & Event Wakeups:** Native `std::sync::mpsc` + atomics (`AtomicBool`, `AtomicI32`, `AtomicIsize`) driven directly by OS callbacks (`GlobalHotKeyEvent` and `TrayIconEvent`), eliminating polling threads and background timers.
- **Search & Ranking:** Custom lightweight fuzzy/substring scorer (`src/search.rs`) combined with persistent TSV frecency history (`history.tsv`).
- **Native Win32 Integration:** Direct Win32 FFI via `windows-sys` (`0.59`) for window concealment, Z-order/focus control, working-set memory trimming, and process launching.
- **Release Optimization:** Compiled with `opt-level = "z"`, `lto = "fat"`, `codegen-units = 1`, `panic = "abort"`, and `strip = true` for minimal binary footprint.

## 3. Rust Crates & License Analysis
| Crate | Version | Purpose | License |
| :--- | :--- | :--- | :--- |
| `eframe` (`egui`) | `0.31` | Desktop windowing & immediate-mode UI (`glow`, `default_fonts`) | MIT / Apache-2.0 |
| `global-hotkey` | `0.6` | Win32 global shortcut registration (`Alt+Space` / `Ctrl+Alt+Space`) | MIT / Apache-2.0 |
| `tray-icon` | `0.19` | Windows notification area icon & click events | MIT / Apache-2.0 |
| `windows-sys` | `0.59` | Native Win32 APIs (window styles, positioning, memory trim, shell launch) | MIT / Apache-2.0 |
| `winres` *(build)* | `0.1.12` | Embeds `packaging/replika.ico` and `meoowchan` version metadata into `.exe` | MIT |

## 4. Windows Integration & Zero-Idle Strategy
- **Background Startup:** Launches directly hidden in the system tray (`visible = false`, initial viewport position `[-32000.0, -32000.0]`) so no window flashes on boot or manual launch.
- **Window Concealment (`src/system.rs`):**
  - Uses `SetWindowLongPtrW` (`WS_EX_TOOLWINDOW | WS_EX_LAYERED`, stripping `WS_EX_APPWINDOW`) to keep REPLIKA out of the Taskbar and `Alt+Tab` switcher.
  - Hides by setting alpha to `0` (`SetLayeredWindowAttributes`) and moving off-screen to `(-32000, -32000)` via `SetWindowPos(..., HWND_BOTTOM, ...)`.
  - **Why not `ShowWindow(SW_HIDE)` or `ViewportCommand::Visible(false)`?** In `eframe 0.31` / `winit` on Windows, hiding the native HWND causes `eframe` to skip `App::update()` before consuming the final repaint, leaving the event loop spinning in `ControlFlow::Poll` without VSync (~25–30% CPU). Keeping the HWND logically visible off-screen allows `egui` to finish the frame and block in kernel `GetMessageW` (`ControlFlow::Wait` = **0% CPU**).
- **Repaint Suppression (`src/ui/mod.rs`):** Cursor blinking (`text_cursor.blink = false`) and UI animations (`animation_time = 0.0`) are disabled, and focus is requested once on open (`needs_focus`) rather than every frame.
- **Memory Trimming:** Every hide transition calls `SetProcessWorkingSetSizeEx(GetCurrentProcess(), usize::MAX, usize::MAX, 0)` to release unused pages back to Windows.
- **Global Shortcut & Tray Menu:** `Alt+Space` (with `Ctrl+Alt+Space` fallback) toggles visibility; left-click on the tray icon toggles the launcher, while right-click resizes and repositions the window into a compact *SIGNALIS*-styled `REPLIKA // SYS` popup menu (`OPEN` / `TERMINATE // QUIT`).
- **Process Launching:** Detached execution via `cmd /C start` / `ShellExecuteW` without blocking the UI thread.

## 5. Performance Measurements (Release Build)
- **Idle CPU (hidden in tray):** `~0.0%`
- **Idle RAM (hidden in tray, trimmed):** `~2.5 MB`
- **Active RAM (launcher open):** `~13–15 MB`
- **Cold Startup:** `< 100 ms`

## 6. Build, Packaging & Release Workflow
1. **Format, Lint & Test:**
   - `cargo fmt --check`
   - `cargo clippy --all-targets -- -D warnings`
   - `cargo test`
2. **Release Binary (`meoowchan` metadata + embedded icon):**
   - `cargo build --release` -> `target/release/replika.exe`
3. **Windows Installer (Inno Setup 6):**
   - `ISCC.exe .\packaging\replika.iss` -> `target/installer/REPLIKA-Setup-0.1.0.exe`

## 7. Git Branching & Commit Convention
- Primary branch: `main`
- Feature/fix branches: `feat/<name>`, `fix/<name>`, `perf/<name>`, `docs/<topic>`
- Conventional Commits required (`feat:`, `fix:`, `perf:`, `docs:`, `chore:`).

## 8. Roadmap & Next Priorities
See `TODO.md` for the full backlog. Immediate priorities:
1. Open on the monitor currently containing the mouse cursor (`GetCursorPos` + `MonitorFromPoint` + `GetMonitorInfoW`).
2. Auto-dismiss on outside click (`focused_once` pattern on the main launcher viewport).
3. On-demand index reload via `F5` or `:reload`.
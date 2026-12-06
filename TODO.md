# REPLIKA — Roadmap & TODO

Focus: keep REPLIKA blazing-fast, minimal in RAM/binary size, zero-CPU in idle, and sharp in keyboard ergonomics.

## Completed

- [x] **Sub-millisecond Fuzzy Search & Launch History**: subsequence/initials matching with frecency persistence (`history.tsv`).
- [x] **Global Hotkey (`Alt+Space`) & System Tray**: event-driven tray with dynamic accent icon, custom keyboard-navigable menu, and autostart toggle.
- [x] **Multi-Monitor Cursor-Aware Centering**: opens centered on the monitor containing the cursor with crisp DPI scaling.
- [x] **Built-in Commands**: calculator (`=`, arithmetic) and web search prefixes (`g`, `gh`, `yt`, `ddg`).
- [x] **Run as Administrator**: `Ctrl+Enter` launches selected item elevated (`runas`).
- [x] **In-App System Log Viewer**: ring-buffered `[INF]/[WRN]/[ERR]` log viewer accessible from the tray (`VIEW LOGS`) with filtering, tail toggle, copy, and clear.
- [x] **System & Power Commands (`:` / `!` prefix)**:
  - `:lock` (LockWorkStation), `:sleep` (suspend), `:restart`, `:shutdown`, `:settings` (`ms-settings:`), `:config`, `:reload`.
  - Keep everything zero-allocation and instant, no confirmation bloat for non-destructive commands.
- [x] **Window Switcher Mode (`w ` prefix or `Tab`)**:
  - Enumerate visible top-level Windows (`EnumWindows` + `GetWindowTextW` + process name) on demand when triggered.
  - Fuzzy-filter open windows and jump to them via `SetForegroundWindow` / `ShowWindow(SW_RESTORE)` on `Enter`.
- [x] **UI Micro-Polish (Keep It Brutalist & Fast)**:
  - Subtle mode badge in header (`[MODE: APPS]`, `[MODE: WIN]`, `[MODE: CLIP]`, `[MODE: SYS]`, `[MODE: CALC]`, `[MODE: WEB]`).
  - Dynamic footer hint that adapts to the active mode.
  - Crisp 2px accent selection marker + subtle border flash on copy/reload feedback (zero continuous animation cost).
- [x] **Lightweight Config File (`%APPDATA%\replika\config`)**:
  - Simple key=value format (no heavy `serde`/`toml` crates to keep binary tiny and compile fast).
  - Configurable hotkey (e.g., `hotkey = Alt+Space` or `Ctrl+Space`), extra index directories (`extra_dir = ...`), and custom web search prefixes (`web.rs = https://doc.rust-lang.org/std/?search={query}`).
  - Reload config on `F5` / `:reload` without restarting.
- [x] **Calculator & Quick-Action Polish**:
  - Support percentages (`200 + 15%`), hex/binary conversions (`0xff to dec`, `42 to hex`), and common unit conversions (`10 km to mi`, `72 f to c`).
  - Auto-copy result on `Enter` and dismiss immediately (with a secondary shortcut like `Shift+Enter` to copy without closing).
- [x] **Frecency Decay & Pinning**:
  - Decay older entries in `history.tsv` gradually over time so recent habits win over stale launches.
  - Pin/unpin favorite entries to the top (`Ctrl+P`).
- [x] **PATH Executables & Custom Aliases**:
  - Optional indexing of executables in `%PATH%` (gated by a config flag like `index_path = true` to avoid noise).
  - Custom aliases in config (`alias.term = wt.exe`, `alias.notes = C:\...`).
- [x] **Single-Instance Guard**:
  - Create a named Win32 mutex (`CreateMutexW`) on startup so launching `replika.exe` a second time wakes the running instance instead of spawning a duplicate tray icon and failing hotkey registration.
- [x] **Detect Microsoft Store Apps**:
  - Detect and launch apps installed via the Microsoft Store.
- [x] **Window Switcher Quick Actions**:
  - Allow closing a selected window directly from `w ` mode with `Ctrl+W` or `Delete` (`PostMessageW(..., WM_CLOSE, 0, 0)`).
- [x] **Clipboard History Mode (`c ` / `cb `)**:
  - Lightweight in-memory ring buffer (last 15–20 text entries) using `AddClipboardFormatListener` (event-driven, 0% CPU in idle).
  - Fuzzy search + `Enter` to paste/copy selected entry.

## TODO — Next Release

- [ ] **Reveal File Location (`Ctrl+Shift+Enter`)**:
  - Resolve `.lnk` shortcut targets on demand (via `IShellLinkW`) or locate `.exe` paths and open File Explorer with the file highlighted (`explorer.exe /select,"path"`).
- [ ] **Force Kill Process in Window Switcher (`Ctrl+K` / `Ctrl+Shift+Delete` in `w ` mode)**:
  - Terminate unresponsive windows immediately via `GetWindowThreadProcessId` + `OpenProcess(PROCESS_TERMINATE)` + `TerminateProcess`.
- [ ] **Quick Item Inspection (`Alt+Enter` / `Ctrl+I`)**:
  - Display a compact status/overlay readout for the selected entry (resolved executable path, launch arguments, PID in `w ` mode, or frecency launch count).
- [ ] **Numeric Quick Launch (`Alt+1` .. `Alt+9`)**:
  - Show subtle `1..9` index markers on top visible rows and launch the corresponding entry directly via `Alt+<number>`.
- [ ] **System Uptime Command (`:uptime`)**:
  - Add `:uptime` to `:` system commands using `GetTickCount64` to display and copy current system uptime.
- [ ] **New App icon**: just a new app icon

## Possible Features & Future Releases

- [ ] **Always-on-Top Window Toggle (`Ctrl+T` in `w ` mode)**:
  - Pin or unpin the selected window above other windows via `SetWindowPos` (`HWND_TOPMOST` / `HWND_NOTOPMOST`).
- [ ] **Reset Frecency Entry (`Shift+Delete`)**:
  - Remove or reset a selected item's launch score in `history.tsv` directly from the results list.
- [ ] **Custom Config & Theme DSL**:
  - Design a zero-dependency custom configuration and theming language for palettes, layout rules, and behavior overrides.
- [ ] **Lightweight Plugin System** *(depends on Custom Config & Theme DSL)*:
  - Script/subprocess mode (`stdout` protocol) configured via the custom DSL to extend REPLIKA with external modes on demand.

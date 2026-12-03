# REPLIKA — TODO

## Completed

- [x] **Phase 1 — Core UI & Layout**: `eframe`/`egui` (`glow`) window with *SIGNALIS*-inspired dark and crimson monospace styling, search input, and scrollable result list.
- [x] **Phase 2 — Indexing & Fuzzy/Frecency Ranking**: Start Menu `.lnk`/`.url` indexing with noise filtering and persistent `history.tsv` frecency scoring.
- [x] **Phase 3 — Keyboard Navigation**: `ArrowUp`/`ArrowDown`, `PageUp`/`PageDown`, `Home`/`End`, `Enter` to launch, and `Esc` to dismiss.
- [x] **Phase 4 — Quick Commands**: Inline arithmetic calculator with clipboard copy and `g` / `gh` / `yt` / `ddg` browser search prefixes.
- [x] **Phase 5 — Global Hotkey, Background Persistence & Custom Tray Menu**:
  - Global `Alt+Space` hotkey registration (with `Ctrl+Alt+Space` fallback).
  - Background persistence via native Win32 layered off-screen concealment (`WS_EX_TOOLWINDOW | WS_EX_LAYERED`, alpha `0`/`255`, working-set trimming).
  - System tray icon with left-click toggle and custom *SIGNALIS*-styled menu (`OPEN` and `TERMINATE // QUIT`).
- [x] **Keyboard Navigation in Tray Menu**: `ArrowUp`/`ArrowDown`, `Enter`, and `Esc` supported inside the custom tray menu (`src/ui/mod.rs`).
- [x] **Idle CPU & Repaint Audit**: Off-screen layered concealment with disabled cursor blink and animations keeps idle CPU at ~0.0% until triggered by hotkey or tray interaction.
- [x] **Icon Embedding (`winres`), Release Build & Installer**: Embedded `packaging/replika.ico` via `build.rs` and `winres`, verified release build, and compiled `target/installer/REPLIKA-Setup-0.1.0.exe` via Inno Setup.
- [x] **Native Launcher Ergonomics & Behavior**:
  - **Open on the cursor's monitor**: Centers REPLIKA inside the work area (`rcWork`) of the monitor containing the mouse cursor via `GetCursorPos` + `MonitorFromPoint` + `GetMonitorInfoW`.
  - **Auto-dismiss on outside click**: Automatically hides the launcher on focus loss using the `focused_once` pattern (with tray-click blur toggle guard).
  - **On-demand index reload (`F5` & `:reload`)**: Rescans Start Menu entries via `load_items()` without restarting the process.
- [x] **Log View**: Add a button on the tray icon for view logs from the application.
- [x] **Color scheme based on Windows settings**: Check the Windows accent color, and make the application follow that color.
- [x] **Pre-computing name_lower and description_lower in LauncherItem**: Eliminating .to_lowercase() allocations and temporary Vec<char> buffers while typing removes even those small random CPU spikes when typing fast.
- [x] **Avoiding path.is_dir() in indexer.rs**: Replacing it with entry.file_type().is_ok_and(|ft| ft.is_dir()) cuts filesystem calls in half during the initial Start Menu scan.
- [x] **Window Switcher (`w ` prefix or `Tab`)**: Enumerates visible top-level windows on demand via `EnumWindows` + `GetWindowTextW`, filters by window title or process name, restores minimized windows (`SW_RESTORE`), and activates with `SetForegroundWindow`.
- [x] **System Commands / Power Menu (`:` or `!` prefix)**: Integrates `:lock` (`LockWorkStation`), `:sleep` (`SetSuspendState`), `:restart`, `:shutdown`, `:settings` (`ms-settings:`), and `:reload` into `QuickAction`.
- [x] **SIGNALIS-style visual feedback**: Small theme-consistent details (e.g., a mode indicator in the top-right like [MODE: APPS] / [MODE: WIN] / [MODE: SYS], or a brief flash on the red border when copying a math result to the clipboard) add strong personality at zero cost.
- [x] **Autostart with Windows**: Tray menu toggle (`AUTOSTART [ON/OFF]`) backed by `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`.
- [x] **Run as Administrator (`Ctrl+Enter`)**: Launches the selected application or shortcut with elevated privileges via `ShellExecuteW` (`"runas"` verb).
- [ ] - [x] **Lightweight config file (`%APPDATA%\replika\config`)**: Zero-dependency `key = value` parser supporting custom global hotkeys, extra indexed folders (`extra_dir` / `extra_dirs` with `%ENV%` expansion), custom web search prefixes (`web.<prefix>`), and live reload via `F5` / `:reload` (plus `:config` to open the file).

## TODO
## TODO

- [ ] **Calculator & Quick-Action Polish**:
  - Support percentages (`200 + 15%`), hex/binary conversions (`0xff to dec`, `42 to hex`), and common unit conversions (`10 km to mi`, `72 f to c`).
  - Auto-copy result on `Enter` and dismiss immediately (with a secondary shortcut like `Shift+Enter` to copy without closing).
- [ ] **Clipboard History Mode (`c ` or `cb ` prefix)**:
  - Lightweight in-memory ring buffer (e.g. last 15–20 text entries) listened to on demand via Win32 `AddClipboardFormatListener` (zero polling, 0% idle CPU) to paste or re-copy recent snippets.
- [ ] **PATH Executables & Custom Aliases**:
  - Optional indexing of `.exe` binaries in `PATH` (behind a config flag `index_path = true`) and user-defined command aliases in `%APPDATA%\replika\config` (e.g. `alias.term = wt.exe`).
- [ ] **Window Switcher Quick Actions**:
  - Close the selected window directly from `w ` mode via `Ctrl+W` or `Delete` (`PostMessageW(hwnd, WM_CLOSE, 0, 0)`).
- [ ] **Frecency Decay & Pinning**:
  - Time-based decay on `history.tsv` entries so recently used apps surface faster, plus `Ctrl+P` to pin favorite entries at the top.
- [ ] **Single-Instance Guard**:
  - Named Win32 mutex (`CreateMutexW`) at startup so launching `replika.exe` a second time signals the existing instance to open instead of spawning a duplicate tray process.

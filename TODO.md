# REPLIKA — TODO

## Completed

- [x] **Phase 1 — Core UI & Layout**: `eframe`/`egui` (`glow`) window with *SIGNALIS*-inspired dark and crimson monospace styling, search input, and scrollable result list.
- [x] **Phase 2 — Indexing & Fuzzy/Frecency Ranking**: Start Menu `.lnk`/`.url` indexing with noise filtering and persistent `history.tsv` frecency scoring.
- [x] **Phase 3 — Keyboard Navigation**: `ArrowUp`/`ArrowDown`, `PageUp`/`PageDown`, `Home`/`End`, `Enter` to launch, and `Esc` to dismiss.
- [x] **Phase 4 — Quick Commands**: Inline arithmetic calculator with clipboard copy and `g` / `gh` / `yt` / `ddg` browser search prefixes.
- [x] **Phase 5 — Global Hotkey, Background Persistence & Custom Tray Menu**:
  - Global `Alt+Space` hotkey registration (with `Ctrl+Alt+Space` fallback).
  - Background persistence via native Win32 `ShowWindow` (`SW_HIDE` / `SW_RESTORE` / `SW_SHOW` / `SetForegroundWindow`).
  - System tray icon with left-click toggle and custom *SIGNALIS*-styled menu (`OPEN` and `TERMINATE // QUIT`).
- [x] **Keyboard Navigation in Tray Menu**: `ArrowUp`/`ArrowDown`, `Enter`, and `Esc` supported inside the custom tray menu (`src/ui/mod.rs`).
- [x] **Idle CPU & Repaint Audit**: Native `SW_HIDE` window concealment keeps the UI idle until triggered by hotkey or tray interaction.
- [x] **Icon Embedding (`winres`), Release Build & Installer**: Embedded `packaging/replika.ico` via `build.rs` and `winres`, verified release build, and compiled `target/installer/REPLIKA-Setup-0.1.0.exe` via Inno Setup.

## TODO
- [ ] **Log View**: Add a button on the tray icon for view logs from the application.
- [ ] **Color scheme based on Windows settings**: Check the Windows accent color, and make the application follow that color.
- [ ] **Open on the cursor's monitor**: Currently, the window always centers on the primary monitor. Using GetCursorPos + MonitorFromPoint + GetMonitorInfoW (already available in windows-sys) makes Replika appear on the exact screen where you are looking and working.
- [ ] **Auto-dismiss on outside click**: If you open Replika and click on another window without pressing Esc, it currently stays open. Replicating the focused_once logic you already used in TrayMenu makes it close immediately when it loses focus.
- [ ] **Quick :reload command (or F5)**: Since indexing is rightfully a one-time operation at startup to keep CPU usage at zero, being able to press F5 or type :reload to rerun load_items() avoids having to close and reopen the process after installing a new app.
- [ ] **Pre-computing name_lower and description_lower in LauncherItem**: Eliminating .to_lowercase() allocations and temporary Vec<char> buffers while typing removes even those small random CPU spikes when typing fast.
- [ ] **Avoiding path.is_dir() in indexer.rs**: Replacing it with entry.file_type().is_ok_and(|ft| ft.is_dir()) cuts filesystem calls in half during the initial Start Menu scan.
- [ ] **Window Switcher (e.g., w  prefix or Tab)**: Rofi is famous for switching between open windows on the fly. With EnumWindows + GetWindowTextW + SetForegroundWindow (all lightweight Win32 APIs, zero external crates), you can list open windows only when typing w  and bring them to the foreground by pressing Enter.
- [ ] **System Commands / Power Menu (e.g., : or ! prefix)**: Quick entries like :lock (LockWorkStation), :sleep (SetSuspendState), :restart, :shutdown, or :settings (opens ms-settings:). These integrate directly into your existing QuickAction system.
- [ ] **Run as Administrator (Ctrl+Enter)**: Allowing the selected item to launch with elevated privileges (via ShellExecuteW with the "runas" verb) is one of the most convenient features on Windows for terminals and dev tools.
- [ ] **Lightweight config file (config.toml or simple key=value)**: Without pulling in serde (which increases compile times and bloats the binary), you can read a minimal plain-text file in %APPDATA%\replika\config to customize the global hotkey, extra folders to index, or custom web prefixes (g, gh, yt, etc.).
- [ ] **Autostart with Windows**: An option in the tray menu (AUTOSTART [ON/OFF]) that creates or removes the registry key under HKCU\Software\Microsoft\Windows\CurrentVersion\Run.
- [ ] **SIGNALIS-style visual feedback**: Small theme-consistent details (e.g., a mode indicator in the top-right like [MODE: APPS] / [MODE: WIN] / [MODE: SYS], or a brief flash on the red border when copying a math result to the clipboard) add strong personality at zero cost.
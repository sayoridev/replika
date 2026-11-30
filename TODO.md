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
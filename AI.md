Stiamo continuando lo sviluppo di **REPLIKA** (attualmente alla **v0.3.0**), un application launcher per Windows in Rust (`edition = "2024"`), ispirato a `rofi` con UI brutalista stile *SIGNALIS*.

### Vincoli architetturali e filosofici (inderogabili)
1. **Zero bloat & binario minuscolo**: nessuna dipendenza pesante (`serde`, `toml`, `tokio`, `reqwest`, ecc.). Il profilo `release` usa `opt-level = "s"`, `lto = "fat"`, `codegen-units = 1`, `panic = "abort"`, `strip = true`. Preferiamo parser custom minimali e chiamate dirette alle Win32 API tramite `windows-sys = "0.59"`.
2. **0% CPU in idle & RAM minima**: l'app vive nascosta nella system tray ed è 100% event-driven (hotkey globale, eventi tray, `WM_CLIPBOARDUPDATE`, `WM_APP`). Quando viene nascosta, riduce il working set con `SetProcessWorkingSetSizeEx` e non esegue loop di repaint continui (`animation_time = 0.0`).
3. **Keyboard-first**: ogni modalità e azione deve essere navigabile ed eseguibile istantaneamente da tastiera.
4. **Lingua**: rispondiamoci in italiano, ma codice, commenti, `TODO.md`, `README.md` ed eventuali release notes devono essere in **inglese**.

### Stack e struttura attuale (`v0.3.0`)
- **Dipendenze**: `eframe = "0.31"` (`glow`, `default_fonts`), `global-hotkey = "0.6"`, `tray-icon = "0.19"`, `windows-sys = "0.59"`, `winres = "0.1.12"`.
- **Moduli in `src/`**:
  - `main.rs`: avvio windowless + `SingleInstanceGuard` (`CreateMutexW` su `Local\REPLIKA_SINGLE_INSTANCE_MUTEX` + wake via `WM_APP + 0x42`).
  - `system.rs`: `SystemIntegration`, hotkey globale, tray icon con accent color dinamico di Windows, autostart (`HKCU\...\Run`), enumerazione/focus/chiusura finestre (`EnumWindows`, `WM_CLOSE`), listener clipboard event-driven (`AddClipboardFormatListener` + ring buffer in memoria da 20 voci testuali).
  - `indexer/mod.rs`: indicizzazione Start Menu (`.lnk`/`.url`), `extra_dir`, eseguibili `%PATH%` opzionali (`index_path = true`), alias custom da config (`alias.<nome> = <target>`), app Microsoft Store UWP/MSIX (`AppModel` + `AppxManifest.xml` + `SHLoadIndirectString` + `shell:AppsFolder\<AUMID>`).
  - `launcher/mod.rs`: esecuzione `Command`, `Shortcut`, `StoreApp` e avvio elevato (`Ctrl+Enter` -> `runas`).
  - `commands/mod.rs`: calcolatrice (`=`, precedenze, parentesi, percentuali, conversioni hex/bin e unità di misura), web search (`g`, `gh`, `yt`, `ddg` + prefissi custom `web.<prefix>`), comandi di sistema (`:` / `!`: `:lock`, `:sleep`, `:restart`, `:shutdown`, `:settings`, `:config`, `:reload`).
  - `search/mod.rs` & `history/mod.rs`: fuzzy matching sub-millisecondo con frecency decay persistita in `history.tsv` e pinning (`Ctrl+P`).
  - `config/mod.rs`: config key=value minimale in `%APPDATA%\replika\config` ricaricabile a caldo (`F5` / `:reload`).
  - `theme/mod.rs`: tema scuro brutalista con lettura accent color DWM/Windows.
  - `loggers/mod.rs`: ring buffer log `[INF]/[WRN]/[ERR]` consultabile dalla tray (`VIEW LOGS`).
  - `ui/mod.rs`: UI `egui` con mode badge (`[MODE: APPS]`, `[MODE: WIN]`, `[MODE: CLIP]`, `[MODE: SYS]`, `[MODE: CALC]`, `[MODE: WEB]`), hint dinamici nel footer e border flash su feedback.

### Come lavoriamo
- Quando modifichi un file, fornisci sempre **l'intero contenuto aggiornato del file** pronto da incollare (niente diff parziali, tranne patch di 1-2 righe banali), mantenendo i test unitari nel modulo `#[cfg(test)]`.
- Prima di considerare chiusa una feature, verifichiamo sempre con:
  `cargo fmt; if ($?) { cargo clippy --all-targets -- -D warnings; if ($?) { cargo test } }`

### Obiettivo di questa sessione
Definiamo insieme la roadmap per la **v0.4.0** (aggiornando `TODO.md`) e iniziamo a implementare le nuove funzionalità una per una. Dimmi da cosa vuoi partire o proponi le idee migliori per la v0.4.0!
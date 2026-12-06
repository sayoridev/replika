Stiamo lavorando su **REPLIKA**, un launcher minimalista e ad alte prestazioni per Windows scritto in **Rust** (`https://github.com/sayoridev/replika`, directory locale `E:\code\REPLIKA`).

### Regole di collaborazione
- Rispondi sempre in **italiano**, mantenendo **codice, stringhe UI, log e messaggi di commit in inglese**.
- Prima di considerare completata qualsiasi modifica, verifica che passino senza errori o warning:
  - `cargo fmt --check`
  - `cargo clippy --all-targets -- -D warnings`
  - `cargo test`
- Aggiorna `TODO.md` spostando le task completate nella sezione `## Completed`.

### Vincoli architetturali (fondamentali)
1. **Zero dipendenze superflue / pesanti**: non introdurre `serde`, `toml`, `regex` o crate pesanti che aumentano i tempi di compilazione e la dimensione del binario. Usa parser leggeri in Rust puro e API Win32 dirette tramite `windows-sys`.
2. **0% CPU in idle e impronta minima**: quando nascosta, la finestra rimane off-screen (`-32000, -32000`) con `WS_EX_TOOLWINDOW | WS_EX_LAYERED` (alpha 0) e trimming della memoria tramite `SetProcessWorkingSetSizeEx`. Evita loop o repaint continui quando l'app non è visibile.
3. **Stile UI**: tema scuro ad alto contrasto ispirato a terminali/HUD tecnici, font monospace, accent color sincronizzato dinamicamente con il registro DWM di Windows.

### Stack e struttura del progetto
- **Crate principali (`Cargo.toml`)**: `eframe = "0.31.1"` (`egui`), `global-hotkey = "0.6.4"`, `tray-icon = "0.19.3"`, `windows-sys = "0.59"`.
- **Moduli in `src/`**:
  - `main.rs`: avvio viewport borderless always-on-top nascosto nella system tray.
  - `ui/mod.rs`: `ReplikaApp`, palette principale, modalità window switcher (`w ` o `Tab`), comandi di sistema (`:` / `!`), menu tray custom e log viewer integrato.
  - `system.rs`: integrazione Win32 (hotkey globale con reload live, tray icon, posizionamento sul monitor del cursore, enumerazione/attivazione finestre, autostart su `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`).
  - `indexer/mod.rs`: indicizzazione Start Menu (`.lnk`, `.url`) + cartelle extra configurate (`.lnk`, `.url`, `.exe`, `.bat`, `.cmd`).
  - `launcher/mod.rs`: avvio standard (`Enter`) e avvio elevato come Amministratore (`Ctrl+Enter` tramite `ShellExecuteW` con verbo `"runas"`).
  - `commands/mod.rs`: calcolatrice inline (parser a discesa ricorsiva), ricerche web (`g`, `gh`, `yt`, `ddg` + prefissi custom) e comandi di sistema (`:lock`, `:sleep`, `:settings`, `:config`, `:reload`, `:restart`, `:shutdown`).
  - `config.rs`: parser `key = value` zero-dipendenze per `%APPDATA%\replika\config` (`hotkey`, `extra_dir`/`extra_dirs` con espansione `%ENV%`, `web.<prefix>`).
  - `theme.rs`: lettura colore accento Windows dal registro e generazione palette dark.
  - `history.rs`: frequenza/recenza dei lanci (formato TSV testuale).
  - `loggers.rs`: ring buffer in memoria per i log di sistema.
- **Packaging**: script Inno Setup in `.\packaging\replika.iss` (output in `.\target\installer\`).

### Stato attuale (v0.2.0)
Tutte le funzionalità fino alla **v0.2.0** sono implementate (launcher, fuzzy search con history, window switcher, calcolatrice, web search, comandi di sistema, theme sync, log viewer, autostart da tray menu, `Ctrl+Enter` Run as Admin, file di configurazione `%APPDATA%\replika\config` con reload `F5`).
*(Nota: al primo step controlla rapidamente `git status` e che `version = "0.2.0"` sia allineato in `Cargo.toml` se non è già stato committato).*

### Prossimo obiettivo
[INSERISCI QUI LA PROSSIMA FEATURE DA IMPLEMENTARE DAL TODO.MD O IL PROBLEMA DA RISOLVERE]
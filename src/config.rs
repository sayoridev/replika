use std::env;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use global_hotkey::hotkey::{Code, HotKey, Modifiers};

use crate::commands::WebSearchEngine;
use crate::loggers;

const DEFAULT_CONFIG_TEMPLATE: &str = "\
# REPLIKA Configuration File
# Reload anytime inside REPLIKA with F5 or :reload (open this file with :config)

# Global shortcut to toggle REPLIKA (default: Alt+Space)
# Modifiers: Alt, Ctrl, Shift, Win
# Examples: Alt+Space, Ctrl+Space, Ctrl+Alt+Space, Win+Shift+R, Alt+F12
# hotkey = Alt+Space

# Extra directories to index (.lnk, .url, .exe, .bat, .cmd)
# You can repeat `extra_dir` on multiple lines or separate paths with `;`
# Environment variables like %USERPROFILE% and %LOCALAPPDATA% are expanded automatically
# extra_dir = %USERPROFILE%\\Desktop
# extra_dir = C:\\Tools

# Index .exe binaries found in %PATH% (default: false)
# index_path = true

# Custom command aliases (supports executables, arguments, files, folders, and URLs)
# alias.term = wt.exe
# alias.notes = %USERPROFILE%\\Documents\\notes.md

# Custom web search prefixes (use {query} as placeholder, or omit to append at the end)
# Built-in defaults (g, gh, yt, ddg) can also be overridden here
# web.w = https://en.wikipedia.org/w/index.php?search={query}
# web.rs = https://doc.rust-lang.org/std/?search={query}
";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomAlias {
    pub name: String,
    pub target: String,
}

#[derive(Debug, Clone, Default)]
pub struct AppConfig {
    pub hotkey: Option<(HotKey, String)>,
    pub extra_dirs: Vec<PathBuf>,
    pub web_searches: Vec<WebSearchEngine>,
    pub index_path: bool,
    pub aliases: Vec<CustomAlias>,
}

impl AppConfig {
    pub fn config_path() -> Option<PathBuf> {
        let appdata = env::var_os("APPDATA")?;
        let dir = PathBuf::from(appdata).join("replika");
        let primary = dir.join("config");
        if primary.exists() {
            return Some(primary);
        }
        let toml_alt = dir.join("config.toml");
        if toml_alt.exists() {
            return Some(toml_alt);
        }
        Some(primary)
    }

    pub fn ensure_config_file() -> io::Result<PathBuf> {
        let path = Self::config_path().ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                "APPDATA environment variable is not set",
            )
        })?;

        if !path.exists() {
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::write(&path, DEFAULT_CONFIG_TEMPLATE)?;
            loggers::info(
                "CFG",
                format!("Created default config file at {}", path.display()),
            );
        }

        Ok(path)
    }

    pub fn load_or_create() -> Self {
        let path = match Self::ensure_config_file() {
            Ok(p) => p,
            Err(err) => {
                loggers::warn("CFG", format!("Unable to initialize config file: {err}"));
                return Self::default();
            }
        };

        let content = match fs::read_to_string(&path) {
            Ok(c) => c,
            Err(err) => {
                loggers::warn(
                    "CFG",
                    format!("Failed to read config '{}': {err}", path.display()),
                );
                return Self::default();
            }
        };

        let cfg = Self::parse(&content);
        loggers::info(
            "CFG",
            format!(
                "Loaded config ({} extra dirs, {} aliases, index_path={}, {} custom web prefixes)",
                cfg.extra_dirs.len(),
                cfg.aliases.len(),
                cfg.index_path,
                cfg.web_searches.len()
            ),
        );
        cfg
    }

    pub fn parse(content: &str) -> Self {
        let mut cfg = Self::default();

        for (line_idx, raw_line) in content.lines().enumerate() {
            let line_num = line_idx + 1;
            let trimmed = raw_line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with(';') {
                continue;
            }

            let Some((raw_key, raw_val)) = trimmed.split_once('=') else {
                loggers::warn(
                    "CFG",
                    format!("Ignoring malformed config line {line_num}: '{trimmed}'"),
                );
                continue;
            };

            let raw_trimmed_key = raw_key.trim();
            let key = raw_trimmed_key.to_ascii_lowercase();
            let val = strip_optional_quotes(raw_val.trim());

            if key == "hotkey" {
                if val.is_empty() {
                    continue;
                }
                match parse_hotkey_spec(val) {
                    Some(parsed) => cfg.hotkey = Some(parsed),
                    None => loggers::warn(
                        "CFG",
                        format!("Invalid hotkey '{val}' on line {line_num}; using default"),
                    ),
                }
            } else if key == "index_path" {
                match parse_bool(val) {
                    Some(flag) => cfg.index_path = flag,
                    None => loggers::warn(
                        "CFG",
                        format!("Invalid boolean '{val}' for index_path on line {line_num}"),
                    ),
                }
            } else if key.starts_with("alias.") {
                let name = raw_trimmed_key.get(6..).unwrap_or("").trim();
                let expanded_target = expand_env_vars(val);
                let target = expanded_target.trim();
                if name.is_empty() || target.is_empty() {
                    loggers::warn(
                        "CFG",
                        format!("Invalid alias entry on line {line_num}: '{trimmed}'"),
                    );
                    continue;
                }

                if let Some(existing) = cfg
                    .aliases
                    .iter_mut()
                    .find(|a| a.name.eq_ignore_ascii_case(name))
                {
                    existing.name = name.to_string();
                    existing.target = target.to_string();
                } else {
                    cfg.aliases.push(CustomAlias {
                        name: name.to_string(),
                        target: target.to_string(),
                    });
                }
            } else if key == "extra_dir" || key == "extra_dirs" {
                for segment in val.split(';') {
                    let expanded = expand_env_vars(segment.trim());
                    let clean = strip_optional_quotes(expanded.trim());
                    if clean.is_empty() {
                        continue;
                    }
                    let path = PathBuf::from(clean);
                    if !cfg.extra_dirs.contains(&path) {
                        cfg.extra_dirs.push(path);
                    }
                }
            } else if let Some(prefix_raw) = key
                .strip_prefix("web.")
                .or_else(|| key.strip_prefix("search."))
            {
                let prefix = prefix_raw.trim().to_ascii_lowercase();
                if prefix.is_empty() || prefix.contains(char::is_whitespace) || val.is_empty() {
                    loggers::warn(
                        "CFG",
                        format!("Invalid web search entry on line {line_num}: '{trimmed}'"),
                    );
                    continue;
                }

                let label = derive_engine_label(&prefix, val);
                if let Some(existing) = cfg.web_searches.iter_mut().find(|e| e.prefix == prefix) {
                    existing.label = label;
                    existing.url_template = val.to_string();
                } else {
                    cfg.web_searches.push(WebSearchEngine {
                        prefix,
                        label,
                        url_template: val.to_string(),
                    });
                }
            } else {
                loggers::warn(
                    "CFG",
                    format!("Unknown config key '{key}' on line {line_num}"),
                );
            }
        }

        cfg
    }
}

fn parse_bool(val: &str) -> Option<bool> {
    match val.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Some(true),
        "0" | "false" | "no" | "off" => Some(false),
        _ => None,
    }
}

fn strip_optional_quotes(s: &str) -> &str {
    if s.len() >= 2
        && ((s.starts_with('"') && s.ends_with('"')) || (s.starts_with('\'') && s.ends_with('\'')))
    {
        &s[1..s.len() - 1]
    } else {
        s
    }
}

fn expand_env_vars(input: &str) -> String {
    if !input.contains('%') {
        return input.to_string();
    }

    let mut out = String::with_capacity(input.len());
    let mut rest = input;

    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after_start = &rest[start + 1..];
        let Some(end) = after_start.find('%') else {
            out.push('%');
            out.push_str(after_start);
            return out;
        };

        let var_name = &after_start[..end];
        if !var_name.is_empty() {
            if let Ok(val) = env::var(var_name) {
                out.push_str(&val);
            } else {
                out.push('%');
                out.push_str(var_name);
                out.push('%');
            }
        }
        rest = &after_start[end + 1..];
    }

    out.push_str(rest);
    out
}

fn derive_engine_label(prefix: &str, url_template: &str) -> String {
    let without_scheme = url_template
        .strip_prefix("https://")
        .or_else(|| url_template.strip_prefix("http://"))
        .unwrap_or(url_template);

    let host = without_scheme
        .split(['/', '?', '#'])
        .next()
        .unwrap_or("")
        .strip_prefix("www.")
        .unwrap_or_else(|| without_scheme.split(['/', '?', '#']).next().unwrap_or(""));

    if host.is_empty() || host.contains('{') {
        prefix.to_ascii_uppercase()
    } else {
        host.to_string()
    }
}

pub fn parse_hotkey_spec(spec: &str) -> Option<(HotKey, String)> {
    let parts: Vec<&str> = spec
        .split('+')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .collect();
    if parts.is_empty() {
        return None;
    }

    let (key_token, mod_tokens) = parts.split_last()?;
    let (code, key_label) = parse_key_code(key_token)?;

    let mut modifiers = Modifiers::empty();
    for &token in mod_tokens {
        match token.to_ascii_lowercase().as_str() {
            "alt" => modifiers |= Modifiers::ALT,
            "ctrl" | "control" => modifiers |= Modifiers::CONTROL,
            "shift" => modifiers |= Modifiers::SHIFT,
            "win" | "super" | "meta" => modifiers |= Modifiers::SUPER,
            _ => return None,
        }
    }

    let mut label_parts = Vec::with_capacity(4);
    if modifiers.contains(Modifiers::CONTROL) {
        label_parts.push("Ctrl");
    }
    if modifiers.contains(Modifiers::ALT) {
        label_parts.push("Alt");
    }
    if modifiers.contains(Modifiers::SHIFT) {
        label_parts.push("Shift");
    }
    if modifiers.contains(Modifiers::SUPER) {
        label_parts.push("Win");
    }
    label_parts.push(key_label);

    let mods_opt = if modifiers.is_empty() {
        None
    } else {
        Some(modifiers)
    };

    Some((HotKey::new(mods_opt, code), label_parts.join("+")))
}

fn parse_key_code(token: &str) -> Option<(Code, &'static str)> {
    match token.to_ascii_lowercase().as_str() {
        "space" => Some((Code::Space, "Space")),
        "tab" => Some((Code::Tab, "Tab")),
        "enter" | "return" => Some((Code::Enter, "Enter")),
        "esc" | "escape" => Some((Code::Escape, "Escape")),
        "backspace" => Some((Code::Backspace, "Backspace")),
        "insert" => Some((Code::Insert, "Insert")),
        "delete" | "del" => Some((Code::Delete, "Delete")),
        "home" => Some((Code::Home, "Home")),
        "end" => Some((Code::End, "End")),
        "pageup" | "pgup" => Some((Code::PageUp, "PageUp")),
        "pagedown" | "pgdn" => Some((Code::PageDown, "PageDown")),
        "up" | "arrowup" => Some((Code::ArrowUp, "Up")),
        "down" | "arrowdown" => Some((Code::ArrowDown, "Down")),
        "left" | "arrowleft" => Some((Code::ArrowLeft, "Left")),
        "right" | "arrowright" => Some((Code::ArrowRight, "Right")),
        "grave" | "backquote" | "`" => Some((Code::Backquote, "Grave")),
        "minus" | "-" => Some((Code::Minus, "-")),
        "equal" | "=" => Some((Code::Equal, "=")),
        "bracketleft" | "[" => Some((Code::BracketLeft, "[")),
        "bracketright" | "]" => Some((Code::BracketRight, "]")),
        "backslash" | "\\" => Some((Code::Backslash, "\\")),
        "semicolon" | ";" => Some((Code::Semicolon, ";")),
        "quote" | "'" => Some((Code::Quote, "'")),
        "comma" | "," => Some((Code::Comma, ",")),
        "period" | "." => Some((Code::Period, ".")),
        "slash" | "/" => Some((Code::Slash, "/")),
        "a" => Some((Code::KeyA, "A")),
        "b" => Some((Code::KeyB, "B")),
        "c" => Some((Code::KeyC, "C")),
        "d" => Some((Code::KeyD, "D")),
        "e" => Some((Code::KeyE, "E")),
        "f" => Some((Code::KeyF, "F")),
        "g" => Some((Code::KeyG, "G")),
        "h" => Some((Code::KeyH, "H")),
        "i" => Some((Code::KeyI, "I")),
        "j" => Some((Code::KeyJ, "J")),
        "k" => Some((Code::KeyK, "K")),
        "l" => Some((Code::KeyL, "L")),
        "m" => Some((Code::KeyM, "M")),
        "n" => Some((Code::KeyN, "N")),
        "o" => Some((Code::KeyO, "O")),
        "p" => Some((Code::KeyP, "P")),
        "q" => Some((Code::KeyQ, "Q")),
        "r" => Some((Code::KeyR, "R")),
        "s" => Some((Code::KeyS, "S")),
        "t" => Some((Code::KeyT, "T")),
        "u" => Some((Code::KeyU, "U")),
        "v" => Some((Code::KeyV, "V")),
        "w" => Some((Code::KeyW, "W")),
        "x" => Some((Code::KeyX, "X")),
        "y" => Some((Code::KeyY, "Y")),
        "z" => Some((Code::KeyZ, "Z")),
        "0" => Some((Code::Digit0, "0")),
        "1" => Some((Code::Digit1, "1")),
        "2" => Some((Code::Digit2, "2")),
        "3" => Some((Code::Digit3, "3")),
        "4" => Some((Code::Digit4, "4")),
        "5" => Some((Code::Digit5, "5")),
        "6" => Some((Code::Digit6, "6")),
        "7" => Some((Code::Digit7, "7")),
        "8" => Some((Code::Digit8, "8")),
        "9" => Some((Code::Digit9, "9")),
        "f1" => Some((Code::F1, "F1")),
        "f2" => Some((Code::F2, "F2")),
        "f3" => Some((Code::F3, "F3")),
        "f4" => Some((Code::F4, "F4")),
        "f5" => Some((Code::F5, "F5")),
        "f6" => Some((Code::F6, "F6")),
        "f7" => Some((Code::F7, "F7")),
        "f8" => Some((Code::F8, "F8")),
        "f9" => Some((Code::F9, "F9")),
        "f10" => Some((Code::F10, "F10")),
        "f11" => Some((Code::F11, "F11")),
        "f12" => Some((Code::F12, "F12")),
        _ => None,
    }
}

pub fn normalize_dir_key(path: &Path) -> String {
    path.to_string_lossy()
        .trim_end_matches(['\\', '/'])
        .to_ascii_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_default_template_cleanly() {
        let cfg = AppConfig::parse(DEFAULT_CONFIG_TEMPLATE);
        assert!(cfg.hotkey.is_none());
        assert!(cfg.extra_dirs.is_empty());
        assert!(cfg.web_searches.is_empty());
        assert!(!cfg.index_path);
        assert!(cfg.aliases.is_empty());
    }

    #[test]
    fn parses_custom_hotkeys_and_normalizes_labels() {
        let (_, label1) = parse_hotkey_spec("ctrl + alt + space").expect("valid hotkey");
        assert_eq!(label1, "Ctrl+Alt+Space");

        let (_, label2) = parse_hotkey_spec("Win+Shift+r").expect("valid hotkey");
        assert_eq!(label2, "Shift+Win+R");

        let (_, label3) = parse_hotkey_spec("F12").expect("valid hotkey");
        assert_eq!(label3, "F12");

        assert!(parse_hotkey_spec("").is_none());
        assert!(parse_hotkey_spec("Ctrl+UnknownKey").is_none());
    }

    #[test]
    fn parses_extra_dirs_and_custom_web_prefixes() {
        let raw = r#"
            # User configuration
            hotkey = Ctrl+Space
            extra_dir = "C:\Tools"
            extra_dirs = D:\Games; D:\Scripts; C:\Tools
            web.rs = https://doc.rust-lang.org/std/?search={query}
            web.g = https://www.google.com/search?hl=en&q={query}
        "#;

        let cfg = AppConfig::parse(raw);
        assert_eq!(
            cfg.hotkey.as_ref().map(|(_, l)| l.as_str()),
            Some("Ctrl+Space")
        );
        assert_eq!(
            cfg.extra_dirs,
            vec![
                PathBuf::from(r"C:\Tools"),
                PathBuf::from(r"D:\Games"),
                PathBuf::from(r"D:\Scripts"),
            ]
        );
        assert_eq!(cfg.web_searches.len(), 2);
        assert_eq!(cfg.web_searches[0].prefix, "rs");
        assert_eq!(cfg.web_searches[0].label, "doc.rust-lang.org");
        assert_eq!(cfg.web_searches[1].prefix, "g");
    }

    #[test]
    fn parses_index_path_and_custom_aliases() {
        let raw = r#"
            index_path = true
            alias.term = wt.exe
            alias.Notes = C:\Docs\notes.md
            alias.term = pwsh.exe -NoExit
        "#;

        let cfg = AppConfig::parse(raw);
        assert!(cfg.index_path);
        assert_eq!(
            cfg.aliases,
            vec![
                CustomAlias {
                    name: "term".to_string(),
                    target: "pwsh.exe -NoExit".to_string(),
                },
                CustomAlias {
                    name: "Notes".to_string(),
                    target: r"C:\Docs\notes.md".to_string(),
                },
            ]
        );
    }
}

use std::collections::HashSet;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use crate::config::{AppConfig, CustomAlias, normalize_dir_key};
use crate::launcher::{LaunchTarget, LauncherItem, default_items};
use crate::loggers;

const IGNORED_KEYWORDS: &[&str] = &[
    "uninstall",
    "disinstalla",
    "readme",
    "license",
    "manual",
    "documentation",
    "release notes",
    "website",
];

const IGNORED_DIRS: &[&str] = &[
    "administrative tools",
    "windows administrative tools",
    "strumenti di amministrazione",
    "windows system",
    "sistema windows",
    "system tools",
    "accessibility",
    "accessibilità",
    "maintenance",
    "manutenzione",
    "startup",
    "esecuzione automatica",
    "windows powershell",
];

pub fn load_items_with_config(config: &AppConfig) -> Vec<LauncherItem> {
    let mut items = Vec::new();
    let mut seen = HashSet::new();
    let mut scanned_roots = HashSet::new();

    for alias in &config.aliases {
        if let Some(item) = build_alias_item(alias)
            && seen.insert(item.name_lower.clone())
        {
            items.push(item);
        }
    }

    for root in start_menu_roots() {
        scanned_roots.insert(normalize_dir_key(&root));
        scan_dir(&root, &root, false, &mut items, &mut seen);
    }

    for extra_root in &config.extra_dirs {
        let norm = normalize_dir_key(extra_root);
        if norm.is_empty() || !scanned_roots.insert(norm) {
            continue;
        }
        if !extra_root.is_dir() {
            loggers::warn(
                "IDX",
                format!(
                    "Configured extra_dir does not exist: {}",
                    extra_root.display()
                ),
            );
            continue;
        }
        scan_dir(extra_root, extra_root, true, &mut items, &mut seen);
    }

    for item in default_items() {
        if seen.insert(item.name_lower.clone()) {
            items.push(item);
        }
    }

    if config.index_path {
        scan_path_executables(&mut items, &mut seen);
    }

    items.sort_by(|a, b| a.name_lower.cmp(&b.name_lower));
    items
}

#[allow(dead_code)]
pub fn load_items_with_extra_dirs(extra_dirs: &[PathBuf]) -> Vec<LauncherItem> {
    let config = AppConfig {
        extra_dirs: extra_dirs.to_vec(),
        ..AppConfig::default()
    };
    load_items_with_config(&config)
}

fn build_alias_item(alias: &CustomAlias) -> Option<LauncherItem> {
    let name = alias.name.trim();
    let target_raw = alias.target.trim();
    if name.is_empty() || target_raw.is_empty() {
        return None;
    }

    let target = parse_alias_target(target_raw);
    let description = format!("Alias · {target_raw}");
    Some(LauncherItem::new(name, description, target))
}

fn parse_alias_target(raw: &str) -> LaunchTarget {
    let trimmed = raw.trim();
    if trimmed.starts_with("http://")
        || trimmed.starts_with("https://")
        || trimmed.starts_with("ms-settings:")
    {
        return LaunchTarget::Shortcut(PathBuf::from(trimmed));
    }

    let (program, rest) = split_command_and_args(trimmed);
    let args = split_windows_args(rest);

    if args.is_empty() {
        let path = PathBuf::from(&program);
        let is_shell_target = path.is_dir()
            || path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|ext| {
                    !ext.eq_ignore_ascii_case("exe") && !ext.eq_ignore_ascii_case("com")
                });
        if is_shell_target {
            return LaunchTarget::Shortcut(path);
        }
    }

    LaunchTarget::Command { program, args }
}

fn split_command_and_args(input: &str) -> (String, &str) {
    let trimmed = input.trim();
    if let Some(after_quote) = trimmed.strip_prefix('"') {
        if let Some(end_quote) = after_quote.find('"') {
            let program = after_quote[..end_quote].to_string();
            let rest = after_quote[end_quote + 1..].trim_start();
            return (program, rest);
        }
        return (after_quote.to_string(), "");
    }

    match trimmed.find(char::is_whitespace) {
        Some(idx) => (trimmed[..idx].to_string(), trimmed[idx..].trim_start()),
        None => (trimmed.to_string(), ""),
    }
}

fn split_windows_args(input: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    let mut has_token = false;

    for ch in input.chars() {
        match ch {
            '"' => {
                in_quotes = !in_quotes;
                has_token = true;
            }
            c if c.is_whitespace() && !in_quotes => {
                if has_token {
                    args.push(std::mem::take(&mut current));
                    has_token = false;
                }
            }
            c => {
                current.push(c);
                has_token = true;
            }
        }
    }

    if has_token {
        args.push(current);
    }

    args
}

fn scan_path_executables(items: &mut Vec<LauncherItem>, seen: &mut HashSet<String>) {
    let Some(path_os) = env::var_os("PATH") else {
        return;
    };

    let mut scanned_dirs = HashSet::new();
    let mut added = 0usize;

    for dir in env::split_paths(&path_os) {
        let norm = normalize_dir_key(&dir);
        if norm.is_empty() || !scanned_dirs.insert(norm) {
            continue;
        }

        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };

        let dir_label = dir
            .file_name()
            .and_then(|n| n.to_str())
            .filter(|s| !s.is_empty())
            .unwrap_or("PATH");

        for entry in entries.flatten() {
            if !entry.file_type().is_ok_and(|ft| ft.is_file()) {
                continue;
            }

            let path = entry.path();
            if !is_path_executable(&path) {
                continue;
            }

            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            let name = stem.trim();
            if name.is_empty() || is_ignored_name(name) {
                continue;
            }

            if !seen.insert(name.to_lowercase()) {
                continue;
            }

            items.push(LauncherItem::new(
                name.to_string(),
                format!("PATH · {dir_label}"),
                LaunchTarget::Shortcut(path),
            ));
            added += 1;
        }
    }

    loggers::info("IDX", format!("Indexed {added} executables from %PATH%"));
}

fn start_menu_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    for var in ["APPDATA", "ProgramData"] {
        if let Ok(base) = env::var(var) {
            let path = PathBuf::from(base)
                .join("Microsoft")
                .join("Windows")
                .join("Start Menu")
                .join("Programs");
            if path.is_dir() {
                roots.push(path);
            }
        }
    }
    roots
}

fn scan_dir(
    root: &Path,
    dir: &Path,
    allow_executables: bool,
    items: &mut Vec<LauncherItem>,
    seen: &mut HashSet<String>,
) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };

    for entry in entries.flatten() {
        let path = entry.path();
        if entry.file_type().is_ok_and(|ft| ft.is_dir()) {
            if is_ignored_dir(&path) {
                continue;
            }
            scan_dir(root, &path, allow_executables, items, seen);
            continue;
        }

        let is_valid = if allow_executables {
            is_launchable_extra_file(&path)
        } else {
            is_launchable_shortcut(&path)
        };
        if !is_valid {
            continue;
        }

        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        let name = stem.trim();
        if name.is_empty() || is_ignored_name(name) {
            continue;
        }

        let key = name.to_lowercase();
        if !seen.insert(key) {
            continue;
        }

        let description = if allow_executables {
            build_extra_description(root, &path)
        } else {
            build_description(root, &path)
        };
        let name = name.to_string();
        items.push(LauncherItem::new(
            name,
            description,
            LaunchTarget::Shortcut(path),
        ));
    }
}

fn is_ignored_dir(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .map(|n| n.to_lowercase())
        .is_some_and(|lower| IGNORED_DIRS.iter().any(|dir| lower == *dir))
}

fn is_launchable_shortcut(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("lnk") || ext.eq_ignore_ascii_case("url"))
}

fn is_path_executable(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
}

fn is_launchable_extra_file(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            ext.eq_ignore_ascii_case("lnk")
                || ext.eq_ignore_ascii_case("url")
                || ext.eq_ignore_ascii_case("exe")
                || ext.eq_ignore_ascii_case("bat")
                || ext.eq_ignore_ascii_case("cmd")
        })
}

fn is_ignored_name(name: &str) -> bool {
    let lower = name.to_lowercase();
    IGNORED_KEYWORDS.iter().any(|kw| lower.contains(kw))
}

fn build_description(root: &Path, path: &Path) -> String {
    let parent = path
        .parent()
        .and_then(|p| p.strip_prefix(root).ok())
        .and_then(|p| p.to_str())
        .unwrap_or("");

    if parent.is_empty() {
        "Start Menu".to_string()
    } else {
        parent.replace('\\', " / ")
    }
}

fn build_extra_description(root: &Path, path: &Path) -> String {
    let root_label = root.file_name().and_then(|n| n.to_str()).unwrap_or("Extra");
    let rel = path
        .parent()
        .and_then(|p| p.strip_prefix(root).ok())
        .and_then(|p| p.to_str())
        .unwrap_or("");

    if rel.is_empty() {
        root_label.to_string()
    } else {
        format!("{root_label} / {}", rel.replace('\\', " / "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_uninstall_and_docs_entries() {
        assert!(is_ignored_name("Uninstall Git"));
        assert!(is_ignored_name("App README"));
        assert!(!is_ignored_name("Visual Studio Code"));
    }

    #[test]
    fn filters_system_directories() {
        assert!(is_ignored_dir(Path::new("Windows Administrative Tools")));
        assert!(is_ignored_dir(Path::new("Strumenti di amministrazione")));
        assert!(!is_ignored_dir(Path::new("Visual Studio Code")));
    }

    #[test]
    fn recognizes_lnk_and_url_shortcuts() {
        assert!(is_launchable_shortcut(Path::new("App.lnk")));
        assert!(is_launchable_shortcut(Path::new("Docs.URL")));
        assert!(!is_launchable_shortcut(Path::new("desktop.ini")));
    }

    #[test]
    fn recognizes_executables_and_scripts_in_extra_dirs() {
        assert!(is_launchable_extra_file(Path::new("rg.exe")));
        assert!(is_launchable_extra_file(Path::new("deploy.bat")));
        assert!(is_launchable_extra_file(Path::new("build.CMD")));
        assert!(is_launchable_extra_file(Path::new("Tool.lnk")));
        assert!(!is_launchable_extra_file(Path::new("notes.txt")));
    }

    #[test]
    fn builds_alias_targets_for_commands_and_shell_items() {
        let cmd_item = build_alias_item(&CustomAlias {
            name: "term".to_string(),
            target: r#""C:\Program Files\WezTerm\wezterm-gui.exe" start --always-new-process"#
                .to_string(),
        })
        .expect("valid command alias");

        assert_eq!(cmd_item.name, "term");
        assert!(matches!(
            cmd_item.target,
            LaunchTarget::Command { ref program, ref args }
                if program == r"C:\Program Files\WezTerm\wezterm-gui.exe"
                    && args == &vec!["start".to_string(), "--always-new-process".to_string()]
        ));

        let note_item = build_alias_item(&CustomAlias {
            name: "notes".to_string(),
            target: r"C:\Docs\notes.md".to_string(),
        })
        .expect("valid file alias");

        assert!(matches!(
            note_item.target,
            LaunchTarget::Shortcut(ref p) if p == Path::new(r"C:\Docs\notes.md")
        ));
    }
}

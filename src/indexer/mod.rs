use std::collections::HashSet;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use crate::launcher::{LaunchTarget, LauncherItem, default_items};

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

pub fn load_items() -> Vec<LauncherItem> {
    let mut items = Vec::new();
    let mut seen = HashSet::new();

    for root in start_menu_roots() {
        scan_dir(&root, &root, &mut items, &mut seen);
    }

    for item in default_items() {
        if seen.insert(item.name_lower.clone()) {
            items.push(item);
        }
    }

    items.sort_by(|a, b| a.name_lower.cmp(&b.name_lower));
    items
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

fn scan_dir(root: &Path, dir: &Path, items: &mut Vec<LauncherItem>, seen: &mut HashSet<String>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };

    for entry in entries.flatten() {
        let path = entry.path();
        if entry.file_type().is_ok_and(|ft| ft.is_dir()) {
            if is_ignored_dir(&path) {
                continue;
            }
            scan_dir(root, &path, items, seen);
            continue;
        }

        if !is_launchable_shortcut(&path) {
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

        let description = build_description(root, &path);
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
}

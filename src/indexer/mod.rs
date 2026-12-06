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

const IGNORED_STORE_PACKAGE_PREFIXES: &[&str] = &[
    "microsoft.windows.shellexperiencehost",
    "microsoft.windows.startmenuexperiencehost",
    "microsoft.windows.search",
    "microsoftwindows.client.",
    "microsoft.lockapp",
    "microsoft.aad.brokerplugin",
    "microsoft.accountscontrol",
    "microsoft.bioenrollment",
    "microsoft.creddialoghost",
    "microsoft.ecapp",
    "microsoft.win32webviewhost",
    "microsoft.asynctextservice",
    "windows.immersivecontrolpanel",
    "windows.cbspreview",
    "ncsiuwpapp",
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

    scan_microsoft_store_apps(&mut items, &mut seen);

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

#[derive(Debug, Clone, PartialEq, Eq)]
struct ManifestAppEntry {
    app_id: String,
    raw_display_name: Option<String>,
}

fn package_family_name_from_full_name(package_full_name: &str) -> Option<String> {
    let parts: Vec<&str> = package_full_name.split('_').collect();
    if parts.len() < 5 {
        return None;
    }
    let name = parts[0];
    let publisher_id = parts[parts.len() - 1];
    if name.is_empty() || publisher_id.is_empty() {
        return None;
    }
    Some(format!("{name}_{publisher_id}"))
}

fn is_ignored_store_package(package_full_name: &str) -> bool {
    let lower = package_full_name.to_ascii_lowercase();
    IGNORED_STORE_PACKAGE_PREFIXES
        .iter()
        .any(|prefix| lower.starts_with(prefix))
}

fn parse_appx_manifest_apps(xml: &str) -> Vec<ManifestAppEntry> {
    let content = xml.trim_start_matches('\u{FEFF}');
    let mut apps = Vec::new();
    let mut search_from = 0;

    while let Some(rel_idx) = content[search_from..].find("<Application") {
        let app_start = search_from + rel_idx;
        let after_tag = app_start + "<Application".len();
        let next_ch = content[after_tag..].chars().next();
        if !next_ch.is_some_and(|c| c.is_whitespace() || c == '>' || c == '/') {
            search_from = after_tag;
            continue;
        }

        let Some(open_end_rel) = content[after_tag..].find('>') else {
            break;
        };
        let open_end = after_tag + open_end_rel;
        let open_tag = &content[app_start..=open_end];
        let is_self_closing = open_tag.ends_with("/>");

        let (block, next_pos) = if is_self_closing {
            (open_tag, open_end + 1)
        } else if let Some(close_rel) = content[open_end + 1..].find("</Application>") {
            let close_end = open_end + 1 + close_rel + "</Application>".len();
            (&content[app_start..close_end], close_end)
        } else {
            break;
        };

        search_from = next_pos;

        let Some(app_id) = extract_xml_attr(open_tag, "Id") else {
            continue;
        };

        if let Some(vis_tag) = find_visual_elements_tag(block) {
            if let Some(app_list_entry) = extract_xml_attr(vis_tag, "AppListEntry")
                && app_list_entry.eq_ignore_ascii_case("none")
            {
                continue;
            }
            let raw_display_name = extract_xml_attr(vis_tag, "DisplayName");
            apps.push(ManifestAppEntry {
                app_id,
                raw_display_name,
            });
        }
    }

    apps
}

fn find_visual_elements_tag(block: &str) -> Option<&str> {
    let mut pos = 0;
    while let Some(rel) = block[pos..].find("VisualElements") {
        let idx = pos + rel;
        let prefix = &block[..idx];
        let Some(lt) = prefix.rfind('<') else {
            pos = idx + "VisualElements".len();
            continue;
        };
        let between = &block[lt + 1..idx];
        let valid_tag_name = between.is_empty()
            || (between.ends_with(':') && !between.contains(char::is_whitespace));
        if !valid_tag_name {
            pos = idx + "VisualElements".len();
            continue;
        }

        if let Some(gt_rel) = block[idx..].find('>') {
            return Some(&block[lt..=idx + gt_rel]);
        }
        return None;
    }
    None
}

fn extract_xml_attr(tag: &str, attr_name: &str) -> Option<String> {
    let mut search_from = 0;
    while let Some(rel) = tag[search_from..].find(attr_name) {
        let idx = search_from + rel;
        let before_ok = idx == 0
            || tag[..idx]
                .chars()
                .next_back()
                .is_some_and(|c| c.is_whitespace() || c == '<');
        let after_idx = idx + attr_name.len();
        search_from = after_idx;
        if !before_ok {
            continue;
        }

        let rest = tag[after_idx..].trim_start();
        let Some(after_eq) = rest.strip_prefix('=') else {
            continue;
        };
        let after_eq = after_eq.trim_start();
        let quote = after_eq.chars().next()?;
        if quote != '"' && quote != '\'' {
            continue;
        }
        let inner = &after_eq[quote.len_utf8()..];
        let end = inner.find(quote)?;
        return Some(decode_xml_entities(&inner[..end]));
    }
    None
}

fn decode_xml_entities(input: &str) -> String {
    if !input.contains('&') {
        return input.to_string();
    }
    input
        .replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
}

#[cfg(windows)]
fn resolve_indirect_string(resource_uri: &str) -> Option<String> {
    use windows_sys::Win32::UI::Shell::SHLoadIndirectString;

    let source_w: Vec<u16> = resource_uri
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let mut out_buf = [0u16; 256];

    let hr = unsafe {
        SHLoadIndirectString(
            source_w.as_ptr(),
            out_buf.as_mut_ptr(),
            out_buf.len() as u32,
            std::ptr::null_mut(),
        )
    };

    if hr < 0 {
        return None;
    }

    let nul_pos = out_buf
        .iter()
        .position(|&c| c == 0)
        .unwrap_or(out_buf.len());
    let resolved = String::from_utf16_lossy(&out_buf[..nul_pos])
        .trim()
        .to_string();
    if resolved.is_empty()
        || resolved.starts_with("@{")
        || resolved.to_ascii_lowercase().starts_with("ms-resource:")
    {
        None
    } else {
        Some(resolved)
    }
}

#[cfg(not(windows))]
fn resolve_indirect_string(_resource_uri: &str) -> Option<String> {
    None
}

fn resolve_store_display_name(
    package_full_name: &str,
    manifest_display: Option<&str>,
    reg_display: Option<&str>,
) -> Option<String> {
    let pkg_name = package_full_name.split('_').next().unwrap_or("");

    if let Some(raw) = manifest_display.map(str::trim).filter(|s| !s.is_empty()) {
        if let Some(res_rest) = raw
            .strip_prefix("ms-resource:")
            .or_else(|| raw.strip_prefix("MS-RESOURCE:"))
        {
            let res_path = res_rest.trim_start_matches('/');
            if res_path.starts_with('/') {
                let candidate = format!("@{{{package_full_name}?ms-resource:{res_path}}}");
                if let Some(resolved) = resolve_indirect_string(&candidate) {
                    return Some(resolved);
                }
            } else if !pkg_name.is_empty() {
                for candidate in [
                    format!(
                        "@{{{package_full_name}?ms-resource://{pkg_name}/Resources/{res_path}}}"
                    ),
                    format!("@{{{package_full_name}?ms-resource://{pkg_name}/{res_path}}}"),
                ] {
                    if let Some(resolved) = resolve_indirect_string(&candidate) {
                        return Some(resolved);
                    }
                }
            }
        } else if !raw.starts_with("@{") {
            return Some(raw.to_string());
        }
    }

    if let Some(reg_raw) = reg_display.map(str::trim).filter(|s| !s.is_empty()) {
        if reg_raw.starts_with("@{") {
            if let Some(resolved) = resolve_indirect_string(reg_raw) {
                return Some(resolved);
            }
        } else if !reg_raw.to_ascii_lowercase().starts_with("ms-resource:") {
            return Some(reg_raw.to_string());
        }
    }

    None
}

#[cfg(windows)]
fn scan_microsoft_store_apps(items: &mut Vec<LauncherItem>, seen: &mut HashSet<String>) {
    use windows_sys::Win32::Foundation::{ERROR_NO_MORE_ITEMS, ERROR_SUCCESS};
    use windows_sys::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_READ, RRF_RT_REG_SZ, RegCloseKey, RegEnumKeyExW, RegGetValueW,
        RegOpenKeyExW,
    };

    const PACKAGES_SUBKEY: &str = "Software\\Classes\\Local Settings\\Software\\Microsoft\\Windows\\CurrentVersion\\AppModel\\Repository\\Packages";

    fn encode_wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn read_reg_sz(hkey: HKEY, value_name: &str) -> Option<String> {
        let value_w = encode_wide(value_name);
        let mut byte_len: u32 = 0;
        let status = unsafe {
            RegGetValueW(
                hkey,
                std::ptr::null(),
                value_w.as_ptr(),
                RRF_RT_REG_SZ,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                &mut byte_len,
            )
        };
        if status != ERROR_SUCCESS || byte_len < 2 {
            return None;
        }

        let mut buf = vec![0u16; (byte_len as usize).div_ceil(2)];
        let status2 = unsafe {
            RegGetValueW(
                hkey,
                std::ptr::null(),
                value_w.as_ptr(),
                RRF_RT_REG_SZ,
                std::ptr::null_mut(),
                buf.as_mut_ptr().cast::<std::ffi::c_void>(),
                &mut byte_len,
            )
        };
        if status2 != ERROR_SUCCESS {
            return None;
        }

        let nul_pos = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        let val = String::from_utf16_lossy(&buf[..nul_pos]).trim().to_string();
        if val.is_empty() { None } else { Some(val) }
    }

    let subkey_w = encode_wide(PACKAGES_SUBKEY);
    let mut root_hkey: HKEY = std::ptr::null_mut();
    let open_status = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            subkey_w.as_ptr(),
            0,
            KEY_READ,
            &mut root_hkey,
        )
    };
    if open_status != ERROR_SUCCESS {
        return;
    }

    let mut added = 0usize;
    let mut index: u32 = 0;
    let mut name_buf = [0u16; 512];

    loop {
        let mut name_len = name_buf.len() as u32;
        let enum_status = unsafe {
            RegEnumKeyExW(
                root_hkey,
                index,
                name_buf.as_mut_ptr(),
                &mut name_len,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        index += 1;

        if enum_status == ERROR_NO_MORE_ITEMS {
            break;
        }
        if enum_status != ERROR_SUCCESS || name_len == 0 {
            continue;
        }

        let package_full_name = String::from_utf16_lossy(&name_buf[..name_len as usize]);
        if is_ignored_store_package(&package_full_name) {
            continue;
        }

        let Some(family_name) = package_family_name_from_full_name(&package_full_name) else {
            continue;
        };

        let pkg_subkey_w = encode_wide(&package_full_name);
        let mut pkg_hkey: HKEY = std::ptr::null_mut();
        let pkg_open =
            unsafe { RegOpenKeyExW(root_hkey, pkg_subkey_w.as_ptr(), 0, KEY_READ, &mut pkg_hkey) };
        if pkg_open != ERROR_SUCCESS {
            continue;
        }

        let root_folder = read_reg_sz(pkg_hkey, "PackageRootFolder");
        let reg_display = read_reg_sz(pkg_hkey, "DisplayName");
        unsafe {
            RegCloseKey(pkg_hkey);
        }

        let Some(root_folder) = root_folder else {
            continue;
        };
        let manifest_path = Path::new(&root_folder).join("AppxManifest.xml");
        let Ok(manifest_xml) = fs::read_to_string(&manifest_path) else {
            continue;
        };

        for app in parse_appx_manifest_apps(&manifest_xml) {
            let Some(display_name) = resolve_store_display_name(
                &package_full_name,
                app.raw_display_name.as_deref(),
                reg_display.as_deref(),
            ) else {
                continue;
            };

            let clean_name = display_name.trim();
            if clean_name.is_empty() || is_ignored_name(clean_name) {
                continue;
            }

            if !seen.insert(clean_name.to_lowercase()) {
                continue;
            }

            let aumid = format!("{family_name}!{}", app.app_id);
            items.push(LauncherItem::new(
                clean_name.to_string(),
                "Microsoft Store",
                LaunchTarget::StoreApp { aumid },
            ));
            added += 1;
        }
    }

    unsafe {
        RegCloseKey(root_hkey);
    }

    loggers::info("IDX", format!("Indexed {added} Microsoft Store apps"));
}

#[cfg(not(windows))]
fn scan_microsoft_store_apps(_items: &mut Vec<LauncherItem>, _seen: &mut HashSet<String>) {}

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

    #[test]
    fn derives_package_family_name_from_full_name() {
        assert_eq!(
            package_family_name_from_full_name(
                "Microsoft.WindowsCalculator_11.2405.2.0_x64__8wekyb3d8bbwe"
            ),
            Some("Microsoft.WindowsCalculator_8wekyb3d8bbwe".to_string())
        );
        assert_eq!(package_family_name_from_full_name("InvalidPackage"), None);
    }

    #[test]
    fn parses_store_app_entries_from_appx_manifest_and_skips_hidden_entries() {
        let manifest = r#"<?xml version="1.0" encoding="utf-8"?>
<Package>
  <Applications>
    <Application Id="App" Executable="CalculatorApp.exe" EntryPoint="CalculatorApp.App">
      <uap:VisualElements DisplayName="ms-resource:AppName" BackgroundColor="transparent">
      </uap:VisualElements>
    </Application>
    <Application Id="HiddenWorker" Executable="Worker.exe" EntryPoint="Worker.App">
      <uap:VisualElements DisplayName="Hidden Worker" AppListEntry="none">
      </uap:VisualElements>
    </Application>
  </Applications>
</Package>"#;

        let parsed = parse_appx_manifest_apps(manifest);
        assert_eq!(
            parsed,
            vec![ManifestAppEntry {
                app_id: "App".to_string(),
                raw_display_name: Some("ms-resource:AppName".to_string()),
            }]
        );
    }
}

use std::time::{Duration, Instant};

use eframe::egui::text::{CCursor, CCursorRange};
use eframe::egui::{self, Color32, Key, Margin, Pos2, Rect, RichText, Stroke, Vec2};

use crate::commands::{
    QuickAction, SystemCommandKind, execute_system_command, open_url, resolve_command_with_web,
    resolve_system_commands,
};
use crate::config::AppConfig;
use crate::history::LaunchHistory;
use crate::indexer::load_items_with_config;
use crate::launcher::{LauncherItem, launch_item, launch_item_elevated};
use crate::loggers::{self, LogEntry, LogLevel};
use crate::search::rank_items;
use crate::system::{ClipboardEntry, SystemEvent, SystemIntegration, WindowEntry};
use crate::theme::Theme;

const PAGE_STEP: usize = 5;
const ROW_HEIGHT: f32 = 34.0;
const LOG_ROW_HEIGHT: f32 = 20.0;
const TRAY_MENU_SIZE: Vec2 = Vec2::new(210.0, 158.0);
const TRAY_MENU_ITEM_COUNT: usize = 4;
const LOG_VIEW_SIZE: Vec2 = Vec2::new(680.0, 440.0);
const BORDER_FLASH_DURATION: Duration = Duration::from_millis(260);
const MAX_CLIPBOARD_DISPLAY_BONUS: i32 = 40;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActiveMode {
    Apps,
    Win,
    Clip,
    Sys,
    Calc,
    Web,
}

impl ActiveMode {
    fn badge(self) -> &'static str {
        match self {
            Self::Apps => "[MODE: APPS]",
            Self::Win => "[MODE: WIN]",
            Self::Clip => "[MODE: CLIP]",
            Self::Sys => "[MODE: SYS]",
            Self::Calc => "[MODE: CALC]",
            Self::Web => "[MODE: WEB]",
        }
    }

    fn hint(self) -> &'static str {
        match self {
            Self::Apps => "TAB: WIN // 'c ' CLIP // CTRL+P: PIN // CTRL+ENTER: ADMIN // ESC: HIDE",
            Self::Win => {
                "TAB: APPS // ENTER: SWITCH // CTRL+W / DEL: CLOSE // F5: REFRESH // ESC: HIDE"
            }
            Self::Clip => {
                "ENTER: COPY & HIDE // SHIFT+ENTER: COPY & KEEP // DEL: REMOVE // ESC: HIDE"
            }
            Self::Sys => "ENTER: EXECUTE // ESC: HIDE",
            Self::Calc => "ENTER: COPY & HIDE // SHIFT+ENTER: COPY & KEEP // ESC: HIDE",
            Self::Web => "ENTER: OPEN BROWSER // ESC: HIDE",
        }
    }

    fn is_highlighted(self) -> bool {
        !matches!(self, Self::Apps)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LogFilter {
    All,
    WarnError,
    ErrorOnly,
}

impl LogFilter {
    fn matches(self, level: LogLevel) -> bool {
        match self {
            Self::All => true,
            Self::WarnError => matches!(level, LogLevel::Warn | LogLevel::Error),
            Self::ErrorOnly => matches!(level, LogLevel::Error),
        }
    }
}

struct StatusNotice {
    message: String,
    is_error: bool,
}

enum UiMode {
    Launcher {
        focused_once: bool,
    },
    TrayMenu {
        focused_once: bool,
        selected: usize,
    },
    LogView {
        filter: LogFilter,
        auto_scroll: bool,
    },
}

fn parse_window_switcher_query(query: &str) -> Option<&str> {
    let trimmed = query.trim_start();
    trimmed
        .strip_prefix("w ")
        .or_else(|| trimmed.strip_prefix("W "))
        .map(str::trim)
}

fn parse_clipboard_query(query: &str) -> Option<&str> {
    let trimmed = query.trim_start();
    trimmed
        .strip_prefix("cb ")
        .or_else(|| trimmed.strip_prefix("CB "))
        .or_else(|| trimmed.strip_prefix("Cb "))
        .or_else(|| trimmed.strip_prefix("cB "))
        .or_else(|| trimmed.strip_prefix("c "))
        .or_else(|| trimmed.strip_prefix("C "))
        .map(str::trim)
}

fn is_system_command_query(query: &str) -> bool {
    let trimmed = query.trim_start();
    trimmed.starts_with(':') || trimmed.starts_with('!')
}

fn rank_windows(windows: &[WindowEntry], filter: &str) -> Vec<usize> {
    if filter.is_empty() {
        return (0..windows.len()).collect();
    }

    let needle = filter.to_lowercase();
    let mut scored: Vec<(i32, usize)> = windows
        .iter()
        .enumerate()
        .filter_map(|(idx, win)| {
            let title_score = if win.title_lower == needle {
                Some(1000)
            } else if win.title_lower.starts_with(&needle) {
                Some(850 - (win.title_lower.len() as i32 - needle.len() as i32).min(150))
            } else {
                win.title_lower
                    .find(&needle)
                    .map(|pos| 650 - (pos as i32 * 2).min(120))
            };

            let proc_score = if win.process_lower == needle {
                Some(750)
            } else if win.process_lower.starts_with(&needle) {
                Some(600)
            } else if win.process_lower.contains(&needle) {
                Some(450)
            } else {
                None
            };

            let best = match (title_score, proc_score) {
                (Some(t), Some(p)) => Some(t.max(p) + 25),
                (Some(t), None) => Some(t),
                (None, Some(p)) => Some(p),
                (None, None) => None,
            };

            best.map(|score| (score, idx))
        })
        .collect();

    scored.sort_by(|(score_a, idx_a), (score_b, idx_b)| {
        score_b.cmp(score_a).then_with(|| {
            windows[*idx_a]
                .title_lower
                .cmp(&windows[*idx_b].title_lower)
        })
    });

    scored.into_iter().map(|(_, idx)| idx).collect()
}

fn fuzzy_subsequence_score(haystack: &str, needle: &str) -> Option<i32> {
    if needle.is_empty() {
        return Some(0);
    }

    let mut score = 0i32;
    let mut consecutive = 0i32;
    let mut prev_was_boundary = true;
    let mut needle_chars = needle.chars();
    let mut current_target = needle_chars.next()?;

    for (idx, ch) in haystack.chars().enumerate() {
        if ch == current_target {
            score += 20 + consecutive * 12;
            if prev_was_boundary {
                score += 18;
            }
            if idx == 0 {
                score += 25;
            }
            consecutive += 1;
            match needle_chars.next() {
                Some(next_ch) => current_target = next_ch,
                None => return Some(score - (haystack.len() as i32).min(120) / 4),
            }
        } else {
            consecutive = 0;
        }
        prev_was_boundary = !ch.is_alphanumeric();
    }

    None
}

fn rank_clipboard_entries(entries: &[ClipboardEntry], filter: &str) -> Vec<usize> {
    if filter.is_empty() {
        return (0..entries.len()).collect();
    }

    let needle = filter.to_lowercase();
    let mut scored: Vec<(i32, usize)> = entries
        .iter()
        .enumerate()
        .filter_map(|(idx, entry)| {
            let recency_bonus = (MAX_CLIPBOARD_DISPLAY_BONUS - idx as i32).max(0);
            if entry.text_lower == needle {
                Some((2000 + recency_bonus, idx))
            } else if entry.preview_lower.starts_with(&needle) {
                Some((1500 + recency_bonus, idx))
            } else if let Some(pos) = entry.text_lower.find(&needle) {
                Some((1100 - (pos as i32).min(300) + recency_bonus, idx))
            } else {
                fuzzy_subsequence_score(&entry.text_lower, &needle)
                    .map(|s| (400 + s + recency_bonus, idx))
            }
        })
        .collect();

    scored.sort_by(|(score_a, idx_a), (score_b, idx_b)| {
        score_b.cmp(score_a).then_with(|| idx_a.cmp(idx_b))
    });

    scored.into_iter().map(|(_, idx)| idx).collect()
}

fn tray_menu_next_index(current: usize, delta: isize, count: usize) -> usize {
    if count == 0 {
        return 0;
    }
    ((current as isize + delta).rem_euclid(count as isize)) as usize
}

pub struct ReplikaApp {
    config: AppConfig,
    query: String,
    items: Vec<LauncherItem>,
    history: LaunchHistory,
    quick_actions: Vec<QuickAction>,
    filtered_indices: Vec<usize>,
    open_windows: Vec<WindowEntry>,
    filtered_window_indices: Vec<usize>,
    window_mode_active: bool,
    clipboard_entries: Vec<ClipboardEntry>,
    filtered_clipboard_indices: Vec<usize>,
    clipboard_mode_active: bool,
    clipboard_revision: u64,
    count_label: String,
    selected: usize,
    scroll_to_selected: bool,
    needs_focus: bool,
    move_cursor_to_end: bool,
    status_notice: Option<StatusNotice>,
    border_flash_until: Option<Instant>,
    border_flash_is_error: bool,
    autostart_enabled: bool,
    system: SystemIntegration,
    theme: Theme,
    mode: UiMode,
    launcher_size: Vec2,
    log_revision: u64,
    cached_logs: Vec<LogEntry>,
    log_status_message: Option<String>,
}

impl ReplikaApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let theme = Theme::from_windows();
        apply_theme_style(&cc.egui_ctx, &theme);

        let config = AppConfig::load_or_create();
        let items = load_items_with_config(&config);
        loggers::info(
            "IDX",
            format!("Initial index loaded: {} entries", items.len()),
        );
        let history = LaunchHistory::load();
        let filtered_indices = rank_items(&items, "", &history);
        let count_label = format!("{} / {}", filtered_indices.len(), items.len());
        let autostart_enabled = SystemIntegration::is_autostart_enabled();
        let system =
            SystemIntegration::init(&cc.egui_ctx, theme.accent_rgb(), config.hotkey.clone());
        let clipboard_revision = SystemIntegration::clipboard_revision();
        let (log_revision, cached_logs) = loggers::snapshot();

        Self {
            config,
            query: String::new(),
            items,
            history,
            quick_actions: Vec::new(),
            filtered_indices,
            open_windows: Vec::new(),
            filtered_window_indices: Vec::new(),
            window_mode_active: false,
            clipboard_entries: Vec::new(),
            filtered_clipboard_indices: Vec::new(),
            clipboard_mode_active: false,
            clipboard_revision,
            count_label,
            selected: 0,
            scroll_to_selected: false,
            needs_focus: false,
            move_cursor_to_end: false,
            status_notice: None,
            border_flash_until: None,
            border_flash_is_error: false,
            autostart_enabled,
            system,
            theme,
            mode: UiMode::Launcher {
                focused_once: false,
            },
            launcher_size: Vec2::new(640.0, 420.0),
            log_revision,
            cached_logs,
            log_status_message: None,
        }
    }

    #[inline]
    fn total_results(&self) -> usize {
        if self.window_mode_active {
            self.filtered_window_indices.len()
        } else if self.clipboard_mode_active {
            self.filtered_clipboard_indices.len()
        } else {
            self.quick_actions.len() + self.filtered_indices.len()
        }
    }

    fn active_mode(&self) -> ActiveMode {
        if self.window_mode_active {
            ActiveMode::Win
        } else if self.clipboard_mode_active {
            ActiveMode::Clip
        } else if is_system_command_query(&self.query) {
            ActiveMode::Sys
        } else if let Some(action) = self.quick_actions.first() {
            match action {
                QuickAction::CopyText { .. } => ActiveMode::Calc,
                QuickAction::OpenUrl { .. } => ActiveMode::Web,
                QuickAction::SystemCommand { .. } => ActiveMode::Sys,
            }
        } else {
            ActiveMode::Apps
        }
    }

    fn trigger_border_flash(&mut self, is_error: bool) {
        self.border_flash_until = Some(Instant::now() + BORDER_FLASH_DURATION);
        self.border_flash_is_error = is_error;
    }

    fn toggle_autostart(&mut self) {
        let target = !self.autostart_enabled;
        match SystemIntegration::set_autostart(target) {
            Ok(enabled) => {
                self.autostart_enabled = enabled;
                loggers::info(
                    "SYS",
                    format!(
                        "Windows autostart {}",
                        if enabled { "enabled" } else { "disabled" }
                    ),
                );
            }
            Err(err) => {
                loggers::error("SYS", format!("Failed to update autostart: {err}"));
            }
        }
    }

    fn refresh_theme(&mut self, ctx: &egui::Context) {
        let updated = Theme::from_windows_quiet();
        if updated != self.theme {
            self.theme = updated;
            apply_theme_style(ctx, &self.theme);
            self.system.update_tray_accent(self.theme.accent_rgb());
            loggers::info(
                "THM",
                format!("Windows accent updated to #{}", self.theme.accent_hex()),
            );
        }
    }

    fn sync_logs(&mut self) {
        if loggers::revision() != self.log_revision {
            let (rev, entries) = loggers::snapshot();
            self.log_revision = rev;
            self.cached_logs = entries;
        }
    }

    fn update_filter(&mut self) {
        if let Some(win_filter) = parse_window_switcher_query(&self.query) {
            if !self.window_mode_active {
                self.open_windows = SystemIntegration::enumerate_open_windows();
                self.window_mode_active = true;
            }
            self.clipboard_mode_active = false;
            self.clipboard_entries.clear();
            self.filtered_clipboard_indices.clear();
            self.quick_actions.clear();
            self.filtered_indices.clear();
            self.filtered_window_indices = rank_windows(&self.open_windows, win_filter);
            let total = self.filtered_window_indices.len();
            self.count_label = format!("{} / {}", total, self.open_windows.len());
            if total == 0 {
                self.selected = 0;
            } else if self.selected >= total {
                self.selected = total - 1;
            }
            self.scroll_to_selected = true;
            return;
        }

        if self.window_mode_active {
            self.window_mode_active = false;
            self.open_windows.clear();
            self.filtered_window_indices.clear();
        }

        if let Some(clip_filter) = parse_clipboard_query(&self.query) {
            let latest_rev = SystemIntegration::clipboard_revision();
            if !self.clipboard_mode_active || self.clipboard_revision != latest_rev {
                self.clipboard_entries = SystemIntegration::clipboard_history();
                self.clipboard_revision = latest_rev;
                self.clipboard_mode_active = true;
            }
            self.quick_actions.clear();
            self.filtered_indices.clear();
            self.filtered_clipboard_indices =
                rank_clipboard_entries(&self.clipboard_entries, clip_filter);
            let total = self.filtered_clipboard_indices.len();
            self.count_label = format!("{} / {}", total, self.clipboard_entries.len());
            if total == 0 {
                self.selected = 0;
            } else if self.selected >= total {
                self.selected = total - 1;
            }
            self.scroll_to_selected = true;
            return;
        }

        if self.clipboard_mode_active {
            self.clipboard_mode_active = false;
            self.clipboard_entries.clear();
            self.filtered_clipboard_indices.clear();
        }

        if is_system_command_query(&self.query) {
            self.quick_actions = resolve_system_commands(&self.query);
            self.filtered_indices.clear();
            let total = self.quick_actions.len();
            self.count_label = format!("{} CMD", total);
            if total == 0 {
                self.selected = 0;
            } else if self.selected >= total {
                self.selected = total - 1;
            }
            self.scroll_to_selected = true;
            return;
        }

        self.quick_actions = resolve_command_with_web(&self.query, &self.config.web_searches)
            .into_iter()
            .collect();
        self.filtered_indices = rank_items(&self.items, &self.query, &self.history);
        let total = self.total_results();
        self.count_label = format!("{} / {}", total, self.items.len());
        if total == 0 {
            self.selected = 0;
        } else if self.selected >= total {
            self.selected = total - 1;
        }
        self.scroll_to_selected = true;
    }

    fn toggle_window_switcher(&mut self) {
        if let Some(rest) = parse_window_switcher_query(&self.query) {
            self.query = rest.to_string();
        } else if let Some(rest) = parse_clipboard_query(&self.query) {
            self.query = if rest.is_empty() {
                "w ".to_string()
            } else {
                format!("w {rest}")
            };
        } else {
            let trimmed = self.query.trim();
            self.query = if trimmed.is_empty() {
                "w ".to_string()
            } else {
                format!("w {trimmed}")
            };
        }
        self.selected = 0;
        self.needs_focus = true;
        self.move_cursor_to_end = true;
        self.status_notice = None;
        self.update_filter();
    }

    fn close_selected_window(&mut self) {
        if !self.window_mode_active {
            return;
        }

        let Some(&win_idx) = self.filtered_window_indices.get(self.selected) else {
            return;
        };

        let win = self.open_windows[win_idx].clone();
        if SystemIntegration::close_window(win.hwnd) {
            loggers::info("WIN", format!("Sent WM_CLOSE to window '{}'", win.title));
            self.open_windows.remove(win_idx);
            self.update_filter();
            self.status_notice = Some(StatusNotice {
                message: format!("CLOSED // {}", win.title),
                is_error: false,
            });
            self.trigger_border_flash(false);
        } else {
            loggers::warn(
                "WIN",
                format!("Window no longer available: '{}'", win.title),
            );
            self.open_windows = SystemIntegration::enumerate_open_windows();
            self.update_filter();
            self.status_notice = Some(StatusNotice {
                message: format!("WINDOW UNAVAILABLE // {}", win.title),
                is_error: true,
            });
            self.trigger_border_flash(true);
        }
    }

    fn delete_selected_clipboard_entry(&mut self) {
        if !self.clipboard_mode_active {
            return;
        }

        let Some(&clip_idx) = self.filtered_clipboard_indices.get(self.selected) else {
            return;
        };

        let entry = self.clipboard_entries[clip_idx].clone();
        if SystemIntegration::remove_clipboard_entry(&entry.text) {
            self.clipboard_entries.remove(clip_idx);
            self.clipboard_revision = SystemIntegration::clipboard_revision();
            self.update_filter();
            self.status_notice = Some(StatusNotice {
                message: format!("REMOVED CLIP ENTRY // {}", entry.preview),
                is_error: false,
            });
            self.trigger_border_flash(false);
        }
    }

    fn toggle_pin_selected(&mut self) {
        if self.window_mode_active
            || self.clipboard_mode_active
            || is_system_command_query(&self.query)
        {
            return;
        }

        let offset = self.quick_actions.len();
        let Some(&item_idx) = self
            .filtered_indices
            .get(self.selected.saturating_sub(offset))
        else {
            return;
        };

        let item_name = self.items[item_idx].name.clone();
        let now_pinned = self.history.toggle_pin(&item_name);
        if let Err(err) = self.history.save() {
            loggers::warn("HIS", format!("Failed to save launch history: {err}"));
        }

        if now_pinned {
            loggers::info("PIN", format!("Pinned '{item_name}'"));
            self.status_notice = Some(StatusNotice {
                message: format!("PINNED // {item_name}"),
                is_error: false,
            });
        } else {
            loggers::info("PIN", format!("Unpinned '{item_name}'"));
            self.status_notice = Some(StatusNotice {
                message: format!("UNPINNED // {item_name}"),
                is_error: false,
            });
        }

        self.update_filter();

        if let Some(pos) = self
            .filtered_indices
            .iter()
            .position(|&idx| idx == item_idx)
        {
            self.selected = self.quick_actions.len() + pos;
            self.scroll_to_selected = true;
        }

        self.trigger_border_flash(false);
    }

    fn reload_index(&mut self, ctx: &egui::Context, clear_query: bool) {
        self.refresh_theme(ctx);
        if self.window_mode_active {
            self.open_windows = SystemIntegration::enumerate_open_windows();
            self.update_filter();
            self.status_notice = Some(StatusNotice {
                message: format!("WINDOWS REFRESHED // {} OPEN", self.open_windows.len()),
                is_error: false,
            });
            self.trigger_border_flash(false);
            return;
        }

        if self.clipboard_mode_active {
            self.clipboard_entries = SystemIntegration::clipboard_history();
            self.clipboard_revision = SystemIntegration::clipboard_revision();
            self.update_filter();
            self.status_notice = Some(StatusNotice {
                message: format!(
                    "CLIPBOARD REFRESHED // {} ENTRIES",
                    self.clipboard_entries.len()
                ),
                is_error: false,
            });
            self.trigger_border_flash(false);
            return;
        }

        self.config = AppConfig::load_or_create();
        self.system.update_hotkey(self.config.hotkey.clone());
        self.items = load_items_with_config(&self.config);
        loggers::info(
            "IDX",
            format!("Index reloaded: {} entries", self.items.len()),
        );
        if clear_query {
            self.query.clear();
            self.selected = 0;
            self.needs_focus = true;
        }
        self.update_filter();
        self.status_notice = Some(StatusNotice {
            message: format!("CONFIG & INDEX RELOADED // {} ENTRIES", self.items.len()),
            is_error: false,
        });
        self.trigger_border_flash(false);
    }

    fn restore_launcher_viewport(&self, ctx: &egui::Context) {
        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(self.launcher_size));
    }

    fn open_launcher_from_overlay(&mut self, ctx: &egui::Context) {
        self.refresh_theme(ctx);
        self.mode = UiMode::Launcher {
            focused_once: false,
        };
        self.restore_launcher_viewport(ctx);
        let ppp = ctx.pixels_per_point();
        let phys_w = (self.launcher_size.x * ppp).round() as i32;
        let phys_h = (self.launcher_size.y * ppp).round() as i32;
        SystemIntegration::center_on_cursor_monitor(Some((phys_w, phys_h)));
        self.query.clear();
        self.status_notice = None;
        self.border_flash_until = None;
        self.selected = 0;
        self.needs_focus = true;
        self.update_filter();
        SystemIntegration::bring_to_front();
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        ctx.request_repaint();
    }

    fn open_log_view(&mut self, ctx: &egui::Context) {
        self.refresh_theme(ctx);
        self.sync_logs();
        self.log_status_message = None;
        self.border_flash_until = None;
        self.mode = UiMode::LogView {
            filter: LogFilter::All,
            auto_scroll: true,
        };
        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(LOG_VIEW_SIZE));
        let ppp = ctx.pixels_per_point();
        let phys_w = (LOG_VIEW_SIZE.x * ppp).round() as i32;
        let phys_h = (LOG_VIEW_SIZE.y * ppp).round() as i32;
        SystemIntegration::center_on_cursor_monitor(Some((phys_w, phys_h)));
        SystemIntegration::bring_to_front();
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        ctx.request_repaint();
    }

    fn handle_keyboard(&mut self, ctx: &egui::Context) {
        let has_selected_window =
            self.window_mode_active && !self.filtered_window_indices.is_empty();
        let has_selected_clip =
            self.clipboard_mode_active && !self.filtered_clipboard_indices.is_empty();

        let (
            escape,
            tab,
            f5,
            pin_toggle,
            close_window,
            delete_clip,
            enter,
            elevated,
            keep_open,
            down,
            up,
            page_down,
            page_up,
            home,
            end,
        ) = ctx.input_mut(|i| {
            let ctrl = i.modifiers.ctrl;
            let shift = i.modifiers.shift;
            let empty_query = self.query.is_empty();
            let tab_pressed = i.consume_key(egui::Modifiers::NONE, Key::Tab);
            let pin_pressed = i.consume_key(egui::Modifiers::CTRL, Key::P);
            let close_win_pressed = has_selected_window
                && (i.consume_key(egui::Modifiers::CTRL, Key::W)
                    || i.consume_key(egui::Modifiers::NONE, Key::Delete));
            let del_clip_pressed =
                has_selected_clip && i.consume_key(egui::Modifiers::NONE, Key::Delete);
            let enter_pressed = i.key_pressed(Key::Enter);
            (
                i.key_pressed(Key::Escape),
                tab_pressed,
                i.key_pressed(Key::F5),
                pin_pressed,
                close_win_pressed,
                del_clip_pressed,
                enter_pressed,
                enter_pressed && ctrl,
                enter_pressed && shift,
                i.key_pressed(Key::ArrowDown),
                i.key_pressed(Key::ArrowUp),
                i.key_pressed(Key::PageDown),
                i.key_pressed(Key::PageUp),
                i.key_pressed(Key::Home) && (ctrl || empty_query),
                i.key_pressed(Key::End) && (ctrl || empty_query),
            )
        });

        if escape {
            self.border_flash_until = None;
            self.system.hide_window(ctx);
            return;
        }

        if tab {
            self.toggle_window_switcher();
            return;
        }

        if f5 {
            self.reload_index(ctx, false);
            return;
        }

        if pin_toggle {
            self.toggle_pin_selected();
            return;
        }

        if close_window {
            self.close_selected_window();
            return;
        }

        if delete_clip {
            self.delete_selected_clipboard_entry();
            return;
        }

        let len = self.total_results();
        if len == 0 {
            return;
        }

        let prev_selected = self.selected;

        if down {
            self.selected = (self.selected + 1) % len;
        } else if up {
            self.selected = if self.selected == 0 {
                len - 1
            } else {
                self.selected - 1
            };
        } else if page_down {
            self.selected = (self.selected + PAGE_STEP).min(len - 1);
        } else if page_up {
            self.selected = self.selected.saturating_sub(PAGE_STEP);
        } else if home {
            self.selected = 0;
        } else if end {
            self.selected = len - 1;
        }

        if self.selected != prev_selected {
            self.scroll_to_selected = true;
        }

        if enter {
            self.execute_selected(ctx, elevated, keep_open);
        }
    }

    fn execute_selected(&mut self, ctx: &egui::Context, elevated: bool, keep_open: bool) {
        if self.window_mode_active {
            if let Some(&win_idx) = self.filtered_window_indices.get(self.selected) {
                let win = self.open_windows[win_idx].clone();
                self.border_flash_until = None;
                self.system.hide_window(ctx);
                if SystemIntegration::activate_window(win.hwnd) {
                    loggers::info("WIN", format!("Switched to window '{}'", win.title));
                } else {
                    loggers::warn(
                        "WIN",
                        format!("Window no longer available: '{}'", win.title),
                    );
                }
            }
            return;
        }

        if self.clipboard_mode_active {
            if let Some(&clip_idx) = self.filtered_clipboard_indices.get(self.selected) {
                let entry = self.clipboard_entries[clip_idx].clone();
                ctx.copy_text(entry.text);
                if keep_open {
                    loggers::info(
                        "CLP",
                        format!("Copied clipboard entry (kept open): {}", entry.preview),
                    );
                    self.status_notice = Some(StatusNotice {
                        message: format!("COPIED TO CLIPBOARD // {}", entry.preview),
                        is_error: false,
                    });
                    self.trigger_border_flash(false);
                } else {
                    loggers::info("CLP", format!("Copied clipboard entry: {}", entry.preview));
                    self.border_flash_until = None;
                    self.system.hide_window(ctx);
                }
            }
            return;
        }

        if let Some(action) = self.quick_actions.get(self.selected).cloned() {
            match action {
                QuickAction::CopyText { value, .. } => {
                    ctx.copy_text(value.clone());
                    if keep_open {
                        loggers::info(
                            "CMD",
                            format!("Copied value to clipboard (kept open): {value}"),
                        );
                        self.status_notice = Some(StatusNotice {
                            message: format!("COPIED TO CLIPBOARD // {value}"),
                            is_error: false,
                        });
                        self.trigger_border_flash(false);
                    } else {
                        loggers::info("CMD", format!("Copied value to clipboard: {value}"));
                        self.border_flash_until = None;
                        self.system.hide_window(ctx);
                    }
                }
                QuickAction::OpenUrl { url, .. } => match open_url(&url) {
                    Ok(()) => {
                        loggers::info("CMD", format!("Opened URL: {url}"));
                        self.border_flash_until = None;
                        self.system.hide_window(ctx);
                    }
                    Err(err) => {
                        loggers::error("CMD", format!("Failed to open URL '{url}': {err}"));
                        self.status_notice = Some(StatusNotice {
                            message: format!("Failed to open URL: {err}"),
                            is_error: true,
                        });
                        self.trigger_border_flash(true);
                    }
                },
                QuickAction::SystemCommand { title, kind, .. } => {
                    if kind == SystemCommandKind::ReloadIndex {
                        self.reload_index(ctx, true);
                        return;
                    }

                    loggers::info("SYS", format!("Executing system command: {title}"));
                    self.border_flash_until = None;
                    self.system.hide_window(ctx);
                    if let Err(err) = execute_system_command(kind) {
                        loggers::error("SYS", format!("System command failed ({title}): {err}"));
                    }
                }
            }
            return;
        }

        let offset = self.quick_actions.len();
        if let Some(&item_idx) = self
            .filtered_indices
            .get(self.selected.saturating_sub(offset))
        {
            let item = &self.items[item_idx];
            let result = if elevated {
                launch_item_elevated(item)
            } else {
                launch_item(item)
            };

            match result {
                Ok(()) => {
                    if elevated {
                        loggers::info("LCH", format!("Launched '{}' as Administrator", item.name));
                    } else {
                        loggers::info("LCH", format!("Launched '{}'", item.name));
                    }
                    self.history.record_launch(&item.name);
                    if let Err(err) = self.history.save() {
                        loggers::warn("HIS", format!("Failed to save launch history: {err}"));
                    }
                    self.border_flash_until = None;
                    self.system.hide_window(ctx);
                }
                Err(err) => {
                    loggers::error("LCH", format!("Failed to launch '{}': {err}", item.name));
                    self.status_notice = Some(StatusNotice {
                        message: format!("Failed to launch {}: {err}", item.name),
                        is_error: true,
                    });
                    self.trigger_border_flash(true);
                }
            }
        }
    }

    fn render_tray_menu(&mut self, ctx: &egui::Context) {
        let theme = self.theme;
        let (esc, up, down, enter, focused) = ctx.input(|i| {
            (
                i.key_pressed(Key::Escape),
                i.key_pressed(Key::ArrowUp),
                i.key_pressed(Key::ArrowDown),
                i.key_pressed(Key::Enter),
                i.focused,
            )
        });

        let mut close_menu = esc;
        let mut blurred = false;
        let mut selected = 0;

        if let UiMode::TrayMenu {
            focused_once,
            selected: sel,
        } = &mut self.mode
        {
            if focused {
                *focused_once = true;
            } else if *focused_once {
                close_menu = true;
                blurred = true;
            }

            if up {
                *sel = tray_menu_next_index(*sel, -1, TRAY_MENU_ITEM_COUNT);
            } else if down {
                *sel = tray_menu_next_index(*sel, 1, TRAY_MENU_ITEM_COUNT);
            }
            selected = *sel;
        }

        let mut chosen: Option<usize> = None;
        let open_label = format!("OPEN [{}]", self.system.hotkey_label);
        let autostart_label = if self.autostart_enabled {
            "AUTOSTART [ON]"
        } else {
            "AUTOSTART [OFF]"
        };
        let autostart_color = if self.autostart_enabled {
            theme.accent
        } else {
            theme.text_primary
        };

        let frame = egui::Frame::new()
            .fill(theme.bg_dark)
            .stroke(Stroke::new(1.0_f32, theme.accent))
            .inner_margin(Margin::same(8));

        egui::CentralPanel::default().frame(frame).show(ctx, |ui| {
            ui.label(
                RichText::new("REPLIKA // SYS")
                    .monospace()
                    .size(10.0)
                    .color(theme.accent),
            );
            ui.add_space(6.0);

            if render_tray_button(ui, &theme, &open_label, selected == 0, theme.text_primary) {
                chosen = Some(0);
            }
            ui.add_space(4.0);
            if render_tray_button(ui, &theme, autostart_label, selected == 1, autostart_color) {
                chosen = Some(1);
            }
            ui.add_space(4.0);
            if render_tray_button(ui, &theme, "VIEW LOGS", selected == 2, theme.text_primary) {
                chosen = Some(2);
            }
            ui.add_space(4.0);
            if render_tray_button(
                ui,
                &theme,
                "TERMINATE // QUIT",
                selected == 3,
                theme.status_error,
            ) {
                chosen = Some(3);
            }
        });

        if enter && !close_menu && chosen.is_none() {
            chosen = Some(selected);
        }

        match chosen {
            Some(0) => self.open_launcher_from_overlay(ctx),
            Some(1) => self.toggle_autostart(),
            Some(2) => self.open_log_view(ctx),
            Some(3) => std::process::exit(0),
            _ if close_menu => {
                self.mode = UiMode::Launcher {
                    focused_once: false,
                };
                self.restore_launcher_viewport(ctx);
                if blurred && !esc {
                    self.system.hide_window_on_blur(ctx);
                } else {
                    self.system.hide_window(ctx);
                }
            }
            _ => {}
        }
    }

    fn render_log_view(&mut self, ctx: &egui::Context) {
        let theme = self.theme;
        self.sync_logs();

        let (mut filter, mut auto_scroll) = match self.mode {
            UiMode::LogView {
                filter,
                auto_scroll,
            } => (filter, auto_scroll),
            UiMode::Launcher { .. } | UiMode::TrayMenu { .. } => return,
        };

        let (esc, copy_shortcut) = ctx.input(|i| {
            (
                i.key_pressed(Key::Escape),
                i.modifiers.ctrl && i.key_pressed(Key::C),
            )
        });

        if esc {
            self.mode = UiMode::Launcher {
                focused_once: false,
            };
            self.restore_launcher_viewport(ctx);
            self.system.hide_window(ctx);
            return;
        }

        let filtered_indices: Vec<usize> = self
            .cached_logs
            .iter()
            .enumerate()
            .filter(|(_, entry)| filter.matches(entry.level))
            .map(|(idx, _)| idx)
            .collect();

        let mut copy_requested = copy_shortcut;
        let mut clear_requested = false;
        let mut close_requested = false;
        let mut open_launcher_requested = false;

        let frame = egui::Frame::new()
            .fill(theme.bg_dark)
            .stroke(Stroke::new(1.0_f32, theme.accent))
            .inner_margin(Margin::same(12));

        egui::CentralPanel::default().frame(frame).show(ctx, |ui| {
            ui.horizontal(|ui| {
                let title_resp = ui.add(
                    egui::Label::new(
                        RichText::new("REPLIKA // SYSTEM LOGS")
                            .monospace()
                            .strong()
                            .size(11.5)
                            .color(theme.accent),
                    )
                    .sense(egui::Sense::drag()),
                );
                if title_resp.drag_started() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
                }

                ui.label(
                    RichText::new(format!(
                        "[{}/{}]",
                        filtered_indices.len(),
                        self.cached_logs.len()
                    ))
                    .monospace()
                    .size(10.5)
                    .color(theme.text_muted),
                );

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if render_toolbar_button(ui, &theme, "X", false, true) {
                        close_requested = true;
                    }
                    ui.add_space(4.0);
                    if render_toolbar_button(
                        ui,
                        &theme,
                        "ERR",
                        filter == LogFilter::ErrorOnly,
                        false,
                    ) {
                        filter = LogFilter::ErrorOnly;
                    }
                    if render_toolbar_button(
                        ui,
                        &theme,
                        "WRN+",
                        filter == LogFilter::WarnError,
                        false,
                    ) {
                        filter = LogFilter::WarnError;
                    }
                    if render_toolbar_button(ui, &theme, "ALL", filter == LogFilter::All, false) {
                        filter = LogFilter::All;
                    }
                    ui.add_space(4.0);
                    if render_toolbar_button(ui, &theme, "TAIL", auto_scroll, false) {
                        auto_scroll = !auto_scroll;
                    }
                });
            });

            ui.add_space(8.0);

            let list_height = (ui.available_height() - 34.0).max(80.0);
            ui.allocate_ui_with_layout(
                Vec2::new(ui.available_width(), list_height),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    if filtered_indices.is_empty() {
                        ui.add_space(16.0);
                        ui.label(
                            RichText::new("NO LOG ENTRIES")
                                .monospace()
                                .size(11.5)
                                .color(theme.text_muted),
                        );
                    } else {
                        egui::ScrollArea::vertical()
                            .id_salt("replika_log_scroll")
                            .auto_shrink([false, false])
                            .stick_to_bottom(auto_scroll)
                            .show_rows(
                                ui,
                                LOG_ROW_HEIGHT,
                                filtered_indices.len(),
                                |ui, row_range| {
                                    for row_idx in row_range {
                                        let entry = &self.cached_logs[filtered_indices[row_idx]];
                                        render_log_row(ui, &theme, entry, row_idx);
                                    }
                                },
                            );
                    }
                },
            );

            ui.add_space(8.0);

            ui.horizontal(|ui| {
                let status = self
                    .log_status_message
                    .as_deref()
                    .unwrap_or("ESC CLOSE // CTRL+C COPY // DRAG HEADER TO MOVE");
                ui.label(
                    RichText::new(status)
                        .monospace()
                        .size(10.0)
                        .color(theme.text_muted),
                );

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if render_toolbar_button(ui, &theme, "CLOSE", false, true) {
                        close_requested = true;
                    }
                    if render_toolbar_button(ui, &theme, "LAUNCHER", false, false) {
                        open_launcher_requested = true;
                    }
                    if render_toolbar_button(ui, &theme, "CLEAR", false, false) {
                        clear_requested = true;
                    }
                    if render_toolbar_button(ui, &theme, "COPY", false, false) {
                        copy_requested = true;
                    }
                });
            });
        });

        if let UiMode::LogView {
            filter: mode_filter,
            auto_scroll: mode_auto_scroll,
        } = &mut self.mode
        {
            *mode_filter = filter;
            *mode_auto_scroll = auto_scroll;
        }

        if copy_requested {
            let refs: Vec<&LogEntry> = filtered_indices
                .iter()
                .map(|&idx| &self.cached_logs[idx])
                .collect();
            ctx.copy_text(loggers::format_entries(&refs));
            self.log_status_message = Some(format!("COPIED {} ENTRIES", refs.len()));
        }

        if clear_requested {
            loggers::clear();
            self.sync_logs();
            self.log_status_message = Some("LOG BUFFER CLEARED".to_string());
        }

        if open_launcher_requested {
            self.open_launcher_from_overlay(ctx);
        } else if close_requested {
            self.mode = UiMode::Launcher {
                focused_once: false,
            };
            self.restore_launcher_viewport(ctx);
            self.system.hide_window(ctx);
        }
    }
}

fn render_tray_button(
    ui: &mut egui::Ui,
    theme: &Theme,
    label: &str,
    selected: bool,
    text_color: Color32,
) -> bool {
    let fill = if selected {
        theme.bg_selected
    } else {
        theme.bg_panel
    };
    let stroke = if selected {
        Stroke::new(1.0_f32, theme.accent)
    } else {
        Stroke::new(1.0_f32, theme.border_subtle)
    };
    let prefix = if selected { "> " } else { "  " };

    ui.add_sized(
        Vec2::new(ui.available_width(), 26.0),
        egui::Button::new(
            RichText::new(format!("{prefix}{label}"))
                .monospace()
                .size(11.5)
                .color(text_color),
        )
        .fill(fill)
        .stroke(stroke),
    )
    .clicked()
}

fn render_toolbar_button(
    ui: &mut egui::Ui,
    theme: &Theme,
    label: &str,
    active: bool,
    accented: bool,
) -> bool {
    let fill = if active {
        theme.bg_selected
    } else {
        theme.bg_panel
    };
    let stroke = if active || accented {
        Stroke::new(1.0_f32, theme.accent)
    } else {
        Stroke::new(1.0_f32, theme.border_subtle)
    };
    let text_color = if active || accented {
        theme.accent
    } else {
        theme.text_primary
    };

    ui.add(
        egui::Button::new(
            RichText::new(label)
                .monospace()
                .size(10.0)
                .color(text_color),
        )
        .fill(fill)
        .stroke(stroke),
    )
    .clicked()
}

fn render_log_row(ui: &mut egui::Ui, theme: &Theme, entry: &LogEntry, row_idx: usize) {
    let width = ui.available_width();
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(width, LOG_ROW_HEIGHT), egui::Sense::hover());

    let bg = if entry.level == LogLevel::Error {
        theme.bg_err_row
    } else if row_idx & 1 == 1 {
        theme.bg_panel
    } else {
        theme.bg_dark
    };
    ui.painter().rect_filled(rect, egui::CornerRadius::ZERO, bg);

    let level_color = match entry.level {
        LogLevel::Info => theme.text_muted,
        LogLevel::Warn => theme.status_warn,
        LogLevel::Error => theme.status_error,
    };

    let y = rect.center().y;
    let painter = ui.painter().with_clip_rect(rect);

    painter.text(
        Pos2::new(rect.min.x + 8.0, y),
        egui::Align2::LEFT_CENTER,
        &entry.timestamp,
        egui::FontId::monospace(10.5),
        theme.text_muted,
    );
    painter.text(
        Pos2::new(rect.min.x + 98.0, y),
        egui::Align2::LEFT_CENTER,
        entry.level.tag(),
        egui::FontId::monospace(10.5),
        level_color,
    );
    painter.text(
        Pos2::new(rect.min.x + 130.0, y),
        egui::Align2::LEFT_CENTER,
        format!("[{}]", entry.target),
        egui::FontId::monospace(10.5),
        theme.text_muted,
    );

    let msg_clip = egui::Rect::from_min_max(
        Pos2::new(rect.min.x + 174.0, rect.min.y),
        Pos2::new((rect.max.x - 8.0).max(rect.min.x + 174.0), rect.max.y),
    );
    ui.painter().with_clip_rect(msg_clip).text(
        Pos2::new(msg_clip.min.x, y),
        egui::Align2::LEFT_CENTER,
        &entry.message,
        egui::FontId::monospace(11.0),
        theme.text_primary,
    );

    response.on_hover_text(format!(
        "[{}] [{}] [{}] {}",
        entry.timestamp,
        entry.level.tag(),
        entry.target,
        entry.message
    ));
}

fn render_row(
    ui: &mut egui::Ui,
    theme: &Theme,
    title: &str,
    description: &str,
    is_selected: bool,
    is_pinned: bool,
    title_color: Color32,
) -> egui::Response {
    let row_fill = if is_selected {
        theme.bg_selected
    } else {
        theme.bg_panel
    };
    let row_stroke = if is_selected {
        Stroke::new(1.0_f32, theme.accent)
    } else {
        Stroke::new(1.0_f32, Color32::TRANSPARENT)
    };

    let row_frame = egui::Frame::new()
        .fill(row_fill)
        .stroke(row_stroke)
        .inner_margin(Margin::symmetric(10, 7));

    let inner = row_frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            let total_w = ui.available_width();
            let name_w = (total_w * 0.62).max(120.0);

            ui.allocate_ui_with_layout(
                Vec2::new(name_w, 18.0),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    if is_pinned {
                        ui.label(
                            RichText::new("[PIN]")
                                .monospace()
                                .strong()
                                .size(10.5)
                                .color(theme.accent),
                        );
                    }
                    ui.add(
                        egui::Label::new(
                            RichText::new(title).monospace().strong().color(title_color),
                        )
                        .truncate(),
                    );
                },
            );

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add(
                    egui::Label::new(
                        RichText::new(description)
                            .monospace()
                            .size(11.5)
                            .color(theme.text_muted),
                    )
                    .truncate(),
                );
            });
        });
    });

    if is_selected {
        let rect = inner.response.rect;
        let marker = Rect::from_min_max(rect.min, Pos2::new(rect.min.x + 2.5, rect.max.y));
        ui.painter()
            .rect_filled(marker, egui::CornerRadius::ZERO, theme.accent);
    }

    inner.response.interact(egui::Sense::click())
}

impl eframe::App for ReplikaApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        while let Some(event) = self.system.poll_event() {
            match event {
                SystemEvent::Shown => {
                    self.refresh_theme(ctx);
                    self.mode = UiMode::Launcher {
                        focused_once: false,
                    };
                    self.restore_launcher_viewport(ctx);
                    self.query.clear();
                    self.status_notice = None;
                    self.border_flash_until = None;
                    self.selected = 0;
                    self.needs_focus = true;
                    self.update_filter();
                    SystemIntegration::bring_to_front();
                    ctx.request_repaint();
                }
                SystemEvent::OpenTrayMenu(phys_x, phys_y) => {
                    self.refresh_theme(ctx);
                    self.autostart_enabled = SystemIntegration::is_autostart_enabled();
                    self.border_flash_until = None;
                    let ppp = ctx.pixels_per_point();
                    let menu_pos = Pos2::new(
                        (phys_x / ppp - TRAY_MENU_SIZE.x).max(8.0),
                        (phys_y / ppp - TRAY_MENU_SIZE.y - 8.0).max(8.0),
                    );
                    self.mode = UiMode::TrayMenu {
                        focused_once: false,
                        selected: 0,
                    };
                    ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(TRAY_MENU_SIZE));
                    ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(menu_pos));
                    SystemIntegration::bring_to_front();
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                    ctx.request_repaint();
                }
            }
        }

        if !self.system.is_visible() {
            return;
        }

        if matches!(self.mode, UiMode::TrayMenu { .. }) {
            self.render_tray_menu(ctx);
            return;
        }

        if matches!(self.mode, UiMode::LogView { .. }) {
            self.render_log_view(ctx);
            return;
        }

        if self.clipboard_mode_active
            && SystemIntegration::clipboard_revision() != self.clipboard_revision
        {
            self.update_filter();
        }

        let (window_focused, typed_text) = ctx.input(|i| {
            if let Some(inner) = i.viewport().inner_rect {
                self.launcher_size = inner.size();
            }
            (
                i.focused,
                i.events.iter().any(|e| matches!(e, egui::Event::Text(_))),
            )
        });

        if let UiMode::Launcher { focused_once } = &mut self.mode {
            if window_focused {
                *focused_once = true;
            } else if *focused_once {
                self.border_flash_until = None;
                self.system.hide_window_on_blur(ctx);
                return;
            }
        }

        self.handle_keyboard(ctx);
        if !self.system.is_visible() {
            return;
        }

        let theme = self.theme;
        let active_mode = self.active_mode();
        let mode_color = if active_mode.is_highlighted() {
            theme.accent
        } else {
            theme.text_muted
        };

        let border_stroke = if let Some(until) = self.border_flash_until {
            let now = Instant::now();
            if now < until {
                ctx.request_repaint_after(until.saturating_duration_since(now));
                let flash_color = if self.border_flash_is_error {
                    theme.status_error
                } else {
                    theme.accent
                };
                Stroke::new(1.5_f32, flash_color)
            } else {
                self.border_flash_until = None;
                Stroke::new(1.0_f32, theme.border_subtle)
            }
        } else {
            Stroke::new(1.0_f32, theme.border_subtle)
        };

        let frame = egui::Frame::new()
            .fill(theme.bg_dark)
            .stroke(border_stroke)
            .inner_margin(Margin::same(14));

        egui::CentralPanel::default().frame(frame).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("REPLIKA // CMD")
                        .monospace()
                        .strong()
                        .size(11.0)
                        .color(theme.accent),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        RichText::new(active_mode.badge())
                            .monospace()
                            .size(10.5)
                            .color(mode_color),
                    );
                    ui.label(
                        RichText::new("//")
                            .monospace()
                            .size(10.5)
                            .color(theme.border_subtle),
                    );
                    ui.label(
                        RichText::new(&self.count_label)
                            .monospace()
                            .size(11.0)
                            .color(theme.text_muted),
                    );
                });
            });

            ui.add_space(8.0);

            let input_response = ui.add_sized(
                Vec2::new(ui.available_width(), 34.0),
                egui::TextEdit::singleline(&mut self.query)
                    .hint_text("Apps, 'w '/Tab, 'c ' clip, :cmd, math/units, g/gh/yt...")
                    .font(egui::TextStyle::Monospace)
                    .margin(Margin::symmetric(10, 8)),
            );

            if (self.needs_focus || typed_text) && window_focused {
                input_response.request_focus();
                self.needs_focus = false;
            }

            if self.move_cursor_to_end {
                let char_len = self.query.chars().count();
                if let Some(mut state) = egui::TextEdit::load_state(ctx, input_response.id) {
                    state
                        .cursor
                        .set_char_range(Some(CCursorRange::one(CCursor::new(char_len))));
                    state.store(ctx, input_response.id);
                }
                self.move_cursor_to_end = false;
            }

            if input_response.changed() {
                self.status_notice = None;
                self.update_filter();
            }

            ui.add_space(10.0);

            if let Some(notice) = &self.status_notice {
                let color = if notice.is_error {
                    theme.status_error
                } else {
                    theme.accent
                };
                ui.label(
                    RichText::new(&notice.message)
                        .monospace()
                        .size(11.5)
                        .color(color),
                );
                ui.add_space(6.0);
            }

            let mut clicked_idx: Option<usize> = None;
            let total_rows = self.total_results();
            let list_height = (ui.available_height() - 22.0).max(80.0);

            ui.allocate_ui_with_layout(
                Vec2::new(ui.available_width(), list_height),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    let mut scroll_area = egui::ScrollArea::vertical().auto_shrink([false, false]);
                    if self.scroll_to_selected && total_rows > 0 {
                        let target_y = (self.selected as f32 * (ROW_HEIGHT + 4.0) - 100.0).max(0.0);
                        scroll_area = scroll_area.vertical_scroll_offset(target_y);
                    }

                    scroll_area.show_rows(ui, ROW_HEIGHT, total_rows, |ui, row_range| {
                        if total_rows == 0 {
                            ui.add_space(12.0);
                            let empty_msg = if self.window_mode_active {
                                "NO MATCHING OPEN WINDOWS"
                            } else if self.clipboard_mode_active {
                                "NO MATCHING CLIPBOARD ENTRIES"
                            } else {
                                "NO MATCHING ENTRIES"
                            };
                            ui.label(RichText::new(empty_msg).monospace().color(theme.text_muted));
                            return;
                        }

                        if self.window_mode_active {
                            for display_idx in row_range {
                                let is_selected = display_idx == self.selected;
                                let win_idx = self.filtered_window_indices[display_idx];
                                let win = &self.open_windows[win_idx];
                                let response = render_row(
                                    ui,
                                    &theme,
                                    &win.title,
                                    &win.description,
                                    is_selected,
                                    false,
                                    theme.text_primary,
                                );
                                if response.clicked() {
                                    self.selected = display_idx;
                                    clicked_idx = Some(display_idx);
                                }
                                ui.add_space(4.0);
                            }
                            return;
                        }

                        if self.clipboard_mode_active {
                            for display_idx in row_range {
                                let is_selected = display_idx == self.selected;
                                let clip_idx = self.filtered_clipboard_indices[display_idx];
                                let entry = &self.clipboard_entries[clip_idx];
                                let response = render_row(
                                    ui,
                                    &theme,
                                    &entry.preview,
                                    &entry.description,
                                    is_selected,
                                    false,
                                    theme.text_primary,
                                );
                                if response.clicked() {
                                    self.selected = display_idx;
                                    clicked_idx = Some(display_idx);
                                }
                                ui.add_space(4.0);
                            }
                            return;
                        }

                        let offset = self.quick_actions.len();

                        for display_idx in row_range {
                            let is_selected = display_idx == self.selected;

                            let response = if let Some(action) = self.quick_actions.get(display_idx)
                            {
                                render_row(
                                    ui,
                                    &theme,
                                    action.title(),
                                    action.description(),
                                    is_selected,
                                    false,
                                    theme.accent,
                                )
                            } else {
                                let item_idx = self.filtered_indices[display_idx - offset];
                                let item = &self.items[item_idx];
                                let is_pinned = self.history.is_pinned(&item.name);
                                render_row(
                                    ui,
                                    &theme,
                                    &item.name,
                                    &item.description,
                                    is_selected,
                                    is_pinned,
                                    theme.text_primary,
                                )
                            };

                            if response.clicked() {
                                self.selected = display_idx;
                                clicked_idx = Some(display_idx);
                            }

                            ui.add_space(4.0);
                        }
                    });
                },
            );

            self.scroll_to_selected = false;

            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(active_mode.hint())
                        .monospace()
                        .size(10.0)
                        .color(theme.text_muted),
                );
            });

            if clicked_idx.is_some() {
                let (ctrl, shift) = ctx.input(|i| (i.modifiers.ctrl, i.modifiers.shift));
                self.execute_selected(ctx, ctrl, shift);
            }
        });
    }
}

fn apply_theme_style(ctx: &egui::Context, theme: &Theme) {
    ctx.style_mut(|style| {
        style.visuals = egui::Visuals::dark();
        style.visuals.window_fill = theme.bg_dark;
        style.visuals.panel_fill = theme.bg_dark;
        style.visuals.extreme_bg_color = theme.bg_panel;
        style.visuals.selection.bg_fill = theme.bg_selected;
        style.visuals.selection.stroke = Stroke::new(1.0_f32, theme.accent);
        style.visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, theme.text_primary);
        style.visuals.text_cursor.blink = false;
        style.animation_time = 0.0;
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_window_switcher_prefix() {
        assert_eq!(parse_window_switcher_query("w "), Some(""));
        assert_eq!(parse_window_switcher_query("W code"), Some("code"));
        assert_eq!(parse_window_switcher_query("word"), None);
        assert_eq!(parse_window_switcher_query(""), None);
    }

    #[test]
    fn parses_clipboard_history_prefix() {
        assert_eq!(parse_clipboard_query("c "), Some(""));
        assert_eq!(parse_clipboard_query("C cargo"), Some("cargo"));
        assert_eq!(parse_clipboard_query("cb "), Some(""));
        assert_eq!(parse_clipboard_query("CB token"), Some("token"));
        assert_eq!(parse_clipboard_query("calc"), None);
        assert_eq!(parse_clipboard_query(""), None);
    }

    #[test]
    fn active_mode_badges_match_expected_states() {
        assert_eq!(ActiveMode::Apps.badge(), "[MODE: APPS]");
        assert_eq!(ActiveMode::Win.badge(), "[MODE: WIN]");
        assert_eq!(ActiveMode::Clip.badge(), "[MODE: CLIP]");
        assert_eq!(ActiveMode::Sys.badge(), "[MODE: SYS]");
        assert_eq!(ActiveMode::Calc.badge(), "[MODE: CALC]");
        assert_eq!(ActiveMode::Web.badge(), "[MODE: WEB]");

        assert!(!ActiveMode::Apps.is_highlighted());
        assert!(ActiveMode::Win.is_highlighted());
        assert!(ActiveMode::Clip.is_highlighted());
        assert!(ActiveMode::Sys.is_highlighted());
        assert!(ActiveMode::Calc.is_highlighted());
        assert!(ActiveMode::Web.is_highlighted());

        assert!(ActiveMode::Apps.hint().contains("CTRL+P: PIN"));
        assert!(ActiveMode::Win.hint().contains("CTRL+W"));
        assert!(ActiveMode::Clip.hint().contains("SHIFT+ENTER"));
        assert!(ActiveMode::Calc.hint().contains("SHIFT+ENTER"));
    }

    #[test]
    fn ranks_clipboard_entries_by_recency_substring_and_fuzzy() {
        let entries = vec![
            ClipboardEntry::from_text("cargo test --release".to_string()),
            ClipboardEntry::from_text("https://github.com/rust-lang/rust".to_string()),
            ClipboardEntry::from_text("fn main() {}".to_string()),
        ];

        assert_eq!(rank_clipboard_entries(&entries, ""), vec![0, 1, 2]);
        assert_eq!(rank_clipboard_entries(&entries, "github"), vec![1]);
        assert_eq!(rank_clipboard_entries(&entries, "fmain"), vec![2]);
    }

    #[test]
    fn ranks_windows_by_title_and_process() {
        let windows = vec![
            WindowEntry {
                hwnd: 1,
                title: "mod.rs - REPLIKA - Visual Studio Code".to_string(),
                title_lower: "mod.rs - replika - visual studio code".to_string(),
                description: "WIN · Code".to_string(),
                process_lower: "code".to_string(),
            },
            WindowEntry {
                hwnd: 2,
                title: "Cargo.toml".to_string(),
                title_lower: "cargo.toml".to_string(),
                description: "WIN · notepad".to_string(),
                process_lower: "notepad".to_string(),
            },
        ];

        assert_eq!(rank_windows(&windows, "code"), vec![0]);
        assert_eq!(rank_windows(&windows, "cargo"), vec![1]);
    }

    #[test]
    fn tray_menu_navigation_wraps_cleanly() {
        assert_eq!(tray_menu_next_index(0, 1, 4), 1);
        assert_eq!(tray_menu_next_index(3, 1, 4), 0);
        assert_eq!(tray_menu_next_index(0, -1, 4), 3);
        assert_eq!(tray_menu_next_index(1, -1, 4), 0);
    }

    #[test]
    fn log_filter_matches_expected_levels() {
        assert!(LogFilter::All.matches(LogLevel::Info));
        assert!(LogFilter::All.matches(LogLevel::Warn));
        assert!(LogFilter::All.matches(LogLevel::Error));

        assert!(!LogFilter::WarnError.matches(LogLevel::Info));
        assert!(LogFilter::WarnError.matches(LogLevel::Warn));
        assert!(LogFilter::WarnError.matches(LogLevel::Error));

        assert!(!LogFilter::ErrorOnly.matches(LogLevel::Info));
        assert!(!LogFilter::ErrorOnly.matches(LogLevel::Warn));
        assert!(LogFilter::ErrorOnly.matches(LogLevel::Error));
    }
}

use eframe::egui::{self, Color32, Key, Margin, Pos2, RichText, Stroke, Vec2};

use crate::commands::{QuickAction, open_url, resolve_command};
use crate::history::LaunchHistory;
use crate::indexer::load_items;
use crate::launcher::{LauncherItem, launch_item};
use crate::search::rank_items;
use crate::system::{SystemEvent, SystemIntegration};

const BG_DARK: Color32 = Color32::from_rgb(12, 13, 15);
const BG_PANEL: Color32 = Color32::from_rgb(20, 22, 26);
const BG_SELECTED: Color32 = Color32::from_rgb(42, 18, 20);
const ACCENT_RED: Color32 = Color32::from_rgb(214, 58, 52);
const BORDER_SUBTLE: Color32 = Color32::from_rgb(48, 52, 60);
const TEXT_PRIMARY: Color32 = Color32::from_rgb(228, 230, 235);
const TEXT_MUTED: Color32 = Color32::from_rgb(132, 138, 148);

const PAGE_STEP: usize = 5;
const ROW_HEIGHT: f32 = 34.0;
const TRAY_MENU_SIZE: Vec2 = Vec2::new(210.0, 96.0);

enum UiMode {
    Launcher { focused_once: bool },
    TrayMenu { focused_once: bool, selected: usize },
}

enum ActiveAction {
    Command(QuickAction),
    ReloadIndex,
}

impl ActiveAction {
    fn title(&self) -> &str {
        match self {
            Self::Command(action) => action.title(),
            Self::ReloadIndex => "RELOAD INDEX",
        }
    }

    fn description(&self) -> &str {
        match self {
            Self::Command(action) => action.description(),
            Self::ReloadIndex => "SYS // RESCAN START MENU [F5]",
        }
    }
}

fn is_reload_command(query: &str) -> bool {
    query.trim().eq_ignore_ascii_case(":reload")
}

pub struct ReplikaApp {
    query: String,
    items: Vec<LauncherItem>,
    history: LaunchHistory,
    quick_action: Option<ActiveAction>,
    filtered_indices: Vec<usize>,
    count_label: String,
    selected: usize,
    scroll_to_selected: bool,
    needs_focus: bool,
    status_message: Option<String>,
    system: SystemIntegration,
    mode: UiMode,
    launcher_size: Vec2,
}

impl ReplikaApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        apply_base_style(&cc.egui_ctx);
        let items = load_items();
        let history = LaunchHistory::load();
        let filtered_indices = rank_items(&items, "", &history);
        let count_label = format!("{} / {}", filtered_indices.len(), items.len());
        let system = SystemIntegration::init(&cc.egui_ctx);

        Self {
            query: String::new(),
            items,
            history,
            quick_action: None,
            filtered_indices,
            count_label,
            selected: 0,
            scroll_to_selected: false,
            needs_focus: false,
            status_message: None,
            system,
            mode: UiMode::Launcher {
                focused_once: false,
            },
            launcher_size: Vec2::new(640.0, 420.0),
        }
    }

    #[inline]
    fn total_results(&self) -> usize {
        self.filtered_indices.len() + usize::from(self.quick_action.is_some())
    }

    fn update_filter(&mut self) {
        self.quick_action = if is_reload_command(&self.query) {
            Some(ActiveAction::ReloadIndex)
        } else {
            resolve_command(&self.query).map(ActiveAction::Command)
        };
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

    fn reload_index(&mut self, clear_query: bool) {
        self.items = load_items();
        if clear_query {
            self.query.clear();
            self.selected = 0;
            self.needs_focus = true;
        }
        self.update_filter();
        self.status_message = Some(format!("INDEX RELOADED // {} ENTRIES", self.items.len()));
    }

    fn restore_launcher_viewport(&self, ctx: &egui::Context) {
        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(self.launcher_size));
    }

    fn handle_keyboard(&mut self, ctx: &egui::Context) {
        let len = self.total_results();

        let (escape, f5, enter, down, up, page_down, page_up, home, end) = ctx.input(|i| {
            let ctrl = i.modifiers.ctrl;
            let empty_query = self.query.is_empty();
            (
                i.key_pressed(Key::Escape),
                i.key_pressed(Key::F5),
                i.key_pressed(Key::Enter),
                i.key_pressed(Key::ArrowDown),
                i.key_pressed(Key::ArrowUp),
                i.key_pressed(Key::PageDown),
                i.key_pressed(Key::PageUp),
                i.key_pressed(Key::Home) && (ctrl || empty_query),
                i.key_pressed(Key::End) && (ctrl || empty_query),
            )
        });

        if escape {
            self.system.hide_window(ctx);
            return;
        }

        if f5 {
            self.reload_index(false);
            return;
        }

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
            self.execute_selected(ctx);
        }
    }

    fn execute_selected(&mut self, ctx: &egui::Context) {
        if let Some(action) = self.quick_action.as_ref().filter(|_| self.selected == 0) {
            match action {
                ActiveAction::Command(QuickAction::CopyText { value, .. }) => {
                    ctx.copy_text(value.clone());
                    self.status_message = Some(format!("COPIED: {value}"));
                }
                ActiveAction::Command(QuickAction::OpenUrl { url, .. }) => match open_url(url) {
                    Ok(()) => self.system.hide_window(ctx),
                    Err(err) => {
                        self.status_message = Some(format!("Failed to open URL: {err}"));
                    }
                },
                ActiveAction::ReloadIndex => {
                    self.reload_index(true);
                }
            }
            return;
        }

        let offset = usize::from(self.quick_action.is_some());
        if let Some(&item_idx) = self
            .filtered_indices
            .get(self.selected.saturating_sub(offset))
        {
            let item = &self.items[item_idx];
            match launch_item(item) {
                Ok(()) => {
                    self.history.record_launch(&item.name);
                    let _ = self.history.save();
                    self.system.hide_window(ctx);
                }
                Err(err) => {
                    self.status_message = Some(format!("Failed to launch {}: {err}", item.name));
                }
            }
        }
    }

    fn render_tray_menu(&mut self, ctx: &egui::Context) {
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

            if up || down {
                *sel = 1 - *sel;
            }
            selected = *sel;
        }

        let mut do_open = false;
        let mut do_quit = false;
        let hotkey_label = &self.system.hotkey_label;

        let open_selected = selected == 0;
        let quit_selected = selected == 1;

        let frame = egui::Frame::new()
            .fill(BG_DARK)
            .stroke(Stroke::new(1.0_f32, ACCENT_RED))
            .inner_margin(Margin::same(8));

        egui::CentralPanel::default().frame(frame).show(ctx, |ui| {
            ui.label(
                RichText::new("REPLIKA // SYS")
                    .monospace()
                    .size(10.0)
                    .color(ACCENT_RED),
            );
            ui.add_space(6.0);

            let open_fill = if open_selected { BG_SELECTED } else { BG_PANEL };
            let open_stroke = if open_selected {
                Stroke::new(1.0_f32, ACCENT_RED)
            } else {
                Stroke::new(1.0_f32, BORDER_SUBTLE)
            };
            let open_prefix = if open_selected { "> " } else { "  " };

            let open_btn = ui.add_sized(
                Vec2::new(ui.available_width(), 26.0),
                egui::Button::new(
                    RichText::new(format!("{open_prefix}OPEN [{hotkey_label}]"))
                        .monospace()
                        .size(11.5)
                        .color(TEXT_PRIMARY),
                )
                .fill(open_fill)
                .stroke(open_stroke),
            );
            if open_btn.clicked() {
                do_open = true;
            }

            ui.add_space(4.0);

            let quit_fill = if quit_selected { BG_SELECTED } else { BG_PANEL };
            let quit_stroke = if quit_selected {
                Stroke::new(1.0_f32, ACCENT_RED)
            } else {
                Stroke::new(1.0_f32, BORDER_SUBTLE)
            };
            let quit_prefix = if quit_selected { "> " } else { "  " };

            let quit_btn = ui.add_sized(
                Vec2::new(ui.available_width(), 26.0),
                egui::Button::new(
                    RichText::new(format!("{quit_prefix}TERMINATE // QUIT"))
                        .monospace()
                        .size(11.5)
                        .color(ACCENT_RED),
                )
                .fill(quit_fill)
                .stroke(quit_stroke),
            );
            if quit_btn.clicked() {
                do_quit = true;
            }
        });

        if enter && !close_menu {
            if selected == 0 {
                do_open = true;
            } else {
                do_quit = true;
            }
        }

        if do_quit {
            std::process::exit(0);
        } else if do_open {
            self.mode = UiMode::Launcher {
                focused_once: false,
            };
            self.restore_launcher_viewport(ctx);
            let ppp = ctx.pixels_per_point();
            let phys_w = (self.launcher_size.x * ppp).round() as i32;
            let phys_h = (self.launcher_size.y * ppp).round() as i32;
            SystemIntegration::center_on_cursor_monitor(Some((phys_w, phys_h)));
            self.query.clear();
            self.status_message = None;
            self.selected = 0;
            self.needs_focus = true;
            self.update_filter();
            SystemIntegration::bring_to_front();
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            ctx.request_repaint();
        } else if close_menu {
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
    }
}

fn render_row(
    ui: &mut egui::Ui,
    title: &str,
    description: &str,
    is_selected: bool,
    title_color: Color32,
) -> egui::Response {
    let row_fill = if is_selected { BG_SELECTED } else { BG_PANEL };
    let row_stroke = if is_selected {
        Stroke::new(1.0_f32, ACCENT_RED)
    } else {
        Stroke::new(1.0_f32, Color32::TRANSPARENT)
    };

    let row_frame = egui::Frame::new()
        .fill(row_fill)
        .stroke(row_stroke)
        .inner_margin(Margin::symmetric(10, 7));

    row_frame
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let total_w = ui.available_width();
                let name_w = (total_w * 0.62).max(120.0);

                ui.allocate_ui_with_layout(
                    Vec2::new(name_w, 18.0),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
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
                                .color(TEXT_MUTED),
                        )
                        .truncate(),
                    );
                });
            });
        })
        .response
        .interact(egui::Sense::click())
}

impl eframe::App for ReplikaApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        while let Some(event) = self.system.poll_event() {
            match event {
                SystemEvent::Shown => {
                    self.mode = UiMode::Launcher {
                        focused_once: false,
                    };
                    self.restore_launcher_viewport(ctx);
                    self.query.clear();
                    self.status_message = None;
                    self.selected = 0;
                    self.needs_focus = true;
                    self.update_filter();
                    SystemIntegration::bring_to_front();
                    ctx.request_repaint();
                }
                SystemEvent::OpenTrayMenu(phys_x, phys_y) => {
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
                self.system.hide_window_on_blur(ctx);
                return;
            }
        }

        self.handle_keyboard(ctx);
        if !self.system.is_visible() {
            return;
        }

        let frame = egui::Frame::new()
            .fill(BG_DARK)
            .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
            .inner_margin(Margin::same(14));

        egui::CentralPanel::default().frame(frame).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("REPLIKA // CMD")
                        .monospace()
                        .size(11.0)
                        .color(ACCENT_RED),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        RichText::new(&self.count_label)
                            .monospace()
                            .size(11.0)
                            .color(TEXT_MUTED),
                    );
                });
            });

            ui.add_space(8.0);

            let input_response = ui.add_sized(
                Vec2::new(ui.available_width(), 34.0),
                egui::TextEdit::singleline(&mut self.query)
                    .hint_text("Search apps, math (2+2), web (g/gh/yt), or :reload...")
                    .font(egui::TextStyle::Monospace)
                    .margin(Margin::symmetric(10, 8)),
            );

            if (self.needs_focus || typed_text) && window_focused {
                input_response.request_focus();
                self.needs_focus = false;
            }

            if input_response.changed() {
                self.status_message = None;
                self.update_filter();
            }

            ui.add_space(10.0);

            if let Some(msg) = &self.status_message {
                ui.label(RichText::new(msg).monospace().size(12.0).color(ACCENT_RED));
                ui.add_space(6.0);
            }

            let mut clicked_idx: Option<usize> = None;
            let total_rows = self.total_results();

            let mut scroll_area = egui::ScrollArea::vertical().auto_shrink([false, false]);
            if self.scroll_to_selected && total_rows > 0 {
                let target_y = (self.selected as f32 * (ROW_HEIGHT + 4.0) - 100.0).max(0.0);
                scroll_area = scroll_area.vertical_scroll_offset(target_y);
            }

            scroll_area.show_rows(ui, ROW_HEIGHT, total_rows, |ui, row_range| {
                if total_rows == 0 {
                    ui.add_space(12.0);
                    ui.label(
                        RichText::new("NO MATCHING ENTRIES")
                            .monospace()
                            .color(TEXT_MUTED),
                    );
                    return;
                }

                let offset = usize::from(self.quick_action.is_some());

                for display_idx in row_range {
                    let is_selected = display_idx == self.selected;

                    let response = if let Some(action) =
                        self.quick_action.as_ref().filter(|_| display_idx == 0)
                    {
                        render_row(
                            ui,
                            action.title(),
                            action.description(),
                            is_selected,
                            ACCENT_RED,
                        )
                    } else {
                        let item_idx = self.filtered_indices[display_idx - offset];
                        let item = &self.items[item_idx];
                        render_row(ui, &item.name, &item.description, is_selected, TEXT_PRIMARY)
                    };

                    if response.clicked() {
                        self.selected = display_idx;
                        clicked_idx = Some(display_idx);
                    }

                    ui.add_space(4.0);
                }
            });

            self.scroll_to_selected = false;

            if clicked_idx.is_some() {
                self.execute_selected(ctx);
            }
        });
    }
}

fn apply_base_style(ctx: &egui::Context) {
    ctx.style_mut(|style| {
        style.visuals = egui::Visuals::dark();
        style.visuals.window_fill = BG_DARK;
        style.visuals.panel_fill = BG_DARK;
        style.visuals.extreme_bg_color = BG_PANEL;
        style.visuals.selection.bg_fill = BG_SELECTED;
        style.visuals.selection.stroke = Stroke::new(1.0_f32, ACCENT_RED);
        style.visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
        style.visuals.text_cursor.blink = false;
        style.animation_time = 0.0;
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_reload_command_case_insensitively() {
        assert!(is_reload_command(":reload"));
        assert!(is_reload_command("  :RELOAD  "));
        assert!(!is_reload_command(":relo"));
        assert!(!is_reload_command("reload"));
        assert!(!is_reload_command(""));
    }
}

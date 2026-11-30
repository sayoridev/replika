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
const TRAY_MENU_SIZE: Vec2 = Vec2::new(210.0, 96.0);

enum UiMode {
    Launcher,
    TrayMenu { focused_once: bool, selected: usize },
}

pub struct ReplikaApp {
    query: String,
    items: Vec<LauncherItem>,
    history: LaunchHistory,
    quick_action: Option<QuickAction>,
    filtered_indices: Vec<usize>,
    selected: usize,
    scroll_to_selected: bool,
    status_message: Option<String>,
    system: SystemIntegration,
    mode: UiMode,
    launcher_size: Vec2,
    launcher_pos: Option<Pos2>,
}

impl ReplikaApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        apply_base_style(&cc.egui_ctx);
        let items = load_items();
        let history = LaunchHistory::load();
        let filtered_indices = rank_items(&items, "", &history);
        let system = SystemIntegration::init(&cc.egui_ctx);

        Self {
            query: String::new(),
            items,
            history,
            quick_action: None,
            filtered_indices,
            selected: 0,
            scroll_to_selected: false,
            status_message: None,
            system,
            mode: UiMode::Launcher,
            launcher_size: Vec2::new(680.0, 420.0),
            launcher_pos: None,
        }
    }

    fn total_results(&self) -> usize {
        self.filtered_indices.len() + usize::from(self.quick_action.is_some())
    }

    fn update_filter(&mut self) {
        self.quick_action = resolve_command(&self.query);
        self.filtered_indices = rank_items(&self.items, &self.query, &self.history);
        let total = self.total_results();
        if total == 0 {
            self.selected = 0;
        } else if self.selected >= total {
            self.selected = total - 1;
        }
        self.scroll_to_selected = true;
    }

    fn restore_launcher_viewport(&self, ctx: &egui::Context) {
        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(self.launcher_size));
        if let Some(pos) = self.launcher_pos {
            ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(pos));
        }
    }

    fn handle_keyboard(&mut self, ctx: &egui::Context) {
        let len = self.total_results();

        let (escape, enter, down, up, page_down, page_up, home, end) = ctx.input(|i| {
            let ctrl = i.modifiers.ctrl;
            let empty_query = self.query.is_empty();
            (
                i.key_pressed(Key::Escape),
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
            self.system.hide_window();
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
                QuickAction::CopyText { value, .. } => {
                    ctx.copy_text(value.clone());
                    self.status_message = Some(format!("COPIED: {value}"));
                }
                QuickAction::OpenUrl { url, .. } => match open_url(url) {
                    Ok(()) => self.system.hide_window(),
                    Err(err) => {
                        self.status_message = Some(format!("Failed to open URL: {err}"));
                    }
                },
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
                    self.system.hide_window();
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
            }

            if up || down {
                *sel = 1 - *sel;
            }
            selected = *sel;
        }

        let mut do_open = false;
        let mut do_quit = false;
        let hotkey_label = self.system.hotkey_label.clone();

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
            self.mode = UiMode::Launcher;
            self.restore_launcher_viewport(ctx);
            self.query.clear();
            self.status_message = None;
            self.selected = 0;
            self.update_filter();
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        } else if close_menu {
            self.mode = UiMode::Launcher;
            self.restore_launcher_viewport(ctx);
            self.system.hide_window();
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
        if matches!(self.mode, UiMode::Launcher) {
            ctx.input(|i| {
                if let Some(inner) = i.viewport().inner_rect {
                    self.launcher_size = inner.size();
                }
                if let Some(outer) = i.viewport().outer_rect {
                    self.launcher_pos = Some(outer.min);
                }
            });
        }

        for event in self.system.poll_events() {
            match event {
                SystemEvent::Shown => {
                    self.mode = UiMode::Launcher;
                    self.restore_launcher_viewport(ctx);
                    self.query.clear();
                    self.status_message = None;
                    self.selected = 0;
                    self.update_filter();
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
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                }
            }
        }

        if matches!(self.mode, UiMode::TrayMenu { .. }) {
            self.render_tray_menu(ctx);
            return;
        }

        self.handle_keyboard(ctx);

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
                        RichText::new(format!("{} / {}", self.total_results(), self.items.len()))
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
                    .hint_text("Search apps, math (2+2), or web (g / gh / yt)...")
                    .font(egui::TextStyle::Monospace)
                    .margin(Margin::symmetric(10, 8)),
            );

            input_response.request_focus();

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

            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    if self.total_results() == 0 {
                        ui.add_space(12.0);
                        ui.label(
                            RichText::new("NO MATCHING ENTRIES")
                                .monospace()
                                .color(TEXT_MUTED),
                        );
                        return;
                    }

                    if let Some(action) = self.quick_action.clone() {
                        let is_selected = self.selected == 0;
                        let response = render_row(
                            ui,
                            action.title(),
                            action.description(),
                            is_selected,
                            ACCENT_RED,
                        );

                        if is_selected && self.scroll_to_selected {
                            response.scroll_to_me(Some(egui::Align::Center));
                        }

                        if response.clicked() {
                            self.selected = 0;
                            clicked_idx = Some(0);
                        }

                        ui.add_space(4.0);
                    }

                    let offset = usize::from(self.quick_action.is_some());
                    for (pos, &item_idx) in self.filtered_indices.iter().enumerate() {
                        let display_idx = pos + offset;
                        let item = &self.items[item_idx];
                        let is_selected = display_idx == self.selected;

                        let response = render_row(
                            ui,
                            &item.name,
                            &item.description,
                            is_selected,
                            TEXT_PRIMARY,
                        );

                        if is_selected && self.scroll_to_selected {
                            response.scroll_to_me(Some(egui::Align::Center));
                        }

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
    let mut visuals = egui::Visuals::dark();
    visuals.window_fill = BG_DARK;
    visuals.panel_fill = BG_DARK;
    visuals.extreme_bg_color = BG_PANEL;
    visuals.selection.bg_fill = BG_SELECTED;
    visuals.selection.stroke = Stroke::new(1.0_f32, ACCENT_RED);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    ctx.set_visuals(visuals);
}

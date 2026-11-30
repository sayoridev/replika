use eframe::egui::{self, Color32, Key, Margin, RichText, Stroke, Vec2};

use crate::history::LaunchHistory;
use crate::indexer::load_items;
use crate::launcher::{LauncherItem, launch_item};
use crate::search::rank_items;

const BG_DARK: Color32 = Color32::from_rgb(12, 13, 15);
const BG_PANEL: Color32 = Color32::from_rgb(20, 22, 26);
const BG_SELECTED: Color32 = Color32::from_rgb(42, 18, 20);
const ACCENT_RED: Color32 = Color32::from_rgb(214, 58, 52);
const BORDER_SUBTLE: Color32 = Color32::from_rgb(48, 52, 60);
const TEXT_PRIMARY: Color32 = Color32::from_rgb(228, 230, 235);
const TEXT_MUTED: Color32 = Color32::from_rgb(132, 138, 148);

const PAGE_STEP: usize = 5;

pub struct ReplikaApp {
    query: String,
    items: Vec<LauncherItem>,
    history: LaunchHistory,
    filtered_indices: Vec<usize>,
    selected: usize,
    status_error: Option<String>,
}

impl ReplikaApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        apply_base_style(&cc.egui_ctx);
        let items = load_items();
        let history = LaunchHistory::load();
        let filtered_indices = (0..items.len()).collect();

        Self {
            query: String::new(),
            items,
            history,
            filtered_indices,
            selected: 0,
            status_error: None,
        }
    }

    fn update_filter(&mut self) {
        self.filtered_indices = rank_items(&self.items, &self.query, &self.history);
        if self.filtered_indices.is_empty() {
            self.selected = 0;
        } else if self.selected >= self.filtered_indices.len() {
            self.selected = self.filtered_indices.len() - 1;
        }
    }

    fn handle_keyboard(&mut self, ctx: &egui::Context) {
        let len = self.filtered_indices.len();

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
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }

        if len == 0 {
            return;
        }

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

        if enter {
            self.execute_selected(ctx);
        }
    }

    fn execute_selected(&mut self, ctx: &egui::Context) {
        if let Some(&item_idx) = self.filtered_indices.get(self.selected) {
            let item = &self.items[item_idx];
            match launch_item(item) {
                Ok(()) => {
                    self.history.record_launch(&item.name);
                    let _ = self.history.save();
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                Err(err) => {
                    self.status_error = Some(format!("Failed to launch {}: {err}", item.name));
                }
            }
        }
    }
}

impl eframe::App for ReplikaApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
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
                        RichText::new(format!(
                            "{} / {}",
                            self.filtered_indices.len(),
                            self.items.len()
                        ))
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
                    .hint_text("Type to search applications...")
                    .font(egui::TextStyle::Monospace)
                    .margin(Margin::symmetric(10, 8)),
            );

            input_response.request_focus();

            if input_response.changed() {
                self.status_error = None;
                self.update_filter();
            }

            ui.add_space(10.0);

            if let Some(err) = &self.status_error {
                ui.label(RichText::new(err).monospace().size(12.0).color(ACCENT_RED));
                ui.add_space(6.0);
            }

            let mut clicked_idx: Option<usize> = None;

            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    if self.filtered_indices.is_empty() {
                        ui.add_space(12.0);
                        ui.label(
                            RichText::new("NO MATCHING ENTRIES")
                                .monospace()
                                .color(TEXT_MUTED),
                        );
                        return;
                    }

                    for (pos, &item_idx) in self.filtered_indices.iter().enumerate() {
                        let item = &self.items[item_idx];
                        let is_selected = pos == self.selected;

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

                        let response = row_frame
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
                                                    RichText::new(&item.name)
                                                        .monospace()
                                                        .strong()
                                                        .color(TEXT_PRIMARY),
                                                )
                                                .truncate(),
                                            );
                                        },
                                    );

                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(&item.description)
                                                        .monospace()
                                                        .size(11.5)
                                                        .color(TEXT_MUTED),
                                                )
                                                .truncate(),
                                            );
                                        },
                                    );
                                });
                            })
                            .response
                            .interact(egui::Sense::click());

                        if is_selected {
                            response.scroll_to_me(Some(egui::Align::Center));
                        }

                        if response.clicked() {
                            self.selected = pos;
                            clicked_idx = Some(pos);
                        }

                        ui.add_space(4.0);
                    }
                });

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

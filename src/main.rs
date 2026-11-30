#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;
mod history;
mod indexer;
mod launcher;
mod search;
mod system;
mod ui;

use eframe::egui;

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([640.0, 420.0])
            .with_min_inner_size([480.0, 300.0])
            .with_decorations(false)
            .with_always_on_top(),
        centered: true,
        ..Default::default()
    };

    eframe::run_native(
        "REPLIKA",
        options,
        Box::new(|cc| Ok(Box::new(ui::ReplikaApp::new(cc)))),
    )
}

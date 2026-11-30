#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod launcher;
mod ui;

use eframe::egui;

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("REPLIKA")
            .with_inner_size([680.0, 420.0])
            .with_decorations(false)
            .with_always_on_top()
            .with_resizable(false),
        centered: true,
        ..Default::default()
    };

    eframe::run_native(
        "REPLIKA",
        options,
        Box::new(|cc| Ok(Box::new(ui::ReplikaApp::new(cc)))),
    )
}

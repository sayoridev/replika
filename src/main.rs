#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;
mod config;
mod history;
mod indexer;
mod launcher;
mod loggers;
mod search;
mod system;
mod theme;
mod ui;

use eframe::egui;

fn main() -> eframe::Result<()> {
    let Some(_instance_guard) = system::SingleInstanceGuard::acquire() else {
        return Ok(());
    };

    loggers::info("SYS", "REPLIKA starting up");

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([640.0, 420.0])
            .with_min_inner_size([480.0, 300.0])
            .with_position([-32000.0, -32000.0])
            .with_decorations(false)
            .with_always_on_top(),
        multisampling: 0,
        depth_buffer: 0,
        stencil_buffer: 0,
        dithering: false,
        persist_window: false,
        ..Default::default()
    };

    let result = eframe::run_native(
        "REPLIKA",
        options,
        Box::new(|cc| Ok(Box::new(ui::ReplikaApp::new(cc)))),
    );

    if let Err(err) = &result {
        loggers::error("SYS", format!("eframe exited with error: {err}"));
    }

    result
}

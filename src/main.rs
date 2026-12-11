// AI Game Builder: one window to run the local AI loop for several game projects.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod config;
mod logs;
mod procs;
mod setup;
mod tasks;
mod ui;
mod update;

use eframe::egui;

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1000.0, 650.0])
            .with_title("AI Game Builder"),
        ..Default::default()
    };
    eframe::run_native(
        "AI Game Builder",
        options,
        Box::new(|_cc| Ok(Box::new(ui::App::new()))),
    )
}

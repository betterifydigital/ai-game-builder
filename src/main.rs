// AI Game Builder: one window to run the local AI loop for several game projects.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod agents;
mod browse;
mod companion;
mod config;
mod fixer;
mod localai;
mod logs;
mod metrics;
mod pathenv;
mod planner;
mod procs;
mod roles;
mod scripts;
mod setup;
mod stats;
mod theme;
mod tokens;
mod tasks;
mod ui;
mod update;

use eframe::egui;

// Window and taskbar icon drawn in code: dark rounded square with a green loop ring.
fn app_icon() -> egui::IconData {
    let size = 64usize;
    let mut rgba = vec![0u8; size * size * 4];
    for y in 0..size {
        for x in 0..size {
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            let c = size as f32 / 2.0;
            // rounded square mask
            let (dx, dy) = ((fx - c).abs() - (c - 12.0), (fy - c).abs() - (c - 12.0));
            let inside = dx.max(0.0).hypot(dy.max(0.0)) <= 12.0;
            if !inside {
                continue;
            }
            let d = (fx - c).hypot(fy - c);
            let (r, g, b) = if (13.0..=22.0).contains(&d) || d <= 6.0 {
                (80, 200, 120)
            } else {
                (30, 34, 40)
            };
            let i = (y * size + x) * 4;
            rgba[i..i + 4].copy_from_slice(&[r, g, b, 255]);
        }
    }
    egui::IconData { rgba, width: size as u32, height: size as u32 }
}

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1000.0, 650.0])
            .with_min_inner_size([860.0, 600.0])
            .with_title("AI Game Builder")
            .with_icon(app_icon()),
        ..Default::default()
    };
    eframe::run_native(
        "AI Game Builder",
        options,
        Box::new(|_cc| Ok(Box::new(ui::App::new()))),
    )
}

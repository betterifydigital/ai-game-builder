// Performance tab in the Calm minimal design: resource tiles, outcome tiles, 14 day chart, last tasks.
use super::*;
use crate::theme::{self, BORDER, CARD, MUTED, RED_TEXT, SECONDARY, TEXT};
use eframe::egui::{Align, Layout, Stroke};

fn tile_width(avail: f32, cols: usize) -> f32 {
    ((avail - (cols as f32 - 1.0) * 8.0) / cols as f32 - 26.0).max(70.0)
}

// A tile with a value and a thin progress bar.
fn resource_tile(ui: &mut egui::Ui, title: &str, value: &str, frac: f32, caption: &str, w: f32) {
    egui::Frame::new()
        .fill(CARD)
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(theme::radius(12))
        .inner_margin(egui::Margin::same(12))
        .show(ui, |ui| {
            ui.set_width(w);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                ui.label(RichText::new(title).size(12.0).color(SECONDARY));
                ui.label(RichText::new(value).size(22.0).strong().color(TEXT));
                let (rect, _) = ui.allocate_exact_size(egui::vec2(w, 6.0), egui::Sense::hover());
                ui.painter().rect_filled(rect, 3.0, BORDER);
                let mut fill = rect;
                fill.set_width(rect.width() * frac.clamp(0.0, 1.0));
                ui.painter().rect_filled(fill, 3.0, GREEN);
                ui.label(RichText::new(caption).size(11.0).color(MUTED));
            });
        });
}

fn hours_text(open: f32, avg_min: f32) -> String {
    let h = open * avg_min / 60.0;
    if h < 1.0 {
        format!("about {} minutes", (h * 60.0).round().max(1.0) as u32)
    } else {
        let lo = (h * 0.8).floor().max(1.0) as u32;
        let hi = (h * 1.2).ceil().max(lo as f32 + 1.0) as u32;
        format!("about {lo} to {hi} hours")
    }
}

impl App {
    pub(super) fn tab_stats(&mut self, ui: &mut egui::Ui, game: &Game) {
        if self.perf_for != game.path || self.perf_time.elapsed() > Duration::from_secs(20) {
            if self.perf_for != game.path {
                if let Ok(mut p) = self.perf.lock() {
                    *p = None;
                }
            }
            self.perf_for = game.path.clone();
            self.perf_time = Instant::now();
            let shared = self.perf.clone();
            let path = game.path.clone();
            std::thread::spawn(move || {
                let r = stats::load(&path);
                if let Ok(mut p) = shared.lock() {
                    *p = r;
                }
            });
        }
        let avail = ui.available_width();

        // Computer use
        ui.horizontal(|ui| {
            theme::section_title(ui, "Computer use");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| match self.live.lock().ok().and_then(|g| *g) {
                Some(m) if metrics::now() - m.ts < 60 => {
                    ui.label(RichText::new(format!("Live sample from {} sec ago", (metrics::now() - m.ts).max(0))).size(12.0).color(SECONDARY));
                    theme::dot(ui, GREEN);
                }
                _ => {
                    ui.label(RichText::new("Shown while the AI loop runs and this app is open").size(12.0).color(MUTED));
                }
            });
        });
        let cols = if avail < 680.0 { 2 } else { 4 };
        let w = tile_width(avail, cols);
        match self.live.lock().ok().and_then(|g| *g) {
            Some(m) if metrics::now() - m.ts < 60 => {
                let ram = m.ram_used as f32 / 1024.0;
                let total = (m.ram_total as f32 / 1024.0).max(0.1);
                let oll = m.ollama as f32 / 1024.0;
                let mut tiles: Vec<(String, String, f32, String)> = vec![
                    ("Memory".into(), format!("{ram:.1} / {total:.0} GB"), ram / total, "This computer".into()),
                    ("Ollama memory".into(), format!("{oll:.1} GB"), oll / total, format!("{:.0}% of computer memory", oll / total * 100.0)),
                ];
                if m.gpu >= 0 {
                    let vram = m.vram as f32 / 1024.0;
                    let vt = (m.vram_total as f32 / 1024.0).max(0.1);
                    tiles.push(("GPU".into(), format!("{}%", m.gpu), m.gpu as f32 / 100.0, "Graphics processor".into()));
                    tiles.push(("GPU memory".into(), format!("{vram:.1} / {vt:.0} GB"), vram / vt, "Graphics memory".into()));
                }
                for chunk in tiles.chunks(cols) {
                    ui.horizontal(|ui| {
                        for (t, v, f, c) in chunk {
                            resource_tile(ui, t, v, *f, c, w);
                        }
                    });
                }
                if m.gpu < 0 {
                    ui.label(RichText::new("No NVIDIA graphics card found (nvidia-smi missing), so GPU use is not shown.").size(12.0).color(MUTED));
                }
            }
            _ => {
                theme::card(ui, CARD, BORDER, |ui| {
                    ui.label(RichText::new("No live reading yet. Start the AI loop and keep this app open.").color(SECONDARY));
                });
            }
        }
        ui.add_space(10.0);

        // Tokens
        theme::section_title(ui, "Tokens");
        let lt = crate::tokens::local(&game.path);
        let ct = crate::tokens::claude(&game.path);
        let tcols = if avail < 680.0 { 2 } else { 4 };
        let tw = tile_width(avail, tcols);
        let tok: Vec<(&str, String, String, egui::Color32)> = vec![
            ("Local model today", format!("{} in / {} out", crate::tokens::fmt(lt.today_in), crate::tokens::fmt(lt.today_out)), "Free, runs on this computer".to_string(), TEXT),
            ("Local model total", format!("{} in / {} out", crate::tokens::fmt(lt.total_in), crate::tokens::fmt(lt.total_out)), "Counted from loop.log".to_string(), TEXT),
            ("Claude today", format!("{} in / {} out", crate::tokens::fmt(ct.today_in), crate::tokens::fmt(ct.today_out)), "Fix with Claude (Haiku)".to_string(), TEXT),
            ("Claude total", format!("{} in / {} out", crate::tokens::fmt(ct.total_in), crate::tokens::fmt(ct.total_out)), format!("{} runs, about ${:.2}", ct.runs, ct.total_cost), TEXT),
        ];
        for chunk in tok.chunks(tcols) {
            ui.horizontal(|ui| {
                for (t, v, c, col) in chunk {
                    theme::tile(ui, t, v, c, *col, tw);
                }
            });
        }
        let trows = crate::tokens::rows(&game.path, 12);
        if !trows.is_empty() {
            ui.add_space(6.0);
            theme::card(ui, CARD, BORDER, |ui| {
                ui.label(RichText::new("Tokens per task and model").strong().color(TEXT));
                ui.label(RichText::new("Local numbers belong to the task the loop was on when they were written. Claude numbers belong to the file it fixed.").size(11.0).color(MUTED));
                for r in &trows {
                    ui.horizontal(|ui| {
                        theme::pill(ui, &r.model, SECONDARY, theme::RAISED);
                        ui.label(RichText::new(format!("{} in / {} out", crate::tokens::fmt(r.tin), crate::tokens::fmt(r.tout))).size(12.0).color(SECONDARY));
                        if r.cost > 0.0 {
                            ui.label(RichText::new(format!("${:.3}", r.cost)).size(12.0).color(MUTED));
                        }
                        let short: String = r.task.chars().take(90).collect();
                        ui.add(egui::Label::new(RichText::new(short).size(12.0).color(TEXT)).truncate()).on_hover_text(&r.task);
                    });
                }
            });
        }
        ui.add_space(10.0);

        let Some(s) = self.perf.lock().ok().and_then(|g| g.clone()) else {
            ui.label(RichText::new("Reading the git history...").color(ORANGE));
            return;
        };
        // Outcomes
        let sp = s.success_pct.map(|p| format!("{p:.0}%")).unwrap_or("-".into());
        let avg = s.avg_min.map(|m| format!("{}m {:02}s", (m * 60.0) as u32 / 60, (m * 60.0) as u32 % 60)).unwrap_or("-".into());
        let items: Vec<(&str, String, &str, egui::Color32)> = vec![
            ("Done today", s.done_today.to_string(), "Since midnight", TEXT),
            ("Done last 7 days", s.done_7.to_string(), "Finished tasks", TEXT),
            ("Success rate", sp, "Last 30 days", GREEN),
            ("Blocked", s.blocked_7.to_string(), "Last 7 days", if s.blocked_7 > 0 { RED_TEXT } else { TEXT }),
            ("Average time", avg, "Per finished task", TEXT),
            ("Total done", s.total_done.to_string(), "All time", TEXT),
        ];
        let cols = if avail < 720.0 { 3 } else { 6 };
        let w = tile_width(avail, cols);
        for chunk in items.chunks(cols) {
            ui.horizontal(|ui| {
                for (t, v, c, col) in chunk {
                    theme::tile(ui, t, v, c, *col, w);
                }
            });
        }
        if let Some(m) = s.avg_min {
            let open = self.tasks.open.len() as f32;
            if open > 0.0 {
                ui.label(RichText::new(format!("Open tasks will take {}, based on recent tasks. This is an estimate, not a deadline.", hours_text(open, m))).size(13.0).color(SECONDARY));
            }
        }
        ui.add_space(10.0);

        // 14 day chart
        theme::card(ui, CARD, BORDER, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Tasks over the last 14 days").strong().color(TEXT));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    theme::dot(ui, theme::RED);
                    ui.label(RichText::new("Blocked").size(12.0).color(SECONDARY));
                    theme::dot(ui, GREEN);
                    ui.label(RichText::new("Done").size(12.0).color(SECONDARY));
                });
            });
            let max = s.days.iter().map(|d| d.1 + d.2).max().unwrap_or(1).max(1) as f32;
            let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 150.0), egui::Sense::hover());
            let painter = ui.painter_at(rect);
            let base = rect.bottom() - 18.0;
            let plot_h = rect.height() - 32.0;
            for k in 0..=2 {
                let y = base - plot_h * k as f32 / 2.0;
                painter.line_segment([egui::pos2(rect.left() + 24.0, y), egui::pos2(rect.right(), y)], Stroke::new(1.0, BORDER));
                painter.text(egui::pos2(rect.left() + 14.0, y), egui::Align2::RIGHT_CENTER, format!("{:.0}", max * k as f32 / 2.0), egui::FontId::proportional(10.0), MUTED);
            }
            let n = s.days.len().max(1) as f32;
            let slot = (rect.width() - 28.0) / n;
            for (i, (date, done, blocked)) in s.days.iter().enumerate() {
                let x = rect.left() + 28.0 + i as f32 * slot + slot * 0.2;
                let bw = slot * 0.6;
                let hd = (*done as f32 / max) * plot_h;
                let hb = (*blocked as f32 / max) * plot_h;
                painter.rect_filled(egui::Rect::from_min_max(egui::pos2(x, base - hd), egui::pos2(x + bw, base)), 2.0, GREEN);
                painter.rect_filled(egui::Rect::from_min_max(egui::pos2(x, base - hd - hb), egui::pos2(x + bw, base - hd)), 2.0, theme::RED);
                if i % 2 == 0 {
                    painter.text(egui::pos2(x + bw / 2.0, rect.bottom() - 6.0), egui::Align2::CENTER_CENTER, date.get(5..).unwrap_or(date), egui::FontId::proportional(10.0), MUTED);
                }
            }
        });
        ui.add_space(10.0);

        // Per task table
        ui.label(RichText::new("Last 15 tasks").size(18.0).strong().color(TEXT));
        theme::card(ui, CARD, BORDER, |ui| {
            egui::Grid::new("task_rows").spacing([18.0, 8.0]).show(ui, |ui| {
                for h in ["Task", "Time", "Memory", "GPU", "GPU memory", "Result"] {
                    ui.label(RichText::new(h).size(12.0).color(MUTED));
                }
                ui.end_row();
                for r in &s.rows {
                    let name: String = r.subject.chars().take(46).collect();
                    ui.label(RichText::new(name).color(TEXT));
                    let g = |v: Option<f32>, f: &dyn Fn(f32) -> String| RichText::new(v.map(f).unwrap_or("-".into())).color(SECONDARY);
                    ui.label(g(r.minutes, &|m| format!("{m:.1} min")));
                    ui.label(g(r.ram_avg_gb, &|v| format!("{v:.1} GB")));
                    ui.label(g(r.gpu_avg, &|v| format!("{v:.0}%")));
                    ui.label(g(r.vram_peak_gb, &|v| format!("{v:.1} GB")));
                    if r.ok {
                        ui.label(RichText::new("Done").color(GREEN));
                    } else {
                        ui.label(RichText::new("Blocked").color(RED_TEXT));
                    }
                    ui.end_row();
                }
            });
            ui.add_space(4.0);
            ui.label(RichText::new("Time is since the previous task finished. Memory and GPU are only recorded while this app is open.").size(11.0).color(MUTED));
        });
        if !s.first_date.is_empty() {
            ui.label(RichText::new(format!("Counted from the git history since {} (AI commits only).", s.first_date)).size(11.0).color(MUTED));
        }
    }
}

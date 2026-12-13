// The per-game screen in the Calm minimal design: sidebar game list, header and the Tasks tab.
use super::*;
use crate::theme::{self, CARD, GREEN_BG, MUTED, ORANGE_BG, OFF, RED_BG, RED_TEXT, SECONDARY, TEXT};
use eframe::egui::{Align, Layout, Margin, Sense, Stroke};

// The task text without the FILES list the AI needs.
fn title_of(t: &str) -> &str {
    t.split(" FILES:").next().unwrap_or(t).trim()
}

// What a blocked task says after its title, for example "(failed: tests did not pass)".
fn detail_of(t: &str) -> String {
    let title = title_of(t);
    match title.find(" (") {
        Some(i) => title[i + 2..].trim_end_matches(')').to_string(),
        None => String::new(),
    }
}

fn row_title(t: &str) -> String {
    let title = title_of(t);
    let cut = title.find(" (").map(|i| &title[..i]).unwrap_or(title);
    short(cut)
}

impl App {
    pub(super) fn loop_idle(&self) -> bool {
        self.log.lines().last().map(|l| l.contains("no open tasks")).unwrap_or(false)
    }

    // Game list with a status line per game. Returns the game that was clicked.
    pub(super) fn games_list(&mut self, ui: &mut egui::Ui) -> Option<usize> {
        let lines = self.snapshot();
        ui.horizontal(|ui| {
            theme::small_caps(ui, "Your games");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(RichText::new(self.cfg.games.len().to_string()).color(MUTED));
            });
        });
        ui.add_space(4.0);
        let mut pick = None;
        for (i, game) in self.cfg.games.iter().enumerate() {
            let running = procs::is_running(&lines, "loop.ps1", &game.path);
            let stopping = running && procs::stop_file_exists(&game.path);
            let sel = i == self.sel && !self.settings;
            let (fill, stroke) = if sel { (GREEN_BG, Color32::from_rgb(0x2B, 0x5A, 0x3C)) } else { (Color32::TRANSPARENT, Color32::TRANSPARENT) };
            let (status, col) = if stopping {
                ("Stopping after task", ORANGE)
            } else if running {
                ("Working on a task", GREEN)
            } else {
                ("Stopped", OFF)
            };
            let resp = egui::Frame::new()
                .fill(fill)
                .stroke(Stroke::new(1.0, stroke))
                .corner_radius(theme::radius(10))
                .inner_margin(Margin::symmetric(10, 8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.label(RichText::new(&game.name).strong().color(if sel { TEXT } else { SECONDARY }));
                            ui.label(RichText::new(status).size(11.0).color(MUTED));
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| theme::dot(ui, col));
                    });
                })
                .response
                .interact(Sense::click());
            if resp.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if resp.clicked() {
                pick = Some(i);
            }
        }
        pick
    }

    pub(super) fn header(&mut self, ui: &mut egui::Ui, game: &Game) {
        let lines = self.snapshot();
        let loop_on = procs::is_running(&lines, "loop.ps1", &game.path);
        let planner_on = procs::is_running(&lines, "refill.ps1", &game.path);
        let review_on = procs::is_running(&lines, "reviewer.ps1", &game.path);
        let qa_on = procs::is_running(&lines, "qa.ps1", &game.path);
        let stopping = loop_on && procs::stop_file_exists(&game.path);
        let idle = self.loop_idle();

        ui.label(RichText::new(&game.name).size(26.0).strong().color(TEXT));
        ui.label(RichText::new(&game.path).monospace().size(12.0).color(MUTED));
        ui.add_space(2.0);
        let mut stuck_text = String::new();
        ui.horizontal_wrapped(|ui| {
            let (text, col) = if stopping {
                ("Stopping after this task", ORANGE)
            } else if loop_on && idle {
                ("Waiting for tasks", GREEN)
            } else if loop_on {
                match logs::quiet_minutes(Path::new(&game.path)).filter(|m| *m >= logs::STUCK_MINUTES) {
                    Some(m) => {
                        stuck_text = format!("May be stuck, no log activity for {m} min");
                        (stuck_text.as_str(), ORANGE)
                    }
                    None => ("Working on a task", GREEN),
                }
            } else {
                ("Stopped", OFF)
            };
            theme::status_item(ui, "AI loop", text, col);
            let claude_builder = procs::is_running(&lines, "claude_loop.ps1", &game.path) || (!loop_on && crate::roles::builder_is_claude());
            let builder_text = if claude_builder { format!("Claude ({})", crate::roles::load().builder_model) } else { "Local AI".to_string() };
            theme::status_item(ui, "Builder", &builder_text, if loop_on { GREEN } else { OFF });
            theme::status_item(ui, "Planner", if planner_on { "On" } else { "Off" }, if planner_on { GREEN } else { OFF });
            theme::status_item(ui, "Reviewer", if review_on { "On" } else { "Off" }, if review_on { GREEN } else { OFF });
            theme::status_item(ui, "QA", if qa_on { "On" } else { "Off" }, if qa_on { GREEN } else { OFF });
        });
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            theme::tile(ui, "Open", &self.tasks.open.len().to_string(), "", TEXT, 44.0);
            theme::tile(ui, "Done", &self.tasks.done.to_string(), "", GREEN, 44.0);
            let bc = if self.tasks.blocked.is_empty() { TEXT } else { RED_TEXT };
            theme::tile(ui, "Blocked", &self.tasks.blocked.len().to_string(), "", bc, 52.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if theme::secondary_button(ui, "Open folder").clicked() {
                    procs::open_folder(&game.path);
                }
                // One button: Start when stopped, Stop after task while running.
                let stuck_now = loop_on
                    && !idle
                    && logs::quiet_minutes(Path::new(&game.path)).map_or(false, |m| m >= logs::STUCK_MINUTES);
                if stuck_now {
                    if theme::secondary_button(ui, "Restart Ollama").clicked() {
                        procs::restart_ollama(&game.path);
                        self.msg = "Restarting Ollama (the model server) and then the loop. This takes about 30 seconds.".to_string();
                    }
                    if theme::secondary_button(ui, "Restart loop").clicked() {
                        procs::restart_loop(&game.path);
                        self.msg = "Restarting the loop. A backup of unsaved changes goes to the LocalAI restart-backups folder. Nothing is deleted.".to_string();
                    }
                }
                if stopping {
                    theme::danger_button(ui, "Stopping...", false);
                } else if loop_on {
                    if theme::danger_button(ui, "Stop after task", true).clicked() {
                        self.msg = match procs::request_stop(&game.path) {
                            Ok(()) => "Stop requested. This task will finish, then no new task starts.".to_string(),
                            Err(e) => format!("Could not stop: {e}"),
                        };
                    }
                } else if theme::primary_button(ui, "Start").clicked() {
                    self.start_game(game);
                }
            });
        });
        self.msg_bar(ui);
        ui.add_space(8.0);
        let counts = Some(self.tasks.open.len());
        theme::tab_bar(
            ui,
            &mut self.tab,
            &[
                (Tab::Tasks, "Tasks", counts),
                (Tab::Stats, "Performance", None),
                (Tab::Quality, "Quality", None),
                (Tab::Log, "Log", None),
                (Tab::Setup, "Game files", None),
            ],
        );
        ui.separator();
    }

    pub(super) fn tab_tasks(&mut self, ui: &mut egui::Ui, game: &Game) {
        let lines = self.snapshot();
        let loop_on = procs::is_running(&lines, "loop.ps1", &game.path);
        let stopping = loop_on && procs::stop_file_exists(&game.path);
        let idle = self.loop_idle();
        let notice = self.tasks.blocked.len();

        if notice > 0 {
            egui::Frame::new()
                .fill(ORANGE_BG)
                .stroke(Stroke::new(1.0, Color32::from_rgb(0x6B, 0x4E, 0x1C)))
                .corner_radius(theme::radius(10))
                .inner_margin(Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        theme::dot(ui, ORANGE);
                        let w = if notice == 1 { "1 task needs your help." } else { &format!("{notice} tasks need your help.") };
                        ui.label(RichText::new(format!("{w} Other tasks can keep running.")).color(ORANGE));
                    });
                });
            ui.add_space(8.0);
        }

        // Current task card
        let next = self.tasks.open.first().map(|t| title_of(t).to_string());
        if loop_on && idle {
            theme::card(ui, CARD, theme::BORDER, |ui| {
                theme::small_caps(ui, "Waiting for tasks");
                ui.label(RichText::new("The planner is preparing new tasks. The AI loop continues when they are ready.").color(TEXT));
            });
        } else if loop_on {
            if let Some(t) = &next {
                theme::card(ui, GREEN_BG, Color32::from_rgb(0x2B, 0x5A, 0x3C), |ui| {
                    theme::small_caps(ui, "Current task");
                    ui.add(egui::Label::new(RichText::new(short(t)).size(18.0).strong().color(TEXT)).wrap()).on_hover_text(t);
                    let note = if stopping { "This task will finish. No new task will start." } else { "Checks must pass before changes are saved." };
                    ui.label(RichText::new(note).size(12.0).color(SECONDARY));
                });
            }
        } else if let Some(t) = &next {
            theme::card(ui, CARD, theme::BORDER, |ui| {
                theme::small_caps(ui, "Ready");
                ui.label(RichText::new(format!("Next up: {}", short(t))).size(16.0).strong().color(TEXT)).on_hover_text(t);
                ui.label(RichText::new("Press Start to begin.").size(12.0).color(SECONDARY));
            });
        }
        ui.add_space(8.0);

        // Task composer
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.new_task)
                    .hint_text("What should the AI build next?")
                    .desired_width(ui.available_width() - 130.0)
                    .margin(Margin::symmetric(10, 9)),
            );
            if theme::primary_button(ui, "Add task").clicked() && !self.new_task.trim().is_empty() {
                self.msg = match tasks::add(Path::new(&game.path), &self.new_task) {
                    Ok(()) => "Task added".to_string(),
                    Err(e) => format!("Could not add: {e}"),
                };
                self.new_task.clear();
                self.refresh();
            }
        });
        ui.add_space(10.0);

        if !self.tasks.blocked.is_empty() {
            ui.horizontal(|ui| {
                theme::dot(ui, theme::RED);
                ui.label(RichText::new("Blocked").strong().color(RED_TEXT));
                theme::pill(ui, &self.tasks.blocked.len().to_string(), SECONDARY, theme::RAISED);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let fixing = crate::fixer::running();
                    ui.add_enabled_ui(!fixing, |ui| {
                        if theme::secondary_button(ui, "Fix with Claude").on_hover_text("Claude Haiku repairs the blocked tasks (not tests). The loop pauses meanwhile and restarts after.").clicked() {
                            self.msg = match crate::fixer::start(&game.path) {
                                Ok(()) => "Claude will fix the blocked tasks as soon as the loop finishes its current task.".to_string(),
                                Err(e) => e,
                            };
                        }
                    });
                    if theme::secondary_button(ui, "Retry blocked").clicked() {
                        self.msg = match tasks::retry_blocked(Path::new(&game.path)) {
                            Ok((r, p)) => format!("{r} tasks reopened. {p} scene tests parked in parked-tasks.md (TASKS.md was backed up first)."),
                            Err(e) => format!("Could not retry: {e}"),
                        };
                        self.refresh();
                    }
                    ui.label(RichText::new("Needs your help").size(12.0).color(MUTED));
                });
            });
            let fix_text = crate::fixer::status_text(&game.path);
            if !fix_text.is_empty() {
                let ct = crate::tokens::claude(&game.path);
                ui.label(RichText::new(format!("Claude: {fix_text}. Tokens today: {} in, {} out.", crate::tokens::fmt(ct.today_in), crate::tokens::fmt(ct.today_out))).size(12.0).color(MUTED));
            }
            theme::card(ui, RED_BG, Color32::from_rgb(0x5A, 0x2E, 0x32), |ui| {
                let n = self.tasks.blocked.len();
                for (i, t) in self.tasks.blocked.iter().enumerate() {
                    ui.horizontal(|ui| {
                        theme::dot(ui, theme::RED);
                        ui.vertical(|ui| {
                            ui.add(egui::Label::new(RichText::new(row_title(t)).color(TEXT)).truncate()).on_hover_text(title_of(t));
                            let d = detail_of(t);
                            if !d.is_empty() {
                                ui.label(RichText::new(short(&d)).size(12.0).color(RED_TEXT));
                            }
                        });
                    });
                    if i + 1 < n {
                        ui.separator();
                    }
                }
            });
            ui.add_space(10.0);
        }

        ui.horizontal(|ui| {
            ui.label(RichText::new("Open").strong().color(TEXT));
            theme::pill(ui, &self.tasks.open.len().to_string(), SECONDARY, theme::RAISED);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(RichText::new("In the order the AI will work").size(12.0).color(MUTED));
            });
        });
        if self.tasks.open.is_empty() {
            theme::card(ui, CARD, theme::BORDER, |ui| {
                ui.label(RichText::new("No open tasks. Add one above, or let the planner write them.").color(SECONDARY));
            });
        } else {
            theme::card(ui, CARD, theme::BORDER, |ui| {
                let shown = self.tasks.open.len().min(40);
                for (i, t) in self.tasks.open.iter().take(40).enumerate() {
                    ui.add(egui::Label::new(RichText::new(row_title(t)).color(TEXT)).truncate()).on_hover_text(title_of(t));
                    if i + 1 < shown {
                        ui.separator();
                    }
                }
                if self.tasks.open.len() > 40 {
                    ui.separator();
                    ui.label(RichText::new(format!("and {} more", self.tasks.open.len() - 40)).color(MUTED));
                }
            });
        }
        ui.add_space(10.0);
        ui.label(RichText::new("Recently done").strong().color(TEXT));
        theme::card(ui, CARD, theme::BORDER, |ui| {
            if self.tasks.recent_done.is_empty() {
                ui.label(RichText::new("Nothing finished yet.").color(MUTED));
            }
            for t in self.tasks.recent_done.iter().rev() {
                ui.horizontal(|ui| {
                    theme::dot(ui, GREEN);
                    ui.add(egui::Label::new(RichText::new(row_title(t)).color(SECONDARY)).truncate()).on_hover_text(title_of(t));
                });
            }
        });
    }
}

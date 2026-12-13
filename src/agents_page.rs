// Pages for the Reviewer and QA agents: the per-game Quality tab and the global settings tab.
use super::*;

#[derive(Default)]
pub struct AgentData {
    for_path: String,
    at: Option<Instant>,
    reviews: Vec<agents::ReviewEntry>,
    qa: Option<agents::QaResult>,
    review_log: String,
    qa_log: String,
}

impl App {
    fn agents_reload(&mut self, game: &Game) {
        let stale = self.agent_data.at.map(|t| t.elapsed() > Duration::from_secs(5)).unwrap_or(true);
        if !stale && self.agent_data.for_path == game.path {
            return;
        }
        let home = config::home_dir();
        self.agent_data = AgentData {
            for_path: game.path.clone(),
            at: Some(Instant::now()),
            reviews: agents::reviews(&game.path),
            qa: agents::qa(&game.path),
            review_log: logs::tail_file(&home.join("review.log"), 8),
            qa_log: logs::tail_file(&home.join("qa.log"), 8),
        };
    }

    pub(super) fn tab_quality(&mut self, ui: &mut egui::Ui, game: &Game) {
        self.agents_reload(game);
        page_intro(ui, "Quality", "Two helpers check the work of the local AI. They never change your game, they only add fix tasks to the top of the list.");
        let lines = self.snapshot();

        section(ui, "QA (robot tester)", |ui| {
            let running = procs::is_running(&lines, "qa.ps1", &game.path);
            ui.horizontal(|ui| {
                dot(ui, running && self.agent_settings.qa_on);
                ui.label(if !self.agent_settings.qa_on {
                    "QA is switched off (Settings, Reviewer & QA)"
                } else if running {
                    "QA is running. It tests the saved game after new work."
                } else {
                    "QA starts when you press Start."
                });
            });
            match &self.agent_data.qa {
                None => {
                    ui.label(RichText::new("No test yet. The first one runs after the AI saves new work.").weak());
                }
                Some(q) => {
                    ui.add_space(4.0);
                    if !q.error.is_empty() {
                        ui.label(RichText::new(&q.error).color(ORANGE));
                    } else if q.ok {
                        ui.label(RichText::new(format!("All good: the game starts and {} of {} tests pass.", q.tests_total - q.tests_failed.min(q.tests_total), q.tests_total)).color(GREEN));
                    } else {
                        ui.label(RichText::new(format!("{} problem(s) found. Fix tasks were added to the list.", q.failures.len())).color(RED));
                        for f in &q.failures {
                            let what = if f.kind == "start" { "Game start".to_string() } else { format!("Test {}", f.name) };
                            ui.label(RichText::new(format!("{what}: {}", short(&f.detail))).color(RED)).on_hover_text(&f.detail);
                        }
                    }
                    ui.label(RichText::new(format!("Last check {} on version {}, took {} s", agents::nice_time(&q.time), q.commit, q.seconds)).weak().small());
                }
            }
        });

        section(ui, "Reviewer (second AI reads the work)", |ui| {
            let running = procs::is_running(&lines, "reviewer.ps1", &game.path);
            let prov = match self.agent_settings.reviewer_provider.as_str() {
                "same" => format!("same as the planner ({})", self.planner.provider),
                other => other.to_string(),
            };
            ui.horizontal(|ui| {
                dot(ui, running && prov != "off" && !prov.ends_with("(off)"));
                ui.label(format!("Uses: {prov}. Reviews after every {} new AI commits.", self.agent_settings.review_every));
            });
            if self.agent_data.reviews.is_empty() {
                ui.label(RichText::new("No review yet.").weak());
            }
            for r in self.agent_data.reviews.iter().take(6) {
                ui.add_space(3.0);
                ui.horizontal(|ui| {
                    let col = match r.verdict.as_str() {
                        "ok" => GREEN,
                        "problem" => ORANGE,
                        _ => Color32::GRAY,
                    };
                    let (rect, _) = ui.allocate_exact_size(egui::vec2(12.0, 14.0), egui::Sense::hover());
                    ui.painter().circle_filled(rect.center(), 5.0, col);
                    let word = match r.verdict.as_str() {
                        "ok" => "No problems",
                        "problem" => "Problems found",
                        _ => "Answer not clear",
                    };
                    ui.label(RichText::new(word).color(col).strong());
                    ui.label(RichText::new(format!("{}, {} commits", agents::nice_time(&r.time), r.commits)).weak());
                });
                if !r.summary.is_empty() {
                    ui.label(short(&r.summary)).on_hover_text(&r.summary);
                }
                for t in &r.tasks {
                    ui.label(RichText::new(format!("  fix task: {}", short(t.trim_start_matches("- [ ] ")))).weak().small()).on_hover_text(t);
                }
            }
        });

        section(ui, "Logs", |ui| {
            ui.label(RichText::new("Reviewer").strong().small());
            ui.add(egui::Label::new(RichText::new(&self.agent_data.review_log).monospace().small()));
            ui.add_space(4.0);
            ui.label(RichText::new("QA").strong().small());
            ui.add(egui::Label::new(RichText::new(&self.agent_data.qa_log).monospace().small()));
        });
    }

    pub(super) fn tab_agent_settings(&mut self, ui: &mut egui::Ui, _game: &Game) {
        page_intro(ui, "AI team", "Who builds, who supervises and who directs. Settings apply to all games. The helpers read them again every round, the builder on its next Start.");
        section(ui, "Team", |ui| {
            ui.label("Who builds the tasks:");
            ui.horizontal(|ui| {
                ui.radio_value(&mut self.roles.builder, "claude".to_string(), "Claude (uses your Claude plan)");
                ui.radio_value(&mut self.roles.builder, "local".to_string(), "Local AI (the game's loop.ps1, free)");
            });
            ui.add_space(6.0);
            egui::Grid::new("team_models").num_columns(3).spacing([12.0, 8.0]).show(ui, |ui| {
                let rows: [(&str, &str, usize); 4] = [
                    ("Builder", "Does each task. Two tries.", 0),
                    ("Supervisor, second helper", "Takes over a task when the builder failed twice.", 1),
                    ("Supervisor, reviewer and QA", "Reads the finished work and writes fix tasks.", 2),
                    ("Director", "Plans the next tasks when the list is empty.", 3),
                ];
                for (label, what, idx) in rows {
                    ui.label(label);
                    let slot = match idx {
                        0 => &mut self.roles.builder_model,
                        1 => &mut self.roles.escalate_model,
                        2 => &mut self.roles.supervisor_model,
                        _ => &mut self.roles.director_model,
                    };
                    egui::ComboBox::from_id_salt(format!("team_model_{idx}")).selected_text(slot.as_str()).show_ui(ui, |ui| {
                        for m in roles::MODELS {
                            ui.selectable_value(slot, m.to_string(), m);
                        }
                    });
                    ui.label(RichText::new(what).weak().small());
                    ui.end_row();
                }
            });
            ui.label(RichText::new("Suggested: Haiku builds, Sonnet supervises, Opus directs. Opus uses your plan fastest, so it only plans. The Performance tab shows the tokens per model.").weak().small());
            ui.label(RichText::new("Changing the builder takes effect after you press Stop and then Start.").weak().small());
            if ui.button("Save team").clicked() {
                self.msg = match roles::save(&self.roles) {
                    Ok(()) => "Team saved.".to_string(),
                    Err(e) => format!("Could not save: {e}"),
                };
            }
        });
        section(ui, "Reviewer", |ui| {
            ui.label("Which AI reads the work (it never edits your game):");
            ui.horizontal(|ui| {
                ui.radio_value(&mut self.agent_settings.reviewer_provider, "same".to_string(), "Same as planner");
                ui.radio_value(&mut self.agent_settings.reviewer_provider, "local".to_string(), "Local AI (Ollama)");
                ui.radio_value(&mut self.agent_settings.reviewer_provider, "claude".to_string(), "Claude Code");
                ui.radio_value(&mut self.agent_settings.reviewer_provider, "codex".to_string(), "Codex (ChatGPT)");
                ui.radio_value(&mut self.agent_settings.reviewer_provider, "off".to_string(), "Off");
            });
            ui.label(RichText::new("Claude Code and Codex use the login from Planner AI. The local AI is free and unlimited but reads less at a time.").weak().small());
            ui.add_space(6.0);
            egui::Grid::new("agent_limits").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
                ui.label("Review after this many new AI commits");
                ui.add(egui::DragValue::new(&mut self.agent_settings.review_every).range(1..=20));
                ui.end_row();
                ui.label("Most reviews per day");
                ui.add(egui::DragValue::new(&mut self.agent_settings.review_max_per_day).range(1..=200));
                ui.end_row();
            });
            ui.label(RichText::new("A higher number means fewer reviews and less use of your Claude or Codex plan.").weak().small());
        });
        section(ui, "QA", |ui| {
            ui.checkbox(&mut self.agent_settings.qa_on, "Test the game after new work");
            ui.label(RichText::new("QA starts the game without a window, runs every tools/test_*.gd file and adds a fix task for each error. It needs Godot (see Task AI).").weak().small());
            ui.add_space(6.0);
            ui.label("AI that writes the fix tasks (without one, tasks use the plain error text):");
            ui.horizontal(|ui| {
                ui.radio_value(&mut self.agent_settings.qa_ai, "none".to_string(), "None");
                ui.radio_value(&mut self.agent_settings.qa_ai, "same".to_string(), "Same as planner");
                ui.radio_value(&mut self.agent_settings.qa_ai, "local".to_string(), "Local AI (Ollama)");
                ui.radio_value(&mut self.agent_settings.qa_ai, "claude".to_string(), "Claude Code");
                ui.radio_value(&mut self.agent_settings.qa_ai, "codex".to_string(), "Codex (ChatGPT)");
            });
        });
        section(ui, "Local AI model", |ui| {
            ui.add(egui::TextEdit::singleline(&mut self.agent_settings.local_model).hint_text("empty = same model as the game's AI loop").desired_width(300.0));
            ui.label(RichText::new("Used when Reviewer or QA is set to Local AI. A different model than the loop's makes your graphics card swap models, which is slow.").weak().small());
        });
        if ui.button("Save").clicked() {
            self.msg = match agents::save(&self.agent_settings) {
                Ok(()) => "Saved. The helpers read it on their next round.".to_string(),
                Err(e) => format!("Could not save: {e}"),
            };
        }
    }
}

// The window: game list on the left, status, tasks, log and setup on the right.
use crate::config::{self, Config, Game};
use crate::procs::{self, Lines};
use crate::tasks::{self, TaskInfo};
use crate::{logs, setup, update};
use eframe::egui::{self, Color32, RichText};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const GREEN: Color32 = Color32::from_rgb(80, 200, 120);
const ORANGE: Color32 = Color32::from_rgb(240, 170, 60);
const RED: Color32 = Color32::from_rgb(230, 90, 90);

#[derive(PartialEq, Clone, Copy)]
enum Tab {
    Tasks,
    Log,
    Setup,
}

pub struct App {
    cfg: Config,
    sel: usize,
    lines: Lines,
    tasks: TaskInfo,
    log: String,
    planner_log: String,
    latest: Arc<Mutex<Option<u32>>>,
    last_refresh: Instant,
    tab: Tab,
    new_task: String,
    msg: String,
    show_add: bool,
    add_name: String,
    add_path: String,
}

impl App {
    pub fn new() -> Self {
        let lines: Lines = Arc::new(Mutex::new(Vec::new()));
        procs::spawn_poller(lines.clone());
        update::cleanup_old();
        let latest: Arc<Mutex<Option<u32>>> = Arc::new(Mutex::new(None));
        let latest_bg = latest.clone();
        std::thread::spawn(move || loop {
            if let Some(v) = update::latest_version() {
                if let Ok(mut g) = latest_bg.lock() {
                    *g = Some(v);
                }
            }
            std::thread::sleep(Duration::from_secs(1800));
        });
        let mut app = App {
            cfg: config::load(),
            sel: 0,
            lines,
            tasks: TaskInfo::default(),
            log: String::new(),
            planner_log: String::new(),
            latest,
            last_refresh: Instant::now(),
            tab: Tab::Tasks,
            new_task: String::new(),
            msg: String::new(),
            show_add: false,
            add_name: String::new(),
            add_path: String::new(),
        };
        app.refresh();
        app
    }

    fn refresh(&mut self) {
        self.last_refresh = Instant::now();
        if let Some(game) = self.cfg.games.get(self.sel) {
            let dir = Path::new(&game.path);
            self.tasks = tasks::read(dir);
            self.log = logs::tail(dir, 80);
            self.planner_log = logs::tail_file(&config::home_dir().join("refill.log"), 12);
        } else {
            self.tasks = TaskInfo::default();
            self.log.clear();
            self.planner_log.clear();
        }
    }

    fn snapshot(&self) -> Vec<String> {
        self.lines.lock().map(|g| g.clone()).unwrap_or_default()
    }

    fn start_game(&mut self, game: &Game) {
        let lines = self.snapshot();
        let mut notes = Vec::new();
        if procs::is_running(&lines, "loop.ps1", &game.path) {
            notes.push("AI loop already running".to_string());
        } else {
            match procs::start_loop(&game.path) {
                Ok(()) => notes.push("AI loop started".to_string()),
                Err(e) => notes.push(format!("Loop: {e}")),
            }
        }
        if procs::is_running(&lines, "refill.ps1", &game.path) {
            notes.push("planner already running".to_string());
        } else {
            match procs::start_planner(&game.path) {
                Ok(()) => notes.push("planner started".to_string()),
                Err(e) => notes.push(format!("Planner: {e}")),
            }
        }
        self.msg = format!("{} (status updates in a few seconds)", notes.join(", "));
    }

    fn side_panel(&mut self, root: &mut egui::Ui) {
        egui::Panel::left("games").min_size(180.0).show(root, |ui| {
            ui.heading("Games");
            ui.add_space(6.0);
            let lines = self.snapshot();
            let mut pick = None;
            for (i, game) in self.cfg.games.iter().enumerate() {
                let on = procs::is_running(&lines, "loop.ps1", &game.path);
                let dot = if on { GREEN } else { Color32::GRAY };
                ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(egui::vec2(12.0, 12.0), egui::Sense::hover());
                    ui.painter().circle_filled(rect.center(), 5.0, dot);
                    if ui.selectable_label(i == self.sel, &game.name).clicked() {
                        pick = Some(i);
                    }
                });
            }
            if let Some(i) = pick {
                self.sel = i;
                self.refresh();
            }
            ui.separator();
            if ui.button("+ Add game").clicked() {
                self.show_add = !self.show_add;
            }
            if self.show_add {
                ui.label("Name");
                ui.text_edit_singleline(&mut self.add_name);
                ui.label("Folder, for example C:\\Games\\MyGame");
                ui.text_edit_singleline(&mut self.add_path);
                if ui.button("Add").clicked() {
                    let name = self.add_name.trim().to_string();
                    let path = self.add_path.trim().to_string();
                    if name.is_empty() || path.is_empty() {
                        self.msg = "Fill in a name and a folder".to_string();
                    } else {
                        self.cfg.games.push(Game { name, path });
                        config::save(&self.cfg);
                        self.sel = self.cfg.games.len() - 1;
                        self.add_name.clear();
                        self.add_path.clear();
                        self.show_add = false;
                        self.tab = Tab::Setup;
                        self.refresh();
                    }
                }
            }
            ui.separator();
            ui.label(RichText::new(format!("Version {}", update::VERSION)).weak());
            if ui.small_button("Check for updates").clicked() {
                let latest_now = self.latest.clone();
                std::thread::spawn(move || {
                    if let Some(v) = update::latest_version() {
                        if let Ok(mut g) = latest_now.lock() {
                            *g = Some(v);
                        }
                    }
                });
            }
            let newest = self.latest.lock().ok().and_then(|g| *g);
            match newest {
                Some(v) if v > update::VERSION => {
                    ui.label(RichText::new(format!("Update available: version {v}")).color(ORANGE));
                    if ui.button("Update now").clicked() {
                        match update::download_and_swap() {
                            Ok(()) => std::process::exit(0),
                            Err(e) => self.msg = format!("Update failed: {e}"),
                        }
                    }
                }
                Some(_) => {
                    ui.label(RichText::new("Up to date").weak());
                }
                None => {
                    ui.label(RichText::new("Checking for updates...").weak());
                }
            }
        });
    }

    fn header(&mut self, ui: &mut egui::Ui, game: &Game) {
        let lines = self.snapshot();
        let loop_on = procs::is_running(&lines, "loop.ps1", &game.path);
        let planner_on = procs::is_running(&lines, "refill.ps1", &game.path);
        let panel_on = procs::is_running(&lines, "panel.py", &game.path);
        let stopping = procs::stop_file_exists(&game.path);
        let idle = self.log.lines().last().map(|l| l.contains("no open tasks")).unwrap_or(false);

        ui.heading(&game.name);
        ui.label(RichText::new(&game.path).weak());
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let (text, color) = if loop_on && stopping {
                ("AI loop: stopping after the current task", ORANGE)
            } else if loop_on && idle {
                ("AI loop: running, waiting for tasks", GREEN)
            } else if loop_on {
                ("AI loop: running, working on a task", GREEN)
            } else {
                ("AI loop: stopped", Color32::GRAY)
            };
            ui.label(RichText::new(text).color(color).strong());
            ui.separator();
            let (ptext, pcolor) = if planner_on {
                ("Planner: on", GREEN)
            } else {
                ("Planner: off", Color32::GRAY)
            };
            ui.label(RichText::new(ptext).color(pcolor));
            ui.separator();
            let (htext, hcolor) = if panel_on {
                ("Phone page: on", GREEN)
            } else {
                ("Phone page: off", Color32::GRAY)
            };
            ui.label(RichText::new(htext).color(hcolor));
        });
        ui.label(format!(
            "Open {}   Done {}   Blocked {}",
            self.tasks.open.len(),
            self.tasks.done,
            self.tasks.blocked.len()
        ));
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if ui.button("Start").clicked() {
                self.start_game(game);
            }
            if ui.button("Stop (after current task)").clicked() {
                self.msg = match procs::request_stop(&game.path) {
                    Ok(()) => "Stop requested, the loop ends after the current task".to_string(),
                    Err(e) => format!("Could not stop: {e}"),
                };
            }
            if ui.button("Open folder").clicked() {
                procs::open_folder(&game.path);
            }
            if ui.button("Phone page").clicked() {
                if !panel_on {
                    self.msg = match procs::start_panel(&game.path) {
                        Ok(()) => "Phone page started".to_string(),
                        Err(e) => format!("Phone page: {e}"),
                    };
                }
                procs::open_phone_page();
            }
        });
        if !self.msg.is_empty() {
            ui.label(RichText::new(&self.msg).color(ORANGE));
        }
        ui.separator();
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.tab, Tab::Tasks, "Tasks");
            ui.selectable_value(&mut self.tab, Tab::Log, "Log");
            ui.selectable_value(&mut self.tab, Tab::Setup, "Setup");
        });
        ui.separator();
    }

    fn tab_tasks(&mut self, ui: &mut egui::Ui, game: &Game) {
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.new_task)
                    .hint_text("Describe a new task for the AI")
                    .desired_width(ui.available_width() - 90.0),
            );
            if ui.button("Add task").clicked() && !self.new_task.trim().is_empty() {
                self.msg = match tasks::add(Path::new(&game.path), &self.new_task) {
                    Ok(()) => "Task added".to_string(),
                    Err(e) => format!("Could not add: {e}"),
                };
                self.new_task.clear();
                self.refresh();
            }
        });
        ui.add_space(6.0);
        egui::ScrollArea::vertical().show(ui, |ui| {
            if !self.tasks.blocked.is_empty() {
                ui.label(RichText::new("Blocked").color(RED).strong());
                for t in &self.tasks.blocked {
                    ui.label(RichText::new(short(t)).color(RED)).on_hover_text(t);
                }
                ui.add_space(6.0);
            }
            ui.label(RichText::new(format!("Open ({})", self.tasks.open.len())).strong());
            for t in self.tasks.open.iter().take(60) {
                ui.label(short(t)).on_hover_text(t);
            }
            if self.tasks.open.len() > 60 {
                ui.label(format!("... and {} more", self.tasks.open.len() - 60));
            }
            ui.add_space(6.0);
            ui.label(RichText::new("Recently done").strong());
            for t in self.tasks.recent_done.iter().rev() {
                ui.label(RichText::new(short(t)).weak()).on_hover_text(t);
            }
        });
    }

    fn tab_log(&mut self, ui: &mut egui::Ui) {
        egui::ScrollArea::vertical().stick_to_bottom(true).show(ui, |ui| {
            ui.label(RichText::new("Planner (all games)").strong());
            ui.add(egui::Label::new(RichText::new(&self.planner_log).monospace()));
            ui.add_space(8.0);
            ui.label(RichText::new("AI loop").strong());
            ui.add(egui::Label::new(RichText::new(&self.log).monospace()));
        });
    }

    fn tab_setup(&mut self, ui: &mut egui::Ui, game: &Game) {
        let missing = setup::missing(&game.path);
        if missing.is_empty() {
            ui.label(RichText::new("Setup looks complete.").color(GREEN));
        } else {
            ui.label(RichText::new("Missing in this game folder:").color(ORANGE));
            for m in &missing {
                ui.label(format!("  - {m}"));
            }
            let source = self
                .cfg
                .games
                .iter()
                .find(|g| g.path != game.path && Path::new(&g.path).join("loop.ps1").exists())
                .cloned();
            if let Some(src) = source {
                if ui.button(format!("Copy setup files from {}", src.name)).clicked() {
                    self.msg = match setup::install_from(&game.path, &src.path) {
                        Ok(done) if done.is_empty() => "Nothing to copy".to_string(),
                        Ok(done) => done.join(", "),
                        Err(e) => format!("Setup failed: {e}"),
                    };
                }
            }
        }
        ui.add_space(8.0);
        ui.label("Before the first Start of a new game:");
        ui.label("  1. Check that loop.ps1 tests suit this game (the quality gate).");
        ui.label("  2. Edit HANDOFF.md so the rules match this game.");
        ui.label("  3. Make a first git commit of a project that runs cleanly.");
        ui.add_space(8.0);
        if ui.button("Remove this game from the list (files stay)").clicked() {
            self.cfg.games.remove(self.sel);
            config::save(&self.cfg);
            self.sel = 0;
            self.refresh();
        }
    }
}

fn short(t: &str) -> String {
    if t.chars().count() > 150 {
        let cut: String = t.chars().take(150).collect();
        format!("{cut}...")
    } else {
        t.to_string()
    }
}

impl eframe::App for App {
    fn ui(&mut self, root: &mut egui::Ui, _frame: &mut eframe::Frame) {
        if self.last_refresh.elapsed() > Duration::from_secs(2) {
            self.refresh();
        }
        root.ctx().request_repaint_after(Duration::from_secs(2));
        self.side_panel(root);
        egui::CentralPanel::default().show(root, |ui| {
            let Some(game) = self.cfg.games.get(self.sel).cloned() else {
                ui.label("No game yet. Use + Add game on the left.");
                return;
            };
            self.header(ui, &game);
            match self.tab {
                Tab::Tasks => self.tab_tasks(ui, &game),
                Tab::Log => self.tab_log(ui),
                Tab::Setup => self.tab_setup(ui, &game),
            }
        });
    }
}

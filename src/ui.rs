// The window: game list on the left, status, tasks, log and setup on the right.
use crate::config::{self, Config, Game};
use crate::procs::{self, Lines};
use crate::tasks::{self, TaskInfo};
use crate::{agents, companion, browse, metrics, stats, localai, logs, planner, scripts, setup, update};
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
    LocalAi,
    Planner,
    Agents,
    Quality,
    Stats,
    Phone,
    About,
    Setup,
}

#[path = "agents_page.rs"]
mod agents_page;

pub struct App {
    cfg: Config,
    sel: usize,
    lines: Lines,
    tasks: TaskInfo,
    log: String,
    planner_log: String,
    latest: Arc<Mutex<Option<u32>>>,
    // (checking now, when the last check finished, last check failed)
    check: Arc<Mutex<(bool, Option<Instant>, bool)>>,
    planner: planner::PlannerSettings,
    planner_installed: bool,
    agent_settings: agents::AgentSettings,
    agent_data: agents_page::AgentData,
    ai_checks: Arc<Mutex<Option<Vec<localai::Check>>>>,
    ai_checked_for: String,
    restart_after_stop: Vec<String>,
    confirm_remove: bool,
    perf: Arc<Mutex<Option<stats::Stats>>>,
    perf_for: String,
    settings: bool,
    styled: bool,
    phone: companion::Info,
    phone_ip: Option<String>,
    phone_https: Option<String>,
    phone_https_checked: bool,
    browse_open: bool,
    browse_query: String,
    browse_results: Arc<Mutex<Option<Vec<String>>>>,
    browse_tags: Arc<Mutex<Option<(String, Vec<String>)>>>,
    browse_busy: Arc<Mutex<bool>>,
    live: Arc<Mutex<Option<metrics::Sample>>>,
    perf_time: Instant,
    ai_check_time: Instant,
    ai_models: Arc<Mutex<Vec<String>>>,
    ai_model_input: String,
    login_checked_for: String,
    planner_version: Arc<Mutex<Option<String>>>,
    planner_test: Arc<Mutex<(bool, String)>>,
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
        let live: Arc<Mutex<Option<metrics::Sample>>> = Arc::new(Mutex::new(None));
        metrics::spawn_sampler(live.clone(), lines.clone());
        let phone = companion::start(lines.clone(), live.clone());
        let phone_ip = companion::tailscale_ip();
        update::cleanup_old();
        scripts::install();
        let latest: Arc<Mutex<Option<u32>>> = Arc::new(Mutex::new(None));
        let latest_bg = latest.clone();
        let check: Arc<Mutex<(bool, Option<Instant>, bool)>> = Arc::new(Mutex::new((true, None, false)));
        let check_bg = check.clone();
        std::thread::spawn(move || loop {
            let found = update::latest_version();
            if let Some(v) = found {
                if let Ok(mut g) = latest_bg.lock() {
                    *g = Some(v);
                }
            }
            if let Ok(mut c) = check_bg.lock() {
                *c = (false, Some(Instant::now()), found.is_none());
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
            check,
            planner: planner::load(),
            planner_installed: true,
            agent_settings: agents::load(),
            agent_data: agents_page::AgentData::default(),
            ai_checks: Arc::new(Mutex::new(None)),
            ai_checked_for: String::new(),
            restart_after_stop: Vec::new(),
            confirm_remove: false,
            perf: Arc::new(Mutex::new(None)),
            perf_for: String::new(),
            settings: false,
            styled: false,
            phone,
            phone_ip,
            phone_https: None,
            phone_https_checked: false,
            browse_open: false,
            browse_query: String::new(),
            browse_results: Arc::new(Mutex::new(None)),
            browse_tags: Arc::new(Mutex::new(None)),
            browse_busy: Arc::new(Mutex::new(false)),
            live,
            perf_time: Instant::now(),
            ai_check_time: Instant::now(),
            ai_models: Arc::new(Mutex::new(Vec::new())),
            ai_model_input: String::new(),
            login_checked_for: String::new(),
            planner_version: Arc::new(Mutex::new(None)),
            planner_test: Arc::new(Mutex::new((false, String::new()))),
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
        // Loops that were stopped on purpose (model change) start again by themselves.
        if !self.restart_after_stop.is_empty() {
            let lines = self.snapshot();
            let pending = std::mem::take(&mut self.restart_after_stop);
            for path in pending {
                if procs::is_running(&lines, "loop.ps1", &path) {
                    self.restart_after_stop.push(path);
                } else {
                    self.msg = match procs::start_loop(&path) {
                        Ok(()) => "The AI loop restarted with the new model.".to_string(),
                        Err(e) => format!("Could not restart the loop: {e}"),
                    };
                }
            }
        }
        if self.tab == Tab::Planner {
            self.planner_installed = planner::is_installed(&self.planner.provider);
            if self.login_checked_for != self.planner.provider && self.planner_installed && self.planner.provider != "off" {
                self.login_checked_for = self.planner.provider.clone();
                self.start_login_check();
            }
            let ver = self.planner_version.clone();
            let prov = self.planner.provider.clone();
            let installed = self.planner_installed;
            std::thread::spawn(move || {
                let v = if installed { planner::version(&prov) } else { None };
                if let Ok(mut g) = ver.lock() {
                    *g = v;
                }
            });
        }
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
        if !std::path::Path::new(&game.path).is_dir() {
            self.msg = format!("The folder {} does not exist. Fix the path or remove this game.", game.path);
            return;
        }
        let missing = setup::missing(&game.path);
        if !missing.is_empty() {
            self.msg = format!("Cannot start yet: this game is missing {}. Opening the Setup tab.", missing.join(", "));
            self.tab = Tab::Setup;
            return;
        }
        let model = localai::model_for(&game.path);
        let problems: Vec<String> = localai::run_checks(&model)
            .into_iter()
            .filter(|c| !c.ok && c.name != "Godot")
            .map(|c| format!("{} ({})", c.name, c.detail))
            .collect();
        if !problems.is_empty() {
            self.msg = format!("Cannot start yet, fix this first: {}. Opening the Task AI tab.", problems.join("; "));
            self.settings = true;
            self.tab = Tab::LocalAi;
            self.ai_checked_for.clear();
            return;
        }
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
        notes.extend(procs::start_agents(&lines, &game.path));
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
                self.settings = false;
                if !matches!(self.tab, Tab::Tasks | Tab::Stats | Tab::Quality | Tab::Log | Tab::Setup) {
                    self.tab = Tab::Tasks;
                }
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
                    } else if !std::path::Path::new(&path).is_dir() {
                        self.msg = "That folder does not exist. Create it first or check the spelling.".to_string();
                    } else if self.cfg.games.iter().any(|g| g.path.eq_ignore_ascii_case(&path)) {
                        self.msg = "That folder is already in the list.".to_string();
                    } else {
                        self.cfg.games.push(Game { name, path });
                        config::save(&self.cfg);
                        self.sel = self.cfg.games.len() - 1;
                        self.add_name.clear();
                        self.add_path.clear();
                        self.show_add = false;
                        self.settings = false;
                        self.tab = Tab::Setup;
                        self.refresh();
                    }
                }
            }
            ui.separator();
            if ui.selectable_label(self.settings, RichText::new("Settings").strong()).clicked() {
                self.settings = !self.settings;
                if self.settings && !matches!(self.tab, Tab::LocalAi | Tab::Planner | Tab::Agents | Tab::Phone | Tab::About) {
                    self.tab = Tab::LocalAi;
                } else if !self.settings && !matches!(self.tab, Tab::Tasks | Tab::Stats | Tab::Quality | Tab::Log | Tab::Setup) {
                    self.tab = Tab::Tasks;
                }
            }
            ui.horizontal(|ui| {
                let on = self.phone.error.is_none();
                let (rect, _) = ui.allocate_exact_size(egui::vec2(10.0, 14.0), egui::Sense::hover());
                ui.painter().circle_filled(rect.center(), 4.5, if on { GREEN } else { Color32::GRAY });
                if ui.small_button(if on { "Phone page: on" } else { "Phone page: off" }).clicked() {
                    self.settings = true;
                    self.tab = Tab::Phone;
                }
            });
            ui.separator();
            ui.label(RichText::new(format!("Version {}", update::VERSION)).weak());
            let checking = self.check.lock().map(|c| c.0).unwrap_or(false);
            if ui.add_enabled(!checking, egui::Button::new("Check for updates").small()).clicked() {
                if let Ok(mut c) = self.check.lock() {
                    c.0 = true;
                }
                let latest_now = self.latest.clone();
                let check = self.check.clone();
                std::thread::spawn(move || {
                    let found = update::latest_version();
                    if let Some(v) = found {
                        if let Ok(mut g) = latest_now.lock() {
                            *g = Some(v);
                        }
                    }
                    if let Ok(mut c) = check.lock() {
                        *c = (false, Some(Instant::now()), found.is_none());
                    }
                });
            }
            let (checking, when, failed) = self.check.lock().map(|c| *c).unwrap_or((false, None, false));
            let newest = self.latest.lock().ok().and_then(|g| *g);
            let ago = when.map(|t| {
                let s = t.elapsed().as_secs();
                if s < 5 { "just now".to_string() } else if s < 60 { format!("{s} s ago") } else { format!("{} min ago", s / 60) }
            });
            if checking {
                ui.label(RichText::new("Checking GitHub...").color(ORANGE));
            } else if failed {
                ui.label(RichText::new("Could not reach GitHub. Check your internet.").color(ORANGE));
            }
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
                Some(v) => {
                    ui.label(RichText::new("Up to date".to_string()).color(GREEN));
                    if let Some(a) = ago {
                        ui.label(RichText::new(format!("Checked {a}. New versions can take 5 min to appear.")).weak());
                    }
                }
                None => {
                    if !checking && !failed {
                        ui.label(RichText::new("Not checked yet").weak());
                    }
                }
            }
        });
    }

    fn msg_bar(&mut self, ui: &mut egui::Ui) {
        if !self.msg.is_empty() {
            ui.add_space(4.0);
            egui::Frame::group(ui.style()).fill(Color32::from_rgb(52, 40, 20)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&self.msg).color(ORANGE));
                    if ui.small_button("Dismiss").clicked() {
                        self.msg.clear();
                    }
                });
            });
        }
    }

    fn settings_view(&mut self, ui: &mut egui::Ui, game: &Game) {
        ui.label(RichText::new("Settings").size(22.0).strong());
        ui.label(RichText::new("These apply to the whole app, not one game.").weak());
        self.msg_bar(ui);
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.tab, Tab::LocalAi, "Task AI");
            ui.selectable_value(&mut self.tab, Tab::Planner, "Planner AI");
            ui.selectable_value(&mut self.tab, Tab::Agents, "Reviewer & QA");
            ui.selectable_value(&mut self.tab, Tab::Phone, "Phone");
            ui.selectable_value(&mut self.tab, Tab::About, "About");
        });
        ui.separator();
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| match self.tab {
            Tab::Planner => self.tab_planner(ui, game),
            Tab::Agents => self.tab_agent_settings(ui, game),
            Tab::Phone => self.tab_phone(ui),
            Tab::About => self.tab_about(ui),
            _ => self.tab_local_ai(ui, game),
        });
    }

    fn tab_about(&mut self, ui: &mut egui::Ui) {
        page_intro(ui, "About", "AI Game Builder keeps a local AI working on your game projects.");
        section(ui, "App", |ui| {
            egui::Grid::new("about_grid").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
                ui.label("Version");
                ui.label(RichText::new(update::VERSION.to_string()).strong());
                ui.end_row();
                ui.label("App folder");
                ui.label(RichText::new(config::home_dir().display().to_string()).weak());
                ui.end_row();
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if ui.button("Open app folder").clicked() {
                    procs::open_folder(&config::home_dir().display().to_string());
                }
                if ui.button("Project page on GitHub").clicked() {
                    procs::open_url("https://github.com/betterifydigital/ai-game-builder");
                }
            });
            ui.label(RichText::new("Updates: use Check for updates at the bottom left.").weak().small());
        });
    }

    fn header(&mut self, ui: &mut egui::Ui, game: &Game) {
        let lines = self.snapshot();
        let loop_on = procs::is_running(&lines, "loop.ps1", &game.path);
        let planner_on = procs::is_running(&lines, "refill.ps1", &game.path);
        let stopping = procs::stop_file_exists(&game.path);
        let idle = self.log.lines().last().map(|l| l.contains("no open tasks")).unwrap_or(false);

        ui.horizontal(|ui| {
            ui.label(RichText::new(&game.name).size(22.0).strong());
            ui.label(RichText::new(&game.path).weak());
        });
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            let (text, ok, warn) = if loop_on && stopping {
                ("AI loop: stopping after this task", false, true)
            } else if loop_on && idle {
                ("AI loop: waiting for tasks", true, false)
            } else if loop_on {
                ("AI loop: working on a task", true, false)
            } else {
                ("AI loop: stopped", false, false)
            };
            status_chip(ui, text, ok, warn);
            status_chip(ui, if planner_on { "Planner: on" } else { "Planner: off" }, planner_on, false);
            let review_on = procs::is_running(&lines, "reviewer.ps1", &game.path);
            let qa_on = procs::is_running(&lines, "qa.ps1", &game.path);
            status_chip(ui, if review_on { "Reviewer: on" } else { "Reviewer: off" }, review_on, false);
            status_chip(ui, if qa_on { "QA: on" } else { "QA: off" }, qa_on, false);
        });
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            stat_card(ui, "Open", self.tasks.open.len().to_string(), Color32::LIGHT_GRAY);
            stat_card(ui, "Done", self.tasks.done.to_string(), GREEN);
            let bc = if self.tasks.blocked.is_empty() { Color32::LIGHT_GRAY } else { Color32::from_rgb(220, 80, 80) };
            stat_card(ui, "Blocked", self.tasks.blocked.len().to_string(), bc);
            ui.add_space(8.0);
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    if ui.add(egui::Button::new(RichText::new("Start").strong()).fill(Color32::from_rgb(30, 90, 58))).clicked() {
                        self.start_game(game);
                    }
                    if ui.add(egui::Button::new("Stop after task").fill(Color32::from_rgb(90, 42, 42))).clicked() {
                        self.msg = match procs::request_stop(&game.path) {
                            Ok(()) => "Stop requested, the loop ends after the current task".to_string(),
                            Err(e) => format!("Could not stop: {e}"),
                        };
                    }
                });
                ui.horizontal(|ui| {
                    if ui.small_button("Open folder").clicked() {
                        procs::open_folder(&game.path);
                    }
                });
            });
        });
        self.msg_bar(ui);
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.tab, Tab::Tasks, "Tasks");
            ui.selectable_value(&mut self.tab, Tab::Stats, "Performance");
            ui.selectable_value(&mut self.tab, Tab::Quality, "Quality");
            ui.selectable_value(&mut self.tab, Tab::Log, "Log");
            ui.selectable_value(&mut self.tab, Tab::Setup, "Game files");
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
        {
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
        }
    }

    fn tab_log(&mut self, ui: &mut egui::Ui) {
        egui::ScrollArea::vertical().max_height(430.0).stick_to_bottom(true).show(ui, |ui| {
            ui.label(RichText::new("AI loop log").strong());
            ui.add(egui::Label::new(RichText::new(&self.log).monospace()));
        });
    }

    // Asks the CLI if it is logged in; if it cannot tell, sends one tiny test prompt.
    fn start_login_check(&mut self) {
        if let Ok(mut t) = self.planner_test.lock() {
            *t = (false, "Testing...".to_string());
        }
        let shared = self.planner_test.clone();
        let prov = self.planner.provider.clone();
        std::thread::spawn(move || {
            let result = match planner::login_status(&prov) {
                Some(true) => (true, "Logged in.".to_string()),
                Some(false) => (false, "Not logged in. Press 2. Log in.".to_string()),
                None => planner::test_connection(&prov),
            };
            if let Ok(mut t) = shared.lock() {
                *t = result;
            }
        });
    }

    fn run_ai_checks(&mut self, game: &Game) {
        self.ai_checked_for = game.path.clone();
        if let Ok(mut c) = self.ai_checks.lock() {
            *c = None;
        }
        let shared = self.ai_checks.clone();
        let models = self.ai_models.clone();
        let model = localai::model_for(&game.path);
        self.ai_model_input = model.clone();
        std::thread::spawn(move || {
            if let Ok(mut m) = models.lock() {
                *m = localai::installed_models();
            }
            let r = localai::run_checks(&model);
            if let Ok(mut c) = shared.lock() {
                *c = Some(r);
            }
        });
    }

    fn tab_local_ai(&mut self, ui: &mut egui::Ui, game: &Game) {
        let model = localai::model_for(&game.path);
        if self.ai_checked_for != game.path {
            self.run_ai_checks(game);
        }
        // Re-check by itself every 8 seconds while something is missing (after an install window).
        let any_missing = self.ai_checks.lock().ok().and_then(|g| g.clone()).map(|l| l.iter().any(|c| !c.ok)).unwrap_or(false);
        if any_missing && self.ai_check_time.elapsed() > Duration::from_secs(8) {
            self.ai_check_time = Instant::now();
            let keep = self.ai_model_input.clone();
            self.run_ai_checks(game);
            self.ai_model_input = keep;
        }
        page_intro(ui, "Task AI", "Writes the code. Runs on your own computer, free and unlimited.");

        section(ui, "Requirements", |ui| {
            let checks = self.ai_checks.lock().ok().and_then(|g| g.clone());
            match checks {
                None => {
                    ui.label(RichText::new("Checking...").color(ORANGE));
                }
                Some(list) => {
                    let mut missing: Vec<localai::Fix> = list.iter().filter(|c| !c.ok).filter_map(|c| c.fix).collect();
                    if list.iter().any(|c| c.name == "Model" && !c.ok) && !missing.contains(&localai::Fix::Model) {
                        missing.push(localai::Fix::Model);
                    }
                    egui::Grid::new("req_grid").num_columns(4).spacing([12.0, 8.0]).show(ui, |ui| {
                        for c in &list {
                            dot(ui, c.ok);
                            ui.label(RichText::new(c.name).strong());
                            ui.label(RichText::new(&c.detail).weak());
                            if !c.ok {
                                if let Some(fix) = c.fix {
                                    if ui.small_button("Install").clicked() {
                                        self.msg = match localai::install(fix, &model) {
                                            Ok(()) => "An install window opened. Follow it, the list updates by itself.".to_string(),
                                            Err(e) => format!("Could not open the install window: {e}"),
                                        };
                                    }
                                }
                            }
                            ui.end_row();
                        }
                    });
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        if !missing.is_empty() && ui.button("Install everything missing").clicked() {
                            self.msg = match localai::install_all(&missing, &model) {
                                Ok(()) => "An install window opened. Let it finish, the list updates by itself.".to_string(),
                                Err(e) => format!("Could not open the install window: {e}"),
                            };
                        }
                        if ui.button("Re-check").clicked() {
                            let keep = self.ai_model_input.clone();
                            self.run_ai_checks(game);
                            self.ai_model_input = keep;
                        }
                    });
                }
            }
        });

        let model_title = if game.name.is_empty() { "Model".to_string() } else { format!("Model for {}", game.name) };
        section(ui, &model_title, |ui| {
            if game.path.is_empty() {
                ui.label("Add a game first, then pick its model here.");
                return;
            }
            let installed = self.ai_models.lock().map(|m| m.clone()).unwrap_or_default();
            ui.horizontal(|ui| {
                ui.label("In use:");
                ui.label(RichText::new(&model).strong().color(GREEN));
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label("Pick from list");
                egui::ComboBox::from_id_salt("ai_model_pick")
                    .selected_text(self.ai_model_input.clone())
                    .width(260.0)
                    .show_ui(ui, |ui| {
                        for m in &installed {
                            ui.selectable_value(&mut self.ai_model_input, m.clone(), format!("{m}  (downloaded)"));
                        }
                        for (m, note) in localai::SUGGESTED {
                            if !installed.iter().any(|i| i == m) {
                                ui.selectable_value(&mut self.ai_model_input, m.to_string(), format!("{m}  ({note})"));
                            }
                        }
                    });
            });
            ui.horizontal(|ui| {
                ui.label("Or type a name");
                ui.add(egui::TextEdit::singleline(&mut self.ai_model_input).desired_width(260.0));
            });
            let chosen = self.ai_model_input.trim().to_string();
            let have = installed.iter().any(|i| i == &chosen);
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if !have && !chosen.is_empty() && ui.button("Download this model").clicked() {
                    self.msg = match localai::install(localai::Fix::Model, &chosen) {
                        Ok(()) => "A download window opened. When it finishes, press Re-check.".to_string(),
                        Err(e) => format!("Could not open the window: {e}"),
                    };
                }
                if chosen != model && have && ui.button("Use this model").clicked() {
                    self.msg = match localai::set_model(&game.path, &chosen) {
                        Ok(()) => {
                            let lines = self.snapshot();
                            if procs::is_running(&lines, "loop.ps1", &game.path) {
                                let _ = procs::request_stop(&game.path);
                                if !self.restart_after_stop.contains(&game.path) {
                                    self.restart_after_stop.push(game.path.clone());
                                }
                                format!("Model set to {chosen}. The loop finishes its current task, then restarts by itself with the new model.")
                            } else {
                                format!("Model set to {chosen}. It is used the next time you press Start.")
                            }
                        }
                        Err(e) => e,
                    };
                    self.run_ai_checks(game);
                }
                if self.cfg.games.len() > 1 && chosen != model && have && ui.button("Use for all games").clicked() {
                    let mut n = 0;
                    for g in self.cfg.games.clone() {
                        if localai::set_model(&g.path, &chosen).is_ok() {
                            n += 1;
                            let lines = self.snapshot();
                            if procs::is_running(&lines, "loop.ps1", &g.path) {
                                let _ = procs::request_stop(&g.path);
                                if !self.restart_after_stop.contains(&g.path) {
                                    self.restart_after_stop.push(g.path.clone());
                                }
                            }
                        }
                    }
                    self.msg = format!("Model set to {chosen} for {n} games. Running loops restart after their current task.");
                    self.run_ai_checks(game);
                }
                if ui.button(if self.browse_open { "Close browser" } else { "Browse all models" }).clicked() {
                    self.browse_open = !self.browse_open;
                    if self.browse_open && self.browse_results.lock().map(|r| r.is_none()).unwrap_or(true) {
                        self.browse_search();
                    }
                }
            });
            if !have && !chosen.is_empty() {
                ui.label(RichText::new("This model is not downloaded yet. Press Download first.").color(ORANGE));
            }
            if self.browse_open {
                ui.add_space(6.0);
                self.browse_panel(ui);
            }
            ui.add_space(4.0);
            ui.label(RichText::new("Bigger models write better code but are slower. A 6 GB graphics card runs 7B to 14B models fastest.").weak().small());
        });
    }

    fn tab_stats(&mut self, ui: &mut egui::Ui, game: &Game) {
        page_intro(ui, "Performance", "How fast the AI works and how hard it uses your computer.");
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
        let Some(s) = self.perf.lock().ok().and_then(|g| g.clone()) else {
            ui.label(RichText::new("Reading the git history...").color(ORANGE));
            return;
        };
        let open = self.tasks.open.len() as f32;
        ui.horizontal_wrapped(|ui| {
            stat_card(ui, "Done today", s.done_today.to_string(), GREEN);
            stat_card(ui, "Done, last 7 days", s.done_7.to_string(), GREEN);
            let sp = s.success_pct.map(|p| format!("{p:.0}%")).unwrap_or("-".into());
            stat_card(ui, "Success rate, 30 days", sp, GREEN);
            let blocked_col = if s.blocked_7 > 0 { ORANGE } else { GREEN };
            stat_card(ui, "Blocked, last 7 days", s.blocked_7.to_string(), blocked_col);
            let avg = s.avg_min.map(|m| format!("{m:.1} min")).unwrap_or("-".into());
            stat_card(ui, "Average per task", avg, Color32::LIGHT_GRAY);
            stat_card(ui, "Total done", s.total_done.to_string(), Color32::LIGHT_GRAY);
        });
        ui.add_space(6.0);
        if let Some(m) = s.avg_min {
            if open > 0.0 {
                let hours = open * m / 60.0;
                ui.label(format!("Open tasks ({}) will take about {:.1} hours at this pace.", open as u32, hours));
            }
        }
        ui.add_space(6.0);
        ui.label(RichText::new("Computer use right now").strong());
        match self.live.lock().ok().and_then(|g| *g) {
            Some(m) if metrics::now() - m.ts < 60 => {
                gauge(ui, "Memory", m.ram_used as f32 / 1024.0, m.ram_total as f32 / 1024.0, "GB");
                gauge(ui, "Ollama", m.ollama as f32 / 1024.0, m.ram_total as f32 / 1024.0, "GB");
                if m.gpu >= 0 {
                    gauge(ui, "GPU", m.gpu as f32, 100.0, "%");
                    gauge(ui, "GPU memory", m.vram as f32 / 1024.0, m.vram_total as f32 / 1024.0, "GB");
                } else {
                    ui.label(RichText::new("No NVIDIA GPU found (nvidia-smi missing), GPU use not shown.").weak());
                }
            }
            _ => {
                ui.label(RichText::new("Shown while the AI loop is running and this app is open.").weak());
            }
        }
        ui.horizontal_wrapped(|ui| {
            let f = |v: Option<f32>, unit: &str| v.map(|x| format!("{x:.1} {unit}")).unwrap_or("-".into());
            stat_card(ui, "Avg memory per task", f(s.avg_ram_gb, "GB"), Color32::LIGHT_GRAY);
            stat_card(ui, "Avg GPU per task", f(s.avg_gpu, "%"), Color32::LIGHT_GRAY);
            stat_card(ui, "Peak GPU memory", f(s.peak_vram_gb, "GB"), Color32::LIGHT_GRAY);
        });
        ui.add_space(6.0);
        ui.label(RichText::new("Last 15 tasks").strong());
        egui::Grid::new("task_rows").striped(true).spacing([14.0, 3.0]).show(ui, |ui| {
            for h in ["Task", "Time", "Memory", "GPU", "GPU mem", "Result"] {
                ui.label(RichText::new(h).weak());
            }
            ui.end_row();
            for r in &s.rows {
                let name: String = r.subject.chars().take(46).collect();
                ui.label(name);
                ui.label(r.minutes.map(|m| format!("{m:.1} min")).unwrap_or("-".into()));
                ui.label(r.ram_avg_gb.map(|g| format!("{g:.1} GB")).unwrap_or("-".into()));
                ui.label(r.gpu_avg.map(|g| format!("{g:.0}%")).unwrap_or("-".into()));
                ui.label(r.vram_peak_gb.map(|g| format!("{g:.1} GB")).unwrap_or("-".into()));
                if r.ok {
                    ui.label(RichText::new("done").color(GREEN));
                } else {
                    ui.label(RichText::new("blocked").color(Color32::from_rgb(220, 80, 80)));
                }
                ui.end_row();
            }
        });
        ui.label(RichText::new("Time is since the previous task finished. Memory and GPU are only recorded while this app is open.").weak());
        ui.add_space(6.0);
        ui.label(RichText::new("Last 14 days (green = done, red = blocked)").strong());
        let max = s.days.iter().map(|d| d.1 + d.2).max().unwrap_or(1).max(1) as f32;
        let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width().min(560.0), 130.0), egui::Sense::hover());
        let painter = ui.painter_at(rect);
        let n = s.days.len().max(1) as f32;
        let slot = rect.width() / n;
        for (i, (date, done, blocked)) in s.days.iter().enumerate() {
            let x = rect.left() + i as f32 * slot + slot * 0.15;
            let w = slot * 0.7;
            let h_done = (*done as f32 / max) * (rect.height() - 22.0);
            let h_block = (*blocked as f32 / max) * (rect.height() - 22.0);
            let base = rect.bottom() - 16.0;
            painter.rect_filled(egui::Rect::from_min_max(egui::pos2(x, base - h_done), egui::pos2(x + w, base)), 2.0, GREEN);
            painter.rect_filled(
                egui::Rect::from_min_max(egui::pos2(x, base - h_done - h_block), egui::pos2(x + w, base - h_done)),
                2.0,
                Color32::from_rgb(220, 80, 80),
            );
            if *done + *blocked > 0 {
                painter.text(egui::pos2(x + w / 2.0, base - h_done - h_block - 8.0), egui::Align2::CENTER_CENTER, format!("{}", done + blocked), egui::FontId::proportional(11.0), Color32::LIGHT_GRAY);
            }
            if i % 2 == 0 {
                let short = date.get(5..).unwrap_or(date);
                painter.text(egui::pos2(x + w / 2.0, rect.bottom() - 6.0), egui::Align2::CENTER_CENTER, short, egui::FontId::proportional(10.0), Color32::GRAY);
            }
        }
        ui.add_space(4.0);
        if !s.first_date.is_empty() {
            ui.label(RichText::new(format!("Counted from the git history since {} (AI commits only).", s.first_date)).weak());
        }
    }

    fn browse_search(&mut self) {
        let results = self.browse_results.clone();
        let busy = self.browse_busy.clone();
        let q = self.browse_query.clone();
        if let Ok(mut b) = busy.lock() {
            *b = true;
        }
        std::thread::spawn(move || {
            let r = browse::search(&q).unwrap_or_default();
            if let Ok(mut g) = results.lock() {
                *g = Some(r);
            }
            if let Ok(mut b) = busy.lock() {
                *b = false;
            }
        });
    }

    fn browse_panel(&mut self, ui: &mut egui::Ui) {
        ui.group(|ui| {
            ui.horizontal(|ui| {
                ui.label("Search");
                let r = ui.add(egui::TextEdit::singleline(&mut self.browse_query).desired_width(200.0).hint_text("coder, qwen, llama..."));
                let go = ui.button("Search").clicked() || (r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)));
                if go {
                    self.browse_search();
                }
                if ui.small_button("Open ollama.com").clicked() {
                    procs::open_url("https://ollama.com/search?c=tools");
                }
            });
            let busy = self.browse_busy.lock().map(|b| *b).unwrap_or(false);
            if busy {
                ui.label(RichText::new("Searching ollama.com...").color(ORANGE));
            }
            let results = self.browse_results.lock().ok().and_then(|g| g.clone());
            if let Some(list) = &results {
                if list.is_empty() && !busy {
                    ui.label(RichText::new("No answer from ollama.com. Check your internet, or type a model name below.").color(ORANGE));
                }
            }
            if let Some((model, tags)) = self.browse_tags.lock().ok().and_then(|g| g.clone()) {
                ui.label(RichText::new(format!("Sizes for {model} (click one to choose it):")).strong());
                ui.horizontal_wrapped(|ui| {
                    for t in tags.iter().take(24) {
                        if ui.small_button(t).clicked() {
                            self.ai_model_input = format!("{model}:{t}");
                        }
                    }
                });
                ui.add_space(4.0);
            }
            egui::ScrollArea::vertical().max_height(180.0).id_salt("browse_scroll").show(ui, |ui| {
                for name in results.unwrap_or_default().iter().take(60) {
                    ui.horizontal(|ui| {
                        ui.label(name);
                        if ui.small_button("Show sizes").clicked() {
                            let slot = self.browse_tags.clone();
                            let n = name.clone();
                            if let Ok(mut g) = slot.lock() {
                                *g = Some((n.clone(), Vec::new()));
                            }
                            std::thread::spawn(move || {
                                let t = browse::tags(&n).unwrap_or_default();
                                if let Ok(mut g) = slot.lock() {
                                    *g = Some((n, t));
                                }
                            });
                        }
                    });
                }
            });
            ui.label(RichText::new("After choosing a size, press Download this model, then Use this model.").weak());
        });
    }

    fn tab_phone(&mut self, ui: &mut egui::Ui) {
        page_intro(ui, "Phone", "Control every game from your phone: status, tasks, performance, start and stop.");
        if let Some(e) = self.phone.error.clone() {
            section(ui, "Problem", |ui| {
                ui.label(RichText::new(e).color(ORANGE));
                ui.label("Another program may use the port. Close it and restart this app.");
            });
            return;
        }
        if !self.phone_https_checked {
            self.phone_https_checked = true;
            self.phone_https = companion::https_url();
        }
        let host = self.phone_ip.clone().unwrap_or_else(|| "this-computer-ip".to_string());
        let url = match &self.phone_https {
            Some(h) => format!("{h}/?k={}", self.phone.key),
            None => format!("http://{host}:{}/?k={}", companion::PORT, self.phone.key),
        };
        let local = format!("http://localhost:{}/?k={}", companion::PORT, self.phone.key);
        section(ui, "1. Tailscale", |ui| {
            ui.horizontal(|ui| {
                dot(ui, self.phone_ip.is_some());
                if self.phone_ip.is_some() {
                    ui.label("Tailscale found. Your phone needs Tailscale too, signed in to the same account.");
                } else {
                    ui.label(RichText::new("Not found. The page works on your home network only. Install Tailscale on this computer and your phone to use it anywhere.").color(ORANGE));
                }
            });
        });
        section(ui, "2. Open the link on your phone", |ui| {
            ui.add(egui::TextEdit::singleline(&mut url.clone()).desired_width(f32::INFINITY));
            ui.horizontal(|ui| {
                if ui.button("Copy link").clicked() {
                    self.msg = match procs::copy_to_clipboard(&url) {
                        Ok(()) => "Link copied. Paste it into WhatsApp to yourself, then open it on your phone.".to_string(),
                        Err(e) => format!("Could not copy: {e}. Select the link text and press Ctrl+C."),
                    };
                }
                if ui.button("Open here to test").clicked() {
                    procs::open_url(&local);
                }
            });
            ui.label(RichText::new("The link contains your secret key. Only share it with yourself.").weak().small());
        });
        section(ui, "3. Install it as an app (PWA)", |ui| {
            ui.horizontal(|ui| {
                dot(ui, self.phone_https.is_some());
                if self.phone_https.is_some() {
                    ui.label("Secure link is on. The link above is the installable one.");
                } else {
                    ui.label("Phones only offer Install on a secure (https) link. Tailscale can make one.");
                }
            });
            if self.phone_https.is_none() {
                if ui.button("Open Tailscale admin (turn on HTTPS Certificates)").clicked() {
                    procs::open_url("https://login.tailscale.com/admin/dns");
                }
                if let Some(ip) = self.phone_ip.clone() {
                    if ui.button("Turn on secure link (HTTPS)").clicked() {
                        match companion::enable_https(&ip) {
                            Ok(u) => {
                                self.phone_https = Some(u);
                                self.msg = "Secure link is on. Copy the new link to your phone.".to_string();
                            }
                            Err(e) => self.msg = e,
                        }
                    }
                } else {
                    ui.label(RichText::new("Needs Tailscale on this computer.").color(ORANGE));
                }
            }
            ui.label(RichText::new("Android (Chrome): menu, then Install app. iPhone (Safari): Share, then Add to Home Screen.").weak().small());
        });
        section(ui, "4. If the phone cannot connect", |ui| {
            ui.label("Allow the app through the Windows firewall. Windows asks for admin once.");
            if ui.button("Allow phone access").clicked() {
                self.msg = match companion::open_firewall() {
                    Ok(()) => "Approve the Windows prompt, then try the link again.".to_string(),
                    Err(e) => format!("Could not open the prompt: {e}"),
                };
            }
        });
    }

    fn test_result(&self) -> Option<(bool, String)> {
        self.planner_test.lock().ok().map(|t| t.clone()).filter(|t| !t.1.is_empty())
    }

    fn full_planner_log(&self) -> String {
        logs::tail_file(&config::home_dir().join("refill.log"), 30)
    }

    fn tab_planner(&mut self, ui: &mut egui::Ui, game: &Game) {
        page_intro(ui, "Planner AI", "Plans new tasks when the list is empty. It only reads your project and writes task lines, it never edits your game.");
        let before = self.planner.provider.clone();
        section(ui, "Which AI plans?", |ui| {
            ui.horizontal(|ui| {
                ui.radio_value(&mut self.planner.provider, "claude".to_string(), "Claude Code");
                ui.radio_value(&mut self.planner.provider, "codex".to_string(), "Codex (ChatGPT)");
                ui.radio_value(&mut self.planner.provider, "off".to_string(), "Off");
            });
            ui.label(RichText::new("Needs a paid Claude plan (Claude Code) or a ChatGPT plan (Codex).").weak().small());
        });
        if before != self.planner.provider {
            self.login_checked_for.clear();
            self.planner_installed = planner::is_installed(&self.planner.provider);
            if let Ok(mut t) = self.planner_test.lock() {
                *t = (false, String::new());
            }
        }
        let provider = self.planner.provider.clone();
        if provider == "off" {
            ui.label("The planner is off. The AI loop only works through tasks you add yourself.");
        } else {
            section(ui, "Status", |ui| {
                let ver = self.planner_version.lock().ok().and_then(|g| g.clone());
                let (inst_ok, inst_txt) = match (self.planner_installed, ver) {
                    (true, Some(v)) => (true, format!("Installed ({v})")),
                    (true, None) => (true, "Installed".to_string()),
                    (false, _) => (false, "Not installed. Press Install.".to_string()),
                };
                let last = planner::last_run(&self.full_planner_log());
                let (login_ok, login_txt) = match self.test_result() {
                    Some((true, _)) => (Some(true), "Logged in (test passed)".to_string()),
                    Some((false, t)) if t != "Testing..." => (Some(false), format!("Login not confirmed: {t}")),
                    Some(_) => (None, "Testing login...".to_string()),
                    None => match &last {
                        Some((true, _)) => (Some(true), "Logged in (the planner worked recently)".to_string()),
                        Some((false, t)) => (Some(false), t.clone()),
                        None => (None, "Login not checked yet. Press Test connection.".to_string()),
                    },
                };
                egui::Grid::new("planner_status").num_columns(3).spacing([12.0, 8.0]).show(ui, |ui| {
                    dot(ui, inst_ok);
                    ui.label(RichText::new("Install").strong());
                    ui.label(RichText::new(inst_txt).weak());
                    ui.end_row();
                    dot(ui, login_ok == Some(true));
                    ui.label(RichText::new("Login").strong());
                    ui.label(RichText::new(login_txt).weak());
                    ui.end_row();
                    if let Some((ok, t)) = &last {
                        dot(ui, *ok);
                        ui.label(RichText::new("Last run").strong());
                        ui.label(RichText::new(t).weak());
                        ui.end_row();
                    }
                });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.button("Install").clicked() {
                        self.msg = match planner::open_install(&provider) {
                            Ok(()) => "An install window opened. Follow it, then press Log in.".to_string(),
                            Err(e) => format!("Could not open the install window: {e}"),
                        };
                    }
                    if ui.button("Log in").clicked() {
                        self.msg = match planner::open_login(&provider) {
                            Ok(()) => "A login window opened. Finish the login, then press Test connection.".to_string(),
                            Err(e) => format!("Could not open the login window: {e}"),
                        };
                    }
                    let busy = self.planner_test.lock().map(|t| t.1 == "Testing...").unwrap_or(false);
                    if ui.add_enabled(!busy, egui::Button::new("Test connection")).clicked() {
                        if let Ok(mut t) = self.planner_test.lock() {
                            *t = (false, "Testing...".to_string());
                        }
                        let shared = self.planner_test.clone();
                        let prov = provider.clone();
                        std::thread::spawn(move || {
                            let result = planner::test_connection(&prov);
                            if let Ok(mut t) = shared.lock() {
                                *t = result;
                            }
                        });
                    }
                });
            });
        }
        section(ui, "Planner log (all games)", |ui| {
            let t = if self.planner_log.trim().is_empty() { "(no planner activity yet)".to_string() } else { self.planner_log.clone() };
            ui.add(egui::Label::new(RichText::new(t).monospace().small()));
        });
        section(ui, "Limits", |ui| {
            egui::Grid::new("planner_limits").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
                ui.label("Tasks per request");
                ui.add(egui::DragValue::new(&mut self.planner.batch).range(10..=100));
                ui.end_row();
                ui.label("Max requests per day");
                ui.add(egui::DragValue::new(&mut self.planner.max_per_day).range(1..=30));
                ui.end_row();
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if ui.button("Save").clicked() {
                    self.msg = match planner::save(&self.planner) {
                        Ok(()) => "Saved. The planner reads it on its next round.".to_string(),
                        Err(e) => format!("Could not save: {e}"),
                    };
                }
                if ui.button("Restart planner").clicked() {
                    let _ = planner::save(&self.planner);
                    procs::restart_planner(&game.path);
                    self.msg = "Planner restarting...".to_string();
                }
            });
        });
    }

    fn tab_setup(&mut self, ui: &mut egui::Ui, game: &Game) {
        page_intro(ui, "Setup", "Files this game needs so the AI loop can work.");
        let missing = setup::missing(&game.path);
        section(ui, "Game files", |ui| {
            if missing.is_empty() {
                ui.horizontal(|ui| {
                    dot(ui, true);
                    ui.label("Everything is in place.");
                });
            } else {
                for m in &missing {
                    ui.horizontal(|ui| {
                        dot(ui, false);
                        ui.label(format!("Missing: {m}"));
                    });
                }
                let source = self
                    .cfg
                    .games
                    .iter()
                    .find(|g| g.path != game.path && Path::new(&g.path).join("loop.ps1").exists())
                    .cloned();
                if let Some(src) = source {
                    ui.add_space(4.0);
                    if ui.button(format!("Copy setup files from {}", src.name)).clicked() {
                        self.msg = match setup::install_from(&game.path, &src.path) {
                            Ok(done) if done.is_empty() => "Nothing to copy".to_string(),
                            Ok(done) => done.join(", "),
                            Err(e) => format!("Setup failed: {e}"),
                        };
                    }
                }
            }
        });
        section(ui, "Before the first Start of a new game", |ui| {
            ui.label("1. Check that the tests in loop.ps1 suit this game (the quality gate).");
            ui.label("2. Edit HANDOFF.md so the rules match this game.");
            ui.label("3. Make a first git commit of a project that runs cleanly.");
        });
        section(ui, "Remove game", |ui| {
            if !self.confirm_remove {
                if ui.button("Remove this game from the list (files stay)").clicked() {
                    self.confirm_remove = true;
                }
            } else {
                ui.label(RichText::new("Remove this game from the list? Your files are not deleted.").color(ORANGE));
                ui.horizontal(|ui| {
                    if ui.button("Yes, remove").clicked() {
                        self.cfg.games.remove(self.sel);
                        config::save(&self.cfg);
                        self.sel = 0;
                        self.confirm_remove = false;
                        self.refresh();
                    }
                    if ui.button("Cancel").clicked() {
                        self.confirm_remove = false;
                    }
                });
            }
        });
    }
}

fn page_intro(ui: &mut egui::Ui, title: &str, text: &str) {
    ui.add_space(4.0);
    ui.label(RichText::new(title).size(18.0).strong());
    ui.label(RichText::new(text).weak());
    ui.add_space(6.0);
}

// A titled box that fills the width, used to group related controls.
fn section(ui: &mut egui::Ui, title: &str, add: impl FnOnce(&mut egui::Ui)) {
    ui.label(RichText::new(title).strong().size(14.0));
    ui.add_space(2.0);
    egui::Frame::group(ui.style()).inner_margin(egui::Margin::same(10)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        add(ui);
    });
    ui.add_space(10.0);
}

fn status_chip(ui: &mut egui::Ui, text: &str, on: bool, warn: bool) {
    let col = if warn { ORANGE } else if on { GREEN } else { Color32::GRAY };
    let (rect, _) = ui.allocate_exact_size(egui::vec2(10.0, 14.0), egui::Sense::hover());
    ui.painter().circle_filled(rect.center(), 4.5, col);
    ui.label(RichText::new(text).color(if on || warn { col } else { Color32::LIGHT_GRAY }));
    ui.add_space(8.0);
}

fn dot(ui: &mut egui::Ui, ok: bool) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(14.0, 14.0), egui::Sense::hover());
    ui.painter().circle_filled(rect.center(), 5.5, if ok { GREEN } else { ORANGE });
}

fn gauge(ui: &mut egui::Ui, name: &str, value: f32, max: f32, unit: &str) {
    ui.horizontal(|ui| {
        ui.add_sized([90.0, 16.0], egui::Label::new(name));
        let frac = if max > 0.0 { (value / max).clamp(0.0, 1.0) } else { 0.0 };
        ui.add(egui::ProgressBar::new(frac).desired_width(220.0).text(format!("{value:.1} / {max:.0} {unit}")));
    });
}

fn stat_card(ui: &mut egui::Ui, title: &str, value: String, color: Color32) {
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.set_min_width(110.0);
        ui.vertical(|ui| {
            ui.label(RichText::new(title).weak().small());
            ui.label(RichText::new(value).size(22.0).color(color).strong());
        });
    });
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
        if !self.styled {
            self.styled = true;
            root.ctx().global_style_mut(|st| {
                st.spacing.item_spacing = egui::vec2(8.0, 6.0);
                st.spacing.button_padding = egui::vec2(10.0, 5.0);
                st.spacing.interact_size.y = 26.0;
            });
        }
        if self.last_refresh.elapsed() > Duration::from_secs(2) {
            self.refresh();
        }
        root.ctx().request_repaint_after(Duration::from_secs(2));
        self.side_panel(root);
        egui::CentralPanel::default().show(root, |ui| {
            if self.settings {
                let g = self.cfg.games.get(self.sel).cloned().unwrap_or(Game { name: String::new(), path: String::new() });
                self.settings_view(ui, &g);
                return;
            }
            let Some(game) = self.cfg.games.get(self.sel).cloned() else {
                ui.heading("Welcome");
                ui.label("Follow these steps:");
                ui.label("  1. Open Settings, Task AI, and install what is missing.");
                ui.label("  2. In Settings, Planner AI, log in (Claude Code or Codex).");
                ui.label("  3. Press Start. The AI works on its own from there.");
                ui.add_space(6.0);
                ui.label(RichText::new("To begin, press + Add game on the left and give it your game folder.").color(ORANGE));
                if !self.msg.is_empty() {
                    ui.label(RichText::new(&self.msg).color(ORANGE));
                }
                return;
            };
            self.header(ui, &game);
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| match self.tab {
                Tab::Tasks => self.tab_tasks(ui, &game),
                Tab::Log => self.tab_log(ui),
                Tab::Stats => self.tab_stats(ui, &game),
                Tab::Quality => self.tab_quality(ui, &game),
                Tab::Setup => self.tab_setup(ui, &game),
                _ => self.tab_tasks(ui, &game),
            });
        });
    }
}

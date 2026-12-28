use crate::{
    feed, files,
    install::{self, Plan},
    log,
    pack::{Item, Pack, Selection},
    skin, steam, ui,
    words::{self, say},
};
use anyhow::{Context as _, Result, ensure};
use eframe::egui::{self, Context, ViewportCommand};
use rfd::{MessageButtons, MessageDialog, MessageDialogResult, MessageLevel};
use std::{
    fs,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
        mpsc::{self, Receiver, Sender},
    },
    time::{Duration, Instant},
};

pub enum Action {
    Folder,
    Refresh,
    OpenFolder,
    Log,
    Remove,
    Main,
    Update(String),
    Toggle(String),
    Choose(String, String),
    Fov(Option<String>),
    Preset(usize),
}

type LoadResult = (feed::Loaded, Selection);
enum Outcome {
    Row(String),
    Applied(String),
    Removed(String),
}
enum Event {
    Loaded(bool, Result<LoadResult>),
    Checked(u64, bool, Result<Plan>),
    Finished(Result<Outcome>),
}

pub struct App {
    pub pack: Option<Arc<Pack>>,
    pub selection: Selection,
    pub cit: Option<PathBuf>,
    pub plan: Option<Plan>,
    pub source: String,
    pub note: Option<(String, bool)>,
    pub busy: bool,
    pub loading: bool,
    pub scroll: f32,
    pub confirming_removal: bool,
    pub total: u64,
    pub progress: Arc<AtomicU64>,
    generation: u64,
    tx: Sender<Event>,
    rx: Receiver<Event>,
    last_refresh: Instant,
    baseline: Option<Selection>,
    check_due: Option<Instant>,
    checking: bool,
    pub check_error: Option<String>,
    pub feed_warning: Option<String>,
    pub can_remove: bool,
    screenshot: Option<PathBuf>,
    sent: bool,
}

impl App {
    pub fn new(ctx: &Context, screenshot: Option<PathBuf>) -> Self {
        ui::fonts(ctx);
        let mut app = Self::empty(steam::find(), screenshot);
        app.load(ctx);
        app
    }
    fn empty(cit: Option<PathBuf>, screenshot: Option<PathBuf>) -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            pack: None,
            selection: Selection::default(),
            cit,
            source: String::new(),
            plan: None,
            note: None,
            busy: false,
            loading: false,
            scroll: 0.,
            confirming_removal: false,
            total: 0,
            progress: Default::default(),
            generation: 0,
            tx,
            rx,
            last_refresh: Instant::now(),
            baseline: None,
            check_due: None,
            checking: false,
            check_error: None,
            feed_warning: None,
            can_remove: false,
            screenshot,
            sent: false,
        }
    }
    fn spawn(&self, ctx: &Context, work: impl FnOnce() -> Event + Send + 'static) {
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(work());
            ctx.request_repaint();
        });
    }
    fn load(&mut self, ctx: &Context) {
        self.last_refresh = Instant::now();
        self.generation += 1;
        self.loading = true;
        self.plan = None;
        self.note = None;
        self.check_due = None;
        self.check_error = None;
        self.feed_warning = None;
        let cit = self.cit.clone();
        self.spawn(ctx, move || {
            let installed = cit.as_deref().is_some_and(install::has_installation);
            Event::Loaded(
                installed,
                feed::load().and_then(|loaded| {
                    let s = match cit {
                        Some(path) => install::installed(&loaded.pack, &path)?,
                        None => loaded.pack.selection(None),
                    };
                    Ok((loaded, s))
                }),
            )
        });
    }

    fn check(&mut self, ctx: &Context, quiet: bool) {
        if !quiet {
            self.plan = None;
            self.check_error = None;
        }
        if self.pack.is_none() || self.cit.is_none() {
            return;
        }
        self.generation += 1;
        let delay = Duration::from_millis(100);
        self.check_due = Some(Instant::now() + delay);
        ctx.request_repaint_after(delay);
    }

    fn dispatch_check(&mut self, ctx: &Context) {
        let Some(due) = self.check_due else { return };
        if self.checking || self.busy || self.loading {
            return;
        }
        if let Some(wait) = due.checked_duration_since(Instant::now()) {
            ctx.request_repaint_after(wait);
            return;
        }
        self.check_due = None;
        let (Some(p), Some(cit)) = (self.pack.clone(), self.cit.clone()) else {
            return;
        };
        self.checking = true;
        let s = self.selection.clone();
        let n = self.generation;
        self.spawn(ctx, move || {
            let plan = install::plan(&p, &cit, &s, None, &steam::roots());
            let installed = plan
                .as_ref()
                .map_or_else(|_| install::has_installation(&cit), |p| p.installed);
            Event::Checked(n, installed, plan)
        });
    }

    fn refresh_selection(&mut self, pack: &Pack, saved: Selection) {
        let mut next = saved.clone();

        if let Some(before) = &self.baseline {
            let edited = &self.selection;
            if edited.video != before.video
                || edited.extreme != before.extreme
                || ["video", "extreme"]
                    .iter()
                    .any(|id| edited.choices.get(*id) != before.choices.get(*id))
            {
                next.copy_pc(edited);
            }
            if edited.fov != before.fov {
                next.fov = edited.fov.clone().filter(|v| {
                    pack.base
                        .iter()
                        .filter_map(|b| b.fov.as_ref())
                        .any(|f| f.values().contains(v))
                });
            }
            for item in pack.base.iter().chain(&pack.option) {
                let id = &item.id;
                if edited.enabled.contains(id) != before.enabled.contains(id) {
                    if edited.enabled.contains(id) {
                        next.enabled.insert(id.clone());
                    } else {
                        next.enabled.remove(id);
                    }
                }
                if edited.choices.get(id) != before.choices.get(id) {
                    if let Some(choice) = edited.choices.get(id)
                        && item.choice.iter().any(|c| c.id == *choice)
                    {
                        next.choices.insert(id.clone(), choice.clone());
                    } else {
                        next.choices.remove(id);
                    }
                }
            }
        }
        self.baseline = Some(saved);
        self.selection = next;
    }
    fn message(&mut self, text: String, error: bool) {
        log(&text);
        self.note = Some((text, error));
    }
    fn receive(&mut self, ctx: &Context) {
        while let Ok(event) = self.rx.try_recv() {
            match event {
                Event::Loaded(installed, result) => {
                    self.loading = false;
                    self.can_remove = installed;
                    match result {
                        Ok((loaded, s)) => {
                            self.source = loaded.source;
                            self.refresh_selection(&loaded.pack, s);
                            self.pack = Some(Arc::new(loaded.pack));
                            self.feed_warning = loaded.warning;
                            self.check(ctx, false);
                        }
                        Err(e) => {
                            self.pack = None;
                            self.message(format!("{}. {e:#}", words::no_pack()), true);
                        }
                    }
                }
                Event::Checked(n, installed, result) => {
                    self.checking = false;
                    if n != self.generation {
                        continue;
                    }
                    self.can_remove = installed;
                    match result {
                        Ok(plan) => {
                            self.plan = Some(plan);
                            self.check_error = None;
                        }
                        Err(e) => {
                            self.plan = None;
                            let message = format!("{e:#}");
                            log(&message);
                            self.check_error = Some(message);
                        }
                    }
                }
                Event::Finished(result) => {
                    self.busy = false;
                    self.total = 0;
                    match result {
                        Ok(Outcome::Row(msg)) => self.message(msg, false),
                        Ok(Outcome::Applied(msg)) => {
                            self.baseline = Some(self.selection.clone());
                            self.can_remove = true;
                            self.message(msg, false);
                        }
                        Ok(Outcome::Removed(msg)) => {
                            self.can_remove = false;
                            self.baseline = self.pack.as_ref().map(|p| p.selection(None));
                            self.message(msg, false);
                        }
                        Err(e) => self.message(format!("{e:#}"), true),
                    }
                    self.check(ctx, false);
                }
            }
        }
    }
    fn run(&mut self, ctx: &Context, remove: bool, only: Option<String>) {
        let Some(cit) = self.cit.clone() else {
            return;
        };
        self.generation += 1;
        self.check_due = None;
        self.check_error = None;
        self.busy = true;
        let pack = self.pack.clone();
        let preview = self.plan.take();
        let wanted = self.selection.clone();
        self.note = None;
        self.total = if remove {
            0
        } else {
            preview.as_ref().map_or(0, |p| p.bytes)
        };
        self.progress.store(0, Ordering::Relaxed);
        let progress = self.progress.clone();
        let work = move || -> Result<Outcome> {
            let fresh = match (&pack, remove) {
                (Some(pack), false) => {
                    skin::prepare(pack, &wanted, |n| progress.store(n, Ordering::Relaxed))?
                }
                _ => false,
            };
            let plan = if remove {
                install::removal(&cit, &steam::roots())?
            } else if let Some(row) = &only {
                let pack = pack.as_deref().context("Refresh the pack first")?;
                let selection = install::installed(pack, &cit)?;
                let plan = install::plan(pack, &cit, &selection, Some(row), &steam::roots())?;
                ensure!(
                    preview
                        .as_ref()
                        .is_some_and(|p| p.state_stamp(&cit) == plan.state_stamp(&cit)),
                    "Saved selection changed. Check for updates again."
                );
                plan
            } else if fresh {
                let pack = pack.as_deref().context("Refresh the pack first")?;
                install::plan(pack, &cit, &wanted, None, &steam::roots())?
            } else {
                preview.context("Check the game folder again")?
            };
            files::execute(&cit, pack.as_deref(), &plan, |n| {
                progress.store(n, Ordering::Relaxed)
            })?;
            let msg = if remove {
                say(
                    "Removido do jogo",
                    "Removed from the game",
                    "Quitado del juego",
                )
            } else if plan.installed {
                say("Salvo", "Saved", "Guardado")
            } else {
                say("Instalado", "Installed", "Instalado")
            };
            let msg = if plan.preserved.is_empty() {
                msg.to_owned()
            } else {
                format!(
                    "{msg}. {} {}",
                    say("Mantive", "Kept", "Mantuve"),
                    plan.preserved.join(", ")
                )
            };
            Ok(if remove {
                Outcome::Removed(msg)
            } else if only.is_some() {
                Outcome::Row(msg)
            } else {
                Outcome::Applied(msg)
            })
        };
        self.spawn(ctx, move || Event::Finished(work()));
    }
    pub fn action(&mut self, ctx: &Context, action: Action) {
        if self.busy || self.loading {
            return;
        }
        match action {
            Action::Folder => {
                let Some(folder) = rfd::FileDialog::new()
                    .set_title(say(
                        "Escolha a pasta do Deadlock",
                        "Choose Deadlock's folder",
                        "Elige la carpeta de Deadlock",
                    ))
                    .pick_folder()
                else {
                    return;
                };
                let Some(cit) = steam::citadel(&folder) else {
                    self.message(
                        say(
                            "Essa não é a pasta do jogo. Escolha a pasta chamada Deadlock.",
                            "That isn't the game folder. Pick the folder named Deadlock.",
                            "Esa no es la carpeta del juego. Elige la carpeta llamada Deadlock.",
                        )
                        .into(),
                        true,
                    );
                    return;
                };
                let home = steam::home();
                if let Err(e) = fs::create_dir_all(&home).and_then(|_| {
                    fs::write(home.join("game.txt"), cit.to_string_lossy().as_bytes())
                }) {
                    self.message(e.to_string(), true);
                    return;
                }
                if self.cit.as_ref() != Some(&cit) {
                    self.baseline = None;
                    self.can_remove = false;
                }
                self.cit = Some(cit);
                self.load(ctx);
            }
            Action::Refresh => self.load(ctx),
            Action::OpenFolder => {
                if let Some(cit) = &self.cit {
                    let dir = cit.join("addons");
                    let _ = open::that_detached(if dir.exists() { dir } else { cit.clone() });
                }
            }
            Action::Log => {
                log("Opened log");
                let _ = open::that_detached(steam::home().join("log.txt"));
            }
            Action::Remove if cfg!(target_os = "linux") => self.confirming_removal = true,
            Action::Remove => {
                if confirm(&format!("{}\n\n{}", words::remove().0, words::remove().1)) {
                    self.run(ctx, true, None);
                }
            }
            Action::Main => {
                if self.pack.is_none() {
                    self.load(ctx);
                } else if self.cit.is_none() {
                    self.action(ctx, Action::Folder);
                } else if self.plan.is_none() {
                    self.check(ctx, false);
                } else {
                    self.run(ctx, false, None);
                }
            }
            Action::Update(id) => self.run(ctx, false, Some(id)),
            other => {
                let Some(pack) = &self.pack else {
                    return;
                };
                match other {
                    Action::Toggle(id) => {
                        if id == "video" {
                            self.selection.toggle(&Item::video());
                        } else if id == "extreme" {
                            self.selection.toggle(&Item::extreme());
                        } else if let Some(o) = pack.option.iter().find(|o| o.id == id) {
                            self.selection.toggle(o);
                        }
                    }
                    Action::Choose(id, c) => {
                        if pack.option.iter().any(|o| o.id == id) {
                            self.selection.enabled.insert(id.clone());
                        }
                        self.selection.extreme |= id == "extreme";
                        self.selection.video |= id == "video" || id == "extreme";
                        if c == "keep" || c == "sharp" {
                            self.selection.choices.remove(&id);
                        } else {
                            self.selection.choices.insert(id, c);
                        }
                    }
                    Action::Fov(v) => self.selection.fov = v,
                    Action::Preset(i) => {
                        let has = |id: &str| pack.option.iter().any(|o| o.id == id);
                        self.selection.set_preset(i, has);
                    }
                    _ => unreachable!(),
                }
                self.note = None;
                self.check(ctx, false);
            }
        }
    }

    pub fn finish_removal_dialog(&mut self, ctx: &Context, accepted: bool) {
        if std::mem::take(&mut self.confirming_removal) && accepted && self.can_remove {
            self.run(ctx, true, None);
        }
    }

    fn capture(&mut self, ctx: &Context) {
        if let Some(path) = &self.screenshot
            && !self.loading
            && (self.plan.is_some()
                || self.cit.is_none()
                || self.note.is_some()
                || self.check_error.is_some())
        {
            if !self.sent {
                ctx.send_viewport_cmd(ViewportCommand::Screenshot(Default::default()));
                self.sent = true;
            }
            let image = ctx.input(|i| {
                i.events.iter().find_map(|e| match e {
                    egui::Event::Screenshot { image, .. } => Some(image.clone()),
                    _ => None,
                })
            });
            if let Some(image) = image {
                let rgba: Vec<_> = image.pixels.iter().flat_map(|p| p.to_array()).collect();
                if let Err(e) = image::save_buffer(
                    path,
                    &rgba,
                    image.width() as u32,
                    image.height() as u32,
                    image::ColorType::Rgba8,
                ) {
                    log(&e.to_string());
                }
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
            ctx.request_repaint();
        }
    }
}

fn confirm(text: &str) -> bool {
    MessageDialog::new()
        .set_level(MessageLevel::Warning)
        .set_title("Batatalock")
        .set_description(text)
        .set_buttons(MessageButtons::OkCancel)
        .show()
        == MessageDialogResult::Ok
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &Context, _: &mut eframe::Frame) {
        self.receive(ctx);
        self.dispatch_check(ctx);
        if self.busy {
            if ctx.input(|i| i.viewport().close_requested()) {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            }
            ctx.request_repaint_after(Duration::from_millis(100));
        } else if !self.loading && !self.confirming_removal {
            let idle = self.last_refresh.elapsed() >= Duration::from_secs(300);
            if idle && self.pack.is_some() && self.baseline.as_ref() == Some(&self.selection) {
                self.load(ctx);
            } else if ctx.input(|i| {
                i.events
                    .iter()
                    .any(|e| matches!(e, egui::Event::WindowFocused(true)))
            }) {
                self.check(ctx, true);
            }
            ctx.request_repaint_after(Duration::from_secs(15));
        }
    }
    fn ui(&mut self, root: &mut egui::Ui, _: &mut eframe::Frame) {
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(ui::BG))
            .show_inside(root, |u| ui::draw(u, self));
        self.capture(root.ctx());
    }
}

pub fn launch(screenshot: Option<PathBuf>) -> Result<()> {
    let icon = image::load_from_memory_with_format(
        include_bytes!("../assets/icon.ico"),
        image::ImageFormat::Ico,
    )?
    .into_rgba8();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1040., 708.])
            .with_min_inner_size([960., 520.])
            .with_icon(egui::IconData {
                width: icon.width(),
                height: icon.height(),
                rgba: icon.into_raw(),
            }),
        centered: true,
        ..Default::default()
    };
    eframe::run_native(
        "Batatalock",
        options,
        Box::new(move |cc| Ok(Box::new(App::new(&cc.egui_ctx, screenshot)))),
    )
    .map_err(|e| anyhow::anyhow!("{e}"))
}

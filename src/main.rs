mod api_ui;
mod shell_ui;
mod socket_ui;
mod theme;

use eframe::egui::{self, Color32, Frame, Margin, RichText, ViewportCommand};
use flutter_workbench::{
    api::Requests,
    network::{Event, Kind, SimulatorCapture},
    prebuilt::{BuildConfig, CachedBuild},
    session::{Breakpoints, Launch, Session, Status},
    simulator::{self, Device},
    socket::Message,
};
use serde::{Deserialize, Serialize};
use shell_ui::ToolbarAction;
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, SyncSender},
    thread,
    time::Duration,
};

use theme::{ACCENT, BACKGROUND, ERROR, ERROR_TINT, MUTED, PENDING, SUCCESS};

#[derive(Serialize, Deserialize)]
#[serde(default)]
struct Settings {
    project: PathBuf,
    entry: String,
    flutter: String,
    bundle: String,
    device: String,
    last_build: Option<CachedBuild>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            project: PathBuf::new(),
            entry: "lib/main.dart".into(),
            flutter: String::new(),
            bundle: String::new(),
            device: String::new(),
            last_build: None,
        }
    }
}

impl Settings {
    fn file() -> PathBuf {
        home().join("Library/Application Support/Flutter Workbench/settings.json")
    }

    fn read() -> Self {
        std::fs::read(Self::file())
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    fn save(&self) -> anyhow::Result<()> {
        let path = Self::file();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let temporary = path.with_extension("tmp");
        std::fs::write(&temporary, serde_json::to_vec(&self)?)?;
        std::fs::rename(temporary, path)?;
        Ok(())
    }
}

fn home() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default()
}

#[derive(Clone, Copy, Default, PartialEq)]
enum Page {
    Api,
    Socket,
    #[default]
    Console,
    Settings,
}

impl Page {
    fn title(self) -> &'static str {
        match self {
            Self::Api => "API Inspector",
            Self::Socket => "Socket Inspector",
            Self::Console => "Console",
            Self::Settings => "Settings",
        }
    }
}

struct Feed {
    updates: Receiver<FeedUpdate>,
    _cancel: SyncSender<()>,
}

enum FeedUpdate {
    Events(Vec<Event>),
    Error(String),
}

impl Feed {
    fn start(device: String, bundle: String) -> Self {
        let (sender, updates) = mpsc::sync_channel(8);
        let (cancel, closed) = mpsc::sync_channel(0);
        let mut capture = SimulatorCapture::new(device, bundle);
        thread::spawn(move || {
            let mut last_error = None;
            loop {
                let error = match capture.poll() {
                    Ok(events) => {
                        if !events.is_empty() && sender.send(FeedUpdate::Events(events)).is_err() {
                            break;
                        }
                        capture.container_error.clone()
                    }
                    Err(error) => Some(error.to_string()),
                };
                if error != last_error {
                    let message = error.as_ref().map_or_else(
                        || "Waiting for captured traffic".into(),
                        |error| format!("Waiting for the app sandbox. Verify the iOS bundle ID if this persists. {error}"),
                    );
                    if sender.send(FeedUpdate::Error(message)).is_err() {
                        break;
                    }
                    last_error = error;
                }
                if !matches!(
                    closed.recv_timeout(Duration::from_millis(450)),
                    Err(mpsc::RecvTimeoutError::Timeout)
                ) {
                    break;
                }
            }
        });
        Self {
            updates,
            _cancel: cancel,
        }
    }
}

struct Workbench {
    settings: Settings,
    project_input: String,
    page: Page,
    devices: Vec<Device>,
    refreshing: Option<Receiver<anyhow::Result<Vec<Device>>>>,
    starting: Option<Receiver<anyhow::Result<(Session, Feed)>>>,
    session: Option<Session>,
    feed: Option<Feed>,
    pending_build: Option<BuildConfig>,
    feed_message: String,
    messages: VecDeque<Message>,
    socket_inspector: socket_ui::Inspector,
    requests: Requests,
    api_inspector: api_ui::Inspector,
    event_id: u64,
    console_filter: String,
    last_status: Status,
    error: String,
    closing: bool,
}

impl Workbench {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        theme::apply(&cc.egui_ctx);
        let mut app = Self::with_settings(Settings::read());
        app.refresh_devices();
        app
    }

    fn with_settings(settings: Settings) -> Self {
        Self {
            project_input: settings.project.to_string_lossy().into_owned(),
            settings,
            page: Page::default(),
            devices: Vec::new(),
            refreshing: None,
            starting: None,
            session: None,
            feed: None,
            pending_build: None,
            feed_message: String::new(),
            messages: VecDeque::new(),
            socket_inspector: socket_ui::Inspector::default(),
            requests: Requests::default(),
            api_inspector: api_ui::Inspector::default(),
            event_id: 0,
            console_filter: String::new(),
            last_status: Status::Ended,
            error: String::new(),
            closing: false,
        }
    }

    fn refresh_devices(&mut self) {
        if self.refreshing.is_none() {
            let (sender, receiver) = mpsc::channel();
            self.refreshing = Some(receiver);
            thread::spawn(move || {
                let _ = sender.send(simulator::devices());
            });
        }
    }

    fn live(&self) -> bool {
        self.starting.is_some()
            || self
                .session
                .as_ref()
                .is_some_and(|session| session.status != Status::Ended)
    }

    fn start(&mut self, reuse: bool) -> anyhow::Result<()> {
        let device = self
            .devices
            .iter()
            .find(|device| device.udid == self.settings.device)
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("Select an iOS simulator"))?;
        let project = PathBuf::from(self.project_input.trim()).canonicalize()?;
        anyhow::ensure!(
            project.join("pubspec.yaml").is_file(),
            "Choose the folder containing pubspec.yaml"
        );
        let program = project.join(self.settings.entry.trim()).canonicalize()?;
        anyhow::ensure!(
            program.starts_with(&project),
            "Choose a Dart entrypoint inside the project"
        );
        let flutter = PathBuf::from(self.settings.flutter.trim());
        anyhow::ensure!(
            flutter.is_file(),
            "Select the Flutter executable under flutter/bin"
        );
        let bundle = self.settings.bundle.trim().to_owned();
        anyhow::ensure!(
            !bundle.is_empty(),
            "Enter the iOS bundle ID for network capture"
        );
        let config = BuildConfig {
            project: project.clone(),
            program: program.clone(),
            flutter: flutter.clone(),
            bundle: bundle.clone(),
        };
        let application_binary = if reuse {
            let path = self.settings.last_build.as_ref().and_then(|cached| cached.reusable(&config))
                .ok_or_else(|| anyhow::anyhow!("The previous simulator build is unavailable or has changed. Use Run to build again."))?;
            Some(path.to_owned())
        } else {
            self.settings.last_build = None;
            None
        };
        self.settings.project = project.clone();
        self.settings.save()?;
        self.pending_build = (!reuse).then_some(config);
        self.error.clear();
        self.feed_message = "Waiting for captured traffic".into();
        self.session = None;
        self.feed = None;
        self.messages.clear();
        self.socket_inspector.reset();
        self.requests = Requests::default();
        self.api_inspector.reset();
        self.last_status = Status::Connecting;
        let (sender, receiver) = mpsc::channel();
        self.starting = Some(receiver);
        thread::spawn(move || {
            let result = (|| {
                simulator::boot(&device)?;
                let feed = Feed::start(device.udid.clone(), bundle);
                let session = Session::start(Launch {
                    project,
                    flutter,
                    program,
                    device: device.udid,
                    capture_socket: true,
                    application_binary,
                })?;
                Ok((session, feed))
            })();
            let _ = sender.send(result);
        });
        Ok(())
    }

    fn update_state(&mut self) {
        if let Some(result) = self.refreshing.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.refreshing = None;
            match result {
                Ok(devices) => {
                    self.devices = devices;
                    if !self
                        .devices
                        .iter()
                        .any(|device| device.udid == self.settings.device)
                    {
                        self.settings.device = self
                            .devices
                            .first()
                            .map(|device| device.udid.clone())
                            .unwrap_or_default();
                    }
                }
                Err(error) => self.error = error.to_string(),
            }
        }
        if let Some(result) = self.starting.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.starting = None;
            match result {
                Ok((mut session, feed)) => {
                    if self.closing {
                        let result = session.stop();
                        self.show_error(result);
                    }
                    self.session = Some(session);
                    self.feed = Some(feed);
                }
                Err(error) => {
                    self.error = error.to_string();
                    self.last_status = Status::Ended;
                }
            }
        }
        if let Some(session) = &mut self.session {
            session.poll(&Breakpoints::new());
            self.last_status = session.status;
        }
        if self.session.as_ref().is_some_and(Session::has_started)
            && let Some(config) = self.pending_build.take()
        {
            self.settings.last_build = CachedBuild::discover(config);
            let result = self.settings.save();
            self.show_error(result);
        }
        if let Some(feed) = &self.feed {
            for _ in 0..8 {
                match feed.updates.try_recv() {
                    Ok(FeedUpdate::Events(events)) => {
                        self.feed_message.clear();
                        for event in events {
                            self.event_id += 1;
                            if event.kind == Kind::Api {
                                self.requests.push(self.event_id, event);
                            } else if let Some(message) = Message::parse(self.event_id, event) {
                                self.messages.push_back(message);
                                if self.messages.len() > 2500 {
                                    self.messages.pop_front();
                                }
                            }
                        }
                    }
                    Ok(FeedUpdate::Error(error)) => self.feed_message = error,
                    Err(_) => break,
                }
            }
        }
        if self.last_status == Status::Ended {
            self.pending_build = None;
            self.feed = None;
        }
    }

    fn show_error(&mut self, result: anyhow::Result<()>) {
        if let Err(error) = result {
            self.error = error.to_string();
        }
    }

    fn session_status(&self) -> (&'static str, Color32) {
        if self.starting.is_some() {
            return ("Opening Simulator", ACCENT);
        }
        match self.session.as_ref().map(|session| session.status) {
            None => ("Ready", MUTED),
            Some(status) => (
                status.label(),
                match status {
                    Status::Running => SUCCESS,
                    Status::Paused => PENDING,
                    Status::Ended => MUTED,
                    _ => ACCENT,
                },
            ),
        }
    }

    fn header(&mut self, ui: &mut egui::Ui) {
        ui.label(RichText::new(self.page.title()).size(26.0).strong());
        let live = self.live();
        theme::card()
            .inner_margin(Margin::symmetric(9, 8))
            .show(ui, |ui| {
                ui.take_available_width();
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.spacing_mut().button_padding.x = 8.0;
                ui.spacing_mut().interact_size.y = 30.0;
                ui.horizontal_wrapped(|ui| {
                    ui.add_enabled_ui(!live, |ui| {
                        shell_ui::simulator_icon(ui);
                        let selected = self
                            .devices
                            .iter()
                            .find(|device| device.udid == self.settings.device)
                            .map(|device| device.name.as_str())
                            .unwrap_or("Choose iOS simulator");
                        egui::ComboBox::from_id_salt("simulator")
                            .width(144.0)
                            .selected_text(selected)
                            .show_ui(ui, |ui| {
                                for device in &self.devices {
                                    ui.selectable_value(
                                        &mut self.settings.device,
                                        device.udid.clone(),
                                        format!("{}  ·  {}", device.name, device.state),
                                    );
                                }
                            });
                        if ToolbarAction::Refresh
                            .button(ui, self.refreshing.is_none())
                            .on_hover_text("Refresh iOS simulators")
                            .clicked()
                        {
                            self.refresh_devices();
                        }
                    });
                    ui.separator();
                    let can_run = !live && !self.devices.is_empty();
                    if ToolbarAction::Run.button(ui, can_run).clicked() {
                        let result = self.start(false);
                        self.show_error(result);
                    }
                    if ToolbarAction::RunLastBuild
                        .button(ui, can_run && self.settings.last_build.is_some())
                        .on_hover_text("Reuse the last successful simulator build. Use Run to include source or dependency changes.")
                        .clicked()
                    {
                        let result = self.start(true);
                        self.show_error(result);
                    }
                    let status = self.session.as_ref().map(|session| session.status);
                    let can_stop = status.is_some_and(|status| {
                        !matches!(status, Status::Stopping | Status::Ended)
                    });
                    let can_reload = matches!(status, Some(Status::Paused | Status::Running));
                    let stop = ToolbarAction::Stop.button(ui, can_stop).clicked();
                    ui.separator();
                    let reload = ToolbarAction::HotReload.button(ui, can_reload).clicked();
                    let restart = ToolbarAction::HotRestart.button(ui, can_reload).clicked();
                    let resume = status == Some(Status::Paused)
                        && ToolbarAction::Continue.button(ui, true).clicked();

                    if let Some(session) = &mut self.session {
                        let action = if stop {
                            Some(session.stop())
                        } else if reload || restart {
                            Some(session.reload(restart))
                        } else if resume {
                            Some(session.motion("continue"))
                        } else {
                            None
                        };
                        if let Some(result) = action {
                            self.show_error(result);
                        }
                    }
                });
            });
        if let Some(notice) = self
            .session
            .as_ref()
            .map(|session| &session.notice)
            .filter(|notice| !notice.is_empty())
        {
            ui.label(RichText::new(notice).small().color(MUTED));
        }
        if !self.error.is_empty() {
            theme::banner(ERROR_TINT).show(ui, |ui| {
                ui.horizontal(|ui| {
                    if ui.button("Dismiss").clicked() {
                        self.error.clear();
                    }
                    ui.label(RichText::new(&self.error).color(ERROR));
                });
            });
        }
    }

    fn settings_panel(&mut self, ui: &mut egui::Ui) {
        let editable = !self.live();
        egui::ScrollArea::vertical()
            .id_salt("settings")
            .show(ui, |ui| {
                theme::card().inner_margin(Margin::same(15)).show(ui, |ui| {
                    ui.take_available_width();
                    ui.heading("Flutter project");
                    ui.add_enabled_ui(editable, |ui| {
                        let field_width = (ui.available_width() - 156.0).clamp(180.0, 590.0);
                        setting_label(ui, "Project folder");
                        ui.horizontal(|ui| {
                            ui.add(
                                crate::theme::input(&mut self.project_input)
                                    .desired_width(field_width),
                            );
                            if ui.button("Choose folder…").clicked()
                                && let Some(path) = rfd::FileDialog::new().pick_folder()
                            {
                                self.project_input = path.to_string_lossy().into_owned();
                                if let Some(flutter) = simulator::flutter_for(&path) {
                                    self.settings.flutter = flutter.to_string_lossy().into_owned();
                                }
                            }
                        });
                        setting_label(ui, "Flutter executable");
                        ui.horizontal(|ui| {
                            ui.add(
                                crate::theme::input(&mut self.settings.flutter)
                                    .desired_width(field_width),
                            );
                            if ui.button("Choose executable…").clicked()
                                && let Some(path) = rfd::FileDialog::new().pick_file()
                            {
                                self.settings.flutter = path.to_string_lossy().into_owned();
                            }
                        });
                        setting_label(ui, "Dart entrypoint");
                        ui.add(
                            crate::theme::input(&mut self.settings.entry)
                                .desired_width(field_width),
                        );
                    });
                });
                theme::card().inner_margin(Margin::same(15)).show(ui, |ui| {
                    ui.take_available_width();
                    ui.heading("Simulator capture");
                    setting_label(ui, "iOS bundle ID");
                    ui.add_enabled(
                        editable,
                        crate::theme::input(&mut self.settings.bundle).desired_width(320.0),
                    );
                    ui.label(
                        RichText::new("Used to find network logs on the selected simulator.")
                            .small()
                            .color(MUTED),
                    );
                });
                let note = if editable {
                    "Settings are saved when you run the app."
                } else {
                    "Stop the current session to edit settings."
                };
                ui.label(RichText::new(note).small().color(MUTED));
            });
    }

    fn console(&mut self, ui: &mut egui::Ui) {
        theme::card().inner_margin(Margin::same(12)).show(ui, |ui| {
            ui.take_available_width();
            ui.add(
                crate::theme::input(&mut self.console_filter)
                    .desired_width(300.0)
                    .hint_text("Filter console output"),
            );
            ui.separator();
            let Some(session) = &self.session else {
                ui.add_space(8.0);
                ui.label(RichText::new("Run the app to see Flutter and Dart output.").color(MUTED));
                return;
            };
            let query = self.console_filter.to_lowercase();
            egui::ScrollArea::both()
                .id_salt("console")
                .auto_shrink([false; 2])
                .stick_to_bottom(true)
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 3.0;
                    for line in session
                        .output
                        .iter()
                        .filter(|line| query.is_empty() || line.to_lowercase().contains(&query))
                    {
                        ui.add(egui::Label::new(RichText::new(line).monospace()).selectable(true));
                    }
                });
        });
    }

    fn workspace(&mut self, ui: &mut egui::Ui) {
        self.header(ui);
        match self.page {
            Page::Api => self
                .api_inspector
                .show(ui, &mut self.requests, &self.feed_message),
            Page::Socket => self
                .socket_inspector
                .show(ui, &mut self.messages, &self.feed_message),
            Page::Console => self.console(ui),
            Page::Settings => self.settings_panel(ui),
        }
    }
}

impl eframe::App for Workbench {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.update_state();
        if ctx.input(|input| input.viewport().close_requested()) && self.live() {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            if !self.closing {
                self.closing = true;
                if let Some(session) = &mut self.session {
                    let result = session.stop();
                    self.show_error(result);
                }
            }
        }
        if self.closing && !self.live() {
            // Let the adapter's disconnect finish before leaving the event loop.
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
        egui::CentralPanel::default()
            .frame(Frame::new().fill(BACKGROUND).inner_margin(Margin::same(13)))
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing.x = 13.0;
                ui.horizontal_top(|ui| {
                    let (status, status_color) = self.session_status();
                    let project = Path::new(&self.project_input)
                        .file_name()
                        .and_then(|name| name.to_str())
                        .unwrap_or("Flutter project");
                    ui.allocate_ui_with_layout(
                        egui::vec2(197.0, ui.available_height()),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            ui.set_width(197.0);
                            shell_ui::sidebar(ui, &mut self.page, project, status, status_color);
                        },
                    );
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        ui.take_available_width();
                        self.workspace(ui);
                    });
                });
            });
        if self.live() || self.refreshing.is_some() {
            ctx.request_repaint_after(Duration::from_millis(70));
        }
    }
}

fn setting_label(ui: &mut egui::Ui, label: &str) {
    ui.label(RichText::new(label).size(12.0).strong().color(MUTED));
}

fn main() -> eframe::Result {
    #[cfg(target_os = "macos")]
    theme::force_native_light();

    eframe::run_native(
        "Flutter Flightdeck",
        eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default()
                .with_inner_size([1280.0, 800.0])
                .with_min_inner_size([980.0, 600.0])
                .with_title_shown(false),
            ..Default::default()
        },
        Box::new(|context| Ok(Box::new(Workbench::new(context)))),
    )
}

#[cfg(test)]
mod appearance_tests {
    use super::*;

    #[test]
    fn opens_on_console() {
        assert_eq!(Page::default().title(), "Console");
    }

    #[test]
    fn toolbar_keeps_all_standard_actions_visible_at_supported_widths() {
        for width in [744.0, 1044.0] {
            let ctx = egui::Context::default();
            theme::apply(&ctx);
            let mut app = Workbench::with_settings(Settings {
                device: "device-id".into(),
                ..Settings::default()
            });
            app.devices = vec![
                serde_json::from_value(serde_json::json!({
                    "name": "iPhone 17 Pro",
                    "udid": "device-id",
                    "state": "Booted",
                    "isAvailable": true
                }))
                .unwrap(),
            ];
            let output = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(width, 600.0),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .show(ctx, |ui| app.header(ui))
                        .inner
                },
            );
            for label in [
                "iPhone 17 Pro",
                "Refresh",
                "Run",
                "Run Last Build",
                "Stop",
                "Hot Reload",
                "Hot Restart",
            ] {
                assert!(output.shapes.iter().any(|shape| {
                    matches!(&shape.shape, egui::Shape::Text(text)
                        if text.galley.text() == label && shape.clip_rect.contains_rect(text.visual_bounding_rect()))
                }), "{label} is missing or clipped at workspace width {width}");
            }
        }
    }

    #[test]
    fn workbench_uses_light_appearance_with_dark_system_input() {
        let ctx = egui::Context::default();
        theme::apply(&ctx);
        let _ = ctx.run(
            egui::RawInput {
                system_theme: Some(egui::Theme::Dark),
                ..Default::default()
            },
            |ctx| {
                assert_eq!(ctx.theme(), egui::Theme::Light);
                assert!(!ctx.style().visuals.dark_mode);
                assert_eq!(ctx.style().visuals.panel_fill, theme::BACKGROUND);
            },
        );
    }
}

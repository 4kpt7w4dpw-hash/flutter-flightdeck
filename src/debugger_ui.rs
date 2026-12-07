use crate::theme::{ACCENT, ERROR, MUTED, SUCCESS, SUCCESS_TINT, card};
use eframe::egui::{self, Color32, Margin, RichText};
use flutter_workbench::session::{Breakpoints, Session, Status};
use std::path::{Path, PathBuf};

#[derive(Default)]
pub struct Debugger {
    path: PathBuf,
    lines: Vec<String>,
    path_input: String,
    jump: Option<usize>,
}

impl Debugger {
    pub fn open(&mut self, path: &Path, line: Option<usize>) -> anyhow::Result<()> {
        let canonical = path.canonicalize()?;
        let text = std::fs::read_to_string(&canonical)?;
        self.lines = text.lines().map(|line| line.replace('\t', "  ")).collect();
        self.path_input = canonical.to_string_lossy().into_owned();
        self.path = canonical;
        self.jump = line.or(Some(1));
        Ok(())
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        project: &Path,
        points: &mut Breakpoints,
        mut session: Option<&mut Session>,
    ) -> anyhow::Result<()> {
        let mut action = None;
        let mut browse = None;
        card()
            .inner_margin(Margin::symmetric(10, 8))
            .show(ui, |ui| {
                ui.take_available_width();
                ui.horizontal(|ui| {
                    let status = session.as_ref().map(|session| session.status);
                    let paused = status == Some(Status::Paused);
                    for (label, request, enabled) in [
                        ("Pause", "pause", status == Some(Status::Running)),
                        ("Continue", "continue", paused),
                        ("Step Over", "next", paused),
                        ("Step Into", "stepIn", paused),
                        ("Step Out", "stepOut", paused),
                    ] {
                        if ui.add_enabled(enabled, egui::Button::new(label)).clicked() {
                            action = Some(request);
                        }
                    }
                });
                ui.horizontal(|ui| {
                    let edit = ui.add(
                        crate::theme::input(&mut self.path_input)
                            .desired_width((ui.available_width() - 118.0).max(120.0))
                            .font(egui::TextStyle::Monospace)
                            .hint_text("Path to a Dart source file"),
                    );
                    if edit.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter)) {
                        browse = Some(project.join(self.path_input.trim()));
                    }
                    if ui.button("Open Dart…").clicked() {
                        browse = rfd::FileDialog::new()
                            .set_directory(project)
                            .add_filter("Dart source", &["dart"])
                            .pick_file();
                    }
                });
            });
        if let (Some(action), Some(session)) = (action, session.as_deref_mut()) {
            session.motion(action)?;
        }
        if let Some(path) = browse {
            self.open(&path, None)?;
        }
        let active_line = session
            .as_ref()
            .filter(|session| session.status == Status::Paused)
            .and_then(|session| {
                session
                    .frames
                    .iter()
                    .find(|frame| frame["id"].as_i64() == session.frame)
            })
            .and_then(|frame| {
                (frame["source"]["path"].as_str().map(Path::new) == Some(self.path.as_path()))
                    .then(|| frame["line"].as_u64())
                    .flatten()
            });
        let mut toggle = None;
        let mut effects = Vec::new();
        ui.horizontal_top(|ui| {
            let editor_width = (ui.available_width() - ui.spacing().item_spacing.x) * 0.66;
            ui.allocate_ui_with_layout(
                egui::vec2(editor_width, ui.available_height()),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.set_width(editor_width);
                    card().inner_margin(Margin::symmetric(8, 9)).show(ui, |ui| {
                        ui.take_available_width();
                        let file = self
                            .path
                            .file_name()
                            .and_then(|name| name.to_str())
                            .unwrap_or("Dart source");
                        ui.label(RichText::new(file).strong().color(ACCENT));
                        ui.separator();
                        toggle = self.source(ui, points, session.as_deref(), active_line);
                    });
                },
            );
            ui.vertical(|ui| {
                card().inner_margin(Margin::same(11)).show(ui, |ui| {
                    ui.take_available_width();
                    egui::ScrollArea::vertical()
                        .id_salt("inspection")
                        .auto_shrink([false; 2])
                        .show(ui, |ui| {
                            if let Some(session) = session.as_deref() {
                                inspect(ui, session, &mut effects);
                            } else {
                                ui.heading("Call Stack");
                                ui.label(
                                    RichText::new(
                                        "Run the app and click a line number to set a breakpoint.",
                                    )
                                    .color(MUTED),
                                );
                            }
                            ui.separator();
                            ui.heading("Breakpoints");
                            if points.is_empty() {
                                ui.label(RichText::new("No breakpoints").color(MUTED));
                            }
                            for (path, lines) in points.iter() {
                                let file = path
                                    .file_name()
                                    .and_then(|name| name.to_str())
                                    .unwrap_or("Dart");
                                for line in lines {
                                    if ui.button(format!("{file}  ·  {line}")).clicked() {
                                        effects.push(Effect::Open(path.clone(), *line));
                                    }
                                }
                            }
                        });
                });
            });
        });
        if let Some(line) = toggle {
            let lines = points.entry(self.path.clone()).or_default();
            if !lines.insert(line) {
                lines.remove(&line);
            }
            if let Some(session) = session.as_deref_mut() {
                session.set_breakpoints(&self.path, lines)?;
            }
            if lines.is_empty() {
                points.remove(&self.path);
            }
        }
        for effect in effects {
            match effect {
                Effect::Frame(id) => {
                    if let Some(session) = session.as_deref_mut() {
                        session.select_frame(id)?;
                    }
                }
                Effect::Variables(reference) => {
                    if let Some(session) = session.as_deref_mut() {
                        session.load_variables(reference)?;
                    }
                }
                Effect::Open(path, line) => self.open(&path, Some(line))?,
            }
        }
        Ok(())
    }

    fn source(
        &mut self,
        ui: &mut egui::Ui,
        points: &Breakpoints,
        session: Option<&Session>,
        active_line: Option<u64>,
    ) -> Option<usize> {
        if self.lines.is_empty() {
            ui.label(RichText::new("Open a Dart file to set breakpoints.").color(MUTED));
            return None;
        }
        let row_height = 24.0;
        let mut scroll = egui::ScrollArea::both()
            .id_salt(&self.path)
            .auto_shrink([false; 2]);
        if let Some(line) = self.jump.take() {
            let stride = row_height + 1.0;
            scroll = scroll.vertical_scroll_offset(line.saturating_sub(6) as f32 * stride);
        }
        let mut toggle = None;
        ui.spacing_mut().item_spacing.y = 1.0;
        ui.spacing_mut().interact_size.y = row_height;
        ui.spacing_mut().button_padding.y = 3.0;
        scroll.show_rows(ui, row_height, self.lines.len(), |ui, rows| {
            for row in rows {
                let line = row + 1;
                let marked = points
                    .get(&self.path)
                    .is_some_and(|lines| lines.contains(&line));
                let verified = session
                    .and_then(|session| session.verified.get(&self.path))
                    .and_then(|verified| verified.get(&line))
                    .copied()
                    .unwrap_or_default();
                let current = active_line == Some(line as u64);
                let fill = if current {
                    SUCCESS_TINT
                } else {
                    Color32::TRANSPARENT
                };
                egui::Frame::new().fill(fill).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let label = format!(
                            "{} {line:>4}",
                            if marked && verified {
                                "●"
                            } else if marked {
                                "○"
                            } else {
                                " "
                            }
                        );
                        let color = if marked {
                            ERROR
                        } else if current {
                            SUCCESS
                        } else {
                            MUTED
                        };
                        let button =
                            egui::Button::new(RichText::new(label).monospace().color(color))
                                .frame(false)
                                .min_size(egui::vec2(58.0, row_height));
                        if ui.add(button).on_hover_text("Toggle breakpoint").clicked() {
                            toggle = Some(line);
                        }
                        ui.add(
                            egui::Label::new(RichText::new(&self.lines[row]).monospace())
                                .wrap_mode(egui::TextWrapMode::Extend),
                        );
                    });
                });
            }
        });
        toggle
    }
}

enum Effect {
    Frame(i64),
    Variables(i64),
    Open(PathBuf, usize),
}

fn inspect(ui: &mut egui::Ui, session: &Session, effects: &mut Vec<Effect>) {
    ui.heading("Call Stack");
    if session.status != Status::Paused {
        ui.label(RichText::new("Pause or hit a breakpoint to inspect the stack.").color(MUTED));
        return;
    }
    if let Some(thread) = session.active_thread {
        let name = session
            .threads
            .get(&thread)
            .cloned()
            .unwrap_or_else(|| format!("Isolate {thread}"));
        ui.label(RichText::new(name).color(ACCENT));
    }
    if session.frames.is_empty() {
        ui.spinner();
    }
    for frame in &session.frames {
        let Some(id) = frame["id"].as_i64() else {
            continue;
        };
        let name = frame["name"].as_str().unwrap_or("Frame");
        let file = frame["source"]["name"].as_str().unwrap_or_default();
        let line = frame["line"].as_u64().unwrap_or_default();
        if ui
            .selectable_label(session.frame == Some(id), format!("{name}  {file}:{line}"))
            .clicked()
        {
            effects.push(Effect::Frame(id));
        }
    }
    ui.separator();
    ui.heading("Variables");
    for scope in &session.scopes {
        let Some(reference) = scope["variablesReference"].as_i64() else {
            continue;
        };
        let name = scope["name"].as_str().unwrap_or("Scope");
        egui::CollapsingHeader::new(name)
            .id_salt((session.frame, reference))
            .default_open(true)
            .show(ui, |ui| variables(ui, session, reference, effects, 0));
    }
}

fn variables(
    ui: &mut egui::Ui,
    session: &Session,
    reference: i64,
    effects: &mut Vec<Effect>,
    depth: usize,
) {
    if depth > 40 {
        ui.label(RichText::new("Maximum expansion depth reached").color(MUTED));
        return;
    }
    let Some(variables) = session.values.get(&reference) else {
        effects.push(Effect::Variables(reference));
        ui.spinner();
        return;
    };
    for (index, variable) in variables.iter().enumerate() {
        let name = variable["name"].as_str().unwrap_or_default();
        let value = variable["value"].as_str().unwrap_or_default();
        let text = RichText::new(format!("{name} = {value}")).monospace();
        if let Some(child) = variable["variablesReference"].as_i64().filter(|id| *id > 0) {
            egui::CollapsingHeader::new(text)
                .id_salt((reference, index))
                .show(ui, |ui| {
                    self::variables(ui, session, child, effects, depth + 1)
                });
        } else {
            ui.add(egui::Label::new(text).selectable(true));
        }
    }
}

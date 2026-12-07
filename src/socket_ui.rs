use crate::theme::{ACCENT, BORDER, ERROR, MUTED, SELECTED, SUBTLE, SUCCESS, SURFACE, TEXT, card};
use eframe::egui::{self, Color32, Frame, Margin, RichText, Sense, Stroke, Ui, vec2};
use flutter_workbench::socket::{Connection, Direction, Message, MessageFilter};
use std::{
    collections::{BTreeMap, VecDeque},
    ops::Range,
};

const ROW_HEIGHT: f32 = 28.0;
const MESSAGE_COLUMNS: [(f32, &str); 3] = [
    (76.0, "Direction"),
    (105.0, "Logged bytes"),
    (116.0, "Time"),
];

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Tab {
    #[default]
    Messages,
    Connection,
}

struct SelectedMessage {
    id: u64,
    payload: Option<String>,
}

struct ConnectionStats<'a> {
    first: &'a str,
    last: &'a str,
    total: usize,
    sent: usize,
}

#[derive(Default)]
pub struct Inspector {
    connection: Option<Connection>,
    message: Option<SelectedMessage>,
    tab: Tab,
    direction: Option<Direction>,
    expression: String,
    filter: MessageFilter,
    filter_error: Option<String>,
    newest_first: bool,
}

impl Inspector {
    pub fn reset(&mut self) {
        self.connection = None;
        self.message = None;
        self.tab = Tab::Messages;
    }

    pub fn show(&mut self, ui: &mut Ui, messages: &mut VecDeque<Message>, status: &str) {
        ui.horizontal(|ui| {
            ui.strong("Connections");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add_enabled(!messages.is_empty(), egui::Button::new("Clear capture"))
                    .clicked()
                {
                    messages.clear();
                    self.reset();
                }
            });
        });

        let connections = summarize_connections(messages);
        if self
            .connection
            .as_ref()
            .is_none_or(|key| !connections.contains_key(key))
        {
            self.connection = messages.back().map(|message| message.connection.clone());
            self.message = None;
        }
        ui.horizontal_top(|ui| {
            let sidebar_width = (ui.available_width() * 0.26).clamp(235.0, 328.0);
            let height = ui.available_height();
            ui.allocate_ui_with_layout(
                vec2(sidebar_width, height),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.set_width(sidebar_width);
                    self.connections(ui, &connections, status);
                },
            );
            ui.separator();
            let width = ui.available_width();
            ui.vertical(|ui| {
                ui.set_width(width);
                if let Some(key) = self.connection.clone()
                    && let Some(stats) = connections.get(&key)
                {
                    self.connection_panel(ui, &key, stats, messages);
                } else {
                    ui.label(
                        RichText::new("Select a connection to inspect its messages.").color(MUTED),
                    );
                }
            });
        });
    }

    fn connections(
        &mut self,
        ui: &mut Ui,
        items: &BTreeMap<&Connection, ConnectionStats<'_>>,
        status: &str,
    ) {
        if items.is_empty() {
            let hint = if status.is_empty() {
                "Run the app to capture socket messages."
            } else {
                status
            };
            ui.label(RichText::new(hint).color(MUTED));
            return;
        }
        egui::ScrollArea::vertical()
            .id_salt("socket.connections")
            .show(ui, |ui| {
                for (&key, stats) in items {
                    let selected = self.connection.as_ref() == Some(key);
                    let response = Frame::new()
                        .fill(if selected { SELECTED } else { SURFACE })
                        .stroke(Stroke::new(
                            1.0,
                            if selected {
                                ACCENT.gamma_multiply(0.5)
                            } else {
                                BORDER
                            },
                        ))
                        .inner_margin(Margin::symmetric(9, 4))
                        .corner_radius(5)
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.strong(&key.transport);
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.label(
                                            RichText::new(stats.total.to_string())
                                                .small()
                                                .color(MUTED),
                                        );
                                    },
                                );
                            });
                            let endpoint =
                                key.endpoint.as_deref().unwrap_or("Endpoint unavailable");
                            ui.add(
                                egui::Label::new(
                                    RichText::new(endpoint).monospace().small().color(MUTED),
                                )
                                .truncate()
                                .selectable(false),
                            );
                        })
                        .response
                        .interact(Sense::click());
                    let response = if let Some(endpoint) = &key.endpoint {
                        response.on_hover_text(endpoint)
                    } else {
                        response
                    };
                    if response.clicked() && !selected {
                        self.connection = Some(key.clone());
                        self.message = None;
                        self.tab = Tab::Messages;
                    }
                }
            });
    }

    fn connection_panel(
        &mut self,
        ui: &mut Ui,
        key: &Connection,
        stats: &ConnectionStats<'_>,
        messages: &VecDeque<Message>,
    ) {
        card()
            .inner_margin(Margin::symmetric(10, 6))
            .show(ui, |ui| {
                ui.take_available_width();
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&key.transport).strong().color(ACCENT));
                    if let Some(endpoint) = &key.endpoint {
                        ui.add(egui::Label::new(RichText::new(endpoint).monospace()).truncate())
                            .on_hover_text(endpoint);
                    }
                });
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut self.tab, Tab::Messages, "Messages");
                    ui.selectable_value(&mut self.tab, Tab::Connection, "Connection");
                });
            });
        if self.tab == Tab::Connection {
            connection_details(ui, key, stats);
            return;
        }
        self.toolbar(ui);
        let mut rows: Vec<_> = messages
            .iter()
            .filter(|message| {
                &message.connection == key
                    && self.filter_error.is_none()
                    && self.filter.matches(message, self.direction)
            })
            .collect();
        if self.newest_first {
            rows.reverse();
        }
        if self
            .message
            .as_ref()
            .is_some_and(|selected| !rows.iter().any(|message| selected.id == message.id))
        {
            self.message = None;
        }
        let has_detail = self.message.is_some();
        let available = (ui.available_height() - 22.0).max(100.0);
        let table_height = if has_detail {
            (available * 0.60).max(96.0)
        } else {
            available
        };
        self.message_table(ui, key, &rows, table_height);
        if has_detail
            && let Some(selected) = &self.message
            && let Some(message) = rows.iter().find(|message| message.id == selected.id)
            && payload(
                ui,
                message,
                selected.payload.as_deref(),
                (ui.available_height() - 56.0).max(36.0),
            )
        {
            self.message = None;
        } else if !has_detail && self.message.is_some() {
            ui.ctx().request_repaint();
        }
        ui.label(
            RichText::new(format!("{} of {} messages", rows.len(), stats.total))
                .small()
                .color(MUTED),
        );
    }

    fn toolbar(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            for (direction, label) in [
                (None, "All"),
                (Some(Direction::Sent), "Sent"),
                (Some(Direction::Received), "Received"),
            ] {
                ui.selectable_value(&mut self.direction, direction, label);
            }
            if ui
                .add(
                    crate::theme::input(&mut self.expression)
                        .desired_width(ui.available_width())
                        .hint_text("Filter messages with regex"),
                )
                .changed()
            {
                match MessageFilter::compile(&self.expression) {
                    Ok(filter) => {
                        self.filter = filter;
                        self.filter_error = None;
                    }
                    Err(error) => self.filter_error = Some(error.to_string()),
                }
            }
        });
        if let Some(error) = &self.filter_error {
            ui.label(
                RichText::new("Invalid regular expression")
                    .small()
                    .color(ERROR),
            )
            .on_hover_text(error);
        }
    }

    fn message_table(
        &mut self,
        ui: &mut Ui,
        connection: &Connection,
        rows: &[&Message],
        height: f32,
    ) {
        let panel_width = ui.available_width();
        card().show(ui, |ui| {
            ui.set_width((panel_width - 2.0).max(0.0));
            ui.spacing_mut().item_spacing.y = 0.0;
            let data_width = (ui.available_width()
                - MESSAGE_COLUMNS.iter().map(|(width, _)| width).sum::<f32>()
                - 16.0)
                .max(70.0);
            Frame::new().fill(SUBTLE).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    ui.add_sized(
                        [data_width, ROW_HEIGHT],
                        egui::Label::new(RichText::new("Data").strong()).selectable(false),
                    );
                    for (index, (width, label)) in MESSAGE_COLUMNS.into_iter().enumerate() {
                        if index == 2 {
                            let label = if self.newest_first {
                                "Time (desc)"
                            } else {
                                "Time (asc)"
                            };
                            if ui
                                .add_sized(
                                    [width, ROW_HEIGHT],
                                    egui::Button::new(RichText::new(label).strong()).frame(false),
                                )
                                .clicked()
                            {
                                self.newest_first = !self.newest_first;
                            }
                        } else {
                            let response = ui.add_sized(
                                [width, ROW_HEIGHT],
                                egui::Label::new(RichText::new(label).strong()).selectable(false),
                            );
                            if index == 1 {
                                response.on_hover_text("UTF-8 bytes of the logged payload");
                            }
                        }
                    }
                });
            });
            ui.separator();
            let body_height = (height - ROW_HEIGHT).max(48.0);
            if rows.is_empty() {
                ui.allocate_ui_with_layout(
                    vec2(ui.available_width(), body_height),
                    egui::Layout::centered_and_justified(egui::Direction::TopDown),
                    |ui| {
                        ui.label(
                            RichText::new("No messages match the current filters.").color(MUTED),
                        );
                    },
                );
            } else {
                egui::ScrollArea::vertical()
                    .id_salt(("socket.messages", connection, self.newest_first))
                    .auto_shrink([false; 2])
                    .max_height(body_height)
                    .stick_to_bottom(!self.newest_first)
                    .show_rows(ui, ROW_HEIGHT, rows.len(), |ui, range| {
                        self.message_rows(ui, rows, range, data_width)
                    });
            }
        });
    }

    fn message_rows(
        &mut self,
        ui: &mut Ui,
        rows: &[&Message],
        range: Range<usize>,
        data_width: f32,
    ) {
        for index in range {
            let message = rows[index];
            let active = self
                .message
                .as_ref()
                .is_some_and(|selected| selected.id == message.id);
            let (rect, response) =
                ui.allocate_exact_size(vec2(ui.available_width(), ROW_HEIGHT), Sense::click());
            let fill = if active {
                SELECTED
            } else if response.hovered() {
                SELECTED.gamma_multiply(0.66)
            } else if index.is_multiple_of(2) {
                SURFACE
            } else {
                SUBTLE
            };
            let painter = ui.painter();
            painter.rect_filled(rect, 0, fill);
            let direction_color = if message.direction == Direction::Sent {
                ACCENT
            } else {
                SUCCESS
            };
            painter.circle_filled(
                egui::pos2(rect.left() + 12.0, rect.center().y),
                3.0,
                direction_color,
            );
            let summary = message_summary(message);
            let bytes = message
                .logged_bytes()
                .map(|bytes| format!("{bytes} B"))
                .unwrap_or_else(|| "—".into());
            let mut x = rect.left();
            for (width, text, color, left_padding) in [
                (data_width, summary.as_str(), TEXT, 22.0),
                (
                    MESSAGE_COLUMNS[0].0,
                    message.direction.label(),
                    direction_color,
                    0.0,
                ),
                (MESSAGE_COLUMNS[1].0, bytes.as_str(), MUTED, 0.0),
                (MESSAGE_COLUMNS[2].0, message.time_of_day(), MUTED, 0.0),
            ] {
                let origin = egui::pos2(x + left_padding, rect.top());
                let cell =
                    egui::Rect::from_min_size(origin, vec2(width - left_padding, rect.height()))
                        .intersect(rect);
                paint_text(painter, cell, text, color, left_padding == 0.0);
                x += width;
            }
            if response.on_hover_text(&summary).clicked() {
                self.message = Some(SelectedMessage {
                    id: message.id,
                    payload: message.pretty_payload(),
                });
            }
        }
    }
}

fn summarize_connections(
    messages: &VecDeque<Message>,
) -> BTreeMap<&Connection, ConnectionStats<'_>> {
    let mut connections = BTreeMap::new();
    for message in messages {
        let stats = connections
            .entry(&message.connection)
            .or_insert(ConnectionStats {
                first: &message.time,
                last: &message.time,
                total: 0,
                sent: 0,
            });
        stats.total += 1;
        stats.last = &message.time;
        stats.sent += usize::from(message.direction == Direction::Sent);
    }
    connections
}

fn message_summary(message: &Message) -> String {
    let payload = message.payload().unwrap_or("No payload");
    let preview: String = payload
        .chars()
        .take(220)
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let channel = message.channel.as_str();
    let mut parts = Vec::with_capacity(3);
    if !channel.is_empty() && channel != message.connection.transport {
        parts.push(channel);
    }
    if !message.operation.is_empty() {
        parts.push(&message.operation);
    }
    parts.push(&preview);
    parts.join("  ·  ")
}

fn paint_text(painter: &egui::Painter, cell: egui::Rect, text: &str, color: Color32, center: bool) {
    let painter = painter.with_clip_rect(cell);
    let mut job = egui::text::LayoutJob::simple_singleline(
        text.to_owned(),
        egui::FontId::monospace(12.0),
        color,
    );
    job.wrap.max_width = (cell.width() - 5.0).max(1.0);
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    let galley = painter.layout_job(job);
    let x = if center {
        cell.center().x - galley.size().x / 2.0
    } else {
        cell.left()
    };
    painter.galley(
        egui::pos2(x, cell.center().y - galley.size().y / 2.0),
        galley,
        color,
    );
}

fn connection_details(ui: &mut Ui, connection: &Connection, stats: &ConnectionStats<'_>) {
    let url = connection
        .endpoint
        .as_deref()
        .unwrap_or("Endpoint unavailable");
    for (key, value) in [
        ("Endpoint", url.to_owned()),
        ("Sent", stats.sent.to_string()),
        ("Received", (stats.total - stats.sent).to_string()),
        ("First message", stats.first.to_owned()),
        ("Latest message", stats.last.to_owned()),
    ] {
        ui.horizontal_top(|ui| {
            ui.add_sized(
                [115.0, 18.0],
                egui::Label::new(RichText::new(key).color(MUTED)),
            );
            ui.add(
                egui::Label::new(RichText::new(value).monospace())
                    .wrap()
                    .selectable(true),
            );
        });
    }
}

fn payload(ui: &mut Ui, message: &Message, value: Option<&str>, height: f32) -> bool {
    card()
        .inner_margin(Margin::symmetric(10, 5))
        .show(ui, |ui| {
            let mut close = false;
            ui.horizontal(|ui| {
                ui.strong("Payload");
                ui.label(RichText::new(&message.channel).small().color(MUTED));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    close = ui.small_button("Close").clicked();
                    if let Some(value) = value
                        && ui.small_button("Copy").clicked()
                    {
                        ui.ctx().copy_text(value.to_owned());
                    }
                });
            });
            egui::ScrollArea::vertical()
                .id_salt(("socket.payload", message.id))
                .max_height(height)
                .auto_shrink([false; 2])
                .show(ui, |ui| {
                    if let Some(value) = value {
                        ui.add(
                            egui::Label::new(RichText::new(value).monospace())
                                .wrap()
                                .selectable(true),
                        );
                    } else {
                        ui.label(RichText::new("No payload was logged.").color(MUTED));
                    }
                });
            close
        })
        .inner
}

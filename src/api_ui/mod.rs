mod details;
mod split;
mod timeline;

use crate::theme::{
    ACCENT, ERROR, ERROR_TINT, MUTED, PENDING, PENDING_TINT, SELECTED, SUBTLE, SUCCESS,
    SUCCESS_TINT, SURFACE, TEXT, card,
};
use eframe::egui::{self, Color32, Frame, Margin, RichText, Sense, Stroke, StrokeKind, Ui, vec2};
use flutter_workbench::api::{Filter, Request, Requests, StatusFilter};

const HEADER_HEIGHT: f32 = 29.0;
const ROW_HEIGHT: f32 = 35.0;
const COLUMN_GAP: f32 = 8.0;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Columns {
    #[default]
    Url,
    Method,
    Status,
    Domain,
    Size,
    Time,
}

impl Columns {
    const COMPACT: [Self; 3] = [Self::Url, Self::Method, Self::Status];

    const ALL: [Self; 6] = [
        Self::Url,
        Self::Method,
        Self::Status,
        Self::Domain,
        Self::Size,
        Self::Time,
    ];

    fn title(self) -> &'static str {
        match self {
            Self::Url => "URL",
            Self::Method => "Method",
            Self::Status => "Status",
            Self::Domain => "Domain",
            Self::Size => "Size",
            Self::Time => "Time",
        }
    }
}

pub struct Inspector {
    filter: String,
    status: StatusFilter,
    hide_timeline: bool,
    sort: Option<(Columns, bool)>,
    selected: Option<u64>,
    tab: details::Tab,
    request_width: f32,
    compare: details::CompareLayout,
}

impl Default for Inspector {
    fn default() -> Self {
        Self {
            filter: String::new(),
            status: StatusFilter::default(),
            hide_timeline: false,
            sort: None,
            selected: None,
            tab: details::Tab::default(),
            request_width: 0.44,
            compare: details::CompareLayout::default(),
        }
    }
}

impl Inspector {
    pub fn reset(&mut self) {
        self.selected = None;
        self.tab = details::Tab::Headers;
    }

    pub fn show(&mut self, ui: &mut Ui, requests: &mut Requests, message: &str) {
        if ui.available_height()
            >= if self.selected.is_some() {
                495.0
            } else {
                420.0
            }
        {
            capture_summary(ui, requests);
        }
        self.toolbar(ui, requests);

        let filter = Filter::parse(&self.filter);
        let mut rows: Vec<_> = requests
            .rows()
            .iter()
            .rev()
            .filter(|row| self.status.matches(row) && filter.matches(row))
            .collect();
        if let Some((column, descending)) = self.sort {
            rows.sort_by(|left, right| {
                let order = match column {
                    Columns::Url => left.url().cmp(right.url()),
                    Columns::Method => left.method().cmp(right.method()),
                    Columns::Status => left.status().cmp(&right.status()),
                    Columns::Domain => left.domain().cmp(right.domain()),
                    Columns::Size => left.response_bytes().cmp(&right.response_bytes()),
                    Columns::Time => left.duration_ms().cmp(&right.duration_ms()),
                };
                if descending { order.reverse() } else { order }
            });
        }
        if !self.hide_timeline {
            timeline::overview(ui, &rows, self.selected);
            ui.add_space(3.0);
        }

        if self
            .selected
            .is_some_and(|id| !requests.rows().iter().any(|request| request.id == id))
        {
            self.reset();
        }
        let height = (ui.available_height() - 24.0).max(92.0);
        let empty = if !rows.is_empty() || !requests.rows().is_empty() {
            "No requests match the current filters."
        } else if message.is_empty() {
            "Run the app to capture HTTP requests."
        } else {
            message
        };
        if self.selected.is_some() {
            let split_id = ui.make_persistent_id("api.request_split");
            let (mut requests_ui, mut details_ui) = split::panes(
                ui,
                split_id,
                &mut self.request_width,
                height,
                [220.0, 310.0],
            );
            self.table(&mut requests_ui, &rows, height, empty);
            if let Some(row) = self
                .selected
                .and_then(|id| requests.rows().iter().find(|row| row.id == id))
                && details::show(
                    &mut details_ui,
                    row,
                    &mut self.tab,
                    height,
                    &mut self.compare,
                )
            {
                self.reset();
            }
        } else {
            self.table(ui, &rows, height, empty);
            if self.selected.is_some() {
                ui.ctx().request_repaint();
            }
        }

        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!(
                    "{} of {} requests",
                    rows.len(),
                    requests.rows().len()
                ))
                .small()
                .color(MUTED),
            );
        });
    }

    fn toolbar(&mut self, ui: &mut Ui, requests: &mut Requests) {
        ui.horizontal(|ui| {
            for (status, label) in [
                (StatusFilter::All, "All"),
                (StatusFilter::Pending, "Pending"),
                (StatusFilter::Failed, "Failed"),
            ] {
                ui.selectable_value(&mut self.status, status, label);
            }
            let width = (ui.available_width() - 166.0).max(130.0);
            ui.add(
                crate::theme::input(&mut self.filter)
                    .desired_width(width)
                    .hint_text("Filter requests   ·   method:GET  status:4xx  domain:example.com"),
            )
            .on_hover_text("Combine URL text, method:, status: and domain: with spaces.");
            let timeline_visible = !self.hide_timeline;
            if ui.selectable_label(timeline_visible, "Timeline").clicked() {
                self.hide_timeline = !self.hide_timeline;
            }
            if ui
                .add_enabled(!requests.rows().is_empty(), egui::Button::new("Clear"))
                .clicked()
            {
                requests.clear();
                self.reset();
            }
        });
    }

    fn table(&mut self, ui: &mut Ui, rows: &[&Request], height: f32, empty: &str) {
        let width = ui.available_width();
        let columns = column_layout(width - 15.0);
        card().show(ui, |ui| {
            ui.set_width((width - 2.0).max(0.0));
            ui.spacing_mut().item_spacing.y = 0.0;
            Frame::new()
                .fill(SUBTLE)
                .inner_margin(Margin::symmetric(8, 0))
                .show(ui, |ui| {
                    self.table_header(ui, &columns);
                    ui.take_available_width();
                });
            ui.separator();
            if rows.is_empty() {
                ui.allocate_ui_with_layout(
                    vec2(ui.available_width(), height - HEADER_HEIGHT),
                    egui::Layout::centered_and_justified(egui::Direction::TopDown),
                    |ui| {
                        ui.label(RichText::new(empty).color(MUTED));
                    },
                );
                return;
            }
            egui::ScrollArea::vertical()
                .id_salt("api.requests")
                .min_scrolled_height(0.0)
                .max_height(height - HEADER_HEIGHT)
                .auto_shrink([false, false])
                .show_rows(ui, ROW_HEIGHT, rows.len(), |ui, range| {
                    for index in range {
                        let row = rows[index];
                        if request_row(ui, row, &columns, index, self.selected == Some(row.id)) {
                            if self.selected != Some(row.id) {
                                self.tab = details::Tab::Headers;
                            }
                            self.selected = Some(row.id);
                        }
                    }
                });
        });
    }

    fn table_header(&mut self, ui: &mut Ui, columns: &[(Columns, f32)]) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = COLUMN_GAP;
            for &(column, width) in columns {
                let (active, descending) = self
                    .sort
                    .filter(|(current, _)| *current == column)
                    .map_or((false, false), |(_, descending)| (true, descending));
                let text = if active {
                    format!(
                        "{} {}",
                        column.title(),
                        if descending { "(desc)" } else { "(asc)" }
                    )
                } else {
                    column.title().into()
                };
                let button = egui::Button::new(
                    RichText::new(text)
                        .color(if active { ACCENT } else { MUTED })
                        .strong(),
                )
                .frame(false)
                .min_size(vec2(width, HEADER_HEIGHT));
                let response = ui.add(button);
                let response = if column == Columns::Size {
                    response.on_hover_text("Size reported by the Content-Length response header")
                } else {
                    response
                };
                if response.clicked() {
                    self.sort = Some((column, active && !descending));
                }
            }
        });
    }
}

fn column_layout(width: f32) -> Vec<(Columns, f32)> {
    if width < 620.0 {
        let url = (width - 56.0 - 65.0 - 2.0 * COLUMN_GAP - 16.0).max(36.0);
        return Columns::COMPACT
            .into_iter()
            .zip([url, 56.0, 65.0])
            .collect();
    }
    let [method, status, size, time] = if width < 850.0 {
        [62.0, 67.0, 66.0, 69.0]
    } else {
        [72.0, 80.0, 90.0, 85.0]
    };
    let remainder = width - method - status - size - time - 5.0 * COLUMN_GAP - 16.0;
    let domain = (remainder * 0.24).clamp(90.0, 190.0);
    Columns::ALL
        .into_iter()
        .zip([remainder - domain, method, status, domain, size, time])
        .collect()
}

fn request_row(
    ui: &mut Ui,
    row: &Request,
    columns: &[(Columns, f32)],
    index: usize,
    selected: bool,
) -> bool {
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), ROW_HEIGHT), Sense::click());
    let fill = if selected {
        SELECTED
    } else if response.hovered() {
        SELECTED.gamma_multiply(0.66)
    } else if index.is_multiple_of(2) {
        SURFACE
    } else {
        SUBTLE
    };
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        painter.rect_filled(rect, 0, fill);
        if selected {
            painter.rect_stroke(
                rect.shrink(0.5),
                0,
                Stroke::new(1.0, ACCENT.gamma_multiply(0.55)),
                StrokeKind::Inside,
            );
        }
        let color = status_color(row);
        painter.circle_filled(egui::pos2(rect.min.x + 13.0, rect.center().y), 3.0, color);
        let status = row
            .status()
            .map(|code| code.to_string())
            .unwrap_or_else(|| {
                if row.pending() {
                    "Pending".into()
                } else if row.failed() {
                    "Failed".into()
                } else {
                    "—".into()
                }
            });
        let size = row
            .response_bytes()
            .map(format_bytes)
            .unwrap_or_else(|| "—".into());
        let time = row
            .duration_ms()
            .map(format_duration)
            .unwrap_or_else(|| "—".into());
        let mut x = rect.min.x + 8.0;
        for &(column, width) in columns {
            let (text, color) = match column {
                Columns::Url => (row.url(), TEXT),
                Columns::Method => (row.method(), MUTED),
                Columns::Status => (status.as_str(), color),
                Columns::Domain => (row.domain(), TEXT),
                Columns::Size => (size.as_str(), MUTED),
                Columns::Time => (time.as_str(), TEXT),
            };
            let is_url = column == Columns::Url;
            let indent = if is_url { 16.0 } else { 0.0 };
            let center = !is_url;
            let cell = egui::Rect::from_min_size(
                egui::pos2(x + indent, rect.min.y),
                vec2(width - indent, rect.height()),
            );
            let painter = painter.with_clip_rect(cell.intersect(rect));
            let mut job = egui::text::LayoutJob::simple_singleline(
                text.to_owned(),
                egui::FontId::monospace(12.0),
                color,
            );
            job.wrap.max_width = (cell.width() - 2.0).max(1.0);
            job.wrap.max_rows = if is_url { 2 } else { 1 };
            job.wrap.break_anywhere = true;
            let galley = painter.layout_job(job);
            let x_position = if center {
                cell.center().x - galley.size().x / 2.0
            } else {
                cell.min.x
            };
            painter.galley(
                egui::pos2(x_position, cell.center().y - galley.size().y / 2.0),
                galley,
                color,
            );
            x += width + COLUMN_GAP;
        }
    }
    response.on_hover_text(row.url()).clicked()
}

fn status_color(row: &Request) -> Color32 {
    if row.failed() {
        ERROR
    } else if row.pending() {
        PENDING
    } else {
        SUCCESS
    }
}

fn format_bytes(bytes: u64) -> String {
    if bytes < 1000 {
        format!("{bytes} B")
    } else {
        format!("{:.1} kB", bytes as f64 / 1000.0)
    }
}

fn format_duration(ms: u64) -> String {
    if ms < 1000 {
        format!("{ms} ms")
    } else {
        format!("{:.2} s", ms as f64 / 1000.0)
    }
}

fn capture_summary(ui: &mut Ui, requests: &Requests) {
    let total = requests.rows().len();
    let pending = requests
        .rows()
        .iter()
        .filter(|request| request.pending())
        .count();
    let failed = requests
        .rows()
        .iter()
        .filter(|request| request.failed())
        .count();
    ui.columns(4, |columns| {
        for (column, (label, value, fill, text)) in columns.iter_mut().zip([
            ("Captured", total, SELECTED, ACCENT),
            ("Succeeded", total - pending - failed, SUCCESS_TINT, SUCCESS),
            ("Pending", pending, PENDING_TINT, PENDING),
            ("Failed", failed, ERROR_TINT, ERROR),
        ]) {
            Frame::new()
                .fill(fill)
                .corner_radius(11)
                .inner_margin(Margin::symmetric(13, 8))
                .show(column, |ui| {
                    ui.take_available_width();
                    ui.spacing_mut().item_spacing.y = 1.0;
                    ui.label(RichText::new(label).size(11.0).color(text).strong());
                    ui.label(
                        RichText::new(value.to_string())
                            .size(23.0)
                            .color(text)
                            .strong(),
                    );
                });
        }
    });
}

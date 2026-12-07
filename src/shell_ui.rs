use crate::{
    Page,
    theme::{
        ACCENT, BORDER, ERROR, ERROR_TINT, MUTED, PENDING, PENDING_TINT, SELECTED, SIDEBAR, SUBTLE,
        SURFACE, TEXT, card,
    },
};
use eframe::egui::{
    self, Align2, Atom, Button, Color32, FontId, Frame, Id, Margin, Pos2, Rect, Response, RichText,
    Sense, Shape, Stroke, StrokeKind, Ui, WidgetInfo, WidgetType, pos2, vec2,
};

#[derive(Clone, Copy)]
pub enum ToolbarAction {
    Refresh,
    Run,
    RunLastBuild,
    Stop,
    HotReload,
    HotRestart,
    Continue,
}

impl ToolbarAction {
    pub fn button(self, ui: &mut Ui, enabled: bool) -> Response {
        let (label, foreground, fill) = match self {
            Self::Refresh => ("Refresh", ACCENT, None),
            Self::Run => ("Run", SURFACE, Some(ACCENT)),
            Self::RunLastBuild => ("Run Last Build", ACCENT, None),
            Self::Stop => ("Stop", ERROR, Some(ERROR_TINT)),
            Self::HotReload => ("Hot Reload", PENDING, Some(PENDING_TINT)),
            Self::HotRestart => ("Hot Restart", ACCENT, Some(SELECTED)),
            Self::Continue => ("Continue", ACCENT, Some(SELECTED)),
        };
        ui.add_enabled_ui(enabled, |ui| {
            let enabled = ui.is_enabled();
            let color = if enabled { foreground } else { MUTED };
            let icon_id = Id::new("toolbar-icon");
            let mut label = RichText::new(label).size(12.0).color(color);
            if matches!(self, Self::Run) {
                label = label.strong();
            }
            let mut button = Button::new((Atom::custom(icon_id, vec2(14.0, 14.0)), label));
            if let Some(fill) = fill.filter(|_| enabled) {
                button = button.fill(fill);
            }
            let layout = button.atom_ui(ui);
            if let Some(rect) = layout.rect(icon_id) {
                self.paint_icon(ui.painter(), rect.min, color);
            }
            layout.response
        })
        .inner
    }

    fn paint_icon(self, painter: &egui::Painter, origin: Pos2, color: Color32) {
        let point = |x, y| origin + vec2(x, y);
        let stroke = Stroke::new(1.35, color);
        match self {
            Self::Run | Self::Continue => {
                painter.add(Shape::convex_polygon(
                    vec![point(4.0, 2.0), point(12.0, 7.0), point(4.0, 12.0)],
                    color,
                    Stroke::NONE,
                ));
            }
            Self::Stop => {
                painter.rect_filled(
                    Rect::from_min_max(point(3.0, 3.0), point(11.0, 11.0)),
                    1,
                    color,
                );
            }
            Self::HotReload => {
                painter.add(Shape::line(
                    vec![
                        point(8.5, 1.0),
                        point(3.5, 7.5),
                        point(7.4, 7.5),
                        point(5.5, 13.0),
                        point(11.0, 6.0),
                        point(7.0, 6.0),
                        point(8.5, 1.0),
                    ],
                    stroke,
                ));
            }
            Self::RunLastBuild => {
                painter.rect_stroke(
                    Rect::from_min_max(point(2.0, 3.0), point(12.0, 12.0)),
                    2,
                    stroke,
                    StrokeKind::Inside,
                );
                painter.line_segment([point(2.5, 5.5), point(11.5, 5.5)], stroke);
                painter.line_segment([point(6.0, 7.5), point(8.0, 7.5)], stroke);
            }
            Self::Refresh | Self::HotRestart => {
                let arc = (0..=16)
                    .map(|segment| {
                        let angle = (20.0_f32 + segment as f32 * 20.0).to_radians();
                        point(7.0 + 4.8 * angle.cos(), 7.0 + 4.8 * angle.sin())
                    })
                    .collect();
                painter.add(Shape::line(arc, stroke));
                painter.add(Shape::line(
                    vec![point(11.6, 2.0), point(11.6, 5.6), point(8.1, 5.6)],
                    stroke,
                ));
            }
        }
    }
}

pub fn simulator_icon(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(26.0, 30.0), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect.shrink2(vec2(0.0, 2.0)), 7, SELECTED);
    painter.rect_stroke(
        Rect::from_center_size(rect.center(), vec2(9.0, 15.0)),
        2,
        Stroke::new(1.35, ACCENT),
        StrokeKind::Inside,
    );
    painter.circle_filled(rect.center() + vec2(0.0, 4.5), 0.8, ACCENT);
}

pub fn sidebar(ui: &mut Ui, page: &mut Page, project: &str, status: &str, status_color: Color32) {
    let width = ui.available_width();
    let height = ui.available_height();
    card()
        .fill(SIDEBAR)
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.set_min_size(vec2((width - 22.0).max(0.0), (height - 22.0).max(0.0)));
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(vec2(32.0, 32.0), Sense::hover());
                ui.painter().rect_filled(rect, 9, ACCENT);
                let origin = rect.center() - vec2(8.0, 8.0);
                let stroke = Stroke::new(1.6, SURFACE);
                ui.painter()
                    .line_segment([origin + vec2(1.0, 8.0), origin + vec2(8.0, 1.0)], stroke);
                ui.painter()
                    .line_segment([origin + vec2(8.0, 1.0), origin + vec2(15.0, 8.0)], stroke);
                ui.painter()
                    .line_segment([origin + vec2(1.0, 8.0), origin + vec2(8.0, 15.0)], stroke);
                ui.painter()
                    .line_segment([origin + vec2(8.0, 15.0), origin + vec2(15.0, 8.0)], stroke);
                ui.painter().circle_filled(rect.center(), 2.0, SURFACE);
                ui.label(RichText::new("Flutter Flightdeck").strong().size(14.0));
            });
            ui.add_space(14.0);
            ui.spacing_mut().item_spacing.y = 4.0;
            for (destination, title) in [
                (Page::Api, "API"),
                (Page::Socket, "Socket"),
                (Page::Console, "Console"),
            ] {
                if nav_row(ui, destination, title, *page == destination) {
                    *page = destination;
                }
            }
            ui.add_space(7.0);
            ui.separator();
            ui.add_space(5.0);
            if nav_row(ui, Page::Settings, "Settings", *page == Page::Settings) {
                *page = Page::Settings;
            }
            ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
                Frame::new()
                    .fill(SURFACE)
                    .stroke(Stroke::new(1.0, BORDER))
                    .corner_radius(9)
                    .inner_margin(Margin::same(9))
                    .show(ui, |ui| {
                        ui.take_available_width();
                        ui.add(
                            egui::Label::new(RichText::new(project).small().color(MUTED))
                                .truncate(),
                        );
                        ui.horizontal(|ui| {
                            let (rect, _) = ui.allocate_exact_size(vec2(7.0, 12.0), Sense::hover());
                            ui.painter().circle_filled(rect.center(), 3.5, status_color);
                            ui.label(RichText::new(status).strong().size(12.0));
                        });
                    });
            });
        });
}

fn nav_row(ui: &mut Ui, page: Page, name: &str, selected: bool) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::click());
    response
        .widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, true, selected, name));
    if selected || response.hovered() {
        ui.painter()
            .rect_filled(rect, 8, if selected { SELECTED } else { SUBTLE });
    }
    let origin = pos2(rect.left() + 11.0, rect.center().y - 8.0);
    icon(ui.painter(), page, origin);
    ui.painter().text(
        pos2(rect.left() + 39.0, rect.center().y),
        Align2::LEFT_CENTER,
        name,
        FontId::proportional(13.0),
        if selected { ACCENT } else { TEXT },
    );
    response.clicked()
}

fn icon(painter: &egui::Painter, page: Page, origin: Pos2) {
    let stroke = Stroke::new(1.45, ACCENT);
    let point = |x, y| origin + vec2(x, y);
    let line = |from, to| painter.line_segment([from, to], stroke);
    let outline =
        |from, to| painter.rect_stroke(Rect::from_min_max(from, to), 2, stroke, StrokeKind::Inside);
    match page {
        Page::Api => {
            outline(point(1.0, 2.0), point(16.0, 15.0));
            line(point(4.0, 6.0), point(13.0, 6.0));
            line(point(4.0, 9.0), point(13.0, 9.0));
            line(point(4.0, 12.0), point(10.0, 12.0));
        }
        Page::Socket => {
            line(point(2.0, 5.0), point(14.0, 5.0));
            line(point(11.0, 2.0), point(14.0, 5.0));
            line(point(11.0, 8.0), point(14.0, 5.0));
            line(point(14.0, 12.0), point(2.0, 12.0));
            line(point(5.0, 9.0), point(2.0, 12.0));
            line(point(5.0, 15.0), point(2.0, 12.0));
        }
        Page::Console => {
            outline(point(1.0, 2.0), point(16.0, 15.0));
            line(point(4.0, 6.0), point(7.0, 8.5));
            line(point(4.0, 11.0), point(7.0, 8.5));
            line(point(9.0, 11.0), point(13.0, 11.0));
        }
        Page::Settings => {
            for (y, x) in [(4.0, 6.0), (8.5, 11.0), (13.0, 7.5)] {
                line(point(2.0, y), point(15.0, y));
                painter.circle_filled(point(x, y), 2.0, SIDEBAR);
                painter.circle_stroke(point(x, y), 1.8, stroke);
            }
        }
    }
}

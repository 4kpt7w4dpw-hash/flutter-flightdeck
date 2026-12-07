use super::{format_duration, status_color};
use crate::theme::{ACCENT, BORDER, CARD_RADIUS, MUTED, SURFACE, TEXT};
use eframe::egui::{self, Color32, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use flutter_workbench::api::Request;

pub fn overview(ui: &mut Ui, rows: &[&Request], selected: Option<u64>) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 95.0), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect(
        rect,
        CARD_RADIUS,
        SURFACE,
        Stroke::new(1.0, BORDER),
        StrokeKind::Inside,
    );
    let chart = Rect::from_min_max(rect.min + vec2(13.0, 35.0), rect.max - vec2(13.0, 9.0));
    painter.text(
        rect.min + vec2(12.0, 8.0),
        egui::Align2::LEFT_TOP,
        "Request timeline",
        egui::FontId::proportional(13.0),
        TEXT,
    );

    let extent = rows
        .iter()
        .filter_map(|row| Some((row.start_ms()?, end(row)?)))
        .fold(None, |extent: Option<(u64, u64)>, (start, end)| {
            Some(extent.map_or((start, end), |(first, last)| {
                (first.min(start), last.max(end))
            }))
        });
    let Some((first, last)) = extent else {
        painter.text(
            chart.center(),
            egui::Align2::CENTER_CENTER,
            "Captured requests appear here",
            egui::FontId::proportional(12.0),
            MUTED,
        );
        return;
    };
    let span = last.saturating_sub(first).max(100);
    let target_ticks = (chart.width() / 110.0).clamp(2.0, 14.0);
    let step = tick_step(span as f64 / f64::from(target_ticks));
    let max = span.div_ceil(step) * step;
    let x = |ms: u64| chart.left() + chart.width() * (ms as f64 / max as f64) as f32;
    for tick in (0..=max).step_by(step as usize) {
        let x = x(tick);
        painter.line_segment(
            [pos2(x, chart.top()), pos2(x, chart.bottom())],
            Stroke::new(1.0, BORDER),
        );
        let align = if tick == max {
            egui::Align2::RIGHT_TOP
        } else {
            egui::Align2::LEFT_TOP
        };
        painter.text(
            pos2(x, chart.top() - 12.0),
            align,
            format_duration(tick),
            egui::FontId::monospace(10.0),
            MUTED,
        );
    }

    let painter = painter.with_clip_rect(chart);
    let mut active = None;
    for row in rows {
        let Some(start) = row.start_ms() else {
            continue;
        };
        let finish = end(row).unwrap_or(start);
        let y = chart.top() + 5.0 + (row.id % 6) as f32 * 8.0;
        let points = [
            Pos2::new(x(start.saturating_sub(first)), y),
            Pos2::new(x(finish.saturating_sub(first)), y),
        ];
        if selected == Some(row.id) {
            active = Some(points);
        } else {
            bar(
                &painter,
                points,
                status_color(row).lerp_to_gamma(SURFACE, 0.22),
                3.0,
            );
        }
    }
    if let Some(points) = active {
        bar(&painter, points, ACCENT, 5.0);
    }
}

fn end(row: &Request) -> Option<u64> {
    let start = row.start_ms()?;
    Some(
        row.duration_ms()
            .and_then(|duration| start.checked_add(duration))
            .or(row.end_ms())
            .unwrap_or(start)
            .max(start),
    )
}

fn bar(painter: &egui::Painter, [start, mut end]: [Pos2; 2], color: Color32, width: f32) {
    end.x = end.x.max(start.x + 3.0);
    painter.line_segment([start, end], Stroke::new(width, color));
}

fn tick_step(target: f64) -> u64 {
    let magnitude = 10_f64.powf(target.log10().floor());
    (magnitude
        * [1.0, 2.0, 5.0, 10.0]
            .into_iter()
            .find(|&step| magnitude * step >= target)
            .unwrap_or(10.0))
    .max(1.0) as u64
}

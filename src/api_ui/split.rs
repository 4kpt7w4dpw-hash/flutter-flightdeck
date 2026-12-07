use crate::theme::{ACCENT, BORDER, MUTED, SELECTED};
use eframe::egui::{Align, CursorIcon, Id, Layout, Rect, Sense, Stroke, Ui, UiBuilder, pos2, vec2};

const GUTTER: f32 = 12.0;

pub(super) fn panes(
    ui: &mut Ui,
    id: Id,
    fraction: &mut f32,
    height: f32,
    minimum: [f32; 2],
) -> (Ui, Ui) {
    let (area, _) =
        ui.allocate_exact_size(vec2(ui.available_width(), height.max(0.0)), Sense::hover());
    let usable = (area.width() - GUTTER).max(0.0);
    let mut left = left_width(usable, *fraction, minimum);
    let grip = |left| {
        Rect::from_min_size(
            pos2(area.left() + left, area.top()),
            vec2(GUTTER, area.height()),
        )
    };
    // Register the handle before the panes so scrollable content never covers its hit area.
    let response = ui
        .interact(grip(left), id, Sense::drag())
        .on_hover_cursor(CursorIcon::ResizeHorizontal)
        .on_hover_text("Drag to resize");
    if (response.dragged() || response.drag_stopped())
        && usable > 0.0
        && let Some(pointer) = ui.input(|input| input.pointer.latest_pos())
    {
        let position = (pointer.x - area.left() - GUTTER / 2.0) / usable;
        left = left_width(usable, position, minimum);
        *fraction = left / usable;
    }
    let handle = grip(left);
    let painter = ui.painter();
    let active = response.hovered() || response.dragged();
    if active {
        painter.rect_filled(handle, 4, SELECTED);
    }
    painter.vline(
        handle.center().x,
        handle.y_range(),
        Stroke::new(1.0, BORDER),
    );
    for offset in [-4.0, 0.0, 4.0] {
        painter.circle_filled(
            handle.center() + vec2(0.0, offset),
            1.4,
            if active { ACCENT } else { MUTED },
        );
    }

    let make_pane = |ui: &mut Ui, rect: Rect, side| {
        let mut pane = ui.new_child(
            UiBuilder::new()
                .id_salt(id.with(side))
                .max_rect(rect)
                .layout(Layout::top_down(Align::Min)),
        );
        pane.set_clip_rect(rect.intersect(ui.clip_rect()));
        pane
    };
    let left = Rect::from_min_max(area.min, pos2(handle.left(), area.bottom()));
    let right = Rect::from_min_max(pos2(handle.right(), area.top()), area.max);
    (make_pane(ui, left, "left"), make_pane(ui, right, "right"))
}

pub(super) fn pane_height(ui: &mut Ui, fraction: &mut f32) -> f32 {
    let area = ui.available_rect_before_wrap();
    let usable = (area.height() - GUTTER).max(0.0);
    let minimum = 72.0_f32.min(usable);
    let mut height = (usable * *fraction).clamp(minimum, usable);
    let grip = |height| {
        Rect::from_min_size(
            pos2(area.left(), area.top() + height),
            vec2(area.width(), GUTTER),
        )
    };
    let response = ui
        .interact(grip(height), ui.make_persistent_id("height"), Sense::drag())
        .on_hover_cursor(CursorIcon::ResizeVertical)
        .on_hover_text("Drag to resize height");
    if (response.dragged() || response.drag_stopped())
        && usable > 0.0
        && let Some(pointer) = ui.input(|input| input.pointer.latest_pos())
    {
        height = (pointer.y - area.top() - GUTTER / 2.0).clamp(minimum, usable);
        *fraction = height / usable;
    }
    let handle = grip(height);
    let painter = ui.painter();
    let active = response.hovered() || response.dragged();
    if active {
        painter.rect_filled(handle, 4, SELECTED);
    }
    painter.hline(
        handle.x_range(),
        handle.center().y,
        Stroke::new(1.0, BORDER),
    );
    for offset in [-4.0, 0.0, 4.0] {
        painter.circle_filled(
            handle.center() + vec2(offset, 0.0),
            1.4,
            if active { ACCENT } else { MUTED },
        );
    }
    height
}

fn left_width(usable: f32, fraction: f32, minimum: [f32; 2]) -> f32 {
    let [left, right] = minimum.map(|min| min.min(usable * 0.5));
    (usable * fraction).clamp(left, usable - right)
}

#[cfg(test)]
mod tests {
    use super::left_width;

    #[test]
    fn clamps_drag_and_keeps_both_panes_visible_at_small_sizes() {
        assert_eq!(left_width(800.0, 0.45, [220.0, 310.0]), 360.0);
        assert_eq!(left_width(800.0, -0.4, [220.0, 310.0]), 220.0);
        assert_eq!(left_width(800.0, 1.4, [220.0, 310.0]), 490.0);
        assert_eq!(left_width(300.0, 0.8, [220.0, 310.0]), 150.0);
    }

    #[test]
    fn applies_the_final_pointer_position_when_dragging_ends() {
        use eframe::egui::{
            CentralPanel, Context, Event, Id, Modifiers, PointerButton, RawInput, Rect, pos2, vec2,
        };
        let ctx = Context::default();
        let mut fraction = 0.5;
        let start = pos2(400.0, 80.0);
        let finish = pos2(562.0, 80.0);
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        for events in [
            vec![Event::PointerMoved(start)],
            vec![button(start, true)],
            vec![Event::PointerMoved(finish), button(finish, false)],
        ] {
            let _ = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 500.0))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        super::panes(
                            ui,
                            Id::new("test-split"),
                            &mut fraction,
                            200.0,
                            [100.0, 100.0],
                        );
                    });
                },
            );
        }
        assert!(fraction > 0.68, "Drag left the divider at {fraction}");
    }

    #[test]
    fn dragging_one_pane_bottom_preserves_the_other_pane_height() {
        use eframe::egui::{
            CentralPanel, Context, Event, Id, Modifiers, PointerButton, RawInput, Rect, pos2, vec2,
        };
        let ctx = Context::default();
        let mut width = 0.5;
        let mut request_height = 1.0;
        let mut response_height = 1.0;
        let mut heights = [0.0; 2];
        let start = pos2(180.0, 202.0);
        let finish = pos2(180.0, 130.0);
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        for events in [
            vec![Event::PointerMoved(start)],
            vec![button(start, true)],
            vec![Event::PointerMoved(finish), button(finish, false)],
        ] {
            let _ = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 500.0))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        let (mut request, mut response) = super::panes(
                            ui,
                            Id::new("test-compare"),
                            &mut width,
                            200.0,
                            [100.0, 100.0],
                        );
                        heights = [
                            super::pane_height(&mut request, &mut request_height),
                            super::pane_height(&mut response, &mut response_height),
                        ];
                    });
                },
            );
        }
        assert_eq!(heights, [116.0, 188.0]);
        assert_eq!(width, 0.5);
    }
}

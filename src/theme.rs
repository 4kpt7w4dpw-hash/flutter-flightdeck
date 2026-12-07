use eframe::egui::{
    self, Color32, Context, CornerRadius, FontId, Frame, Margin, Stroke, TextStyle,
};

pub const BACKGROUND: Color32 = Color32::from_rgb(237, 241, 247);
pub const SIDEBAR: Color32 = Color32::from_rgb(247, 249, 253);
pub const SURFACE: Color32 = Color32::WHITE;
pub const SUBTLE: Color32 = Color32::from_rgb(245, 247, 250);
pub const BORDER: Color32 = Color32::from_rgb(220, 227, 238);
pub const TEXT: Color32 = Color32::from_rgb(32, 40, 56);
pub const MUTED: Color32 = Color32::from_rgb(86, 101, 123);
pub const ACCENT: Color32 = Color32::from_rgb(21, 91, 184);
pub const SELECTED: Color32 = Color32::from_rgb(227, 239, 255);
pub const SUCCESS: Color32 = Color32::from_rgb(34, 122, 84);
pub const SUCCESS_TINT: Color32 = Color32::from_rgb(230, 246, 237);
pub const PENDING: Color32 = Color32::from_rgb(141, 83, 25);
pub const PENDING_TINT: Color32 = Color32::from_rgb(255, 245, 221);
pub const ERROR: Color32 = Color32::from_rgb(178, 53, 77);
pub const ERROR_TINT: Color32 = Color32::from_rgb(253, 237, 241);
pub const CARD_RADIUS: u8 = 13;

pub fn apply(ctx: &Context) {
    ctx.set_theme(egui::ThemePreference::Light);
    let mut visuals = egui::Visuals::light();
    visuals.panel_fill = BACKGROUND;
    visuals.window_fill = SURFACE;
    visuals.window_stroke = Stroke::new(1.0, BORDER);
    visuals.window_corner_radius = CornerRadius::same(CARD_RADIUS);
    visuals.menu_corner_radius = CornerRadius::same(9);
    visuals.extreme_bg_color = SURFACE;
    visuals.faint_bg_color = SUBTLE;
    visuals.selection.bg_fill = SELECTED;
    visuals.selection.stroke = Stroke::new(1.0, ACCENT);
    visuals.hyperlink_color = ACCENT;
    visuals.warn_fg_color = PENDING;
    visuals.error_fg_color = ERROR;
    visuals.window_shadow.color = Color32::from_black_alpha(24);
    for widget in [
        &mut visuals.widgets.noninteractive,
        &mut visuals.widgets.inactive,
        &mut visuals.widgets.hovered,
        &mut visuals.widgets.active,
        &mut visuals.widgets.open,
    ] {
        widget.corner_radius = CornerRadius::same(8);
        widget.fg_stroke.color = TEXT;
        widget.bg_stroke = Stroke::new(1.0, BORDER);
        widget.expansion = 0.0;
    }
    visuals.widgets.inactive.bg_fill = SURFACE;
    visuals.widgets.inactive.weak_bg_fill = SURFACE;
    visuals.widgets.hovered.bg_fill = SUBTLE;
    visuals.widgets.hovered.weak_bg_fill = SUBTLE;
    visuals.widgets.active.bg_fill = SELECTED;
    visuals.widgets.active.weak_bg_fill = SELECTED;
    visuals.widgets.active.bg_stroke.color = ACCENT;
    visuals.widgets.open.bg_fill = SELECTED;
    visuals.widgets.open.weak_bg_fill = SELECTED;
    ctx.set_visuals_of(egui::Theme::Light, visuals);
    ctx.style_mut_of(egui::Theme::Light, |style| {
        style.spacing.item_spacing = egui::vec2(8.0, 8.0);
        style.spacing.button_padding = egui::vec2(10.0, 5.0);
        style.spacing.interact_size.y = 26.0;
        style
            .text_styles
            .insert(TextStyle::Small, FontId::proportional(11.0));
        style
            .text_styles
            .insert(TextStyle::Body, FontId::proportional(13.0));
        style
            .text_styles
            .insert(TextStyle::Button, FontId::proportional(13.0));
        style
            .text_styles
            .insert(TextStyle::Monospace, FontId::monospace(12.0));
        style
            .text_styles
            .insert(TextStyle::Heading, FontId::proportional(18.0));
    });
}

pub fn card() -> Frame {
    Frame::new()
        .fill(SURFACE)
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(CARD_RADIUS)
}

pub fn banner(fill: Color32) -> Frame {
    Frame::new()
        .fill(fill)
        .corner_radius(9)
        .inner_margin(Margin::symmetric(11, 7))
}

#[cfg(target_os = "macos")]
pub fn force_native_light() {
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSAppearance, NSAppearanceNameAqua, NSApplication};

    if let Some(main_thread) = MainThreadMarker::new() {
        // AppKit exposes the system Aqua name as an immutable global NSString.
        let aqua = unsafe { NSAppearanceNameAqua };
        if let Some(appearance) = NSAppearance::appearanceNamed(aqua) {
            NSApplication::sharedApplication(main_thread).setAppearance(Some(&appearance));
        }
    }
}

pub fn input(value: &mut String) -> egui::TextEdit<'_> {
    egui::TextEdit::singleline(value).margin(Margin::symmetric(8, 5))
}

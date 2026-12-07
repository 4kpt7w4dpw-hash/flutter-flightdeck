use super::{format_duration, split, status_color};
use crate::theme::{ACCENT, ERROR, MUTED, SUBTLE, TEXT, card};
use eframe::egui::{self, Frame, Margin, RichText, Ui};
use flutter_workbench::api::Request;
use serde_json::Value;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Headers,
    Payload,
    Response,
    Compare,
    Timing,
}

pub struct CompareLayout {
    width: f32,
    request_height: f32,
    response_height: f32,
}

impl Default for CompareLayout {
    fn default() -> Self {
        Self {
            width: 0.5,
            request_height: 1.0,
            response_height: 1.0,
        }
    }
}

pub fn show(
    ui: &mut Ui,
    row: &Request,
    tab: &mut Tab,
    height: f32,
    compare: &mut CompareLayout,
) -> bool {
    let width = ui.available_width();
    card()
        .show(ui, |ui| {
            ui.set_width((width - 2.0).max(0.0));
            let mut close = false;
            let header = Frame::new()
                .fill(SUBTLE)
                .inner_margin(Margin::symmetric(11, 5))
                .show(ui, |ui| {
                    let copy_id = ui.make_persistent_id(("copy-curl", row.id));
                    let now = ui.input(|input| input.time);
                    let mut copied = ui
                        .data(|data| data.get_temp::<(f64, Result<(), &'static str>)>(copy_id))
                        .filter(|(expires, _)| *expires > now)
                        .map(|(_, result)| result);
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new(row.method())
                                .monospace()
                                .color(ACCENT)
                                .strong(),
                        );
                        let status =
                            row.status()
                                .map(|code| code.to_string())
                                .unwrap_or_else(|| {
                                    if row.pending() {
                                        "Pending".into()
                                    } else {
                                        "Failed".into()
                                    }
                                });
                        ui.label(RichText::new(status).monospace().color(status_color(row)));
                        if ui.button("Copy URL").clicked() {
                            ui.ctx().copy_text(row.url().to_owned());
                        }
                        let label = if copied == Some(Ok(())) {
                            "cURL Copied"
                        } else {
                            "Copy cURL"
                        };
                        if ui
                            .button(label)
                            .on_hover_text("Copy the request as a cURL command")
                            .clicked()
                        {
                            let result = row
                                .curl_command()
                                .map(|command| ui.ctx().copy_text(command));
                            let duration =
                                std::time::Duration::from_secs(if result.is_ok() { 2 } else { 6 });
                            ui.data_mut(|data| {
                                data.insert_temp(copy_id, (now + duration.as_secs_f64(), result))
                            });
                            ui.ctx().request_repaint_after(duration);
                            copied = Some(result);
                        }
                        close = ui
                            .button("Close")
                            .on_hover_text("Close request details")
                            .clicked();
                    });
                    ui.add(egui::Label::new(RichText::new(row.url()).monospace()).truncate())
                        .on_hover_text(row.url());
                    if let Some(Err(message)) = copied {
                        ui.colored_label(ERROR, message);
                    }
                    ui.horizontal_wrapped(|ui| {
                        for (value, name) in [
                            (Tab::Headers, "Headers"),
                            (Tab::Payload, "Payload"),
                            (Tab::Response, "Response"),
                            (Tab::Compare, "Compare"),
                            (Tab::Timing, "Timing"),
                        ] {
                            ui.selectable_value(tab, value, name);
                        }
                    });
                });
            ui.separator();
            Frame::new()
                .inner_margin(Margin::symmetric(10, 0))
                .show(ui, |ui| {
                    let height = (height - header.response.rect.height() - 12.0).max(45.0);
                    if *tab == Tab::Compare {
                        let id = ui.make_persistent_id("api.compare_split");
                        let (mut request_ui, mut response_ui) =
                            split::panes(ui, id, &mut compare.width, height, [105.0, 105.0]);
                        let request_height =
                            split::pane_height(&mut request_ui, &mut compare.request_height);
                        let response_height =
                            split::pane_height(&mut response_ui, &mut compare.response_height);
                        scroll_tab(
                            &mut request_ui,
                            row,
                            Tab::Payload,
                            request_height,
                            Some("Request"),
                        );
                        scroll_tab(
                            &mut response_ui,
                            row,
                            Tab::Response,
                            response_height,
                            Some("Response"),
                        );
                    } else {
                        scroll_tab(ui, row, *tab, height, None);
                    }
                });
            close
        })
        .inner
}

fn scroll_tab(ui: &mut Ui, row: &Request, tab: Tab, height: f32, heading: Option<&str>) {
    let bottom = ui.cursor().top() + height;
    if let Some(heading) = heading {
        ui.heading(heading);
    }
    let body_height = (bottom - ui.cursor().top()).max(0.0);
    let scroll = egui::ScrollArea::vertical()
        .id_salt(("api.details", row.id, tab as u8))
        .max_height(body_height)
        .auto_shrink([false, false]);
    let scroll = if heading.is_some() {
        scroll.min_scrolled_height(0.0)
    } else {
        scroll
    };
    scroll.show(ui, |ui| render_tab(ui, row, tab));
}

fn render_tab(ui: &mut Ui, row: &Request, tab: Tab) {
    ui.add_space(4.0);
    match tab {
        Tab::Headers => {
            ui.strong("General");
            field(ui, "Request URL", row.url());
            field(ui, "Request method", row.method());
            if let Some(status) = row.status() {
                field(ui, "Status code", &status.to_string());
            }
            header_section(ui, "Request headers", row.request_headers());
            header_section(ui, "Response headers", row.response_headers());
        }
        Tab::Payload => {
            let request = row.request_fields();
            let query = request
                .and_then(|fields| fields.get("query"))
                .filter(|query| query.as_object().is_some_and(|query| !query.is_empty()));
            let body = row.request_body();
            code_section(ui, "Query parameters", query);
            code_section(ui, "Request body", body);
            if query.is_none() && body.is_none() {
                ui.label(RichText::new("No request payload was logged.").color(MUTED));
            }
        }
        Tab::Response => {
            if let Some(error) = row.error() {
                ui.label(RichText::new(error).color(ERROR));
            }
            code_section(ui, "Response body", row.response_body());
            if row.response_body().is_none() && row.error().is_none() {
                let hint = if row.pending() {
                    "Waiting for response."
                } else {
                    "No response body was logged."
                };
                ui.label(RichText::new(hint).color(MUTED));
            }
        }
        Tab::Compare => {}
        Tab::Timing => {
            if let Some(start) = row.started_at() {
                field(ui, "Started", start);
            }
            if let Some(end) = row.finished_at() {
                field(ui, "Finished", end);
            }
            if let Some(duration) = row.duration_ms() {
                field(ui, "Total duration", &format_duration(duration));
            } else {
                ui.label(
                    RichText::new(if row.pending() {
                        "Request in progress."
                    } else {
                        "No duration was logged."
                    })
                    .color(MUTED),
                );
            }
        }
    }
}

fn header_section(ui: &mut Ui, title: &str, headers: Option<&Value>) {
    ui.separator();
    ui.strong(title);
    if let Some(headers) = headers
        .and_then(Value::as_object)
        .filter(|headers| !headers.is_empty())
    {
        for (key, value) in headers {
            let text = match value {
                Value::Array(values) => values
                    .iter()
                    .map(display_value)
                    .collect::<Vec<_>>()
                    .join(", "),
                _ => display_value(value),
            };
            field(ui, key, &text);
        }
    } else {
        ui.label(RichText::new("No headers logged.").color(MUTED));
    }
}

fn field(ui: &mut Ui, label: &str, value: &str) {
    ui.horizontal_top(|ui| {
        ui.add_sized(
            [(ui.available_width() * 0.34).clamp(72.0, 148.0), 18.0],
            egui::Label::new(RichText::new(label).color(MUTED)).truncate(),
        );
        ui.add(
            egui::Label::new(RichText::new(value).monospace().color(TEXT))
                .wrap()
                .selectable(true),
        );
    });
}

fn code_section(ui: &mut Ui, title: &str, value: Option<&Value>) {
    if let Some(value) = value {
        let text = display_value(value);
        ui.horizontal_wrapped(|ui| {
            ui.strong(title);
            if ui.small_button("Copy").clicked() {
                ui.ctx().copy_text(text.clone());
            }
        });
        ui.add(
            egui::Label::new(RichText::new(text).monospace())
                .wrap()
                .selectable(true),
        );
    }
}

fn display_value(value: &Value) -> String {
    value
        .as_str()
        .map(str::to_owned)
        .unwrap_or_else(|| serde_json::to_string_pretty(value).unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{
        Event, Modifiers, OutputCommand, PointerButton, RawInput, Rect, pos2, vec2,
    };
    use flutter_workbench::{api::Requests, network};

    #[test]
    fn clicking_copy_curl_copies_the_selected_request() {
        let mut requests = Requests::default();
        requests.push(1, network::Event::parse(r#"2026-12-07 10:00:00: [HTTP Request] {"method":"GET","url":"https://example.com/v1?limit=5"}"#).unwrap());
        let request = &requests.rows()[0];
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx);
        let mut tab = Tab::Compare;
        let mut compare = CompareLayout::default();
        let mut frame = |events| {
            ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(326.0, 540.0))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .show(ctx, |ui| show(ui, request, &mut tab, 500.0, &mut compare));
                },
            )
        };

        let position = frame(vec![])
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text() == "Copy cURL" => {
                    Some(text.visual_bounding_rect().center())
                }
                _ => None,
            })
            .expect("Copy cURL is visible in Compare");
        let button = |pressed| Event::PointerButton {
            pos: position,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        frame(vec![Event::PointerMoved(position), button(true)]);
        let output = frame(vec![button(false)]);
        assert!(
            output
                .platform_output
                .commands
                .contains(&OutputCommand::CopyText(
                    "curl --globoff --request 'GET' --url 'https://example.com/v1?limit=5'"
                        .to_owned(),
                ))
        );
    }
}

use crate::own::Drawn as _;
use crate::own::Spot;

use super::{Align2, CUSTOM, Color32, Rect, Reg, Tokens, TomaApp, Value, json, pos2};

// ---------------------------------------------------------------------------------------------
// left: destinations + queue
// ---------------------------------------------------------------------------------------------

pub(super) fn queue_column(app: &mut TomaApp, ui: &mut egui::Ui, rect: Rect) {
    let t = app.tokens;
    let mut reg = Reg::default();
    let p = ui.painter();
    let qtop = rect.min.y + 16.0;
    let n = app.session.export_queue.items.len();
    p.text(pos2(rect.min.x + 16.0, qtop), Align2::LEFT_CENTER, tlf!("Queue ({n})", n), Tokens::semibold(14.0), t.text);
    let body = Rect::from_min_max(pos2(rect.min.x + 16.0, qtop + 16.0), pos2(rect.max.x - 16.0, rect.max.y - 40.0));
    let items: Vec<Value> = app.session.execute("export.queue.list", json!({})).ok().and_then(|v| v["items"].as_array().cloned()).unwrap_or_default();
    let now = app.now();
    let encoding: std::collections::HashMap<u64, String> = items
        .iter()
        .filter(|it| it["status"] == "encoding")
        .map(|it| {
            let id = it["id"].as_u64().unwrap_or(0);
            let text = app.steady_texts.get(&format!("queue.{id}"), now, || {
                tlf!("Encoding {n}%", n = format!("{:.0}", it["progress"].as_f64().unwrap_or(0.0) * 100.0)) + &crate::panels::eta_suffix(it)
            });
            (id, text)
        })
        .collect();
    let mut action: Option<(&'static str, Value)> = None;
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(body).id_salt("export-queue"));
    crate::own::Area::vertical().beside().id_salt("export-queue-scroll").auto_shrink([false, false]).show(&mut child, |ui| {
        if items.is_empty() {
            ui.label(egui::RichText::new(tl!("Send exports here with Send to Queue, then start the queue.")).color(t.text_dim).size(11.5));
        }
        for (i, it) in items.iter().enumerate() {
            let id = it["id"].as_u64().unwrap_or(0);
            let status = it["status"].as_str().unwrap_or("");
            let frame = egui::Frame::NONE.fill(t.field_bg).corner_radius(10.0).inner_margin(egui::Margin::same(10));
            let r = frame
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let file = std::path::Path::new(it["path"].as_str().unwrap_or("")).file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
                    let name = format!("{} → {file}", it["sequenceName"].as_str().unwrap_or(""));
                    ui.add(egui::Label::new(egui::RichText::new(name).font(Tokens::semibold(12.5)).color(t.text)).truncate());
                    let preset = it["preset"].as_str().filter(|s| !s.is_empty()).unwrap_or(CUSTOM);
                    let (label, col) = match status {
                        "ready" => (tl!("Ready").to_string(), t.text_dim),
                        "encoding" => (encoding.get(&id).cloned().unwrap_or_default(), t.accent),
                        "done" => (tl!("Done").to_string(), t.render_green),
                        "failed" => (tlf!("Failed: {e}", e = it["error"].as_str().unwrap_or("")), t.danger),
                        _ => (tl!("Cancelled").to_string(), t.text_faint),
                    };
                    if status == "encoding" {
                        // the progress and the time left on a line of their own: the column is narrow, and a wrapped "· 15 s left" reads badly
                        ui.label(egui::RichText::new(crate::i18n::t(preset)).size(11.0).color(t.text_dim));
                        // once a second, with digits of one width, so the time left doesn't shuffle the line
                        crate::widgets::tabular_label(ui, &label, &Tokens::ui(11.0), col);
                    } else {
                        ui.label(egui::RichText::new(format!("{} · {label}", crate::i18n::t(preset))).size(11.0).color(col));
                    }
                    if status == "encoding" {
                        crate::own::progress(ui, t, it["progress"].as_f64().unwrap_or(0.0) as f32);
                    }
                    ui.add_space(2.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        let mut b = |ui: &mut egui::Ui, key: &'static str, icon: &str, name: &str, enabled: bool, cmd: &'static str, params: Value| {
                            let (place, _) = ui.allocate_exact_size(egui::vec2(26.0, 24.0), egui::Sense::hover());
                            reg.add(format!("export.queue.item.{id}.{key}"), place, name);
                            if !enabled {
                                let middle = Rect::from_center_size(place.center(), egui::Vec2::splat(13.0));
                                crate::icons::paint_named(ui.painter(), middle, icon, t.text_faint);
                                return;
                            }
                            let spot = Spot::new(place, egui::Id::unique(("export-queue", id, key)), name);
                            if spot.ground([Color32::TRANSPARENT, t.hover, t.pressed], t.radius_sm).named_icon(ui, icon, 13.0, [t.icon, t.text]).clicked() {
                                action = Some((cmd, params));
                            }
                        };
                        b(ui, "up", "chevron-up", tl!("Move Up"), i > 0 && status != "encoding", "export.queue.move", json!({"id": id, "by": -1}));
                        b(ui, "down", "chevron-down", tl!("Move Down"), i + 1 < items.len(), "export.queue.move", json!({"id": id, "by": 1}));
                        if matches!(status, "ready" | "encoding") {
                            b(ui, "cancel", "close", tl!("Cancel"), true, "export.queue.cancel", json!({"id": id}));
                        } else {
                            b(ui, "retry", "rotate-ccw", tl!("Retry"), true, "export.queue.retry", json!({"id": id, "start": true}));
                        }
                        b(ui, "remove", "delete", tl!("Remove"), status != "encoding", "export.queue.remove", json!({"id": id}));
                    });
                })
                .response;
            reg.add(format!("export.queue.item.{id}"), r.rect, status);
            ui.add_space(4.0);
        }
    });
    // footer
    let running = app.session.export_queue.running;
    let has_ready = items.iter().any(|i| i["status"] == "ready");
    let foot = Rect::from_min_max(pos2(rect.min.x + 16.0, rect.max.y - 34.0), pos2(rect.max.x - 16.0, rect.max.y - 6.0));
    let mut f = ui.new_child(egui::UiBuilder::new().max_rect(foot).layout(egui::Layout::left_to_right(egui::Align::Center)));
    let r = f.add_enabled(!running && has_ready, crate::own::Button::new(tl!("Start Queue")));
    reg.add("export.queue.start", r.rect, "Start Queue");
    if r.clicked() {
        action = Some(("export.queue.start", json!({})));
    }
    let r = f.add_enabled(running, crate::own::Button::new(tl!("Stop")));
    reg.add("export.queue.stop", r.rect, "Stop");
    if r.clicked() {
        action = Some(("export.queue.stop", json!({})));
    }
    let r = f.add_enabled(
        items.iter().any(|i| matches!(i["status"].as_str(), Some("done" | "failed" | "cancelled"))),
        crate::own::Button::new(tl!("Clear Finished")),
    );
    reg.add("export.queue.clear", r.rect, "Clear Finished");
    if r.clicked() {
        action = Some(("export.queue.clear", json!({})));
    }
    reg.flush(app);
    if let Some((cmd, p)) = action
        && let Err(e) = app.session.execute(cmd, p)
    {
        app.ui.status = e.to_string();
    }
}

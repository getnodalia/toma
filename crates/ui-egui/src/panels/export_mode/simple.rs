//! Deliver as most people use it: a destination card on the left and, on the right, the file
//! itself. "Custom" opens every setting (the columns in `settings.rs` and `preview.rs`).

use super::preview::{Action, action_button, press, range_controls, range_ticks};
use super::settings::draft_text;
use super::{Align2, Rect, Reg, Sense, Tokens, TomaApp, apply_preset, format_bytes, pos2, vec2};
use crate::icons::{self, Icon};
use toma_engine::export::ExportSettings;

/// The cards: automation key, title, and the preset it applies (`None`: every setting).
fn destinations() -> [(&'static str, &'static str, Option<&'static str>); 5] {
    [
        ("highQuality", tl!("High Quality"), Some(toma_engine::export::presets::DEFAULT_PRESET)),
        ("share", tl!("For Sharing"), Some("Match Source – Adaptive Low Bitrate")),
        ("vertical", tl!("Vertical"), Some("Social Vertical 1080×1920")),
        ("audio", tl!("Audio Only"), Some("Waveform Audio 48 kHz 16-bit")),
        ("mediaFile", tl!("Custom"), None),
    ]
}

/// The card the current settings belong to (any other preset is a custom one).
fn selected(app: &TomaApp) -> &'static str {
    if app.ui.export.all_settings {
        return "mediaFile";
    }
    destinations().iter().find(|(_, _, p)| p.is_some_and(|p| p == app.ui.export.preset)).map_or("mediaFile", |d| d.0)
}

/// "H.264 · 1080p · 34 MB" for a preset on the open sequence.
fn detail(app: &TomaApp, preset: Option<&str>) -> String {
    let Some(name) = preset else { return tl!("All settings").to_string() };
    let (Some(p), Some(q)) = (app.session.export_presets.find(name), app.session.active_sequence()) else { return String::new() };
    let s: ExportSettings = p.settings;
    let rate = q.settings.frame_rate;
    let out = s.resolve(q.settings.width, q.settings.height, rate, q.settings.sample_rate);
    if !s.has_video() {
        return format!("{} · {} kHz", s.extension().to_uppercase(), out.sample_rate / 1000);
    }
    let size = if out.height > out.width { format!("{} × {}", out.width, out.height) } else { format!("{}p", out.height) };
    let (start, end) = range_ticks(&app.ui.export, q);
    let bytes = s.summary(q.settings.width, q.settings.height, rate, q.settings.sample_rate, end - start).estimated_bytes;
    format!("{} · {size} · {}", s.format.label(), format_bytes(bytes))
}

const CARD_H: f32 = 60.0;

/// The destination cards; returns the space below them.
pub(super) fn destination_cards(app: &mut TomaApp, ui: &mut egui::Ui, rect: Rect) -> Rect {
    let t = app.tokens;
    let mut reg = Reg::default();
    ui.painter().text(rect.min + vec2(16.0, 16.0), Align2::LEFT_CENTER, tl!("Destination"), Tokens::semibold(14.0), t.text);
    let current = selected(app);
    let mut top = rect.min.y + 36.0;
    let mut clicked = None;
    for (key, title, preset) in destinations() {
        let card = Rect::from_min_size(pos2(rect.min.x + 16.0, top), vec2(rect.width() - 32.0, CARD_H));
        let resp = ui.interact(card, egui::Id::unique(("export-destination", key)), Sense::click());
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, current == key, title));
        let on = current == key;
        let fill = if on {
            t.text
        } else if resp.hovered() {
            t.pressed
        } else {
            t.field_bg
        };
        let (ink, dim) = if on { (t.panel_bg, t.panel_bg.gamma_multiply(0.75)) } else { (t.text, t.text_dim) };
        let p = ui.painter().with_clip_rect(card);
        p.rect_filled(card, 14.0, fill);
        p.text(pos2(card.min.x + 16.0, card.min.y + 21.0), Align2::LEFT_CENTER, title, Tokens::semibold(13.5), ink);
        p.text(pos2(card.min.x + 16.0, card.min.y + 41.0), Align2::LEFT_CENTER, detail(app, preset), Tokens::ui(12.0), dim);
        reg.add(format!("export.destination.{key}"), card, title);
        if resp.clicked() {
            clicked = Some(preset);
        }
        top += CARD_H + 8.0;
    }
    reg.flush(app);
    match clicked {
        Some(Some(preset)) => {
            app.ui.export.all_settings = false;
            apply_preset(app, preset);
        }
        Some(None) => app.ui.export.all_settings = true,
        None => {}
    }
    Rect::from_min_max(pos2(rect.min.x, (top + 4.0).min(rect.max.y)), rect.max)
}

/// A fact about the file: its name at the left, the value at the right.
pub(super) fn summary_row(ui: &mut egui::Ui, t: &Tokens, name: &str, value: &str) -> Rect {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
    let named = ui.painter().text(r.left_center(), Align2::LEFT_CENTER, name, Tokens::ui(12.5), t.text_dim);
    let mut job = egui::text::LayoutJob::simple_singleline(value.to_owned(), Tokens::medium(12.5), t.text);
    job.wrap = egui::text::TextWrapping::truncate_at_width((r.max.x - named.max.x - 12.0).max(0.0));
    let galley = ui.painter().layout_job(job);
    ui.painter().galley(pos2(r.max.x - galley.size().x, r.center().y - galley.size().y / 2.0), galley, t.text);
    r
}

const BUTTON_H: f32 = 40.0;

/// Right: name, folder, range, what comes out, and the two buttons.
pub(super) fn file_column(app: &mut TomaApp, ui: &mut egui::Ui, rect: Rect) {
    let t = app.tokens;
    let mut reg = Reg::default();
    let Some(q) = app.session.active_sequence().cloned() else { return };
    let inner = Rect::from_min_max(rect.min + vec2(16.0, 8.0), pos2(rect.max.x - 12.0, rect.max.y - 2.0 * BUTTON_H - 26.0));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner).id_salt("export-file"));
    let busy = super::is_export_busy(app);
    let mut pick_folder = false;
    crate::own::Area::vertical().id_salt("export-file-scroll").auto_shrink([false, false]).show(&mut child, |ui| {
        ui.set_max_width(ui.available_width() - 4.0);
        ui.label(egui::RichText::new(tl!("File")).font(Tokens::semibold(14.0)).color(t.text));
        ui.add_space(8.0);
        ui.add_enabled_ui(!busy, |ui| {
            let ex = &mut app.ui.export;
            ui.label(egui::RichText::new(tl!("Name")).color(t.text_dim));
            if let Some(v) = draft_text(ui, &mut reg, "export.fileName", &ex.file_name, tl!("Sequence name")) {
                ex.file_name = v;
            }
            ui.add_space(8.0);
            ui.label(egui::RichText::new(tl!("Folder")).color(t.text_dim));
            ui.allocate_ui_with_layout(vec2(ui.available_width(), 28.0), egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let (r, pick) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::click());
                pick.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tl!("Browse…")));
                ui.painter().circle_filled(r.center(), 14.0, if pick.hovered() { t.pressed } else { t.field_bg });
                icons::paint(ui.painter(), r.shrink(7.0), Icon::Folder, t.text_dim);
                reg.add("export.location.browse", r, "Choose folder");
                pick_folder = pick.on_hover_text(tl!("Browse…")).clicked();
                if let Some(v) = draft_text(ui, &mut reg, "export.location", &ex.location, tl!("Folder")) {
                    ex.location = v;
                }
            });
            ui.add_space(10.0);
            range_controls(ui, &mut reg, &t, ex, &q);
        });
        let ex = &app.ui.export;
        let (start, end) = range_ticks(ex, &q);
        let rate = q.settings.frame_rate;
        let sum = ex.settings.summary(q.settings.width, q.settings.height, rate, q.settings.sample_rate, end - start);
        let out = ex.settings.resolve(q.settings.width, q.settings.height, rate, q.settings.sample_rate);
        let picture = if ex.settings.has_video() {
            format!("{} × {} · {}", out.width, out.height, crate::widgets::regional(ui.ctx(), &rate.label()))
        } else {
            sum.audio.clone()
        };
        let kind = if ex.settings.has_video() { tl!("Image") } else { tl!("Audio") };
        let r = summary_row(ui, &t, kind, &picture);
        reg.add("export.summary", r, sum.video.clone());
        let r = summary_row(ui, &t, tl!("File Size"), &format!("≈ {}", format_bytes(sum.estimated_bytes)));
        reg.add("export.estimate", r, sum.estimated_size.clone());
    });
    let queue = Rect::from_min_size(pos2(rect.min.x + 16.0, rect.max.y - BUTTON_H - 14.0), vec2(rect.width() - 32.0, BUTTON_H));
    let go = queue.translate(vec2(0.0, -BUTTON_H - 8.0));
    let send = action_button(app, ui, &mut reg, Action::Queue, queue);
    let export = action_button(app, ui, &mut reg, Action::Export, go);
    reg.flush(app);
    press(app, export, send);
    if pick_folder {
        super::settings::pick_location(app);
    }
}

/// Whether the current output has the sequence's shape, so the program monitor shows it as it
/// will come out.
pub(super) fn same_shape(app: &TomaApp) -> bool {
    let Some(q) = app.session.active_sequence() else { return true };
    let s = &app.ui.export.settings;
    let (w, h) = (q.settings.width, q.settings.height);
    let out = s.resolve(w, h, q.settings.frame_rate, q.settings.sample_rate);
    s.has_video() && (u64::from(out.width) * u64::from(h)).abs_diff(u64::from(out.height) * u64::from(w)) < 16 * u64::from(h)
}

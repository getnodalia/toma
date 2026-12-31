//! Color workspace ▸ Looks: the built-in looks as thumbnails of the clip being graded; a click
//! applies one (`lumetri.setLook`). Automation ids: `looks.none`, `looks.<reference>`.

use egui::{Color32, Rect, Sense, pos2, vec2};
use serde_json::json;
use toma_project::ParamValue;

use super::lumetri::{grade_of, selected};
use crate::TomaApp;
use crate::frames::{FrameKey, Rgba, Target};
use crate::theme::Tokens;

const GAP: f32 = 10.0;
const LABEL_H: f32 = 22.0;

/// `img` graded with `lut`.
fn graded(img: &Rgba, lut: &toma_color::lut::Lut) -> Rgba {
    let mut px = img.px.clone();
    for p in px.chunks_exact_mut(4) {
        if let [r, g, b, _] = p {
            let out = lut.apply([f32::from(*r) / 255.0, f32::from(*g) / 255.0, f32::from(*b) / 255.0]);
            let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
            [*r, *g, *b] = [byte(out[0]), byte(out[1]), byte(out[2])];
        }
    }
    Rgba { w: img.w, h: img.h, px }
}

pub fn show(app: &mut TomaApp, ui: &mut egui::Ui, rect: Rect) {
    let t = app.tokens;
    let Some((clip, it)) = selected(app) else {
        crate::dock::placeholder(ui, rect, &t, tl!("(no clip selected)"));
        return;
    };
    let current = grade_of(&it)
        .and_then(|(e, _)| match e.param("look_lut").map(|p| &p.value) {
            Some(ParamValue::Text(s)) => Some(s.clone()),
            _ => None,
        })
        .unwrap_or_default();
    // the clip's own picture, before any grade
    let at = it.source_time_at(app.session.playhead().clamp(it.start, it.end() - toma_time::Tick(1)));
    let key = FrameKey { target: Target::Item(it.item), frame: at.0, size: 240, revision: app.session.revision, draft: false };
    let project = app.session.project.clone();
    app.frames.request(key, at, 0.25, &project, 0);
    let img = app.frames.get(&key);

    let mut looks: Vec<(String, String)> = vec![(String::new(), tl!("Original").into())];
    looks.extend(toma_render::luts::builtins().iter().filter(|b| b.id.starts_with("look-")).map(|b| (format!("builtin:{}", b.id), b.label.clone())));

    let mut chosen = None;
    let mut ids: Vec<(String, Rect, String)> = Vec::new();
    let mut body = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink2(vec2(16.0, 8.0))).id_salt("color-looks"));
    egui::ScrollArea::vertical().id_salt("color-looks-scroll").auto_shrink([false, false]).show(&mut body, |ui| {
        let width = ui.available_width() - 8.0;
        let columns = ((width + GAP) / 130.0).floor().clamp(1.0, 4.0) as usize;
        let cell_w = (width - GAP * (columns - 1) as f32) / columns as f32;
        let cell = vec2(cell_w, cell_w * 9.0 / 16.0 + LABEL_H);
        let rows = looks.len().div_ceil(columns);
        let (area, _) = ui.allocate_exact_size(vec2(width, rows as f32 * (cell.y + GAP)), Sense::hover());
        for (i, (spec, label)) in looks.iter().enumerate() {
            let min = area.min + vec2((i % columns) as f32 * (cell.x + GAP), (i / columns) as f32 * (cell.y + GAP));
            let r = Rect::from_min_size(min, cell);
            if !ui.is_rect_visible(r) {
                continue;
            }
            let picture = Rect::from_min_size(min, vec2(cell.x, cell.y - LABEL_H));
            let id = if spec.is_empty() { "looks.none".to_string() } else { format!("looks.{spec}") };
            let resp = ui.interact(r, egui::Id::unique(("look", spec.as_str())), Sense::click());
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, *spec == current, label.as_str()));
            ui.painter().rect_filled(picture, 10.0, t.field_bg);
            if let Some(img) = &img {
                let lut = toma_render::luts::resolve(Some(&project), spec);
                let ctx = ui.ctx().clone();
                let tex = app.texture_for_mapped(&ctx, &id, key, img, |i| match &lut {
                    Some(lut) => graded(i, lut),
                    None => Rgba { w: i.w, h: i.h, px: i.px.clone() },
                });
                let pic = crate::panels::monitor::fit(picture, img.w as f32, img.h as f32);
                egui::Image::new((tex, pic.size())).corner_radius(10.0).paint_at(ui, pic);
            }
            let on = *spec == current;
            if on || resp.hovered() {
                let color = if on { t.accent } else { Color32::from_white_alpha(70) };
                ui.painter().rect_stroke(picture, 10.0, egui::Stroke::new(2.0, color), egui::StrokeKind::Inside);
            }
            let ink = if on { t.text } else { t.text_dim };
            let mut job = egui::text::LayoutJob::simple_singleline(crate::i18n::t(label).to_string(), Tokens::ui(11.5), ink);
            job.wrap = egui::text::TextWrapping::truncate_at_width(cell.x - 4.0);
            let galley = ui.painter().layout_job(job);
            ui.painter().galley(pos2(min.x + 2.0, r.max.y - 10.0 - galley.size().y / 2.0), galley, ink);
            ids.push((id, r.intersect(ui.clip_rect()), label.clone()));
            if resp.clicked() && !on {
                chosen = Some(spec.clone());
            }
        }
    });
    for (id, r, label) in ids {
        if r.is_positive() {
            app.auto.add(&id, r, &label);
        }
    }
    if let Some(spec) = chosen
        && let Err(e) = app.session.execute("lumetri.setLook", json!({"clip": clip.0, "lut": spec}))
    {
        app.ui.status = e.to_string();
    }
}

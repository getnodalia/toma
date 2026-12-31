//! Color workspace ▸ Color Wheels: shadows, midtones and highlights of the clip being graded,
//! side by side. Automation ids: `wheels.<param>`.

use egui::{Align2, Rect, pos2, vec2};

use super::lumetri::{color_wheel, commit, grade_of, selected};
use crate::TomaApp;
use crate::theme::Tokens;

pub fn show(app: &mut TomaApp, ui: &mut egui::Ui, rect: Rect) {
    let t = app.tokens;
    let Some((clip, it)) = selected(app) else {
        crate::dock::placeholder(ui, rect, &t, tl!("(no clip selected)"));
        return;
    };
    let Some((e, found)) = grade_of(&it) else { return };
    let mt = it.effect_time_at(app.session.playhead().clamp(it.start, it.end() - toma_time::Tick(1)));
    let mut actions = Vec::new();
    let wheels = [
        ("wheel_shadows", "wheel_shadows_l", tl!("Shadows")),
        ("wheel_midtones", "wheel_midtones_l", tl!("Midtones")),
        ("wheel_highlights", "wheel_highlights_l", tl!("Highlights")),
    ];
    let column = rect.width() / wheels.len() as f32;
    let size = (rect.height() - 48.0).min(column - 2.0 * super::lumetri::WHEEL_LIGHT - 12.0).clamp(60.0, 200.0);
    let top = rect.min.y + ((rect.height() - size - 26.0) / 2.0).max(4.0);
    let mut ids = Vec::new();
    for (i, (id, lid, label)) in wheels.into_iter().enumerate() {
        let x = rect.min.x + column * (i as f32 + 0.5);
        let area = Rect::from_min_size(pos2(x - size / 2.0, top), vec2(size, size));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(area).id_salt(("wheels", id)));
        color_wheel(&mut child, &e, mt, id, lid, size, &t, &mut actions, clip, found.unwrap_or(0));
        ui.painter().text(pos2(x, area.max.y + 14.0), Align2::CENTER_CENTER, label, Tokens::medium(12.5), t.text);
        ids.push((format!("wheels.{id}"), area, label));
    }
    for (id, r, label) in ids {
        app.auto.add(&id, r, label);
    }
    commit(app, ui.ctx(), clip, found, actions);
}

//! Color workspace ▸ Color Wheels: shadows, midtones and highlights of the clip being graded,
//! side by side or, in a narrow panel, one under another. Automation ids: `wheels.<param>`.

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
    let places = places(rect);
    let mut ids = Vec::new();
    for ((id, lid, label), area) in wheels.into_iter().zip(places) {
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(area).id_salt(("wheels", id)));
        color_wheel(&mut child, &e, mt, id, lid, area.width(), &t, &mut actions, clip, found.unwrap_or(0));
        ui.painter().text(pos2(area.center().x, area.max.y + 14.0), Align2::CENTER_CENTER, label, Tokens::medium(12.5), t.text);
        ids.push((format!("wheels.{id}"), area, label));
    }
    for (id, r, label) in ids {
        app.auto.add(&id, r, label);
    }
    commit(app, ui.ctx(), clip, found, actions);
}

/// Where the three wheels go: in a row or one under another, whichever leaves them larger.
fn places(rect: Rect) -> [Rect; 3] {
    /// A wheel's name, under it.
    const NAME: f32 = 26.0;
    const LIGHT: f32 = super::lumetri::WHEEL_LIGHT;
    let beside = (rect.height() - 48.0).min(rect.width() / 3.0 - 2.0 * LIGHT - 12.0);
    let under = (rect.height() / 3.0 - NAME - 10.0).min(rect.width() - 2.0 * LIGHT - 12.0);
    let size = beside.max(under).clamp(60.0, 200.0);
    let (step, middle) = if under > beside {
        (vec2(0.0, (size + NAME + 18.0).min(rect.height() / 3.0)), rect.center().y)
    } else {
        (vec2(rect.width() / 3.0, 0.0), (rect.min.y + 4.0 + (size + NAME) / 2.0).max(rect.center().y))
    };
    [-1.0, 0.0, 1.0].map(|k| Rect::from_center_size(pos2(rect.center().x, middle - NAME / 2.0) + step * k, vec2(size, size)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wheels_stand_one_under_another_in_a_narrow_panel_and_side_by_side_in_a_wide_one() {
        let narrow = Rect::from_min_size(pos2(10.0, 40.0), vec2(300.0, 430.0));
        let wide = Rect::from_min_size(pos2(10.0, 40.0), vec2(900.0, 260.0));
        let [a, b, c] = places(narrow);
        assert!(a.max.y < b.min.y && b.max.y < c.min.y && a.width() > 90.0, "{a:?} {b:?} {c:?}");
        let [d, e, f] = places(wide);
        assert!(d.max.x < e.min.x && e.max.x < f.min.x && d.width() == 200.0, "{d:?} {e:?} {f:?}");
        for (rect, all) in [(narrow, [a, b, c]), (wide, [d, e, f])] {
            for r in all {
                // with its brightness at the side and its name under it
                let whole = r.expand2(vec2(super::super::lumetri::WHEEL_LIGHT, 0.0)).with_max_y(r.max.y + 22.0);
                assert!(rect.contains_rect(whole), "{whole:?} in {rect:?}");
            }
        }
    }
}

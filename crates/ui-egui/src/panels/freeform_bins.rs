//! The bins of the Freeform view: a row of capsules over the canvas, which holds only clips.
//! Automation ids: `<panel>.bin.<id>`.

use egui::{Align2, Rect, pos2, vec2};
use serde_json::json;
use toma_project::{BinEntry, BinId};

use super::project::{Actions, View, font, open_bin};
use super::project_views::{accept_bin_drop, bin_menu, click_modifiers, rename_field};
use crate::TomaApp;
use crate::icons::{self, Icon};
use crate::own::Spot;
use crate::theme::Tokens;

const HEIGHT: f32 = 26.0;
const GAP: f32 = 6.0;
/// From the edge of a capsule to its name, past the icon.
const BEFORE: f32 = 30.0;
/// The widest one; a longer name is cut and shows whole with the pointer on it.
const WIDEST: f32 = 200.0;
/// The bins take at most this part of the panel, so that the canvas is never pushed out.
const MOST: f32 = 0.4;

struct Chip {
    id: BinId,
    name: String,
    count: String,
}

/// Shows the bins in the top of `rect` and says how much of it they took: nothing without bins or
/// while something is searched.
pub(super) fn show(app: &mut TomaApp, ui: &mut egui::Ui, rect: Rect, v: &View, filter: &str, actions: &mut Actions) -> f32 {
    let chips = chips(app, v, filter);
    if chips.is_empty() {
        return 0.0;
    }
    let size = font(app);
    let room = (rect.width() - 2.0 * GAP).max(0.0);
    let mut at = vec2(0.0, 0.0);
    let mut places = Vec::new();
    for chip in &chips {
        let wide = |text: &str, size: f32| ui.painter().layout_no_wrap(text.to_owned(), Tokens::ui(size), app.tokens.text).size().x;
        let after = wide(&chip.count, size - 1.0) + 20.0;
        let width = (BEFORE + wide(&chip.name, size) + after).ceil().min(WIDEST).min(room);
        if at.x > 0.0 && at.x + width > room {
            at = vec2(0.0, at.y + HEIGHT + GAP);
        }
        places.push((Rect::from_min_size(rect.min + vec2(GAP, GAP) + at, vec2(width, HEIGHT)), after));
        at.x += width + GAP;
    }
    let whole = at.y + HEIGHT + GAP;
    let height = (whole + GAP).min((rect.height() * MOST).max(HEIGHT + 2.0 * GAP));
    let shown = Rect::from_min_size(rect.min, vec2(rect.width(), height));
    let mut place = ui.new_child(egui::UiBuilder::new().max_rect(shown).id_salt((&v.prefix, "ff-bins")));
    place.set_clip_rect(shown.intersect(ui.clip_rect()));
    crate::own::Area::vertical().id_salt((&v.prefix, "ff-bins-scroll")).auto_shrink([false, false]).show(&mut place, |ui| {
        let (all, _) = ui.allocate_exact_size(vec2(room, whole), egui::Sense::hover());
        for (chip, (r, after)) in chips.iter().zip(places) {
            show_chip(app, ui, v, chip, r.translate(all.min - shown.min), after, actions);
        }
    });
    height
}

fn chips(app: &TomaApp, v: &View, filter: &str) -> Vec<Chip> {
    if !filter.is_empty() {
        return Vec::new();
    }
    let Some(shown) = app.session.project.root.find_bin(v.bin) else { return Vec::new() };
    let bins = shown.children.iter().filter_map(|e| if let BinEntry::Bin(b) = e { Some(b) } else { None });
    bins.map(|b| {
        let mut inside = Vec::new();
        b.all_items(&mut inside);
        Chip { id: b.id, name: b.name.clone(), count: inside.len().to_string() }
    })
    .collect()
}

fn show_chip(app: &mut TomaApp, ui: &mut egui::Ui, v: &View, chip: &Chip, r: Rect, after: f32, actions: &mut Actions) {
    let (t, bin) = (app.tokens, chip.id.0);
    app.auto.add(&format!("{}.bin.{bin}", v.prefix), r, &chip.name);
    let chosen = app.ui.project_panel.selected_bin == Some(bin);
    let rest = if chosen { t.pressed } else { t.field_bg };
    let response = Spot::new(r, egui::Id::unique((&v.prefix, "ff-bin", bin)), &chip.name).quiet().ground([rest, t.hover, t.pressed], r.height() / 2.0).show(ui);
    icons::paint(ui.painter(), Rect::from_center_size(pos2(r.min.x + 17.0, r.center().y), vec2(14.0, 14.0)), Icon::Folder, t.hot_text);
    let words = Rect::from_min_max(pos2(r.min.x + BEFORE, r.min.y), pos2(r.max.x - after, r.max.y));
    if !rename_field(app, ui, words.shrink2(vec2(0.0, 3.0)), None, Some(bin), &v.prefix) {
        let mut job = egui::text::LayoutJob::simple_singleline(chip.name.clone(), Tokens::ui(font(app)), t.text);
        job.wrap = egui::text::TextWrapping::truncate_at_width(words.width() + 1.0);
        let name = ui.painter().layout_job(job);
        if name.elided {
            response.clone().on_hover_text(&chip.name);
        }
        ui.painter().galley(pos2(words.min.x, words.center().y - name.size().y / 2.0), name, t.text);
    }
    ui.painter().text(pos2(r.max.x - 12.0, r.center().y), Align2::RIGHT_CENTER, &chip.count, Tokens::ui(font(app) - 1.0), t.text_dim);
    if response.clicked() {
        app.ui.project_panel.selected_bin = Some(bin);
        actions.push(("project.select".into(), json!({"items": []})));
    }
    if response.double_clicked()
        && let Err(e) = open_bin(app, v.inst, bin, None, click_modifiers(ui))
    {
        app.ui.status = e;
    }
    if response.drag_started_by(egui::PointerButton::Primary) {
        super::start_drag_bin(ui, bin);
    }
    accept_bin_drop(app, ui, r, bin, actions);
    response.context_menu(|ui| bin_menu(app, ui, v, bin, actions));
}

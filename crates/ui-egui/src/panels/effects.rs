//! Effects panel: searchable folder tree of presets, audio/video effects and transitions (from the
//! effect definitions). Drag onto a clip or edit point; double-click applies to the selection.
//!
//! Color Grading Presets: each preset row has a thumbnail (our Color Grading on the procedural preview
//! picture, `toma_render::lumetri_presets`); double-click (or right-click ▸ Apply to Selected
//! Clips, `effects.presetMenu.apply`) applies it (`lumetri.applyPreset`), and dragging it onto a
//! Timeline clip applies it to that clip (rows and grid cells alike).
//! When the panel is wide (maximized), clicking a Color Grading Presets folder shows its presets as a
//! thumbnail grid to the right of the tree. Automation ids: `effects.lumetriPreset.<name>`,
//! `effects.presetGrid` (the grid area), `effects.presetGrid.<name>`.

use crate::own::Controls as _;
use std::rc::Rc;

use egui::{Rect, pos2, vec2};
use nodui_kit_core::view::ItemAction;
use serde_json::json;
use toma_render::lumetri_presets as grading;

use super::cards::{About, MadeOf, Panel, columns, in_view, picture_of, whole_name};
use crate::TomaApp;
use crate::frames::{FrameKey, Rgba, Target};

/// How wide a picture of the grid is.
const CARD: f32 = 150.0;

/// What the person asked for in the panel.
pub(super) enum Asked {
    /// Apply an effect, or a Color Grading preset, to the selection.
    Effect(String),
    Grading(String),
    /// Make a transition the default one.
    Default(String),
    /// A command of the Presets folder, and the preset it is about.
    Presets(String, String),
}

/// A Color Grading preset in the grid.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Look(&'static str);

impl About for Look {
    type Place = String;

    fn holds(&self) -> bool {
        false
    }

    fn labelled(&self) -> bool {
        false
    }
}

/// The grid on screen, kept between passes.
#[derive(Default)]
pub(crate) struct GradingCards(Option<Panel<Look>>);

pub fn show(app: &mut TomaApp, ui: &mut egui::Ui, rect: Rect) {
    let t = app.tokens;
    let sr = Rect::from_min_size(rect.min + vec2(8.0, 6.0), vec2(rect.width() - 16.0, 22.0));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(sr));
    let mut q = std::mem::take(&mut app.ui.effects_search);
    crate::widgets::search_field(&mut child, &mut q, tl!("Search effects"), sr.width(), &t);
    let body = Rect::from_min_max(pos2(rect.min.x, sr.max.y + 6.0), rect.max);
    // wide panel: the tree on the left, the Color Grading Presets thumbnail grid on the right
    let (tree, cards) = body.split_left_right_at_x(if body.width() > 640.0 { body.min.x + 300.0 } else { body.max.x });
    let mut asked = super::effects_tree::show(app, ui, tree, q.trim());
    app.ui.effects_search = q;
    if cards.width() > 0.0 {
        asked = preset_grid(app, ui, cards).or(asked);
    }
    let done = match asked {
        Some(Asked::Effect(id)) => app.session.execute("effects.apply", json!({"effect": id})),
        Some(Asked::Grading(name)) => app.session.execute("lumetri.applyPreset", json!({"name": name})),
        Some(Asked::Default(id)) => app.session.execute("effects.setDefaultTransition", json!({"effect": id})),
        Some(Asked::Presets(command, name)) => return super::presets::run(app, ui.ctx(), &command, &name),
        None => return,
    };
    if let Err(e) = done {
        app.ui.status = e.to_string();
    }
}

/// Whether the Effects panel's search shows `d` for `filter`: its label in the interface language,
/// or a name the effect used to have (`"Lumetri"` still finds Color Grading).
pub(super) fn matches_effect(d: &toma_project::EffectDef, filter: &str) -> bool {
    crate::i18n::matches_query(d.name, filter) || toma_project::search_aliases(d).iter().any(|alias| crate::i18n::matches_query(alias, filter))
}

pub(super) fn folder_key_matches(saved: &str, key: &str) -> bool {
    if saved == key {
        return true;
    }
    let Some(tail) = key.strip_prefix(toma_project::vtransition::COLOR_PRESETS_FOLDER_KEY) else { return false };
    (tail.is_empty() || tail.starts_with('/')) && ["Color Grade Presets", "Color Grading Presets"].iter().any(|alias| saved.strip_prefix(alias) == Some(tail))
}

/// Right-click menu of a video or audio transition: Set as Default Transition (automation id
/// `effects.itemMenu.setDefaultTransition`). True when chosen (#3573).
pub(super) fn transition_menu(app: &mut TomaApp, resp: &egui::Response) -> bool {
    let mut chosen = false;
    resp.context_menu(|ui| {
        let b = ui.press(tl!("Set as Default Transition"));
        app.auto.add("effects.itemMenu.setDefaultTransition", b.rect, "Set as Default Transition");
        if b.clicked() {
            chosen = true;
            ui.close();
        }
    });
    chosen
}

/// Right-click menu of a Color Grading preset: Apply to Selected Clips (automation id
/// `effects.presetMenu.apply`). True when chosen.
pub(super) fn apply_menu(app: &mut TomaApp, resp: &egui::Response) -> bool {
    let mut chosen = false;
    resp.context_menu(|ui| {
        let b = ui.press(tl!("Apply to Selected Clips"));
        app.auto.add("effects.presetMenu.apply", b.rect, "Apply to Selected Clips");
        if b.clicked() {
            chosen = true;
            ui.close();
        }
    });
    chosen
}

/// The preview picture graded with a preset, this wide.
fn preset_picture(p: &grading::LumetriPreset, w: usize) -> (FrameKey, Rgba) {
    let img = grading::thumbnail(p, w, (w * 9 / 16).max(1));
    let key = FrameKey { target: Target::Item(toma_project::ItemId(u64::MAX)), frame: 0, size: w as u32, revision: 0, draft: false };
    (key, Rgba { w: img.w, h: img.h, px: img.over_black_rgba8() })
}

/// A preset's thumbnail texture (rendered once per size, cached by name).
pub(super) fn preset_texture(app: &mut TomaApp, ctx: &egui::Context, p: &grading::LumetriPreset, w: usize) -> egui::TextureId {
    let name = format!("lumetri-preset-{}-{w}", p.name);
    if let Some((id, _)) = app.texture_existing(&name) {
        return id;
    }
    let (key, img) = preset_picture(p, w);
    app.texture_for(ctx, &name, key, &img)
}

/// The wide Effects panel's cards of the Color Grading Presets folder clicked last. Returns what a double-click
/// or the menu asks for.
fn preset_grid(app: &mut TomaApp, ui: &mut egui::Ui, area: Rect) -> Option<Asked> {
    let folder = app.ui.lumetri_grid_folder.clone()?;
    app.auto.add("effects.presetGrid", area, &folder);
    let presets: Vec<_> = grading::presets().into_iter().filter(|p| p.folder == folder).collect();
    let cards = presets.iter().map(|p| Look(p.name)).collect();
    let made_of = MadeOf { cards, tokens: app.tokens, font: 12.0, size: CARD, columns: columns(area.width(), CARD) };
    let mut panel = match app.grading_cards.0.take() {
        Some(p) if p.made_of == made_of && p.place == folder => p,
        before => Panel::new(made_of, folder, before),
    };
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(area).id_salt("fx-grid"));
    child.set_clip_rect(area.intersect(ui.clip_rect()));
    let ui = &mut child;
    let (response, places) = panel.show(ui, egui::Id::unique("fx-grid-cards"), area.size());
    for ((card, place), p) in panel.cards.iter_mut().zip(&places).zip(&presets) {
        let name = crate::i18n::t(p.name);
        if *card.face.name.get() != *name {
            card.face.name.set(Rc::from(name));
        }
        let r = picture_of(*place);
        app.auto.add(&format!("effects.presetGrid.{}", p.name), r, p.name);
        if in_view(ui, card, r) {
            if let Some(picture) = card.pictures.first_mut().filter(|picture| picture.frame.is_none()) {
                let (key, img) = preset_picture(p, 2 * CARD as usize);
                picture.set(key, &img);
            }
            whole_name(ui, card, ("fx-grid-name", p.name), *place, r.width(), 12.0);
        }
    }
    if response.secondary_clicked() {
        // over none, unless one says so
        panel.menu = None;
    }
    let mut asked = None;
    for (Look(name), action) in panel.done.take() {
        match action {
            ItemAction::Menu { .. } => panel.menu = Some(Look(name)),
            ItemAction::Drag { .. } => super::start_drag_lumetri_preset(ui, name),
            ItemAction::Click { times: 2, .. } => asked = Some(Asked::Grading(name.to_owned())),
            ItemAction::Click { .. } => {}
        }
    }
    if let Some(Look(name)) = &panel.menu
        && apply_menu(app, &response)
    {
        asked = Some(Asked::Grading((*name).to_owned()));
    }
    app.grading_cards.0 = Some(panel);
    asked
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn effects_search_matches_turkish_casing() {
        crate::i18n::set_current(crate::i18n::Language::Tr);
        let ctx = egui::Context::default();
        let session = toma_engine::Session::default();
        let mut app = TomaApp::new(session);
        let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 600.0));
        for query in ["IŞIK", "ışık", "Işık"] {
            app.ui.effects_search = query.to_string();
            app.auto.begin_frame();
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                show(&mut app, ui, rect);
            });
            out.textures_delta.clear();
            assert!(app.auto.find("effects.item.light_leaks").is_some(), "query `{query}` through effects search caller must find `light_leaks`",);
        }
        crate::i18n::set_current(crate::i18n::Language::En);
    }

    /// #1868: the search still finds Color Grading by the names it used to have, so someone who
    /// types "Lumetri" is not left with an empty panel.
    #[test]
    fn effects_search_finds_grading_by_its_old_names() {
        let ctx = egui::Context::default();
        let mut app = TomaApp::new(toma_engine::Session::default());
        let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 600.0));
        let shows = |app: &mut TomaApp, query: &str| {
            app.ui.effects_search = query.to_string();
            app.auto.begin_frame();
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                show(app, ui, rect);
            });
            out.textures_delta.clear();
            app.auto.find("effects.item.lumetri").is_some()
        };
        for query in ["Lumetri", "lumetri color", "LUMETRI", "Color Grade", "Color Grading"] {
            assert!(shows(&mut app, query), "query `{query}` must find Color Grading");
        }
        for query in ["Gaussian", "Ultra", "Scopes"] {
            assert!(!shows(&mut app, query), "query `{query}` must not show Color Grading");
        }
    }
}

#[cfg(test)]
mod naming_tests {
    use super::folder_key_matches;

    #[test]
    fn color_preset_labels_do_not_change_saved_folder_identity() {
        let key = toma_project::vtransition::COLOR_PRESETS_FOLDER_KEY;
        assert_eq!(key, "Lumetri Presets");
        assert_eq!(toma_project::vtransition::effect_folder_label(key), "Color Grading Presets");
        for saved in ["Lumetri Presets", "Color Grade Presets", "Color Grading Presets"] {
            assert!(folder_key_matches(saved, key));
            assert!(folder_key_matches(&format!("{saved}/Cinematic"), &format!("{key}/Cinematic")));
            assert!(!folder_key_matches(&format!("{saved}/Other"), &format!("{key}/Cinematic")));
        }
    }
}

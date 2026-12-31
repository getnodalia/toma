//! The folders of the Effects panel and what is in them, as the rows of one list drawn by Nodui: effects and
//! transitions from their definitions, Color Grading presets with a thumbnail, and effect presets.
//! Automation ids: `effects.folder.<key>`, `effects.item.<effect>`, `effects.lumetriPreset.<name>`,
//! `effects.presetFolder.<key>`, `effects.preset.<name>`, `effects.presets.import` and `.scan`.

use std::rc::Rc;

use egui::{Align2, Rect, Sense, pos2, vec2};
use nodui_kit_core::view::ItemAction;
use serde_json::json;
use toma_project::vtransition::{COLOR_PRESETS_FOLDER_KEY, EFFECT_TOP_FOLDERS, effect_folder_label};
use toma_project::{EffectDef, EffectKind};
use toma_render::lumetri_presets as grading;

use super::effects::{Asked, apply_menu, folder_key_matches, matches_effect, preset_texture, transition_menu};
use super::presets::{self, PresetNode};
use super::rows::{Look, Row, Rows, Shown, whole_name};
use crate::TomaApp;
use crate::icons::{self, Icon};
use crate::own::color;
use crate::theme::Tokens;

const HEIGHT: f32 = 24.0;
const FONT: f32 = 12.0;
/// From where a row starts to the middle of its arrow, to that of its icon and to its name.
const ARROW: f32 = 4.0;
const ICON: f32 = 18.0;
const NAME: f32 = 30.0;
/// How wide the thumbnail of a Color Grading preset is.
const PICTURE: f32 = 32.0;
/// From one badge of an effect to the next.
const BADGE: f32 = 24.0;

enum What {
    Folder { key: String, open: bool },
    Ask { id: &'static str, icon: Icon, command: &'static str },
    Effect(&'static EffectDef),
    Grading(grading::LumetriPreset),
    Preset { about: String, own: bool },
}

struct Line {
    what: What,
    /// As it is saved: what is shown is its translation.
    name: String,
    depth: usize,
}

/// Where a row this deep starts: what a folder holds is one level deeper than the folder (#2329), so an effect
/// is never level with, or left of, the folder it is in.
fn start(depth: usize) -> f32 {
    8.0 + depth as f32 * 16.0
}

/// The folders, and what is in those that are open; all of them are while something is looked for.
struct Tree<'a> {
    open: &'a [String],
    filter: &'a str,
    lines: Vec<Line>,
}

impl Tree<'_> {
    fn folder(&mut self, key: String, name: &str, depth: usize) -> bool {
        let open = !self.filter.is_empty() || self.open.iter().any(|saved| folder_key_matches(saved, &key));
        self.add(What::Folder { key, open }, name, depth);
        open
    }

    fn add(&mut self, what: What, name: &str, depth: usize) {
        self.lines.push(Line { what, name: name.to_owned(), depth });
    }

    fn effects(&mut self, top: &str) {
        let of = |d: &EffectDef, i: usize| d.category.get(i).copied().unwrap_or("");
        let mut items: Vec<_> = toma_project::effect_defs().iter().filter(|d| of(d, 0) == top && matches_effect(d, self.filter)).collect();
        // Premiere lists effect folders and effects alphabetically (obsolete ones last)
        if top == "Video Effects" || top == "Legacy" {
            items.sort_by_key(|d| (of(d, 1) == "Obsolete", of(d, 1), d.name.to_ascii_lowercase()));
        }
        if !self.filter.is_empty() && items.is_empty() || !self.folder(top.to_owned(), effect_folder_label(top), 0) {
            return;
        }
        // folders in the order of the definitions; what is in none (Audio Effects ▸ Balance / Mute / Volume) last
        let mut folders: Vec<&str> = Vec::new();
        for d in &items {
            if !folders.contains(&of(d, 1)) {
                folders.push(of(d, 1));
            }
        }
        folders.sort_by_key(|f| f.is_empty());
        for folder in folders {
            if !folder.is_empty() && !self.folder(format!("{top}/{folder}"), folder, 1) {
                continue;
            }
            let depth = if folder.is_empty() { 1 } else { 2 };
            for d in items.iter().filter(|d| of(d, 1) == folder) {
                self.add(What::Effect(d), d.name, depth);
            }
        }
    }

    fn grading(&mut self) {
        let top = COLOR_PRESETS_FOLDER_KEY;
        let all: Vec<_> = grading::presets().into_iter().filter(|p| crate::i18n::matches_query(p.name, self.filter)).collect();
        if !self.filter.is_empty() && all.is_empty() || !self.folder(top.to_owned(), effect_folder_label(top), 0) {
            return;
        }
        for folder in grading::FOLDERS {
            let mut inside = all.iter().filter(|p| p.folder == folder).peekable();
            if inside.peek().is_some() && self.folder(format!("{top}/{folder}"), folder, 1) {
                for p in inside {
                    self.add(What::Grading(p.clone()), p.name, 2);
                }
            }
        }
    }

    fn presets(&mut self, all: &[toma_engine::presets::EffectPreset]) {
        let any = all.iter().any(|p| crate::i18n::matches_query(&p.name, self.filter));
        if !any || !self.folder("Presets".to_owned(), "Presets", 0) {
            return;
        }
        if self.filter.is_empty() {
            let import = What::Ask { id: "effects.presets.import", icon: Icon::Import, command: "presets.import" };
            self.add(import, tl!("Import Presets…"), 1);
            let scan = What::Ask { id: "effects.presets.scan", icon: Icon::Reset, command: "presets.scan" };
            self.add(scan, tl!("Scan Presets Folder"), 1);
        }
        self.node(&presets::preset_tree(all, self.filter), all, ("", 1));
    }

    fn node(&mut self, node: &PresetNode, all: &[toma_engine::presets::EffectPreset], (path, depth): (&str, usize)) {
        for (name, inside) in &node.folders {
            let path = if path.is_empty() { name.clone() } else { format!("{path} ▸ {name}") };
            if self.folder(format!("Presets/{path}"), name, depth) {
                self.node(inside, all, (&path, depth + 1));
            }
        }
        for p in node.presets.iter().filter_map(|i| all.get(*i)) {
            let about = if p.description.is_empty() { &p.name } else { &p.description };
            self.add(What::Preset { about: about.clone(), own: !p.builtin }, &p.name, depth);
        }
    }
}

fn lines(app: &TomaApp, filter: &str) -> Vec<Line> {
    let mut tree = Tree { open: &app.ui.expanded_fx, filter, lines: Vec::new() };
    for &top in EFFECT_TOP_FOLDERS {
        match top {
            "Presets" => tree.presets(&app.session.presets.all()),
            COLOR_PRESETS_FOLDER_KEY => tree.grading(),
            _ => tree.effects(top),
        }
    }
    tree.lines
}

fn badges(d: &EffectDef) -> impl Iterator<Item = &'static str> + use<> {
    [(d.yuv, "YUV"), (d.float32, "32"), (d.accelerated, "⚡")].into_iter().filter(|b| b.0).map(|b| b.1)
}

/// The automation id of a row.
fn id(line: &Line) -> String {
    match &line.what {
        What::Folder { key, .. } if key.starts_with("Presets/") => format!("effects.presetFolder.{key}"),
        What::Folder { key, .. } => format!("effects.folder.{key}"),
        What::Ask { id, .. } => (*id).to_owned(),
        What::Effect(d) => format!("effects.item.{}", d.id),
        What::Grading(_) => format!("effects.lumetriPreset.{}", line.name),
        What::Preset { .. } => format!("effects.preset.{}", line.name),
    }
}

pub(super) fn show(app: &mut TomaApp, ui: &mut egui::Ui, r: Rect, filter: &str) -> Option<Asked> {
    let t = app.tokens;
    let all = lines(app, filter);
    let mut rows = Rows::made(Look { tokens: t, font: FONT, height: HEIGHT, lead: 0.0 }, app.effects_rows.take());
    let visible = rows.visible(all.len(), r.height());
    for i in visible.clone() {
        let Some(line) = all.get(i) else { continue };
        let (at, free, ink) = match &line.what {
            What::Effect(d) => (NAME, 4.0 + badges(d).count() as f32 * BADGE, t.text),
            What::Grading(_) => (NAME + PICTURE - 10.0, 4.0, t.text),
            What::Ask { .. } => (NAME, 4.0, t.text_dim),
            What::Folder { .. } | What::Preset { .. } => (NAME, 4.0, t.text),
        };
        rows.set(i, Row { name: Rc::from(crate::i18n::t(&line.name)), at: start(line.depth) + at, free, ink: color(ink), ..Row::default() });
    }
    let shown = rows.show(ui, egui::Id::unique("fx-rows"), r, all.len(), &[r.width() - 8.0]);
    let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(r).id_salt("fx-tree"));
    inside.set_clip_rect(r.intersect(ui.clip_rect()));
    for (i, line) in all.iter().enumerate() {
        let row = shown.row(i);
        app.auto.add(&id(line), row, &line.name);
        if let What::Folder { key, .. } = &line.what
            && let Some(tail) = key.strip_prefix(COLOR_PRESETS_FOLDER_KEY)
        {
            for alias in ["Color Grade Presets", "Color Grading Presets"] {
                app.auto.add(&format!("effects.folder.{alias}{tail}"), row, &line.name);
            }
        }
        if visible.contains(&i) {
            show_line(app, &inside, line, row);
        }
    }
    let asked = respond(app, &inside, &mut rows, &shown, &all);
    app.effects_rows = Some(rows);
    asked
}

/// What is over the words of a row.
fn show_line(app: &mut TomaApp, ui: &egui::Ui, line: &Line, r: Rect) {
    let t = app.tokens;
    let left = r.min.x + start(line.depth);
    let at = |x: f32, side: f32| Rect::from_center_size(pos2(left + x, r.center().y), vec2(side, side));
    let icon = |icon, ink| icons::paint(ui.painter(), at(ICON, 13.0), icon, ink);
    let (mut name, mut end) = (left + NAME, r.max.x - 12.0);
    let mut about = None;
    match &line.what {
        What::Folder { open, .. } => {
            icons::paint(ui.painter(), at(ARROW, 10.0), if *open { Icon::ChevronDown } else { Icon::ChevronRight }, t.text_dim);
            icon(Icon::Folder, t.text_dim);
        }
        What::Ask { icon: i, .. } => icon(*i, t.text_dim),
        What::Preset { about: words, own } => {
            icon(Icon::Sparkle, if *own { t.accent } else { t.text_dim });
            about = Some(words.as_str());
        }
        What::Grading(p) => {
            let picture = Rect::from_min_size(pos2(left + ICON - 6.0, r.center().y - 9.0), vec2(PICTURE, 18.0));
            let texture = preset_texture(app, ui.ctx(), p, 64);
            let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            egui::Image::new((texture, picture.size())).uv(whole).corner_radius(3.0).paint_at(ui, picture);
            name = picture.max.x + 8.0;
            about = Some(p.description);
        }
        What::Effect(d) => {
            show_kind(ui, &t, at(ICON, 13.0), d);
            end = show_badges(ui, &t, r, d);
        }
    }
    let id = egui::Id::unique(("fx-name", id(line)));
    match about {
        Some(words) => {
            if ui.ctx().pointer_hover_pos().is_some_and(|p| r.intersect(ui.clip_rect()).contains(p)) {
                ui.interact(r, id, Sense::hover()).on_hover_text(crate::i18n::t(words));
            }
        }
        None => whole_name(ui, id, crate::i18n::t(&line.name), Rect::from_min_max(pos2(name, r.min.y), pos2(end, r.max.y)), FONT),
    }
}

/// Whether it is an effect or a transition.
fn show_kind(ui: &egui::Ui, t: &Tokens, r: Rect, d: &EffectDef) {
    let line = egui::Stroke::new(1.0, t.text_dim);
    ui.painter().rect_stroke(r, 2.0, line, egui::StrokeKind::Inside);
    if transition(d) {
        ui.painter().line_segment([r.left_bottom(), r.right_top()], line);
    } else {
        ui.painter().text(r.center(), Align2::CENTER_CENTER, "fx", Tokens::ui(8.0), t.text_dim);
    }
}

fn transition(d: &EffectDef) -> bool {
    matches!(d.kind, EffectKind::VideoTransition | EffectKind::AudioTransition)
}

/// Accelerated, 32-bit and YUV, at the end of the row; where they start.
fn show_badges(ui: &egui::Ui, t: &Tokens, r: Rect, d: &EffectDef) -> f32 {
    let mut end = r.max.x - 12.0;
    for words in badges(d) {
        let badge = Rect::from_center_size(pos2(end - 10.0, r.center().y), vec2(20.0, 14.0));
        ui.painter().rect_filled(badge, 4.0, t.hover);
        ui.painter().text(badge.center(), Align2::CENTER_CENTER, words, Tokens::ui(8.5), t.text_dim);
        end -= BADGE;
    }
    end
}

fn respond(app: &mut TomaApp, ui: &egui::Ui, rows: &mut Rows, shown: &Shown, all: &[Line]) -> Option<Asked> {
    let mut asked = None;
    for (i, action) in &shown.done {
        let Some(line) = all.get(*i) else { continue };
        match action {
            ItemAction::Menu { .. } => rows.menu = Some(*i),
            ItemAction::Drag { .. } => drag(ui, line),
            ItemAction::Click { times, .. } => match &line.what {
                What::Folder { key, open } => {
                    toggle(app, key, *open);
                }
                What::Ask { command, .. } => asked = Some(Asked::Presets((*command).to_owned(), String::new())),
                _ if *times != 2 => {}
                What::Effect(d) => asked = Some(Asked::Effect(d.id.to_owned())),
                What::Grading(_) => asked = Some(Asked::Grading(line.name.clone())),
                What::Preset { .. } => asked = Some(Asked::Presets("presets.apply".to_owned(), line.name.clone())),
            },
        }
    }
    let Some(line) = rows.menu.and_then(|i| all.get(i)) else { return asked };
    let from_menu = match &line.what {
        What::Effect(d) if transition(d) => transition_menu(app, &shown.response).then(|| Asked::Default(d.id.to_owned())),
        What::Grading(_) => apply_menu(app, &shown.response).then(|| Asked::Grading(line.name.clone())),
        What::Preset { own, .. } => presets::preset_menu(app, &shown.response, &line.name, *own),
        What::Folder { key, .. } if key == "Presets" || key.starts_with("Presets/") => presets::folder_menu(&shown.response),
        _ => None,
    };
    from_menu.or(asked)
}

fn drag(ui: &egui::Ui, line: &Line) {
    match &line.what {
        What::Effect(d) => super::start_drag_effect(ui, d.id),
        What::Grading(_) => super::start_drag_lumetri_preset(ui, &line.name),
        What::Preset { .. } => super::start_drag_effect(ui, &format!("preset:{}", line.name)),
        What::Folder { .. } | What::Ask { .. } => {}
    }
}

/// Close the folder that is open, or open it.
fn toggle(app: &mut TomaApp, key: &str, open: bool) {
    if open {
        app.ui.expanded_fx.retain(|saved| !folder_key_matches(saved, key));
    } else {
        app.ui.expanded_fx.push(key.to_owned());
    }
    // the wide panel shows the one clicked last as a grid
    if let Some(folder) = key.strip_prefix(COLOR_PRESETS_FOLDER_KEY).and_then(|k| k.strip_prefix('/')) {
        app.ui.lumetri_grid_folder = Some(folder.to_owned());
    }
    if key == "Presets" && !open {
        scan(app);
    }
}

/// Look for files put in `<data dir>/Effect Presets` while the app was running; those that did not change are
/// not read again.
fn scan(app: &mut TomaApp) {
    match app.session.execute("presets.scan", json!({})) {
        Ok(v) => {
            let count = |key: &str| v.get(key).and_then(serde_json::Value::as_u64).unwrap_or(0);
            let (imported, removed) = (count("imported"), count("removed"));
            let error = v.get("errors").and_then(|e| e.get(0)).and_then(serde_json::Value::as_str);
            if imported > 0 || removed > 0 {
                app.ui.status = tlf!("Preset library updated: {imported} loaded, {removed} removed", imported = imported, removed = removed);
            } else if let Some(e) = error {
                app.ui.status = e.to_owned();
            }
        }
        Err(e) => app.ui.status = e.to_string(),
    }
}

//! Search and selection are view state; mutations dispatch atomic owner-scoped commands.
use crate::own::Controls as _;
use std::rc::Rc;

use super::marker_properties::Owner;
use super::rows::{Look, Row};
use crate::TomaApp;
use crate::own::color;
use egui::{Color32, Rect, Sense, vec2};
use nodui_kit_core::view::ItemAction;
use serde::{Deserialize, Serialize};
use serde_json::json;
use toma_project::{Label, Marker};
use toma_time::Tick;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    pub source: bool,
    pub search: String,
    #[serde(skip)]
    pub owner: Option<Owner>,
    #[serde(skip)]
    pub selected: std::collections::BTreeSet<u64>,
    #[serde(skip)]
    pub anchor: Option<u64>,
    #[serde(skip)]
    pub project: Option<std::sync::Arc<()>>,
}

pub fn show(app: &mut TomaApp, ui: &mut egui::Ui, rect: Rect) {
    let mut state = std::mem::take(&mut app.ui.markers_panel);
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink(6.0)));
    let ui = &mut child;
    scopes(app, ui, &mut state);
    let response = ui.add(crate::widgets::text_line(&mut state.search).hint_text(tl!("Search name, notes, author")).desired_width(f32::INFINITY));
    app.auto.add_response("markers.search", &response, tl!("Search markers"));
    let owner = Owner::current(app, state.source);
    if owner != state.owner || state.project.as_ref().is_none_or(|p| !std::sync::Arc::ptr_eq(p, &app.session.project_instance)) {
        state.selected.clear();
        state.anchor = None;
        state.owner = owner;
        state.project = Some(app.session.project_instance.clone());
    }
    let Some((owner, (title, rate, drop, markers))) = owner.and_then(|owner| owner.details(app).map(|d| (owner, d))) else {
        ui.label(if state.source { tl!("No source clip open") } else { tl!("No sequence open") });
        app.ui.markers_panel = state;
        return;
    };
    ui.label(egui::RichText::new(title).color(app.tokens.text_dim));
    let hidden = app.session.state.hidden_marker_colors.clone();
    let hidden_custom = app.session.state.hidden_custom_marker_colors.clone();
    let mut customs = super::custom_colors::available(app);
    for c in markers.iter().filter_map(|m| m.custom_color) {
        if !customs.contains(&c) && customs.len() < 64 {
            customs.push(c);
        }
    }
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().interact_size.y = 18.0;
        ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
        for color in Label::ALL {
            let on = !hidden.contains(&color);
            let response = filter(ui, app.session.prefs.labels.rgb(color), on).on_hover_text(crate::i18n::t(color.name()));
            app.auto.add_response(&format!("markers.filter.{}", color.name()), &response, crate::i18n::t(color.name()));
            if response.clicked()
                && let Err(e) = app.session.execute("markers.filterColors", json!({"color":color.name(),"visible":!on}))
            {
                app.ui.status = e.to_string();
            }
        }
        for color in customs {
            let on = !hidden_custom.contains(&color);
            let response = filter(ui, color.0, on).on_hover_text(super::custom_colors::name(app, color));
            app.auto.add_response(&format!("markers.filter.{}", color.hex()), &response, &color.hex());
            if response.clicked()
                && let Err(e) = app.session.execute("markers.filterColors", json!({"color":color,"visible":!on}))
            {
                app.ui.status = e.to_string();
            }
        }
    });
    let query = state.search.to_lowercase();
    let shown: Vec<_> = markers
        .iter()
        .filter(|m| {
            m.custom_color.map_or(!hidden.contains(&m.color), |c| !hidden_custom.contains(&c))
                && (query.is_empty() || [&m.name, &m.comment, &m.author].iter().any(|s| s.to_lowercase().contains(&query)))
        })
        .collect();
    // Hidden rows are never accidental bulk-operation targets.
    let visible_ids: std::collections::BTreeSet<_> = shown.iter().map(|m| m.id.0).collect();
    state.selected.retain(|id| visible_ids.contains(id));
    ui.horizontal_wrapped(|ui| {
        let r = ui.press(tl!("Select all"));
        app.auto.add_response("markers.selectAll", &r, tl!("Select all visible markers"));
        if r.clicked() {
            state.selected = shown.iter().map(|m| m.id.0).collect();
        }
        // what is done to the chosen ones, once there are some
        if state.selected.is_empty() {
            return;
        }
        let r = ui.press(tl!("Delete"));
        app.auto.add_response("markers.deleteSelected", &r, tl!("Delete selected markers"));
        if r.clicked() {
            bulk(app, owner, &state.selected, "markers.delete", None);
        }
        let menu = ui.menu(tl!("Color"), |ui| {
            for preset in Label::ALL {
                let r = ui.press(crate::i18n::t(preset.name()));
                app.auto.add_response(&format!("markers.bulkColor.{}", preset.name()), &r, crate::i18n::t(preset.name()));
                if r.clicked() {
                    bulk(app, owner, &state.selected, "markers.edit", Some(preset.name()));
                    ui.close();
                }
            }
            for color in super::custom_colors::available(app) {
                let name = super::custom_colors::name(app, color);
                let r = ui.press(name);
                app.auto.add_response(&format!("markers.bulkColor.{}", color.hex()), &r, &color.hex());
                if r.clicked() {
                    bulk(app, owner, &state.selected, "markers.edit", Some(&color.hex()));
                    ui.close();
                }
            }
        });
        app.auto.add_response("markers.bulkColor", &menu.response, tl!("Color selected markers"));
        // Extended, so it moves to the next row whole instead of wrapping over the buttons.
        ui.add(egui::Label::new(tlf!("{count} selected", count = state.selected.len())).extend());
    });
    if shown.is_empty() {
        ui.label(if markers.is_empty() { tl!("No markers") } else { tl!("No matching markers") });
    } else {
        let r = Rect::from_min_max(egui::pos2(rect.min.x, ui.cursor().min.y), rect.max);
        let time = |tick| toma_time::format_time(tick, rate, drop, toma_time::TimeDisplay::Timecode, 48000);
        rows(app, ui, r, &mut state, owner, &shown, time);
    }
    app.ui.markers_panel = state;
}

/// Whose markers are listed, and the way to the colours.
fn scopes(app: &mut TomaApp, ui: &mut egui::Ui, state: &mut State) {
    let t = app.tokens;
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::hover());
    let mut x = row.min.x;
    for (source, scope) in [(false, "Sequence"), (true, "Source")] {
        let (label, id) = (crate::i18n::t(scope), format!("markers.scope.{scope}"));
        let wide = ui.painter().layout_no_wrap(label.to_owned(), crate::theme::Tokens::ui(12.0), t.text).size().x + 22.0;
        let r = Rect::from_min_size(egui::pos2(x, row.min.y + 2.0), vec2(wide, 24.0));
        let response = ui.interact(r, egui::Id::unique(&id), Sense::click());
        response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, state.source == source, label));
        crate::widgets::pill_tab(ui.painter(), r, label, state.source == source, response.hovered(), &t);
        app.auto.add_response(&id, &response, label);
        if response.clicked() {
            state.source = source;
        }
        x = r.max.x + 4.0;
    }
    let r = Rect::from_center_size(egui::pos2(row.max.x - 13.0, row.center().y), vec2(26.0, 26.0));
    let response = ui.interact(r, egui::Id::unique("markers.manageColors"), Sense::click()).on_hover_text(tl!("Manage Colors"));
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tl!("Manage Colors")));
    if response.hovered() {
        ui.painter().circle_filled(r.center(), 13.0, t.hover);
    }
    crate::icons::paint(ui.painter(), r.shrink(5.0), crate::icons::Icon::Gear, t.icon);
    app.auto.add_response("markers.manageColors", &response, tl!("Manage Colors"));
    if response.clicked() {
        super::palette_manager::open(app);
    }
}

/// When a marker is, for how long, and who made it.
fn when(m: &Marker, time: impl Fn(Tick) -> String) -> String {
    let mut line = time(m.start);
    if m.duration > Tick::ZERO {
        line.push_str(&format!("  ({})", time(m.duration)));
    }
    if m.kind == toma_project::MarkerKind::Chapter {
        line.push_str("  ");
        line.push_str(tl!("Chapter"));
    }
    if !m.author.is_empty() {
        line.push_str(&format!("  · {}", m.author));
    }
    line
}

fn rows(app: &mut TomaApp, ui: &mut egui::Ui, r: Rect, state: &mut State, owner: Owner, shown: &[&Marker], time: impl Fn(Tick) -> String) {
    let t = app.tokens;
    let mut rows = app.lists.take("markers", Look { tokens: t, font: 12.0, height: 44.0, lead: 0.0 });
    let visible = rows.visible(shown.len(), r.height());
    let name = |m: &Marker| if m.name.is_empty() { tl!("Marker").to_owned() } else { m.name.clone() };
    for i in visible.clone() {
        let Some(m) = shown.get(i) else { continue };
        let row = Row { chosen: state.selected.contains(&m.id.0), name: Rc::from(name(m)), under: Rc::from(when(m, &time)), ..Row::default() };
        rows.set(i, Row { at: 24.0, free: 4.0, ink: color(t.text), ..row });
    }
    let list = rows.show(ui, egui::Id::unique("markers-rows"), r, shown.len(), &[r.width() - 8.0]);
    let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(r).id_salt("markers-list"));
    inside.set_clip_rect(r.intersect(ui.clip_rect()));
    for (i, m) in shown.iter().enumerate() {
        let row = list.row(i);
        app.auto.add(&format!("markers.row.{}", m.id.0), row, &name(m));
        if visible.contains(&i) {
            let [red, green, blue] = m.custom_color.map_or_else(|| app.session.prefs.labels.rgb(m.color), |c| c.0);
            let bar = Rect::from_center_size(row.left_center() + vec2(14.0, 0.0), vec2(4.0, 28.0));
            inside.painter().rect_filled(bar, 2.0, Color32::from_rgb(red, green, blue));
            let over = inside.ctx().pointer_hover_pos().is_some_and(|p| row.intersect(inside.clip_rect()).contains(p));
            if over && !(m.author.is_empty() && m.comment.is_empty()) {
                let about = [&m.author, &m.comment].into_iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join("\n");
                inside.interact(row, egui::Id::unique(("markers-about", m.id.0)), Sense::hover()).on_hover_text(about);
            }
        }
    }
    for (i, action) in &list.done {
        let Some(m) = shown.get(*i) else { continue };
        match action {
            ItemAction::Menu { .. } => rows.menu = Some(*i),
            ItemAction::Drag { .. } => {}
            ItemAction::Click { times, .. } => {
                let mods = super::project_views::click_modifiers(ui);
                select(state, shown, *i, mods);
                if !state.source {
                    app.session.set_playhead(m.start);
                } else if let Err(e) = app.session.execute("source.setPlayhead", json!({"time":m.start.0})) {
                    app.ui.status = e.to_string();
                }
                if *times == 2 && !mods.command && !mods.shift {
                    super::marker_properties::open_owned(app, m, owner);
                }
            }
        }
    }
    if let Some(m) = rows.menu.and_then(|i| shown.get(i)) {
        list.response.context_menu(|ui| super::misc::marker_owned_menu(app, ui, m, "markers.menu", owner));
    }
    app.lists.keep("markers", rows);
}

/// Choose a marker, with Shift those up to it, and with Command that one too or no longer.
fn select(state: &mut State, shown: &[&Marker], i: usize, mods: egui::Modifiers) {
    let Some(id) = shown.get(i).map(|m| m.id.0) else { return };
    let from = state.anchor.filter(|_| mods.shift).and_then(|a| shown.iter().position(|m| m.id.0 == a));
    if let Some(from) = from {
        if !mods.command {
            state.selected.clear();
        }
        state.selected.extend(shown.iter().take(i.max(from) + 1).skip(i.min(from)).map(|m| m.id.0));
        return;
    }
    if !mods.command {
        state.selected.clear();
        state.selected.insert(id);
    } else if !state.selected.remove(&id) {
        state.selected.insert(id);
    }
    state.anchor = Some(id);
}

fn bulk(app: &mut TomaApp, owner: Owner, ids: &std::collections::BTreeSet<u64>, command: &str, color: Option<&str>) {
    let mut p = owner.params();
    p["markers"] = json!(ids);
    if let Some(color) = color {
        p["color"] = json!(color);
    }
    if let Err(e) = app.session.execute(command, p) {
        app.ui.status = e.to_string();
    }
}
fn filter(ui: &mut egui::Ui, rgb: [u8; 3], on: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::click());
    let [r, g, b] = rgb;
    let color = Color32::from_rgb(r, g, b);
    if on {
        ui.painter().rect_filled(rect.shrink(2.0), 3.0, color);
    } else {
        ui.painter().rect_stroke(rect.shrink(2.5), 3.0, egui::Stroke::new(1.0, color), egui::StrokeKind::Inside);
    }
    response
}

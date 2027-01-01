//! The List view of the Project panel: the bins, the clips in those that are open and the search bins as
//! rows, with the columns the person chose.
//! Automation ids: `<panel>.bin.<id>` and its `.toggle`, `<panel>.item.<id>` and its `.label`,
//! `project.searchBin.<id>`, `<panel>.list.header.<column>`, `<panel>.list.resize.<column>` and `<panel>.empty`.

use crate::own::Controls as _;
use std::collections::HashMap;
use std::rc::Rc;

use egui::{Rect, pos2, vec2};
use nodui_kit_core::view::ItemAction;
use serde_json::json;
use toma_engine::project_panel as pp;
use toma_project::{Bin, BinId, ItemId, ProjectItem};

use super::project::{Actions, Inst, View, font, open_bin};
use super::project_views::{
    Badge, Empty, OFFLINE, accept_bin_drop, accept_view_drop, background_menu, bin_menu, click_modifiers, elided_name, item_icon, item_menu, items_in_view,
    label_color, list_name_width, list_thumb_row_height, marquee, matches_filter, media_badge, name_room, note_hit, open_clicked, paint_badges, rename_field,
    select_clicked, slow_click_rename, thumb,
};
use super::rows::{Cell, Heading, Headings, Look, Row, Rows, Shown, whole_name};
use crate::TomaApp;
use crate::icons::{self, Icon};
use crate::own::color;
use crate::theme::Tokens;

/// Before the first column, for the label colours.
const LEAD: f32 = 26.0;
/// How far a row is to the right of the bin it is in.
const STEP: f32 = 14.0;

/// The lists on screen, by their panel, kept between passes.
#[derive(Default)]
pub(crate) struct ListViews(HashMap<String, Rows>);

#[derive(Clone, Copy, Debug, PartialEq)]
enum What {
    Bin { id: BinId, open: bool },
    Item(ItemId),
    Search { id: BinId, open: bool },
}

#[derive(Clone, Copy, Debug)]
struct Line {
    what: What,
    depth: usize,
}

/// How a list is laid out.
struct Plan {
    columns: Vec<pp::Column>,
    height: f32,
    font: f32,
    thumbs: bool,
}

impl Plan {
    fn new(app: &TomaApp, v: &View) -> Self {
        let font = font(app);
        let prefs = &app.session.prefs.project_panel;
        let mut columns = prefs.view.columns.clone();
        if let Some((name, width)) = &app.ui.project_panel.column_drag
            && let Some(c) = columns.iter_mut().find(|c| c.name == *name)
        {
            c.width = *width;
        }
        let height = if prefs.thumbnails { list_thumb_row_height(v.icon_size, font) } else { (font * 2.0).max(22.0) };
        // a zoomed thumbnail keeps room for the name beside it: the Name column is drawn wide enough
        // (its saved width is unchanged)
        if prefs.thumbnails
            && let Some(name) = columns.first_mut()
        {
            name.width = name.width.max(list_name_width(height));
        }
        Self { columns, height, font, thumbs: prefs.thumbnails }
    }

    fn name_width(&self) -> f32 {
        self.columns.first().map_or(200.0, |c| c.width)
    }

    /// Where a row this deep starts in its column.
    fn start(depth: usize) -> f32 {
        LEAD + depth as f32 * STEP
    }

    /// The thumbnail of a clip, when the list has them.
    fn picture(&self, line: &Line, r: Rect) -> Option<Rect> {
        let height = self.height - 6.0;
        let at = r.min + vec2(Self::start(line.depth) + STEP, 3.0);
        self.thumbs.then(|| Rect::from_min_size(at, vec2(height * 16.0 / 9.0, height)))
    }

    /// Where the icon of a row starts.
    fn icon(&self, line: &Line) -> f32 {
        let start = Self::start(line.depth) + STEP;
        match line.what {
            What::Item(_) if self.thumbs => start + (self.height - 6.0) * 16.0 / 9.0 + 4.0,
            _ => start,
        }
    }

    /// The cell with the name of a row, and with the field that changes it.
    fn name(&self, line: &Line, r: Rect) -> Rect {
        let left = r.min.x + self.icon(line) + if matches!(line.what, What::Item(_)) { 18.0 } else { 16.0 };
        let right = r.min.x + LEAD + self.name_width() - 4.0;
        // a bin deep in others keeps some room
        let right = if matches!(line.what, What::Item(_)) { right } else { right.max(left + 50.0) };
        Rect::from_min_max(pos2(left, r.min.y + 2.0), pos2(right.max(left), r.max.y - 2.0))
    }
}

/// The rows of `bin`, and of the bins that are open in it.
fn lines(app: &TomaApp, bin: &Bin, depth: usize, filter: &str, into: &mut Vec<Line>) {
    let (bins, items) = pp::bin_children(&app.session.project, bin, &app.session.prefs.project_panel.view.sort);
    for id in bins {
        let open = app.ui.expanded_bins.contains(&id.0) || !filter.is_empty();
        into.push(Line { what: What::Bin { id, open }, depth });
        if open && let Some(inside) = app.session.project.root.find_bin(id) {
            lines(app, inside, depth + 1, filter, into);
        }
    }
    into.extend(items.into_iter().filter(|id| matches_filter(app, *id, filter)).map(|id| Line { what: What::Item(id), depth }));
}

fn all_lines(app: &TomaApp, v: &View, filter: &str) -> Vec<Line> {
    let mut all = Vec::new();
    let project = &app.session.project;
    if let Some(bin) = project.root.find_bin(v.bin) {
        lines(app, bin, 0, filter, &mut all);
    }
    if v.inst == Inst::Main && v.bin == project.root.id {
        for found in &project.search_bins {
            let open = app.ui.expanded_bins.contains(&found.id.0);
            all.push(Line { what: What::Search { id: found.id, open }, depth: 0 });
            if open {
                let children = found.query.find(project).into_iter().map(toma_project::BinEntry::Item).collect();
                lines(app, &Bin { id: found.id, name: found.name.clone(), children }, 1, "", &mut all);
            }
        }
    }
    all
}

/// What a row shows.
fn describe(app: &TomaApp, plan: &Plan, line: &Line) -> Option<Row> {
    let (project, t) = (&app.session.project, &app.tokens);
    let name = plan.name(line, Rect::from_min_size(pos2(0.0, 0.0), vec2(0.0, plan.height)));
    let plain = |name: &str, chosen| Row { chosen, name: Rc::from(name), ink: color(t.text), ..Row::default() };
    let row = match line.what {
        What::Bin { id, .. } => plain(&project.root.find_bin(id)?.name, app.ui.project_panel.selected_bin == Some(id.0)),
        What::Search { id, .. } => {
            let found = project.search_bins.iter().find(|s| s.id == id)?;
            plain(&format!("{} ({})", found.name, found.query.find(project).len()), false)
        }
        What::Item(id) => {
            let it = project.item(id)?;
            let badge = media_badge(app, it);
            let (words, _) = name_room(&badge, name);
            Row {
                chosen: app.session.state.project_selection.contains(&id),
                chip: Some(color(label_color(app, it.label, it.custom_label_color))),
                ink: color(if badge.offline { OFFLINE } else { t.text }),
                free: 4.0 + name.max.x - words.max.x,
                cells: plan.columns.iter().skip(1).map(|c| cell(app, it, &c.name)).collect(),
                ..plain(&it.name, false)
            }
        }
    };
    Some(Row { at: name.min.x + 2.0, ..row })
}

fn cell(app: &TomaApp, it: &ProjectItem, column: &str) -> Cell {
    if column == "Label" {
        let chip = Some(color(label_color(app, it.label, it.custom_label_color)));
        return Cell { text: Rc::from(crate::i18n::t(&it.label_value())), chip };
    }
    let (text, _) = pp::cell(&app.session.project, it, column);
    let text = if column == "Media Type" { crate::i18n::t(&text) } else { &text };
    Cell { text: Rc::from(text), chip: None }
}

pub(super) fn show(app: &mut TomaApp, ui: &mut egui::Ui, rect: Rect, v: &View, filter: &str, actions: &mut Actions) {
    let plan = Plan::new(app, v);
    let all = all_lines(app, v, filter);
    let head = Rect::from_min_size(rect.min, vec2(rect.width(), (plan.font * 1.8).max(20.0)));
    let body = Rect::from_min_max(pos2(rect.min.x, head.max.y), rect.max);
    let look = Look { tokens: app.tokens, font: plan.font, height: plan.height, lead: LEAD };
    let mut lists = std::mem::take(&mut app.list_views);
    let mut rows = Rows::made(look, lists.0.remove(&v.prefix));
    let visible = rows.visible(all.len(), body.height());
    for i in visible.clone() {
        if let Some(row) = all.get(i).and_then(|line| describe(app, &plan, line)) {
            rows.set(i, row);
        }
    }
    let widths: Vec<f32> = plan.columns.iter().map(|c| c.width).collect();
    let shown = rows.show(ui, egui::Id::unique((&v.prefix, "list-view")), body, all.len(), &widths);
    if v.inst == Inst::Main
        && let Some(id) = app.ui.project_panel.reveal
        && let Some(i) = all.iter().position(|l| l.what == What::Item(ItemId(id)))
    {
        app.ui.project_panel.reveal = None;
        rows.reveal(ui.ctx(), i, body.height());
    }
    let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(body).id_salt((&v.prefix, "list-body")));
    inside.set_clip_rect(body.intersect(ui.clip_rect()));
    let was_selected = app.session.state.project_selection.clone();
    for (i, line) in all.iter().enumerate() {
        let r = shown.row(i);
        name_places(app, &inside, v, line, r);
        if visible.contains(&i) {
            show_line(app, &mut inside, v, &plan, line, r, actions);
        }
        if let What::Item(id) = line.what {
            let clicked = shown.done.iter().rev().find_map(|(k, action)| match action {
                ItemAction::Click { at, times, .. } if *k == i => {
                    let name = plan.name(line, Rect::from_min_size(pos2(0.0, 0.0), r.size()));
                    Some((name.contains(pos2(at.x, at.y)), *times))
                }
                _ => None,
            });
            slow_click_rename(app, &inside, clicked, id, was_selected.contains(&id));
        }
    }
    empty_space(app, &inside, v, &shown, body, actions);
    respond(app, &inside, v, &mut rows, &shown, &all, actions);
    headings(app, ui, v, &plan, head, shown.origin.x + LEAD, actions);
    lists.0.insert(v.prefix.clone(), rows);
    app.list_views = lists;
}

fn headings(app: &mut TomaApp, ui: &mut egui::Ui, v: &View, plan: &Plan, r: Rect, start: f32, actions: &mut Actions) {
    let columns: Vec<(String, f32)> = plan.columns.iter().map(|c| (c.name.clone(), c.width)).collect();
    let sort = app.session.prefs.project_panel.view.sort.clone();
    let pre = format!("{}.list", v.prefix);
    let headings = Headings { pre: &pre, columns: &columns, sort: Some((&sort.column, sort.descending)), font: plan.font, menu: tl!("Metadata Display…") };
    let mut drag = app.ui.project_panel.column_drag.take();
    let done = headings.show(app, ui, r, start, &mut drag);
    app.ui.project_panel.column_drag = drag;
    match done {
        Some(Heading::Sort(name)) => actions.push(("project.sort".into(), json!({"column": name}))),
        Some(Heading::Resized(name, width)) => actions.push(("project.columns.resize".into(), json!({"column": name, "width": width}))),
        Some(Heading::Menu) => actions.push(("projectPanel.metadataDisplay".into(), json!({}))),
        None => {}
    }
}

/// Tell the automation and the marquee where a row is.
fn name_places(app: &mut TomaApp, ui: &egui::Ui, v: &View, line: &Line, r: Rect) {
    let seen = r.intersect(ui.clip_rect());
    let project = app.session.project.clone();
    match line.what {
        What::Bin { id, .. } => {
            let Some(bin) = project.root.find_bin(id) else { return };
            app.auto.add(&format!("{}.bin.{}", v.prefix, id.0), seen, &bin.name);
            app.auto.add(&format!("{}.bin.{}.toggle", v.prefix, id.0), chevron(line, r), "Expand");
        }
        What::Search { id, .. } => {
            let Some(found) = project.search_bins.iter().find(|s| s.id == id) else { return };
            app.auto.add(&format!("project.searchBin.{}", id.0), seen, &found.name);
        }
        What::Item(id) => {
            let Some(it) = project.item(id) else { return };
            note_hit(ui, v, id, r);
            let name = format!("{}.item.{}", v.prefix, id.0);
            app.auto.add(&name, seen, &it.name);
            app.auto.add(&format!("{name}.label"), Rect::from_center_size(pos2(r.min.x + 13.0, r.center().y), vec2(12.0, 12.0)), &it.label_value());
            if app.session.state.project_selection.contains(&id) {
                app.auto.add(&format!("{name}.selected"), seen, "Selected");
            }
        }
    }
}

fn chevron(line: &Line, r: Rect) -> Rect {
    Rect::from_center_size(pos2(r.min.x + Plan::start(line.depth) + 5.0, r.center().y), vec2(14.0, 14.0))
}

/// What is over the words of a row: its icons, its picture, its badges and the field that renames it.
fn show_line(app: &mut TomaApp, ui: &mut egui::Ui, v: &View, plan: &Plan, line: &Line, r: Rect, actions: &mut Actions) {
    let t = app.tokens;
    let icon =
        Rect::from_center_size(pos2(r.min.x + plan.icon(line) + if matches!(line.what, What::Item(_)) { 7.0 } else { 6.0 }, r.center().y), vec2(14.0, 14.0));
    let place = plan.name(line, r);
    let fold =
        |ui: &egui::Ui, open| icons::paint(ui.painter(), chevron(line, r).shrink(2.0), if open { Icon::ChevronDown } else { Icon::ChevronRight }, t.text_dim);
    match line.what {
        What::Bin { id, open } => {
            fold(ui, open);
            icons::paint(ui.painter(), icon, Icon::Folder, t.hot_text);
            rename_field(app, ui, place, None, Some(id.0), &v.prefix);
            accept_bin_drop(app, ui, r, id.0, actions);
        }
        What::Search { open, .. } => {
            fold(ui, open);
            icons::paint(ui.painter(), icon, Icon::Search, t.icon);
        }
        What::Item(id) => {
            let Some(it) = app.session.project.item(id).cloned() else { return };
            if let Some(picture) = plan.picture(line, r) {
                thumb(app, ui, picture, &it, None);
            }
            icons::paint(ui.painter(), icon, item_icon(&it.kind), t.icon);
            if !rename_field(app, ui, place, Some(id.0), None, &v.prefix) {
                let badge = media_badge(app, &it);
                show_badges(app, ui, v, plan, &it, &badge, place);
            }
        }
    }
}

/// After the name: whether the clip is offline and has a proxy; and all of the name, for the pointer.
fn show_badges(app: &mut TomaApp, ui: &egui::Ui, v: &View, plan: &Plan, it: &ProjectItem, badge: &Badge, place: Rect) {
    let (room, badges) = name_room(badge, place);
    let words = room.with_min_x(room.min.x + 2.0);
    if badges {
        let name = elided_name(ui, &it.name, Tokens::ui(plan.font), app.tokens.text, words.width());
        let end = (words.min.x + name.size().x).min(room.max.x);
        paint_badges(app, ui, badge, pos2(end + 6.0, place.center().y), &v.prefix, it.id);
    }
    whole_name(ui, egui::Id::unique((&v.prefix, "row-name", it.id.0)), &it.name, words, plan.font);
}

/// Under the rows: a click there chooses nothing, two import, and a drag chooses what its rectangle touches.
fn empty_space(app: &mut TomaApp, ui: &egui::Ui, v: &View, shown: &Shown, body: Rect, actions: &mut Actions) {
    let under = shown.row(shown.count).min.y;
    let rest = Rect::from_min_max(pos2(body.min.x, under.min(body.max.y - 1.0)), body.max);
    app.auto.add(&format!("{}.empty", v.prefix), rest, "Empty area");
    let response = &shown.response;
    let free = !shown.under(ui.input(|i| i.pointer.press_origin()).or(response.interact_pointer_pos()));
    marquee(app, ui, v, &Empty { response, free }, shown.origin, actions);
    accept_view_drop(app, ui, rest, v, actions);
    if free && response.clicked() {
        app.ui.project_panel.selected_bin = None;
        actions.push(("project.select".into(), json!({"items": []})));
    }
    if free && response.double_clicked() {
        actions.push(("file.import".into(), json!({})));
    }
}

fn fold(app: &mut TomaApp, id: BinId, open: bool) {
    if open {
        app.ui.expanded_bins.retain(|x| *x != id.0);
    } else {
        app.ui.expanded_bins.push(id.0);
    }
}

/// Do what the person did to the rows.
fn respond(app: &mut TomaApp, ui: &egui::Ui, v: &View, rows: &mut Rows, shown: &Shown, all: &[Line], actions: &mut Actions) {
    for (i, action) in &shown.done {
        let Some(line) = all.get(*i) else { continue };
        match (line.what, *action) {
            (_, ItemAction::Menu { .. }) => rows.menu = Some(*i),
            (What::Item(id), ItemAction::Drag { .. }) => super::start_drag_item(ui, id),
            (What::Bin { id, .. }, ItemAction::Drag { .. }) => super::start_drag_bin(ui, id.0),
            (What::Search { .. }, ItemAction::Drag { .. }) => {}
            (What::Search { id, open }, ItemAction::Click { .. }) => fold(app, id, open),
            (What::Bin { id, open }, ItemAction::Click { at, times, .. }) => {
                let chosen = app.ui.project_panel.selected_bin == Some(id.0);
                if at.x < Plan::start(line.depth) + 12.0 || chosen && times != 2 {
                    fold(app, id, open);
                }
                app.ui.project_panel.selected_bin = Some(id.0);
                actions.push(("project.select".into(), json!({"items": []})));
                if times == 2
                    && let Err(e) = open_bin(app, v.inst, id.0, None, click_modifiers(ui))
                {
                    app.ui.status = e;
                }
            }
            (What::Item(id), ItemAction::Click { times, .. }) => {
                select_clicked(app, ui, id, actions, |app| items_in_view(app, v, &app.ui.project_search.to_ascii_lowercase()));
                let kind = app.session.project.item(id).map(|i| i.kind.clone());
                if times == 2
                    && let Some(kind) = kind
                {
                    open_clicked(id, &kind, actions);
                }
            }
        }
    }
    let about = rows.menu.and_then(|i| all.get(i)).map(|l| l.what);
    let here = (v.bin != app.session.project.root.id).then_some(v.bin.0);
    shown.response.context_menu(|ui| match about {
        Some(What::Item(id)) => {
            if let Some(kind) = app.session.project.item(id).map(|i| i.kind.clone()) {
                item_menu(app, ui, &v.prefix, id, &kind, actions);
            }
        }
        Some(What::Bin { id, .. }) => bin_menu(app, ui, v, id.0, actions),
        Some(What::Search { id, .. }) => {
            if ui.press(tl!("Delete Search Bin")).clicked() {
                actions.push(("project.deleteSearchBin".into(), json!({"bin": id.0})));
                ui.close();
            }
        }
        None => background_menu(app, ui, v, here, actions),
    });
}

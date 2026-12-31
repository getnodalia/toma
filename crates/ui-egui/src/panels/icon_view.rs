//! The Icon view of the Project panel, drawn by Nodui: the bins and the clips of a bin as cards, with their
//! marks, a rectangle that selects from the empty space, and bins that take what is dropped on them.
//! Automation ids: `<panel>.bin.<id>`, `<panel>.item.<id>` and `<panel>.empty`.

use std::collections::HashMap;
use std::rc::Rc;

use egui::{Color32, Rect, pos2, vec2};
use nodui_kit_core::view::ItemAction;
use serde_json::json;
use toma_project::{Bin, BinEntry, BinId, ItemId, ItemKind, ProjectItem};
use toma_time::Tick;

use super::cards::{
    self, About, Card, EDGE, INSIDE, MadeOf, NAME_H, Panel, Picture, REACH, SPLIT, WELL, columns, in_view, picture_of, reveal, split, tail_width, whole_name,
};
use super::clips::{hovered_time, marks_of};
use super::project::{Actions, Inst, View as Shown, font, open_bin, quantize};
use super::project_views::{
    Empty, accept_bin_drop, accept_view_drop, background_menu, bin_menu, click_modifiers, icon_order, item_icon, item_menu, items_in_view, label_color,
    marquee, media_badge, note_hit, offline_badge, open_clicked, rename_field, select_clicked, slow_click_rename,
};
use crate::TomaApp;
use crate::frames::{FrameKey, Rgba};
use crate::icons::{self, Icon};
use crate::own::color;

#[derive(Clone, Copy, Debug, PartialEq)]
enum What {
    Bin(BinId),
    Item(ItemId),
}

impl About for What {
    type Place = BinId;

    fn holds(&self) -> bool {
        matches!(self, Self::Bin(_))
    }

    fn labelled(&self) -> bool {
        matches!(self, Self::Item(_))
    }
}

/// The views on screen, by their panel, kept between passes.
#[derive(Default)]
pub(crate) struct IconViews(HashMap<String, Panel<What>>);

fn length(t: Tick) -> String {
    let s = t.seconds().max(0.0) as u64;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, (s / 60) % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

pub(super) fn show(app: &mut TomaApp, ui: &mut egui::Ui, rect: Rect, v: &Shown, filter: &str, actions: &mut Actions) {
    let Some(bin) = app.session.project.root.find_bin(v.bin).cloned() else { return };
    let columns = columns(rect.width(), v.icon_size);
    if v.inst == Inst::Main {
        app.ui.keys.icon_columns = columns;
    }
    let bins = bin.children.iter().filter(|_| filter.is_empty()).filter_map(|e| if let BinEntry::Bin(b) = e { Some(What::Bin(b.id)) } else { None });
    let about = bins.chain(icon_order(app, &bin, filter).into_iter().map(What::Item)).collect();
    let made_of = MadeOf { cards: about, tokens: app.tokens, font: font(app), size: v.icon_size, columns };
    let mut views = std::mem::take(&mut app.icon_views);
    let mut panel = match views.0.remove(&v.prefix) {
        Some(p) if p.made_of == made_of && p.place == v.bin => p,
        before => Panel::new(made_of, v.bin, before),
    };
    for card in &panel.cards {
        describe(app, &bin, card);
    }
    let (response, places) = panel.show(ui, egui::Id::unique((&v.prefix, "icon-view")), rect.size());
    let origin = response.rect.min;
    let was_selected = app.session.state.project_selection.clone();
    let done = panel.done.take();
    for (card, place) in panel.cards.iter_mut().zip(&places) {
        let picture = picture_of(*place);
        let click = done.iter().rev().find_map(|(what, action)| match action {
            ItemAction::Click { at, times, .. } if *what == card.what => Some((*at, *times)),
            _ => None,
        });
        match card.what {
            What::Bin(id) => show_bin(app, ui, v, card, id, picture, actions),
            What::Item(id) => {
                show_item(app, ui, v, card, id, picture);
                if v.inst == Inst::Main && app.ui.project_panel.reveal == Some(id.0) {
                    app.ui.project_panel.reveal = None;
                    reveal(&panel.scroll, picture.y_range().min - 8.0 - origin.y, picture.max.y + NAME_H + 6.0 - origin.y);
                }
                let clicked = click.map(|(at, times)| (at.y > picture.height() + REACH, times));
                slow_click_rename(app, ui, clicked, id, was_selected.contains(&id));
            }
        }
    }
    let under = places.iter().map(|p| p.max.y).fold(origin.y, f32::max);
    let rest = Rect::from_min_max(pos2(response.rect.min.x, under + 10.0), response.rect.max);
    app.auto.add(&format!("{}.empty", v.prefix), rest.intersect(ui.clip_rect()), "Empty area");
    let free = !cards::under(&places, ui.input(|i| i.pointer.press_origin()).or(response.interact_pointer_pos()));
    let top = origin - vec2(0.0, panel.scroll.offset.get() as f32);
    marquee(app, ui, v, &Empty { response: &response, free }, top, actions);
    accept_view_drop(app, ui, rest, v, actions);
    if free && response.clicked() {
        app.ui.project_panel.selected_bin = None;
        actions.push(("project.select".into(), json!({"items": []})));
    }
    if free && response.double_clicked() {
        actions.push(("file.import".into(), json!({})));
    }
    respond(app, ui, v, &mut panel, &response, done, actions);
    views.0.insert(v.prefix.clone(), panel);
    app.icon_views = views;
}

/// Bring the words of a card up to date.
fn describe(app: &TomaApp, bin: &Bin, card: &Card<What>) {
    let (name, tail) = match card.what {
        What::Bin(id) => {
            let Some(b) = bin.find_bin(id) else { return };
            card.face.chosen.set(app.ui.project_panel.selected_bin == Some(id.0));
            let mut inside = Vec::new();
            b.all_items(&mut inside);
            (b.name.as_str(), inside.len().to_string())
        }
        What::Item(id) => {
            let Some(it) = app.session.project.item(id) else { return };
            card.face.chosen.set(app.session.state.project_selection.contains(&id));
            card.face.label.set(color(label_color(app, it.label, it.custom_label_color)));
            (it.name.as_str(), length(it.duration()))
        }
    };
    for (signal, now) in [(&card.face.name, name), (&card.face.tail, tail.as_str())] {
        if *signal.get() != *now {
            signal.set(Rc::from(now));
        }
    }
}

/// Do what the person did to the cards.
fn respond(
    app: &mut TomaApp,
    ui: &egui::Ui,
    v: &Shown,
    panel: &mut Panel<What>,
    response: &egui::Response,
    done: Vec<(What, ItemAction)>,
    actions: &mut Actions,
) {
    if response.secondary_clicked() {
        // over none, unless one says so
        panel.menu = None;
    }
    let kind = |app: &TomaApp, id| app.session.project.item(id).map(|i| i.kind.clone());
    for (what, action) in done {
        match (what, action) {
            (_, ItemAction::Menu { .. }) => panel.menu = Some(what),
            (What::Item(id), ItemAction::Drag { .. }) => super::start_drag_item(ui, id),
            (What::Bin(id), ItemAction::Drag { .. }) => super::start_drag_bin(ui, id.0),
            (What::Item(id), ItemAction::Click { times, .. }) => {
                select_clicked(app, ui, id, actions, |app| items_in_view(app, v, &app.ui.project_search.to_ascii_lowercase()));
                if times == 2
                    && let Some(kind) = kind(app, id)
                {
                    open_clicked(id, &kind, actions);
                }
            }
            (What::Bin(id), ItemAction::Click { times, .. }) => {
                app.ui.project_panel.selected_bin = Some(id.0);
                actions.push(("project.select".into(), json!({"items": []})));
                if times == 2
                    && let Err(e) = open_bin(app, v.inst, id.0, None, click_modifiers(ui))
                {
                    app.ui.status = e;
                }
            }
        }
    }
    let menu = panel.menu;
    let here = (v.bin != app.session.project.root.id).then_some(v.bin.0);
    response.context_menu(|ui| match menu {
        Some(What::Item(id)) => {
            if let Some(kind) = kind(app, id) {
                item_menu(app, ui, &v.prefix, id, &kind, actions);
            }
        }
        Some(What::Bin(id)) => bin_menu(app, ui, v, id.0, actions),
        None => background_menu(app, ui, v, here, actions),
    });
}

/// Show in `picture` the frame of `it` at `at`, `width` wide on screen, or what kind it is until there is one.
fn show_frame(app: &mut TomaApp, ui: &egui::Ui, picture: &mut Picture, it: &ProjectItem, at: Option<Tick>, r: Rect) {
    let at = at.or_else(|| toma_engine::keyboard::poster_frame(it)).unwrap_or(Tick(it.duration().0 * 3 / 10));
    let frame: Option<(FrameKey, Option<std::sync::Arc<Rgba>>)> = app.thumbnail_frame(it.id, quantize(at), (r.width() as u32).clamp(96, 320));
    if let Some((key, Some(img))) = frame {
        picture.set(key, &img);
    }
    picture.stand_in(ui, item_icon(&it.kind), r, app.tokens.text_faint);
}

fn show_bin(app: &mut TomaApp, ui: &mut egui::Ui, v: &Shown, card: &mut Card<What>, id: BinId, r: Rect, actions: &mut Actions) {
    let name = card.face.name.get();
    app.auto.add(&format!("{}.bin.{}", v.prefix, id.0), r, &name);
    if !in_view(ui, card, r) {
        return;
    }
    let project = app.session.project.clone();
    let mut inside = Vec::new();
    if let Some(b) = project.root.find_bin(id) {
        b.all_items(&mut inside);
    }
    let seen = |i: &&ProjectItem| matches!(&i.kind, ItemKind::Media(m) if m.info.video.is_some());
    let shown: Vec<&ProjectItem> = inside.iter().filter_map(|id| project.item(*id)).filter(seen).take(INSIDE).collect();
    card.face.inside.set(shown.len());
    let (columns, _, size) = split(r.width(), shown.len());
    for (i, (it, picture)) in shown.iter().zip(&mut card.pictures).enumerate() {
        let at = r.min + vec2(WELL, WELL) + vec2((i % columns) as f32 * (size.x + SPLIT), (i / columns) as f32 * (size.y + SPLIT));
        show_frame(app, ui, picture, it, None, Rect::from_min_size(at, size));
    }
    if shown.is_empty() {
        let side = r.height() * 0.42;
        icons::paint(ui.painter(), Rect::from_center_size(r.center(), vec2(side, side)), Icon::Folder, app.tokens.text_dim);
    }
    let line = Rect::from_min_max(pos2(r.min.x, r.max.y + 2.0), pos2(r.max.x, r.max.y + 20.0));
    if !rename_field(app, ui, line, None, Some(id.0), &v.prefix) {
        let f = font(app);
        whole_name(ui, card, (&v.prefix, "bin-name", id.0), r.union(line), r.width() - tail_width(ui, card, f - 1.5) - 6.0, f);
    }
    accept_bin_drop(app, ui, r, id.0, actions);
}

fn show_item(app: &mut TomaApp, ui: &mut egui::Ui, v: &Shown, card: &mut Card<What>, id: ItemId, r: Rect) {
    let Some(it) = app.session.project.item(id).cloned() else { return };
    note_hit(ui, v, id, Rect::from_min_max(r.min, pos2(r.max.x, r.max.y + 20.0)));
    let name = format!("{}.item.{}", v.prefix, id.0);
    app.auto.add(&name, r, &it.name);
    if card.face.chosen.get() {
        let all = Rect::from_min_max(r.min - vec2(EDGE, EDGE), pos2(r.max.x + EDGE, r.max.y + NAME_H));
        app.auto.add(&format!("{name}.selected"), all.intersect(ui.clip_rect()), "Selected");
    }
    if !in_view(ui, card, r) {
        return;
    }
    let mut marks = marks_of(app, &it);
    let along = card.pointer.get().map(|p| (p.x - REACH) / r.width());
    let at = hovered_time(app, ui, along, &it);
    marks.head = at.map(|t| t.0 as f32 / it.duration().0.max(1) as f32);
    card.face.marks.set(marks);
    if let Some(picture) = card.pictures.first_mut() {
        show_frame(app, ui, picture, &it, at, r);
    }
    let foot = Rect::from_min_max(pos2(r.min.x, r.max.y - 25.0), r.max);
    if marks.range.is_some() {
        app.auto.add(&format!("{name}.inOut"), foot, "In/Out");
    }
    if marks.offline.is_some() {
        icons::paint(ui.painter(), Rect::from_center_size(pos2(foot.min.x + 17.0, foot.min.y + 10.0), vec2(13.0, 13.0)), Icon::Offline, Color32::WHITE);
        let badge = media_badge(app, &it);
        offline_badge(app, ui, foot, &v.prefix, id, &badge);
    } else {
        kinds(ui, &it, foot);
    }
    if marks.proxy.is_some() {
        app.auto.add(&format!("{name}.proxy"), Rect::from_min_size(pos2(r.max.x - 24.0, r.min.y + 5.0), vec2(19.0, 14.0)), "Proxy attached");
    }
    let f = font(app);
    let room = r.width() - tail_width(ui, card, f - 1.0) - 6.0;
    let line = Rect::from_min_size(pos2(r.min.x, r.max.y + 2.0), vec2(room, 18.0));
    if !rename_field(app, ui, line, Some(id.0), None, &v.prefix) {
        whole_name(ui, card, (&v.prefix, "item-name", id.0), r.union(line), room - 12.0, f);
    }
}

/// Whether a clip has picture and sound, at the end of its picture.
fn kinds(ui: &egui::Ui, it: &ProjectItem, foot: Rect) {
    let sequence = matches!(it.kind, ItemKind::Sequence(_));
    let mut right = foot.max.x - 5.0;
    for (has, icon) in [(it.has_audio(), Icon::Audio), (it.has_video() && !sequence, Icon::Film), (sequence, Icon::Sequence)] {
        if has {
            let r = Rect::from_min_max(pos2(right - 15.0, foot.max.y - 22.0), pos2(right, foot.max.y - 10.0));
            ui.painter().rect_filled(r, 3.0, Color32::from_black_alpha(160));
            icons::paint(ui.painter(), r.shrink(1.5), icon, Color32::from_rgb(0x8f, 0xb8, 0xf5));
            right -= 17.0;
        }
    }
}

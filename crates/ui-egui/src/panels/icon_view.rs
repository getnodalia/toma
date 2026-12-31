//! The Icon view of the Project panel, drawn by Nodui: the bins and the clips of a bin as cards, with their
//! marks, a rectangle that selects from the empty space, and bins that take what is dropped on them.
//! Automation ids: `<panel>.bin.<id>`, `<panel>.item.<id>` and `<panel>.empty`.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use egui::{Color32, Rect, Sense, pos2, vec2};
use nodui_kit_core::geometry::Point;
use nodui_kit_core::reactive::Signal;
use nodui_kit_core::scene::{Bitmap, Color, Stroke, TextStyle};
use nodui_kit_core::view::{self, Align, FrameStyle, ItemAction, ItemState, Scroll, Tiles, View};
use nodui_kit_egui::Host;
use serde_json::json;
use toma_project::{Bin, BinEntry, BinId, ItemId, ItemKind, ProjectItem};
use toma_time::Tick;

use super::clips::{Marks, fitted, hovered_time, marks_of, over};
use super::project::{Actions, Inst, View as Shown, font, open_bin, quantize};
use super::project_views::{
    Empty, OFFLINE, accept_bin_drop, accept_view_drop, background_menu, bin_menu, click_modifiers, elided_name, icon_order, item_icon, item_menu,
    items_in_view, label_color, marquee, media_badge, note_hit, offline_badge, open_clicked, rename_field, select_clicked, slow_click_rename,
};
use crate::TomaApp;
use crate::frames::{FrameKey, Rgba};
use crate::icons::{self, Icon};
use crate::own::{bitmap, color, items_at, scroll_bar};
use crate::theme::Tokens;

/// From a card's picture to the edge of what shows that it is chosen, and of what a press takes.
const EDGE: f32 = 6.0;
const REACH: f32 = 2.0;
/// Between the pictures of two cards, and from the panel to the first.
const GAP: f32 = 20.0;
const START: egui::Vec2 = vec2(12.0, 8.0);
const NAME_H: f32 = 22.0;
/// Between two rows.
const LINE: f32 = 10.0;
const WIDE: f32 = 16.0 / 9.0;
/// Around the pictures in a bin, and between them.
const WELL: f32 = 3.0;
const SPLIT: f32 = 2.0;
/// What a bin shows of its clips.
const INSIDE: usize = 4;
/// The space under the cards, however many there are, to press and drop on.
const REST: f32 = 40.0;

#[derive(Clone, Copy, Debug, PartialEq)]
enum What {
    Bin(BinId),
    Item(ItemId),
}

/// A picture, and the frame it is made from.
struct Picture {
    shown: Signal<Option<Rc<Bitmap>>>,
    frame: Option<FrameKey>,
}

/// What a card is drawn from.
#[derive(Clone)]
struct Face {
    chosen: Signal<bool>,
    name: Signal<Rc<str>>,
    /// After the name: how long a clip is, or how many a bin holds.
    tail: Signal<Rc<str>>,
    label: Signal<Color>,
    marks: Signal<Marks>,
    /// How many pictures a bin shows.
    inside: Signal<usize>,
}

struct Card {
    what: What,
    face: Face,
    pictures: Vec<Picture>,
    /// Where the pointer is over it.
    pointer: Signal<Option<Point>>,
}

/// The views on screen, by their panel, kept between passes.
#[derive(Default)]
pub(crate) struct IconViews(HashMap<String, Panel>);

/// What a view is made from; anything else makes another one.
#[derive(Clone, PartialEq)]
struct MadeOf {
    cards: Vec<What>,
    tokens: Tokens,
    font: f32,
    /// The width of a picture, and how many there are to a row.
    size: f32,
    columns: usize,
}

struct Panel {
    host: Host,
    made_of: MadeOf,
    bin: BinId,
    scroll: Scroll,
    cards: Vec<Card>,
    done: Rc<RefCell<Vec<(What, ItemAction)>>>,
    /// What the open menu is about: none for that of the empty space.
    menu: Option<What>,
}

impl Panel {
    /// `before` is the view this one takes the place of: what they share is not drawn anew.
    fn new(made_of: MadeOf, bin: BinId, before: Option<Self>) -> Self {
        let done = Rc::new(RefCell::new(Vec::new()));
        let (scroll, old) = match before {
            Some(p) if p.bin == bin => (p.scroll, p.cards),
            _ => Default::default(),
        };
        let mut old: Vec<Option<Card>> = old.into_iter().map(Some).collect();
        let mut cards = Vec::with_capacity(made_of.cards.len());
        let mut tiles = Vec::with_capacity(made_of.cards.len());
        for (i, what) in made_of.cards.iter().copied().enumerate() {
            // most often in the same place
            let same = |c: &Option<Card>| c.as_ref().is_some_and(|c| c.what == what);
            let at = if old.get(i).is_some_and(same) { Some(i) } else { old.iter().position(same) };
            let kept = at.and_then(|k| old.get_mut(k)).and_then(Option::take);
            let mut card = kept.unwrap_or_else(|| Card::new(what));
            let log = Rc::clone(&done);
            let on = move |action| log.borrow_mut().push((what, action));
            tiles.push(card.view(&made_of, on));
            cards.push(card);
        }
        let cell = made_of.size + GAP;
        let grid = view::tiles(Tiles { narrowest: cell, gap: 0.0, most: made_of.columns }, tiles);
        let left = START.x - EDGE;
        let grid = view::row_with(0.0, Align::Start, [space(left, 0.0), view::sized(Some(cell * made_of.columns as f32), None, grid)]);
        let content = view::column_with(0.0, Align::Stretch, [space(0.0, START.y - EDGE), grid, space(0.0, REST)]);
        let content = view::scroll(scroll.clone(), content).flex(1.0);
        let host = Host::new(view::leave_keyboard(view::row([content, scroll_bar(scroll.clone(), &made_of.tokens)])));
        Self { host, made_of, bin, scroll, cards, done, menu: None }
    }
}

impl Card {
    fn new(what: What) -> Self {
        let face = Face {
            chosen: Signal::new(false),
            name: Signal::new(Rc::from("")),
            tail: Signal::new(Rc::from("")),
            label: Signal::new(Color::default()),
            marks: Signal::new(Marks::default()),
            inside: Signal::new(0),
        };
        let count = if matches!(what, What::Bin(_)) { INSIDE } else { 1 };
        let pictures = (0..count).map(|_| Picture { shown: Signal::new(None), frame: None }).collect();
        Self { what, face, pictures, pointer: Signal::new(None) }
    }

    fn view(&mut self, of: &MadeOf, on: impl Fn(ItemAction) + 'static) -> View {
        let t = of.tokens;
        let bin = matches!(self.what, What::Bin(_));
        let mut state = None;
        let thing = view::item(self.face.name.clone(), self.face.chosen.clone(), on, |s| {
            state = Some(s.clone());
            let height = of.size / WIDE;
            let pictures: Vec<_> = self.pictures.iter().map(|p| p.shown.clone()).collect();
            let picture = if bin { well(&t, of.size, pictures, self.face.inside.clone()) } else { still(&t, height, pictures, &self.face) };
            let name = view::sized(None, Some(NAME_H), foot(of, bin, &self.face));
            let inside = view::column_with(0.0, Align::Stretch, [space(0.0, REACH), view::sized(None, Some(height), picture), name]);
            view::frame(Point::new(REACH, 0.0), FrameStyle::default(), inside)
        });
        let Some(state) = state else { return thing };
        self.pointer = state.pointer.clone();
        let margin = EDGE - REACH;
        let inside = view::column_with(0.0, Align::Stretch, [space(0.0, margin), thing]);
        let back = view::frame(Point::new(margin, 0.0), behind(&t, bin, self.face.chosen.clone(), state), inside);
        let row = view::row_with(0.0, Align::Start, [view::sized(Some(of.size + 2.0 * EDGE), None, back)]);
        view::column_with(0.0, Align::Stretch, [row, space(0.0, LINE)])
    }
}

fn space(width: f32, height: f32) -> View {
    view::sized(Some(width), Some(height), view::empty())
}

/// What is behind a card: whether it is chosen, and for a bin whether the pointer is over it.
fn behind(t: &Tokens, bin: bool, chosen: Signal<bool>, state: ItemState) -> impl Fn() -> FrameStyle + 'static {
    let (fill, hover, accent, focus) = (color(t.row_selected), color(t.hover), color(t.accent), color(t.text));
    let radius = t.radius_sm + if bin { 4.0 } else { 0.0 };
    move || {
        let on = chosen.get();
        let line = if state.press.marked.get() {
            Stroke { width: 1.5, color: focus }
        } else if on && !bin {
            Stroke { width: 1.5, color: accent }
        } else {
            Stroke::default()
        };
        let fill = if on {
            fill
        } else if bin && state.press.hovered.get() {
            hover
        } else {
            Color::default()
        };
        FrameStyle { fill, stroke: line, radius }
    }
}

/// How round a picture this tall is.
fn round(height: f32) -> f32 {
    10.0_f32.min(height / 5.0)
}

/// The picture of a clip, and what is over it.
fn still(t: &Tokens, height: f32, pictures: Vec<Signal<Option<Rc<Bitmap>>>>, face: &Face) -> View {
    let (marks, accent) = (face.marks.clone(), t.accent);
    let mut parts: Vec<View> = pictures.into_iter().map(|p| on_black(p, face.name.clone(), round(height), WIDE)).collect();
    parts.push(view::dynamic(move || over(marks.get(), accent)));
    view::stack(Align::Stretch, parts)
}

fn on_black(picture: Signal<Option<Rc<Bitmap>>>, name: Signal<Rc<str>>, radius: f32, wide: f32) -> View {
    let field = FrameStyle { fill: color(Color32::from_rgb(12, 12, 12)), radius, ..FrameStyle::default() };
    let picture = view::dynamic(move || picture.get().map_or_else(view::empty, |b| fitted(&name.get(), b, radius, wide)));
    view::stack(Align::Stretch, [view::frame(Point::ZERO, field, view::empty()), picture])
}

/// (columns, rows, the size of each) of `count` pictures in a bin this wide.
fn split(width: f32, count: usize) -> (usize, usize, egui::Vec2) {
    let (columns, rows) = if count < 2 { (1, 1) } else { (2, count.div_ceil(2)) };
    let share = |whole: f32, n: usize| ((whole - 2.0 * WELL - SPLIT * (n - 1) as f32) / n as f32).max(1.0);
    (columns, rows, vec2(share(width, columns), share(width / WIDE, rows)))
}

/// A bin: the pictures of its first clips in a quiet well, since they carry the colour.
fn well(t: &Tokens, width: f32, pictures: Vec<Signal<Option<Rc<Bitmap>>>>, inside: Signal<usize>) -> View {
    let field = FrameStyle { fill: color(t.field_bg), radius: t.radius_sm, ..FrameStyle::default() };
    let pictures = view::dynamic(move || {
        let count = inside.get().min(pictures.len());
        let (columns, _, size) = split(width, count);
        let picture = |p: &Signal<_>| view::sized(Some(size.x), Some(size.y), on_black(p.clone(), Signal::new(Rc::from("")), round(size.y), size.x / size.y));
        let rows = pictures.get(..count).unwrap_or_default().chunks(columns);
        let rows = rows.map(|row| view::row_with(SPLIT, Align::Start, row.iter().map(picture)));
        view::column_with(SPLIT, Align::Stretch, rows)
    });
    view::frame(Point::new(WELL, WELL), field, pictures)
}

/// Under the picture: the label and the name, and what comes after it.
fn foot(of: &MadeOf, bin: bool, face: &Face) -> View {
    let (text, dim, off) = (color(of.tokens.text), color(of.tokens.text_dim), color(OFFLINE));
    let marks = face.marks.clone();
    let ink = move || if marks.get().offline.is_some() { off } else { text };
    let name = view::styled_text(face.name.clone(), TextStyle::new(of.font - 0.5).one_line(), ink).flex(1.0);
    let tail = view::styled_text(face.tail.clone(), TextStyle::new(of.font - if bin { 1.5 } else { 1.0 }).one_line(), dim);
    let mut parts = Vec::new();
    if !bin {
        let label = face.label.clone();
        let chip = view::frame(Point::ZERO, move || FrameStyle { fill: label.get(), radius: 1.5, ..FrameStyle::default() }, view::empty());
        parts.push(view::sized(Some(8.0), Some(10.0), chip));
        parts.push(space(4.0, 0.0));
    }
    parts.extend([name, space(6.0, 0.0), tail]);
    view::row_with(0.0, Align::Center, parts)
}

fn length(t: Tick) -> String {
    let s = t.seconds().max(0.0) as u64;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, (s / 60) % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

pub(super) fn show(app: &mut TomaApp, ui: &mut egui::Ui, rect: Rect, v: &Shown, filter: &str, actions: &mut Actions) {
    let Some(bin) = app.session.project.root.find_bin(v.bin).cloned() else { return };
    let columns = ((rect.width() - START.x) / (v.icon_size + GAP)).floor().max(1.0) as usize;
    if v.inst == Inst::Main {
        app.ui.keys.icon_columns = columns;
    }
    let bins = bin.children.iter().filter(|_| filter.is_empty()).filter_map(|e| if let BinEntry::Bin(b) = e { Some(What::Bin(b.id)) } else { None });
    let cards = bins.chain(icon_order(app, &bin, filter).into_iter().map(What::Item)).collect();
    let made_of = MadeOf { cards, tokens: app.tokens, font: font(app), size: v.icon_size, columns };
    let mut views = std::mem::take(&mut app.icon_views);
    let mut panel = match views.0.remove(&v.prefix) {
        Some(p) if p.made_of == made_of && p.bin == v.bin => p,
        before => Panel::new(made_of, v.bin, before),
    };
    for card in &panel.cards {
        describe(app, &bin, card);
    }
    let response = panel.host.show_as(ui, egui::Id::unique((&v.prefix, "icon-view")), rect.size());
    let origin = response.rect.min;
    let places: Vec<Rect> = items_at(&panel.host, origin).into_iter().map(|r| r.shrink2(vec2(REACH, 0.0))).collect();
    let was_selected = app.session.state.project_selection.clone();
    let done = panel.done.take();
    for (card, place) in panel.cards.iter_mut().zip(&places) {
        let picture = Rect::from_min_size(place.min + vec2(0.0, REACH), vec2(place.width(), place.width() / WIDE));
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
    let over_card = |at: Option<egui::Pos2>| at.is_some_and(|at| places.iter().any(|p| p.expand2(vec2(REACH, 0.0)).contains(at)));
    let free = !over_card(ui.input(|i| i.pointer.press_origin()).or(response.interact_pointer_pos()));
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

/// Scroll as little as it takes to show from `top` to `bottom` of the part in view.
fn reveal(scroll: &Scroll, top: f32, bottom: f32) {
    let below = f64::from(bottom) - scroll.view.get();
    if top < 0.0 {
        scroll.scroll_to(scroll.offset.get() + f64::from(top));
    } else if below > 0.0 {
        scroll.scroll_to(scroll.offset.get() + below.min(f64::from(top)));
    }
}

/// Bring the words of a card up to date.
fn describe(app: &TomaApp, bin: &Bin, card: &Card) {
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
fn respond(app: &mut TomaApp, ui: &egui::Ui, v: &Shown, panel: &mut Panel, response: &egui::Response, done: Vec<(What, ItemAction)>, actions: &mut Actions) {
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
    if let Some((key, Some(img))) = frame
        && picture.frame != Some(key)
    {
        picture.shown.set(Some(Rc::new(bitmap(&img))));
        picture.frame = Some(key);
    }
    if picture.shown.get().is_none() {
        let side = r.height().min(28.0) * 0.8;
        icons::paint(ui.painter(), Rect::from_center_size(r.center(), vec2(side, side)), item_icon(&it.kind), app.tokens.text_faint);
    }
}

/// Whether `r` is in view; a card that is not keeps no pictures.
fn in_view(ui: &egui::Ui, card: &mut Card, r: Rect) -> bool {
    let seen = r.expand2(vec2(EDGE, NAME_H)).intersects(ui.clip_rect());
    if !seen {
        for p in &mut card.pictures {
            p.frame = None;
            p.shown.set(None);
        }
    }
    seen
}

/// The full name of a card under the pointer whose name is cut.
fn whole_name(ui: &egui::Ui, card: &Card, pre: &str, r: Rect, room: f32, font: f32) {
    if card.pointer.get().is_none() {
        return;
    }
    let name = card.face.name.get();
    let g = elided_name(ui, &name, Tokens::ui(font - 0.5), Color32::WHITE, room);
    if g.elided || g.size().x > room {
        let id = match card.what {
            What::Bin(id) => (pre, "bin-name", id.0),
            What::Item(id) => (pre, "item-name", id.0),
        };
        ui.interact(r, egui::Id::unique(id), Sense::hover()).on_hover_text(&*name);
    }
}

/// How wide what comes after the name is.
fn tail_width(ui: &egui::Ui, card: &Card, size: f32) -> f32 {
    ui.painter().layout_no_wrap(card.face.tail.get().to_string(), Tokens::ui(size), Color32::WHITE).size().x
}

fn show_bin(app: &mut TomaApp, ui: &mut egui::Ui, v: &Shown, card: &mut Card, id: BinId, r: Rect, actions: &mut Actions) {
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
        whole_name(ui, card, &v.prefix, r.union(line), r.width() - tail_width(ui, card, f - 1.5) - 6.0, f);
    }
    accept_bin_drop(app, ui, r, id.0, actions);
}

fn show_item(app: &mut TomaApp, ui: &mut egui::Ui, v: &Shown, card: &mut Card, id: ItemId, r: Rect) {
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
        whole_name(ui, card, &v.prefix, r.union(line), room - 12.0, f);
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

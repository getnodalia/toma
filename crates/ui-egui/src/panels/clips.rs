//! Edit workspace ▸ Media: every clip of the project as large thumbnails, two to a row, with the
//! effects and the title templates one pill away. Bins and metadata stay in the Project panel.
//! The clips are drawn by Nodui. Automation ids: `media.tab.<clips|effects|titles>`, `media.import`,
//! `media.item.<id>`, `media.rename`.

use std::cell::RefCell;
use std::rc::Rc;

use egui::{Color32, Rect, Sense, pos2, vec2};
use nodui_kit_core::access::Role;
use nodui_kit_core::geometry::Point;
use nodui_kit_core::reactive::Signal;
use nodui_kit_core::scene::{Bitmap, Color, Stroke, TextStyle};
use nodui_kit_core::view::{self, Align, FrameStyle, ItemAction, ItemState, Scroll, Tiles, View};
use nodui_kit_egui::Host;
use serde_json::json;
use toma_project::{ItemId, ItemKind, ProjectItem};
use toma_time::Tick;

use super::project::{Actions, Hover, font, quantize};
use super::project_views::{OFFLINE, elided_name, item_icon, item_menu, media_badge, offline_badge, open_clicked, rename_field, select_clicked};
use crate::TomaApp;
use crate::frames::FrameKey;
use crate::icons::{self, Icon};
use crate::own::{bitmap, color, scroll_bar};
use crate::theme::Tokens;

const HEAD_H: f32 = 34.0;
/// From the island's edge to what it holds, under its title.
const MARGIN: f32 = 16.0;

pub fn show(app: &mut TomaApp, ui: &mut egui::Ui, rect: Rect) {
    let head = Rect::from_min_size(rect.min + vec2(MARGIN, 6.0), vec2(rect.width() - 2.0 * MARGIN, HEAD_H - 8.0));
    header(app, ui, head);
    let body = Rect::from_min_max(pos2(rect.min.x, rect.min.y + HEAD_H), rect.max);
    match app.ui.media_tab {
        1 => crate::panels::effects::show(app, ui, body),
        2 => crate::panels::graphics_templates::essential_graphics(app, ui, body),
        _ => grid(app, ui, body),
    }
}

fn header(app: &mut TomaApp, ui: &mut egui::Ui, head: Rect) {
    let t = app.tokens;
    let mut x = head.min.x;
    for (k, key, label) in [(0u8, "clips", tl!("Clips")), (1, "effects", tl!("Effects")), (2, "titles", tl!("Titles"))] {
        let w = ui.painter().layout_no_wrap(label.to_string(), Tokens::ui(12.0), t.text).size().x + 22.0;
        let r = Rect::from_min_size(pos2(x, head.min.y), vec2(w, head.height()));
        let id = format!("media.tab.{key}");
        let resp = ui.interact(r, egui::Id::unique(&id), Sense::click());
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, app.ui.media_tab == k, label));
        crate::widgets::pill_tab(ui.painter(), r, label, app.ui.media_tab == k, resp.hovered(), &t);
        app.auto.add(&id, r, label);
        if resp.clicked() {
            app.ui.media_tab = k;
        }
        x = r.max.x + 4.0;
    }
    let add = Rect::from_center_size(pos2(head.max.x - 13.0, head.center().y), vec2(26.0, 26.0));
    if add.min.x > x {
        let resp = ui.interact(add, egui::Id::unique("media.import"), Sense::click()).on_hover_text(tl!("Import media"));
        ui.painter().circle_filled(add.center(), 13.0, if resp.hovered() { t.hover } else { t.field_bg });
        icons::paint(ui.painter(), add.shrink(6.0), Icon::Plus, t.text);
        app.auto.add("media.import", add, "Import media");
        if resp.clicked()
            && let Err(e) = crate::menus::invoke(app, ui.ctx(), "file.import", json!({}))
        {
            app.ui.status = e;
        }
    }
}

/// One clip's tile, and what it is drawn from.
struct Card {
    id: ItemId,
    chosen: Signal<bool>,
    name: Signal<Rc<str>>,
    picture: Signal<Option<Rc<Bitmap>>>,
    marks: Signal<Marks>,
    /// Where the pointer is over it.
    pointer: Signal<Option<Point>>,
    /// The frame its picture is made from.
    frame: Option<FrameKey>,
}

/// What a clip says over its picture.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Marks {
    /// Its In and Out, from 0 to 1.
    range: Option<(f32, f32)>,
    /// The time under the pointer, from 0 to 1.
    head: Option<f32>,
    offline: Option<&'static str>,
    /// Whether the proxy it has is used.
    proxy: Option<bool>,
}

/// The clips, kept between passes.
#[derive(Default)]
pub(crate) struct Clips(Option<Panel>);

struct Panel {
    host: Host,
    /// What it is made from; other clips or another theme make another one.
    made_of: (Vec<ItemId>, Tokens, f32),
    scroll: Scroll,
    cards: Vec<Card>,
    done: Rc<RefCell<Vec<(ItemId, ItemAction)>>>,
    /// The clip whose menu is open.
    menu: Option<ItemId>,
}

/// The tiles touch: each has the margin that shows it is chosen.
const TILES: Tiles = Tiles { narrowest: 126.0 + 2.0 * EDGE, gap: GAP - 2.0 * EDGE, most: 4 };
const GAP: f32 = 14.0;
/// From the edge of a tile to its picture.
const EDGE: f32 = 6.0;
const NAME_H: f32 = 22.0;
const ROUND: f32 = 10.0;
const WIDE: f32 = 16.0 / 9.0;
const BLUE: Color32 = Color32::from_rgb(0x5a, 0x9b, 0xf0);
const RED: Color32 = Color32::from_rgb(0x5c, 0x10, 0x16);

impl Panel {
    fn new(ids: Vec<ItemId>, t: Tokens, font: f32, scroll: Scroll) -> Self {
        let done = Rc::new(RefCell::new(Vec::new()));
        let mut cards = Vec::with_capacity(ids.len());
        let mut tiles = Vec::with_capacity(ids.len());
        for id in &ids {
            let (chosen, name) = (Signal::new(false), Signal::new(Rc::from("")));
            let (picture, marks) = (Signal::new(None), Signal::new(Marks::default()));
            let mut pointer = Signal::new(None);
            let (id, log) = (*id, Rc::clone(&done));
            let on = move |action| log.borrow_mut().push((id, action));
            tiles.push(view::item(name.clone(), chosen.clone(), on, |state| {
                pointer = state.pointer.clone();
                tile(&t, font, (chosen.clone(), name.clone(), picture.clone(), marks.clone()), state)
            }));
            cards.push(Card { id, chosen, name, picture, marks, pointer, frame: None });
        }
        let tiles = view::tiles(TILES, tiles);
        let content = view::scroll(scroll.clone(), tiles).flex(1.0);
        let host = Host::new(view::leave_keyboard(view::row([content, scroll_bar(scroll.clone(), &t)])));
        Self { host, made_of: (ids, t, font), scroll, cards, done, menu: None }
    }
}

type Shows = (Signal<bool>, Signal<Rc<str>>, Signal<Option<Rc<Bitmap>>>, Signal<Marks>);

/// A clip: its picture over its name.
fn tile(t: &Tokens, font: f32, (chosen, name, picture, marks): Shows, state: ItemState) -> View {
    let field = FrameStyle { fill: color(Color32::from_rgb(12, 12, 12)), radius: ROUND, ..FrameStyle::default() };
    let shown = name.clone();
    let accent = t.accent;
    let picture = view::stack(
        Align::Stretch,
        [
            view::frame(Point::ZERO, field, view::empty()),
            view::dynamic(move || picture.get().map_or_else(view::empty, |b| fitted(&shown.get(), b))),
            view::dynamic({
                let marks = marks.clone();
                move || over(marks.get(), accent)
            }),
        ],
    );
    let ink = {
        let (text, off) = (color(t.text), color(OFFLINE));
        move || if marks.get().offline.is_some() { off } else { text }
    };
    let name = view::styled_text(name, TextStyle::new(font).one_line(), ink).flex(1.0);
    let name = view::sized(None, Some(NAME_H), view::row_with(0.0, Align::Center, [name]));
    let face = view::column_with(0.0, Align::Stretch, [view::proportion(WIDE, picture), name, gap()]);
    let (accent, fill, focus) = (color(t.accent), color(t.row_selected), color(t.text));
    let radius = t.radius_sm;
    let back = move || {
        let on = chosen.get();
        let line = if on {
            Stroke { width: 1.5, color: accent }
        } else if state.press.focused.get() {
            Stroke { width: 1.5, color: focus }
        } else {
            Stroke::default()
        };
        FrameStyle { fill: if on { fill } else { Color::default() }, stroke: line, radius }
    };
    view::column_with(0.0, Align::Stretch, [view::frame(Point::new(EDGE, EDGE), back, face), gap()])
}

/// Between a name and the edge of its tile, and between that and the next row.
fn gap() -> View {
    view::sized(None, Some(4.0), view::empty())
}

/// The whole picture in the tile, with room at its sides or over it when it has another shape.
fn fitted(name: &str, bitmap: Rc<Bitmap>) -> View {
    let shape = bitmap.width.max(1) as f32 / bitmap.height.max(1) as f32;
    if (shape / WIDE - 1.0).abs() < 0.02 {
        return view::image(name, bitmap, ROUND);
    }
    // a picture with bars at its sides keeps its own corners
    let parts = [view::empty().flex(1.0), view::proportion(shape, view::image(name, bitmap, 0.0)), view::empty().flex(1.0)];
    if shape > WIDE { view::column_with(0.0, Align::Stretch, parts) } else { view::row_with(0.0, Align::Stretch, parts) }
}

/// A part of the width that a row can share out.
fn share(v: f32) -> f32 {
    v.clamp(0.0, 1.0).max(0.001)
}

fn over(m: Marks, accent: Color32) -> View {
    let solid = |c: Color32, radius: f32| FrameStyle { fill: color(c), radius, ..FrameStyle::default() };
    let mut parts = Vec::new();
    if let Some((from, to)) = m.range {
        // clear of the round corners
        let (from, to) = (from.clamp(0.04, 0.94), to.clamp(0.06, 0.96));
        let bar = view::row_with(
            0.0,
            Align::Stretch,
            [
                view::empty().flex(share(from)),
                view::frame(Point::ZERO, solid(BLUE, 2.0), view::empty()).flex(share(to - from)),
                view::empty().flex(share(1.0 - to)),
            ],
        );
        parts.push(low(4.0, view::sized(None, Some(4.0), bar)));
    }
    if let Some(at) = m.head {
        let line = view::sized(Some(1.0), None, view::frame(Point::ZERO, solid(BLUE, 0.0), view::empty()));
        parts.push(view::row_with(0.0, Align::Stretch, [view::empty().flex(share(at)), line, view::empty().flex(share(1.0 - at))]));
    }
    if let Some(what) = m.offline {
        let text = view::styled_text(what, TextStyle::new(10.5).one_line(), color(Color32::WHITE));
        let text = view::row_with(0.0, Align::Center, [view::sized(Some(18.0), None, view::empty()), text]);
        let chip = view::frame(Point::new(6.0, 0.0), solid(RED, 6.0), view::sized(None, Some(20.0), text));
        parts.push(low(5.0, view::row_with(0.0, Align::Stretch, [view::sized(Some(5.0), None, view::empty()), chip])));
    }
    if let Some(used) = m.proxy {
        let letter = view::styled_text("P", TextStyle::new(10.0).one_line(), color(Color32::WHITE));
        let chip = view::frame(Point::new(6.0, 0.0), solid(if used { accent } else { Color32::from_gray(70) }, 5.0), letter);
        let line = view::row_with(0.0, Align::Start, [view::empty().flex(1.0), chip, view::sized(Some(5.0), None, view::empty())]);
        parts.push(view::column_with(5.0, Align::Stretch, [view::empty(), line]));
    }
    view::stack(Align::Stretch, parts)
}

/// `child` at the bottom, this far from it.
fn low(margin: f32, child: View) -> View {
    view::column_with(0.0, Align::Stretch, [view::empty().flex(1.0), child, view::sized(None, Some(margin), view::empty())])
}

fn marks_of(app: &TomaApp, it: &ProjectItem) -> Marks {
    let length = it.duration();
    let (from, to) = match &it.kind {
        ItemKind::Media(m) => (m.mark_in, m.mark_out),
        _ => (None, None),
    };
    let part = |t: Tick| (t.0 as f32 / length.0.max(1) as f32).clamp(0.0, 1.0);
    let range = (from.is_some() || to.is_some()) && length.0 > 0;
    let end = to.map_or(length, |o| o + it.frame_rate().frame_duration());
    let badge = media_badge(app, it);
    Marks {
        range: range.then(|| (part(from.unwrap_or(Tick::ZERO)), part(end))),
        head: None,
        offline: badge.offline.then_some(badge.offline_text),
        proxy: badge.proxy.then_some(badge.proxy_on),
    }
}

fn grid(app: &mut TomaApp, ui: &mut egui::Ui, rect: Rect) {
    let t = app.tokens;
    let mut ids = Vec::new();
    app.session.project.root.all_items(&mut ids);
    ids.retain(|id| app.session.project.item(*id).is_some_and(|i| !matches!(i.kind, ItemKind::Sequence(_))));
    if ids.is_empty() {
        crate::dock::placeholder(ui, rect, &t, tl!("Import media"));
        return;
    }
    let mut kept = std::mem::take(&mut app.clips);
    let made_of = (ids, t, font(app) - 0.5);
    let panel = match &mut kept.0 {
        Some(panel) if panel.made_of == made_of => panel,
        slot => {
            let scroll = slot.take().map(|p| p.scroll).unwrap_or_default();
            slot.insert(Panel::new(made_of.0, t, made_of.2, scroll))
        }
    };
    for card in &panel.cards {
        let Some(it) = app.session.project.item(card.id) else { continue };
        card.chosen.set(app.session.state.project_selection.contains(&card.id));
        if *card.name.get() != *it.name {
            card.name.set(Rc::from(it.name.as_str()));
        }
    }
    let body = Rect::from_min_max(rect.min + vec2(MARGIN - EDGE, 6.0), rect.max - vec2(MARGIN - EDGE - 2.0, 6.0));
    let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(body).id_salt("media-grid"));
    inside.set_clip_rect(body.intersect(ui.clip_rect()));
    let response = panel.host.show_as(&mut inside, egui::Id::unique("media-grid"), body.size());

    let mut actions: Actions = Vec::new();
    let done = panel.done.take();
    respond(app, ui, panel, &response, done, &mut actions);
    let nodes = panel.host.core().semantics();
    let places = nodes.iter().filter(|n| n.semantics.role == Role::ListItem).map(|n| n.bounds);
    for (card, b) in panel.cards.iter_mut().zip(places) {
        let r = Rect::from_min_max(pos2(b.min.x, b.min.y), pos2(b.max.x, b.max.y)).translate(body.min.to_vec2());
        show_card(app, &mut inside, card, r);
    }
    app.clips = kept;
    for (cmd, p) in actions {
        if let Err(e) = crate::menus::invoke(app, ui.ctx(), &cmd, p) {
            app.ui.status = e;
        }
    }
}

/// Do what the person did to the clips.
fn respond(app: &mut TomaApp, ui: &egui::Ui, panel: &mut Panel, response: &egui::Response, done: Vec<(ItemId, ItemAction)>, actions: &mut Actions) {
    if response.secondary_clicked() {
        // over none, unless one says so
        panel.menu = None;
    }
    let kind = |app: &TomaApp, id| app.session.project.item(id).map(|i| i.kind.clone());
    for (id, action) in done {
        match action {
            ItemAction::Click { times, .. } => {
                let order = panel.made_of.0.clone();
                select_clicked(app, ui, id, actions, |_| order);
                if times == 2
                    && let Some(kind) = kind(app, id)
                {
                    open_clicked(id, &kind, actions);
                }
            }
            ItemAction::Drag { .. } => crate::panels::start_drag_item(ui, id),
            ItemAction::Menu { .. } => panel.menu = Some(id),
        }
    }
    if let Some(id) = panel.menu
        && let Some(kind) = kind(app, id)
    {
        response.context_menu(|ui| item_menu(app, ui, "media", id, &kind, actions));
    }
}

/// Bring a tile up to date and say where it is, if it is in view: one that is not keeps no picture.
fn show_card(app: &mut TomaApp, ui: &mut egui::Ui, card: &mut Card, tile: Rect) {
    let Some(it) = app.session.project.item(card.id).cloned() else { return };
    let clip = ui.clip_rect();
    if !tile.intersect(clip).is_positive() {
        card.frame = None;
        card.picture.set(None);
        return;
    }
    let picture = Rect::from_min_size(tile.min + vec2(EDGE, EDGE), vec2(tile.width() - 2.0 * EDGE, (tile.width() - 2.0 * EDGE) / WIDE));
    let id = format!("media.item.{}", card.id.0);
    let mut marks = marks_of(app, &it);
    let at = hovered_time(app, ui, card, picture, &it);
    marks.head = at.map(|t| t.0 as f32 / it.duration().0.max(1) as f32);
    let still = || toma_engine::keyboard::poster_frame(&it).unwrap_or(Tick(it.duration().0 * 3 / 10));
    if let Some((key, Some(img))) = app.thumbnail_frame(card.id, quantize(at.unwrap_or_else(still)), (picture.width() as u32).clamp(96, 320))
        && card.frame != Some(key)
    {
        card.picture.set(Some(Rc::new(bitmap(&img))));
        card.frame = Some(key);
    }
    if card.picture.get().is_none() {
        let side = picture.height().min(28.0) * 0.8;
        icons::paint(ui.painter(), Rect::from_center_size(picture.center(), vec2(side, side)), item_icon(&it.kind), app.tokens.text_faint);
    }
    card.marks.set(marks);

    app.auto.add(&id, picture.intersect(clip), &it.name);
    if card.chosen.get() {
        app.auto.add(&format!("{id}.selected"), tile.intersect(clip), "Selected");
    }
    let foot = Rect::from_min_max(pos2(picture.min.x, picture.max.y - 25.0), picture.max);
    if marks.range.is_some() {
        app.auto.add(&format!("{id}.inOut"), foot, "In/Out");
    }
    if marks.offline.is_some() {
        icons::paint(ui.painter(), Rect::from_center_size(pos2(foot.min.x + 17.0, foot.min.y + 10.0), vec2(13.0, 13.0)), Icon::Offline, Color32::WHITE);
        let badge = media_badge(app, &it);
        offline_badge(app, ui, foot, "media", card.id, &badge);
    }
    if marks.proxy.is_some() {
        app.auto.add(&format!("{id}.proxy"), Rect::from_min_size(pos2(picture.max.x - 24.0, picture.min.y + 5.0), vec2(19.0, 14.0)), "Proxy attached");
    }
    let name = Rect::from_min_max(pos2(picture.min.x, picture.max.y + 2.0), pos2(picture.max.x, picture.max.y + 20.0));
    if !rename_field(app, ui, name, Some(card.id.0), None, "media")
        && card.pointer.get().is_some()
        && elided_name(ui, &it.name, Tokens::ui(font(app) - 0.5), app.tokens.text, name.width()).elided
    {
        ui.interact(tile, egui::Id::unique(("media-name", card.id.0)), Sense::hover()).on_hover_text(&it.name);
    }
}

/// The time under the pointer over a picture, which the I and O keys use.
fn hovered_time(app: &mut TomaApp, ui: &egui::Ui, card: &Card, picture: Rect, it: &ProjectItem) -> Option<Tick> {
    let length = it.duration().0;
    if !app.session.prefs.project_panel.hover_scrub || length <= 0 {
        return None;
    }
    let along = ((card.pointer.get()?.x - EDGE) / picture.width()).clamp(0.0, 1.0);
    let rate = it.frame_rate();
    let last = (length - rate.frame_duration().0).max(0);
    let t = rate.snap(Tick((length as f64 * f64::from(along)) as i64)).min(Tick(last));
    app.ui.project_panel.hover = Some(Hover { item: it.id.0, time: t.0, frame: ui.ctx().cumulative_frame_nr() });
    Some(t)
}

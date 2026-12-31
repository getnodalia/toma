//! Cards with a picture and a name, drawn by Nodui: the clips and bins of the Project panel's Icon view
//! and the files and folders of the Media Browser's thumbnails.

use std::cell::RefCell;
use std::rc::Rc;

use egui::{Color32, Rect, Sense, vec2};
use nodui_kit_core::geometry::Point;
use nodui_kit_core::reactive::Signal;
use nodui_kit_core::scene::{Bitmap, Color, Stroke, TextStyle};
use nodui_kit_core::view::{self, Align, FrameStyle, ItemAction, ItemState, Scroll, Tiles, View};
use nodui_kit_egui::Host;

use super::clips::{Marks, fitted, over};
use super::project_views::{OFFLINE, elided_name};
use crate::frames::{FrameKey, Rgba};
use crate::icons::{self, Icon};
use crate::own::{bitmap, color, items_at, scroll_bar};
use crate::theme::Tokens;

/// From a card's picture to the edge of what shows that it is chosen, and of what a press takes.
pub(super) const EDGE: f32 = 6.0;
pub(super) const REACH: f32 = 2.0;
/// Between the pictures of two cards, and from the panel to the first.
pub(super) const GAP: f32 = 20.0;
pub(super) const START: egui::Vec2 = vec2(12.0, 8.0);
pub(super) const NAME_H: f32 = 22.0;
/// Between two rows.
pub(super) const LINE: f32 = 10.0;
pub(super) const WIDE: f32 = 16.0 / 9.0;
/// Around the pictures in a bin, and between them.
pub(super) const WELL: f32 = 3.0;
pub(super) const SPLIT: f32 = 2.0;
/// What a bin shows of its clips.
pub(super) const INSIDE: usize = 4;
/// The space under the cards, however many there are, to press and drop on.
pub(super) const REST: f32 = 40.0;

/// What a card is about.
pub(super) trait About: Clone + PartialEq + 'static {
    /// What the cards are the inside of: another one starts from the top.
    type Place: PartialEq;
    /// Whether it holds other things, and shows some of them.
    fn holds(&self) -> bool;
    /// Whether its name has a colour label before it.
    fn labelled(&self) -> bool;
}

/// A picture, and the frame it is made from.
pub(super) struct Picture {
    pub(super) shown: Signal<Option<Rc<Bitmap>>>,
    pub(super) frame: Option<FrameKey>,
}

/// What a card is drawn from.
#[derive(Clone)]
pub(super) struct Face {
    pub(super) chosen: Signal<bool>,
    pub(super) name: Signal<Rc<str>>,
    /// After the name: how long a clip is, or how many a bin holds.
    pub(super) tail: Signal<Rc<str>>,
    pub(super) label: Signal<Color>,
    pub(super) marks: Signal<Marks>,
    /// How many pictures a bin shows.
    pub(super) inside: Signal<usize>,
}

pub(super) struct Card<K> {
    pub(super) what: K,
    pub(super) face: Face,
    pub(super) pictures: Vec<Picture>,
    /// Where the pointer is over it.
    pub(super) pointer: Signal<Option<Point>>,
}

/// What a view is made from; anything else makes another one.
#[derive(Clone, PartialEq)]
pub(super) struct MadeOf<K> {
    pub(super) cards: Vec<K>,
    pub(super) tokens: Tokens,
    pub(super) font: f32,
    /// The width of a picture, and how many there are to a row.
    pub(super) size: f32,
    pub(super) columns: usize,
}

pub(super) struct Panel<K: About> {
    pub(super) host: Host,
    pub(super) made_of: MadeOf<K>,
    pub(super) place: K::Place,
    pub(super) scroll: Scroll,
    pub(super) cards: Vec<Card<K>>,
    pub(super) done: Rc<RefCell<Vec<(K, ItemAction)>>>,
    /// What the open menu is about: none for that of the empty space.
    pub(super) menu: Option<K>,
}

impl Picture {
    /// Show this frame, unless it is the one shown.
    pub(super) fn set(&mut self, key: FrameKey, img: &Rgba) {
        if self.frame != Some(key) {
            self.shown.set(Some(Rc::new(bitmap(img))));
            self.frame = Some(key);
        }
    }

    /// Show `icon` in `r` until there is a picture.
    pub(super) fn stand_in(&self, ui: &egui::Ui, icon: Icon, r: Rect, ink: Color32) {
        if self.shown.get().is_none() {
            let side = r.height().min(28.0) * 0.8;
            icons::paint(ui.painter(), Rect::from_center_size(r.center(), vec2(side, side)), icon, ink);
        }
    }
}

/// How many cards with pictures `size` wide there are to a row.
pub(super) fn columns(width: f32, size: f32) -> usize {
    ((width - START.x) / (size + GAP)).floor().max(1.0) as usize
}

/// The picture of the card at `place`.
pub(super) fn picture_of(place: Rect) -> Rect {
    Rect::from_min_size(place.min + vec2(0.0, REACH), vec2(place.width(), place.width() / WIDE))
}

/// Whether a card is under `at`.
pub(super) fn under(places: &[Rect], at: Option<egui::Pos2>) -> bool {
    at.is_some_and(|at| places.iter().any(|p| p.expand2(vec2(REACH, 0.0)).contains(at)))
}

impl<K: About> Panel<K> {
    /// Show it, and tell where its cards are.
    pub(super) fn show(&mut self, ui: &mut egui::Ui, id: egui::Id, size: egui::Vec2) -> (egui::Response, Vec<Rect>) {
        let response = self.host.show_as(ui, id, size);
        let places = items_at(&self.host, response.rect.min).into_iter().map(|r| r.shrink2(vec2(REACH, 0.0))).collect();
        (response, places)
    }

    /// `before` is the view this one takes the place of: what they share is not drawn anew.
    pub(super) fn new(made_of: MadeOf<K>, place: K::Place, before: Option<Self>) -> Self {
        let done = Rc::new(RefCell::new(Vec::new()));
        let (scroll, old) = match before {
            Some(p) if p.place == place => (p.scroll, p.cards),
            _ => Default::default(),
        };
        let mut old: Vec<Option<Card<K>>> = old.into_iter().map(Some).collect();
        let mut cards = Vec::with_capacity(made_of.cards.len());
        let mut tiles = Vec::with_capacity(made_of.cards.len());
        for (i, what) in made_of.cards.iter().enumerate() {
            // most often in the same place
            let same = |c: &Option<Card<K>>| c.as_ref().is_some_and(|c| c.what == *what);
            let at = if old.get(i).is_some_and(same) { Some(i) } else { old.iter().position(same) };
            let kept = at.and_then(|k| old.get_mut(k)).and_then(Option::take);
            let mut card = kept.unwrap_or_else(|| Card::new(what.clone()));
            let log = Rc::clone(&done);
            let of = what.clone();
            let on = move |action| log.borrow_mut().push((of.clone(), action));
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
        Self { host, made_of, place, scroll, cards, done, menu: None }
    }
}

impl<K: About> Card<K> {
    pub(super) fn new(what: K) -> Self {
        let face = Face {
            chosen: Signal::new(false),
            name: Signal::new(Rc::from("")),
            tail: Signal::new(Rc::from("")),
            label: Signal::new(Color::default()),
            marks: Signal::new(Marks::default()),
            inside: Signal::new(0),
        };
        let count = if what.holds() { INSIDE } else { 1 };
        let pictures = (0..count).map(|_| Picture { shown: Signal::new(None), frame: None }).collect();
        Self { what, face, pictures, pointer: Signal::new(None) }
    }

    pub(super) fn view(&mut self, of: &MadeOf<K>, on: impl Fn(ItemAction) + 'static) -> View {
        let t = of.tokens;
        let bin = self.what.holds();
        let mut state = None;
        let thing = view::item(self.face.name.clone(), self.face.chosen.clone(), on, |s| {
            state = Some(s.clone());
            let height = of.size / WIDE;
            let pictures: Vec<_> = self.pictures.iter().map(|p| p.shown.clone()).collect();
            let picture = if bin { well(&t, of.size, pictures, self.face.inside.clone()) } else { still(&t, height, pictures, &self.face) };
            let name = view::sized(None, Some(NAME_H), foot(of, bin, self.what.labelled(), &self.face));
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

pub(super) fn space(width: f32, height: f32) -> View {
    view::sized(Some(width), Some(height), view::empty())
}

/// What is behind a card: whether it is chosen, and for a bin whether the pointer is over it.
pub(super) fn behind(t: &Tokens, bin: bool, chosen: Signal<bool>, state: ItemState) -> impl Fn() -> FrameStyle + 'static {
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
pub(super) fn round(height: f32) -> f32 {
    10.0_f32.min(height / 5.0)
}

/// The picture of a clip, and what is over it.
pub(super) fn still(t: &Tokens, height: f32, pictures: Vec<Signal<Option<Rc<Bitmap>>>>, face: &Face) -> View {
    let (marks, accent) = (face.marks.clone(), t.accent);
    let mut parts: Vec<View> = pictures.into_iter().map(|p| on_black(p, face.name.clone(), round(height), WIDE)).collect();
    parts.push(view::dynamic(move || over(marks.get(), accent)));
    view::stack(Align::Stretch, parts)
}

pub(super) fn on_black(picture: Signal<Option<Rc<Bitmap>>>, name: Signal<Rc<str>>, radius: f32, wide: f32) -> View {
    let field = FrameStyle { fill: color(Color32::from_rgb(12, 12, 12)), radius, ..FrameStyle::default() };
    let picture = view::dynamic(move || picture.get().map_or_else(view::empty, |b| fitted(&name.get(), b, radius, wide)));
    view::stack(Align::Stretch, [view::frame(Point::ZERO, field, view::empty()), picture])
}

/// (columns, rows, the size of each) of `count` pictures in a bin this wide.
pub(super) fn split(width: f32, count: usize) -> (usize, usize, egui::Vec2) {
    let (columns, rows) = if count < 2 { (1, 1) } else { (2, count.div_ceil(2)) };
    let share = |whole: f32, n: usize| ((whole - 2.0 * WELL - SPLIT * (n - 1) as f32) / n as f32).max(1.0);
    (columns, rows, vec2(share(width, columns), share(width / WIDE, rows)))
}

/// A bin: the pictures of its first clips in a quiet well, since they carry the colour.
pub(super) fn well(t: &Tokens, width: f32, pictures: Vec<Signal<Option<Rc<Bitmap>>>>, inside: Signal<usize>) -> View {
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
pub(super) fn foot<K>(of: &MadeOf<K>, bin: bool, labelled: bool, face: &Face) -> View {
    let (text, dim, off) = (color(of.tokens.text), color(of.tokens.text_dim), color(OFFLINE));
    let marks = face.marks.clone();
    let ink = move || if marks.get().offline.is_some() { off } else { text };
    let name = view::styled_text(face.name.clone(), TextStyle::new(of.font - 0.5).one_line(), ink).flex(1.0);
    let tail = view::styled_text(face.tail.clone(), TextStyle::new(of.font - if bin { 1.5 } else { 1.0 }).one_line(), dim);
    let mut parts = Vec::new();
    if labelled {
        let label = face.label.clone();
        let chip = view::frame(Point::ZERO, move || FrameStyle { fill: label.get(), radius: 1.5, ..FrameStyle::default() }, view::empty());
        parts.push(view::sized(Some(8.0), Some(10.0), chip));
        parts.push(space(4.0, 0.0));
    }
    parts.extend([name, space(6.0, 0.0), tail]);
    view::row_with(0.0, Align::Center, parts)
}

/// Scroll as little as it takes to show from `top` to `bottom` of the part in view.
pub(super) fn reveal(scroll: &Scroll, top: f32, bottom: f32) {
    let below = f64::from(bottom) - scroll.view.get();
    if top < 0.0 {
        scroll.scroll_to(scroll.offset.get() + f64::from(top));
    } else if below > 0.0 {
        scroll.scroll_to(scroll.offset.get() + below.min(f64::from(top)));
    }
}

/// Whether `r` is in view; a card that is not keeps no pictures.
pub(super) fn in_view<K>(ui: &egui::Ui, card: &mut Card<K>, r: Rect) -> bool {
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
pub(super) fn whole_name<K>(ui: &egui::Ui, card: &Card<K>, id: impl std::hash::Hash + std::fmt::Debug, r: Rect, room: f32, font: f32) {
    if card.pointer.get().is_none() {
        return;
    }
    let name = card.face.name.get();
    let g = elided_name(ui, &name, Tokens::ui(font - 0.5), Color32::WHITE, room);
    if g.elided || g.size().x > room {
        ui.interact(r, egui::Id::unique(&id), Sense::hover()).on_hover_text(&*name);
    }
}

/// How wide what comes after the name is.
pub(super) fn tail_width<K>(ui: &egui::Ui, card: &Card<K>, size: f32) -> f32 {
    ui.painter().layout_no_wrap(card.face.tail.get().to_string(), Tokens::ui(size), Color32::WHITE).size().x
}

//! Lists with columns, drawn by Nodui: the Project panel's List view and the files and folders of the Media
//! Browser. Only the rows in view exist. The icons of a row are painted over it by whoever shows it.

use crate::own::Controls as _;
use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;

use egui::{Color32, Rect, Sense, Stroke, pos2, vec2};
use nodui_kit_core::geometry::Point;
use nodui_kit_core::reactive::Signal;
use nodui_kit_core::scene::{Color, Family, TextStyle};
use nodui_kit_core::view::{self, Align, FrameStyle, ItemAction, Scroll, View};
use nodui_kit_egui::Host;

use crate::TomaApp;
use crate::own::{color, scroll_bar};
use crate::theme::Tokens;

/// From the sides of the list to the shade behind a row.
const SIDE: f32 = 4.0;
/// Before the words of a column.
const INSET: f32 = 6.0;
/// The label colour at the start of a row.
const CHIP: Range<f32> = 7.0..19.0;
/// Rows out of view that are kept ready.
const SPARE: usize = 3;

/// What a list is made from; anything else makes another one.
#[derive(Clone, PartialEq)]
pub(super) struct Look {
    pub(super) tokens: Tokens,
    pub(super) font: f32,
    pub(super) height: f32,
    /// Where the first column starts.
    pub(super) lead: f32,
}

#[derive(Clone, Default, PartialEq)]
pub(super) struct Cell {
    pub(super) text: Rc<str>,
    /// A colour before the words.
    pub(super) chip: Option<Color>,
}

/// What a row shows.
#[derive(Clone, PartialEq)]
pub(super) struct Row {
    /// It says something and does nothing, as a title or a fact: its columns are as clear as its name.
    pub(super) still: bool,
    /// The title of the rows after it.
    pub(super) strong: bool,
    pub(super) chosen: bool,
    pub(super) chip: Option<Color>,
    pub(super) name: Rc<str>,
    /// A second line under the name, such as when it is: none if it is empty.
    pub(super) under: Rc<str>,
    /// Where the name starts, and how much of its column after it stays free.
    pub(super) at: f32,
    pub(super) free: f32,
    pub(super) ink: Color,
    /// The columns after the name.
    pub(super) cells: Vec<Cell>,
}

impl Default for Row {
    fn default() -> Self {
        Self {
            still: false,
            strong: false,
            chosen: false,
            chip: None,
            name: Rc::from(""),
            under: Rc::from(""),
            at: 0.0,
            free: 0.0,
            ink: Color::default(),
            cells: Vec::new(),
        }
    }
}

type Done = Rc<RefCell<Vec<(usize, ItemAction)>>>;

/// A list on screen, kept between passes.
pub(crate) struct Rows {
    look: Look,
    host: Host,
    bar: Host,
    pub(super) scroll: Scroll,
    count: Signal<usize>,
    widths: Signal<Rc<[f32]>>,
    rows: Rc<RefCell<Vec<Signal<Row>>>>,
    done: Done,
    /// The row the open menu is about: none for that of the empty space.
    pub(super) menu: Option<usize>,
    /// Whether to go back to the first column.
    home: bool,
}

/// The lists on screen that are the only one of their kind, by their name, kept between passes.
#[derive(Default)]
pub(crate) struct Lists(HashMap<&'static str, Rows>);

impl Lists {
    pub(super) fn take(&mut self, name: &'static str, look: Look) -> Rows {
        Rows::made(look, self.0.remove(name))
    }

    pub(super) fn keep(&mut self, name: &'static str, rows: Rows) {
        self.0.insert(name, rows);
    }
}

/// What a list tells in a pass.
pub(super) struct Shown {
    pub(super) response: egui::Response,
    /// The top left corner of the first row, also when it is scrolled out of view.
    pub(super) origin: egui::Pos2,
    size: egui::Vec2,
    pub(super) done: Vec<(usize, ItemAction)>,
    pub(super) count: usize,
}

impl Shown {
    pub(super) fn row(&self, i: usize) -> Rect {
        Rect::from_min_size(self.origin + vec2(0.0, i as f32 * self.size.y), self.size)
    }

    /// Whether a row is under `at`.
    pub(super) fn under(&self, at: Option<egui::Pos2>) -> bool {
        at.is_some_and(|at| at.y < self.row(self.count).min.y)
    }
}

impl Rows {
    /// The list `before`, if it looks as this one has to, or another at the same place.
    pub(super) fn made(look: Look, before: Option<Self>) -> Self {
        let (scroll, menu) = match before {
            Some(rows) if rows.look == look => return rows,
            Some(rows) => (rows.scroll, rows.menu),
            None => (Scroll::default(), None),
        };
        let (count, widths) = (Signal::new(0), Signal::new(Rc::from([])));
        let rows: Rc<RefCell<Vec<Signal<Row>>>> = Rc::default();
        let done = Done::default();
        let make = {
            let (look, rows, widths, done) = (look.clone(), Rc::clone(&rows), widths.clone(), Rc::clone(&done));
            move |i: usize| {
                let row = signal(&rows, i);
                let log = Rc::clone(&done);
                draw(&look, row, widths.clone(), move |action| log.borrow_mut().push((i, action)))
            }
        };
        let host = Host::new(view::leave_keyboard(view::list(count.clone(), look.height, scroll.clone(), make)));
        let bar = Host::new(view::leave_keyboard(scroll_bar(scroll.clone(), &look.tokens)));
        Self { look, host, bar, scroll, count, widths, rows, done, menu, home: false }
    }

    /// Which of `count` rows are in view in `height`.
    pub(super) fn visible(&self, count: usize, height: f32) -> Range<usize> {
        let row = f64::from(self.look.height);
        let last = (count as f64 * row - f64::from(height)).max(0.0);
        let from = self.scroll.offset.get().clamp(0.0, last);
        let first = (from / row) as usize;
        let end = ((from + f64::from(height)) / row).ceil() as usize;
        first.saturating_sub(SPARE)..end.saturating_add(SPARE).min(count)
    }

    pub(super) fn set(&self, i: usize, row: Row) {
        signal(&self.rows, i).set(row);
    }

    /// Show `count` rows in `r`, with columns this wide, and scrolled sideways when they do not fit.
    pub(super) fn show(&mut self, ui: &mut egui::Ui, id: egui::Id, r: Rect, count: usize, widths: &[f32]) -> Shown {
        self.count.set(count);
        if *self.widths.get() != *widths {
            self.widths.set(Rc::from(widths));
        }
        let wide = (self.look.lead + widths.iter().sum::<f32>() + 8.0).max(r.width());
        let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(r).id_salt((id, "across")));
        inside.set_clip_rect(r.intersect(ui.clip_rect()));
        let area = egui::ScrollArea::horizontal().id_salt((id, "scroll")).auto_shrink([false, false]);
        let area = if std::mem::take(&mut self.home) { area.horizontal_scroll_offset(0.0) } else { area };
        let response = area.show(&mut inside, |ui| self.host.show_as(ui, id, vec2(wide, r.height()))).inner;
        let mut edge = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_max(pos2(r.max.x - 8.0, r.min.y), r.max)).id_salt((id, "edge")));
        edge.set_clip_rect(r.intersect(ui.clip_rect()));
        self.bar.show_as(&mut edge, id.with("bar"), vec2(8.0, r.height()));
        let origin = response.rect.min - vec2(0.0, self.scroll.offset.get() as f32);
        if response.secondary_clicked() {
            // over none, unless one says so
            self.menu = None;
        }
        Shown { response, origin, size: vec2(wide, self.look.height), done: self.done.take(), count }
    }

    /// Scroll as little as it takes to show the name in a row, from the next pass on. A list that was not shown
    /// yet has no end to scroll to, so this comes after `show`.
    pub(super) fn reveal(&mut self, ctx: &egui::Context, i: usize, height: f32) {
        let (top, row) = (i as f64 * f64::from(self.look.height), f64::from(self.look.height));
        let from = self.scroll.offset.get();
        let to = from.min(top).max(top + row - f64::from(height));
        if to != from {
            self.scroll.scroll_to(to);
        }
        self.home = true;
        ctx.request_repaint();
    }
}

fn signal(rows: &RefCell<Vec<Signal<Row>>>, i: usize) -> Signal<Row> {
    let mut rows = rows.borrow_mut();
    while rows.len() <= i {
        rows.push(Signal::new(Row::default()));
    }
    rows.get(i).cloned().unwrap_or_else(|| Signal::new(Row::default()))
}

fn space(width: f32) -> View {
    view::sized(Some(width.max(0.0)), Some(0.0), view::empty())
}

fn dab(fill: Color, side: f32) -> View {
    view::sized(Some(side), Some(side), view::frame(Point::ZERO, FrameStyle { fill, radius: 2.5, ..FrameStyle::default() }, view::empty()))
}

fn draw(look: &Look, row: Signal<Row>, widths: Signal<Rc<[f32]>>, on: impl Fn(ItemAction) + 'static) -> View {
    let t = look.tokens;
    let (fill, hover) = (color(t.row_selected), color(t.hover));
    let (named, chosen) = (row.clone(), row.clone());
    let what = look.clone();
    let inside = |hovered: Signal<bool>| {
        let shade = {
            let row = row.clone();
            move || {
                let fill = if row.with(|r| r.chosen) {
                    fill
                } else if hovered.get() && row.with(|r| !r.still) {
                    hover
                } else {
                    Color::default()
                };
                FrameStyle { fill, radius: t.radius_sm, ..FrameStyle::default() }
            }
        };
        let shade = view::frame(Point::ZERO, shade, view::empty());
        let shade = view::frame(Point::new(SIDE, 1.0), FrameStyle::default(), shade);
        let words = view::dynamic(move || words(&what, &row.get(), &widths.get()));
        view::sized(None, Some(look.height), view::stack(Align::Stretch, [shade, words]))
    };
    view::item(move || named.with(|r| Rc::clone(&r.name)), move || chosen.with(|r| r.chosen), on, |state| inside(state.press.hovered))
}

fn words(look: &Look, row: &Row, widths: &[f32]) -> View {
    let (small, dim) = if row.still { (look.font, look.tokens.text) } else { (look.font - 0.5, look.tokens.text_dim) };
    let (small, dim) = (TextStyle::new(small).one_line(), color(dim));
    let mut parts = Vec::new();
    let mut at = row.at;
    if let Some(chip) = row.chip {
        parts.extend([space(CHIP.start), dab(chip, CHIP.end - CHIP.start)]);
        at -= CHIP.end;
    }
    parts.push(space(at));
    let first = widths.first().copied().unwrap_or_default();
    let end = look.lead + first;
    let font = TextStyle::new(look.font).one_line();
    let font = if row.strong { font.family(Family::Named("semibold")) } else { font };
    let name = view::styled_text(Rc::clone(&row.name), font, row.ink);
    if row.strong {
        parts.push(name.flex(1.0));
        return view::row_with(0.0, Align::Center, parts);
    }
    let name = if row.under.is_empty() {
        name
    } else {
        let font = TextStyle::new(look.font - 1.0).family(Family::Monospace).one_line();
        view::column_with(3.0, Align::Stretch, [name, view::styled_text(Rc::clone(&row.under), font, color(look.tokens.hot_text))])
    };
    parts.push(view::sized(Some((end - row.at - row.free).max(0.0)), None, name));
    parts.push(space(row.free.min(end - row.at)));
    for (cell, width) in row.cells.iter().zip(widths.iter().skip(1)) {
        let text = view::styled_text(Rc::clone(&cell.text), small, dim).flex(1.0);
        let inside = match cell.chip {
            Some(c) => view::row_with(INSET, Align::Center, [space(0.0), dab(c, 10.0), text]),
            None => view::row_with(INSET, Align::Center, [space(0.0), text]),
        };
        parts.push(view::sized(Some(*width), None, inside));
    }
    view::row_with(0.0, Align::Center, parts)
}

/// What the person did to the names of the columns.
pub(super) enum Heading {
    Sort(String),
    Resized(String, f32),
    /// The entry of its menu.
    Menu,
}

/// The names of the columns, over the list and scrolled sideways with it.
pub(super) struct Headings<'a> {
    /// What the automation ids start with.
    pub(super) pre: &'a str,
    pub(super) columns: &'a [(String, f32)],
    /// The column it is sorted by, and whether from the last to the first.
    pub(super) sort: Option<(&'a str, bool)>,
    pub(super) font: f32,
    /// What the only entry of the menu says.
    pub(super) menu: &'a str,
}

impl Headings<'_> {
    /// `start` is where the first column is; `drag` the column whose width is being changed, and that width.
    pub(super) fn show(&self, app: &mut TomaApp, ui: &mut egui::Ui, r: Rect, start: f32, drag: &mut Option<(String, f32)>) -> Option<Heading> {
        let t = app.tokens;
        let painter = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
        painter.line_segment([r.left_bottom(), r.right_bottom()], Stroke::new(1.0, t.separator));
        let mut done = None;
        let mut x = start;
        for (name, width) in self.columns {
            let cell = Rect::from_min_size(pos2(x, r.min.y), vec2(*width, r.height()));
            let seen = cell.intersect(r);
            if seen.width() > 1.0 {
                let id = egui::Id::unique((self.pre, "col", name));
                let label = crate::i18n::t(name);
                let resp = ui.interact(seen, id, Sense::click()).on_hover_text(label);
                app.auto.add(&format!("{}.header.{name}", self.pre), seen, name);
                self.name(&painter, &t, cell, label, self.sort.filter(|s| s.0 == name).map(|s| s.1), resp.hovered());
                if resp.clicked() {
                    done = Some(Heading::Sort(name.clone()));
                }
                resp.context_menu(|ui| {
                    if ui.press(self.menu).clicked() {
                        done = Some(Heading::Menu);
                        ui.close();
                    }
                });
            }
            done = self.edge(app, ui, &painter, r, (name, *width, cell.max.x), drag).or(done);
            x += width;
        }
        done
    }

    fn name(&self, painter: &egui::Painter, t: &Tokens, cell: Rect, label: &str, sorted: Option<bool>, hovered: bool) {
        if hovered {
            painter.rect_filled(cell.shrink2(vec2(1.0, 2.0)), t.radius_sm, t.hover);
        }
        let text = painter.layout_no_wrap(label.to_owned(), Tokens::ui(self.font - 0.5), t.text_dim);
        // the arrow of the sorted one is at its right; the name stops before it (#1295)
        let arrow = if sorted.is_some() { 14.0 } else { 0.0 };
        let room = Rect::from_min_max(pos2(cell.min.x + 4.0, cell.min.y), pos2((cell.max.x - 4.0 - arrow).max(cell.min.x + 4.0), cell.max.y));
        let clip = room.intersect(painter.clip_rect());
        painter.with_clip_rect(clip).galley(pos2(cell.min.x + INSET, cell.center().y - text.size().y / 2.0), text, t.text_dim);
        if let Some(down) = sorted {
            let (x, y) = (cell.max.x - 8.0, cell.center().y);
            let tip = if down { y + 4.0 } else { y - 4.0 };
            let back = (y - tip).signum() * 3.0;
            for from in [pos2(x, 2.0 * y - tip), pos2(x - 3.0, tip + back), pos2(x + 3.0, tip + back)] {
                painter.line_segment([from, pos2(x, tip)], Stroke::new(1.3, t.text_dim));
            }
        }
    }

    /// The right edge of a column, which changes its width.
    fn edge(
        &self,
        app: &mut TomaApp,
        ui: &egui::Ui,
        painter: &egui::Painter,
        r: Rect,
        (name, width, x): (&String, f32, f32),
        drag: &mut Option<(String, f32)>,
    ) -> Option<Heading> {
        let handle = Rect::from_center_size(pos2(x, r.center().y), vec2(8.0, r.height()));
        let seen = handle.intersects(r);
        // one dragged past the end stays, or its release would be missed
        if !seen && !drag.as_ref().is_some_and(|(d, _)| d == name) {
            return None;
        }
        let place = if seen { handle.intersect(r) } else { handle };
        let resp = ui.interact(place, egui::Id::unique((self.pre, "colsize", name)), Sense::drag()).on_hover_cursor(egui::CursorIcon::ResizeColumn);
        if seen {
            app.auto.add(&format!("{}.resize.{name}", self.pre), place, "Resize column");
            painter.line_segment([pos2(x, r.min.y + 4.0), pos2(x, r.max.y - 4.0)], Stroke::new(1.0, app.tokens.separator));
        }
        // kept apart while it is dragged: had the drag changed the preferences already, the command would see
        // nothing new and not write them
        if resp.dragged_by(egui::PointerButton::Primary) {
            *drag = Some((name.clone(), (width + resp.drag_delta().x).clamp(30.0, 800.0)));
        }
        let left = resp.drag_stopped_by(egui::PointerButton::Primary);
        left.then(|| Heading::Resized(name.clone(), drag.take().filter(|(d, _)| d == name).map_or(width, |(_, w)| w)))
    }
}

/// The whole of a name that is cut, for the pointer over it.
pub(super) fn whole_name(ui: &egui::Ui, id: egui::Id, name: &str, r: Rect, font: f32) {
    let over = ui.ctx().pointer_hover_pos().is_some_and(|p| r.intersect(ui.clip_rect()).contains(p));
    if over && super::project_views::elided_name(ui, name, Tokens::ui(font), Color32::WHITE, r.width()).elided {
        ui.interact(r, id, Sense::hover()).on_hover_text(name);
    }
}

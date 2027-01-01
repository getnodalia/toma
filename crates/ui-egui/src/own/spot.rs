//! Buttons in a place of their own choosing, such as the icons at the end of a row: they keep the
//! press, the ground and the name for a screen reader, and what is over them is drawn by whoever has it.

use super::{Shelf, color};
use crate::icons::{self, Icon};
use crate::theme::Tokens;
use egui::{Align2, Color32, FontId, Id, Rect, Response, Sense, Ui, UiBuilder};
use nodui_kit_core::geometry::Point;
use nodui_kit_core::reactive::Signal;
use nodui_kit_core::scene::{Color, Stroke};
use nodui_kit_core::view::{self, FrameStyle, PressState};
use nodui_kit_egui::Host;
use std::cell::RefCell;
use std::rc::Rc;

use super::mark::Pressed as _;

/// The corner of the small buttons of a track or a strip.
const SMALL_RADIUS: f32 = 5.0;

/// A button at `rect`.
pub(crate) struct Spot<'a> {
    rect: Rect,
    id: Id,
    name: &'a str,
    /// Whether its name shows after a while with the pointer on it.
    hint: bool,
    on: Option<bool>,
    fill: [Color32; 3],
    radius: f32,
    /// The part of it on screen.
    shown: Rect,
}

/// The ground at rest, with the pointer on it and pressed.
#[derive(Clone, PartialEq)]
struct Look {
    name: Rc<str>,
    fill: [Color; 3],
    radius: f32,
}

struct Kept {
    host: Host,
    look: Signal<Look>,
    on: Signal<bool>,
    toggles: bool,
    pressed: Signal<bool>,
}

impl Kept {
    fn new(look: Look, toggles: bool) -> Self {
        let (look, on, pressed) = (Signal::new(look), Signal::new(false), Signal::new(false));
        let (name, ground, press) = (look.clone(), look.clone(), pressed.clone());
        let name = move || name.with(|l| Rc::clone(&l.name));
        let press = move || press.set(true);
        let inside = |state: PressState| {
            let style = move || ground.with(|l| FrameStyle { fill: state.of(l.fill), stroke: Stroke::default(), radius: l.radius });
            view::frame(Point::ZERO, style, view::empty())
        };
        // the keys of the timeline go on working after a click
        let host =
            Host::new(view::leave_keyboard(if toggles { view::toggle_button(name, on.clone(), press, inside) } else { view::button(name, press, inside) }));
        Self { host, look, on, toggles, pressed }
    }
}

thread_local! {
    static SPOTS: RefCell<Shelf<Kept>> = RefCell::default();
}

impl<'a> Spot<'a> {
    /// One without a ground, called `name`, which shows with the pointer on it.
    pub fn new(rect: Rect, id: Id, name: &'a str) -> Self {
        Self { rect, id, name, hint: true, on: None, fill: [Color32::TRANSPARENT; 3], radius: 0.0, shown: Rect::EVERYTHING }
    }

    /// Without showing its name.
    pub fn quiet(mut self) -> Self {
        self.hint = false;
        self
    }

    /// One that is on or off.
    pub fn on(mut self, on: bool) -> Self {
        self.on = Some(on);
        self
    }

    /// Only where it meets `shown`: cut there, it is pressed only where it shows.
    pub fn within(mut self, shown: Rect) -> Self {
        self.shown = shown;
        self
    }

    /// With a ground at rest, with the pointer on it and pressed.
    pub fn ground(mut self, fill: [Color32; 3], radius: f32) -> Self {
        (self.fill, self.radius) = (fill, radius);
        self
    }

    /// With a ground while the pointer is on it, and always while it is on.
    pub fn lit(self, t: &Tokens) -> Self {
        let rest = if self.on == Some(true) { t.pressed } else { Color32::TRANSPARENT };
        self.ground([rest, t.hover, t.pressed], t.radius_sm)
    }

    pub fn show(self, ui: &mut Ui) -> Response {
        let look = Look { name: Rc::from(self.name), fill: self.fill.map(color), radius: self.radius };
        let mut place = ui.new_child(UiBuilder::new().max_rect(self.rect));
        place.set_clip_rect(self.shown.intersect(ui.clip_rect()));
        if !self.rect.intersects(place.clip_rect()) {
            return ui.interact(Rect::NOTHING, self.id, Sense::click());
        }
        let response = SPOTS.with_borrow_mut(|all| {
            let toggles = self.on.is_some();
            let kept = all.get(ui.ctx(), self.id, |k| k.toggles == toggles, || Kept::new(look.clone(), toggles));
            kept.look.set(look);
            kept.on.set(self.on == Some(true));
            kept.pressed.set(false);
            let mut response = kept.host.show_as(&mut place, self.id, self.rect.size());
            // a slow press, or one that moved a little, is a click here and may not be for egui
            if kept.pressed.get() {
                response.flags.insert(egui::response::Flags::FAKE_PRIMARY_CLICKED);
            }
            response
        });
        if self.hint && !self.name.is_empty() { response.on_hover_text(self.name) } else { response }
    }

    /// With `icon` in the middle, `size` wide, in the first of `ink` or, with the pointer on it, the other.
    pub fn icon(self, ui: &mut Ui, icon: Icon, size: f32, ink: [Color32; 2]) -> Response {
        let (middle, painter) = (Rect::from_center_size(self.rect.center(), egui::Vec2::splat(size)), self.painter(ui));
        let response = self.show(ui);
        if response.rect.is_positive() {
            icons::paint(&painter, middle, icon, ink[usize::from(response.hovered())]);
        }
        response
    }

    /// The same with an icon of Nodalia's by its name.
    pub fn named_icon(self, ui: &mut Ui, icon: &str, size: f32, ink: [Color32; 2]) -> Response {
        let (middle, painter) = (Rect::from_center_size(self.rect.center(), egui::Vec2::splat(size)), self.painter(ui));
        let response = self.show(ui);
        if response.rect.is_positive() {
            icons::paint_named(&painter, middle, icon, ink[usize::from(response.hovered())]);
        }
        response
    }

    /// With `text` in the middle, in the first of `ink` or, with the pointer on it, the other.
    pub fn text(self, ui: &mut Ui, text: &str, font: FontId, ink: [Color32; 2]) -> Response {
        let (middle, painter) = (self.rect.center(), self.painter(ui));
        let response = self.show(ui);
        if response.rect.is_positive() {
            painter.text(middle, Align2::CENTER_CENTER, text, font, ink[usize::from(response.hovered())]);
        }
        response
    }

    /// The small ones of a track or a strip: `icon` in `ink`, over a ground with the pointer on it.
    pub fn small_icon(self, ui: &mut Ui, icon: Icon, ink: Color32, t: &Tokens) -> Response {
        let size = self.rect.width() * 0.68;
        self.ground([Color32::TRANSPARENT, t.hover, t.hover], SMALL_RADIUS).icon(ui, icon, size, [ink; 2])
    }

    /// The small ones with a letter (M, S, R): `lit` while it is on.
    pub fn letter(self, ui: &mut Ui, letter: &str, lit: Color32, t: &Tokens) -> Response {
        let (fill, ink) = if self.on == Some(true) { ([lit; 3], Color32::BLACK) } else { ([Color32::TRANSPARENT, t.hover, t.hover], t.text_dim) };
        self.ground(fill, SMALL_RADIUS).text(ui, letter, Tokens::semibold(10.5), [ink; 2])
    }

    fn painter(&self, ui: &Ui) -> egui::Painter {
        ui.painter().with_clip_rect(self.shown.intersect(ui.clip_rect()))
    }
}

#[cfg(test)]
mod tests {
    use super::Spot;
    use egui::{Id, Rect, pos2, vec2};
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable as _;

    #[test]
    fn it_is_pressed_by_its_name_and_leaves_the_rest_of_the_row_alone() {
        let mut h = Harness::builder().with_step_dt(1.0 / 60.0).build_ui_state(
            |ui, (row, spot): &mut (u32, u32)| {
                let (rect, response) = ui.allocate_exact_size(vec2(200.0, 24.0), egui::Sense::click());
                let end = Rect::from_center_size(pos2(rect.max.x - 12.0, rect.center().y), vec2(16.0, 16.0));
                *spot += u32::from(Spot::new(end, Id::unique("reset"), "Reset").show(ui).clicked());
                *row += u32::from(response.clicked());
            },
            (0, 0),
        );
        h.get_by_label("Reset").click();
        h.run();
        assert_eq!(*h.state(), (0, 1));
        let left = h.get_by_label("Reset").rect().left_center() - vec2(80.0, 0.0);
        h.hover_at(left);
        h.drag_at(left);
        h.drop_at(left);
        h.run();
        assert_eq!(*h.state(), (1, 1));
        assert_eq!(h.ctx.memory(|m| m.focused()), None);
    }

    #[test]
    #[ignore = "a measure: cargo test --release -- --ignored --nocapture spots_at_rest"]
    fn spots_at_rest() {
        let ctx = egui::Context::default();
        for many in [0, 1000] {
            let pass = || {
                let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1400.0, 900.0))), ..Default::default() };
                let mut out = ctx.run_ui(input, |ui| {
                    for i in 0..many {
                        let at = pos2((i % 50) as f32 * 20.0, (i / 50) as f32 * 20.0);
                        Spot::new(Rect::from_min_size(at, vec2(16.0, 16.0)), Id::unique(("s", i)), "Reset").show(ui);
                    }
                });
                out.textures_delta.clear();
            };
            (0..5).for_each(|_| pass());
            let start = std::time::Instant::now();
            (0..50).for_each(|_| pass());
            println!("{many}: {:?}", start.elapsed() / 50);
        }
    }
}

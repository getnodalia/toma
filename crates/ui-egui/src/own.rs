//! The Nodalia look of the components of Nodui's own core, for the controls that have moved to it.
//!
//! The panels are drawn anew each pass and those components live on between passes, so the ones on
//! screen are kept here under the id of their control and dropped once they are no longer shown.

mod area;
mod button;
mod combo;
mod dialog;
mod field;
mod hot;
mod mark;
mod menu;
mod number;
mod progress;
mod spot;
mod swatch;

pub(crate) use area::Area;
pub(crate) use button::{Button, Controls};
pub(crate) use combo::Combo;
pub(crate) use dialog::{Dialog, dialog_open};
pub(crate) use field::Field;
pub(crate) use mark::{Check, Radio};
pub(crate) use number::{Hot, Number};
pub(crate) use progress::{paint_progress, progress};
pub(crate) use spot::Spot;
pub(crate) use swatch::{Change as ColorChange, Swatch, editor as color_editor};

use crate::panels::mixer::{db_to_pos, pos_to_db};
use crate::theme::Tokens;
use egui::{Color32, Id, Rect};
use nodui_kit_core::access::Role;
use nodui_kit_core::reactive::Signal;
use nodui_kit_core::scene::{Bitmap, Color, Family};
use nodui_kit_core::view::{self, Scroll, ScrollBarStyle, SliderStyle, View};
use nodui_kit_egui::Host;
use std::cell::RefCell;
use std::collections::HashMap;
use toma_project::mixer::{FADER_MAX_DB, FADER_MIN_DB};

/// The height of a capsule slider in the inspector panels.
pub(crate) const CAPSULE: f32 = 20.0;

/// Passes a control may be off screen before it is dropped.
const KEPT: u64 = 120;

/// The components of one kind that live on between passes, by the id of their control.
struct Shelf<T> {
    kept: HashMap<Id, (T, u64)>,
    pass: u64,
}

impl<T> Default for Shelf<T> {
    fn default() -> Self {
        Self { kept: HashMap::new(), pass: 0 }
    }
}

impl<T> Shelf<T> {
    /// The one of `id`, or another if there is none or it is no longer `same`.
    fn get(&mut self, ctx: &egui::Context, id: Id, same: impl Fn(&T) -> bool, make: impl FnOnce() -> T) -> &mut T {
        let pass = ctx.cumulative_pass_nr();
        if self.pass != pass {
            self.pass = pass;
            self.kept.retain(|_, (_, seen)| seen.abs_diff(pass) <= KEPT);
        }
        if self.kept.get(&id).is_some_and(|(kept, _)| !same(kept)) {
            self.kept.remove(&id);
        }
        let (kept, seen) = self.kept.entry(id).or_insert_with(|| (make(), pass));
        *seen = pass;
        kept
    }
}

/// How much of a disabled component Nodui shows; its colours are made stronger by as much.
const FADED: f32 = 0.4;

pub(crate) fn color(c: Color32) -> Color {
    let [r, g, b, a] = c.to_srgba_unmultiplied();
    Color::rgba(r, g, b, a)
}

/// The face of a font of egui's.
fn family(of: &egui::FontFamily) -> Family {
    match of {
        egui::FontFamily::Monospace => Family::Monospace,
        egui::FontFamily::Name(name) if &**name == "semibold" => Family::Named("semibold"),
        egui::FontFamily::Name(name) if &**name == "medium" => Family::Named("medium"),
        _ => Family::Body,
    }
}

/// Where the things of a list are on screen, in order, also the parts that are scrolled out of view.
pub(crate) fn items_at(host: &Host, origin: egui::Pos2) -> Vec<Rect> {
    let core = host.core();
    let items = core.semantics().into_iter().filter(|n| n.semantics.role == Role::ListItem);
    let place = |b: nodui_kit_core::geometry::Rect| Rect::from_min_max(egui::pos2(b.min.x, b.min.y), egui::pos2(b.max.x, b.max.y));
    items.map(|n| place(core.bounds(n.id).unwrap_or(n.bounds)).translate(origin.to_vec2())).collect()
}

/// A frame as a picture, over black.
pub(crate) fn bitmap(img: &crate::frames::Rgba) -> Bitmap {
    let mut pixels = img.px.clone();
    for a in pixels.iter_mut().skip(3).step_by(4) {
        *a = 255;
    }
    Bitmap { width: img.w as u32, height: img.h as u32, pixels }
}

/// The scroll bar of a panel of Nodui's, like those of the others: thin until the pointer is on it.
pub(crate) fn scroll_bar(scroll: Scroll, t: &Tokens) -> View {
    view::scroll_bar(scroll, bar_style(t.text))
}

/// How wide a scroll bar is with the pointer on it.
const BAR: f32 = 8.0;

fn bar_style(text: Color32) -> ScrollBarStyle {
    let ink = |much| color(text.gamma_multiply(much));
    ScrollBarStyle {
        width: BAR,
        resting: 3.0,
        margin: 0.0,
        track: color(Color32::TRANSPARENT),
        thumb: ink(0.18),
        near: ink(0.32),
        active: ink(0.62),
        radius: 4.0,
        shortest: 36.0,
        time: 0.12,
    }
}

/// What the person did to a control.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Change {
    pub value: f64,
    /// The first change of a drag, or one on its own: an undo step starts here.
    pub begins: bool,
}

/// What a control reports in a pass.
pub(crate) struct Shown {
    pub response: egui::Response,
    /// Escape during a drag changes it back.
    pub change: Option<Change>,
    /// Pressed and not released yet.
    pub held: bool,
    /// Released in this pass, wherever that left the value.
    pub released: bool,
}

/// How a [`Capsule`] is laid.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Form {
    Across,
    /// Upright, for a level in dB along the taper of a mixer's fader.
    Fader,
    Dial,
}

/// What a capsule is made from; another one makes another component.
#[derive(Clone, PartialEq)]
struct Setup {
    form: Form,
    label: String,
    range: (f32, f32),
    from: Option<f32>,
    reset: Option<f32>,
    ramp: Vec<Color>,
}

/// A wide capsule slider: press or drag to set, double-click to reset, Escape to take a drag back.
pub(crate) struct Capsule {
    setup: Setup,
    value: f64,
    enabled: bool,
}

impl Capsule {
    /// `label` is what a screen reader calls it. A range on both sides of zero fills from zero.
    pub fn new(label: &str, value: f64, (lo, hi): (f64, f64)) -> Self {
        let setup = Setup {
            form: Form::Across,
            label: label.to_owned(),
            range: (lo as f32, hi as f32),
            from: (lo < 0.0 && hi > 0.0).then_some(0.0),
            reset: None,
            ramp: Vec::new(),
        };
        Self { setup, value, enabled: true }
    }

    /// A mixer's fader at `db`, as high as its place. Only a drag moves it, so that no press makes a track
    /// jump; a double click brings it to 0 dB.
    pub fn fader(label: &str, db: f64) -> Self {
        let mut fader = Self::new(label, db, (FADER_MIN_DB, FADER_MAX_DB)).filled_from_start().reset(Some(0.0));
        fader.setup.form = Form::Fader;
        fader
    }

    /// A round one, as wide as its place, that a drag to the right or up turns on.
    pub fn dial(label: &str, value: f64, range: (f64, f64)) -> Self {
        let mut dial = Self::new(label, value, range);
        dial.setup.form = Form::Dial;
        dial
    }

    /// Fills from the start whatever its range.
    pub fn filled_from_start(mut self) -> Self {
        self.setup.from = None;
        self
    }

    /// The value a double click goes back to.
    pub fn reset(mut self, value: Option<f64>) -> Self {
        self.setup.reset = value.map(|v| v as f32);
        self
    }

    /// Shows these colours from one side to the other in place of the bar.
    pub fn ramp(mut self, colors: &[Color32]) -> Self {
        self.setup.ramp = colors.iter().map(|c| color(*c)).collect();
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub fn label(&self) -> &str {
        &self.setup.label
    }

    pub fn value(&self) -> f64 {
        self.value
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// Shows it in `rect`. `id` is its own.
    pub fn show(self, ui: &mut egui::Ui, id: Id, rect: Rect, t: &Tokens) -> Shown {
        let on = self.enabled && ui.is_enabled();
        let look = match self.setup.form {
            Form::Across => look(t, rect.height(), on),
            Form::Fader => look(t, rect.width(), on),
            Form::Dial => dial_look(t, rect.width(), on),
        };
        CAPSULES.with_borrow_mut(|kept| {
            let capsule = kept.get(ui.ctx(), id, |k| k.setup == self.setup, || Kept::new(self.setup.clone(), look, on));
            capsule.look.set(look);
            capsule.enabled.set(on);
            let before = self.value as f32;
            capsule.value.set(before);
            let was_held = capsule.held.get();
            let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(rect));
            let response = capsule.host.show_as(&mut inside, id, rect.size());
            let (value, held) = (capsule.value.get(), capsule.held.get());
            let change = (value != before).then(|| Change { value: f64::from(value), begins: !was_held });
            Shown { response, change, held, released: was_held && !held }
        })
    }
}

/// The height of a capsule in a dialog's row.
const TALL: f32 = 26.0;

/// A capsule with its value beside it, as a number that can be dragged or written.
pub(crate) struct Slider<'a> {
    label: &'a str,
    range: (f64, f64),
    numbers: (f64, f64),
    reset: Option<f64>,
    width: Option<f32>,
    decimals: usize,
    step: Option<f64>,
    suffix: &'a str,
    text: &'a str,
    logarithmic: bool,
}

impl<'a> Slider<'a> {
    pub fn new(label: &'a str, range: (f64, f64), decimals: usize) -> Self {
        Self { label, range, numbers: range, reset: None, width: None, decimals, step: None, suffix: "", text: "", logarithmic: false }
    }

    /// What can be written, when that is more than the capsule covers.
    pub fn numbers(mut self, range: (f64, f64)) -> Self {
        self.numbers = range;
        self
    }

    pub fn reset(mut self, value: Option<f64>) -> Self {
        self.reset = value;
        self
    }

    /// The capsule's own width; the style's `slider_width` unless told.
    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }

    pub fn suffix(mut self, suffix: &'a str) -> Self {
        self.suffix = suffix;
        self
    }

    /// Written after the number.
    pub fn text(mut self, text: &'a str) -> Self {
        self.text = text;
        self
    }

    /// Spreads the values by their logarithm, if they are all above zero.
    pub fn logarithmic(mut self, on: bool) -> Self {
        self.logarithmic = on && self.range.0 > 0.0;
        self
    }

    /// What the capsule moves by; the last decimal shown unless told.
    pub fn step(mut self, step: f64) -> Self {
        self.step = Some(step).filter(|s| s.is_finite() && *s > 0.0);
        self
    }

    /// Adds it to `ui` and sets `value`. `id` is the capsule's own, and so is the response.
    pub fn show(self, ui: &mut egui::Ui, id: Id, value: &mut f64, t: &Tokens) -> Shown {
        ui.horizontal(|ui| {
            let along = |v: f64| if self.logarithmic { v.max(f64::MIN_POSITIVE).ln() } else { v };
            let width = self.width.unwrap_or(ui.spacing().slider_width).max(2.0 * TALL);
            let (rect, _) = ui.allocate_exact_size(egui::vec2(width, TALL), egui::Sense::hover());
            let (lo, hi) = self.range;
            let capsule = Capsule::new(self.label, along(*value), (along(lo), along(hi))).filled_from_start().reset(self.reset.map(along));
            let mut shown = capsule.show(ui, id, rect, t);
            if let Some(change) = &mut shown.change {
                let raw = if self.logarithmic { change.value.exp() } else { change.value };
                let per_unit = self.step.map_or_else(|| 10f64.powi(self.decimals as i32), |step| 1.0 / step);
                change.value = ((raw * per_unit).round() / per_unit).clamp(lo.min(hi), hi.max(lo));
                *value = change.value;
            }
            let (from, to) = self.numbers;
            let number = ui.add(Number::new(value).speed((hi - lo).abs() / 300.0).range(from..=to).max_decimals(self.decimals).suffix(self.suffix));
            if number.changed() {
                shown.change = Some(Change { value: *value, begins: !number.dragged() || number.drag_started() });
            }
            shown.held |= number.dragged();
            shown.released |= number.drag_stopped();
            crate::widgets::accessible_name(number, self.label);
            if !self.text.is_empty() {
                ui.label(self.text);
            }
            shown
        })
        .inner
    }
}

thread_local! {
    static CAPSULES: RefCell<Shelf<Kept>> = RefCell::default();
}

/// A capsule that lives on between passes.
struct Kept {
    setup: Setup,
    host: Host,
    value: Signal<f32>,
    held: Signal<bool>,
    enabled: Signal<bool>,
    look: Signal<SliderStyle>,
}

impl Kept {
    fn new(setup: Setup, look: SliderStyle, on: bool) -> Self {
        let (value, held, enabled, look) = (Signal::new(setup.range.0), Signal::new(false), Signal::new(on), Signal::new(look));
        let host = Host::new(build(&setup, &value, &held, &enabled, &look));
        Self { setup, host, value, held, enabled, look }
    }
}

fn build(setup: &Setup, value: &Signal<f32>, held: &Signal<bool>, on: &Signal<bool>, look: &Signal<SliderStyle>) -> View {
    // A drag must not take the arrow keys and the space bar from the timeline.
    let mut slider = view::Slider::new(&setup.label, value.clone(), setup.range).held(held.clone()).keyboard_on_press(false).ramp(setup.ramp.clone());
    slider = match setup.form {
        Form::Across => slider,
        Form::Fader => slider.upright().relative().scale(|db| db_to_pos(f64::from(db)), |along| pos_to_db(along) as f32),
        Form::Dial => slider.dial(),
    };
    if let Some(from) = setup.from {
        slider = slider.from(from);
    }
    if let Some(reset) = setup.reset {
        slider = slider.reset(reset);
    }
    let (on, look) = (on.clone(), look.clone());
    view::enabled(move || on.get(), slider.view(move || look.get()))
}

/// The capsule of `nodalia_theme::slider`.
fn look(t: &Tokens, height: f32, on: bool) -> SliderStyle {
    let Tokens { text, accent, .. } = *t;
    let (track, fill) = if on { (text.gamma_multiply(0.13), accent) } else { (text.gamma_multiply(0.13 / FADED), text.gamma_multiply(0.3 / FADED)) };
    SliderStyle {
        height,
        inset: 3.0,
        track: color(track),
        fill: color(fill),
        knob: color(Color32::WHITE),
        shade: color(Color32::from_black_alpha(46)),
        focus: color(accent),
    }
}

/// A dial of the same colours.
fn dial_look(t: &Tokens, width: f32, on: bool) -> SliderStyle {
    SliderStyle { inset: (width * 0.1).clamp(3.0, 4.5), ..look(t, width, on) }
}

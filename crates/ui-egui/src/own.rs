//! Nodui's own controls ([`nodui_controls`]) with Toma's look: its colours, its icons and its words.

pub(crate) use nodui_controls::{
    Area, Button, Capsule, Check, ColorChange, Combo, Controls, Dialog, Field, Hot, Number, Radio, Shown, Slider, Spot, Swatch, color, color_editor,
    dialog_open, escape_closes, paint_progress, progress,
};

use crate::icons::{self, Icon};
use crate::panels::mixer::{db_to_pos, pos_to_db};
use crate::theme::Tokens;
use egui::{Color32, Context, Rect, Response, Ui};
use nodui_controls::{Look, Scale, Words};
use nodui_kit_core::access::Role;
use nodui_kit_core::scene::Bitmap;
use nodui_kit_core::view::{Scroll, View};
use nodui_kit_egui::Host;
use toma_project::mixer::{FADER_MAX_DB, FADER_MIN_DB};

/// The height of a capsule slider in the inspector panels.
pub(crate) const CAPSULE: f32 = 20.0;

/// The corner of the small buttons of a track or a strip.
const SMALL_RADIUS: f32 = 5.0;

/// Gives the controls Toma's look and its words in the language of the interface.
pub(crate) fn dress(ctx: &Context, t: &Tokens) {
    Look::from(t).set(ctx);
}

impl From<&Tokens> for Look {
    fn from(t: &Tokens) -> Self {
        Self {
            accent: t.accent,
            text: t.text,
            faint: t.text_dim,
            panel: t.panel_bg,
            hover: t.hover,
            pressed: t.pressed,
            radius: t.radius_sm,
            title: "semibold",
            close: Some(|ui, at, id| nodalia_theme::creator::close_button(ui, &crate::theme::shown(ui.ctx()).creator(), at, id)),
            words: Words {
                close: tl!("Close"),
                hue: tl!("Hue"),
                saturation: tl!("Saturation"),
                brightness: tl!("Brightness"),
                opacity: tl!("Opacity"),
                code: tl!("Hex color"),
            },
        }
    }
}

impl From<Tokens> for Look {
    fn from(t: Tokens) -> Self {
        Self::from(&t)
    }
}

/// A mixer's fader at `db`, as high as its place. Only a drag moves it, so that no press makes a track
/// jump; a double click brings it to 0 dB.
pub(crate) fn fader(label: &str, db: f64) -> Capsule {
    let taper = Scale { name: "dB", along: |db| db_to_pos(f64::from(db)), value: |along| pos_to_db(along) as f32 };
    Capsule::upright(label, db, (FADER_MIN_DB, FADER_MAX_DB)).scale(taper).reset(Some(0.0))
}

/// The scroll bar of a panel of Nodui's, like those of the others: thin until the pointer is on it.
pub(crate) fn scroll_bar(scroll: Scroll, t: &Tokens) -> View {
    nodui_controls::scroll_bar(scroll, t.text)
}

/// Toma's icons and letters on a [`Spot`].
pub(crate) trait Drawn {
    /// `icon` in the middle, `size` wide, in the first of `ink` or, with the pointer on it, the other.
    fn icon(self, ui: &mut Ui, icon: Icon, size: f32, ink: [Color32; 2]) -> Response;
    /// The same with an icon of Nodalia's by its name.
    fn named_icon(self, ui: &mut Ui, icon: &str, size: f32, ink: [Color32; 2]) -> Response;
    /// The small ones of a track or a strip, `across` wide: `icon` in `ink`, over a ground with the
    /// pointer on it.
    fn small_icon(self, ui: &mut Ui, icon: Icon, ink: Color32, t: &Tokens) -> Response;
    /// The small ones with a letter (M, S, R): `lit` while it is on.
    fn letter(self, ui: &mut Ui, letter: &str, lit: Color32, t: &Tokens) -> Response;
}

impl Drawn for Spot<'_> {
    fn icon(self, ui: &mut Ui, icon: Icon, size: f32, ink: [Color32; 2]) -> Response {
        self.drawn(ui, size, |painter, at, over| icons::paint(painter, at, icon, ink[usize::from(over)]))
    }

    fn named_icon(self, ui: &mut Ui, icon: &str, size: f32, ink: [Color32; 2]) -> Response {
        self.drawn(ui, size, |painter, at, over| icons::paint_named(painter, at, icon, ink[usize::from(over)]))
    }

    fn small_icon(self, ui: &mut Ui, icon: Icon, ink: Color32, t: &Tokens) -> Response {
        let size = self.place().width() * 0.68;
        self.ground([Color32::TRANSPARENT, t.hover, t.hover], SMALL_RADIUS).icon(ui, icon, size, [ink; 2])
    }

    fn letter(self, ui: &mut Ui, letter: &str, lit: Color32, t: &Tokens) -> Response {
        let (fill, ink) = if self.is_on() { ([lit; 3], Color32::BLACK) } else { ([Color32::TRANSPARENT, t.hover, t.hover], t.text_dim) };
        self.ground(fill, SMALL_RADIUS).text(ui, letter, Tokens::semibold(10.5), [ink; 2])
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

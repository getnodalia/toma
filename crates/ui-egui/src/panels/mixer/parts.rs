//! What the strips of the three mixers are made of: fader and meters, pan dial, name and buttons.

use egui::{Align2, Color32, CornerRadius, Rect, pos2, vec2};

use super::{FADER_MIN_DB, RED, db_text, db_to_pos};
use crate::automation::Registry;
use crate::own::{Capsule, Shown};
use crate::theme::Tokens;
use crate::widgets::HotNumberOptions;

/// The space inside a strip, and how round it is.
pub(super) const PAD: f32 = 8.0;
const ROUND: f32 = 12.0;
pub(super) const DIAL: f32 = 40.0;
/// The name, the level and the buttons under a fader.
pub(super) const FOOT_H: f32 = 70.0;
/// Above a meter's bar: its clip light and what parts them.
const LIGHT_H: f32 = 4.0;
const LIGHT_ROOM: f32 = 7.0;
const SCALE_W: f32 = 18.0;
const SCALE_FONT: f32 = 9.5;
/// The marks of a fader, and the ones of a low fader.
const SCALE: [f64; 8] = [15.0, 6.0, 0.0, -6.0, -12.0, -20.0, -30.0, FADER_MIN_DB];
const SHORT_SCALE: [f64; 5] = [15.0, 0.0, -12.0, -30.0, FADER_MIN_DB];
const METER_SCALE: [i32; 5] = [0, -12, -24, -36, -48];
const TALL: f32 = 200.0;

pub(super) fn card(ui: &egui::Ui, r: Rect, t: &Tokens) {
    ui.painter().rect_filled(r, ROUND, t.text.gamma_multiply(0.04));
}

/// The groove of the faders, the dials and the meters.
fn groove(t: &Tokens) -> Color32 {
    t.text.gamma_multiply(0.13)
}

/// A strip's level.
#[derive(Clone, Copy)]
pub(super) struct Level<'a> {
    /// Its automation id, before `.fader` and `.meter`.
    pub ap: &'a str,
    /// What the fader sets: `Volume`, `Clip volume`.
    pub what: &'a str,
    pub db: f64,
    pub enabled: bool,
    pub meter: &'a [[f32; 2]],
    pub channels: usize,
}

/// Where a fader, its meters and their marks are. The marks go first where it is narrow.
struct Places {
    fader: Rect,
    meter: Rect,
    /// Where the marks of each end, at their right.
    marks: [Option<f32>; 2],
}

impl Places {
    fn of(area: Rect, channels: usize) -> Self {
        let n = channels.max(1) as f32;
        let fader = if area.width() < 60.0 { 22.0 } else { 26.0 };
        let meter = match channels {
            0..=2 if area.width() < 60.0 => n * 5.0 + (n - 1.0) * 2.0,
            0..=2 => n * 8.0 + (n - 1.0) * 3.0,
            _ if area.width() < 60.0 => n * 3.0 + (n - 1.0),
            _ => n * 4.0 + (n - 1.0) * 2.0,
        };
        let between = if area.width() < 60.0 { 6.0 } else { 8.0 };
        let bare = fader + between + meter;
        let left = if bare + SCALE_W + 4.0 <= area.width() { SCALE_W + 4.0 } else { 0.0 };
        let right = if bare + left + SCALE_W + 2.0 <= area.width() { SCALE_W + 2.0 } else { 0.0 };
        let x = (area.center().x - (left + bare + right) / 2.0).round();
        let at = |x: f32, w: f32| Rect::from_x_y_ranges(x..=x + w, area.y_range());
        let meter = at(x + left + fader + between, meter);
        Self { fader: at(x + left, fader), meter, marks: [(left > 0.0).then_some(x + SCALE_W), (right > 0.0).then_some(meter.max.x + right)] }
    }
}

/// The fader of a strip and its meters, in `area`.
pub(super) fn level(ui: &mut egui::Ui, auto: &mut Registry, area: Rect, of: Level<'_>, t: &Tokens) -> Shown {
    let Level { ap, what, db, enabled, meter, channels } = of;
    let places = Places::of(area, channels);
    let mark = |x: f32, y: f32, text: &str| {
        ui.painter().text(pos2(x, y), Align2::RIGHT_CENTER, text, Tokens::ui(SCALE_FONT), t.text_dim);
    };
    let tall = area.height() > TALL;
    if let Some(x) = places.marks[0] {
        let (end, travel) = (places.fader.max.y - places.fader.width() / 2.0, places.fader.height() - places.fader.width());
        for db in if tall { &SCALE[..] } else { &SHORT_SCALE[..] } {
            let text = if *db <= FADER_MIN_DB { "-∞".to_owned() } else { format!("{db:.0}") };
            mark(x, end - db_to_pos(*db) * travel, &text);
        }
    }
    if let Some(x) = places.marks[1] {
        let bar = places.meter.with_min_y(places.meter.min.y + LIGHT_ROOM);
        for db in METER_SCALE.iter().filter(|db| tall || *db % 24 == 0) {
            mark(x, bar.min.y + bar.height() * (-*db as f32 / 60.0), &db.to_string());
        }
    }
    meters(ui, places.meter, meter, channels, t);
    auto.add(&format!("{ap}.meter"), places.meter, &format!("Meter {} dB", super::meter_text(meter, channels)));
    fader(ui, auto, places.fader, of, enabled, what, db, t)
}

#[allow(clippy::too_many_arguments)]
fn fader(ui: &mut egui::Ui, auto: &mut Registry, r: Rect, of: Level<'_>, enabled: bool, what: &str, db: f64, t: &Tokens) -> Shown {
    let id = egui::Id::unique((of.ap, "fader"));
    let mut shown = crate::own::fader(tl!("Volume"), db).enabled(enabled).show(ui, id, r, t);
    shown.response = shown.response.on_hover_text(tl!("Volume (drag; double-click: 0 dB)"));
    auto.add(&format!("{}.fader", of.ap), r, &format!("{what} {}", db_text(db)));
    shown
}

/// One bar per channel, each with its peak and a clip light over it.
pub(super) fn meters(ui: &egui::Ui, r: Rect, m: &[[f32; 2]], channels: usize, t: &Tokens) {
    let n = channels.max(1) as f32;
    let gap = match channels {
        0..=2 if r.width() > 14.0 => 3.0,
        3.. if r.width() < n * 5.0 => 1.0,
        _ => 2.0,
    };
    let w = (r.width() - gap * (n - 1.0)) / n;
    for c in 0..channels.max(1) {
        let [level, peak] = m.get(c).copied().unwrap_or([-90.0; 2]);
        let bar = Rect::from_min_max(pos2(r.min.x + c as f32 * (w + gap), r.min.y + LIGHT_ROOM), pos2(r.min.x + c as f32 * (w + gap) + w, r.max.y));
        ui.painter().rect_filled(bar, w / 2.0, groove(t));
        crate::widgets::meter_bar(ui.painter(), bar, level, peak, t);
        let light = Rect::from_min_size(pos2(bar.min.x, r.min.y), vec2(w, LIGHT_H));
        ui.painter().rect_filled(light, LIGHT_H / 2.0, if peak >= -0.1 { RED } else { groove(t) });
    }
}

/// The pan dial of a strip with its ends marked and its number under it, `DIAL` wide from `top`.
/// What was done to the dial, and a number that was dragged or written.
pub(super) fn pan(ui: &mut egui::Ui, auto: &mut Registry, ap: &str, top: egui::Pos2, pan: f64, enabled: bool, t: &Tokens) -> (Shown, Option<f64>) {
    let dial = Rect::from_min_size(pos2(top.x - DIAL / 2.0, top.y), vec2(DIAL, DIAL));
    let mut shown = Capsule::dial(tl!("Pan"), pan, (-100.0, 100.0)).reset(Some(0.0)).enabled(enabled).show(ui, egui::Id::unique((ap, "pan")), dial, t);
    shown.response = shown.response.on_hover_text(tl!("Pan / balance (drag; double-click: centre)"));
    auto.add(&format!("{ap}.pan"), dial, "Pan");
    for (side, letter) in [(-1.0, "L"), (1.0, "R")] {
        ui.painter().text(pos2(top.x + side * 24.0, top.y + 32.0), Align2::CENTER_CENTER, letter, Tokens::ui(SCALE_FONT), t.text_dim);
    }
    let number = Rect::from_center_size(pos2(top.x, top.y + DIAL + 7.0), vec2(56.0, 18.0));
    let options = HotNumberOptions::new(1.0, (-100.0, 100.0), 1, "", t);
    let (r, written) = number_in(ui, number, tl!("Pan"), egui::Id::unique((ap, "panValue")), pan, enabled, options);
    auto.add(&format!("{ap}.panValue"), r.rect, &format!("{pan:.1}"));
    (shown, written)
}

/// A number in the middle of `r`.
pub(super) fn number_in(
    ui: &mut egui::Ui,
    r: Rect,
    label: &str,
    id: egui::Id,
    value: f64,
    enabled: bool,
    options: HotNumberOptions<'_>,
) -> (egui::Response, Option<f64>) {
    let layout = egui::Layout::top_down(egui::Align::Center);
    let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(r).layout(layout));
    if !enabled {
        inside.set_opacity(0.4);
    }
    crate::widgets::hot_number(&mut inside, label, id, value, options)
}

/// The name of a strip in the middle of `r`, after its place (A1) where it has one and there is room
/// for both, cut where it does not fit.
pub(super) fn name(ui: &egui::Ui, r: Rect, place: &str, name: &str, t: &Tokens) {
    const BETWEEN: f32 = 5.0;
    let width = |text: &str, font| ui.painter().layout_no_wrap(text.to_owned(), font, t.text).size().x;
    let both = width(place, Tokens::ui(12.0)) + BETWEEN + width(name, Tokens::semibold(12.5));
    let place = if both <= r.width() { place } else { "" };
    let mut job = egui::text::LayoutJob::default();
    let gap = if place.is_empty() { 0.0 } else { BETWEEN };
    job.append(place, 0.0, egui::TextFormat::simple(Tokens::ui(12.0), t.text_dim));
    job.append(name, gap, egui::TextFormat::simple(Tokens::semibold(12.5), t.text));
    job.wrap = egui::text::TextWrapping::truncate_at_width(r.width());
    let words = ui.painter().layout_job(job);
    ui.painter().galley(r.center() - words.size() / 2.0, words, t.text);
}

/// Where the `i`th of `n` small buttons in a row about `middle` is.
pub(super) fn button(middle: egui::Pos2, i: usize, n: usize, width: f32) -> Rect {
    let n = n as f32;
    let side = ((width - (n - 1.0)) / n).min(22.0);
    let gap = ((width - side * n) / (n - 1.0).max(1.0)).clamp(1.0, 4.0);
    let all = side * n + gap * (n - 1.0);
    Rect::from_center_size(pos2(middle.x - all / 2.0 + side / 2.0 + i as f32 * (side + gap), middle.y), vec2(side, 20.0))
}

/// What a level up to `db` paints of a bar, from the bottom: how far up each part goes and its colour.
pub(crate) fn zones(db: f32, t: &Tokens) -> impl Iterator<Item = (f32, f32, Color32)> {
    let up = |db: f32| ((db + 60.0) / 60.0).clamp(0.0, 1.0);
    let top = up(db);
    [(-60.0, -12.0, t.render_green), (-12.0, -3.0, t.render_yellow), (-3.0, 0.0, t.danger)]
        .into_iter()
        .map(move |(from, to, color)| (up(from), up(to).min(top), color))
        .filter(|(from, to, _)| to > from)
}

/// The corners of the `i`th of `n` parts of a bar `w` wide: a thin one is round at both ends, and a
/// wide one has the small corners of its ground.
pub(crate) fn corners(i: usize, n: usize, w: f32) -> CornerRadius {
    let round = (w / 2.0).round().min(4.0) as u8;
    let (low, high) = (if i == 0 { round } else { 0 }, if i + 1 == n { round } else { 0 });
    CornerRadius { nw: high, ne: high, sw: low, se: low }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_channel_has_its_bar_and_its_light_in_the_colours_of_the_theme() {
        for kind in [crate::theme::ThemeKind::Dark, crate::theme::ThemeKind::Medium, crate::theme::ThemeKind::Light] {
            let t = Tokens::for_kind(kind);
            let ctx = egui::Context::default();
            let area = Rect::from_min_size(pos2(20.0, 20.0), vec2(19.0, 107.0));
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| meters(ui, area, &[[-90.0; 2], [-90.0, 0.0]], 2, &t));
            out.textures_delta.clear();
            let drawn: Vec<_> = out
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Rect(r) => Some((r.rect, r.fill)),
                    _ => None,
                })
                .collect();
            let fill = |r: Rect| drawn.iter().find(|(at, _)| *at == r).map(|(_, fill)| *fill);
            for x in [20.0, 31.0] {
                assert_eq!(fill(Rect::from_min_size(pos2(x, 27.0), vec2(8.0, 100.0))), Some(groove(&t)), "{kind:?}");
            }
            let light = |x: f32| fill(Rect::from_min_size(pos2(x, 20.0), vec2(8.0, LIGHT_H)));
            assert_eq!((light(20.0), light(31.0)), (Some(groove(&t)), Some(RED)), "{kind:?}");
        }
    }

    #[test]
    fn buttons_stay_in_their_strip() {
        for width in [96.0, 54.0] {
            let at = |i| button(pos2(width / 2.0, 10.0), i, 3, width);
            assert!(at(0).min.x >= -0.01 && at(2).max.x <= width + 0.01, "{width}");
            assert!(at(0).max.x < at(1).min.x && at(1).max.x < at(2).min.x, "{width}");
        }
    }

    #[test]
    fn marks_go_before_anything_overlaps() {
        for (width, channels) in [(96.0, 2), (96.0, 6), (54.0, 2), (54.0, 6), (40.0, 2)] {
            let area = Rect::from_min_size(pos2(0.0, 0.0), vec2(width, 200.0));
            let places = Places::of(area, channels);
            assert!(places.fader.max.x < places.meter.min.x, "{width} {channels}");
            assert!(places.fader.min.x >= -0.5 && places.meter.max.x <= width + 0.5, "{width} {channels}");
            if let Some(x) = places.marks[0] {
                assert!(x < places.fader.min.x && x >= SCALE_W - 0.5, "{width} {channels}");
            }
            if let Some(x) = places.marks[1] {
                assert!(x > places.meter.max.x && x <= width + 0.5, "{width} {channels}");
            }
        }
        assert!(Places::of(Rect::from_min_size(pos2(0.0, 0.0), vec2(96.0, 200.0)), 2).marks.iter().all(Option::is_some));
    }
}

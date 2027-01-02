//! Audio Track Mixer and Audio Clip Mixer.
//!
//! Track Mixer strips (audio tracks, submixes, Mix): effect and send slots (behind the ▸
//! disclosure), input mapping, output assignment, pan knob, automation mode, M / S / R, fader with
//! a dB scale, stereo meters fed by the playing mix, the fader value and the strip name. Every
//! control goes through `mixer.*` commands: fader and knob drags are `mixer.touch` while held and
//! `mixer.release` when let go, so they are heard live during playback and recorded as automation
//! in Latch / Touch / Write mode.
//!
//! Automation ids: `mixer.<A1|S1|Mix>.<fader|value|pan|panValue|mode|mute|solo|record|output|input|
//! fx.<slot>|send.<slot>|meter|name>`, popup entries below them (`mixer.A1.mode.Touch`…), the
//! effects disclosure `mixer.showEffects`, and the footer transport `mixer.transport.<command>`.
//! The Clip Mixer uses `clipMixer.A1.<fader|value|pan|mute|solo|keyframe|mode>`, and `clipMixer.scroll`
//! when its strips, narrowed to fit the panel, still do not fit.
//!
//! Strips feeding a 5.1 submix or Mix show the 5.1 panner instead of the pan knob: a puck in the
//! listening square (`mixer.A1.pan51`, drag; double-click: front centre) with Center % and LFE
//! controls (`mixer.A1.pan51.center`, `mixer.A1.pan51.lfe`). Meters show one bar per channel
//! (six for 5.1 strips). The panel menu (`mixer.menu`) holds Show/Hide Tracks (`mixer.menu.showHide`,
//! then `mixer.showHide.<A1|S1>` per strip) and Meter Input(s) Only (`mixer.menu.meterInputOnly`),
//! which are also the commands `mixer.showHideTracks` and `mixer.meterInputOnly`.

mod parts;
pub(crate) use parts::{corners, zones};

use crate::own::Controls as _;
use crate::own::Drawn as _;
use crate::own::Spot;
use std::collections::HashMap;

use egui::{Align2, Color32, Rect, Sense, pos2, vec2};
use serde_json::{Value, json};
use toma_engine::mixer::strip_label;
use toma_project::mixer::{
    FADER_MAX_DB, FADER_MIN_DB, LANE_MUTE, LANE_PAN, LANE_PAN51_CENTER, LANE_PAN51_LFE, LANE_PAN51_X, LANE_PAN51_Y, LANE_VOLUME, MASTER_STRIP,
};
use toma_project::{AutomationMode, InputMap, Sequence, Track, TrackId};
use toma_time::{TimeDisplay, format_time};

use crate::TomaApp;
use crate::icons::{self, Icon};
use crate::own::Slider;
use crate::theme::Tokens;
use crate::widgets::HotNumberOptions;

// ------------------------------------------------------------------------------------- fader law

/// Fader taper: (dB, position 0 … 1). Our own law: most of the travel around unity gain.
const TAPER: [(f64, f32); 10] =
    [(-96.0, 0.0), (-60.0, 0.05), (-40.0, 0.14), (-30.0, 0.24), (-20.0, 0.38), (-12.0, 0.52), (-6.0, 0.64), (0.0, 0.76), (6.0, 0.88), (15.0, 1.0)];
const STRIP_W: f32 = 112.0;
/// Between two strips.
const GAP: f32 = 8.0;
/// Narrowest Clip Mixer strip: the M / S / keyframe buttons side by side.
const CLIP_STRIP_MIN_W: f32 = 62.0;
/// A Clip Mixer strip narrower than this gives up part of its margins.
const CLIP_NARROW: f32 = 90.0;
const SLOT_H: f32 = 24.0;
/// From a row of choices to the next.
const CHOICE_H: f32 = 28.0;
/// Over the effects and over the sends.
const CAPTION_H: f32 = 18.0;
/// A pan control and what is under it.
const PAN_H: f32 = 64.0;
/// A fader is never lower than this.
const LEAST_FADER: f32 = 136.0;
const RED: Color32 = Color32::from_rgb(0xd8, 0x50, 0x3f);
const MUTE_ON: Color32 = Color32::from_rgb(0x2d, 0x9d, 0x78);
const SOLO_ON: Color32 = Color32::from_rgb(0xf0, 0xf0, 0x4f);

/// Fader position (0 bottom … 1 top) of a dB value.
pub fn db_to_pos(db: f64) -> f32 {
    if db <= TAPER[0].0 {
        return 0.0;
    }
    for w in TAPER.windows(2) {
        let ((d0, p0), (d1, p1)) = (w[0], w[1]);
        if db <= d1 {
            return p0 + (p1 - p0) * ((db - d0) / (d1 - d0)) as f32;
        }
    }
    1.0
}

/// dB value of a fader position.
pub fn pos_to_db(p: f32) -> f64 {
    let p = p.clamp(0.0, 1.0);
    for w in TAPER.windows(2) {
        let ((d0, p0), (d1, p1)) = (w[0], w[1]);
        if p <= p1 {
            let db = d0 + (d1 - d0) * ((p - p0) / (p1 - p0)) as f64;
            return if db <= FADER_MIN_DB + 0.5 { FADER_MIN_DB } else { db };
        }
    }
    FADER_MAX_DB
}

fn db_text(db: f64) -> String {
    if db <= FADER_MIN_DB { "-∞".into() } else { format!("{db:.1}") }
}

/// [`db_text`] the way the person's region writes it.
fn db_shown(ctx: &egui::Context, db: f64) -> String {
    if db <= FADER_MIN_DB { db_text(db) } else { crate::widgets::number(ctx, db, 1) }
}

// ------------------------------------------------------------------------------------- meters

/// Meter key of the recording input (Meter Input(s) Only).
pub const INPUT_METER: u64 = u64::MAX - 1;

/// Per-strip meter state, `strip id → [level, peak]` per channel (dBFS; 2 channels, or 6 for 5.1
/// strips), fed by the playing mix ([`toma_render::mixer::LiveMix`]) with fast attack and a
/// 20 dB/s fall (peak holds 6 dB/s) while live, dropping within a quarter second after Stop. [`INPUT_METER`] holds the voice-over input.
pub fn poll_meters(app: &mut TomaApp, ui: &egui::Ui) -> HashMap<u64, Vec<[f32; 2]>> {
    let id = egui::Id::unique("mixer-meters");
    let frame = ui.ctx().cumulative_frame_nr();
    let (last, mut st): (u64, HashMap<u64, Vec<[f32; 2]>>) = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    if last == frame && frame != 0 {
        return st;
    }
    // without an audio device, the loudness feed is what mixes the programme (and posts meters)
    super::meters::feed_loudness(app);
    let mut fresh: Vec<(u64, Vec<f32>)> = app.session.previews.live.take_meters().into_iter().map(|(k, v)| (k.0, v)).collect();
    toma_engine::voiceover::post_input_meter(&mut app.session);
    let input = app.session.previews.live.take_input_meter();
    if !input.is_empty() {
        fresh.push((INPUT_METER, input));
    }
    // scrubbing plays through the same mixer, so its grains move the meters too
    let live = app.playback.playing || app.session.voiceover.recording() || app.scrub.is_open();
    // Once stopped, bars and peak holds drop within a quarter second instead of easing down for
    // seconds, which read as audio still playing.
    let (level_fall, peak_fall) = if live { (20.0, 6.0) } else { (360.0, 360.0) };
    let dt = ui.input(|i| i.stable_dt).min(0.1);
    for v in st.values_mut() {
        for m in v.iter_mut() {
            m[0] = (m[0] - level_fall * dt).max(-90.0);
            m[1] = (m[1] - peak_fall * dt).max(-90.0);
        }
    }
    if live {
        for (k, p) in fresh {
            let e = st.entry(k).or_default();
            if e.len() != p.len() {
                *e = vec![[-90.0; 2]; p.len()];
            }
            for (m, x) in e.iter_mut().zip(&p) {
                let l = 20.0 * x.max(1e-6).log10();
                m[0] = m[0].max(l);
                m[1] = m[1].max(l);
            }
        }
    }
    // After Stop, levels and peak holds still fall. Keep animating without pointer input until
    // both reach the floor, then let the idle window sleep (#1062).
    if live || st.values().flatten().any(|meter| meter.iter().any(|db| db.is_finite() && *db > -90.0)) {
        ui.ctx().request_repaint();
    }
    ui.data_mut(|d| d.insert_temp(id, (frame, st.clone())));
    st
}

/// Meter levels for the automation label, one per channel (silent channels read -90.0).
fn meter_text(m: &[[f32; 2]], channels: usize) -> String {
    (0..channels).map(|c| format!("{:.1}", m.get(c).map_or(-90.0, |v| v[0]))).collect::<Vec<_>>().join(" / ")
}

// ------------------------------------------------------------------------------------- helpers

struct Ctx<'a> {
    t: Tokens,
    seq: &'a Sequence,
    now: toma_time::Tick,
    recording: bool,
    acts: Vec<(String, Value)>,
}

impl Ctx<'_> {
    fn cmd(&mut self, id: &str, p: Value) {
        self.acts.push((id.to_string(), p));
    }
}

/// The value a control shows: a held override, else the automation (or static value) at the playhead.
fn shown(app: &TomaApp, tr: &Track, lane: &str, now: toma_time::Tick) -> f64 {
    app.session.previews.live.get(tr.id, lane).map(|o| o.value).unwrap_or_else(|| tr.lane_value(lane, now))
}

fn small_text(ui: &egui::Ui, pos: egui::Pos2, align: Align2, s: &str, size: f32, c: Color32) {
    ui.painter().text(pos, align, s, Tokens::ui(size), c);
}

/// What a slot holds, or the way to fill the next one where `text` is none.
fn slot_box(ui: &mut egui::Ui, r: Rect, text: Option<&str>, dim: bool, name: &str, t: &Tokens, id: egui::Id) -> egui::Response {
    let rest = if text.is_some() { t.field_bg } else { Color32::TRANSPARENT };
    let resp = Spot::new(r, id, name).quiet().ground([rest, t.hover, t.pressed], 6.0).show(ui);
    match text {
        Some(text) => {
            let ink = if dim { t.text_faint } else { t.text };
            let words = super::project_views::elided_name(ui, text, Tokens::ui(11.5), ink, r.width() - 14.0);
            ui.painter().galley(pos2(r.min.x + 7.0, r.center().y - words.size().y / 2.0), words, ink);
        }
        None => icons::paint(ui.painter(), Rect::from_center_size(r.center(), vec2(11.0, 11.0)), Icon::Plus, t.text_dim),
    }
    resp
}

/// How many slots a strip shows: the ones in use in the fullest one, and the next.
fn slots_shown(strips: &[TrackId], seq: &Sequence, most: usize, used: impl Fn(&Track) -> usize) -> usize {
    strips.iter().filter_map(|id| seq.strip(*id)).map(|tr| used(&tr) + 1).max().unwrap_or(1).min(most)
}

/// A control held by the pointer: heard while it moves (`mixer.touch`) and kept when it is let go
/// (`mixer.release`), or as it was after Escape.
fn hold(app: &mut TomaApp, ui: &egui::Ui, cx: &mut Ctx, id: TrackId, lane: &str, before: f64, shown: &crate::own::Shown) {
    let start = egui::Id::unique(("mixer-held", id.0, lane));
    if let Some(change) = shown.change {
        if change.begins {
            ui.data_mut(|d| d.insert_temp(start, before));
        }
        if !shown.released || ui.data(|d| d.get_temp::<f64>(start)).is_none_or(|was| (was - change.value).abs() > 1e-4) {
            cx.cmd("mixer.touch", json!({"strip": id.0, "lane": lane, "value": change.value, "time": cx.now.0}));
        } else if !cx.recording {
            app.session.previews.live.clear(id, lane);
            return;
        }
    }
    if shown.released {
        cx.cmd("mixer.release", json!({"strip": id.0, "lane": lane, "time": cx.now.0}));
    }
}

/// The DSP-backed audio effects that can go in an insert slot.
fn insert_effects() -> Vec<&'static toma_project::EffectDef> {
    toma_project::effect_defs().iter().filter(|d| d.kind == toma_project::EffectKind::Audio && !d.intrinsic && toma_render::audio_fx::supported(d.id)).collect()
}

/// Submixes a strip may route to (all of them for tracks; only later ones for submixes).
fn targets(seq: &Sequence, id: TrackId) -> Vec<&Track> {
    let me = seq.submix_tracks.iter().position(|t| t.id == id);
    seq.submix_tracks.iter().enumerate().filter(|(i, _)| me.is_none_or(|m| *i > m)).map(|(_, t)| t).collect()
}

// ------------------------------------------------------------------------------------- simple mixer

/// The Audio workspace's mixer: one wide fader with its meter per strip, the name, the level and
/// Mute / Solo. Routing, pan, automation and effects are in the Audio Track Mixer. Automation ids
/// are the same: `mixer.<strip>.fader|meter|mute|solo|name`.
pub fn simple_mixer(app: &mut TomaApp, ui: &mut egui::Ui, rect: Rect) {
    let t = app.tokens;
    let project = app.session.project.clone();
    let Some(seq) = app.session.state.active_sequence.and_then(|id| project.sequence(id)) else {
        crate::dock::placeholder(ui, rect, &t, tl!("(no sequence)"));
        return;
    };
    let meters = poll_meters(app, ui);
    let mut cx = Ctx { t, seq, now: app.session.playhead(), recording: app.session.mixrec.active(), acts: Vec::new() };
    let strips: Vec<TrackId> = seq.strip_ids().into_iter().filter(|id| !app.ui.mixer_hidden.contains(&id.0)).collect();
    let n = strips.len().max(1) as f32;
    let column = (rect.width() / n).clamp(72.0, 110.0);
    let total = column * n;
    let x0 = rect.min.x + ((rect.width() - total) / 2.0).max(0.0);
    let size = vec2(total + (x0 - rect.min.x) * 2.0, rect.height());
    strip_area(app, ui, rect, size, "mixer", |app, ui, all| {
        for (i, id) in strips.iter().enumerate() {
            let x = all.min.x + x0 - rect.min.x + i as f32 * column;
            let sr = Rect::from_min_max(pos2(x, all.min.y + 12.0), pos2(x + column, all.max.y - 8.0));
            if sr.intersects(ui.clip_rect()) {
                let m = meters.get(&id.0).cloned().unwrap_or_default();
                simple_strip(app, ui, &mut cx, *id, sr, &m);
            }
        }
    });
    let acts = std::mem::take(&mut cx.acts);
    run_actions(app, &ui.ctx().clone(), acts);
}

/// One strip of the simple mixer.
fn simple_strip(app: &mut TomaApp, ui: &mut egui::Ui, cx: &mut Ctx, id: TrackId, sr: Rect, meter: &[[f32; 2]]) {
    let t = cx.t;
    let seq = cx.seq;
    let Some(tr) = seq.strip(id).map(|c| c.into_owned()) else { return };
    let ap = format!("mixer.{}", strip_label(seq, id));
    let is_master = id == MASTER_STRIP;
    let sid = json!(id.0);
    let center = sr.center().x;
    let fader_bottom = sr.max.y - 74.0;
    let height = (fader_bottom - sr.min.y).min(420.0);
    if height > 50.0 {
        let well = Rect::from_min_max(pos2(center - 23.0, fader_bottom - height), pos2(center + 9.0, fader_bottom));
        let vol = shown(app, &tr, LANE_VOLUME, cx.now);
        let mut held = crate::own::fader(tl!("Volume"), vol).show(ui, egui::Id::unique(("simple", &ap, "fader")), well, t);
        held.response = held.response.on_hover_text(tl!("Volume (drag; double-click: 0 dB)"));
        app.auto.add(&format!("{ap}.fader"), well, &format!("Volume {}", db_text(vol)));
        hold(app, ui, cx, id, LANE_VOLUME, vol, &held);
        // the loudest channel, as one thin bar beside the fader
        let level = meter.iter().map(|v| v[0]).fold(-90.0_f32, f32::max);
        let bar = Rect::from_min_max(pos2(center + 17.0, well.min.y), pos2(center + 25.0, well.max.y));
        ui.painter().rect_filled(bar, 4.0, t.field_bg);
        let filled = bar.height() * ((level + 60.0) / 60.0).clamp(0.0, 1.0);
        if filled > 0.5 {
            let color = if level > -3.0 { RED } else { t.render_green };
            ui.painter().rect_filled(Rect::from_min_max(pos2(bar.min.x, bar.max.y - filled), bar.max), 4.0, color);
        }
        app.auto.add(&format!("{ap}.meter"), bar, &format!("Meter {} dB", meter_text(meter, meter.len().max(1))));
    }
    let name: &str = if is_master { &*tl!("Mix") } else { &tr.name };
    let name_rect = Rect::from_min_size(pos2(sr.min.x, fader_bottom + 8.0), vec2(sr.width(), 20.0));
    ui.painter().with_clip_rect(name_rect.intersect(ui.clip_rect())).text(name_rect.center(), Align2::CENTER_CENTER, name, Tokens::semibold(13.0), t.text);
    app.auto.add(&format!("{ap}.name"), name_rect, name);
    small_text(
        ui,
        pos2(center, fader_bottom + 36.0),
        Align2::CENTER_CENTER,
        &format!("{} dB", db_shown(ui.ctx(), shown(app, &tr, LANE_VOLUME, cx.now))),
        12.0,
        t.text_dim,
    );
    if is_master {
        return;
    }
    let muted = shown(app, &tr, LANE_MUTE, cx.now) >= 0.5;
    let b = |x: f32| Rect::from_min_size(pos2(x, fader_bottom + 50.0), vec2(22.0, 18.0));
    let m_r = Spot::new(b(center - 25.0), egui::Id::unique(("simple", &ap, "M")), tl!("Mute")).quiet().on(muted).letter(ui, "M", MUTE_ON, &t);
    app.auto.add(&format!("{ap}.mute"), b(center - 25.0), "Mute Track");
    if m_r.clicked() {
        if cx.recording && tr.mixer.mode.writes() {
            let v = if muted { 0.0 } else { 1.0 };
            cx.cmd("mixer.touch", json!({"strip": sid, "lane": LANE_MUTE, "value": v, "time": cx.now.0}));
            cx.cmd("mixer.release", json!({"strip": sid, "lane": LANE_MUTE, "time": cx.now.0}));
        } else {
            cx.cmd("mixer.setStrip", json!({"strip": sid, "muted": !tr.muted}));
        }
    }
    let s_r = Spot::new(b(center + 3.0), egui::Id::unique(("simple", &ap, "S")), tl!("Solo")).quiet().on(tr.solo).letter(ui, "S", SOLO_ON, &t);
    app.auto.add(&format!("{ap}.solo"), b(center + 3.0), "Solo Track");
    if s_r.clicked() {
        cx.cmd("mixer.setStrip", json!({"strip": sid, "solo": !tr.solo}));
    }
}

// ------------------------------------------------------------------------------------- track mixer

/// Egui memory key of the open Show/Hide Tracks dialog.
const SHOW_HIDE_TRACKS_OPEN: &str = "mixer-show-hide-open";

/// The key the Audio Track Mixer menu shows for `id`: its Audio Track Mixer binding, else its
/// application-wide one; empty when it has neither.
fn panel_key(app: &TomaApp, id: &str) -> String {
    let bindings = app.session.shortcuts.for_command(id);
    let b = bindings.iter().find(|b| b.panel.as_deref() == Some("Audio Track Mixer")).or_else(|| bindings.iter().find(|b| b.panel.is_none()));
    b.map(|b| crate::menus::shortcut_text(&b.keys)).unwrap_or_default()
}

/// Show/Hide Tracks… (`mixer.showHideTracks`): shows the Audio Track Mixer and opens its dialog.
pub(crate) fn open_show_hide_tracks(app: &mut TomaApp, ctx: &egui::Context) -> Value {
    app.show_panel(crate::dock::PanelKind::AudioTrackMixer);
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique(SHOW_HIDE_TRACKS_OPEN), true));
    json!({"dialog": "showHideTracks"})
}

/// Meter Input(s) Only (`mixer.meterInputOnly`, `{"on":bool?}`): sets the option, or toggles it
/// without `on`. Parameters that are neither an object nor null are an error.
pub(crate) fn set_meter_input_only(app: &mut TomaApp, params: &Value) -> Result<Value, String> {
    if !params.is_object() && !params.is_null() {
        return Err("command parameters must be an object".into());
    }
    let on = match params.get("on") {
        None | Some(Value::Null) => !app.ui.mixer_meter_input_only,
        Some(v) => v.as_bool().ok_or("`on` must be true or false")?,
    };
    app.ui.mixer_meter_input_only = on;
    Ok(json!({"meterInputOnly": on}))
}

pub fn track_mixer(app: &mut TomaApp, ui: &mut egui::Ui, rect: Rect) {
    let t = app.tokens;
    // Keep the immutable project snapshot alive while UI commands mutate the session.
    // Cloning a sequence here copies every clip and effect on every redraw.
    let project = app.session.project.clone();
    let Some(seq) = app.session.state.active_sequence.and_then(|id| project.sequence(id)) else {
        crate::dock::placeholder(ui, rect, &t, tl!("(no sequence)"));
        return;
    };
    let meters = poll_meters(app, ui);
    let mut cx = Ctx { t, seq, now: app.session.playhead(), recording: app.session.mixrec.active(), acts: Vec::new() };
    let footer = Rect::from_min_max(pos2(rect.min.x, rect.max.y - 44.0), rect.max);
    let body = Rect::from_min_max(pos2(rect.min.x + 10.0, rect.min.y + 8.0), pos2(rect.max.x - 10.0, footer.min.y - 4.0));
    // the slots and the menu of the panel, at the left of its foot
    let at = |i: f32| Rect::from_center_size(pos2(footer.min.x + 26.0 + i * 32.0, footer.center().y), vec2(28.0, 28.0));
    let inks = [t.icon, t.tab_text_active];
    let slots = Spot::new(at(0.0), egui::Id::unique("mixer-fx-toggle"), tl!("Show/Hide Effects and Sends")).on(app.ui.mixer_fx_open).lit(t);
    let aresp = slots.icon(ui, Icon::Fx, 16.0, inks);
    app.auto.add("mixer.showEffects", at(0.0), "Show/Hide Effects and Sends");
    if aresp.clicked() {
        app.ui.mixer_fx_open = !app.ui.mixer_fx_open;
    }
    // panel menu: Show/Hide Tracks, Meter Input(s) Only
    let mresp = Spot::new(at(1.0), egui::Id::unique("mixer-menu"), tl!("Audio Track Mixer menu")).lit(t).icon(ui, Icon::Hamburger, 16.0, inks);
    app.auto.add("mixer.menu", at(1.0), "Audio Track Mixer menu");
    let show_hide_id = egui::Id::unique(SHOW_HIDE_TRACKS_OPEN);
    let mut show_hide: bool = ui.data(|d| d.get_temp(show_hide_id)).unwrap_or(false);
    let (show_hide_key, meter_input_key) = (panel_key(app, "mixer.showHideTracks"), panel_key(app, "mixer.meterInputOnly"));
    egui::Popup::menu(&mresp).show(|ui| {
        let r = ui.add(crate::own::Button::new(tl!("Show/Hide Tracks…")).shortcut_text(show_hide_key));
        app.auto.add("mixer.menu.showHide", r.rect, "Show/Hide Tracks…");
        if r.clicked() {
            show_hide = true;
        }
        let on = app.ui.mixer_meter_input_only;
        let r = ui.add(crate::own::Button::choice(on, tl!("Meter Input(s) Only")).shortcut_text(meter_input_key));
        app.auto.add("mixer.menu.meterInputOnly", r.rect, "Meter Input(s) Only");
        if r.clicked() {
            app.ui.mixer_meter_input_only = !on;
        }
    });
    if show_hide {
        let mut open = true;
        let mut close = false;
        let closed = crate::own::Dialog::new(egui::Id::unique("mixer-show-hide"), tl!("Show/Hide Tracks")).show(ui.ctx(), app.tokens, |ui| {
            for id in seq.audio_tracks.iter().chain(&seq.submix_tracks).map(|t| t.id) {
                let label = strip_label(seq, id);
                let name = seq.mix_track(id).map(|t| t.name.clone()).unwrap_or_default();
                let mut shown = !app.ui.mixer_hidden.contains(&id.0);
                let r = ui.check(&mut shown, format!("{label}  {name}"));
                app.auto.add(&format!("mixer.showHide.{label}"), r.rect, &format!("Show {label}"));
                if r.changed() {
                    if shown {
                        app.ui.mixer_hidden.retain(|h| *h != id.0);
                    } else if !app.ui.mixer_hidden.contains(&id.0) {
                        app.ui.mixer_hidden.push(id.0);
                    }
                }
            }
            ui.add_space(6.0);
            let mut all = None;
            let ok = crate::widgets::dialog_buttons_beside(
                ui,
                |ui| all = Some(ui.press(tl!("Show All"))),
                |ui| ui.add(crate::widgets::primary_button(tl!("OK"), &app.tokens)),
            );
            if let Some(r) = all {
                app.auto.add("mixer.showHide.all", r.rect, "Show All");
                if r.clicked() {
                    app.ui.mixer_hidden.clear();
                }
            }
            app.auto.add("mixer.showHide.ok", ok.rect, "OK");
            close = ok.clicked();
        });
        if closed {
            open = false;
        }
        show_hide = open && !close;
    }
    ui.data_mut(|d| d.insert_temp(show_hide_id, show_hide));
    let strips: Vec<TrackId> = seq.strip_ids().into_iter().filter(|id| !app.ui.mixer_hidden.contains(&id.0)).collect();
    let slots = app.ui.mixer_fx_open.then(|| Slots {
        effects: slots_shown(&strips, seq, toma_project::mixer::MAX_INSERTS, |tr| tr.effects.len()),
        sends: slots_shown(&strips, seq, toma_project::mixer::MAX_SENDS, |tr| tr.mixer.sends.len()),
    });
    // strips never get shorter than their controls plus a usable fader: they scroll instead
    let need = parts::PAD * 2.0 + slots.map_or(0.0, Slots::height) + CHOICE_H * 3.0 + PAN_H + 8.0 + LEAST_FADER + parts::FOOT_H;
    let size = vec2(strips.len() as f32 * (STRIP_W + GAP) - GAP, need.max(body.height()));
    strip_area(app, ui, body, size, "mixer", |app, ui, all| {
        for (i, id) in strips.iter().enumerate() {
            let x = all.min.x + i as f32 * (STRIP_W + GAP);
            let sr = Rect::from_x_y_ranges(x..=x + STRIP_W, all.y_range());
            if !sr.intersects(ui.clip_rect()) {
                continue;
            }
            let armed = seq.audio_tracks.iter().any(|t| t.id == *id && t.mixer.record_arm);
            // Meter Input(s) Only: armed tracks show the recording input; other meters are idle
            let m = match (app.ui.mixer_meter_input_only, armed) {
                (false, _) => meters.get(&id.0),
                (true, true) => meters.get(&INPUT_METER),
                (true, false) => None,
            };
            strip(app, ui, &mut cx, *id, sr, slots, m.map_or(&[][..], Vec::as_slice));
        }
    });
    transport(app, ui, footer, &mut cx);
    let acts = std::mem::take(&mut cx.acts);
    run_actions(app, &ui.ctx().clone(), acts);
}

/// The slots at the top of every strip of the track mixer.
#[derive(Clone, Copy)]
struct Slots {
    effects: usize,
    sends: usize,
}

impl Slots {
    fn height(self) -> f32 {
        CAPTION_H * 2.0 + (self.effects + self.sends) as f32 * SLOT_H + 12.0
    }
}

/// A row of strips `size` large in `place`, where it scrolls: `add` draws them in the rectangle it
/// is given. Its bars are `<key>.scroll` and `<key>.vscroll`.
fn strip_area(app: &mut TomaApp, ui: &mut egui::Ui, place: Rect, mut size: egui::Vec2, key: &str, add: impl FnOnce(&mut TomaApp, &mut egui::Ui, Rect)) {
    // the bar at the bottom has its own room
    if size.x > place.width() + 0.5 && size.y <= place.height() {
        size.y = place.height() - 12.0;
    }
    let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(place));
    let low = size.y + if size.x > place.width() + 0.5 { 12.0 } else { 0.0 };
    let shown = crate::own::Area::both().id_salt((key, "strips")).auto_shrink([false, false]).show(&mut inside, |ui| {
        let (all, _) = ui.allocate_exact_size(vec2(size.x, low), Sense::hover());
        add(app, ui, all.with_max_y(all.min.y + size.y));
    });
    let (w, h) = (place.width(), place.height());
    if size.x > w + 0.5 {
        let x = place.min.x + shown.offset.x / size.x * w;
        app.auto.add(&format!("{key}.scroll"), Rect::from_min_max(pos2(x, place.max.y - 8.0), pos2(x + w * w / size.x, place.max.y)), "Scroll strips");
    }
    if low > h + 0.5 {
        let y = place.min.y + shown.offset.y / low * h;
        let bar = Rect::from_min_max(pos2(place.max.x - 8.0, y), pos2(place.max.x, y + h * h / low));
        app.auto.add(&format!("{key}.vscroll"), bar, "Scroll strips vertically");
    }
}

fn run_actions(app: &mut TomaApp, ctx: &egui::Context, acts: Vec<(String, Value)>) {
    for (id, p) in acts {
        let r = if toma_engine::find_command(&id).is_some() {
            app.session.execute(&id, p).map(|_| ()).map_err(|e| e.to_string())
        } else {
            crate::menus::invoke(app, ctx, &id, p).map(|_| ())
        };
        if let Err(e) = r {
            app.ui.status = e;
        }
    }
}

/// The effect and send slots at the top of a mixer strip: their popups (bypass, post-fader,
/// level, routing, submixes) and the double-click that opens the effect editor. Returns the
/// `y` below them.
fn mixer_slots(app: &mut TomaApp, ui: &mut egui::Ui, cx: &mut Ctx, id: TrackId, slots: Slots, sr: Rect) -> f32 {
    let t = cx.t;
    let seq = cx.seq;
    let (x, w) = (sr.min.x + parts::PAD, sr.width() - parts::PAD * 2.0);
    let mut y = sr.min.y + parts::PAD;
    let Some(tr) = seq.strip(id).map(|c| c.into_owned()) else { return y };
    let caption = |ui: &egui::Ui, y: f32, text: &str| small_text(ui, pos2(x + 2.0, y + 7.0), Align2::LEFT_CENTER, text, 11.0, t.text_dim);
    let label = strip_label(seq, id);
    let ap = format!("mixer.{label}");
    let is_master = id == MASTER_STRIP;
    let sid = json!(id.0);
    // ---- effect and send slots
    let mut open_editor = None;
    caption(ui, y, tl!("Effects"));
    y += CAPTION_H;
    for k in 0..slots.effects.min(tr.effects.len() + 1) {
        let r = Rect::from_min_size(pos2(x, y + k as f32 * SLOT_H), vec2(w, SLOT_H - 3.0));
        let fx = tr.effects.get(k);
        let text = match fx {
            Some(e) => format!("{}{}", if e.post_fader { "> " } else { "" }, e.def().map_or(e.effect.as_str(), |d| crate::i18n::t(d.name))),
            None => String::new(),
        };
        let name = if text.is_empty() { tl!("Add Effect").to_owned() } else { text.clone() };
        let resp = slot_box(ui, r, fx.map(|_| text.as_str()), fx.is_some_and(|e| !e.enabled), &name, &t, egui::Id::unique((&ap, "fx", k)));
        app.auto.add(&format!("{ap}.fx.{k}"), r, &if text.is_empty() { format!("Effect slot {}", k + 1) } else { text.clone() });
        egui::Popup::menu(&resp).show(|ui| {
            ui.set_min_width(180.0);
            match fx {
                Some(e) => {
                    if crate::panels::audio_fx_editor::can_edit_insert(&e.effect) {
                        let r0 = ui.press(tl!("Edit…"));
                        app.auto.add(&format!("{ap}.fx.{k}.edit"), r0.rect, "Edit…");
                        if r0.clicked() {
                            open_editor = Some(crate::panels::audio_fx_editor::FxTarget::Insert { strip: id.0, slot: k });
                        }
                        ui.separator();
                    }
                    let on = e.enabled;
                    let r1 = ui.choice(!on, tl!("Bypass"));
                    app.auto.add(&format!("{ap}.fx.{k}.bypass"), r1.rect, "Bypass");
                    if r1.clicked() {
                        cx.cmd("mixer.setInsert", json!({"strip": sid, "slot": k, "enabled": !on}));
                    }
                    let r2 = ui.choice(e.post_fader, tl!("Post-Fader"));
                    app.auto.add(&format!("{ap}.fx.{k}.postFader"), r2.rect, "Post-Fader");
                    if r2.clicked() {
                        cx.cmd("mixer.setInsert", json!({"strip": sid, "slot": k, "postFader": !e.post_fader}));
                    }
                    ui.separator();
                    let r3 = ui.press(tl!("Remove Effect"));
                    app.auto.add(&format!("{ap}.fx.{k}.remove"), r3.rect, "Remove Effect");
                    if r3.clicked() {
                        cx.cmd("mixer.removeInsert", json!({"strip": sid, "slot": k}));
                    }
                }
                None => {
                    // Premiere's effect-slot menu: one submenu per Audio Effects folder.
                    let fx = insert_effects();
                    let mut folders: Vec<&str> = Vec::new();
                    for d in &fx {
                        let f = d.category.get(1).copied().unwrap_or("");
                        if !folders.contains(&f) {
                            folders.push(f);
                        }
                    }
                    for folder in folders {
                        let items: Vec<_> = fx.iter().filter(|d| d.category.get(1).copied().unwrap_or("") == folder).collect();
                        let mut add = |ui: &mut egui::Ui| {
                            for d in &items {
                                let r = ui.press(crate::i18n::t(d.name));
                                app.auto.add(&format!("{ap}.fx.{k}.{}", d.id), r.rect, d.name);
                                if r.clicked() {
                                    cx.cmd("mixer.addInsert", json!({"strip": sid, "effect": d.id}));
                                    ui.close();
                                }
                            }
                        };
                        if folder.is_empty() {
                            add(ui);
                        } else {
                            let mr = ui.menu(crate::i18n::t(folder), |ui| add(ui));
                            app.auto.add(&format!("{ap}.fx.{k}.folder.{folder}"), mr.response.rect, folder);
                        }
                    }
                }
            }
        });
        if resp.double_clicked()
            && let Some(e) = fx
            && crate::panels::audio_fx_editor::can_edit_insert(&e.effect)
        {
            open_editor = Some(crate::panels::audio_fx_editor::FxTarget::Insert { strip: id.0, slot: k });
        }
    }
    y += slots.effects as f32 * SLOT_H + 4.0;
    if let Some(target) = open_editor {
        crate::panels::audio_fx_editor::open(app, target);
    }
    if !is_master {
        caption(ui, y, tl!("Sends"));
    }
    y += CAPTION_H;
    for k in 0..if is_master { 0 } else { slots.sends.min(tr.mixer.sends.len() + 1) } {
        let r = Rect::from_min_size(pos2(x, y + k as f32 * SLOT_H), vec2(w, SLOT_H - 3.0));
        let snd = tr.mixer.sends.get(k);
        let text = match snd {
            Some(s) => format!("{}{} {}", if s.pre_fader { tl!("pre ") } else { "" }, strip_label(seq, s.target), db_shown(ui.ctx(), s.level_db)),
            None => String::new(),
        };
        let name = if text.is_empty() { tl!("Add Send").to_owned() } else { text.clone() };
        let resp = slot_box(ui, r, snd.map(|_| text.as_str()), snd.is_some_and(|s| s.muted), &name, &t, egui::Id::unique((&ap, "send", k)));
        app.auto.add(&format!("{ap}.send.{k}"), r, &if text.is_empty() { format!("Send slot {}", k + 1) } else { text.clone() });
        let tg = targets(seq, id);
        egui::Popup::menu(&resp).show(|ui| {
            ui.set_min_width(180.0);
            match snd {
                Some(s) => {
                    let mut lvl = s.level_db;
                    let slider = Slider::new(tl!("Level"), (FADER_MIN_DB, FADER_MAX_DB), 1).reset(Some(0.0)).text("dB");
                    let sl = slider.show(ui, egui::Id::unique((&ap, "send-level", k)), &mut lvl, t);
                    app.auto.add(&format!("{ap}.send.{k}.level"), sl.response.rect, "Send level");
                    if sl.change.is_some() {
                        cx.cmd("mixer.setSend", json!({"strip": sid, "send": k, "levelDb": lvl}));
                    }
                    let r1 = ui.choice(s.pre_fader, tl!("Pre-Fader"));
                    app.auto.add(&format!("{ap}.send.{k}.preFader"), r1.rect, "Pre-Fader");
                    if r1.clicked() {
                        cx.cmd("mixer.setSend", json!({"strip": sid, "send": k, "preFader": !s.pre_fader}));
                    }
                    let r2 = ui.choice(s.muted, tl!("Mute Send"));
                    app.auto.add(&format!("{ap}.send.{k}.mute"), r2.rect, "Mute Send");
                    if r2.clicked() {
                        cx.cmd("mixer.setSend", json!({"strip": sid, "send": k, "muted": !s.muted}));
                    }
                    ui.separator();
                    let r3 = ui.press(tl!("Remove Send"));
                    app.auto.add(&format!("{ap}.send.{k}.remove"), r3.rect, "Remove Send");
                    if r3.clicked() {
                        cx.cmd("mixer.removeSend", json!({"strip": sid, "send": k}));
                    }
                }
                None => {
                    for s in &tg {
                        let lbl = format!("{} ({})", strip_label(seq, s.id), s.name);
                        let r = ui.press(&lbl);
                        app.auto.add(&format!("{ap}.send.{k}.{}", strip_label(seq, s.id)), r.rect, &lbl);
                        if r.clicked() {
                            cx.cmd("mixer.addSend", json!({"strip": sid, "target": s.id.0}));
                        }
                    }
                    if seq.submix_tracks.iter().all(|s| s.id != id) {
                        let r = ui.press(tl!("New Submix"));
                        app.auto.add(&format!("{ap}.send.{k}.newSubmix"), r.rect, "New Submix");
                        if r.clicked() {
                            let n = seq.submix_tracks.len();
                            cx.cmd("mixer.addSubmix", json!({}));
                            cx.cmd("mixer.addSend", json!({"strip": sid, "target": format!("S{}", n + 1)}));
                        }
                    }
                }
            }
        });
    }
    y += slots.sends as f32 * SLOT_H + 8.0;

    y
}

/// Draw one mixer strip. A missing track is a no-op; automation ids use `mixer.<label>`; the master strip has `MASTER_STRIP` handling.
fn strip(app: &mut TomaApp, ui: &mut egui::Ui, cx: &mut Ctx, id: TrackId, sr: Rect, slots: Option<Slots>, meter: &[[f32; 2]]) {
    let t = cx.t;
    let seq = cx.seq;
    let Some(tr) = seq.strip(id).map(|c| c.into_owned()) else { return };
    let label = strip_label(seq, id);
    let ap = format!("mixer.{label}");
    let is_master = id == MASTER_STRIP;
    let sid = json!(id.0);
    parts::card(ui, sr, &t);
    let (x, w) = (sr.min.x + parts::PAD, sr.width() - parts::PAD * 2.0);
    let mut y = slots.map_or(sr.min.y + parts::PAD, |slots| mixer_slots(app, ui, cx, id, slots, sr));
    let choice = |y: f32| Rect::from_min_size(pos2(x, y), vec2(w, CHOICE_H - 4.0));

    // ---- input / output
    if !is_master {
        let ir = choice(y);
        let iresp = crate::widgets::dropdown_text(ui, ir, crate::i18n::t(tr.mixer.input_map.label()), &t, egui::Id::unique((&ap, "input")));
        app.auto.add(&format!("{ap}.input"), ir, "Input channel mapping");
        egui::Popup::menu(&iresp).show(|ui| {
            for m in InputMap::ALL {
                let r = ui.choice(m == tr.mixer.input_map, crate::i18n::t(m.label()));
                app.auto.add(&format!("{ap}.input.{}", m.label()), r.rect, m.label());
                if r.clicked() {
                    cx.cmd("mixer.setStrip", json!({"strip": sid, "inputMap": m.label()}));
                }
            }
        });
        y += CHOICE_H;
        let or = choice(y);
        let out_label =
            tr.mixer.output.map(|o| seq.mix_track(o).map(|s| s.name.clone()).unwrap_or_else(|| tl!("Mix").into())).unwrap_or_else(|| tl!("Mix").into());
        let oresp = crate::widgets::dropdown_text(ui, or, &out_label, &t, egui::Id::unique((&ap, "output")));
        app.auto.add(&format!("{ap}.output"), or, "Track output assignment");
        let tg = targets(seq, id);
        egui::Popup::menu(&oresp).show(|ui| {
            let r = ui.choice(tr.mixer.output.is_none(), tl!("Mix"));
            app.auto.add(&format!("{ap}.output.Mix"), r.rect, "Mix");
            if r.clicked() {
                cx.cmd("mixer.setStrip", json!({"strip": sid, "output": "Mix"}));
            }
            for s in &tg {
                let r = ui.choice(tr.mixer.output == Some(s.id), &s.name);
                app.auto.add(&format!("{ap}.output.{}", strip_label(seq, s.id)), r.rect, &s.name);
                if r.clicked() {
                    cx.cmd("mixer.setStrip", json!({"strip": sid, "output": s.id.0}));
                }
            }
        });
        y += CHOICE_H + 4.0;
        if seq.pans_51(id) {
            pan51_panner(app, ui, cx, &tr, &ap, &sid, Rect::from_min_size(pos2(x, y), vec2(w, PAN_H)));
        } else {
            pan_dial(app, ui, cx, id, &tr, &ap, pos2(sr.center().x, y));
        }
        y += PAN_H;
    } else {
        y += CHOICE_H * 2.0 + 4.0 + PAN_H;
    }

    // ---- automation mode
    let mr = choice(y);
    let mode = tr.mixer.mode;
    let mresp = crate::widgets::dropdown_text(ui, mr, crate::i18n::t(mode.label()), &t, egui::Id::unique((&ap, "mode")));
    if cx.recording && mode.writes() {
        ui.painter().rect_filled(mr, t.radius_sm, RED.gamma_multiply(0.3));
    }
    app.auto.add(&format!("{ap}.mode"), mr, &format!("Automation mode: {}", mode.label()));
    egui::Popup::menu(&mresp).show(|ui| {
        for m in AutomationMode::ALL {
            let r = ui.choice(m == mode, crate::i18n::t(m.label()));
            app.auto.add(&format!("{ap}.mode.{}", m.label()), r.rect, m.label());
            if r.clicked() {
                cx.cmd("mixer.setStrip", json!({"strip": sid, "mode": m.label()}));
            }
        }
    });
    y += CHOICE_H + 4.0;

    // ---- fader and meters
    let foot = sr.max.y - parts::FOOT_H - 2.0;
    let area = Rect::from_min_max(pos2(x, y), pos2(x + w, foot - 4.0));
    let vol = shown(app, &tr, LANE_VOLUME, cx.now);
    let channels = if meter.is_empty() { toma_render::mixer::width_of(tr.channels) } else { meter.len() };
    let level = parts::Level { ap: &ap, what: "Volume", db: vol, enabled: true, meter, channels };
    let held = parts::level(ui, &mut app.auto, area, level, &t);
    hold(app, ui, cx, id, LANE_VOLUME, vol, &held);

    // ---- name and level
    let nr = Rect::from_min_size(pos2(x, foot), vec2(w, 20.0));
    if is_master {
        parts::name(ui, nr, "", tl!("Mix"), &t)
    } else {
        parts::name(ui, nr, &label, &tr.name, &t)
    }
    app.auto.add(&format!("{ap}.name"), nr, &tr.name);
    let vr = Rect::from_min_size(pos2(x, foot + 21.0), vec2(w, 18.0));
    let options = HotNumberOptions::new(0.1, (FADER_MIN_DB, FADER_MAX_DB), 1, " dB", &t);
    let (vresp, nv) = parts::number_in(ui, vr, tl!("Volume"), egui::Id::unique((&ap, "value")), vol.max(-96.0), true, options);
    app.auto.add(&format!("{ap}.value"), vresp.rect, &db_text(vol));
    if let Some(v) = nv {
        cx.cmd("mixer.setValue", json!({"strip": sid, "lane": LANE_VOLUME, "value": v}));
    }

    // ---- M / S / R
    if !is_master {
        let muted = shown(app, &tr, LANE_MUTE, cx.now) >= 0.5;
        let b = |i: usize| parts::button(pos2(sr.center().x, foot + 54.0), i, 3, w);
        let m_r = Spot::new(b(0), egui::Id::unique((&ap, "M")), tl!("Mute")).quiet().on(muted).letter(ui, "M", MUTE_ON, &t);
        app.auto.add(&format!("{ap}.mute"), b(0), "Mute Track");
        if m_r.clicked() {
            if cx.recording && mode.writes() {
                let v = if muted { 0.0 } else { 1.0 };
                cx.cmd("mixer.touch", json!({"strip": sid, "lane": LANE_MUTE, "value": v, "time": cx.now.0}));
                cx.cmd("mixer.release", json!({"strip": sid, "lane": LANE_MUTE, "time": cx.now.0}));
            } else {
                cx.cmd("mixer.setStrip", json!({"strip": sid, "muted": !tr.muted}));
            }
        }
        let s_r = Spot::new(b(1), egui::Id::unique((&ap, "S")), tl!("Solo")).quiet().on(tr.solo).letter(ui, "S", SOLO_ON, &t);
        app.auto.add(&format!("{ap}.solo"), b(1), "Solo Track");
        if s_r.clicked() {
            cx.cmd("mixer.setStrip", json!({"strip": sid, "solo": !tr.solo}));
        }
        let is_sub = seq.submix_tracks.iter().any(|s| s.id == id);
        if is_sub {
            let r_r = Spot::new(b(2), egui::Id::unique((&ap, "safe")), tl!("Solo safe")).on(tr.mixer.solo_safe).letter(ui, "◆", Color32::from_gray(0xc8), &t);
            app.auto.add(&format!("{ap}.soloSafe"), b(2), "Solo Safe");
            if r_r.clicked() {
                cx.cmd("mixer.setStrip", json!({"strip": sid, "soloSafe": !tr.mixer.solo_safe}));
            }
        } else {
            let r_r = Spot::new(b(2), egui::Id::unique((&ap, "R")), tl!("Enable track for recording")).on(tr.mixer.record_arm).letter(ui, "R", RED, &t);
            app.auto.add(&format!("{ap}.record"), b(2), "Enable Track for Recording");
            if r_r.clicked() {
                cx.cmd("mixer.setStrip", json!({"strip": sid, "recordArm": !tr.mixer.record_arm}));
            }
        }
    }
}

/// The pan dial under a strip's output: a drag is heard live, a double click centres it, and its
/// number is under it.
fn pan_dial(app: &mut TomaApp, ui: &mut egui::Ui, cx: &mut Ctx, id: TrackId, tr: &Track, ap: &str, top: egui::Pos2) {
    let pan = shown(app, tr, LANE_PAN, cx.now);
    let (held, written) = parts::pan(ui, &mut app.auto, ap, top, pan, true, &cx.t);
    hold(app, ui, cx, id, LANE_PAN, pan, &held);
    if let Some(v) = written {
        cx.cmd("mixer.setValue", json!({"strip": id.0, "lane": LANE_PAN, "value": v}));
    }
}

/// The 5.1 panner: a puck in the listening square (x left … right, y rear … front; speakers drawn
/// at L, C, R, Ls, Rs), and the Center % and LFE values. Drags are `mixer.touch` / `mixer.release`
/// on the `pan51.x` / `pan51.y` lanes, so they are heard live and recorded like the pan knob.
fn pan51_panner(app: &mut TomaApp, ui: &mut egui::Ui, cx: &mut Ctx, tr: &Track, ap: &str, sid: &Value, r: Rect) {
    let t = cx.t;
    let px = shown(app, tr, LANE_PAN51_X, cx.now);
    let py = shown(app, tr, LANE_PAN51_Y, cx.now);
    let sq = Rect::from_min_size(pos2(r.min.x, r.min.y), vec2(50.0, 50.0));
    let resp =
        ui.interact(sq, egui::Id::unique((ap, "pan51")), Sense::click_and_drag()).on_hover_text(tl!("5.1 panner (drag the puck; double-click: front centre)"));
    let p = ui.painter();
    let lit = resp.hovered() || resp.dragged();
    p.rect_filled(sq, t.radius_sm, t.text.gamma_multiply(if lit { 0.17 } else { 0.13 }));
    let inner = sq.shrink(7.0);
    let to_pos =
        |x: f64, y: f64| pos2(inner.center().x + (x / 100.0) as f32 * inner.width() / 2.0, inner.center().y - (y / 100.0) as f32 * inner.height() / 2.0);
    // speakers
    for (x, y) in [(-100.0, 100.0), (0.0, 100.0), (100.0, 100.0), (-100.0, -100.0), (100.0, -100.0)] {
        p.circle_filled(to_pos(x, y), 2.0, t.text_faint);
    }
    let puck = to_pos(px, py);
    p.circle_filled(puck, if lit { 6.0 } else { 5.0 }, t.accent);
    p.circle_filled(puck, 2.0, Color32::WHITE);
    app.auto.add(&format!("{ap}.pan51"), sq, &format!("5.1 panner x {px:.0} y {py:.0}"));
    if resp.dragged() {
        let d = resp.drag_delta();
        let nx = (px + (d.x / (inner.width() / 2.0) * 100.0) as f64).clamp(-100.0, 100.0);
        let ny = (py - (d.y / (inner.height() / 2.0) * 100.0) as f64).clamp(-100.0, 100.0);
        if nx != px || resp.drag_started() {
            cx.cmd("mixer.touch", json!({"strip": sid, "lane": LANE_PAN51_X, "value": nx, "time": cx.now.0}));
        }
        if ny != py || resp.drag_started() {
            cx.cmd("mixer.touch", json!({"strip": sid, "lane": LANE_PAN51_Y, "value": ny, "time": cx.now.0}));
        }
    }
    if resp.drag_stopped() {
        cx.cmd("mixer.release", json!({"strip": sid, "lane": LANE_PAN51_X, "time": cx.now.0}));
        cx.cmd("mixer.release", json!({"strip": sid, "lane": LANE_PAN51_Y, "time": cx.now.0}));
    }
    if resp.double_clicked() {
        cx.cmd("mixer.setValue", json!({"strip": sid, "lane": LANE_PAN51_X, "value": 0.0}));
        cx.cmd("mixer.setValue", json!({"strip": sid, "lane": LANE_PAN51_Y, "value": 100.0}));
    }
    // Center % and LFE (hot numbers)
    let center = shown(app, tr, LANE_PAN51_CENTER, cx.now);
    let lfe = shown(app, tr, LANE_PAN51_LFE, cx.now);
    let col_x = sq.max.x + 4.0;
    small_text(ui, pos2(col_x, r.min.y + 6.0), Align2::LEFT_CENTER, tl!("Center"), 9.0, t.text_dim);
    let cr = Rect::from_min_size(pos2(col_x, r.min.y + 12.0), vec2(r.max.x - col_x, 14.0));
    let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(cr));
    let (cresp, nc) = crate::widgets::hot_number(
        &mut cui,
        tl!("Center"),
        egui::Id::unique((ap, "pan51.center")),
        center,
        HotNumberOptions::new(1.0, (0.0, 100.0), 0, "%", &t),
    );
    app.auto.add(&format!("{ap}.pan51.center"), cresp.rect, &format!("Center {center:.0} %"));
    if let Some(v) = nc {
        cx.cmd("mixer.setValue", json!({"strip": sid, "lane": LANE_PAN51_CENTER, "value": v}));
    }
    small_text(ui, pos2(col_x, r.min.y + 32.0), Align2::LEFT_CENTER, "LFE", 9.0, t.text_dim);
    let lr = Rect::from_min_size(pos2(col_x, r.min.y + 38.0), vec2(r.max.x - col_x, 14.0));
    let mut lui = ui.new_child(egui::UiBuilder::new().max_rect(lr));
    let (lresp, nl) = crate::widgets::hot_number(
        &mut lui,
        "LFE",
        egui::Id::unique((ap, "pan51.lfe")),
        lfe.max(FADER_MIN_DB),
        HotNumberOptions::new(0.5, (FADER_MIN_DB, FADER_MAX_DB), 1, "", &t),
    );
    app.auto.add(&format!("{ap}.pan51.lfe"), lresp.rect, &format!("LFE {}", db_text(lfe)));
    if let Some(v) = nl {
        cx.cmd("mixer.setValue", json!({"strip": sid, "lane": LANE_PAN51_LFE, "value": v}));
    }
}

/// The foot of the track mixer: the time, the transport and the length of the sequence.
fn transport(app: &mut TomaApp, ui: &mut egui::Ui, row: Rect, cx: &mut Ctx) {
    let t = cx.t;
    let settings = &cx.seq.settings;
    let buttons: [(Icon, &str, &str); 6] = [
        (Icon::GoToIn, "markers.goToIn", tl!("Go to In Point")),
        (Icon::GoToOut, "markers.goToOut", tl!("Go to Out Point")),
        (if app.playback.playing { Icon::Pause } else { Icon::Play }, "playback.toggle", tl!("Play-Stop Toggle (Space)")),
        (Icon::Play, "playback.inToOut", tl!("Play In to Out")),
        (Icon::Loop, "playback.loop", tl!("Loop")),
        (Icon::Mic, "voiceover.recordToggle", tl!("Record (voice-over on the record-enabled track)")),
    ];
    const SIDE: f32 = 28.0;
    const PLAY: f32 = 34.0;
    let wide = SIDE * 5.0 + PLAY + 6.0 * 5.0;
    // the times show where they leave the buttons in the middle
    let beside = row.width() / 2.0 - wide / 2.0;
    let time = |time| format_time(time, settings.frame_rate, settings.drop_frame, TimeDisplay::Timecode, settings.sample_rate as i64);
    let mut x = if beside > 190.0 { row.center().x - wide / 2.0 } else { (row.max.x - 12.0 - wide).max(row.min.x + 84.0) };
    if beside > 190.0 {
        ui.painter().text(pos2(row.min.x + 84.0, row.center().y), Align2::LEFT_CENTER, time(cx.now), Tokens::mono(13.0), t.text);
        ui.painter().text(pos2(row.max.x - 14.0, row.center().y), Align2::RIGHT_CENTER, time(cx.seq.duration()), Tokens::mono(12.0), t.text_dim);
    }
    for (icon, cmd, tip) in buttons {
        let side = if cmd == "playback.toggle" { PLAY } else { SIDE };
        let r = Rect::from_center_size(pos2(x + side / 2.0, row.center().y), vec2(side, side));
        let clicked = if cmd == "voiceover.recordToggle" {
            let resp = Spot::new(r, egui::Id::unique(("mixer-transport", cmd)), tip).on(app.session.voiceover.recording()).lit(t).show(ui);
            app.auto.add(&format!("mixer.transport.{cmd}"), r, tip);
            ui.painter().circle_filled(r.center(), 6.0, RED);
            resp.clicked()
        } else {
            super::monitor::transport_button(app, ui, r, "mixer", icon, cmd, tip)
        };
        if cmd == "playback.inToOut" {
            // braces around the play triangle
            for s in [-1.0f32, 1.0] {
                let edge = Rect::from_center_size(r.center() + vec2(s * 10.0, 0.0), vec2(2.0, 12.0));
                ui.painter().rect_filled(edge, 1.0, t.icon);
            }
        }
        if clicked {
            cx.cmd(cmd, json!({}));
        }
        x += side + 6.0;
    }
}

// ------------------------------------------------------------------------------------- clip mixer

/// Audio Clip Mixer: one strip per audio track, controlling the clip under the playhead (clip
/// Volume and Panner). With the keyframe button on, changes add keyframes at the playhead.
pub fn clip_mixer(app: &mut TomaApp, ui: &mut egui::Ui, rect: Rect) {
    let t = app.tokens;
    // Keep the immutable project snapshot alive while UI commands mutate the session.
    // Cloning a sequence here copies every clip and effect on every redraw.
    let project = app.session.project.clone();
    let Some(seq) = app.session.state.active_sequence.and_then(|id| project.sequence(id)) else {
        crate::dock::placeholder(ui, rect, &t, tl!("(no sequence)"));
        return;
    };
    let meters = poll_meters(app, ui);
    let now = app.session.playhead();
    let mut acts: Vec<(String, Value)> = Vec::new();
    let kf_id = egui::Id::unique("clip-mixer-keyframes");
    let mut write_kf: HashMap<u64, bool> = ui.data(|d| d.get_temp(kf_id)).unwrap_or_default();
    // Like Premiere, the strips narrow so that every track fits the panel; below the narrowest
    // usable strip the row scrolls instead, so no track is out of reach (#1922).
    let place = Rect::from_min_max(rect.min + vec2(10.0, 8.0), rect.max - vec2(10.0, 8.0));
    let n = seq.audio_tracks.len().max(1) as f32;
    let gap = if (place.width() + GAP) / n - GAP < CLIP_NARROW { 4.0 } else { GAP };
    let sw = ((place.width() + gap) / n - gap).clamp(CLIP_STRIP_MIN_W, STRIP_W);
    strip_area(app, ui, place, vec2(n * (sw + gap) - gap, place.height()), "clipMixer", |app, ui, all| {
        for (i, tr) in seq.audio_tracks.iter().enumerate() {
            let x = all.min.x + i as f32 * (sw + gap);
            let sr = Rect::from_x_y_ranges(x..=x + sw, all.y_range());
            if !sr.intersects(ui.clip_rect()) {
                continue;
            }
            let label = format!("A{}", i + 1);
            let ap = format!("clipMixer.{label}");
            parts::card(ui, sr, &t);
            let pad = if sw < CLIP_NARROW { 4.0 } else { parts::PAD };
            let (left, w) = (sr.min.x + pad, sr.width() - pad * 2.0);
            let clip = tr.item_at(now).filter(|c| c.enabled);
            let active = clip.is_some();
            let mt = clip.map(|c| c.source_time_at(now));
            let vol = clip.and_then(|c| c.effect("volume")).map(|e| e.f64_at("level", mt.unwrap_or_default())).unwrap_or(0.0);
            let pan = clip.and_then(|c| c.effect("panner")).map(|e| e.f64_at("balance", mt.unwrap_or_default())).unwrap_or(0.0);
            let kf = *write_kf.get(&tr.id.0).unwrap_or(&false);
            // during an automation pass, moves are live gestures (recorded in Latch / Touch / Write)
            let gestures = app.session.mixrec.active();
            let lane_of = |effect: &str| if effect == "panner" { "pan" } else { "volume" };
            let set = |acts: &mut Vec<(String, Value)>, effect: &str, param: &str, v: f64, begin: bool| {
                if gestures {
                    acts.push(("clipMixer.touch".into(), json!({"track": tr.id.0, "lane": lane_of(effect), "value": v, "time": now.0})));
                } else if let Some(c) = clip {
                    acts.push(("clipMixer.set".into(), json!({"clip": c.id.0, "effect": effect, "param": param, "value": v, "keyframe": kf, "begin": begin})));
                }
            };
            let release = |acts: &mut Vec<(String, Value)>, effect: &str| {
                if gestures {
                    acts.push(("clipMixer.release".into(), json!({"track": tr.id.0, "lane": lane_of(effect), "time": now.0})));
                }
            };
            let live = &app.session.previews.live;
            let vol = live.get(tr.id, toma_render::audio::CLIP_LANE_VOLUME).map(|o| o.value).unwrap_or(vol);
            let pan = live.get(tr.id, toma_render::audio::CLIP_LANE_PAN).map(|o| o.value).unwrap_or(pan);
            let (dial, written) = parts::pan(ui, &mut app.auto, &ap, pos2(sr.center().x, sr.min.y + parts::PAD + CHOICE_H + 4.0), pan, active, &t);
            let written = written.filter(|_| active);
            if let Some(c) = dial.change {
                set(&mut acts, "panner", "balance", c.value, c.begins);
            } else if let Some(v) = written {
                set(&mut acts, "panner", "balance", v, true);
            }
            if dial.released || written.is_some() {
                release(&mut acts, "panner");
            }
            // automation mode (Clip Mixer)
            let mode = toma_engine::mixer::clip_mode(&app.session, tr.id);
            let mdr = Rect::from_min_size(pos2(left, sr.min.y + parts::PAD), vec2(w, CHOICE_H - 4.0));
            let mdresp = crate::widgets::dropdown_text(ui, mdr, crate::i18n::t(mode.label()), &t, egui::Id::unique((&ap, "mode")));
            app.auto.add(&format!("{ap}.mode"), mdr, &format!("Clip automation mode: {}", mode.label()));
            egui::Popup::menu(&mdresp).show(|ui| {
                for m in AutomationMode::ALL {
                    let r = ui.choice(m == mode, crate::i18n::t(m.label()));
                    app.auto.add(&format!("{ap}.mode.{}", m.label()), r.rect, m.label());
                    if r.clicked() {
                        acts.push(("clipMixer.setMode".into(), json!({"track": tr.id.0, "mode": m.label()})));
                    }
                }
            });
            // M S ◇
            let foot = sr.max.y - parts::FOOT_H - 2.0;
            let b = |i: usize| parts::button(pos2(sr.center().x, foot + 54.0), i, 3, w);
            let mr = Spot::new(b(0), egui::Id::unique((&ap, "M")), tl!("Mute")).quiet().on(tr.muted).letter(ui, "M", MUTE_ON, &t);
            app.auto.add(&format!("{ap}.mute"), b(0), "Mute Track");
            if mr.clicked() {
                acts.push(("mixer.setStrip".into(), json!({"strip": tr.id.0, "muted": !tr.muted})));
            }
            let so = Spot::new(b(1), egui::Id::unique((&ap, "S")), tl!("Solo")).quiet().on(tr.solo).letter(ui, "S", SOLO_ON, &t);
            app.auto.add(&format!("{ap}.solo"), b(1), "Solo Track");
            if so.clicked() {
                acts.push(("mixer.setStrip".into(), json!({"strip": tr.id.0, "solo": !tr.solo})));
            }
            let kresp = Spot::new(b(2), egui::Id::unique((&ap, "kf")), tl!("Write keyframes")).on(kf).small_icon(
                ui,
                Icon::Keyframe,
                if kf { t.accent } else { t.text_faint },
                &t,
            );
            app.auto.add(&format!("{ap}.keyframe"), b(2), "Write Keyframes");
            if kresp.clicked() {
                write_kf.insert(tr.id.0, !kf);
            }
            // fader and meters
            let m = meters.get(&tr.id.0).map_or(&[][..], Vec::as_slice);
            let channels = if m.is_empty() { toma_render::mixer::width_of(tr.channels) } else { m.len() };
            let area = Rect::from_min_max(pos2(left, sr.min.y + parts::PAD + CHOICE_H + PAN_H + 12.0), pos2(left + w, foot - 4.0));
            if area.height() > 50.0 {
                let level = parts::Level { ap: &ap, what: "Clip volume", db: vol, enabled: active, meter: m, channels };
                let held = parts::level(ui, &mut app.auto, area, level, &t);
                if let Some(c) = held.change {
                    set(&mut acts, "volume", "level", c.value, c.begins);
                }
                if held.released {
                    release(&mut acts, "volume");
                }
            }
            // dB readout: drag to scrub, click to type a value (clamped to the fader range), like the track mixer
            let vr = Rect::from_min_size(pos2(left, foot + 21.0), vec2(w, 18.0));
            let options = HotNumberOptions::new(0.1, (FADER_MIN_DB, FADER_MAX_DB), 1, " dB", &t);
            let (vresp, nv) = parts::number_in(ui, vr, tl!("Volume"), egui::Id::unique((&ap, "value")), vol.max(-96.0), active, options);
            app.auto.add(&format!("{ap}.value"), vresp.rect, &db_text(vol));
            if let (Some(v), true) = (nv, active) {
                set(&mut acts, "volume", "level", v, !vresp.dragged() || vresp.drag_started());
                if !vresp.dragged() {
                    release(&mut acts, "volume");
                }
            }
            if vresp.drag_stopped() {
                release(&mut acts, "volume");
            }
            parts::name(ui, Rect::from_min_size(pos2(left, foot), vec2(w, 20.0)), &label, &tr.name, &t);
        }
    });
    ui.data_mut(|d| d.insert_temp(kf_id, write_kf));
    run_actions(app, &ui.ctx().clone(), acts);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn taper_roundtrips_and_is_monotonic() {
        let mut last = f64::NEG_INFINITY;
        for i in 0..=100 {
            let p = i as f32 / 100.0;
            let db = pos_to_db(p);
            assert!(db >= last - 1e-9);
            last = db;
            if db > FADER_MIN_DB {
                assert!((db_to_pos(db) - p).abs() < 1e-4, "{p} → {db}");
            }
        }
        assert_eq!(db_to_pos(0.0), 0.76);
        assert_eq!(pos_to_db(1.0), 15.0);
        assert_eq!(pos_to_db(0.0), FADER_MIN_DB);
    }
}

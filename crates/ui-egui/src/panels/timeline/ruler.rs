use super::layout::Layout;
use super::{
    Align2, Color32, Drag, EDGE_PX, Icon, ItemId, Rect, Sense, Sequence, Stroke, ThumbnailMode, Tick, TimeRange, Tokens, TomaApp, Value, format_time, icons,
    json, marker_range_rect, marker_rect, pos2, vec2, work_area_rect,
};
use crate::own::Controls as _;
use crate::panels::timeline_hit::marker_end_rect;

/// The Ruler's two strides, in frames: `(tick, label)`.
///
/// `label` is the first ladder step wide enough to keep timestamps apart (110 pt); `tick` is the
/// finest divisor of `label` that still leaves ticks 12 pt apart. Deriving the tick stride as a
/// divisor puts every label on a tick and keeps the ticks between labels evenly spaced.
pub fn ruler_steps(frame_px: f64, base: i64) -> (i64, i64) {
    // `FrameRate` is plain serde data, so a step past `base` can overflow; saturate instead.
    let big = |k: i64| base.saturating_mul(k);
    let steps = [1, 2, 5, 10, base / 2, base, big(2), big(5), big(10), big(15), big(30), big(60), big(120), big(300), big(600), big(1800), big(3600)];
    let label_step = (*steps.iter().find(|s| **s as f64 * frame_px >= 110.0).unwrap_or(&big(3600))).max(1);
    // Labels are at least 110 pt apart, so a divisor no larger than 9 keeps ticks >= 12 pt.
    let minor =
        (1..=9).rev().filter(|k| label_step.rem_euclid(*k) == 0).map(|k| label_step / k).find(|m| *m as f64 * frame_px >= 12.0).unwrap_or(label_step).max(1);
    (minor, label_step)
}

/// A ruler label without what every label repeats: the frames when the labels stand on whole seconds,
/// and the hours of the first hour (`00:00:05:00` reads `00:05`). Other displays are left as they are.
fn ruler_label(full: &str, whole_seconds: bool) -> &str {
    let parts = full.split([':', ';']).count();
    if parts != 4 || !full.is_ascii() {
        return full;
    }
    let short = if whole_seconds { full.rsplit_once([':', ';']).map_or(full, |(head, _)| head) } else { full };
    short.strip_prefix("00:").unwrap_or(short)
}

/// Draw editable timecode, the timeline toolbar and ruler. Rejected timecode edits report a status message; toolbar command errors are ignored.
pub(super) fn draw_top(app: &mut TomaApp, ui: &mut egui::Ui, rect: Rect, seq: &Sequence, layout: &Layout, t: &Tokens, seq_id: ItemId) {
    let p = ui.painter().clone();
    let rate = seq.settings.frame_rate;
    let ruler = layout.ruler;
    // background of the whole top block
    p.rect_filled(Rect::from_min_max(rect.min, pos2(rect.max.x, ruler.max.y)), 0.0, t.panel_bg);
    // toolbar: the everyday tools, then snapping and markers; the rest show under the pointer
    let y = rect.min.y + 5.0;
    let row = Rect::from_min_max(pos2(rect.min.x, rect.min.y), pos2(rect.max.x, ruler.min.y));
    let near = ui.rect_contains_pointer(row) || egui::Popup::is_any_open(ui.ctx());
    // A layout without a Tools panel keeps the tools in this row.
    let inline_tools = !app.ui.dock.contains(&crate::dock::PanelKind::Tools);
    let (main, others): (Vec<_>, Vec<_>) = if inline_tools {
        use crate::state::Tool;
        crate::state::Tool::groups().into_iter().partition(|g| matches!(g.first(), Some(Tool::Selection | Tool::Razor | Tool::Type)))
    } else {
        Default::default()
    };
    let mut x = rect.min.x + 10.0;
    let places: Vec<_> = main
        .into_iter()
        .map(|group| {
            let at = pos2(x, y);
            x += 36.0;
            (group, at, true)
        })
        .collect();
    crate::panels::tools::buttons(app, ui, places);
    x = toggle_buttons(app, ui, pos2(x, y), near);
    let places: Vec<_> = others
        .into_iter()
        .map(|group| {
            let shown = near || group.contains(&app.ui.tool);
            let at = pos2(x, y);
            x += 36.0;
            (group, at, shown)
        })
        .collect();
    crate::panels::tools::buttons(app, ui, places);
    // zoom: − slider +, at the right end of the row
    let zoom = zoom_rect(rect, y);
    if zoom.min.x > x + 8.0 {
        zoom_control(app, ui, zoom, t);
    }
    // the time, quiet, left of the zoom
    let tc = format_time(app.session.playhead(), rate, seq.settings.drop_frame, seq.settings.display, seq.settings.sample_rate as i64);
    let tc_rect = Rect::from_min_size(pos2((zoom.min.x - 112.0).max(x), y + 6.0), vec2(100.0, 20.0));
    let tc_id = egui::Id::unique(("timeline-tc", seq_id));
    match crate::widgets::timecode_field(
        ui,
        tc_id,
        tc_rect,
        &tc,
        app.session.playhead(),
        Tick::ZERO,
        rate,
        seq.settings.drop_frame,
        seq.settings.display,
        t.text,
    ) {
        Some(Ok(time)) => {
            if let Err(e) = app.session.execute("playhead.set", json!({"time": time.0})) {
                app.ui.status = e.to_string();
            }
        }
        Some(Err(e)) => app.ui.status = e,
        None => {}
    }
    app.auto.add("timeline.timecode", tc_rect, &tc);
    // ----- ruler: markers row · labels · ticks · 2 pt render bar
    let clip = p.with_clip_rect(ruler);
    let label_y = ruler.min.y + 20.0;
    let tick_base = ruler.max.y - 3.0;
    let (minor, label_step) = ruler_steps(layout.pps / rate.as_f64(), rate.timecode_base());
    // In/Out band
    if seq.mark_in.is_some() || seq.mark_out.is_some() {
        let a = layout.x_of(seq.mark_in.unwrap_or(Tick::ZERO));
        let b = layout.x_of(seq.mark_out.map(|o| o + rate.frame_duration()).unwrap_or(seq.duration()));
        clip.rect_filled(Rect::from_min_max(pos2(a, label_y + 7.0), pos2(b, tick_base)), 3.0, t.accent.gamma_multiply(0.28));
    }
    // split points: a short bracket with a V or A tag (video above, audio below)
    let sp = seq.split;
    let ink = t.text;
    for (t, is_in, tag, low) in
        [(sp.video_in, true, "V", false), (sp.video_out, false, "V", false), (sp.audio_in, true, "A", true), (sp.audio_out, false, "A", true)]
    {
        let Some(t) = t else { continue };
        let x = layout.x_of(if is_in { t } else { t + rate.frame_duration() });
        let y0 = if low { tick_base - 7.0 } else { label_y + 7.0 };
        let col = ink;
        let dx = if is_in { 4.0 } else { -4.0 };
        clip.line_segment([pos2(x, y0), pos2(x, y0 + 7.0)], Stroke::new(1.5, col));
        clip.line_segment([pos2(x, y0), pos2(x + dx, y0)], Stroke::new(1.5, col));
        clip.text(pos2(x + 2.0 * dx, y0 + 3.5), Align2::CENTER_CENTER, tag, Tokens::ui(8.5), col);
        let kind = if low { "audio" } else { "video" };
        let side = if is_in { "In" } else { "Out" };
        app.auto.add(&format!("timeline.split.{kind}{side}"), Rect::from_center_size(pos2(x, y0 + 3.5), vec2(12.0, 9.0)), &format!("Split {tag} {side}"));
    }
    let f0 = rate.frame_at(layout.tick_at(ruler.min.x)).max(0);
    let f1 = rate.frame_at(layout.tick_at(ruler.max.x)) + 1;
    let precise = ui.rect_contains_pointer(ruler) || app.tl.drag.is_some();
    let mut f = (f0 / minor) * minor;
    while f <= f1 {
        let x = layout.x_of(rate.tick_of(f));
        let major = f % label_step == 0;
        // the fine ticks come with the pointer; at rest the labelled ones are enough
        if major || precise {
            let h = if major { 6.0 } else { 3.0 };
            clip.line_segment(
                [pos2(x, tick_base - h), pos2(x, tick_base)],
                Stroke::new(1.0, if major { t.tl_ruler_tick } else { t.tl_ruler_tick.gamma_multiply(0.45) }),
            );
        }
        if major {
            let label = format_time(rate.tick_of(f), rate, seq.settings.drop_frame, seq.settings.display, 48000);
            let whole_seconds = label_step % rate.timecode_base().max(1) == 0;
            clip.text(pos2(x + 2.0, label_y), Align2::LEFT_CENTER, ruler_label(&label, whole_seconds), Tokens::ui(11.0), t.tl_ruler_text);
        }
        f += minor;
    }
    // render bar
    // Per segment (engine `previews`): green = rendered preview, yellow = should play in real time,
    // red = needs rendering, nothing = plays natively.
    let rb = Rect::from_min_max(pos2(ruler.min.x, ruler.max.y - 2.0), ruler.max);
    let bar = app.session.previews.bar(&app.session.project, seq_id);
    for (i, span) in bar.iter().enumerate() {
        use toma_engine::previews::BarState;
        let (c, what) = match span.state {
            BarState::None => continue,
            BarState::Yellow => (t.render_yellow, tl!("Unrendered: should play back in real time")),
            BarState::Red => (t.render_red, tl!("Unrendered: render to play back in real time")),
            BarState::Green => (t.render_green, tl!("Rendered preview")),
        };
        let r = Rect::from_min_max(pos2(layout.x_of(span.start), rb.min.y), pos2(layout.x_of(span.end), rb.max.y)).intersect(ruler);
        if r.width() <= 0.0 {
            continue;
        }
        // Playback warnings show while the pointer is on the ruler; finished previews always.
        if matches!(span.state, BarState::Green) || ui.rect_contains_pointer(ruler) {
            clip.rect_filled(r, 0.0, c);
        }
        let hit = r.expand2(vec2(0.0, 2.0));
        app.auto.add(&format!("timeline.renderBar.{i}"), hit, what);
        if ui.rect_contains_pointer(hit) {
            egui::Tooltip::always_open(ui.ctx().clone(), ui.layer_id(), egui::Id::unique(("rb", i)), egui::PopupAnchor::Pointer).show(|ui| {
                ui.label(what);
            });
        }
    }
    // work area bar: between the markers row and the time labels, as dragged while a drag of it runs
    let shown = match app.tl.drag {
        Some(Drag::WorkArea { start, end, .. }) => Some(TimeRange::from_bounds(start, end)),
        _ => seq.work_area,
    };
    if let Some(area) = shown {
        let r = work_area_rect(layout, area);
        clip.rect_filled(r, 1.0, t.text_dim);
        for x in [r.min.x, r.max.x] {
            clip.rect_filled(Rect::from_center_size(pos2(x, r.center().y), vec2(3.0, r.height() + 2.0)), 1.0, t.text);
        }
        app.auto.add("timeline.workArea", r.intersect(ruler), "Work Area Bar");
        let fmt = |tick: Tick| format_time(tick, rate, seq.settings.drop_frame, seq.settings.display, 48000);
        if ui.rect_contains_pointer(r.expand2(vec2(EDGE_PX, 1.0)).intersect(ruler)) {
            egui::Tooltip::always_open(ui.ctx().clone(), ui.layer_id(), egui::Id::unique("work-area-tip"), egui::PopupAnchor::Pointer).show(|ui| {
                ui.label(tlf!("Start: {tc}", tc = fmt(area.start)));
                ui.label(tlf!("End: {tc}", tc = fmt(area.end())));
                ui.label(tlf!("Duration: {tc}", tc = fmt(area.duration)));
            });
        }
    }
    // markers: 8 × 12 pt pentagons in the marker colour, on the top row
    draw_markers(app, ui, &clip, layout, seq);
    app.auto.add("timeline.ruler", ruler, "time ruler");
}

/// The ruler's marker row: one pentagon per marker in its colour, its range band behind it and,
/// on hover, its name.
fn draw_markers(app: &mut TomaApp, ui: &egui::Ui, clip: &egui::Painter, layout: &Layout, seq: &Sequence) {
    let ruler = layout.ruler;
    let marker_y = ruler.min.y + 2.0;
    // Point flags stay whole; ranges split the same glyph across their endpoints.
    for m in &seq.markers {
        let x = layout.x_of(m.start);
        let c = m.custom_color.map_or_else(|| app.session.prefs.labels.rgb(m.color), |c| c.0);
        let c = Color32::from_rgb(c[0], c[1], c[2]);
        let glyph = |x| Rect::from_min_size(pos2(x - 4.0, marker_y), vec2(8.0, 12.0));
        if let Some(band) = marker_range_rect(layout, m).filter(|r| r.width() > 0.0) {
            clip.rect_filled(band, 0.0, c.gamma_multiply(0.6));
            app.auto.add(&format!("timeline.markerRange.{}", m.id.0), band, &m.name);
        }
        let end = marker_end_rect(layout, m);
        if let Some(end) = end {
            crate::widgets::marker_glyph(clip, glyph(x), 4.0, crate::widgets::MarkerPart::Left, c);
            crate::widgets::marker_glyph(clip, glyph(end.center().x), 4.0, crate::widgets::MarkerPart::Right, c);
            let visible = end.intersect(ruler);
            if visible.is_positive() {
                app.auto.add(&format!("timeline.markerEnd.{}", m.id.0), visible, &m.name);
            }
        } else {
            crate::widgets::marker_glyph(clip, glyph(x), 4.0, crate::widgets::MarkerPart::Whole, c);
        }
        let mr = marker_rect(layout, m.start);
        app.auto.add(&format!("timeline.marker.{}", m.id.0), mr, &m.name);
        if (ui.rect_contains_pointer(mr) || end.is_some_and(|r| ui.rect_contains_pointer(r))) && !m.name.is_empty() {
            egui::Tooltip::always_open(ui.ctx().clone(), ui.layer_id(), egui::Id::unique(("mk", m.id.0)), egui::PopupAnchor::Pointer).show(|ui| {
                ui.label(&m.name);
            });
        }
    }
}

/// The Timeline Display Settings popup from the ruler toolbar: thumbnails, waveforms, edit
/// markers and the track-height presets.
fn timeline_settings(app: &mut TomaApp, ui: &mut egui::Ui) {
    let c = ui.check(&mut app.ui.timeline.show_thumbnails, tl!("Show Video Thumbnails"));
    app.auto.add("timeline.settings.showThumbnails", c.rect, "Show Video Thumbnails");
    let on = app.ui.timeline.show_thumbnails;
    ui.indent("timeline.settings.thumbnails", |ui| {
        for (mode, label) in
            [(ThumbnailMode::Head, tl!("Head")), (ThumbnailMode::HeadAndTail, tl!("Head and Tail")), (ThumbnailMode::Continuous, tl!("Continuous"))]
        {
            let r = ui.add_enabled(on, crate::own::Radio::new(app.ui.timeline.thumbnail_mode == mode, label));
            app.auto.add(&format!("timeline.settings.thumbnails.{}", mode.name()), r.rect, label);
            if r.clicked() {
                app.ui.timeline.thumbnail_mode = mode;
            }
        }
    });
    ui.check(&mut app.ui.timeline.show_waveforms, tl!("Show Audio Waveform"));
    let c = ui.check(&mut app.ui.timeline.show_video_names, tl!("Show Video Names"));
    app.auto.add("timeline.settings.showVideoNames", c.rect, "Show Video Names");
    let c = ui.check(&mut app.ui.timeline.show_audio_names, tl!("Show Audio Names"));
    app.auto.add("timeline.settings.showAudioNames", c.rect, "Show Audio Names");
    let c = ui.check(&mut app.ui.timeline.show_master, tl!("Mix"));
    app.auto.add("timeline.settings.showMix", c.rect, "Mix");
    ui.separator();
    let mut te = app.session.state.show_through_edits;
    let c = ui.check(&mut te, tl!("Show Through Edits"));
    app.auto.add("timeline.settings.showThroughEdits", c.rect, "Show Through Edits");
    if c.changed() {
        let _ = app.session.execute("sequence.showThroughEdits", json!({"on": te}));
    }
    let mut df = app.session.state.show_duplicate_frame_markers;
    let c = ui.check(&mut df, tl!("Show Duplicate Frame Markers"));
    app.auto.add("timeline.settings.showDuplicateFrameMarkers", c.rect, "Show Duplicate Frame Markers");
    if c.changed() {
        let _ = app.session.execute("sequence.showDuplicateFrameMarkers", json!({"on": df}));
    }
    ui.separator();
    if ui.press(tl!("Expand All Tracks")).clicked() {
        app.ui.timeline.video_track_h = 64.0;
        app.ui.timeline.audio_track_h = 64.0;
        ui.close();
    }
    if ui.press(tl!("Minimize All Tracks")).clicked() {
        app.ui.timeline.video_track_h = 26.0;
        app.ui.timeline.audio_track_h = 26.0;
        ui.close();
    }
}

/// The toolbar's snap and marker buttons, and the ones that show only under the pointer. Returns the
/// x after the last.
fn toggle_buttons(app: &mut TomaApp, ui: &mut egui::Ui, at: egui::Pos2, near: bool) -> f32 {
    let t = app.tokens;
    let p = ui.painter().clone();
    let mut x = at.x;
    let toggles: [(Icon, &str, bool, bool, &str, bool); 6] = [
        (Icon::Magnet, "snap", app.session.state.snapping, true, tl!("Snap in Timeline (S)"), true),
        (Icon::Marker, "marker", false, false, tl!("Add Marker (M)"), true),
        (Icon::Nest, "nest", !app.session.state.sequences_as_clips, true, tl!("Insert and overwrite sequences as nests or individual clips"), false),
        (Icon::Link, "linked", app.session.state.linked_selection, true, tl!("Linked Selection"), false),
        (Icon::Captions, "captions", false, false, tl!("Caption track options"), false),
        (Icon::Wrench, "settings", false, false, tl!("Timeline Display Settings"), false),
    ];
    for (icon, key, on, toggle, tip, always) in toggles {
        let r = Rect::from_min_size(pos2(x, at.y), vec2(32.0, 32.0));
        let resp = ui.interact(r, egui::Id::unique(("tl-toggle", key)), Sense::click()).on_hover_text(tip);
        app.auto.add(&format!("timeline.toggle.{key}"), r, tip);
        if always || near {
            if toggle && on {
                p.circle_filled(r.center(), 16.0, t.pressed);
            } else if resp.hovered() {
                p.circle_filled(r.center(), 16.0, t.hover);
            }
            let ink = if toggle && on { t.accent } else { t.text_dim };
            icons::paint(&p, r.shrink(8.0), icon, ink);
        }
        if resp.clicked() {
            let _ = match key {
                "nest" => app.session.execute("sequence.nestSequences", json!({})),
                "snap" => app.session.execute("sequence.snap", json!({})),
                "linked" => app.session.execute("sequence.linkedSelection", json!({})),
                "marker" => app.session.execute("markers.add", json!({})),
                _ => Ok(Value::Null),
            };
        }
        if key == "settings" {
            // stays open while options are toggled: only a click outside it (or an action) closes it
            egui::Popup::menu(&resp).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| timeline_settings(app, ui));
        }
        x += 36.0;
    }
    x
}

fn zoom_rect(rect: Rect, y: f32) -> Rect {
    Rect::from_min_size(pos2(rect.max.x - 190.0, y + 6.0), vec2(176.0, 20.0))
}

/// The timeline's zoom: a minus, a capsule slider and a plus.
fn zoom_control(app: &mut TomaApp, ui: &mut egui::Ui, zoom: Rect, t: &Tokens) {
    let p = ui.painter().clone();
    let track = Rect::from_min_max(pos2(zoom.min.x + 24.0, zoom.center().y - 5.0), pos2(zoom.max.x - 24.0, zoom.center().y + 5.0));
    let (lo, hi) = (1.0_f64.ln(), 2400.0_f64.ln());
    let mut frac = ((app.ui.timeline.target_pps.max(1.0).ln() - lo) / (hi - lo)).clamp(0.0, 1.0) as f32;
    let resp = ui.interact(track.expand(5.0), egui::Id::unique("tl-zoom-slider"), Sense::click_and_drag());
    app.auto.add("timeline.zoomSlider", track, tl!("Zoom"));
    if (resp.dragged() || resp.clicked())
        && let Some(at) = resp.interact_pointer_pos()
    {
        frac = ((at.x - track.min.x) / track.width().max(1.0)).clamp(0.0, 1.0);
        app.ui.timeline.target_pps = (lo + (hi - lo) * frac as f64).exp();
    }
    p.rect_filled(track, 5.0, t.hover);
    let knob = track.min.x + 6.0 + (track.width() - 12.0) * frac;
    p.rect_filled(Rect::from_min_max(track.min, pos2(knob + 6.0, track.max.y)), 5.0, t.accent);
    p.circle(pos2(knob, track.center().y), 6.0, Color32::WHITE, Stroke::new(1.0, crate::widgets::KNOB_EDGE));
    for (sign, cx) in [(-1.0_f64, zoom.min.x + 8.0), (1.0, zoom.max.x - 8.0)] {
        let r = Rect::from_center_size(pos2(cx, zoom.center().y), vec2(18.0, 18.0));
        let resp = ui.interact(r, egui::Id::unique(("tl-zoom", sign > 0.0)), Sense::click());
        app.auto.add(if sign > 0.0 { "timeline.zoomIn" } else { "timeline.zoomOut" }, r, tl!("Zoom"));
        let ink = if resp.hovered() { t.text } else { t.text_dim };
        p.line_segment([r.center() - vec2(5.0, 0.0), r.center() + vec2(5.0, 0.0)], Stroke::new(1.5, ink));
        if sign > 0.0 {
            p.line_segment([r.center() - vec2(0.0, 5.0), r.center() + vec2(0.0, 5.0)], Stroke::new(1.5, ink));
        }
        if resp.clicked() {
            app.ui.timeline.target_pps = (app.ui.timeline.target_pps * if sign > 0.0 { 1.5 } else { 1.0 / 1.5 }).clamp(1.0, 24_000.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::ruler_label;

    #[test]
    fn ruler_labels_drop_the_hours_and_frames_every_label_repeats() {
        assert_eq!(ruler_label("00:00:05:00", true), "00:05");
        assert_eq!(ruler_label("01:02:05:00", true), "01:02:05");
        assert_eq!(ruler_label("00:00:05;12", false), "00:05;12");
        assert_eq!(ruler_label("128+04", true), "128+04");
        assert_eq!(ruler_label("", true), "");
    }
}

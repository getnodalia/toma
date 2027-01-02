use super::layout::Row;
use super::menus::{run_track_menu, track_column_menu, track_header_popup};
use super::{Align2, Color32, CursorIcon, Icon, Rect, Sense, Sequence, TRACK_HEADER_TINT, Tokens, TomaApp, TrackKind, Value, json, label_color, pos2, vec2};
use crate::own::Controls as _;
use crate::own::Drawn as _;
use crate::own::Spot;

/// A track-header button: the source patch, in the accent colour, or the track target, a quiet chip.
struct PatchButton<'a> {
    rect: Rect,
    clip: Rect,
    label: &'a str,
    active: bool,
    /// The source patch (absent when unpatched) rather than the track target.
    source: bool,
    id: egui::Id,
    tokens: &'a Tokens,
}

fn patch_button(ui: &mut egui::Ui, button: PatchButton<'_>) -> egui::Response {
    let PatchButton { rect: r, clip, label, active: on, source, id, tokens: t } = button;
    let resp = ui.interact(r.intersect(clip), id, Sense::click());
    let p = ui.painter().with_clip_rect(clip);
    // a chip in the middle of the row; the whole height of the row stays its target
    let chip = Rect::from_center_size(r.center(), vec2(r.width(), r.height().min(22.0)));
    let (fill, ink) = match (on, source) {
        (true, true) => (Some(t.track_target), Tokens::ink_on(t.track_target)),
        (true, false) => (Some(t.pressed), t.text),
        (false, _) => (resp.hovered().then_some(t.hover), t.text_dim),
    };
    if let Some(fill) = fill {
        p.rect_filled(chip, 6.0, fill);
    }
    if on || !source {
        p.text(chip.center(), Align2::CENTER_CENTER, label, Tokens::semibold(10.5), ink);
    }
    resp
}

/// Draw only the visible track headers, including colour label, targeting, lock and header controls clipped to each row.
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_headers(app: &mut TomaApp, ui: &mut egui::Ui, seq: &Sequence, rows: &[Row], rect: Rect, vclip: Rect, aclip: Rect, t: &Tokens) {
    let hw = app.ui.timeline.header_w;
    let tg = app.session.targeting();
    let mut actions: Vec<(String, Value)> = Vec::new();
    let mut vo_action = None;
    // a command picked in a track header's menu, run after the headers are drawn
    let mut header_menu: Option<(String, Value)> = None;
    // right-click on the empty part of the header column (above the top video track, below the last
    // audio track) offers the dialogs; each track's header, added after it, keeps its own menu
    let column = Rect::from_min_max(pos2(rect.min.x, vclip.min.y), pos2(rect.min.x + hw, aclip.max.y));
    let column_resp = ui.interact(column, egui::Id::unique("hdr-column-menu"), Sense::click());
    column_resp.context_menu(|ui| track_column_menu(app, ui, &mut header_menu));
    for r in rows {
        let Some(tr) = seq.track(r.track) else { continue };
        let clip_rect = if r.kind == TrackKind::Video { vclip } else { aclip };
        let hrect = Rect::from_min_max(pos2(rect.min.x, r.rect.min.y), pos2(rect.min.x + hw, r.rect.max.y));
        let visible = hrect.intersect(clip_rect);
        if visible.height() <= 0.0 {
            continue;
        }
        let p = ui.painter().with_clip_rect(visible);
        p.rect_filled(hrect, 0.0, t.tl_header_bg);
        let label = format!("{}{}", if r.kind == TrackKind::Video { "V" } else { "A" }, r.index + 1);
        // right-click anywhere on the header: add or delete tracks, here or through the dialogs of
        // Sequence ▸ Add Tracks… / Delete Tracks… (#1117). Added before the colour strip and the
        // buttons so they win where they overlap; a right-click on one still opens the menu, since it
        // takes only the click. Automation ids `timeline.track.<V1|A1…>.menu.<item>`.
        track_header_popup(app, ui, visible, &label, r.track, r.kind == TrackKind::Video, &mut header_menu);
        color_strip(app, ui, r, tr, hrect, visible, &p, t, &mut actions);
        let btn_rect = |x0: f32| Rect::from_min_max(pos2(hrect.min.x + x0, hrect.min.y + 1.0), pos2(hrect.min.x + x0 + 22.0, hrect.max.y - 2.0));
        // Patching, targeting, sync lock and recording show under the pointer, to keep a track's
        // header to its name, eye or mute, and lock.
        let near = ui.rect_contains_pointer(visible);
        let opacity = ui.opacity();
        ui.set_opacity(if near { opacity } else { 0.0 });
        if !near {
            p.text(pos2(hrect.min.x + 16.0, hrect.center().y), Align2::LEFT_CENTER, &label, Tokens::semibold(12.5), t.text);
        }
        // 1. source patch (absent when unpatched)
        let patched = if r.kind == TrackKind::Video { tg.video_dest == Some(r.track) } else { tg.audio_dest == Some(r.track) };
        let pr = btn_rect(8.0);
        app.auto.add(&format!("timeline.track.{label}.sourcePatch"), pr.intersect(visible), "Source patch");
        if patch_button(
            ui,
            PatchButton { rect: pr, clip: visible, label: &label, active: patched, source: true, id: egui::Id::unique(("patch", r.track.0)), tokens: t },
        )
        .clicked()
        {
            actions.push(("timeline.setTargeting".into(), json!({"track": r.track.0, "sourcePatch": !patched})));
        }
        ui.set_opacity(opacity);
        // 2. track lock
        // a header scrolled partly out of view cuts its icons, instead of squeezing them into what is
        // left of the row
        let mut row_ui = ui.new_child(egui::UiBuilder::new().max_rect(hrect).id_salt(("header", r.track.0)));
        row_ui.set_clip_rect(visible);
        let (lock_r, lresp) = lock_button(&mut row_ui, r, tr, hrect, near, t);
        app.auto.add(&format!("timeline.track.{label}.locked"), lock_r.intersect(visible), "Toggle Track Lock");
        if lresp.clicked() {
            actions.push(("timeline.setTrack".into(), json!({"track": r.track.0, "locked": !tr.locked})));
        }
        if tr.locked {
            // diagonal hatch over locked lanes is drawn by the lane painter; here a subtle tint
            p.rect_filled(Rect::from_min_max(pos2(hrect.max.x - 4.0, hrect.min.y), hrect.max), 0.0, t.pressed);
        }
        // 3. target
        ui.set_opacity(if near { opacity } else { 0.0 });
        let targeted = tg.targeted.contains(&r.track);
        let trr = btn_rect(31.0);
        app.auto.add(&format!("timeline.track.{label}.target"), trr.intersect(visible), "Toggle track targeting");
        if patch_button(
            ui,
            PatchButton { rect: trr, clip: visible, label: &label, active: targeted, source: false, id: egui::Id::unique(("target", r.track.0)), tokens: t },
        )
        .clicked()
        {
            actions.push(("timeline.setTargeting".into(), json!({"track": r.track.0, "targeted": !targeted})));
        }
        ui.set_opacity(opacity);
        row_ui.set_opacity(1.0);
        // 4. upper line icons
        header_line_buttons(app, &mut row_ui, seq, r, tr, visible, hrect, &label, t, &mut actions, &mut vo_action);
        // 5. name on the lower line (or inline when short)
        // (The name a track starts with only repeats its V1 / A1 label.)
        let plain = format!("{} {}", if r.kind == TrackKind::Video { "Video" } else { "Audio" }, r.index + 1);
        if hrect.height() >= 40.0 && tr.name != plain {
            p.text(pos2(hrect.min.x + 12.0, hrect.center().y + 17.0), Align2::LEFT_CENTER, &tr.name, Tokens::ui(11.0), t.text_dim);
        }
        // resize track height by dragging the header's bottom edge, or the outer edge of the top video
        // track or the last audio track, which also reaches into the empty space past it
        let header_column = Rect::from_min_max(pos2(hrect.min.x, clip_rect.min.y), pos2(hrect.max.x, clip_rect.max.y));
        let last_audio = r.kind == TrackKind::Audio && r.index + 1 == seq.audio_tracks.len();
        let bottom = Rect::from_min_max(pos2(hrect.min.x, hrect.max.y - 3.0), pos2(hrect.max.x, hrect.max.y + 2.0));
        let top = (r.kind == TrackKind::Video && r.index + 1 == seq.video_tracks.len())
            .then(|| ("resizeTop", Rect::from_min_max(pos2(hrect.min.x, hrect.min.y - 2.0), pos2(hrect.max.x, hrect.min.y + 3.0)).intersect(header_column)));
        for (name, edge) in std::iter::once(("resize", bottom.intersect(if last_audio { header_column } else { visible }))).chain(top) {
            if edge.height() <= 0.0 {
                continue;
            }
            app.auto.add(&format!("timeline.track.{label}.{name}"), edge, "Drag to change the track height");
            let eresp = ui.interact(edge, egui::Id::unique(("trackh", name, r.track.0)), Sense::drag());
            if eresp.hovered() || eresp.dragged() {
                ui.ctx().set_cursor_icon(CursorIcon::ResizeVertical);
            }
            if eresp.dragged() {
                let d = eresp.drag_delta().y * if r.kind == TrackKind::Video { -1.0 } else { 1.0 };
                let h = if r.kind == TrackKind::Video { &mut app.ui.timeline.video_track_h } else { &mut app.ui.timeline.audio_track_h };
                *h = (*h + d).clamp(22.0, 220.0);
            }
        }
        let resp = ui.interact(
            Rect::from_min_max(pos2(hrect.min.x, hrect.center().y + 10.0), hrect.max).intersect(visible),
            egui::Id::unique(("hdr", r.track.0)),
            Sense::click(),
        );
        if resp.double_clicked() {
            let h = if r.kind == TrackKind::Video { &mut app.ui.timeline.video_track_h } else { &mut app.ui.timeline.audio_track_h };
            *h = if *h < 50.0 { 64.0 } else { 30.0 };
        }
    }
    // column separator
    for (cmd, params) in actions {
        if let Err(e) = app.session.execute(&cmd, params) {
            app.ui.status = e.to_string();
        }
    }
    run_track_menu(app, ui, header_menu);
    if let Some(a) = vo_action {
        crate::panels::voiceover::run(app, &ui.ctx().clone(), a);
    }
}

/// A track's lock. An open lock says nothing: it shows under the pointer only.
fn lock_button(ui: &mut egui::Ui, r: &Row, tr: &toma_project::Track, hrect: Rect, near: bool, t: &Tokens) -> (Rect, egui::Response) {
    let x = if r.kind == TrackKind::Video { 116.0 } else { 101.0 };
    let rect = Rect::from_center_size(pos2(hrect.min.x + x, hrect.center().y), vec2(18.0, 18.0));
    ui.set_opacity(if near || tr.locked { 1.0 } else { 0.0 });
    let icon = if tr.locked { Icon::Lock } else { Icon::Unlock };
    let ink = if tr.locked { t.icon_active } else { t.text_dim };
    let resp = Spot::new(rect, egui::Id::unique(("locked", r.track.0)), tl!("Lock Track")).quiet().on(tr.locked).small_icon(ui, icon, ink, t);
    ui.set_opacity(1.0);
    (rect, resp)
}

/// The rest of a track header's line: sync-lock, then output enable for a video track, or mute,
/// solo, voiceover and automation for an audio track.
#[allow(clippy::too_many_arguments)]
fn header_line_buttons(
    app: &mut TomaApp,
    ui: &mut egui::Ui,
    seq: &Sequence,
    r: &Row,
    tr: &toma_project::Track,
    visible: Rect,
    hrect: Rect,
    label: &str,
    t: &Tokens,
    actions: &mut Vec<(String, Value)>,
    vo_action: &mut Option<crate::panels::voiceover::Action>,
) {
    // one line, centred on the row at every height
    let upper_y = hrect.center().y;
    let small = |x: f32, y: f32| Rect::from_center_size(pos2(hrect.min.x + x, y), vec2(18.0, 18.0));
    let near = ui.rect_contains_pointer(visible);
    let opacity = ui.opacity();
    let sr = small(62.0, upper_y);
    ui.set_opacity(if near || !tr.sync_lock { opacity } else { 0.0 });
    let sresp = Spot::new(sr, egui::Id::unique(("syncLock", r.track.0)), tl!("Sync Lock")).quiet().on(tr.sync_lock).small_icon(
        ui,
        Icon::SyncLock,
        if tr.sync_lock { t.text_dim } else { t.text_faint },
        t,
    );
    app.auto.add(&format!("timeline.track.{label}.syncLock"), sr, "Toggle Sync Lock");
    if sresp.clicked() {
        actions.push(("timeline.setTrack".into(), json!({"track": r.track.0, "syncLock": !tr.sync_lock})));
    }
    ui.set_opacity(opacity);
    if r.kind == TrackKind::Video {
        let er = small(135.0, upper_y);
        let eresp = Spot::new(er, egui::Id::unique(("enabled", r.track.0)), tl!("Show Track")).quiet().on(tr.enabled).small_icon(
            ui,
            if tr.enabled { Icon::Eye } else { Icon::EyeOff },
            t.text_dim,
            t,
        );
        app.auto.add(&format!("timeline.track.{label}.enabled"), er, "Toggle Track Output");
        if eresp.clicked() {
            actions.push(("timeline.setTrack".into(), json!({"track": r.track.0, "enabled": !tr.enabled})));
        }
    } else {
        let mr = Rect::from_center_size(pos2(hrect.min.x + 118.0, upper_y), vec2(14.0, 14.0));
        let mresp = Spot::new(mr.expand(1.0), egui::Id::unique(("mute", r.track.0)), tl!("Mute")).quiet().within(visible).on(tr.muted).letter(
            ui,
            "M",
            Color32::from_rgb(0x2d, 0x9d, 0x78),
            t,
        );
        app.auto.add(&format!("timeline.track.{label}.muted"), mr, "Mute Track");
        if mresp.clicked() {
            actions.push(("timeline.setTrack".into(), json!({"track": r.track.0, "muted": !tr.muted})));
        }
        let s2 = Rect::from_center_size(pos2(hrect.min.x + 135.0, upper_y), vec2(14.0, 14.0));
        let so = Spot::new(s2.expand(1.0), egui::Id::unique(("solo", r.track.0)), tl!("Solo")).quiet().within(visible).on(tr.solo).letter(
            ui,
            "S",
            Color32::from_rgb(0xf0, 0xf0, 0x4f),
            t,
        );
        app.auto.add(&format!("timeline.track.{label}.solo"), s2, "Solo Track");
        if so.clicked() {
            actions.push(("timeline.setTrack".into(), json!({"track": r.track.0, "solo": !tr.solo})));
        }
        ui.set_opacity(if near { opacity } else { 0.0 });
        let vr = small(75.0, upper_y);
        if let Some(a) = crate::panels::voiceover::header_button(app, ui, r.track, vr, visible, label, t) {
            *vo_action = Some(a);
        }
        let kr = small(88.0, upper_y);
        crate::panels::timeline_automation::header_button(app, ui, seq, r, kr, visible, label, t);
        ui.set_opacity(opacity);
    }
}

#[allow(clippy::too_many_arguments)]
fn color_strip(
    app: &mut TomaApp,
    ui: &mut egui::Ui,
    r: &Row,
    tr: &toma_project::Track,
    hrect: Rect,
    visible: Rect,
    p: &egui::Painter,
    t: &Tokens,
    actions: &mut Vec<(String, Value)>,
) {
    // 0. colour label (#1186): a tint over the header, and the strip at its left edge, which
    // opens the colour menu
    let strip = Rect::from_min_max(hrect.min, pos2(hrect.min.x + 8.0, hrect.max.y));
    if let Some(l) = tr.label {
        let c = label_color(app, l);
        p.rect_filled(hrect, 0.0, c.gamma_multiply(TRACK_HEADER_TINT));
        p.rect_filled(Rect::from_min_max(strip.min, pos2(strip.min.x + 5.0, strip.max.y)), 0.0, c);
    }
    let cresp = ui.interact(strip.intersect(visible), egui::Id::unique(("trackColor", r.track.0)), Sense::click()).on_hover_text(tl!("Track Color"));
    app.auto.add(
        &format!("timeline.track.{}{}.color", if r.kind == TrackKind::Video { "V" } else { "A" }, r.index + 1),
        strip.intersect(visible),
        "Track Color",
    );
    if cresp.hovered() && tr.label.is_none() {
        p.rect_filled(Rect::from_min_max(strip.min, pos2(strip.min.x + 5.0, strip.max.y)), 0.0, t.hover);
    }
    egui::Popup::menu(&cresp).show(|ui| {
        let prefix = format!("timeline.track.{}{}.color", if r.kind == TrackKind::Video { "V" } else { "A" }, r.index + 1);
        let none = ui.choice(tr.label.is_none(), tl!("None"));
        app.auto.add(&format!("{prefix}.None"), none.rect, "None");
        if none.clicked() {
            actions.push(("timeline.setTrack".into(), json!({"track": r.track.0, "label": ""})));
            ui.close();
        }
        // the user's label names and colours, as in Edit ▸ Label
        let labels = app.session.prefs.labels.clone();
        for l in toma_project::Label::ALL {
            if crate::menus::label_choice(ui, &mut app.auto, &labels, l, &prefix).clicked() {
                actions.push(("timeline.setTrack".into(), json!({"track": r.track.0, "label": l.name()})));
                ui.close();
            }
        }
    });
}

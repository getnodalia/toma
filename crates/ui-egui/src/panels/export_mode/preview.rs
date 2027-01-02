use super::settings::{DragOptions, combo, drag};
use super::{
    Align2, CUSTOM, Color32, ExportUi, FrameKey, Rect, Reg, Scaling, Sense, Target, Tick, Tokens, TomaApp, active_export_job, export_params, format_bytes,
    is_export_busy, json, output_path, pos2, vec2,
};

// ---------------------------------------------------------------------------------------------
// right: preview, range, summary, buttons
// ---------------------------------------------------------------------------------------------

pub(crate) const RANGES: [(&str, &str); 4] = [("entire", "Entire Source"), ("inOut", "Source In/Out"), ("workArea", "Work Area"), ("custom", "Custom")];

pub(super) fn preview_column(app: &mut TomaApp, ui: &mut egui::Ui, rect: Rect, seq_id: toma_engine::project::ItemId) {
    let t = app.tokens;
    let mut reg = Reg::default();
    let Some(q) = app.session.active_sequence().cloned() else { return };
    let rate = q.settings.frame_rate;
    let pv_area = Rect::from_min_size(rect.min + vec2(14.0, 14.0), vec2(rect.width() - 28.0, (rect.height() * 0.42).max(160.0)));
    output_picture(app, ui, pv_area, seq_id);
    let busy = is_export_busy(app);
    // range + scaling
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(Rect::from_min_max(pos2(rect.min.x + 14.0, pv_area.max.y + 8.0), pos2(rect.max.x - 14.0, rect.max.y - 50.0)))
            .id_salt("export-right"),
    );
    let ex = &mut app.ui.export;
    child.add_enabled_ui(!busy, |child| {
        range_controls(child, &mut reg, &t, ex, &q);
        if ex.settings.has_video() {
            child.horizontal(|ui| {
                ui.label(egui::RichText::new(tl!("Scaling")).color(t.text_dim));
                let o = [
                    (Scaling::ScaleToFit, tl!("Scale To Fit")),
                    (Scaling::ScaleToFill, tl!("Scale To Fill")),
                    (Scaling::StretchToFill, tl!("Stretch To Fill")),
                ];
                let cur = o.iter().find(|(x, _)| *x == ex.settings.scaling).map_or(o[0].1, |x| x.1);
                let labels: Vec<(String, bool)> = o.iter().map(|(_, l)| (l.to_string(), true)).collect();
                if let Some(i) = combo(ui, &mut reg, "export.scaling", cur, &labels, 140.0) {
                    ex.settings.scaling = o[i].0;
                }
            });
        }
    });
    // summary
    let range = range_ticks(ex, &q);
    let sum = ex.settings.summary(q.settings.width, q.settings.height, rate, q.settings.sample_rate, range.1 - range.0);
    child.add_space(8.0);
    let resp = egui::Frame::NONE
        .fill(t.field_bg)
        .corner_radius(4.0)
        .inner_margin(egui::Margin::same(10))
        .show(&mut child, |ui| {
            ui.set_width(ui.available_width());
            ui.label(egui::RichText::new(tl!("Summary")).strong());
            egui::Grid::new("export-summary-grid").num_columns(2).spacing(vec2(10.0, 3.0)).show(ui, |ui| {
                let line = |ui: &mut egui::Ui, k: &str, v: &str| {
                    ui.label(egui::RichText::new(crate::i18n::t(k)).color(t.text_dim).size(11.5));
                    ui.add(egui::Label::new(egui::RichText::new(v).size(11.5)).wrap_mode(egui::TextWrapMode::Wrap).halign(egui::Align::Min));
                    ui.end_row();
                };
                line(ui, "Output", &output_path(ex));
                line(ui, "", &sum.format);
                line(ui, "", &sum.video);
                line(ui, "", &sum.audio);
                line(
                    ui,
                    "Source",
                    &tlf!(
                        "Sequence, {w}x{h}, {fps} fps, {rate} Hz",
                        w = q.settings.width,
                        h = q.settings.height,
                        fps = crate::widgets::regional(ui.ctx(), &rate.label()),
                        rate = q.settings.sample_rate
                    ),
                );
                line(
                    ui,
                    "Range",
                    &format!(
                        "{} ({} s)",
                        crate::i18n::t(RANGES.iter().find(|(k, _)| *k == ex.range).map(|x| x.1).unwrap_or("")),
                        crate::widgets::number(ui.ctx(), (range.1 - range.0).seconds(), 2)
                    ),
                );
            });
        })
        .response;
    reg.add("export.summary", resp.rect, sum.video.clone());
    child.add_space(4.0);
    let est = child.label(egui::RichText::new(tlf!("Estimated file size: {size}", size = format_bytes(sum.estimated_bytes))).color(t.text_dim));
    reg.add("export.estimate", est.rect, sum.estimated_size.clone());
    // buttons
    let go = Rect::from_min_size(pos2(rect.max.x - 120.0, rect.max.y - 44.0), vec2(104.0, 30.0));
    let queue = Rect::from_min_size(pos2(go.min.x - 132.0, go.min.y), vec2(122.0, 30.0));
    let send = action_button(app, ui, &mut reg, Action::Queue, queue);
    let export = action_button(app, ui, &mut reg, Action::Export, go);
    reg.flush(app);
    press(app, export, send);
}

/// The Range combo (with its Custom bounds), what it comes to in frames, and its warning.
pub(super) fn range_controls(ui: &mut egui::Ui, reg: &mut Reg, t: &Tokens, ex: &mut ExportUi, q: &toma_engine::project::Sequence) {
    let rate = q.settings.frame_rate;
    let has_work_area = q.work_area.is_some();
    let row = vec2(ui.available_width(), 28.0);
    ui.allocate_ui_with_layout(row, egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.label(egui::RichText::new(tl!("Range")).font(Tokens::ui(12.5)).color(t.text_dim));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let cur = RANGES.iter().find(|(k, _)| *k == ex.range).map(|x| x.1).unwrap_or("Entire Source");
            let labels: Vec<(String, bool)> = RANGES.iter().map(|(k, l)| (l.to_string(), *k != "workArea" || has_work_area)).collect();
            if let Some(i) = combo(ui, reg, "export.range", cur, &labels, 140.0) {
                ex.range = RANGES[i].0.into();
            }
        });
    });
    ui.horizontal_wrapped(|ui| {
        if ex.range == "custom" {
            drag(ui, reg, "export.range.start", &mut ex.custom_start, DragOptions { range: 0.0..=86_400.0, speed: 0.04, suffix: " s", decimals: 2 });
            drag(ui, reg, "export.range.end", &mut ex.custom_end, DragOptions { range: 0.0..=86_400.0, speed: 0.04, suffix: " s", decimals: 2 });
        }
    });
    {
        let (start, end) = range_ticks(ex, q);
        let span = toma_time::TimeRange::from_bounds(start, end);
        let frames = rate.frame_at(end - Tick(1)).saturating_add(1).saturating_sub(rate.frame_at(start)).max(0);
        let seconds = crate::widgets::number(ui.ctx(), span.duration.seconds(), 3);
        let label = if frames == 1 {
            tlf!("1 frame ({seconds} s)", seconds = seconds)
        } else {
            tlf!("{frames} frames ({seconds} s)", frames = frames, seconds = seconds)
        };
        let r = super::simple::summary_row(ui, t, tl!("Duration"), &label);
        reg.add("export.range.duration", r, label);
    }
    let (start, end) = range_ticks(ex, q);
    if ex.range == "inOut" && toma_engine::export_tools::single_frame_in_out(q, toma_time::TimeRange::from_bounds(start, end)) {
        let warning = tl!("Source In/Out is only 1 frame. Choose Entire Source to export the whole sequence.");
        let resp = ui.add(egui::Label::new(egui::RichText::new(warning).color(t.danger)).wrap());
        reg.add("export.range.warning", resp.rect, warning);
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Action {
    Export,
    Queue,
}

/// One of the two action buttons: Export (which turns into Cancel while exporting) or Send to
/// Queue. Returns whether it was pressed while it could be.
pub(super) fn action_button(app: &mut TomaApp, ui: &mut egui::Ui, reg: &mut Reg, action: Action, rect: Rect) -> bool {
    let t = app.tokens;
    let busy = is_export_busy(app);
    let queue_active = app.session.export_queue.is_active();
    let exporting = active_export_job(app).is_some();
    let (salt, id, label, enabled) = match action {
        Action::Queue => ("export-queue-send", "export.sendToQueue", tl!("Send to Queue"), !busy),
        Action::Export if queue_active => ("export-go", "export.button", tl!("Exporting"), false),
        Action::Export if exporting => ("export-go", "export.button", tl!("Cancel"), true),
        Action::Export => ("export-go", "export.button", tl!("Export"), true),
    };
    let resp = ui.interact(rect, egui::Id::unique(salt), if enabled { Sense::click() } else { Sense::hover() });
    let fill = match action {
        Action::Queue if resp.hovered() && enabled => t.pressed,
        Action::Queue => t.hover,
        Action::Export if !enabled => t.field_bg,
        Action::Export if exporting => t.danger,
        Action::Export if resp.hovered() => t.accent_hover,
        Action::Export => t.accent,
    };
    let ink = match action {
        _ if !enabled => t.text_faint,
        Action::Queue => t.text,
        Action::Export => Tokens::ink_on(fill),
    };
    ui.painter().rect_filled(rect, rect.height() / 2.0, fill);
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, label, Tokens::semibold(13.0), ink);
    reg.add(id, rect, label);
    resp.clicked() && enabled
}

/// Run whichever of the two buttons was pressed.
pub(super) fn press(app: &mut TomaApp, export: bool, send: bool) {
    if export {
        if let Some(job) = active_export_job(app) {
            job.progress.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        } else {
            match app.session.execute("file.exportMedia", export_params(app)) {
                Ok(v) => app.ui.status = tlf!("Exporting {path}", path = v["path"].as_str().unwrap_or("")),
                Err(e) => app.ui.status = e.to_string(),
            }
        }
    }
    if send {
        let mut p = export_params(app);
        if app.ui.export.preset != CUSTOM {
            // the queue shows which preset an item came from
            p["preset"] = json!(app.ui.export.preset);
        }
        match app.session.execute("export.queue.add", p) {
            Ok(_) => app.ui.status = tl!("Added to the export queue").into(),
            Err(e) => app.ui.status = e.to_string(),
        }
    }
}

/// The picture as it will come out: the output's shape, scaled into it as the settings say.
pub(super) fn output_picture(app: &mut TomaApp, ui: &mut egui::Ui, area: Rect, seq_id: toma_engine::project::ItemId) {
    let t = app.tokens;
    let Some(q) = app.session.active_sequence().cloned() else { return };
    let rate = q.settings.frame_rate;
    // preview (aspect of the output frame)
    let r = app.ui.export.settings.resolve(q.settings.width, q.settings.height, rate, q.settings.sample_rate);
    let pic = crate::panels::monitor::fit(area, r.width as f32, r.height as f32);
    ui.painter().rect_filled(pic, 0.0, Color32::BLACK);
    if app.ui.export.settings.has_video() {
        let frame = rate.frame_at(app.session.playhead());
        let key = FrameKey { target: Target::Sequence(seq_id), frame, size: 500, revision: app.session.revision, draft: false };
        let project = app.session.project.clone();
        app.frames.request(key, rate.tick_of(frame), 0.5, &project, 0);
        if let Some(img) = app.frames.get(&key) {
            let ctx = ui.ctx().clone();
            let tex = app.texture_for(&ctx, "export-preview", key, &img);
            let inner = match app.ui.export.settings.scaling {
                Scaling::StretchToFill => pic,
                Scaling::ScaleToFit => crate::panels::monitor::fit(pic, q.settings.width as f32, q.settings.height as f32),
                Scaling::ScaleToFill => {
                    let s = (pic.width() / q.settings.width as f32).max(pic.height() / q.settings.height as f32);
                    Rect::from_center_size(pic.center(), vec2(q.settings.width as f32 * s, q.settings.height as f32 * s))
                }
            };
            ui.painter().with_clip_rect(pic).image(tex, inner, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
    } else {
        ui.painter().text(pic.center(), Align2::CENTER_CENTER, tl!("Audio only"), Tokens::ui(13.0), t.text_dim);
    }
    app.auto.add("export.preview", pic, "Preview");
}

/// The export range in sequence ticks (for the summary).
pub(super) fn range_ticks(ex: &ExportUi, q: &toma_engine::project::Sequence) -> (Tick, Tick) {
    let fd = q.settings.frame_rate.frame_duration();
    let end = q.duration().max(fd);
    match ex.range.as_str() {
        "inOut" => {
            let a = q.mark_in.unwrap_or(Tick::ZERO);
            (a, q.mark_out.map(|o| o + fd).unwrap_or(end).max(a + fd))
        }
        "workArea" => q.work_area.map(|w| (w.start, w.end())).unwrap_or((Tick::ZERO, end)),
        "custom" => (Tick::from_seconds_f64(ex.custom_start.max(0.0)), Tick::from_seconds_f64(ex.custom_end.max(ex.custom_start + 0.001))),
        _ => (Tick::ZERO, end),
    }
}

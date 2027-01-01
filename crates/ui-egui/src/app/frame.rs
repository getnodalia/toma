use super::{Tick, Tokens, TomaApp, crash, header, i18n, panels, state, updates_ui, widgets};
use crate::own::Controls as _;

impl TomaApp {
    // ---------------------------------------------------------------- frame

    /// Settings ▸ Media ▸ Automatically refresh growing files: every *Refresh growing files every*
    /// seconds, and as soon as the window comes back to the front (after a render in another app),
    /// stamp the project's media files on a worker thread and read the changed ones again
    /// ([`toma_engine::media_watch`]).
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn tick_media_refresh(&mut self, ctx: &egui::Context, now: f64) {
        if let Some(r) = self.session.poll_media_scan() {
            match r {
                Ok(r) => {
                    if let Some(n) = r["refreshed"].as_array().map(Vec::len).filter(|n| *n > 0) {
                        self.status(tlf!("Refreshed {n} media item(s) changed on disk", n));
                    }
                }
                Err(e) => self.status(e.to_string()),
            }
        }
        let media = &self.session.prefs.media;
        let (on, every) = (media.refresh_growing_files, f64::from(media.growing_refresh_seconds.max(1)));
        let (last_key, focus_key) = (egui::Id::unique("mediaWatch.lastScan"), egui::Id::unique("mediaWatch.focused"));
        let focused = self.native_window_focused.unwrap_or(false);
        let was_focused: bool = ctx.data(|d| d.get_temp(focus_key)).unwrap_or(focused);
        ctx.data_mut(|d| d.insert_temp(focus_key, focused));
        if !on || !toma_engine::media_watch::has_media_files(&self.session.project) {
            return;
        }
        let last: f64 = ctx.data(|d| d.get_temp(last_key)).unwrap_or(f64::NEG_INFINITY);
        if now - last >= every || (focused && !was_focused) {
            ctx.data_mut(|d| d.insert_temp(last_key, now));
            self.session.start_media_scan();
        }
        let wait = if self.session.media_scan.is_some() { 0.1 } else { (every - (now - last)).clamp(0.1, every) };
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(wait));
    }

    /// Home shows while no project has been chosen, so whatever opens one while it is up (New project,
    /// Open project…, a menu, the file manager, a recovery) goes to Edit.
    fn leave_home_for_a_new_project(&mut self) {
        if self.ui.mode != state::Mode::Import {
            self.home_epoch = None;
            return;
        }
        let epoch = self.session.document_epoch;
        if self.home_epoch.is_some_and(|shown| shown != epoch) {
            self.ui.mode = state::Mode::Edit;
            self.home_epoch = None;
        } else {
            self.home_epoch = Some(epoch);
        }
    }

    /// Top-level UI pass: set the language, honor the injected panic test hook, lay out header, body and status bar, and dispatch the active mode.
    pub(super) fn frame(&mut self, ui: &mut egui::Ui) {
        i18n::set_current(self.ui.language);
        crate::own::dress(ui.ctx(), &self.tokens);
        if std::mem::take(&mut self.panic_next_frame) {
            crash::injected_fault("injected UI fault");
        }
        let ctx = ui.ctx().clone();
        // Text to Speech panel selection and its repaint cadence are presentation state; they do
        // not poll a background queue.
        panels::tts::follow_selection(self);
        if self.ui.tts.pending.is_some() || self.ui.tts.download_job.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        let t = self.tokens;
        let full = ui.max_rect();
        ui.painter().rect_filled(full, 0.0, t.app_bg);
        if self.ui.fullscreen_program {
            ui.painter().rect_filled(full, 0.0, egui::Color32::BLACK);
            panels::monitor::show(self, ui, full, panels::monitor::Which::Program);
            ui.ctx().set_cursor_icon(egui::CursorIcon::None);
            return;
        }
        let header_h = if self.ui.show_header { header::HEIGHT } else { 0.0 };
        let header = egui::Rect::from_min_size(full.min, egui::vec2(full.width(), header_h));
        if self.ui.show_header {
            header::show(self, ui, header);
        }
        let status_h = if self.ui.show_status_bar { 26.0 } else { 0.0 };
        // Nodalia: the modes sit in the window colour as islands, a gap from every edge.
        let gap = crate::theme::ISLAND_GAP;
        let top = if self.ui.show_header { header.max.y } else { full.min.y + gap };
        let bottom = full.max.y - if self.ui.show_status_bar { status_h } else { gap };
        let body = egui::Rect::from_min_max(egui::pos2(full.min.x + gap, top), egui::pos2(full.max.x - gap, bottom));
        self.leave_home_for_a_new_project();
        #[cfg(not(target_arch = "wasm32"))]
        let body = self.assistant_panel(ui, body);
        match self.ui.mode {
            state::Mode::Edit => self.dock_area(ui, body),
            state::Mode::Import => panels::import_mode::show(self, ui, body),
            state::Mode::Export => panels::export_mode::show(self, ui, body),
        }
        // the Timeline has had its chance to place a file drop this frame; anything left stays a bin import
        self.pending_timeline_drop = None;
        if self.custom_titlebar {
            crate::titlebar::resize_zones(ui);
        }
        panels::dialogs::show(self, &ctx);
        panels::file_dialogs::show_overwrite(self, &ctx);
        updates_ui::show(self, &ctx);
        // Without its bar, a message or a running job still shows, in a pill.
        let toast = !self.ui.show_status_bar && (!self.ui.status.is_empty() || self.control_notice.is_some() || self.running_job().is_some());
        if !self.ui.show_status_bar && !toast {
            return;
        }
        self.age_status(ui.ctx());
        if toast {
            return self.status_pill(ui, full, header);
        }
        let sb = egui::Rect::from_min_max(egui::pos2(full.min.x, full.max.y - status_h), full.max);
        ui.painter().rect_filled(sb, 0.0, t.app_bg);
        let hint = if self.ui.status.is_empty() { self.hint_text() } else { crate::i18n::said(&self.ui.status) };
        // the bar goes under the text and the job's controls, so they get their own clicks
        if ui.interact(sb, egui::Id::unique("status-bar"), egui::Sense::click()).clicked() {
            self.ui.status.clear();
        }
        let right = self.job_status(ui, sb, &t).unwrap_or_else(|| self.sequence_status(ui, sb, &t));
        let text = egui::Rect::from_min_max(egui::pos2(sb.min.x + 14.0, sb.min.y), egui::pos2((right - 10.0).max(sb.min.x + 14.0), sb.max.y));
        self.status_text(ui, text, &hint, t.text_dim);
    }

    /// The message or the running job over the middle of the top, as wide as what it says: under
    /// the header, where only the titles of the panels are, or on it while a dialog is open, over
    /// the dialog's own title row. It never covers the playback controls or a dialog's buttons.
    fn status_pill(&mut self, ui: &mut egui::Ui, full: egui::Rect, header: egui::Rect) {
        const HEIGHT: f32 = 30.0;
        let t = self.tokens;
        let said = crate::i18n::said(&self.ui.status);
        let width = |said: &str| ui.painter().layout_no_wrap(said.to_owned(), Tokens::ui(12.0), t.text).size().x;
        let words = if said.is_empty() { 0.0 } else { width(&said).ceil() + 2.0 };
        // a job's bar, its button and its text, which keeps the room of its longest
        let job = self.running_job().map_or(0.0, |_| 152.0 + self.job_text.as_ref().map_or(150.0, |j| j.width));
        let between = if words > 0.0 && job > 0.0 { 14.0 } else { 0.0 };
        let w = (28.0 + words + between + job).min(640.0).min(full.width() - 32.0);
        let middle = if crate::own::dialog_open(ui.ctx()) { full.min.y + 22.0 } else { header.max.y + 17.0 };
        let sb = egui::Rect::from_center_size(egui::pos2(full.center().x, middle), egui::vec2(w, HEIGHT));
        let layer = egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("status-toast"));
        let mut floating = ui.new_child(egui::UiBuilder::new().max_rect(sb).layer_id(layer));
        let ui = &mut floating;
        ui.painter().rect_filled(sb, HEIGHT / 2.0, t.pill_active_bg);
        if ui.interact(sb, egui::Id::unique("status-bar"), egui::Sense::click()).clicked() {
            self.ui.status.clear();
        }
        let right = self.job_status(ui, sb.shrink2(egui::vec2(6.0, 0.0)), &t).map_or(sb.max.x - 12.0, |x| x - 10.0);
        if !said.is_empty() {
            let text = egui::Rect::from_min_max(egui::pos2(sb.min.x + 14.0, sb.min.y), egui::pos2(right.max(sb.min.x + 14.0), sb.max.y));
            self.status_text(ui, text, &said, t.text);
        }
    }

    /// The status as a label, not painted text, so a path or an error can be selected and copied
    /// (#2295); too long a message ends in "…" and shows in full on hover.
    fn status_text(&mut self, ui: &mut egui::Ui, rect: egui::Rect, said: &str, ink: egui::Color32) {
        let mut row = ui.new_child(egui::UiBuilder::new().max_rect(rect).id_salt("status-text").layout(egui::Layout::left_to_right(egui::Align::Center)));
        let shown = row.add(egui::Label::new(egui::RichText::new(said).font(Tokens::ui(12.0)).color(ink)).selectable(true).truncate());
        self.auto.add("status.text", shown.rect, said);
    }

    /// Lets a message go after a while, and brings back the notice that has to stay.
    fn age_status(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        if self.ui.status != self.status_seen.0 {
            self.status_seen = (self.ui.status.clone(), now);
        } else if !self.ui.status.is_empty() {
            if now - self.status_seen.1 > 8.0 {
                self.ui.status.clear();
            } else {
                ctx.request_repaint_after(std::time::Duration::from_secs(1));
            }
        }
        // The control server's startup notice (#3436): a session that asked for `--control` must
        // be able to see that it is not serving, whenever it looks. Any real status replaces it;
        // it comes back once that clears. Each cause translates as a whole sentence, so the
        // status bar reads in the interface language throughout.
        if self.ui.status.is_empty()
            && let Some(notice) = &self.control_notice
        {
            match notice {
                crate::ControlNotice::Token => {
                    self.ui.status =
                        tl!("The control server is disabled: TOMA_CONTROL_TOKEN must contain 64 random hex characters (see docs/control-protocol.md)").into()
                }
            }
        }
    }

    /// The running job (export / render previews), if any; plays the rendered range when a preview
    /// render completes. Runs every frame, with or without the status bar.
    pub(super) fn poll_jobs(&mut self, ctx: &egui::Context) -> Option<toma_engine::Job> {
        use std::sync::atomic::Ordering;
        let running = self.session.jobs.iter().rev().find(|j| !j.progress.finished.load(Ordering::Relaxed)).cloned();
        // Play after rendering previews.
        if let Some((id, from)) = self.watched_render
            && let Some(j) = self.session.jobs.iter().find(|j| j.id == id)
            && j.progress.finished.load(Ordering::Relaxed)
        {
            self.watched_render = None;
            let ok = j.progress.error.lock().map(|e| e.is_none()).unwrap_or(false);
            if ok && self.ui.play_after_render && !self.playback.playing {
                self.session.set_playhead(from);
                self.play(1.0);
            }
        }
        let job = running?;
        if job.label.starts_with("Rendering ") && !job.label.contains("audio") && self.watched_render.is_none_or(|w| w.0 != job.id) {
            let from = self.session.active_sequence().and_then(|q| q.mark_in).unwrap_or(Tick::ZERO);
            self.watched_render = Some((job.id, from));
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(150));
        Some(job)
    }

    /// The running job for drawing only; polling/play-after-render stays in logic.
    fn running_job(&self) -> Option<toma_engine::Job> {
        use std::sync::atomic::Ordering;
        self.session.jobs.iter().rev().find(|j| !j.progress.finished.load(Ordering::Relaxed)).cloned()
    }

    /// Right side of the status bar: the running job (export / render previews) with a progress
    /// bar and a cancel button. Returns where it starts, if a job is running.
    fn job_status(&mut self, ui: &mut egui::Ui, sb: egui::Rect, t: &Tokens) -> Option<f32> {
        use std::sync::atomic::Ordering;
        let job = self.running_job()?;
        let f = job.progress.fraction().clamp(0.0, 1.0);
        // asked every frame though shown once a second: each call is also a reading of the job's speed
        let eta = job.progress.eta();
        let cancel = egui::Rect::from_center_size(egui::pos2(sb.max.x - 14.0, sb.center().y), egui::vec2(14.0, 14.0));
        let bar = egui::Rect::from_min_size(egui::pos2(cancel.min.x - 128.0, sb.center().y - 3.0), egui::vec2(120.0, 6.0));
        let p = ui.painter();
        p.rect_filled(bar, 3.0, t.separator);
        p.rect_filled(egui::Rect::from_min_size(bar.min, egui::vec2(bar.width() * f, bar.height())), 3.0, t.accent);
        let (now, font) = (self.now(), Tokens::ui(11.0));
        let shown = match self.job_text.take().filter(|s| s.job == job.id) {
            Some(s) if (s.at..s.at + panels::JobText::EVERY).contains(&now) => s,
            old => {
                let verb = if job.label.starts_with("Rendering") { crate::i18n::t(&job.label).to_string() } else { tl!("Exporting").to_string() };
                let label = format!("{:.0}%{}", f * 100.0, eta.map(panels::left_text).unwrap_or_default());
                let text = format!("{verb}… {label}");
                // room from the start for 100 % and the longest time shown (99:59:59), so no estimate
                // moves the start of the text
                let room = format!("{verb}… 100%{}", panels::left_text(std::time::Duration::from_secs(100 * 3600 - 1)));
                let width = [&text, &room].map(|s| widgets::tabular_text(p, s, &font, t.text_dim).1).into_iter().fold(old.map_or(0.0, |o| o.width), f32::max);
                panels::JobText { job: job.id, at: now, text, label, width }
            }
        };
        let start = bar.min.x - 8.0 - shown.width;
        widgets::paint_tabular(p, egui::pos2(start, sb.center().y), widgets::tabular_text(p, &shown.text, &font, t.text_dim).0, t.text_dim);
        let left = shown.label.clone();
        self.job_text = Some(shown);
        let resp = ui.interact(cancel, egui::Id::unique(("job-cancel", job.id)), egui::Sense::click());
        let c = if resp.hovered() { t.hot_text } else { t.text_dim };
        let k = 3.5;
        p.line_segment([cancel.center() - egui::vec2(k, k), cancel.center() + egui::vec2(k, k)], egui::Stroke::new(1.4, c));
        p.line_segment([cancel.center() + egui::vec2(-k, k), cancel.center() + egui::vec2(k, -k)], egui::Stroke::new(1.4, c));
        self.auto.add("status.job.cancel", cancel, &format!("Cancel {}", job.label));
        self.auto.add("status.job.progress", bar, &left);
        if resp.on_hover_text(tl!("Cancel")).clicked() {
            job.progress.cancel.store(true, Ordering::Relaxed);
            self.watched_render = None;
        }
        Some(start)
    }

    /// The open sequence's frame size and rate at the right end of the status bar, while no job
    /// needs the place. Returns where the text starts.
    fn sequence_status(&mut self, ui: &egui::Ui, sb: egui::Rect, t: &Tokens) -> f32 {
        let Some(q) = self.session.active_sequence() else { return sb.max.x };
        let fps = format!("{:.3}", q.settings.frame_rate.as_f64());
        let fps = fps.trim_end_matches('0').trim_end_matches('.');
        let text = format!("{} × {}   {fps} fps", q.settings.width, q.settings.height);
        let shown = ui.painter().text(egui::pos2(sb.max.x - 14.0, sb.center().y), egui::Align2::RIGHT_CENTER, &text, Tokens::ui(11.5), t.text_dim);
        self.auto.add("status.sequence", shown, &text);
        shown.min.x
    }

    /// Contextual hint for the status bar (Premiere shows tool/gesture hints here).
    fn hint_text(&self) -> String {
        let mac = cfg!(target_os = "macos");
        match self.ui.tool {
            state::Tool::Selection if mac => {
                tl!("Click to select, or click in empty space and drag to marquee select. Use Shift, Opt, and Cmd for other options.")
            }
            state::Tool::Selection => tl!("Click to select, or click in empty space and drag to marquee select. Use Shift, Alt, and Ctrl for other options."),
            state::Tool::TrackSelectForward => tl!("Click to select all clips to the right in all tracks. Shift-click for a single track."),
            state::Tool::TrackSelectBackward => tl!("Click to select all clips to the left in all tracks. Shift-click for a single track."),
            state::Tool::Ripple => tl!("Drag an edit point to ripple trim; later clips move to keep the gap closed."),
            state::Tool::Rolling => tl!("Drag an edit point to roll it: the out of one clip and the in of the next move together."),
            state::Tool::RateStretch => tl!("Drag an edge to change the clip's speed so it fills the new duration."),
            state::Tool::Remix => tl!("Drag the edge of a music clip to remix it to the new duration at musically matching beats."),
            state::Tool::Razor => tl!("Click to split a clip. Shift-click to split all tracks."),
            state::Tool::Slip => tl!("Drag a clip to slip its source in/out without moving it."),
            state::Tool::Slide => tl!("Drag a clip to slide it between its neighbours."),
            state::Tool::Hand => tl!("Drag to scroll the timeline."),
            state::Tool::Zoom if mac => tl!("Click to zoom in; Opt-click to zoom out."),
            state::Tool::Zoom => tl!("Click to zoom in; Alt-click to zoom out."),
            _ => "",
        }
        .to_string()
    }
}

impl TomaApp {
    /// The "Toma hit an error" window after a caught UI panic. Automation ids:
    /// `error.dismiss`, `error.save`.
    pub(super) fn error_window(&mut self, ctx: &egui::Context) {
        let Some(msg) = self.ui_error.clone() else { return };
        let mut close = false;
        let closed = crate::own::Dialog::new(egui::Id::unique("Toma hit an error"), tl!("Toma hit an error")).width(460.0).show(ctx, self.tokens, |ui| {
            ui.label(tl!("Something went wrong while drawing the window. Your project is still open; save it to be safe."));
            ui.add_space(6.0);
            ui.label(egui::RichText::new(&msg).monospace().small());
            if let Some(p) = crash::log_path() {
                ui.label(egui::RichText::new(tlf!("Details: {path}", path = p.display())).small());
            }
            ui.add_space(8.0);
            crate::widgets::dialog_buttons(ui, |ui| {
                let d = ui.press(tl!("Continue"));
                self.auto.add("error.dismiss", d.rect, "Continue");
                close |= d.clicked();
                let s = ui.add(crate::widgets::primary_button(tl!("Save Project"), &self.tokens));
                self.auto.add("error.save", s.rect, "Save Project");
                if s.clicked() {
                    let _ = crate::menus::invoke(self, ctx, "file.save", serde_json::json!({}));
                }
            });
        });
        if close || closed {
            self.ui_error = None;
        }
    }
}

#[cfg(test)]
mod job_status_tests {
    use std::sync::atomic::Ordering;
    use std::time::Duration;

    use super::*;

    /// The status bar's export text changed on every frame, and right-aligned against the bar, so
    /// "Exporting… 46%" jumped sideways whenever the time left gained or lost a digit or its hour.
    #[test]
    fn the_job_text_changes_once_a_second_and_where_it_starts_stays_put() {
        let mut app = TomaApp::new(toma_engine::Session::default());
        let job = toma_engine::Job { id: 7, label: "Exporting".into(), progress: Default::default(), result: Default::default() };
        let progress = job.progress.clone();
        progress.total.store(1_000_000, Ordering::Relaxed);
        progress.done.store(460_000, Ordering::Relaxed);
        app.session.jobs.push(job);
        let (ctx, t) = (egui::Context::default(), Tokens::for_kind(crate::theme::ThemeKind::Dark));
        let sb = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900.0, 24.0));
        let draw = |app: &mut TomaApp, now: f64| {
            app.set_now_for_test(now);
            let mut start = None;
            ctx.run_ui(egui::RawInput::default(), |ui| start = app.job_status(ui, sb, &t)).textures_delta.clear();
            (start, app.job_text.as_ref().map(|s| s.label.clone()))
        };
        // before any estimate
        let (first, label) = draw(&mut app, 8.0);
        assert_eq!(label.as_deref(), Some("46%"));
        // 100 units a second (readings from the near future, which the real clock reading every frame
        // does not disturb): 5395 s left, over an hour
        let t0 = web_time::Instant::now() + Duration::from_secs(60);
        for i in 0..=50u64 {
            progress.done.store(460_000 + i * 10, Ordering::Relaxed);
            progress.eta_at(t0 + Duration::from_millis(i * 100));
        }
        let (start, label) = draw(&mut app, 10.0);
        assert_eq!(label.as_deref(), Some("46% · 1:29:55 left"));
        assert_eq!(start, first, "the first estimate, over an hour, starts where the text without one did");
        // a smaller total: under an hour, but not shown before a second has passed
        progress.total.store(600_000, Ordering::Relaxed);
        assert_eq!(draw(&mut app, 10.5), (start, label));
        let (later, label) = draw(&mut app, 11.0);
        assert_eq!(label.as_deref(), Some("77% · 23:15 left"));
        assert_eq!(later, start, "the shorter text starts where the longer one did");
    }
}

//! Smaller panels: History, Markers, Info (the Media Browser is `panels::media_browser`).

use crate::own::Controls as _;
use std::rc::Rc;

use egui::{Align2, Color32, Rect, Sense, pos2, vec2};
use nodui_kit_core::view::ItemAction;
use toma_time::{TimeDisplay, format_time};

use super::rows::{Cell, Look, Row};
use crate::TomaApp;
use crate::icons::{self, Icon};
use crate::own::color;
use crate::state::Tool;
use crate::theme::Tokens;

/// History icons for undoable commands that a timeline tool runs: the tool's icon.
const HISTORY_TOOL_COMMANDS: &[(&[&str], Tool)] = &[
    (&["timeline.move", "timeline.trim", "timeline.place", "timeline.setTrack", "trim.previous", "trim.next"], Tool::Selection),
    (&["timeline.razor", "sequence.addEdit", "sequence.addEditAllTracks", "multicam.cut"], Tool::Razor),
    (&["timeline.roll"], Tool::Rolling),
    (&["timeline.rateStretch"], Tool::RateStretch),
    (&["clip.remix"], Tool::Remix),
    (&["edit.rippleDelete", "edit.rippleDeleteHead", "sequence.closeGap", "trim.rippleNext", "trim.ripplePrevious"], Tool::Ripple),
    (&[toma_engine::trim::RIPPLE_TRIM_ORIGIN], Tool::Ripple),
    (&["graphics.newText", "graphics.newVerticalText", "graphics.setText", "graphics.setCharStyle"], Tool::Type),
    (&["graphics.newRectangle"], Tool::Rectangle),
    (&["graphics.newEllipse"], Tool::Ellipse),
    (&["graphics.newShape", "graphics.newPolygon"], Tool::Pen),
];

/// History icons for other undoable commands with an icon of their own, and the plain square for
/// a command that a family below would otherwise give the wrong icon.
const HISTORY_COMMANDS: &[(&[&str], Icon)] = &[
    (&["trim.applyDefaultTransition"], Icon::Square),
    (&["source.insert", "edit.pasteInsert"], Icon::Insert),
    (&["source.overwrite", "edit.paste"], Icon::Overwrite),
    (&["sequence.lift", "transcript.lift"], Icon::Lift),
    (&["sequence.extract", "transcript.extract"], Icon::Extract),
    (&["markers.markIn"], Icon::MarkIn),
    (&["markers.markOut"], Icon::MarkOut),
    (&["file.newBin", "file.newBinFromSelection", "file.newSearchBin", "project.moveToBin", "project.renameBin"], Icon::Folder),
    (&["file.newSequence", "file.newSequenceFromClip", "sequence.makeSubsequence"], Icon::Sequence),
    (&["clip.nest", "sequence.nestSequences"], Icon::Nest),
    (&["clip.link", "media.linkMedia", "media.relink"], Icon::Link),
    (&["project.delete", "edit.clear", "timeline.delete", "edit.removeUnused", "sequence.deleteTrack", "sequence.deleteTracks"], Icon::Trash),
    (&["file.newAdjustmentLayer"], Icon::Adjust),
    (&["media.makeOffline"], Icon::Offline),
    (&["clip.speedDuration", "clip.frameHold", "clip.insertFrameHoldSegment"], Icon::Stopwatch),
];

/// History icons for families of commands, by the start of their ids. The lists above come first.
const HISTORY_COMMAND_PREFIXES: &[(&str, Icon)] = &[
    ("timeline.nudge", Icon::Selection),
    ("timeline.slip", Icon::Slip),
    ("timeline.slide", Icon::Slide),
    ("trim.", Icon::Rolling),
    ("file.import", Icon::Import),
    ("mediaBrowser.import", Icon::Import),
    ("markers.", Icon::Marker),
    ("effects.", Icon::Fx),
    ("lumetri.", Icon::Fx),
    ("masks.", Icon::Pen),
    ("captions.", Icon::Captions),
    ("transcript.createCaptions", Icon::Captions),
    ("mixer.", Icon::Speaker),
    ("clipMixer.", Icon::Speaker),
    ("essentialSound.", Icon::Speaker),
    ("clip.volume", Icon::Speaker),
    ("multicam.", Icon::Camera),
];

/// The icon a History step shows for the command that made it: the tool's icon for a command a
/// timeline tool runs, the command's own icon where Toma has one, and a plain square for
/// every other command and for a step made outside a command.
pub(crate) fn history_icon(command: Option<&str>) -> Icon {
    let Some(id) = command else { return Icon::Square };
    if let Some((_, tool)) = HISTORY_TOOL_COMMANDS.iter().find(|(ids, _)| ids.contains(&id)) {
        return tool.icon();
    }
    if let Some((_, icon)) = HISTORY_COMMANDS.iter().find(|(ids, _)| ids.contains(&id)) {
        return *icon;
    }
    HISTORY_COMMAND_PREFIXES.iter().find(|(p, _)| id.starts_with(p)).map_or(Icon::Square, |(_, icon)| *icon)
}

/// How tall the rows of these panels are.
const ROW: f32 = 24.0;

pub fn history(app: &mut TomaApp, ui: &mut egui::Ui, rect: Rect) {
    let t = app.tokens;
    let r = rect.with_min_y(rect.min.y + 4.0);
    let history = &app.session.history;
    let steps = history.undo.iter().chain(history.redo.iter().rev());
    let steps = steps.map(|h| (crate::i18n::t(&h.0).to_owned(), Some(history_icon(h.2.as_deref()))));
    let steps: Vec<(String, Option<Icon>)> = std::iter::once((tl!("Open").to_owned(), None)).chain(steps).collect();
    let now = history.undo.len();
    let mut rows = app.lists.take("history", Look { tokens: t, font: 12.0, height: ROW, lead: 0.0 });
    let visible = rows.visible(steps.len(), r.height());
    // what was undone is still there, to be done again
    let ink = |i: usize, ink| if i > now { t.text_faint } else { ink };
    for i in visible.clone() {
        if let Some((name, _)) = steps.get(i) {
            rows.set(i, Row { chosen: i == now, name: Rc::from(name.as_str()), at: 28.0, free: 4.0, ink: color(ink(i, t.text)), ..Row::default() });
        }
    }
    let shown = rows.show(ui, egui::Id::unique("history-rows"), r, steps.len(), &[r.width() - 8.0]);
    let clip = r.intersect(ui.clip_rect());
    let painter = ui.painter().with_clip_rect(clip);
    // automation ids `history.row.<n>` (0 is Open) and `history.row.<n>.icon`, labeled with the icon's name
    for i in visible {
        let Some((name, icon)) = steps.get(i) else { continue };
        let row = shown.row(i);
        if !row.intersect(clip).is_positive() {
            continue;
        }
        app.auto.add(&format!("history.row.{i}"), row.intersect(clip), name);
        if let Some(icon) = icon {
            let place = Rect::from_center_size(pos2(row.min.x + 16.0, row.center().y), vec2(14.0, 14.0));
            icons::paint(&painter, place, *icon, ink(i, t.icon));
            if place.intersect(clip).is_positive() {
                app.auto.add(&format!("history.row.{i}.icon"), place.intersect(clip), &format!("{icon:?}"));
            }
        }
    }
    let to = shown.done.iter().rev().find_map(|(i, action)| matches!(action, ItemAction::Click { .. }).then_some(*i));
    app.lists.keep("history", rows);
    let to = to.unwrap_or(now);
    for _ in to..now {
        app.session.undo();
    }
    for _ in now..to {
        app.session.redo();
    }
}

/// Egui memory key of the open Delete Redoable Actions confirmation.
const CONFIRM_DELETE_REDOABLE: &str = "history-delete-redoable";

/// The History panel's ≡ menu: Delete Redoable Actions and Clear History (automation ids
/// `panel.menu.History.deleteRedoable` and `panel.menu.History.clear`). Returns true to close it.
pub fn history_panel_menu(app: &mut TomaApp, ui: &mut egui::Ui) -> bool {
    let ctx = ui.ctx().clone();
    let mut close = false;
    for (id, label, command) in [("deleteRedoable", tl!("Delete Redoable Actions"), "history.deleteRedoable"), ("clear", tl!("Clear History"), "history.clear")]
    {
        let r = ui.add_enabled(app.session.is_enabled(command), crate::own::Button::new(label));
        app.auto.add_response(&format!("panel.menu.History.{id}"), &r, label);
        if r.clicked() {
            if let Err(e) = crate::menus::invoke(app, &ctx, command, serde_json::json!({})) {
                app.ui.status = e;
            }
            close = true;
        }
    }
    close
}

/// Delete Redoable Actions from the panel menu or a key (no parameters) asks for OK first, as in
/// Premiere. Returns None for other ids, and for calls with parameters, which run the command.
pub fn route_history(app: &mut TomaApp, ctx: &egui::Context, id: &str, params: &serde_json::Value) -> Option<Result<serde_json::Value, String>> {
    if id != "history.deleteRedoable" || !params.as_object().is_none_or(|m| m.is_empty()) {
        return None;
    }
    if !app.session.history.can_redo() {
        return Some(Err("nothing to redo".into()));
    }
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique(CONFIRM_DELETE_REDOABLE), true));
    Some(Ok(serde_json::json!({"dialog": "deleteRedoable"})))
}

/// The Delete Redoable Actions confirmation (automation ids `history.deleteRedoable.cancel` and
/// `history.deleteRedoable.ok`). It closes by itself when nothing is left to redo.
pub fn history_dialogs(app: &mut TomaApp, ctx: &egui::Context) {
    let key = egui::Id::unique(CONFIRM_DELETE_REDOABLE);
    if !ctx.data(|d| d.get_temp::<bool>(key)).unwrap_or(false) {
        return;
    }
    let mut close = !app.session.history.can_redo();
    egui::Window::new(tl!("Delete Redoable Actions"))
        // NDL: its own header (the title and the round close button) instead of egui's title bar.
        .title_bar(false)
        .id(key.with("window"))
        .collapsible(false)
        .resizable(false)
        .pivot(Align2::CENTER_CENTER)
        .default_pos(crate::widgets::dialog_center(ctx))
        .show(ctx, |ui| {
            if crate::widgets::dialog_header(ui, &app.tokens, &*tl!("Delete Redoable Actions")) {
                close = true;
            }
            ui.label(tl!("Delete the dimmed actions after the current state? They cannot be redone."));
            crate::widgets::dialog_buttons(ui, |ui| {
                let r = ui.press(tl!("Cancel"));
                app.auto.add("history.deleteRedoable.cancel", r.rect, "Cancel");
                close |= r.clicked();
                let r = ui.add(crate::widgets::primary_button(tl!("OK"), &app.tokens));
                app.auto.add("history.deleteRedoable.ok", r.rect, "OK");
                if r.clicked() {
                    if let Err(e) = app.session.execute("history.deleteRedoable", serde_json::json!({})) {
                        app.ui.status = e.to_string();
                    }
                    close = true;
                }
            });
        });
    if close || crate::widgets::escape_closes(ctx) {
        ctx.data_mut(|d| d.remove::<bool>(key));
    }
}

/// Marker filtering uses the same sixteen presets as clip labels.
pub const MARKER_FILTER: [toma_project::Label; 16] = toma_project::Label::ALL;

/// A marker's Label menu. An explicit program target keeps panel focus and clip/project
/// selections from routing colour changes to another item (#1143).
pub(crate) fn marker_label_menu(app: &mut TomaApp, ui: &mut egui::Ui, marker: &toma_project::Marker, prefix: &str) {
    if let Some(owner) = super::marker_properties::Owner::current(app, false) {
        marker_owned_menu(app, ui, marker, prefix, owner);
    }
}
pub(crate) fn marker_owned_menu(app: &mut TomaApp, ui: &mut egui::Ui, marker: &toma_project::Marker, prefix: &str, owner: super::marker_properties::Owner) {
    let params = |color: &str| {
        let mut p = owner.params();
        p["marker"] = serde_json::json!(marker.id.0);
        p["color"] = serde_json::json!(color);
        p
    };
    let label = crate::i18n::t("Label");
    let menu = ui.menu(label, |ui| {
        for color in toma_project::Label::ALL {
            let name = crate::i18n::t(color.name());
            let r = ui.choice(marker.custom_color.is_none() && color == marker.color, name);
            app.auto.add_response(&format!("{prefix}.color.{}", color.name()), &r, name);
            if r.clicked() {
                if let Err(error) = app.session.execute("markers.edit", params(color.name())) {
                    app.ui.status = error.to_string();
                }
                ui.close();
            }
        }
        ui.separator();
        let customs = super::custom_colors::available(app);
        egui::ScrollArea::vertical().id_salt(format!("{prefix}.customScroll")).max_height(140.0).show(ui, |ui| {
            for color in &customs {
                let hex = color.hex();
                let [r, g, b] = color.0;
                let response = ui
                    .horizontal(|ui| {
                        let (rect, swatch) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::click());
                        ui.painter().rect_filled(rect, 2.0, Color32::from_rgb(r, g, b));
                        ui.painter().rect_stroke(rect, 2.0, egui::Stroke::new(1.0, ui.visuals().text_color()), egui::StrokeKind::Inside);
                        swatch.union(ui.choice(marker.custom_color == Some(*color), super::custom_colors::name(app, *color)))
                    })
                    .inner;
                app.auto.add_response(&format!("{prefix}.custom.{hex}"), &response, &hex);
                if response.clicked() {
                    if let Err(e) = app.session.execute("markers.edit", params(&hex)) {
                        app.ui.status = e.to_string();
                    }
                    ui.close();
                }
            }
        });
        let response = ui.press(tl!("Custom Color…"));
        app.auto.add_response(&format!("{prefix}.customColor"), &response, tl!("Custom Color"));
        if response.clicked() {
            super::marker_properties::open_owned(app, marker, owner);
            if let Some(draft) = &mut app.ui.marker_properties {
                draft.color_editor = Some(crate::widgets::color_picker::ColorDraft::new(
                    marker.custom_color.map_or_else(|| app.session.prefs.labels.rgb(marker.color), |c| c.0),
                ));
            }
            ui.close();
        }
    });
    app.auto.add_response(&format!("{prefix}.label"), &menu.response, label);
    let response = ui.press(tl!("Edit Marker…"));
    app.auto.add_response(&format!("{prefix}.properties"), &response, tl!("Edit Marker"));
    if response.clicked() {
        super::marker_properties::open_owned(app, marker, owner);
        ui.close();
    }
    let response = ui.press(tl!("Delete Marker"));
    app.auto.add_response(&format!("{prefix}.delete"), &response, tl!("Delete Marker"));
    if response.clicked() {
        let mut p = owner.params();
        p["marker"] = serde_json::json!(marker.id.0);
        if let Err(e) = app.session.execute("markers.delete", p) {
            app.ui.status = e.to_string();
        }
        ui.close();
    }
}

pub fn markers(app: &mut TomaApp, ui: &mut egui::Ui, rect: Rect) {
    super::markers_panel::show(app, ui, rect);
}

/// A line of the Info panel.
enum Fact {
    /// What the ones after it are about, and its automation id.
    About(&'static str, String),
    Says(String, String),
    /// Some room between two parts.
    Space,
}

fn facts(app: &TomaApp) -> Vec<Fact> {
    let session = &app.session;
    let mut all = Vec::new();
    let mut says = |name: &str, value: String| all.push(Fact::Says(name.to_owned(), value));
    if let Some(item) = super::metadata::target(app).and_then(|id| session.project.item(id)) {
        says(tl!("Type:"), crate::i18n::t(item.type_label()).to_string());
        if let Some(m) = item.as_media() {
            if let Some(v) = &m.info.video {
                says(tl!("Video:"), format!("{} fps, {} x {} ({:.4})", v.frame_rate.label(), v.width, v.height, v.par.0 as f32 / v.par.1 as f32));
                says(tl!("Codec:"), v.codec.clone());
            }
            if let Some(a) = m.info.audio() {
                says(tl!("Audio:"), format!("{} Hz - {} ch - {}", a.sample_rate, a.channels, a.codec));
            }
        }
        says(tl!("Duration:"), format_time(item.duration(), item.frame_rate(), false, TimeDisplay::Timecode, 48000));
        all.insert(0, Fact::About("info.item", item.name.clone()));
        all.push(Fact::Space);
    }
    if let Some(seq) = session.active_sequence() {
        let name = session.state.active_sequence.and_then(|s| session.project.item(s)).map(|i| i.name.clone()).unwrap_or_default();
        all.push(Fact::About("info.sequence", name));
        let mut says = |name: &str, value: String| all.push(Fact::Says(name.to_owned(), value));
        let set = &seq.settings;
        says(tl!("Settings:"), format!("{}x{} · {} fps · {} Hz", set.width, set.height, set.frame_rate.label(), set.sample_rate));
        says(tl!("Playhead:"), format_time(session.playhead(), set.frame_rate, set.drop_frame, TimeDisplay::Timecode, 48000));
        let at = |track: &toma_project::Track| track.item_at(session.playhead()).map(|x| x.name.clone()).unwrap_or_default();
        for (i, track) in seq.video_tracks.iter().enumerate().rev() {
            says(&tlf!("Video {n}:", n = i + 1), at(track));
        }
        for (i, track) in seq.audio_tracks.iter().enumerate() {
            says(&tlf!("Audio {n}:", n = i + 1), at(track));
        }
        all.push(Fact::Space);
    }
    let speed = tlf!("{fps} fps · {n} frames queued", fps = format!("{:.0}", app.fps), n = app.frames.queue_len());
    all.push(Fact::Says(tl!("UI:").to_owned(), speed));
    all
}

pub fn info(app: &mut TomaApp, ui: &mut egui::Ui, rect: Rect) {
    let t = app.tokens;
    let r = rect.with_min_y(rect.min.y + 4.0);
    let all = facts(app);
    let mut rows = app.lists.take("info", Look { tokens: t, font: 12.0, height: ROW, lead: 0.0 });
    // the names take what the longest needs, up to half
    let wide = |name: &str| ui.painter().layout_no_wrap(name.to_owned(), Tokens::ui(12.0), t.text).size().x;
    let names = all.iter().map(|f| if let Fact::Says(name, _) = f { wide(name) } else { 0.0 });
    let names = (names.fold(60.0, f32::max) + 24.0).min(r.width() / 2.0);
    for i in rows.visible(all.len(), r.height()) {
        let row = |name: &str, ink| Row { still: true, name: Rc::from(name), at: 12.0, free: 6.0, ink: color(ink), ..Row::default() };
        let row = match all.get(i) {
            Some(Fact::About(_, name)) => Row { strong: true, ..row(name, t.text) },
            Some(Fact::Says(name, value)) => Row { cells: vec![Cell { text: Rc::from(value.as_str()), chip: None }], ..row(name, t.text_dim) },
            Some(Fact::Space) => row("", t.text),
            None => continue,
        };
        rows.set(i, row);
    }
    let shown = rows.show(ui, egui::Id::unique("info-rows"), r, all.len(), &[names, r.width() - names - 8.0]);
    for (i, fact) in all.iter().enumerate() {
        if let Fact::About(id, name) = fact {
            app.auto.add(id, shown.row(i).intersect(r), name);
        }
    }
    app.lists.keep("info", rows);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_icons_follow_the_tool_or_command() {
        assert_eq!(history_icon(Some("timeline.razor")), Tool::Razor.icon());
        assert_eq!(history_icon(Some("timeline.move")), Tool::Selection.icon());
        assert_eq!(history_icon(Some("graphics.newText")), Tool::Type.icon());
        assert_eq!(history_icon(Some("timeline.slipLeft5")), Tool::Slip.icon());
        assert_eq!(history_icon(Some("source.insert")), Icon::Insert);
        assert_eq!(history_icon(Some("file.newBin")), Icon::Folder);
        assert_eq!(history_icon(Some("markers.add")), Icon::Marker);
        assert_eq!(history_icon(Some("markers.markIn")), Icon::MarkIn, "an exact entry comes before its family");
        assert_eq!(history_icon(Some("trim.rippleNext")), Tool::Ripple.icon(), "an exact entry comes before its family");
        assert_eq!(history_icon(Some(toma_engine::trim::RIPPLE_TRIM_ORIGIN)), Tool::Ripple.icon(), "a ripple trim");
        assert_eq!(history_icon(Some("timeline.trim")), Tool::Selection.icon(), "a regular trim");
        assert_eq!(history_icon(Some("trim.next")), Tool::Selection.icon(), "a regular trim to the playhead");
        assert_eq!(history_icon(Some("timeline.roll")), Tool::Rolling.icon());
        assert_eq!(
            history_icon(Some("trim.applyDefaultTransition")),
            history_icon(Some("sequence.applyDefaultTransitionsToSelection")),
            "adding transitions at edit points is not a rolling edit"
        );
        assert_eq!(history_icon(Some("effects.setParam")), Icon::Fx);
        assert_eq!(history_icon(Some("edit.label.rose")), Icon::Square, "a command without an icon gets the square");
        assert_eq!(history_icon(Some("someday.newCommand")), Icon::Square);
        assert_eq!(history_icon(None), Icon::Square, "an edit outside a command gets the square");
    }

    /// Every command id in the History icon lists names a real command (or a ripple trim's
    /// step id), and every prefix starts at least one, so a renamed command does not lose its
    /// icon unnoticed.
    #[test]
    fn history_icon_lists_name_real_commands() {
        let specs = toma_engine::commands::command_specs();
        let ids = HISTORY_TOOL_COMMANDS.iter().flat_map(|(ids, _)| ids.iter()).chain(HISTORY_COMMANDS.iter().flat_map(|(ids, _)| ids.iter()));
        for id in ids.filter(|id| **id != toma_engine::trim::RIPPLE_TRIM_ORIGIN) {
            assert!(toma_engine::commands::find(id).is_some(), "{id} is not a command");
        }
        for (prefix, _) in HISTORY_COMMAND_PREFIXES {
            assert!(specs.iter().any(|c| c.id.starts_with(prefix)), "no command starts with {prefix}");
        }
    }
}

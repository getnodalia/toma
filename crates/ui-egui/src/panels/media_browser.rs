//! Media Browser panel (M12.7): a directory tree (Favorites, Local Drives, Network, Recent
//! Directories) beside the media list (List or Thumbnails view with hover scrub), back / forward /
//! up navigation, the path field, the file-type filter, Ingest and Import as Image Sequence, Edit
//! Columns…, Import / Open In Source Monitor and dragging files to the Project panel or Timeline.
//!
//! Listing, navigation, Favorites, settings and import are engine commands
//! (`toma_engine::media_browser`, `mediaBrowser.*`); this module draws them and keeps only view
//! state ([`MediaBrowserUi`], `ui.set {"mediaBrowser": …}`).

use crate::own::Controls as _;
use std::collections::BTreeMap;
use std::sync::Arc;

use egui::{Align2, Rect, Sense, Stroke, pos2, vec2};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use toma_engine::media_browser::{self as mb, Entry};
use toma_project::{ItemId, ItemKind, Label, MediaClip, MediaRef, Project, ProjectItem};

use crate::TomaApp;
use crate::frames::{FrameKey, Rgba, Target};
use crate::icons::{self, Icon};
use crate::own::Capsule;
use crate::theme::Tokens;

/// Frontend state of the Media Browser (`UiState::media_browser`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct MediaBrowserUi {
    /// Expanded directories in the tree.
    pub expanded: Vec<String>,
    /// The path field being edited (None = shows the current directory).
    pub path_edit: Option<String>,
    /// Edit Columns… dialog: the columns being chosen (open when Some).
    pub edit_columns: Option<Vec<String>>,
    /// The thumbnail size while its slider is dragged; the preference is written on release.
    #[serde(skip)]
    pub thumbnail_drag: Option<f32>,
    /// Width of the directory tree (points).
    pub tree_width: f32,
    /// The thumbnail under the pointer and the hovered fraction of its duration.
    pub hover: Option<(String, f32)>,
    /// List view column being resized and its width so far; the preference is written on release.
    #[serde(skip)]
    pub column_drag: Option<(String, f32)>,
}

/// Cached directory listings (refreshed every few seconds or on Refresh).
#[derive(Clone, Default)]
struct Cache {
    lists: BTreeMap<(String, String), (f64, Arc<Vec<Entry>>)>,
    /// Preview items for thumbnails of files not in the project: path → id.
    preview_ids: BTreeMap<String, u64>,
    preview: Arc<Project>,
    /// Item imported for a drag in progress (undone when it is dropped nowhere): items, history
    /// length after the import, last pointer position.
    drag: Option<(Vec<u64>, usize, egui::Pos2)>,
}

const PREVIEW_BASE: u64 = 1 << 44;
const CACHE_SECS: f64 = 3.0;
/// How often to look for background probe results.
pub(super) const PROBE_POLL: std::time::Duration = std::time::Duration::from_millis(100);

/// Temp-store key for the Media Browser cache: listings stay fresh for 3 s and preview texture ids start at `PREVIEW_BASE`.
fn cache_id() -> egui::Id {
    egui::Id::unique("media-browser-cache")
}

fn with_cache<R>(ctx: &egui::Context, f: impl FnOnce(&mut Cache) -> R) -> R {
    ctx.data_mut(|d| {
        let c = d.get_temp_mut_or_default::<Cache>(cache_id());
        f(c)
    })
}

/// Drop cached listings (Refresh, after navigation).
pub fn refresh(ctx: &egui::Context) {
    with_cache(ctx, |c| c.lists.clear());
}

pub(super) fn listing(app: &TomaApp, ctx: &egui::Context, dir: &str, filter: &str) -> Result<Arc<Vec<Entry>>, String> {
    let now = ctx.input(|i| i.time);
    let key = (dir.to_string(), filter.to_string());
    if let Some(v) = with_cache(ctx, |c| c.lists.get(&key).filter(|(t, _)| now - *t < CACHE_SECS).map(|(_, v)| v.clone())) {
        return Ok(v);
    }
    let v = Arc::new(mb::list(&*app.session.services, dir, filter).map_err(|e| e.to_string())?);
    with_cache(ctx, |c| c.lists.insert(key, (now, v.clone())));
    Ok(v)
}

pub(super) fn exec(app: &mut TomaApp, ctx: &egui::Context, cmd: &str, p: Value) -> Option<Value> {
    match crate::menus::invoke(app, ctx, cmd, p) {
        Ok(v) => Some(v),
        Err(e) => {
            app.ui.status = e;
            None
        }
    }
}

pub fn show(app: &mut TomaApp, ui: &mut egui::Ui, rect: Rect) {
    let t = app.tokens;
    let ctx = ui.ctx().clone();
    finish_drag(app, ui);
    let dir = mb::current_dir(&app.session);
    let prefs = app.session.prefs.media_browser.clone();
    let bar = Rect::from_min_size(rect.min + vec2(6.0, 4.0), vec2(rect.width() - 12.0, 24.0));
    let bar = toolbar(app, ui, bar, &dir);
    options(app, ui, bar);
    // ---- tree | list
    let body = Rect::from_min_max(pos2(rect.min.x, bar.max.y + 28.0), pos2(rect.max.x, rect.max.y - 24.0));
    let tw = if app.ui.media_browser.tree_width <= 0.0 { (rect.width() * 0.32).clamp(140.0, 260.0) } else { app.ui.media_browser.tree_width };
    let tree_r = Rect::from_min_max(body.min, pos2(body.min.x + tw, body.max.y));
    let list_r = Rect::from_min_max(pos2(tree_r.max.x + 4.0, body.min.y), body.max);
    // splitter
    let split = Rect::from_min_max(pos2(tree_r.max.x, body.min.y), pos2(tree_r.max.x + 4.0, body.max.y));
    let sresp = ui.interact(split, egui::Id::unique("mb-split"), Sense::drag()).on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
    if sresp.dragged() {
        app.ui.media_browser.tree_width = (tw + sresp.drag_delta().x).clamp(100.0, (rect.width() * 0.7).max(100.0));
    }
    ui.painter().line_segment([split.center_top(), split.center_bottom()], Stroke::new(1.0, t.separator));
    super::browser_list::folders(app, ui, tree_r, &dir);
    let entries = listing(app, &ctx, &dir, &prefs.file_types);
    let wide = (rect.width() * 0.3).clamp(60.0, 120.0);
    let zoom = Rect::from_min_size(pos2(rect.max.x - 10.0 - wide, rect.max.y - 20.0), vec2(wide, 16.0));
    match entries {
        Ok(entries) => {
            if prefs.view == "thumbnails" {
                super::browser_cards::show(app, ui, list_r, &dir, &entries);
            } else {
                super::browser_list::files(app, ui, list_r, &entries, &prefs.columns);
            }
            let n = entries.iter().filter(|e| !e.is_dir).count();
            let sel = app.session.browser.selection.len();
            let status = if sel > 0 { tlf!("{sel} of {total} items selected", sel, total = n) } else { tlf!("{total} items", total = n) };
            let end = if prefs.view == "thumbnails" { zoom.min.x - 8.0 } else { rect.max.x - 10.0 };
            let line = Rect::from_min_max(pos2(rect.min.x + 10.0, rect.max.y - 22.0), pos2(end, rect.max.y - 2.0));
            let words = super::project_views::elided_name(ui, &status, Tokens::ui(11.0), t.text_dim, line.width().max(0.0));
            ui.painter().galley(pos2(line.min.x, line.center().y - words.size().y / 2.0), words, t.text_dim);
            app.auto.add("mediaBrowser.count", line, &status);
        }
        Err(e) => {
            ui.painter().text(list_r.center(), Align2::CENTER_CENTER, tlf!("Cannot open {dir}: {e}", dir, e), Tokens::ui(11.5), t.text_dim);
        }
    }
    if prefs.view == "thumbnails" {
        let shown = app.ui.media_browser.thumbnail_drag.unwrap_or(prefs.thumbnail_size);
        let mut sz = shown;
        let slider = Capsule::new(tl!("Zoom"), f64::from(shown), (60.0, 320.0)).show(ui, egui::Id::unique("media-browser-thumbnail-size"), zoom, &t);
        app.auto.add("mediaBrowser.thumbnailSize", zoom, "Thumbnail size");
        if let Some(change) = slider.change {
            sz = change.value as f32;
        }
        // in UI state while dragging: had the drag changed the preferences already, the command
        // would see nothing new and not write preferences.json
        if sz != shown {
            app.ui.media_browser.thumbnail_drag = Some(sz);
        }
        if slider.released || (slider.change.is_some() && !slider.held) {
            app.ui.media_browser.thumbnail_drag = None;
            if sz != prefs.thumbnail_size {
                exec(app, &ctx, "mediaBrowser.settings", json!({"thumbnailSize": sz}));
            }
        }
    }
}

/// The room the file types and the two ways to show them take after the path.
const TYPES: f32 = 200.0;
const VIEWS: f32 = 50.0;
/// The narrowest panel with all of it in one line.
const ONE_LINE: f32 = 560.0;

/// Back, forward, up, the path, the file types and the view; the last two under the others in a
/// narrow panel. Returns its last line.
fn toolbar(app: &mut TomaApp, ui: &mut egui::Ui, bar: Rect, dir: &str) -> Rect {
    let t = app.tokens;
    let ctx = ui.ctx().clone();
    let view = app.session.prefs.media_browser.view.clone();
    let narrow = bar.width() < ONE_LINE;
    let mut x = bar.min.x;
    let nav = [
        (Icon::ChevronLeft, "back", tl!("Go Back"), !app.session.browser.back.is_empty()),
        (Icon::ChevronRight, "forward", tl!("Go Forward"), !app.session.browser.forward.is_empty()),
        (Icon::ArrowUp, "up", tl!("Up One Level"), mb::parent(dir).is_some()),
    ];
    for (icon, id, tip, enabled) in nav {
        let r = Rect::from_min_size(pos2(x, bar.min.y), vec2(24.0, 24.0));
        let resp = ui.interact(r, egui::Id::unique(("mb-nav", id)), Sense::click()).on_hover_text(tip);
        app.auto.add(&format!("mediaBrowser.{id}"), r, tip);
        if resp.hovered() && enabled {
            ui.painter().rect_filled(r, t.radius_sm, t.hover);
        }
        icons::paint(ui.painter(), r.shrink(5.0), icon, if enabled { t.icon } else { t.text_faint });
        if resp.clicked() && enabled {
            exec(app, &ctx, "mediaBrowser.navigate", json!({id: true}));
            refresh(&ctx);
        }
        x += 26.0;
    }
    // path field: type a directory and press Enter
    let pr = Rect::from_min_max(pos2(x + 4.0, bar.min.y + 1.0), pos2(bar.max.x - if narrow { 0.0 } else { TYPES + VIEWS + 12.0 }, bar.max.y - 1.0));
    let mut path = app.ui.media_browser.path_edit.clone().unwrap_or_else(|| dir.to_owned());
    let resp = crate::widgets::accessible_name(
        ui.put(pr, crate::widgets::text_line(&mut path).id(egui::Id::unique("mb-path")).font(egui::FontId::proportional(11.5))),
        "Path",
    );
    app.auto.add("mediaBrowser.path", pr, "Path");
    if resp.changed() {
        app.ui.media_browser.path_edit = Some(path.clone());
    }
    if resp.lost_focus() {
        if ui.input(|i| i.key_pressed(egui::Key::Enter)) && path != dir {
            exec(app, &ctx, "mediaBrowser.navigate", json!({"path": path}));
            refresh(&ctx);
        }
        app.ui.media_browser.path_edit = None;
    }
    let last = if narrow { bar.translate(vec2(0.0, bar.height() + 4.0)) } else { bar };
    let end = last.max.x - VIEWS;
    let start = if narrow { last.min.x } else { end - 6.0 - TYPES };
    file_types(app, ui, Rect::from_min_max(pos2(start, last.min.y), pos2(end - 6.0, last.max.y)));
    let mut x = end;
    for (icon, v, tip) in [(Icon::ListView, "list", tl!("List View")), (Icon::IconView, "thumbnails", tl!("Thumbnail View"))] {
        let r = Rect::from_min_size(pos2(x, last.min.y), vec2(24.0, 24.0));
        let resp = ui.interact(r, egui::Id::unique(("mb-view", v)), Sense::click()).on_hover_text(tip);
        app.auto.add(&format!("mediaBrowser.view.{v}"), r, tip);
        if view == v {
            ui.painter().rect_filled(r, t.radius_sm, t.pressed);
        } else if resp.hovered() {
            ui.painter().rect_filled(r, t.radius_sm, t.hover);
        }
        icons::paint(ui.painter(), r.shrink(5.0), icon, if view == v { t.icon_active } else { t.icon });
        if resp.clicked() {
            exec(app, &ctx, "mediaBrowser.settings", json!({"view": v}));
        }
        x += 26.0;
    }
    last
}

/// What files are shown.
fn file_types(app: &mut TomaApp, ui: &mut egui::Ui, r: Rect) {
    let t = app.tokens;
    let ctx = ui.ctx().clone();
    let prefs = app.session.prefs.media_browser.clone();
    let fr = Rect::from_min_size(r.min + vec2(0.0, 1.0), vec2(r.width(), 22.0));
    let label =
        mb::FILE_TYPES.iter().find(|f| f.0 == prefs.file_types).map(|f| crate::i18n::t(f.1).to_owned()).unwrap_or_else(|| format!(".{}", prefs.file_types));
    let fresp = crate::widgets::dropdown_text(ui, fr, &label, &t, egui::Id::unique("mb-types")).on_hover_text(tl!("File Types Displayed"));
    app.auto.add("mediaBrowser.fileTypes", fr, "File Types Displayed");
    egui::Popup::menu(&fresp).show(|ui| {
        for (k, l) in mb::FILE_TYPES {
            let r = ui.choice(prefs.file_types == k, crate::i18n::t(l));
            app.auto.add(&format!("mediaBrowser.fileTypes.{k}"), r.rect, l);
            if r.clicked() {
                exec(app, &ctx, "mediaBrowser.settings", json!({"fileTypes": k}));
                ui.close();
            }
        }
        ui.separator();
        ui.menu(tl!("File Extension"), |ui| {
            for e in mb::extensions() {
                if ui.choice(prefs.file_types == e, format!(".{e}")).clicked() {
                    exec(app, &ctx, "mediaBrowser.settings", json!({"fileTypes": e}));
                    ui.close();
                }
            }
        });
    });
}

/// Under the toolbar: Ingest (Project ▸ Ingest Settings) and Import as Image Sequence.
fn options(app: &mut TomaApp, ui: &mut egui::Ui, bar: Rect) {
    let ctx = ui.ctx().clone();
    let row2 = Rect::from_min_size(pos2(bar.min.x, bar.max.y + 4.0), vec2(bar.width(), 20.0));
    let mut ingest = app.session.project.settings.ingest.enabled;
    let mut c = ui.new_child(egui::UiBuilder::new().max_rect(row2).id_salt("mb-row2").layout(egui::Layout::left_to_right(egui::Align::Center)));
    let r = c.check(&mut ingest, tl!("Ingest"));
    app.auto.add("mediaBrowser.ingest", r.rect, "Ingest");
    if r.changed() {
        exec(app, &ctx, "project.ingestSettings", json!({"enabled": ingest}));
    }
    let w = c.add(crate::own::Button::new(egui::RichText::new("⚙").size(12.0)).frame(false)).on_hover_text(tl!("Open Ingest Settings"));
    app.auto.add("mediaBrowser.ingestSettings", w.rect, "Open Ingest Settings");
    if w.clicked() {
        exec(app, &ctx, "project.ingestSettings", json!({}));
    }
    c.add_space(12.0);
    let mut seq = app.session.prefs.media_browser.import_as_image_sequence;
    // a long name is cut with an ellipsis (hover shows it whole) rather than sliced by the edge
    let r = c
        .scope(|ui| {
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
            ui.check(&mut seq, tl!("Import as Image Sequence")).on_hover_text(tl!("Import as Image Sequence"))
        })
        .inner;
    app.auto.add("mediaBrowser.importAsImageSequence", r.rect, "Import as Image Sequence");
    if r.changed() {
        exec(app, &ctx, "mediaBrowser.settings", json!({"importAsImageSequence": seq}));
    }
}

// ------------------------------------------------------------------------------------ tree

pub(super) fn toggle(app: &mut TomaApp, path: &str, open: bool) {
    let e = &mut app.ui.media_browser.expanded;
    if open {
        e.retain(|p| p != path);
    } else {
        e.push(path.to_string());
    }
}

/// The menu of a folder at the left.
pub(super) fn folder_menu(app: &mut TomaApp, ui: &mut egui::Ui, path: &str, recent: bool) {
    let ctx = ui.ctx().clone();
    let fav = app.session.prefs.media_browser.favorites.iter().any(|f| f == path);
    let label = if fav { tl!("Remove from Favorites") } else { tl!("Add to Favorites") };
    let b = ui.press(label);
    app.auto.add("mediaBrowser.treeMenu.favorite", b.rect, label);
    if b.clicked() {
        exec(app, &ctx, "mediaBrowser.favorite", json!({"path": path, "remove": fav}));
        ui.close();
    }
    if ui.press(tl!("Import")).clicked() {
        exec(app, &ctx, "mediaBrowser.import", json!({"paths": [path]}));
        ui.close();
    }
    if recent && ui.press(tl!("Clear Recent Directories")).clicked() {
        exec(app, &ctx, "mediaBrowser.clearRecent", json!({}));
        ui.close();
    }
}

// ------------------------------------------------------------------------------------ entries

/// Select the entry that was clicked, with the modifiers held.
pub(super) fn select_entry(app: &mut TomaApp, ui: &egui::Ui, e: &Entry, entries: &[Entry]) {
    let mods = crate::panels::project_views::click_modifiers(ui);
    let mut sel = app.session.browser.selection.clone();
    if mods.command {
        if let Some(p) = sel.iter().position(|x| *x == e.path) {
            sel.remove(p);
        } else {
            sel.push(e.path.clone());
        }
    } else if mods.shift && !sel.is_empty() {
        let a = entries.iter().position(|x| Some(&x.path) == sel.first()).unwrap_or(0);
        let b = entries.iter().position(|x| x.path == e.path).unwrap_or(0);
        sel = entries[a.min(b)..=a.max(b)].iter().map(|x| x.path.clone()).collect();
    } else {
        sel = vec![e.path.clone()];
    }
    exec(app, ui.ctx(), "mediaBrowser.select", json!({"paths": sel}));
}

/// Go into a folder, import a project or captions, or show a file in the Source monitor.
pub(super) fn open_entry(app: &mut TomaApp, ctx: &egui::Context, e: &Entry) {
    if e.is_dir {
        exec(app, ctx, "mediaBrowser.navigate", json!({"path": e.path}));
        refresh(ctx);
    } else if matches!(e.kind, "project" | "caption") {
        exec(app, ctx, "mediaBrowser.import", json!({"paths": [e.path]}));
    } else {
        exec(app, ctx, "mediaBrowser.openInSource", json!({"path": e.path}));
    }
}

/// The menu of an entry, over those selected with it.
pub(super) fn entry_menu(app: &mut TomaApp, ui: &mut egui::Ui, e: &Entry) {
    let ctx = ui.ctx().clone();
    let paths: Vec<String> = if app.session.browser.selection.contains(&e.path) { app.session.browser.selection.clone() } else { vec![e.path.clone()] };
    let b = ui.press(tl!("Import"));
    app.auto.add("mediaBrowser.entryMenu.import", b.rect, "Import");
    if b.clicked() {
        exec(app, &ctx, "mediaBrowser.import", json!({"paths": paths, "imageSequence": false}));
        ui.close();
    }
    if !e.is_dir {
        let b = ui.press(tl!("Open In Source Monitor"));
        app.auto.add("mediaBrowser.entryMenu.openInSource", b.rect, "Open In Source Monitor");
        if b.clicked() {
            exec(app, &ctx, "mediaBrowser.openInSource", json!({"path": e.path}));
            ui.close();
        }
    }
    if e.numbered {
        let b = ui.press(tl!("Import as Image Sequence"));
        app.auto.add("mediaBrowser.entryMenu.importSequence", b.rect, "Import as Image Sequence");
        if b.clicked() {
            exec(app, &ctx, "mediaBrowser.import", json!({"paths": [e.path], "imageSequence": true}));
            ui.close();
        }
    }
    if e.is_dir {
        let fav = app.session.prefs.media_browser.favorites.contains(&e.path);
        if ui.press(if fav { tl!("Remove from Favorites") } else { tl!("Add to Favorites") }).clicked() {
            exec(app, &ctx, "mediaBrowser.favorite", json!({"path": e.path, "remove": fav}));
            ui.close();
        }
    }
    if ui.press(tl!("Reveal in Finder")).clicked() {
        let _ = crate::panels::menu_dialogs::open_path(app, &ctx, &e.path, true);
        ui.close();
    }
}

/// Dragging a file imports it (the selection when the file is in it) and carries its items, so
/// the Project panel, Timeline and monitors accept them; a drop elsewhere undoes the import.
pub(super) fn start_file_drag(app: &mut TomaApp, ui: &egui::Ui, e: &Entry) {
    let paths: Vec<String> = if app.session.browser.selection.contains(&e.path) { app.session.browser.selection.clone() } else { vec![e.path.clone()] };
    // files already in the project are dragged as they are; only the others are imported
    let known: Vec<ItemId> = paths.iter().filter_map(|p| mb::item_for_path(&app.session, p)).collect();
    let fresh: Vec<String> = paths.iter().filter(|p| mb::item_for_path(&app.session, p).is_none()).cloned().collect();
    let before = app.session.history.undo.len();
    let mut items: Vec<u64> = Vec::new();
    if !fresh.is_empty() {
        let Ok(r) = app.session.execute("mediaBrowser.import", json!({"paths": fresh})) else { return };
        items = r["items"].as_array().map(|a| a.iter().filter_map(Value::as_u64).collect()).unwrap_or_default();
    }
    let all = file_drag_items(&known, &items);
    let Some(first) = all.first().copied() else { return };
    // the drop targets place the whole Project selection when the dragged item is one of it
    if all.len() > 1 {
        app.session.state.project_selection = all;
    }
    crate::panels::start_drag_item(ui, first);
    if !items.is_empty() {
        let pos = ui.ctx().pointer_latest_pos().unwrap_or_default();
        let after = app.session.history.undo.len();
        with_cache(ui.ctx(), |c| c.drag = Some((items, after.max(before), pos)));
    }
}

/// Every item a Media Browser drag carries: the selected files already in the project, then the newly imported ones.
fn file_drag_items(known: &[ItemId], imported: &[u64]) -> Vec<ItemId> {
    known.iter().copied().chain(imported.iter().map(|i| ItemId(*i))).collect()
}

/// After a file drag ends: keep the import when it landed on a panel that takes items.
fn finish_drag(app: &mut TomaApp, ui: &egui::Ui) {
    let Some((items, hist, _)) = with_cache(ui.ctx(), |c| c.drag.clone()) else { return };
    if crate::panels::dragged_project_item(ui).is_some() {
        if let Some(p) = ui.ctx().pointer_latest_pos() {
            with_cache(ui.ctx(), |c| {
                if let Some(d) = c.drag.as_mut() {
                    d.2 = p;
                }
            });
        }
        return;
    }
    let pos = with_cache(ui.ctx(), |c| c.drag.take().map(|d| d.2)).unwrap_or_default();
    let targets = ["panel.Project", "panel.Timeline", "panel.Source", "panel.Program"];
    // a drag cancelled with Escape (#580) landed nowhere, wherever the pointer is
    let landed = !crate::panels::drag_cancelled(ui)
        && targets.iter().any(|t| app.auto.find(t).is_some_and(|e| Rect::from_min_size(pos2(e.rect[0], e.rect[1]), vec2(e.rect[2], e.rect[3])).contains(pos)));
    let used_elsewhere = app.session.history.undo.len() > hist;
    if !landed && !used_elsewhere && items.iter().all(|i| app.session.project.item(ItemId(*i)).is_some()) {
        // dropped nowhere: take the import back
        let _ = app.session.execute("edit.undo", json!({}));
    }
}

/// A preview item for a file's thumbnail (files not in the project), or the project item.
fn preview_item(app: &mut TomaApp, ctx: &egui::Context, e: &Entry) -> Option<(Arc<Project>, ItemId, toma_time::Tick, toma_time::FrameRate, u32)> {
    if let Some(i) = mb::item_for_path(&app.session, &e.path) {
        let it = app.session.project.item(i)?;
        let w = it.as_media()?.info.video.as_ref()?.width;
        return Some((app.session.project.clone(), i, it.duration(), it.frame_rate(), w));
    }
    let info = app.session.browser.probes.get(&e.path).cloned().flatten()?;
    let v = info.video.as_ref()?;
    let (rate, w, dur) = (v.frame_rate, v.width, info.duration);
    let (proj, id) = with_cache(ctx, |c| {
        let n = c.preview_ids.len() as u64;
        let id = *c.preview_ids.entry(e.path.clone()).or_insert(PREVIEW_BASE + n);
        if c.preview.item(ItemId(id)).is_none() {
            let mut p = (*c.preview).clone();
            p.items.insert(
                ItemId(id),
                ProjectItem {
                    custom_label_color: None,
                    id: ItemId(id),
                    name: e.name.clone(),
                    label: Label::Iris,
                    kind: ItemKind::Media(Box::new(MediaClip {
                        media: MediaRef::File { path: e.path.clone() },
                        info: info.clone(),
                        interpret: Default::default(),
                        mark_in: None,
                        mark_out: None,
                        markers: vec![],
                        offline: false,
                        proxy: None,
                        identity: None,
                    })),
                    metadata: Default::default(),
                    created: 0,
                    split: Default::default(),
                },
            );
            c.preview = Arc::new(p);
        }
        (c.preview.clone(), ItemId(id))
    });
    Some((proj, id, dur, rate, w))
}

/// The picture of a file `frac` into it, once it is made.
pub(super) fn preview(app: &mut TomaApp, ctx: &egui::Context, e: &Entry, wide: f32, frac: f32) -> Option<(FrameKey, Arc<Rgba>)> {
    let (proj, id, dur, rate, src_w) = preview_item(app, ctx, e)?;
    let t = toma_time::Tick((dur.0 as f64 * frac as f64) as i64);
    let frame = rate.frame_at(crate::panels::project::quantize(t));
    let width = (wide as u32).clamp(96, 320);
    let rev = if proj.item(id).is_some() && id.0 < PREVIEW_BASE { app.item_revision(id) } else { 0 };
    let key = FrameKey { target: Target::Item(id), frame, size: width, revision: rev, draft: false };
    let made = app.frames.get(&key);
    if made.is_none() {
        app.frames.request(key, rate.tick_of(frame), width as f32 / src_w.max(1) as f32, &proj, 40);
    }
    made.map(|img| (key, img))
}

// ------------------------------------------------------------------------------------ menu, dialog

/// The Media Browser's ≡ menu. Returns true to close it.
pub fn panel_menu(app: &mut TomaApp, ui: &mut egui::Ui) -> bool {
    let ctx = ui.ctx().clone();
    let prefs = app.session.prefs.media_browser.clone();
    let dir = mb::current_dir(&app.session);
    let has_sel = !app.session.browser.selection.is_empty();
    let mut close = false;
    let item = |app: &mut TomaApp, ui: &mut egui::Ui, id: &str, label: &str, enabled: bool, checked: Option<bool>, shortcut: &str| -> bool {
        let b = match checked {
            Some(c) => crate::own::Button::choice(c, label),
            None => crate::own::Button::new(label),
        };
        let r = ui.add_enabled(enabled, b.shortcut_text(shortcut));
        app.auto.add(&format!("mediaBrowser.menu.{id}"), r.rect, label);
        r.clicked()
    };
    if item(app, ui, "editColumns", tl!("Edit Columns…"), true, None, "") {
        app.ui.media_browser.edit_columns = Some(prefs.columns.clone());
        close = true;
    }
    if item(app, ui, "importAsImageSequence", tl!("Import as Image Sequence"), true, Some(prefs.import_as_image_sequence), "") {
        exec(app, &ctx, "mediaBrowser.settings", json!({"importAsImageSequence": !prefs.import_as_image_sequence}));
        close = true;
    }
    if item(app, ui, "hoverScrub", tl!("Hover Scrub"), true, Some(prefs.hover_scrub), "") {
        exec(app, &ctx, "mediaBrowser.settings", json!({"hoverScrub": !prefs.hover_scrub}));
        close = true;
    }
    item(app, ui, "newPanel", tl!("New Media Browser Panel"), false, None, "");
    let mprefs = app.session.prefs.media.clone();
    if item(app, ui, "createFolderForImportedProjects", tl!("Create Folder For Imported Projects"), true, Some(mprefs.create_folder_for_imported_projects), "")
    {
        let mut p = app.session.prefs.clone();
        p.media.create_folder_for_imported_projects = !mprefs.create_folder_for_imported_projects;
        let _ = app.session.set_prefs(p);
        close = true;
    }
    if item(app, ui, "allowDuplicateMedia", tl!("Allow Duplicate Media During Project Import"), true, Some(mprefs.allow_duplicate_media), "") {
        let mut p = app.session.prefs.clone();
        p.media.allow_duplicate_media = !mprefs.allow_duplicate_media;
        let _ = app.session.set_prefs(p);
        close = true;
    }
    if item(app, ui, "refresh", tl!("Refresh"), true, None, "") {
        refresh(&ctx);
        app.session.browser.probes.clear();
        close = true;
    }
    ui.separator();
    let fav = prefs.favorites.contains(&dir);
    if item(app, ui, "favorite", if fav { tl!("Remove from Favorites") } else { tl!("Add to Favorites") }, true, None, "") {
        exec(app, &ctx, "mediaBrowser.favorite", json!({"remove": fav}));
        close = true;
    }
    if item(app, ui, "clearRecent", tl!("Clear Recent Directories"), !prefs.recent.is_empty(), None, "") {
        exec(app, &ctx, "mediaBrowser.clearRecent", json!({}));
        close = true;
    }
    if item(app, ui, "import", tl!("Import"), has_sel, None, "") {
        exec(app, &ctx, "mediaBrowser.import", json!({}));
        close = true;
    }
    if item(app, ui, "openInSource", tl!("Open In Source Monitor"), has_sel, None, "Shift+O") {
        exec(app, &ctx, "mediaBrowser.openInSource", json!({}));
        close = true;
    }
    close
}

/// Edit Columns… dialog.
pub fn dialogs(app: &mut TomaApp, ctx: &egui::Context) {
    let Some(mut cols) = app.ui.media_browser.edit_columns.clone() else { return };
    let mut close = false;
    let mut ok = false;
    egui::Window::new(tl!("Edit Columns"))
        // NDL: its own header (the title and the round close button) instead of egui's title bar.
        .title_bar(false)
        .id(egui::Id::unique("mb-edit-columns"))
        .collapsible(false)
        .resizable(false)
        .pivot(Align2::CENTER_CENTER)
        .default_pos(crate::widgets::dialog_center(ctx))
        .show(ctx, |ui| {
            if crate::widgets::dialog_header(ui, &app.tokens, &*tl!("Edit Columns")) {
                close = true;
            }
            let mut mv: Option<(usize, isize)> = None;
            for c in mb::ALL_COLUMNS {
                ui.horizontal(|ui| {
                    let mut on = cols.iter().any(|x| x == c);
                    let r = ui.add_enabled(c != "Name", crate::own::Check::new(&mut on, crate::i18n::t(c)));
                    app.auto.add(&format!("mediaBrowser.columns.{c}"), r.rect, c);
                    if r.changed() {
                        if on {
                            cols.push(c.to_string());
                        } else {
                            cols.retain(|x| x != c);
                        }
                    }
                    if let Some(i) = cols.iter().position(|x| x == c).filter(|i| *i > 0) {
                        if ui.add_enabled(i > 1, crate::own::Button::new("▲").small()).clicked() {
                            mv = Some((i, -1));
                        }
                        if ui.add_enabled(i + 1 < cols.len(), crate::own::Button::new("▼").small()).clicked() {
                            mv = Some((i, 1));
                        }
                    }
                });
            }
            if let Some((i, d)) = mv {
                cols.swap(i, (i as isize + d) as usize);
            }
            ui.separator();
            crate::widgets::dialog_buttons(ui, |ui| {
                let r = ui.press(tl!("Cancel"));
                app.auto.add("mediaBrowser.columns.cancel", r.rect, "Cancel");
                close |= r.clicked();
                let r = ui.add(crate::widgets::primary_button(tl!("OK"), &app.tokens));
                app.auto.add("mediaBrowser.columns.ok", r.rect, "OK");
                ok = r.clicked();
            });
        });
    if ok {
        let r = app.session.execute("mediaBrowser.settings", json!({"columns": cols}));
        if let Err(e) = r {
            app.ui.status = e.to_string();
        }
        close = true;
    }
    app.ui.media_browser.edit_columns = if close || crate::widgets::escape_closes(ctx) { None } else { Some(cols) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dragging_several_files_carries_all_of_them() {
        let all = file_drag_items(&[ItemId(7)], &[11, 12]);
        assert_eq!(all, vec![ItemId(7), ItemId(11), ItemId(12)]);
        assert_eq!(file_drag_items(&[], &[3]), vec![ItemId(3)]);
        assert!(file_drag_items(&[], &[]).is_empty());
    }
}

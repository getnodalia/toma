//! The Media Browser's folders at its left and its list of files, drawn by Nodui.

use std::rc::Rc;

use egui::{Rect, pos2, vec2};
use nodui_kit_core::view::ItemAction;
use serde_json::{Value, json};
use toma_engine::media_browser::{self as mb, Entry};
use toma_media::MediaInfo;

use super::media_browser::{PROBE_POLL, entry_menu, exec, folder_menu, listing, open_entry, refresh, select_entry, start_file_drag, toggle};
use super::rows::{Cell, Heading, Headings, Look, Row, Rows, whole_name};
use crate::TomaApp;
use crate::icons::{self, Icon};
use crate::own::color;

const HEIGHT: f32 = 24.0;
const FONT: f32 = 12.0;
/// Before the first column of the files.
const LEAD: f32 = 4.0;
/// From the start of a row to the middle of its icon, and to its name.
const ICON: f32 = 13.0;
const NAME: f32 = 26.0;
/// How far a folder is to the right of the one it is in.
const STEP: f32 = 12.0;
const HEAD: f32 = 22.0;

/// The two lists on screen, kept between passes.
#[derive(Default)]
pub(crate) struct BrowserLists {
    files: Option<Rows>,
    folders: Option<Rows>,
}

/// What a column says about an entry.
fn words(e: &Entry, column: &str, info: Option<&MediaInfo>) -> String {
    let text = mb::column_text(e, column, info);
    if column == "Media Type" { crate::i18n::t(&text).to_owned() } else { text }
}

fn icon_of(kind: &str) -> Icon {
    match kind {
        "folder" => Icon::Folder,
        "audio" => Icon::Audio,
        "image" => Icon::Image,
        "video" => Icon::Film,
        "caption" => Icon::Captions,
        _ => Icon::Sequence,
    }
}

/// What a file is, for the columns that need it read.
fn read(app: &mut TomaApp, ui: &egui::Ui, e: &Entry) -> Option<MediaInfo> {
    let info = mb::probe_background(&mut app.session, &e.path);
    if info.is_none() {
        ui.ctx().request_repaint_after(PROBE_POLL);
    }
    info.flatten()
}

pub(super) fn files(app: &mut TomaApp, ui: &mut egui::Ui, r: Rect, entries: &[Entry], columns: &[String]) {
    let t = app.tokens;
    let columns = widths(app, columns);
    let head = Rect::from_min_size(r.min, vec2(r.width(), HEAD));
    let body = Rect::from_min_max(pos2(r.min.x, head.max.y), r.max);
    let look = Look { tokens: t, font: FONT, height: HEIGHT, lead: LEAD };
    let mut rows = Rows::made(look, app.browser_lists.files.take());
    let probes = ["Frame Rate", "Media Duration", "Video Info", "Audio Info", "Video Codec", "Audio Codec"];
    let probes = columns.iter().any(|(c, _)| probes.contains(&c.as_str()));
    let visible = rows.visible(entries.len(), body.height());
    for i in visible.clone() {
        let Some(e) = entries.get(i) else { continue };
        let info = if probes && !e.is_dir { read(app, ui, e) } else { None };
        let cells = columns.iter().skip(1).map(|(c, _)| Cell { text: Rc::from(words(e, c, info.as_ref())), chip: None }).collect();
        let chosen = app.session.browser.selection.contains(&e.path);
        rows.set(i, Row { chosen, name: Rc::from(e.name.as_str()), at: NAME, free: 4.0, ink: color(t.text), cells, ..Row::default() });
    }
    let wide: Vec<f32> = columns.iter().map(|c| c.1).collect();
    let shown = rows.show(ui, egui::Id::unique("mb-files"), body, entries.len(), &wide);
    let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(body).id_salt("mb-list"));
    inside.set_clip_rect(body.intersect(ui.clip_rect()));
    for (i, e) in entries.iter().enumerate() {
        let row = shown.row(i);
        app.auto.add(&format!("mediaBrowser.entry.{}", e.name), row.intersect(inside.clip_rect()), &e.name);
        if visible.contains(&i) {
            let icon = Rect::from_center_size(pos2(row.min.x + ICON, row.center().y), vec2(14.0, 14.0));
            icons::paint(inside.painter(), icon, icon_of(e.kind), if e.is_dir { t.hot_text } else { t.icon });
            let name = Rect::from_min_max(pos2(row.min.x + NAME, row.min.y), pos2(row.min.x + LEAD + wide.first().copied().unwrap_or(0.0) - 4.0, row.max.y));
            whole_name(&inside, egui::Id::unique(("mb-row-name", &e.path)), &e.name, name, FONT);
        }
    }
    for (i, action) in &shown.done {
        let Some(e) = entries.get(*i) else { continue };
        match action {
            ItemAction::Menu { .. } => rows.menu = Some(*i),
            ItemAction::Drag { .. } if !e.is_dir => start_file_drag(app, ui, e),
            ItemAction::Drag { .. } => {}
            ItemAction::Click { times, .. } => {
                select_entry(app, ui, e, entries);
                if *times == 2 {
                    open_entry(app, ui.ctx(), e);
                }
            }
        }
    }
    if shown.response.clicked() && !shown.under(shown.response.interact_pointer_pos()) {
        exec(app, ui.ctx(), "mediaBrowser.select", json!({"paths": []}));
    }
    if let Some(e) = rows.menu.and_then(|i| entries.get(i)) {
        shown.response.context_menu(|ui| entry_menu(app, ui, e));
    }
    headings(app, ui, head, &columns, shown.origin.x + LEAD);
    app.browser_lists.files = Some(rows);
}

/// The columns and how wide they are.
fn widths(app: &TomaApp, columns: &[String]) -> Vec<(String, f32)> {
    let saved = &app.session.prefs.media_browser.column_widths;
    let drag = &app.ui.media_browser.column_drag;
    let width = |c: &String| match drag {
        Some((d, w)) if d == c => *w,
        // a hand-edited preferences file never went through the command's clamp
        _ => saved.get(c).map_or(if c == "Name" { 220.0 } else { 110.0 }, |w| w.clamp(30.0, 800.0)),
    };
    columns.iter().map(|c| (c.clone(), width(c))).collect()
}

fn headings(app: &mut TomaApp, ui: &mut egui::Ui, r: Rect, columns: &[(String, f32)], start: f32) {
    let headings = Headings { pre: "mediaBrowser", columns, sort: None, font: FONT, menu: tl!("Edit Columns…") };
    let mut drag = app.ui.media_browser.column_drag.take();
    let done = headings.show(app, ui, r, start, &mut drag);
    app.ui.media_browser.column_drag = drag;
    match done {
        Some(Heading::Resized(name, width)) => {
            exec(app, ui.ctx(), "mediaBrowser.settings", json!({"columnWidths": {name: width}}));
        }
        Some(Heading::Menu) => app.ui.media_browser.edit_columns = Some(columns.iter().map(|c| c.0.clone()).collect()),
        Some(Heading::Sort(_)) | None => {}
    }
}

/// A row at the left.
enum Line {
    Title { key: &'static str, words: &'static str },
    Nothing,
    Folder(Folder),
}

struct Folder {
    name: String,
    path: String,
    icon: Icon,
    depth: usize,
    /// The part of the list it is in.
    part: &'static str,
    /// Whether it opens, and whether it is open.
    opens: bool,
    open: bool,
}

fn within(app: &TomaApp, ctx: &egui::Context, folder: Folder, into: &mut Vec<Line>) {
    let (path, depth, part, open) = (folder.path.clone(), folder.depth, folder.part, folder.opens && folder.open);
    into.push(Line::Folder(folder));
    if !open {
        return;
    }
    let inside = listing(app, ctx, &path, "all").unwrap_or_default();
    for e in inside.iter().filter(|e| e.is_dir) {
        let open = app.ui.media_browser.expanded.contains(&e.path);
        let folder = Folder { name: e.name.clone(), path: e.path.clone(), icon: Icon::Folder, depth: depth + 1, part, opens: true, open };
        within(app, ctx, folder, into);
    }
}

fn lines(app: &mut TomaApp, ctx: &egui::Context) -> Vec<Line> {
    let roots = app.session.execute("mediaBrowser.roots", json!({})).unwrap_or_default();
    let parts = [
        ("favorites", tl!("Favorites"), Icon::Star),
        ("localDrives", tl!("Local Drives"), Icon::Drive),
        ("network", tl!("Network"), Icon::Network),
        ("recent", tl!("Recent Directories"), Icon::Clock),
    ];
    let mut all = Vec::new();
    for (part, words, icon) in parts {
        all.push(Line::Title { key: part, words });
        let folders = roots.get(part).and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
        if folders.is_empty() {
            all.push(Line::Nothing);
        }
        for f in folders {
            let text = |key: &str| f.get(key).and_then(Value::as_str).map(str::to_owned);
            let (Some(name), Some(path)) = (text("name"), text("path")) else { continue };
            let open = app.ui.media_browser.expanded.contains(&path);
            within(app, ctx, Folder { name, path, icon, depth: 0, part, opens: part != "recent", open }, &mut all);
        }
    }
    all
}

/// The favourite folders, the drives, the network and the folders gone to of late; and those in them.
pub(super) fn folders(app: &mut TomaApp, ui: &mut egui::Ui, r: Rect, dir: &str) {
    let t = app.tokens;
    let all = lines(app, ui.ctx());
    let mut rows = Rows::made(Look { tokens: t, font: FONT - 0.5, height: HEIGHT, lead: 0.0 }, app.browser_lists.folders.take());
    let visible = rows.visible(all.len(), r.height());
    for i in visible.clone() {
        let row = |name: &str, at, ink| Row { name: Rc::from(name), at, free: 4.0, ink: color(ink), ..Row::default() };
        let row = match all.get(i) {
            Some(Line::Title { words, .. }) => Row { still: true, ..row(words, 10.0, t.text_dim) },
            Some(Line::Nothing) => Row { still: true, ..row(tl!("  (none)").trim_start(), 22.0, t.text_faint) },
            Some(Line::Folder(f)) => Row { chosen: f.path == dir, ..row(&f.name, start(f) + 30.0, t.text) },
            None => continue,
        };
        rows.set(i, row);
    }
    let shown = rows.show(ui, egui::Id::unique("mb-folders"), r, all.len(), &[r.width() - 8.0]);
    let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(r).id_salt("mb-tree"));
    inside.set_clip_rect(r.intersect(ui.clip_rect()));
    for (i, line) in all.iter().enumerate() {
        let row = shown.row(i);
        match line {
            Line::Title { key, words } => app.auto.add(&format!("mediaBrowser.tree.{key}"), row, words),
            Line::Nothing => {}
            Line::Folder(f) => {
                let id = if f.depth == 0 { format!("mediaBrowser.tree.{}.{}", f.part, f.name) } else { format!("mediaBrowser.tree.dir.{}", f.path) };
                app.auto.add(&id, row, &f.name);
                if visible.contains(&i) {
                    show_folder(app, &inside, f, row);
                }
            }
        }
    }
    for (i, action) in &shown.done {
        let Some(Line::Folder(f)) = all.get(*i) else { continue };
        match action {
            ItemAction::Menu { .. } => rows.menu = Some(*i),
            ItemAction::Drag { .. } => {}
            ItemAction::Click { at, times, .. } => {
                if f.opens && (at.x < start(f) + 13.0 || *times == 2) {
                    toggle(app, &f.path, f.open);
                } else {
                    exec(app, ui.ctx(), "mediaBrowser.navigate", json!({"path": f.path}));
                    refresh(ui.ctx());
                }
            }
        }
    }
    if let Some(Line::Folder(f)) = rows.menu.and_then(|i| all.get(i)) {
        shown.response.context_menu(|ui| folder_menu(app, ui, &f.path, f.part == "recent"));
    }
    app.browser_lists.folders = Some(rows);
}

fn start(f: &Folder) -> f32 {
    6.0 + f.depth as f32 * STEP
}

fn show_folder(app: &TomaApp, ui: &egui::Ui, f: &Folder, r: Rect) {
    let t = app.tokens;
    let at = |x: f32, side: f32| Rect::from_center_size(pos2(r.min.x + start(f) + x, r.center().y), vec2(side, side));
    if f.opens {
        icons::paint(ui.painter(), at(5.0, 8.0), if f.open { Icon::ChevronDown } else { Icon::ChevronRight }, t.text_dim);
    }
    icons::paint(ui.painter(), at(19.0, 13.0), f.icon, if f.icon == Icon::Folder { t.hot_text } else { t.icon });
    let name = Rect::from_min_max(pos2(r.min.x + start(f) + 30.0, r.min.y), pos2(r.max.x - 12.0, r.max.y));
    whole_name(ui, egui::Id::unique(("mb-folder-name", f.part, &f.path)), &f.name, name, FONT - 0.5);
}

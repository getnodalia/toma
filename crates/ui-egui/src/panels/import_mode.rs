//! Home (the app bar's Home): the Creator Home (`nodalia_theme::creator_start`), with blank sheets
//! in the frame sizes a cut starts from and the recent projects on a tray under them.
//!
//! Automation ids: `import.sheet.<n>` (a blank sheet), `import.file.newProject` (a size of one's
//! own), `import.file.open`, `import.file.openFilmProject` (the sample film), `import.file.import`,
//! `import.file.importDemoFootage`, `import.file.newBarsAndTone` and `import.recent.<n>`.

use egui::{FontFamily, Rect};
use nodalia_theme::creator_start as start;
use serde_json::{Value, json};

use crate::TomaApp;
use crate::state::Mode;
use crate::theme::Tokens;

/// The buttons beside Open on the tray: the sample film and the other sources media comes from.
const EXTRAS: [&str; 4] = ["file.openFilmProject", "file.import", "file.importDemoFootage", "file.newBarsAndTone"];

/// Recent projects shown on Home, as in File ▸ Open Recent.
const RECENT_CARDS: usize = 8;

pub fn show(app: &mut TomaApp, ui: &mut egui::Ui, rect: Rect) {
    let paths: Vec<String> = app.session.prefs.general.recent_projects.iter().take(RECENT_CARDS).cloned().collect();
    let names: Vec<String> = paths.iter().map(|p| crate::menus::recent_name(p)).collect();
    let thumbnails = app.session.prefs.general.show_recent_thumbnails && cfg!(not(target_arch = "wasm32"));
    app.recent_thumbs.set_enabled(thumbnails);
    let menu = [tl!("Clear Recent Files")];
    let recents: Vec<start::Work> = paths
        .iter()
        .zip(&names)
        .map(|(path, name)| start::Work {
            title: name,
            path,
            thumb: if thumbnails { app.recent_thumbs.get(ui.ctx(), path) } else { None },
            size: Some(egui::vec2(16.0, 9.0)),
            menu: &menu,
            ..start::Work::default()
        })
        .collect();

    // The frame sizes a new sequence starts at.
    let sizes = [("HD", 1920, 1080), ("4K UHD", 3840, 2160), ("DCI 4K", 4096, 2160), (tl!("Vertical"), 1080, 1920), (tl!("Square"), 1080, 1080)];
    let details = sizes.map(|(_, w, h)| format!("{w} × {h}"));
    let sheets: Vec<start::Sheet> = sizes.iter().zip(&details).map(|(&(name, w, h), detail)| start::Sheet { name, detail, size: (w, h) }).collect();

    let words = start::words(crate::i18n::current().code());
    let shelves = [start::Shelf { title: "", works: &recents, empty: tl!("Drop files or folders anywhere in the window.") }];
    let extras = [tl!("Sample film"), tl!("Import media"), tl!("Demo footage"), tl!("Bars and Tone")];
    let page = start::Home { words, kind: start::Kind::Video, sheets: &sheets, custom: true, shelves: &shelves, extras: &extras };
    let mut state = std::mem::take(&mut app.home_start);
    let picked = start::view(ui, &style(&app.tokens), crate::theme::TOMA, rect, &page, &mut state);

    for &(spot, r) in state.spots() {
        let named = match spot {
            start::Pick::Sheet(i) => sheets.get(i).map(|s| (format!("import.sheet.{i}"), s.name)),
            start::Pick::Custom => Some(("import.file.newProject".to_string(), words.custom)),
            start::Pick::Open => Some(("import.file.open".to_string(), words.open)),
            start::Pick::Extra(i) => EXTRAS.get(i).zip(extras.get(i)).map(|(cmd, label)| (format!("import.{cmd}"), *label)),
            start::Pick::Work { index, .. } => names.get(index).map(|n| (format!("import.recent.{index}"), n.as_str())),
            start::Pick::Menu { .. } => None,
        };
        if let Some((id, label)) = named {
            app.auto.add(&id, r, label);
        }
    }
    app.home_start = state;

    let ctx = ui.ctx().clone();
    match picked {
        Some(start::Pick::Sheet(i)) => {
            if let Some(s) = sheets.get(i) {
                new_project(app, &ctx, Some(s.size));
            }
        }
        Some(start::Pick::Custom) => new_project(app, &ctx, None),
        Some(start::Pick::Open) => {
            run(app, &ctx, "file.open", json!({}));
        }
        Some(start::Pick::Extra(i)) => {
            if let Some(cmd) = EXTRAS.get(i) {
                run(app, &ctx, cmd, json!({}));
                app.ui.mode = Mode::Edit;
            }
        }
        Some(start::Pick::Work { index, .. }) => {
            if let Some(path) = paths.get(index) {
                open_recent(app, &ctx, path);
            }
        }
        // The one row of a recent project's menu.
        Some(start::Pick::Menu { .. }) => {
            run(app, &ctx, "file.clearRecent", json!({}));
        }
        None => {}
    }
}

/// The Home's colours and fonts, on the window behind the panels.
fn style(t: &Tokens) -> nodalia_theme::shell::Style {
    let mut colors = nodalia_theme::shell::Colors::new(t.dark(), crate::theme::TOMA);
    colors.bg = nodalia_theme::Rgba::new(t.app_bg.r(), t.app_bg.g(), t.app_bg.b(), 255);
    nodalia_theme::shell::Style::new(colors).strong_family(FontFamily::Name("semibold".into())).medium_family(FontFamily::Name("medium".into()))
}

/// Run a command, saying in the status bar why when it fails. Returns whether it ran.
fn run(app: &mut TomaApp, ctx: &egui::Context, cmd: &str, params: Value) -> bool {
    match crate::menus::invoke(app, ctx, cmd, params) {
        Ok(_) => true,
        Err(e) => {
            app.ui.status = e;
            false
        }
    }
}

/// A blank sheet was picked: unsaved changes are asked about first, then the new project starts.
fn new_project(app: &mut TomaApp, ctx: &egui::Context, size: Option<(u32, u32)>) {
    if !crate::panels::clip_dialogs::ask_before_new(app, size) {
        start_project(app, ctx, size);
    }
}

/// Replace the open project with a new one holding a sequence of `size`; without a size, New
/// Sequence asks for its settings.
pub(crate) fn start_project(app: &mut TomaApp, ctx: &egui::Context, size: Option<(u32, u32)>) {
    if !run(app, ctx, "file.newProject", json!({})) {
        return;
    }
    app.ui.mode = Mode::Edit;
    match size {
        Some((width, height)) => {
            run(app, ctx, "file.newSequence", json!({"width": width, "height": height}));
        }
        None => crate::panels::sequence_settings::open_new(app, None),
    }
}

/// A recent project was picked.
fn open_recent(app: &mut TomaApp, ctx: &egui::Context, path: &str) {
    // unsaved changes: Save / Don't Save / Cancel first, asked over the project they were made in;
    // Home switches to Edit once the chosen project opens, and stays after Cancel
    if crate::panels::clip_dialogs::ask_before_open(app, path).is_some() {
        if let Some(info) = app.ui.clip_dialog.as_mut().and_then(|d| d.info.as_object_mut()) {
            info.insert("editAfterOpen".into(), json!(true));
        }
    } else if run(app, ctx, "file.open", json!({"path": path})) {
        app.ui.mode = Mode::Edit;
    }
}

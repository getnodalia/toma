//! The thumbnails of the Media Browser, drawn by Nodui: the files and folders of a folder as cards.

use std::rc::Rc;

use egui::{Rect, vec2};
use nodui_kit_core::view::ItemAction;
use serde_json::json;
use toma_engine::media_browser::{self as mb, Entry};

use super::cards::{About, Card, MadeOf, NAME_H, Panel, REACH, columns, in_view, picture_of, under, whole_name};
use super::media_browser::{PROBE_POLL, entry_menu, exec, open_entry, preview, select_entry, start_file_drag};
use crate::TomaApp;
use crate::icons::{self, Icon};

/// The size of the names, as the cards of the Project panel have it.
const FONT: f32 = 12.0;
/// How far into a clip its picture is, with the pointer elsewhere.
const POSTER: f32 = 0.3;

#[derive(Clone, Debug, PartialEq)]
struct File {
    path: String,
    folder: bool,
}

impl About for File {
    type Place = String;

    fn holds(&self) -> bool {
        self.folder
    }

    fn labelled(&self) -> bool {
        false
    }
}

/// The thumbnails on screen, kept between passes.
#[derive(Default)]
pub(crate) struct BrowserCards(Option<Panel<File>>);

pub(super) fn show(app: &mut TomaApp, ui: &mut egui::Ui, r: Rect, dir: &str, entries: &[Entry]) {
    let size = app.ui.media_browser.thumbnail_drag.unwrap_or(app.session.prefs.media_browser.thumbnail_size);
    let cards = entries.iter().map(|e| File { path: e.path.clone(), folder: e.is_dir }).collect();
    let made_of = MadeOf { cards, tokens: app.tokens, font: FONT, size, columns: columns(r.width(), size) };
    let mut panel = match app.browser_cards.0.take() {
        Some(p) if p.made_of == made_of && p.place == dir => p,
        before => Panel::new(made_of, dir.to_owned(), before),
    };
    for (card, e) in panel.cards.iter().zip(entries) {
        card.face.chosen.set(app.session.browser.selection.contains(&e.path));
        if *card.face.name.get() != *e.name {
            card.face.name.set(Rc::from(e.name.as_str()));
        }
    }
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r).id_salt("mb-thumbs"));
    child.set_clip_rect(r.intersect(ui.clip_rect()));
    let ui = &mut child;
    let (response, places) = panel.show(ui, egui::Id::unique("mb-thumbnails"), r.size());
    app.ui.media_browser.hover = None;
    for ((card, place), e) in panel.cards.iter_mut().zip(&places).zip(entries) {
        show_entry(app, ui, card, picture_of(*place), e);
    }
    if response.secondary_clicked() {
        // over none, unless one says so
        panel.menu = None;
    }
    let find = |f: &File| entries.iter().find(|e| e.path == f.path);
    let done = panel.done.take();
    for (file, action) in done {
        let Some(e) = find(&file) else { continue };
        match action {
            ItemAction::Menu { .. } => panel.menu = Some(file),
            ItemAction::Drag { .. } if !e.is_dir => start_file_drag(app, ui, e),
            ItemAction::Drag { .. } => {}
            ItemAction::Click { times, .. } => {
                select_entry(app, ui, e, entries);
                if times == 2 {
                    open_entry(app, ui.ctx(), e);
                }
            }
        }
    }
    if response.clicked() && !under(&places, response.interact_pointer_pos()) {
        exec(app, ui.ctx(), "mediaBrowser.select", json!({"paths": []}));
    }
    if let Some(e) = panel.menu.as_ref().and_then(find) {
        response.context_menu(|ui| entry_menu(app, ui, e));
    }
    app.browser_cards.0 = Some(panel);
}

fn show_entry(app: &mut TomaApp, ui: &mut egui::Ui, card: &mut Card<File>, r: Rect, e: &Entry) {
    app.auto.add(&format!("mediaBrowser.entry.{}", e.name), r, &e.name);
    if !in_view(ui, card, r) {
        return;
    }
    if e.is_dir {
        let side = r.height() * 0.42;
        icons::paint(ui.painter(), Rect::from_center_size(r.center(), vec2(side, side)), Icon::Folder, app.tokens.text_dim);
    } else {
        show_file(app, ui, card, r, e);
    }
    whole_name(ui, card, ("mb-name", &e.path), r.with_max_y(r.max.y + NAME_H), r.width(), FONT);
}

fn show_file(app: &mut TomaApp, ui: &egui::Ui, card: &mut Card<File>, r: Rect, e: &Entry) {
    if matches!(e.kind, "video" | "image") && mb::probe_background(&mut app.session, &e.path).is_none() {
        ui.ctx().request_repaint_after(PROBE_POLL);
    }
    let along = card.pointer.get().map(|p| ((p.x - REACH) / r.width()).clamp(0.0, 1.0));
    let head = along.filter(|_| app.session.prefs.media_browser.hover_scrub);
    let at = head.unwrap_or(POSTER);
    if along.is_some() {
        app.ui.media_browser.hover = Some((e.path.clone(), at));
    }
    let mut marks = card.face.marks.get();
    marks.head = head;
    card.face.marks.set(marks);
    let Some(picture) = card.pictures.first_mut() else { return };
    if let Some((key, img)) = preview(app, ui.ctx(), e, r.width(), at) {
        picture.set(key, &img);
    }
    let icon = match e.kind {
        "audio" => Icon::Audio,
        "image" => Icon::Image,
        "caption" => Icon::Captions,
        "project" => Icon::Sequence,
        _ => Icon::Film,
    };
    picture.stand_in(ui, icon, r, app.tokens.text_faint);
}

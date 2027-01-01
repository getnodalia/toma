//! Home (the app bar's Home): three ways to start, the recent projects as a grid and, below, the
//! other sources media can come from.

use egui::{Align2, Rect, Sense, pos2, vec2};
use serde_json::json;

use crate::TomaApp;
use crate::icons::Icon;
use crate::theme::Tokens;

/// The widest the page's column gets.
const COLUMN: f32 = 1000.0;
const GAP: f32 = 12.0;

pub fn show(app: &mut TomaApp, ui: &mut egui::Ui, rect: Rect) {
    let width = COLUMN.min(rect.width() - 48.0).max(320.0);
    let mut page = ui.new_child(egui::UiBuilder::new().max_rect(rect).id_salt("home"));
    page.set_clip_rect(rect);
    egui::ScrollArea::vertical().id_salt("home-scroll").auto_shrink([false, false]).show(&mut page, |ui| {
        ui.add_space(rect.height() * 0.06);
        let side = ((ui.available_width() - width) / 2.0).max(0.0);
        ui.horizontal(|ui| {
            ui.add_space(side);
            ui.vertical(|ui| {
                ui.set_width(width);
                ui.label(egui::RichText::new(tl!("What are we cutting?")).font(Tokens::semibold(32.0)).color(app.tokens.text));
                ui.add_space(22.0);
                starts(app, ui, width);
                recent(app, ui, width);
                sources(app, ui);
                ui.add_space(24.0);
            });
        });
    });
}

fn run(app: &mut TomaApp, ctx: &egui::Context, cmd: &str) {
    if let Err(e) = crate::menus::invoke(app, ctx, cmd, json!({})) {
        app.ui.status = e;
    }
}

/// New project, Open and the sample film.
fn starts(app: &mut TomaApp, ui: &mut egui::Ui, width: f32) {
    let t = app.tokens;
    let ctx = ui.ctx().clone();
    let cards = [
        ("import.file.newProject", "file.newProject", Icon::Plus, tl!("New project"), tl!("Start from scratch")),
        ("import.file.open", "file.open", Icon::Folder, tl!("Open project…"), tl!("A project from disk")),
        ("import.file.openFilmProject", "file.openFilmProject", Icon::Play, tl!("Sample film"), tl!("To try Toma")),
    ];
    let each = (width - GAP * 2.0) / 3.0;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = GAP;
        for (id, cmd, icon, title, sub) in cards {
            let (r, resp) = ui.allocate_exact_size(vec2(each, 78.0), Sense::click());
            let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, title));
            app.auto.add(id, r, title);
            let p = ui.painter().with_clip_rect(r);
            p.rect_filled(r, 18.0, if resp.hovered() { t.hover } else { t.panel_bg });
            if resp.has_focus() {
                p.rect_stroke(r, 18.0, egui::Stroke::new(1.5, t.focus), egui::StrokeKind::Inside);
            }
            let disc = Rect::from_min_size(pos2(r.min.x + 18.0, r.center().y - 21.0), vec2(42.0, 42.0));
            p.circle_filled(disc.center(), 21.0, t.text);
            crate::icons::paint(&p, disc.shrink(11.0), icon, t.panel_bg);
            p.text(pos2(disc.max.x + 14.0, r.center().y - 9.0), Align2::LEFT_CENTER, title, Tokens::semibold(14.0), t.text);
            p.text(pos2(disc.max.x + 14.0, r.center().y + 10.0), Align2::LEFT_CENTER, sub, Tokens::ui(11.5), t.text_dim);
            if resp.clicked() {
                run(app, &ctx, cmd);
                if cmd == "file.openFilmProject" {
                    app.ui.mode = crate::state::Mode::Edit;
                }
            }
        }
    });
}

/// The other sources, as quiet capsules; drops anywhere in the window import too.
fn sources(app: &mut TomaApp, ui: &mut egui::Ui) {
    let t = app.tokens;
    let ctx = ui.ctx().clone();
    ui.add_space(32.0);
    ui.label(egui::RichText::new(tl!("Import media")).font(Tokens::semibold(15.0)).color(t.text));
    ui.add_space(4.0);
    ui.label(egui::RichText::new(tl!("Drop files or folders anywhere in the window.")).size(12.5).color(t.text_dim));
    ui.add_space(10.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
        for (cmd, label) in
            [("file.import", tl!("Browse files…")), ("file.importDemoFootage", tl!("Demo footage")), ("file.newBarsAndTone", tl!("Bars and Tone"))]
        {
            let resp = ui.add(crate::own::Button::new(egui::RichText::new(label).size(12.5)).fill(t.panel_bg).corner_radius(16.0).min_size(vec2(0.0, 32.0)));
            app.auto.add(&format!("import.{cmd}"), resp.rect, label);
            if resp.clicked() {
                run(app, &ctx, cmd);
                app.ui.mode = crate::state::Mode::Edit;
            }
        }
    });
}

/// Recent projects shown on Home, as in File ▸ Open Recent.
const RECENT_CARDS: usize = 8;

/// A frame filling `slot`, cut to its rounded corners.
fn paint_frame(ui: &egui::Ui, slot: Rect, texture: egui::TextureId, size: egui::Vec2) {
    let scale = (slot.width() / size.x.max(1.0)).max(slot.height() / size.y.max(1.0));
    let shown = slot.size() / (size.max(vec2(1.0, 1.0)) * scale);
    let uv = Rect::from_center_size(pos2(0.5, 0.5), shown);
    egui::Image::new((texture, slot.size())).uv(uv).corner_radius(14).paint_at(ui, slot);
}

/// Recent projects, newest first, four to a row; a click opens one. Nothing when there are none.
fn recent(app: &mut TomaApp, ui: &mut egui::Ui, width: f32) {
    let paths: Vec<String> = app.session.prefs.general.recent_projects.iter().take(RECENT_CARDS).cloned().collect();
    if paths.is_empty() {
        return;
    }
    let t = app.tokens;
    ui.add_space(36.0);
    ui.label(egui::RichText::new(tl!("Recent projects")).font(Tokens::semibold(15.0)).color(t.text));
    ui.add_space(12.0);
    let mut open = None;
    let thumbnails = app.session.prefs.general.show_recent_thumbnails && cfg!(not(target_arch = "wasm32"));
    app.recent_thumbs.set_enabled(thumbnails);
    let each = (width - GAP * 3.0) / 4.0;
    let picture = vec2(each, each * 9.0 / 16.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(GAP, GAP);
        for (i, path) in paths.iter().enumerate() {
            let (card, resp) = ui.allocate_exact_size(vec2(each, picture.y + 46.0), Sense::click());
            let name = crate::menus::recent_name(path);
            let resp = resp.on_hover_text(path.as_str()).on_hover_cursor(egui::CursorIcon::PointingHand);
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name.as_str()));
            app.auto.add(&format!("import.recent.{i}"), card, &name);
            let p = ui.painter().with_clip_rect(card);
            let slot = Rect::from_min_size(card.min, picture);
            p.rect_filled(slot, 14.0, t.panel_bg);
            match if thumbnails && ui.is_rect_visible(card) { app.recent_thumbs.get(ui.ctx(), path) } else { None } {
                Some((texture, size)) => paint_frame(ui, slot, texture, size),
                None => crate::icons::paint(&p, Rect::from_center_size(slot.center(), vec2(22.0, 22.0)), Icon::Sequence, t.text_dim),
            }
            if resp.hovered() || resp.has_focus() {
                p.rect_stroke(slot, 14.0, egui::Stroke::new(1.5, t.focus), egui::StrokeKind::Inside);
            }
            p.text(pos2(card.min.x + 2.0, slot.max.y + 14.0), Align2::LEFT_CENTER, &name, Tokens::ui(13.0), t.text);
            if let Some(folder) = std::path::Path::new(path).parent() {
                p.text(pos2(card.min.x + 2.0, slot.max.y + 32.0), Align2::LEFT_CENTER, folder.to_string_lossy(), Tokens::ui(11.0), t.text_dim);
            }
            if resp.clicked() {
                open = Some(path.clone());
            }
        }
    });
    if let Some(path) = open {
        let ctx = ui.ctx().clone();
        // unsaved changes: Save / Don't Save / Cancel first, asked over the project they were made in;
        // Home switches to Edit once the chosen project opens, and stays after Cancel
        if crate::panels::clip_dialogs::ask_before_open(app, &path).is_some() {
            if let Some(info) = app.ui.clip_dialog.as_mut().and_then(|d| d.info.as_object_mut()) {
                info.insert("editAfterOpen".into(), json!(true));
            }
        } else if crate::menus::invoke(app, &ctx, "file.open", json!({"path": path})).is_ok() {
            app.ui.mode = crate::state::Mode::Edit;
        }
    }
}

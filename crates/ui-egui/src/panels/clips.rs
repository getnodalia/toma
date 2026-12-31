//! Edit workspace ▸ Media: every clip of the project as large thumbnails, two to a row, with the
//! effects and the title templates one pill away. Bins and metadata stay in the Project panel.
//! Automation ids: `media.tab.<clips|effects|titles>`, `media.import`, `media.item.<id>`.

use egui::{Rect, Sense, pos2, vec2};
use serde_json::json;
use toma_project::ItemKind;

use super::project::{Actions, Inst, View};
use super::project_views::{ItemInteraction, card, item_interactions};
use crate::TomaApp;
use crate::icons::{self, Icon};
use crate::theme::Tokens;
use toma_engine::project_panel::ViewMode;

const HEAD_H: f32 = 34.0;
const GAP: f32 = 14.0;
const NAME_H: f32 = 30.0;
/// From the island's edge to what it holds, under its title.
const MARGIN: f32 = 16.0;

pub fn show(app: &mut TomaApp, ui: &mut egui::Ui, rect: Rect) {
    let head = Rect::from_min_size(rect.min + vec2(MARGIN, 6.0), vec2(rect.width() - 2.0 * MARGIN, HEAD_H - 8.0));
    header(app, ui, head);
    let body = Rect::from_min_max(pos2(rect.min.x, rect.min.y + HEAD_H), rect.max);
    match app.ui.media_tab {
        1 => crate::panels::effects::show(app, ui, body),
        2 => crate::panels::graphics_templates::essential_graphics(app, ui, body),
        _ => grid(app, ui, body),
    }
}

fn header(app: &mut TomaApp, ui: &mut egui::Ui, head: Rect) {
    let t = app.tokens;
    let mut x = head.min.x;
    for (k, key, label) in [(0u8, "clips", tl!("Clips")), (1, "effects", tl!("Effects")), (2, "titles", tl!("Titles"))] {
        let w = ui.painter().layout_no_wrap(label.to_string(), Tokens::ui(12.0), t.text).size().x + 22.0;
        let r = Rect::from_min_size(pos2(x, head.min.y), vec2(w, head.height()));
        let id = format!("media.tab.{key}");
        let resp = ui.interact(r, egui::Id::unique(&id), Sense::click());
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, app.ui.media_tab == k, label));
        crate::widgets::pill_tab(ui.painter(), r, label, app.ui.media_tab == k, resp.hovered(), &t);
        app.auto.add(&id, r, label);
        if resp.clicked() {
            app.ui.media_tab = k;
        }
        x = r.max.x + 4.0;
    }
    let add = Rect::from_center_size(pos2(head.max.x - 13.0, head.center().y), vec2(26.0, 26.0));
    if add.min.x > x {
        let resp = ui.interact(add, egui::Id::unique("media.import"), Sense::click()).on_hover_text(tl!("Import media"));
        ui.painter().circle_filled(add.center(), 13.0, if resp.hovered() { t.hover } else { t.field_bg });
        icons::paint(ui.painter(), add.shrink(6.0), Icon::Plus, t.text);
        app.auto.add("media.import", add, "Import media");
        if resp.clicked()
            && let Err(e) = crate::menus::invoke(app, ui.ctx(), "file.import", json!({}))
        {
            app.ui.status = e;
        }
    }
}

fn grid(app: &mut TomaApp, ui: &mut egui::Ui, rect: Rect) {
    let t = app.tokens;
    let root = app.session.project.root.id;
    let mut ids = Vec::new();
    app.session.project.root.all_items(&mut ids);
    ids.retain(|id| app.session.project.item(*id).is_some_and(|i| !matches!(i.kind, ItemKind::Sequence(_))));
    if ids.is_empty() {
        crate::dock::placeholder(ui, rect, &t, tl!("Import media"));
        return;
    }
    let view = View { inst: Inst::Main, prefix: "media".into(), bin: root, mode: ViewMode::Icon, icon_size: 0.0 };
    let mut actions: Actions = Vec::new();
    let mut body = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink2(vec2(MARGIN, 6.0))).id_salt("media-grid"));
    egui::ScrollArea::vertical().id_salt("media-grid-scroll").auto_shrink([false, false]).show(&mut body, |ui| {
        let width = ui.available_width() - 6.0;
        let columns = ((width + GAP) / 140.0).floor().clamp(1.0, 4.0) as usize;
        let cell_w = ((width - GAP * (columns - 1) as f32) / columns as f32).max(40.0);
        let cell = vec2(cell_w, cell_w * 9.0 / 16.0 + NAME_H);
        let rows = ids.len().div_ceil(columns);
        let (area, _) = ui.allocate_exact_size(vec2(width, rows as f32 * (cell.y + GAP)), Sense::hover());
        for (i, id) in ids.iter().enumerate() {
            let min = area.min + vec2((i % columns) as f32 * (cell.x + GAP), (i / columns) as f32 * (cell.y + GAP) + 6.0);
            let r = Rect::from_min_size(min, cell);
            if !ui.is_rect_visible(r) {
                continue;
            }
            let Some(kind) = app.session.project.item(*id).map(|x| x.kind.clone()) else { continue };
            if let Some(resp) = card(app, ui, r, *id, &view.prefix, true, false, Sense::click_and_drag()) {
                item_interactions(
                    app,
                    ui,
                    &mut actions,
                    ItemInteraction { view: &view, response: &resp, item: *id, kind: &kind, allow_drag: true, allow_menu: true },
                );
            }
        }
    });
    for (cmd, p) in actions {
        if let Err(e) = crate::menus::invoke(app, ui.ctx(), &cmd, p) {
            app.ui.status = e;
        }
    }
}

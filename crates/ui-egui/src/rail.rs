//! The icon rail at the left of the editing workspace: one button per kind of material (media,
//! effects, titles, sound, colour), drawn like the Creator suite's Home rail. A button shows its
//! panel wherever the layout keeps it; it adds no panel of its own.

use egui::{Align2, Rect, Sense, pos2, vec2};

use crate::TomaApp;
use crate::dock::{LayoutExt, PanelKind};
use crate::theme::Tokens;

/// The width of the rail's island.
pub const WIDTH: f32 = 72.0;
/// The narrowest body the rail is drawn in: below it the panels need the room.
pub const MIN_BODY_WIDTH: f32 = 900.0;
const ROW_H: f32 = 58.0;

/// (automation name, icon, label, panel)
fn items() -> [(&'static str, &'static str, &'static str, PanelKind); 5] {
    [
        ("media", "folder", tl!("Media"), PanelKind::Project),
        ("effects", "effects", tl!("Effects"), PanelKind::Effects),
        ("titles", "add-text", tl!("Titles"), PanelKind::EssentialGraphics),
        ("audio", "music", tl!("Audio"), PanelKind::EssentialSound),
        ("color", "droplet", tl!("Color"), PanelKind::LumetriColor),
    ]
}

impl TomaApp {
    /// Draw the rail at the left of `body` and return what is left of it for the panels. Narrow
    /// windows and a maximized panel get the whole body.
    pub(crate) fn rail(&mut self, ui: &mut egui::Ui, body: Rect) -> Rect {
        if body.width() < MIN_BODY_WIDTH || self.ui.keys.maximized.is_some_and(|panel| self.ui.dock.is_docked(panel)) {
            return body;
        }
        let t = self.tokens;
        let look = t.creator();
        let rail = Rect::from_min_max(body.min, pos2(body.min.x + WIDTH, body.max.y));
        ui.painter().add(nodalia_theme::creator::island(&look).paint(rail));
        let mut y = rail.min.y + 6.0;
        let mut show = None;
        for (name, icon, label, panel) in items() {
            let row = Rect::from_min_size(pos2(rail.min.x + 6.0, y), vec2(WIDTH - 12.0, ROW_H));
            y = row.max.y + 2.0;
            if row.max.y > rail.max.y {
                break;
            }
            let response = ui.interact(row, egui::Id::unique(("rail", name)), Sense::click());
            let selected = self.ui.dock.is_visible(panel);
            response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, label));
            self.auto.add(&format!("rail.{name}"), row, label);
            // NDL's selected row is inverted: the text colour as fill, the panel as ink
            let ink = if selected {
                ui.painter().rect_filled(row, t.radius_sm + 4.0, t.text);
                t.panel_bg
            } else if response.hovered() {
                ui.painter().rect_filled(row, t.radius_sm + 4.0, t.hover);
                t.text
            } else {
                t.text_dim
            };
            if response.has_focus() {
                ui.painter().rect_stroke(row, t.radius_sm + 4.0, egui::Stroke::new(1.5, t.focus), egui::StrokeKind::Inside);
            }
            let mark = Rect::from_center_size(pos2(row.center().x, row.min.y + 22.0), vec2(22.0, 22.0));
            if let Some(glyph) = nodalia_theme::icons::get(icon) {
                let accent = if selected { ink } else { t.accent };
                nodalia_theme::icons::suite::paint_tool(ui.painter(), mark, glyph, ink, accent);
            }
            ui.painter().text(pos2(row.center().x, row.max.y - 12.0), Align2::CENTER_CENTER, label, Tokens::medium(11.0), ink);
            if response.clicked() {
                show = Some(panel);
            }
        }
        if let Some(panel) = show {
            self.show_panel(panel);
        }
        Rect::from_min_max(pos2(rail.max.x + crate::theme::ISLAND_GAP, body.min.y), body.max)
    }
}

//! Toma's own mark, the app icon, for the Home screen and About. It is drawn at the size it is shown: one big
//! picture shrunk by the graphics processor loses the thin strokes and leaves jagged edges.

/// The app icon at `points`, made once per size and kept; `None` if it doesn't decode.
pub fn mark(ctx: &egui::Context, points: f32) -> Option<egui::TextureHandle> {
    nodalia_app_icon::texture(ctx, &nodalia_app_icon::apps::TOMA, nodalia_app_icon::Style::Face, points)
}

/// Paint the app icon over `r`.
pub fn paint_mark(painter: &egui::Painter, r: egui::Rect) {
    if let Some(tex) = mark(painter.ctx(), r.width()) {
        painter.image(tex.id(), r, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_icon_is_drawn_at_the_size_it_is_shown() {
        let ctx = egui::Context::default();
        for points in [28.0, 96.0] {
            let tex = super::mark(&ctx, points).expect("the app icon decodes");
            assert_eq!(tex.size(), [points as usize; 2]);
        }
    }
}

//! How much of something long is done.

use crate::theme::Tokens;
use egui::{Rect, Sense, Ui, WidgetInfo, vec2};

const HEIGHT: f32 = 6.0;

/// A capsule as wide as there is room, filled as far as `done`, from none (0) to all of it (1).
pub(crate) fn progress(ui: &mut Ui, t: &Tokens, done: f32) -> egui::Response {
    let done = if done.is_finite() { done.clamp(0.0, 1.0) } else { 0.0 };
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), HEIGHT), Sense::hover());
    let radius = HEIGHT / 2.0;
    ui.painter().rect_filled(rect, radius, t.hover);
    if done > 0.0 {
        // never narrower than it is high, or it would not be round
        let filled = vec2((rect.width() * done).max(HEIGHT), HEIGHT);
        ui.painter().rect_filled(Rect::from_min_size(rect.min, filled), radius, t.accent);
    }
    response.widget_info(|| {
        let mut info = WidgetInfo::new(egui::Role::ProgressIndicator);
        info.value = Some(f64::from(done * 100.0).round());
        info
    });
    response
}

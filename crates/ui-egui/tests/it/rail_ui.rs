//! The editing workspace's icon rail and the Properties panel's capsule sliders.

use egui_kittest::Harness;
use serde_json::json;
use toma_engine::Session;
use toma_ui_egui::TomaApp;
use toma_ui_egui::dock::{LayoutExt, PanelKind};

fn harness(width: f32) -> Harness<'static, TomaApp> {
    let mut s = Session::default();
    s.execute("file.openDemoProject", json!({})).unwrap();
    let app = TomaApp::new(s);
    let mut h = Harness::builder().with_size(egui::vec2(width, 900.0)).with_max_steps(10_000).build_eframe(move |_cc| app);
    h.run_steps(4);
    h
}

fn rect(h: &Harness<'static, TomaApp>, id: &str) -> Option<egui::Rect> {
    h.state()
        .auto
        .elements
        .iter()
        .rev()
        .find(|e| e.id == id)
        .map(|e| egui::Rect::from_min_size(egui::pos2(e.rect[0], e.rect[1]), egui::vec2(e.rect[2], e.rect[3])))
}

#[test]
fn a_rail_button_shows_its_panel() {
    let mut h = harness(1440.0);
    assert!(!h.state().ui.dock.is_visible(PanelKind::Effects));
    let at = rect(&h, "rail.effects").expect("the rail is drawn").center();
    h.hover_at(at);
    h.drag_at(at);
    h.drop_at(at);
    h.run_steps(3);
    assert!(h.state().ui.dock.is_visible(PanelKind::Effects));
}

#[test]
fn a_narrow_window_keeps_its_width_for_the_panels() {
    let h = harness(800.0);
    assert!(rect(&h, "rail.media").is_none());
}

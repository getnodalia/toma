//! The shown tab's fill must not stick out of its island's rounded corner: whatever a tab strip
//! paints square in a corner has to be painted before the corner is cut.

use egui::{Color32, CornerRadius, Shape, StrokeKind, vec2};
use egui_kittest::Harness;
use serde_json::json;
use toma_engine::Session;
use toma_ui_egui::TomaApp;

fn flatten<'a>(s: &'a Shape, out: &mut Vec<&'a Shape>) {
    match s {
        Shape::Vec(v) => v.iter().for_each(|s| flatten(s, out)),
        s => out.push(s),
    }
}

#[test]
fn the_first_tab_fill_is_painted_before_its_island_corner_is_cut() {
    let mut session = Session::default();
    session.execute("file.openDemoProject", json!({})).unwrap();
    let mut app = TomaApp::new(session);
    crate::two_monitors(&mut app);
    let mut harness = Harness::builder().with_size(vec2(1440.0, 900.0)).build_eframe(move |_| app);
    harness.run_steps(6);

    let mut shapes = Vec::new();
    harness.output().shapes.iter().for_each(|c| flatten(&c.shape, &mut shapes));
    // a corner cut is a thick stroke outside the island, in the window's colour
    let cuts: Vec<_> = shapes
        .iter()
        .enumerate()
        .filter_map(|(i, s)| match s {
            Shape::Rect(r) if r.stroke_kind == StrokeKind::Outside && r.stroke.width >= 8.0 => Some((i, r.rect)),
            _ => None,
        })
        .collect();
    let mut covered = 0;
    for (cut, island) in &cuts {
        let corner = island.min + vec2(2.0, 2.0);
        for (i, s) in shapes.iter().enumerate() {
            let Shape::Rect(r) = s else { continue };
            // a tab-sized square fill reaching into the corner
            if r.fill != Color32::TRANSPARENT && r.corner_radius == CornerRadius::ZERO && r.rect.height() < 40.0 && r.rect.contains(corner) {
                assert!(i < *cut, "a square fill {:?} is painted over the rounded corner of {island:?}", r.rect);
                covered += 1;
            }
        }
    }
    assert!(!cuts.is_empty() && covered > 0, "no island with a tab fill in its corner: {} cuts", cuts.len());
}

#[test]
fn the_first_tab_pill_keeps_clear_of_its_islands_edge() {
    let mut session = Session::default();
    session.execute("file.openDemoProject", json!({})).unwrap();
    let mut app = TomaApp::new(session);
    crate::two_monitors(&mut app);
    let mut harness = Harness::builder().with_size(vec2(1440.0, 900.0)).build_eframe(move |_| app);
    harness.run_steps(6);

    let mut shapes = Vec::new();
    harness.output().shapes.iter().for_each(|c| flatten(&c.shape, &mut shapes));
    let islands: Vec<_> = shapes
        .iter()
        .filter_map(|s| match s {
            Shape::Rect(r) if r.stroke_kind == StrokeKind::Outside && r.stroke.width >= 8.0 => Some(r.rect),
            _ => None,
        })
        .collect();
    let mut pills = 0;
    for island in islands {
        for s in &shapes {
            let Shape::Rect(r) = s else { continue };
            // a selected tab's pill at the top of this island
            if r.fill != Color32::TRANSPARENT && r.corner_radius == CornerRadius::same(7) && island.contains_rect(r.rect) && r.rect.top() < island.top() + 10.0
            {
                assert!(r.rect.left() >= island.left() + 7.0, "pill {:?} hugs the edge of {island:?}", r.rect);
                pills += 1;
            }
        }
    }
    assert!(pills >= 3, "only {pills} tab pills found");
}

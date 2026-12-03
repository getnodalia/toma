//! Files the file manager hands to a running Toma (Finder or Explorer double-click, Open With, a
//! second launch that named files) come in through `Hooks::poll_open_files` and are imported as a
//! drop onto the window would be.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use egui_kittest::Harness;
use serde_json::json;
use toma_engine::Session;
use toma_ui_egui::TomaApp;

fn still(name: &str) -> PathBuf {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/fixtures/ui-egui");
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join(name);
    image::RgbaImage::from_pixel(64, 36, image::Rgba([200, 90, 40, 255])).save(&p).unwrap();
    p
}

fn harness(inbox: Rc<RefCell<Vec<PathBuf>>>) -> Harness<'static, TomaApp> {
    let mut s = Session::default();
    s.execute("file.openDemoProject", json!({})).unwrap();
    Harness::builder().with_size(egui::vec2(1600.0, 980.0)).build_eframe(move |_cc| {
        let mut app = TomaApp::new(s);
        app.hooks.poll_open_files = Some(Box::new(move || std::mem::take(&mut *inbox.borrow_mut())));
        app
    })
}

fn step(h: &mut Harness<'static, TomaApp>) {
    let ctx = h.ctx.clone();
    let mut raw = std::mem::take(h.input_mut());
    eframe::App::raw_input_hook(h.state_mut(), &ctx, &mut raw);
    *h.input_mut() = raw;
    ctx.request_repaint();
    h.step();
}

#[test]
fn a_file_the_file_manager_opens_is_imported_once() {
    let inbox = Rc::new(RefCell::new(Vec::new()));
    let mut h = harness(inbox.clone());
    for _ in 0..3 {
        step(&mut h);
    }
    let before = h.state().session.project.items.len();
    inbox.borrow_mut().push(still("open_from_file_manager.png"));
    step(&mut h);
    step(&mut h);
    assert_eq!(h.state().session.project.items.len(), before + 1, "status: {}", h.state().ui.status);
    // nothing new arrives, nothing more is imported
    step(&mut h);
    assert_eq!(h.state().session.project.items.len(), before + 1);
}

#[test]
fn a_path_that_does_not_exist_is_ignored() {
    let inbox = Rc::new(RefCell::new(vec![PathBuf::from("/no/such/dir/clip.mp4")]));
    let mut h = harness(inbox);
    for _ in 0..3 {
        step(&mut h);
    }
    let before = h.state().session.project.items.len();
    step(&mut h);
    assert_eq!(h.state().session.project.items.len(), before);
}

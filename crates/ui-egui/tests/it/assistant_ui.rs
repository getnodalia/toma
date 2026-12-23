//! The AI assistant in the window: its button, its panel, its page in Preferences, and the tools
//! the control channel offers other agents. No provider is reached: the tools run as a model would
//! call them.

use std::sync::Arc;
use std::sync::mpsc::{Sender, channel};

use egui_kittest::Harness;
use nodalia_assistant::{Assistant, Settings};
use serde_json::{Value, json};
use toma_engine::{FsServices, Session};
use toma_ui_egui::TomaApp;
use toma_ui_egui::control::ControlRequest;
use toma_ui_egui::state::Mode;

struct Window {
    harness: Harness<'static, TomaApp>,
    tx: Sender<ControlRequest>,
}

impl Window {
    /// The window with a project of generated footage and an assistant that has no saved choices.
    fn new() -> Self {
        let mut w = Self::plain();
        w.app().set_assistant(Assistant::with_settings(Settings::default(), Arc::new(|| {})));
        w.frames(2);
        w
    }

    fn plain() -> Self {
        let mut session = Session::new(Arc::new(FsServices));
        session.execute("file.importDemoFootage", json!({})).expect("footage");
        let (tx, rx) = channel();
        let app = TomaApp::new(session).with_control(rx);
        let harness = Harness::builder().with_size(egui::vec2(1600.0, 980.0)).with_max_steps(10_000).build_eframe(move |_cc| app);
        let mut w = Self { harness, tx };
        w.frames(4);
        w
    }

    fn app(&mut self) -> &mut TomaApp {
        self.harness.state_mut()
    }

    fn frames(&mut self, n: usize) {
        for _ in 0..n {
            self.harness.step();
        }
    }

    fn call(&mut self, method: &str, params: Value) -> Value {
        let (req, reply) = ControlRequest::new(method, params.clone());
        self.tx.send(req).expect("the window listens");
        for _ in 0..600 {
            self.frames(1);
            if let Ok(v) = reply.try_recv() {
                return v;
            }
        }
        panic!("no reply to {method} {params}");
    }

    fn command(&mut self, params: Value) -> Value {
        self.call("engine.execute", json!({"command": "window.assistant", "params": params}))
    }

    /// The registered rectangle of `id`: left, top, width, height.
    fn rect(&self, id: &str) -> Option<[f32; 4]> {
        self.harness.state().auto.query(id).into_iter().find(|e| e.id == id).map(|e| e.rect)
    }

    /// The right edge of everything drawn for the panels.
    fn panels_end(&self) -> f32 {
        let chrome = ["header.", "menu.", "status.", "assistant."];
        let all = self.harness.state().auto.query("");
        all.iter().filter(|e| !chrome.iter().any(|c| e.id.starts_with(c))).map(|e| e.rect[0] + e.rect[2]).fold(0.0, f32::max)
    }
}

#[test]
fn the_button_is_there_until_it_is_turned_off() {
    let mut w = Window::new();
    let button = w.rect("header.assistant").expect("the button");
    let search = w.rect("header.search").expect("the search button");
    assert!(button[0] + button[2] <= search[0] || button[0] >= search[0] + search[2], "{button:?} {search:?}");
    w.app().assistant().expect("an assistant").settings.enabled = false;
    w.frames(2);
    assert_eq!(w.rect("header.assistant"), None);
    // Without a host that turns it on there is none.
    let mut plain = Window::plain();
    assert_eq!(plain.rect("header.assistant"), None);
    assert_eq!(plain.command(json!({}))["ok"], false);
}

#[test]
fn the_chat_takes_its_width_from_the_panels_and_gives_it_back() {
    let mut w = Window::new();
    let before = w.panels_end();
    assert_eq!(w.command(json!({"open": true}))["result"]["open"], true);
    w.frames(3);
    let chat = w.rect("assistant.panel").expect("the chat");
    assert_eq!(chat[2], nodalia_assistant::ui::PANEL_WIDTH);
    assert!(chat[0] + chat[2] <= 1600.0, "{chat:?}");
    let with_chat = w.panels_end();
    assert!(with_chat < chat[0], "the panels end at {with_chat}, the chat starts at {}", chat[0]);
    assert_eq!(w.command(json!({}))["result"]["open"], false);
    w.frames(3);
    assert_eq!(w.rect("assistant.panel"), None);
    assert!((w.panels_end() - before).abs() < 1.0);
}

#[test]
fn preferences_has_its_page_and_the_command_leads_there_when_it_is_off() {
    let mut w = Window::new();
    w.app().assistant().expect("an assistant").settings.enabled = false;
    let refused = w.command(json!({"open": true}));
    assert_eq!(refused["ok"], false, "{refused}");
    let shown = w.command(json!({}));
    assert_eq!(shown["ok"], true, "{shown}");
    w.frames(3);
    assert_eq!(w.app().ui.settings.as_ref().map(|d| d.page.clone()).as_deref(), Some("assistant"));
    let page = w.rect("settings.page").expect("the page");
    // Every page's row is inside the dialog, and this one has nothing of Toma's to reset.
    let rows: Vec<_> = w.harness.state().auto.query("settings.category.").iter().map(|e| (e.id.clone(), e.rect)).collect();
    assert!(rows.iter().any(|(id, _)| id == "settings.category.assistant"));
    let ok = w.rect("settings.ok").expect("OK");
    for (id, r) in &rows {
        assert!(r[1] + r[3] <= ok[1], "{id} {r:?} runs into the buttons at {ok:?}");
    }
    assert!(page[1] + page[3] <= ok[1]);
    assert_eq!(w.rect("settings.reset"), None);
    assert_eq!(w.call("engine.execute", json!({"command": "app.settings.general"}))["ok"], true);
    w.frames(3);
    assert!(w.rect("settings.reset").is_some());
}

#[test]
fn an_agent_edits_the_open_project_and_one_undo_takes_it_back() {
    let mut w = Window::new();
    let tools = w.call("agent.tools", json!({}));
    let names: Vec<&str> = tools["result"].as_array().into_iter().flatten().filter_map(|t| t["name"].as_str()).collect();
    for name in ["read_media", "start_sequence", "build_cut", "view_sequence", "review_sequence", "run_command"] {
        assert!(names.contains(&name), "{name}: {names:?}");
    }
    let media = w.call("agent.call", json!({"tool": "read_media"}));
    let shots: Vec<Value> = media["result"]["value"]["items"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|i| i["type"] != "Sequence")
        .take(2)
        .map(|i| json!({"item": i["item"], "seconds": 2}))
        .collect();
    assert_eq!(shots.len(), 2, "{media}");
    w.app().ui.mode = Mode::Export;
    let new = w.call("agent.call", json!({"tool": "start_sequence", "input": {"name": "Trip", "format": "16:9", "fps": 25}}));
    assert_eq!(new["ok"], true, "{new}");
    // The work comes to the front.
    assert_eq!(w.app().ui.mode, Mode::Edit);
    let undo = w.app().session.history.undo.len();
    let cut = w.call("agent.call", json!({"tool": "build_cut", "input": {"shots": shots}}));
    assert_eq!(cut["ok"], true, "{cut}");
    assert_eq!(w.app().session.history.undo.len(), undo + 1);
    let picture = w.call("agent.call", json!({"tool": "view_sequence"}));
    assert_eq!(picture["result"]["images"][0]["mediaType"], "image/png", "{picture}");
    assert_eq!(w.call("engine.execute", json!({"command": "edit.undo"}))["ok"], true);
    let q = w.app().session.active_sequence().expect("the sequence").duration();
    assert_eq!(q, toma_time::Tick::ZERO);
}

#[test]
fn a_bad_call_is_refused_and_changes_nothing() {
    let mut w = Window::new();
    let before = w.app().session.project.clone();
    let undo = w.app().session.history.undo.len();
    for params in [json!({}), json!({"tool": "open"}), json!({"tool": "build_cut", "input": 3}), json!({"tool": "build_cut", "input": {"shots": "x"}})] {
        let r = w.call("agent.call", params.clone());
        assert_eq!(r["ok"], false, "{params}: {r}");
    }
    assert!(w.app().session.project == before);
    assert_eq!(w.app().session.history.undo.len(), undo);
}

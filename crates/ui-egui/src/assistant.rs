//! The AI assistant in the window: the suite's shared chat (`nodalia-assistant`, from
//! nodalia-design `packages/assistant`) working through Toma's agent tools (`toma-agent`).
//!
//! The component draws the app bar's button, the panel and the Preferences page, keeps the
//! person's provider, model and key, and runs the loop with the model. `toma-agent` is what the
//! model can do to a project. This file puts them in the window, and answers the person's own
//! agents over MCP when they allowed it in Preferences: both work on the same project, on screen.
//!
//! Desktop only: a browser build has no keychain and no sockets.

use std::sync::Arc;

use egui::{Rect, pos2, vec2};
use nodalia_assistant::{Assistant, Host, Lang};
use serde_json::{Value, json};
use toma_agent::{Editor, Views};
use toma_project::ItemId;
use toma_time::Tick;

use crate::TomaApp;
use crate::state::Mode;
use crate::theme::ISLAND_GAP;

/// The Preferences page that holds the assistant's choices, and the command that opens it.
pub const PAGE: &str = "assistant";

/// The window's assistant. It is made on the first frame after [`TomaApp::enable_assistant`]:
/// making one reads the person's saved choices and asks the keychain, which tests, snapshots and
/// other hosts must not do.
#[derive(Default)]
pub struct Runtime {
    wanted: bool,
    assistant: Option<Assistant>,
    /// Pictures being drawn for the model, away from this thread.
    views: Option<Views>,
}

/// What tells the project before an agent's step from the one after it.
#[derive(PartialEq)]
struct Mark {
    revision: u64,
    sequence: Option<ItemId>,
    end: Tick,
}

impl TomaApp {
    /// Turn on the assistant (the desktop host does).
    pub fn enable_assistant(&mut self) {
        self.assistant_rt.wanted = true;
    }

    /// Use this assistant instead of one with the person's saved choices.
    pub fn set_assistant(&mut self, assistant: Assistant) {
        self.assistant_rt.assistant = Some(assistant);
    }

    /// The assistant, once there is one.
    pub fn assistant(&mut self) -> Option<&mut Assistant> {
        self.assistant_rt.assistant.as_mut()
    }

    /// Whether the window offers the chat: the person did not turn it off.
    fn assistant_offered(&self) -> bool {
        self.assistant_rt.assistant.as_ref().is_some_and(|a| a.settings.enabled)
    }

    fn agent_mark(&self) -> Mark {
        let end = self.session.active_sequence().map_or(Tick::ZERO, |q| q.duration());
        Mark { revision: self.session.revision, sequence: self.session.state.active_sequence, end }
    }

    /// Runs `f` on the session as an agent works on it, then shows what it changed.
    pub(crate) fn with_agent<R>(&mut self, f: impl FnOnce(&mut dyn Host) -> R) -> R {
        let before = self.agent_mark();
        let mut editor = Editor::new(&mut self.session, lang(self.ui.language));
        if let Some(views) = self.assistant_rt.views.as_mut() {
            editor = editor.with_views(views);
        }
        let result = f(&mut editor);
        let after = self.agent_mark();
        if after != before {
            self.show_agents_work(&before, &after);
        }
        result
    }

    /// Brings the sequence an agent works on to the front, whole.
    fn show_agents_work(&mut self, before: &Mark, after: &Mark) {
        if after.sequence.is_none() {
            return;
        }
        if self.ui.mode != Mode::Edit && (after.sequence != before.sequence || after.end != before.end) {
            self.ui.mode = Mode::Edit;
        }
        if after.end > before.end || after.sequence != before.sequence {
            self.ui.timeline.fit_pending = true;
        }
    }

    /// Runs `f` with the assistant and its hands on the session. The assistant lives in the app
    /// and its host borrows the app, so it is taken out for the duration.
    fn with_assistant<R>(&mut self, f: impl FnOnce(&mut Assistant, &mut dyn Host) -> R) -> Option<R> {
        let mut assistant = self.assistant_rt.assistant.take()?;
        assistant.lang = lang(self.ui.language);
        let result = self.with_agent(|host| f(&mut assistant, host));
        self.assistant_rt.assistant = Some(assistant);
        Some(result)
    }

    /// Once a frame, also while the window is hidden: makes the assistant when it is wanted, runs
    /// the model's pending tool calls, moves its answer along and answers the person's own agents.
    pub(crate) fn tick_assistant(&mut self, ctx: &egui::Context) {
        if self.assistant_rt.wanted && self.assistant_rt.assistant.is_none() {
            let wake = |ctx: &egui::Context| {
                let ctx = ctx.clone();
                Arc::new(move || {
                    ctx.request_repaint();
                    ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaintWhileHidden);
                })
            };
            self.assistant_rt.views = Some(Views::new(wake(ctx)));
            self.assistant_rt.assistant = Some(Assistant::for_app("toma", wake(ctx)).reachable_as("toma", env!("CARGO_PKG_VERSION")));
        }
        if self.with_assistant(|a, host| a.poll(host)).unwrap_or(false) {
            ctx.request_repaint();
        }
    }

    /// The app bar's button, which opens and closes the chat, with its right edge at `right`.
    /// Returns where the next button may end.
    pub(crate) fn assistant_button(&mut self, ui: &mut egui::Ui, right: f32, middle: f32, side: f32) -> f32 {
        if !self.assistant_offered() {
            return right;
        }
        let (look, language) = (look(self), lang(self.ui.language));
        let rect = Rect::from_min_size(pos2(right - side, middle - side / 2.0), vec2(side, side));
        let Some(a) = self.assistant_rt.assistant.as_mut() else { return right };
        a.lang = language;
        let label = a.lang.t("Assistant");
        let mut bar = ui.new_child(egui::UiBuilder::new().max_rect(rect));
        nodalia_assistant::ui::button_sized(&mut bar, &look, a, side).on_hover_text(label);
        self.auto.add("header.assistant", rect, "Assistant");
        rect.min.x - 4.0
    }

    /// The chat, an island on the right edge of `body`. Returns what is left for the panels.
    pub(crate) fn assistant_panel(&mut self, ui: &mut egui::Ui, body: Rect) -> Rect {
        if !self.assistant_offered() || !self.assistant().is_some_and(|a| a.open) {
            return body;
        }
        let look = look(self);
        let left = body.max.x - nodalia_assistant::ui::PANEL_WIDTH;
        let rect = Rect::from_min_max(pos2(left, body.min.y), body.max);
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).id_salt("assistant-panel").layout(egui::Layout::top_down(egui::Align::Min)));
        child.set_clip_rect(rect.intersect(ui.clip_rect()));
        let outcome = self.with_assistant(|a, host| nodalia_assistant::ui::panel(&mut child, &look, a, host));
        self.auto.add("assistant.panel", rect, "Assistant");
        if outcome.is_some_and(|o| o.open_preferences)
            && let Err(e) = crate::panels::settings::open(self, PAGE)
        {
            self.status(e);
        }
        Rect::from_min_max(body.min, pos2(left - ISLAND_GAP, body.max.y))
    }

    /// The Assistant page of Preferences. Its choices are the suite's, kept as they are made.
    pub(crate) fn assistant_preferences(&mut self, ui: &mut egui::Ui) {
        let (look, language) = (look(self), lang(self.ui.language));
        if let Some(a) = self.assistant_rt.assistant.as_mut() {
            a.lang = language;
            nodalia_assistant::ui::preferences_page(ui, &look, a, "Toma");
        } else {
            ui.label(tl!("The assistant is not available here."));
        }
    }

    /// `window.assistant {open?}`: opens or closes the chat; without `open`, the other way round.
    /// Turned off in Preferences, it shows the page that turns it on.
    pub(crate) fn assistant_command(&mut self, params: &Value) -> Result<Value, String> {
        let open = params.get("open").and_then(Value::as_bool);
        let Some(a) = self.assistant() else { return Err("the assistant is not available here".into()) };
        if !a.settings.enabled {
            return if open.is_none() { crate::panels::settings::open(self, PAGE) } else { Err("the assistant is turned off in Preferences".into()) };
        }
        a.open = open.unwrap_or(!a.open);
        let open = a.open;
        if open {
            // The full-screen picture would hide it.
            self.ui.fullscreen_program = false;
        }
        Ok(json!({"open": open}))
    }
}

/// The language the component speaks: Spanish when the interface is Spanish, English otherwise.
fn lang(language: crate::i18n::Language) -> Lang {
    Lang::from_code(language.code())
}

fn look(app: &TomaApp) -> nodalia_theme::office::Look {
    let suite = app.tokens.creator();
    nodalia_theme::office::Look::new(suite.palette).with_bold(suite.strong)
}

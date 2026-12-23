//! What an AI agent works with in Toma.
//!
//! One [`Editor`] over a [`Session`] serves both doors: the chat panel in the window and the MCP
//! clients that reach it. The tools sit on the command registry a person's clicks go through; on
//! top of it are the few that make a whole video practical: look at the footage, start a sequence
//! in its format, lay down many shots with titles, music and captions in one call, look at the
//! result and check it. Times are seconds, and every call that changes something is one undo step
//! or nothing at all.
//!
//! Files are the person's: no tool here imports, opens, saves, exports or reads a path.

#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

use std::sync::atomic::AtomicBool;

use nodalia_assistant::commands;
use nodalia_assistant::{Host, Lang, ToolOutput, ToolSpec};
use serde_json::{Value, json};
use toma_engine::{EngineError, Session};
use toma_time::Tick;

mod args;
mod cut;
mod guide;
mod json;
mod look;
mod media;
mod read;
mod registry;
mod review;
mod setup;
mod sound;
mod specs;
mod title;
mod view;

pub use json::{call_json, tools_json};
pub use view::Views;

/// The tools for whole jobs, without the ones that only run commands: what a server with command
/// tools of its own adds to them.
pub fn job_tools() -> Vec<ToolSpec> {
    specs::own()
}

/// The undo history grows up to this for an agent's work, so its steps do not push the person's
/// own out.
const DEEPEST_HISTORY: usize = 2000;

/// What an agent is told when there is no sequence.
const NO_SEQUENCE: &str = "no sequence is open: start one with start_sequence";

/// An agent's hands on the open project.
pub struct Editor<'a> {
    pub(crate) session: &'a mut Session,
    lang: Lang,
    views: Option<&'a mut Views>,
}

impl<'a> Editor<'a> {
    pub fn new(session: &'a mut Session, lang: Lang) -> Self {
        Editor { session, lang, views: None }
    }

    /// Draws pictures on a thread of their own, so that the window keeps working meanwhile.
    pub fn with_views(mut self, views: &'a mut Views) -> Self {
        self.views = Some(views);
        self
    }

    /// The frames a call asks to see, for the tools that show some.
    fn plan(&self, tool: &str, input: &Value) -> Option<Result<view::Plan, String>> {
        match tool {
            "view_media" => Some(self.view_media(input)),
            "view_sequence" => Some(self.view_sequence(input)),
            _ => None,
        }
    }

    /// Runs one engine command, with its error as text.
    pub(crate) fn exec(&mut self, id: &str, params: Value) -> Result<Value, String> {
        self.session.execute(id, params).map_err(|e| e.to_string())
    }

    /// The nearest frame of the open sequence to `seconds`.
    pub(crate) fn frame(&self, seconds: f64) -> Tick {
        self.session.sequence_rate().snap_nearest(Tick::from_seconds_f64(seconds))
    }

    /// Runs `f` as one undo step: what it changed is put back when it fails.
    fn as_one(&mut self, f: impl FnOnce(&mut Editor) -> Result<Value, String>) -> Result<Value, String> {
        let lang = self.lang;
        let held = self.session.history.undo.len();
        if held >= self.session.history.limit && held < DEEPEST_HISTORY {
            self.session.history.limit = held + 1;
        }
        self.session.edit_group("Assistant", |s| f(&mut Editor::new(s, lang)).map_err(EngineError::Other)).map_err(|e| format!("{e}. Nothing was changed."))
    }

    fn change(&mut self, tool: &str, input: &Value) -> Result<Value, String> {
        match tool {
            "start_sequence" => self.start_sequence(input),
            "build_cut" => self.build_cut(input),
            "run_command" | "run_commands" => commands::call(self, tool, input).unwrap_or_else(|| Err(unknown(tool))),
            _ => Err(unknown(tool)),
        }
    }

    fn read(&mut self, tool: &str, input: &Value) -> Result<Value, String> {
        match tool {
            "read_media" => self.read_media(input),
            "read_sequence" => self.read_sequence(input),
            "review_sequence" => self.review_sequence(),
            "list_commands" => commands::call(self, tool, input).unwrap_or_else(|| Err(unknown(tool))),
            _ => Err(unknown(tool)),
        }
    }
}

fn unknown(tool: &str) -> String {
    format!("there is no tool called `{tool}`")
}

impl Host for Editor<'_> {
    fn app_name(&self) -> &str {
        "Toma"
    }

    fn guide(&self) -> String {
        guide::GUIDE.into()
    }

    fn context(&mut self) -> Result<Value, String> {
        let media = self.read_media(&json!({}))?;
        let sequence = match self.session.active_sequence() {
            Some(_) => self.read_sequence(&json!({}))?,
            None => json!(NO_SEQUENCE),
        };
        let selected: Vec<u64> = self.session.state.selection.iter().map(|c| c.0).collect();
        Ok(json!({
            "project": self.session.project.name,
            "media": media,
            "sequence": sequence,
            "playhead": args::round(self.session.playhead().seconds()),
            "selected_clips": selected,
        }))
    }

    fn tools(&self) -> Vec<ToolSpec> {
        let mut all = specs::own();
        all.extend(commands::tools("Toma", registry::EXAMPLE));
        all
    }

    fn call(&mut self, tool: &str, input: &Value) -> Result<Value, String> {
        let read_only = self.tools().iter().any(|t| t.name == tool && t.read_only);
        if read_only { self.read(tool, input) } else { self.as_one(|e| e.change(tool, input)) }
    }

    fn call_rich(&mut self, tool: &str, input: &Value) -> Result<ToolOutput, String> {
        let state = (&self.session.project, self.session.state.active_sequence);
        if let Some(drawn) = self.views.as_mut().and_then(|v| v.take(tool, input, state)) {
            return drawn;
        }
        match self.plan(tool, input) {
            Some(plan) => plan?.draw(&AtomicBool::new(false)),
            None => self.call(tool, input).map(ToolOutput::from),
        }
    }

    fn ready(&mut self, tool: &str, input: &Value) -> bool {
        let state = (&self.session.project, self.session.state.active_sequence);
        if let Some(done) = self.views.as_ref().and_then(|v| v.done(tool, input, state)) {
            return done;
        }
        if self.views.is_none() {
            return true;
        }
        // A call that is wrong is ready: it answers why.
        let Some(Ok(plan)) = self.plan(tool, input) else { return true };
        let state = (&self.session.project, self.session.state.active_sequence);
        !self.views.as_mut().is_some_and(|v| v.start(tool, input, state, plan))
    }

    fn review(&mut self) -> Option<String> {
        let found = self.findings();
        (!found.is_empty()).then(|| found.iter().map(|f| format!("- {}", f.message)).collect::<Vec<_>>().join("\n"))
    }

    fn describe(&self, tool: &str, input: &Value) -> Option<String> {
        guide::describe(self.lang, tool, input)
    }

    fn suggestions(&self, lang: Lang) -> Vec<String> {
        guide::suggestions(lang)
    }

    fn undo_depth(&mut self) -> usize {
        self.session.history.undo.len()
    }

    fn undo(&mut self, steps: usize) -> Result<(), String> {
        for _ in 0..steps {
            self.session.undo().ok_or("the undo history does not go back that far")?;
        }
        Ok(())
    }
}

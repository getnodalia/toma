//! Drawing the frames a model asked to see, away from the window's thread.
//!
//! Decoding two dozen frames of real footage takes seconds. In the window the frames are drawn on
//! a thread of their own while it keeps working ([`Views`], through `Host::ready`); without a
//! window they are drawn where they are asked for.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use nodalia_assistant::ToolOutput;
use serde_json::Value;
use toma_engine::Services;
use toma_engine::media_pool::MediaPool;
use toma_project::{ItemId, Project};
use toma_render::RenderOptions;
use toma_time::Tick;

use crate::look::Sheet;

/// Pictures kept waiting at once: the chat's and those of agents outside.
const MOST_WAITING: usize = 4;

/// Frames to draw, with everything drawing them needs.
pub struct Plan {
    pub sheet: Sheet,
    pub project: Arc<Project>,
    /// The sequence, the moment and the scale of each.
    pub frames: Vec<(ItemId, Tick, f32)>,
    pub listed: Vec<Value>,
    pub media: Arc<MediaPool>,
    pub services: Arc<dyn Services>,
}

impl Plan {
    /// Draws the sheet. It stops between frames when `stop` is raised.
    pub fn draw(mut self, stop: &AtomicBool) -> Result<ToolOutput, String> {
        let provider = self.media.provider(self.project.clone(), self.services.clone());
        for (sequence, at, scale) in &self.frames {
            if stop.load(Ordering::Relaxed) {
                return Err("nobody waits for this picture any more".into());
            }
            let options = RenderOptions { scale: *scale, captions: true, ..Default::default() };
            self.sheet.add(&toma_render::render_sequence(&self.project, *sequence, *at, options, &provider));
        }
        self.sheet.finish(self.listed)
    }
}

type Answer = Arc<Mutex<Option<Result<ToolOutput, String>>>>;

/// One picture on its way, for a call made on this very state of the project.
struct Waiting {
    tool: String,
    input: Value,
    project: Arc<Project>,
    sequence: Option<ItemId>,
    answer: Answer,
    stop: Arc<AtomicBool>,
}

impl Drop for Waiting {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// The pictures being drawn for a window. It outlives each [`crate::Editor`].
pub struct Views {
    waiting: Vec<Waiting>,
    wake: Arc<dyn Fn() + Send + Sync>,
}

/// What a call is asked on: the project as it is now, and the open sequence.
pub(crate) type State<'a> = (&'a Arc<Project>, Option<ItemId>);

impl Views {
    /// `wake` is called from the drawing thread when a picture is done.
    pub fn new(wake: Arc<dyn Fn() + Send + Sync>) -> Self {
        Views { waiting: Vec::new(), wake }
    }

    fn position(&self, tool: &str, input: &Value, (project, sequence): State) -> Option<usize> {
        self.waiting.iter().position(|w| w.tool == tool && w.input == *input && w.sequence == sequence && Arc::ptr_eq(&w.project, project))
    }

    /// Whether the picture of this call is done. `None` when it was never started.
    pub(crate) fn done(&self, tool: &str, input: &Value, state: State) -> Option<bool> {
        let w = self.waiting.get(self.position(tool, input, state)?)?;
        Some(w.answer.lock().unwrap_or_else(PoisonError::into_inner).is_some())
    }

    pub(crate) fn take(&mut self, tool: &str, input: &Value, state: State) -> Option<Result<ToolOutput, String>> {
        if self.done(tool, input, state) != Some(true) {
            return None;
        }
        let w = self.waiting.remove(self.position(tool, input, state)?);
        w.answer.lock().unwrap_or_else(PoisonError::into_inner).take()
    }

    /// Starts drawing. False when there is no thread to be had.
    pub(crate) fn start(&mut self, tool: &str, input: &Value, (project, sequence): State, plan: Plan) -> bool {
        let (answer, stop, wake) = (Answer::default(), Arc::new(AtomicBool::new(false)), self.wake.clone());
        let (out, stopped) = (answer.clone(), stop.clone());
        let work = move || {
            let drawn = catch_unwind(AssertUnwindSafe(|| plan.draw(&stopped))).unwrap_or_else(|_| Err("the picture could not be drawn".into()));
            *out.lock().unwrap_or_else(PoisonError::into_inner) = Some(drawn);
            wake();
        };
        if std::thread::Builder::new().name("assistant-view".into()).spawn(work).is_err() {
            return false;
        }
        if self.waiting.len() >= MOST_WAITING {
            self.waiting.remove(0);
        }
        self.waiting.push(Waiting { tool: tool.into(), input: input.clone(), project: project.clone(), sequence, answer, stop });
        true
    }
}

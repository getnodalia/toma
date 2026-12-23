//! The assistant's tools for whole jobs, offered to MCP clients too: look at the footage, lay down
//! a cut with its titles, music and captions in one call, look at the result and check it. They
//! are `toma-agent`'s; in bridge mode the open window runs them.

use std::sync::{Arc, PoisonError};

use nodalia_assistant::{Lang, ToolSpec};
use rmcp::handler::server::router::tool::{ToolRoute, ToolRouter};
use rmcp::handler::server::tool::ToolCallContext;
use rmcp::model::{CallToolResult, ContentBlock, JsonObject, Tool, ToolAnnotations};
use serde_json::{Value, json};
use toma_agent::Editor;

use crate::AutomationError;
use crate::server::{Backend, TomaMcp, fail, join_error};

/// A name for people, by tool.
fn title(name: &str) -> String {
    let mut words = name.replace('_', " ");
    if let Some(first) = words.get_mut(..1) {
        first.make_ascii_uppercase();
    }
    words
}

fn listed(spec: &ToolSpec) -> Tool {
    let schema: JsonObject = spec.schema.as_object().cloned().unwrap_or_default();
    let hints = ToolAnnotations::new().read_only(spec.read_only).destructive(false).idempotent(spec.read_only).open_world(false);
    Tool::new(spec.name.clone(), spec.description.clone(), Arc::new(schema)).with_title(title(&spec.name)).with_annotations(hints)
}

/// Adds the tools to the server's own.
pub(crate) fn add_to(router: &mut ToolRouter<TomaMcp>) {
    for spec in toma_agent::job_tools() {
        let tool = listed(&spec);
        router.add_route(ToolRoute::new_dyn(tool, |context: ToolCallContext<'_, TomaMcp>| {
            Box::pin(async move {
                let input = context.arguments.unwrap_or_default();
                Ok(context.service.job(context.name.to_string(), Value::Object(input)).await.into())
            })
        }));
    }
}

impl TomaMcp {
    async fn job(&self, tool: String, input: Value) -> CallToolResult {
        let params = json!({"tool": tool, "input": input});
        let done = match self.backend() {
            Backend::Bridge(app) => app.call("agent.call", params).await,
            Backend::Headless(session) => {
                let session = session.clone();
                let run = move || {
                    let mut session = session.lock().unwrap_or_else(PoisonError::into_inner);
                    toma_agent::call_json(&mut Editor::new(&mut session, Lang::English), &params).map_err(AutomationError::Other)
                };
                tokio::task::spawn_blocking(run).await.map_err(join_error).and_then(|r| r)
            }
        };
        match done {
            Ok(v) => answer(&v),
            Err(e) => fail(e),
        }
    }
}

/// `{value, images}` as MCP content: the text first, then the pictures.
fn answer(v: &Value) -> CallToolResult {
    let mut content = vec![ContentBlock::text(v.get("value").unwrap_or(&Value::Null).to_string())];
    for picture in v.get("images").and_then(Value::as_array).into_iter().flatten() {
        if let (Some(data), Some(kind)) = (picture.get("data").and_then(Value::as_str), picture.get("mediaType").and_then(Value::as_str)) {
            content.push(ContentBlock::image(data, kind));
        }
    }
    CallToolResult::success(content)
}

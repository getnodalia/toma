//! Toma's commands as an agent finds and runs them, and the undo that covers them.

use nodalia_assistant::commands::{Command, Commands};
use serde_json::Value;

use crate::Editor;

/// A batch in Toma's own commands.
pub const EXAMPLE: &str = r#"[{"command": "timeline.razor", "params": {"clip": 41, "time": {"seconds": 3.2}}}, {"command": "effects.apply", "params": {"clips": [41], "effect": "gaussian_blur"}}, {"command": "effects.setParam", "params": {"clip": 41, "effect": "gaussian_blur", "param": "blurriness", "value": 12}}]"#;

/// Command families that are the person's: files, exports, the clipboard, downloads, recording
/// and the program's own settings. `*` at the end is a prefix.
const FORBIDDEN: &[&str] = &[
    // Projects and files.
    "file.open*",
    "file.save*",
    "file.close*",
    "file.export*",
    "file.auto*",
    "file.recover*",
    "file.discardRecovery",
    "file.listAutoSaves",
    "file.newProject*",
    "file.templates",
    "file.projectManager",
    "file.projectSettings.*",
    "file.reveal",
    "file.revert",
    "file.import",
    "file.importAaf",
    "file.importFromMediaBrowser",
    "file.importImageSequence",
    "file.mediaProperties*",
    "mediaBrowser.*",
    "media.*",
    "mediaCache.*",
    "project.ingestSettings",
    "edit.editOriginal",
    "clip.extractAudio",
    "graphics.newFromFile",
    "graphics.template.export",
    "graphics.template.install",
    "graphics.template.remove",
    "captions.import",
    "captions.export",
    "markers.exportCsv",
    "lut.*",
    "lumetri.exportCube",
    "sequence.render*",
    "sequence.deleteRenderFiles*",
    // Exports and jobs.
    "export.*",
    "jobs.cancel",
    // Downloads and recording.
    "transcript.downloadModel",
    "tts.downloadVoices",
    "audio.voiceover.*",
    // What belongs to the program and not to the project.
    "prefs.*",
    "shortcuts.*",
    "presets.export",
    "presets.import",
    "presets.scan",
    "presets.delete",
    "presets.rename",
    "essentialSound.deletePreset",
    "labels.exportPreset",
    "labels.importPreset",
    "labels.deletePreset",
    "help.*",
    // The clipboard.
    "edit.cut",
    "edit.copy",
    "edit.paste*",
    // Undo is the tools' own.
    "edit.undo",
    "edit.redo",
    "history.*",
];

/// Parameters that name a file or a folder when they are text.
const FILE_KEYS: [&str; 7] = ["path", "paths", "dir", "file", "files", "destination", "output"];
/// What a result says about places on the person's disk.
const PRIVATE_KEYS: [&str; 6] = ["path", "paths", "dir", "projectPath", "sourcePath", "proxyPath"];
/// How deep a result is searched for them.
const DEEPEST: usize = 24;

fn forbidden(id: &str) -> bool {
    FORBIDDEN.iter().any(|f| match f.strip_suffix('*') {
        Some(prefix) => id.starts_with(prefix),
        None => id == *f,
    })
}

/// Files are the person's, whichever command would touch them.
fn touches_files(params: &Value) -> bool {
    let is_name = |v: &Value| v.is_string() || v.as_array().is_some_and(|a| a.iter().any(Value::is_string));
    FILE_KEYS.iter().filter_map(|k| params.get(k)).any(is_name)
}

/// Takes out of a result where files are kept.
fn without_places(v: &mut Value, depth: usize) {
    match v {
        Value::Object(o) => {
            o.retain(|k, v| !(PRIVATE_KEYS.contains(&k.as_str()) && (v.is_string() || v.is_array())));
            if depth < DEEPEST {
                o.values_mut().for_each(|v| without_places(v, depth + 1));
            }
        }
        Value::Array(a) if depth < DEEPEST => a.iter_mut().for_each(|v| without_places(v, depth + 1)),
        _ => {}
    }
}

impl Commands for Editor<'_> {
    fn commands(&mut self) -> Vec<Command> {
        toma_engine::commands::command_specs()
            .iter()
            .filter(|c| !forbidden(c.id))
            .map(|c| Command { id: c.id.into(), label: c.label.into(), place: c.menu.join(" › "), params: c.params.into(), aliases: Vec::new() })
            .collect()
    }

    fn allowed(&self, id: &str) -> Result<(), String> {
        if forbidden(id) {
            Err(format!("`{id}` is not available to an agent: files, exports, the clipboard, recording and settings are the person's to handle"))
        } else {
            Ok(())
        }
    }

    fn run(&mut self, id: &str, params: &Value) -> Result<Value, String> {
        self.allowed(id)?;
        if touches_files(params) {
            return Err("files are the person's to read and write: run it without a file name".into());
        }
        let params = if params.is_null() { serde_json::json!({}) } else { params.clone() };
        let mut out = self.exec(id, params)?;
        without_places(&mut out, 0);
        Ok(out)
    }

    fn undo_depth(&mut self) -> usize {
        self.session.history.undo.len()
    }

    fn undo(&mut self, steps: usize) -> Result<(), String> {
        nodalia_assistant::Host::undo(self, steps)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn files_are_refused_by_name_and_by_parameter() {
        for id in ["file.save", "file.openDemoProject", "export.quick", "edit.undo", "prefs.set", "media.relink", "lut.import"] {
            assert!(forbidden(id), "{id}");
        }
        for id in ["file.newSequence", "file.newColorMatte", "timeline.place", "tts.create", "markers.add", "graphics.template.apply"] {
            assert!(!forbidden(id), "{id}");
        }
        assert!(touches_files(&json!({"path": "/tmp/x.csv"})));
        assert!(touches_files(&json!({"paths": ["/tmp/x.csv"]})));
        // A mask's path is points.
        assert!(!touches_files(&json!({"path": [[0, 0], [1, 1]]})));
    }

    #[test]
    fn results_do_not_say_where_files_are() {
        let mut v = json!({"path": "/home/x", "items": [{"name": "a", "path": "/b"}], "mask": {"path": {"points": []}}});
        without_places(&mut v, 0);
        assert_eq!(v, json!({"items": [{"name": "a"}], "mask": {"path": {"points": []}}}));
    }

    #[test]
    fn every_forbidden_command_exists() {
        let ids: Vec<&str> = toma_engine::commands::command_specs().iter().map(|c| c.id).collect();
        for f in FORBIDDEN {
            let known = match f.strip_suffix('*') {
                Some(p) => ids.iter().any(|i| i.starts_with(p)),
                None => ids.contains(f),
            };
            assert!(known, "{f} is no command any more");
        }
    }
}

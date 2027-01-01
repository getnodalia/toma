//! Effect presets in the UI: the Presets bin of the Effects panel (built-in and user presets; drag
//! onto a clip or double-click to apply to the selection; right-click a user preset to delete or
//! export it) and the Save Preset dialog (Effect Controls ▸ right-click an effect ▸ Save Preset…).
//!
//! Automation ids: `effects.preset.<name>`, `savePreset.name`, `savePreset.description`,
//! `savePreset.keyframes.<scale|anchorIn|anchorOut|none>`, `savePreset.ok`, `savePreset.cancel`.

use crate::own::Controls as _;
use std::collections::BTreeMap;

use serde_json::json;

use super::effects::Asked;
use crate::TomaApp;
use crate::native_dialogs::FileDialog;
use crate::state::SavePresetDraft;
use toma_engine::presets::EffectPreset;

/// One node of the Presets bin: sub-folders and preset indices, built from the `" ▸ "` separator
/// in preset names (Premiere bin paths arrive that way from `.prfpset` files).
#[derive(Default)]
pub(super) struct PresetNode {
    pub(super) folders: BTreeMap<String, PresetNode>,
    pub(super) presets: Vec<usize>,
}

impl PresetNode {
    fn insert(&mut self, path: &[&str], index: usize) {
        match path.split_first() {
            Some((folder, rest)) if !rest.is_empty() => self.folders.entry((*folder).to_string()).or_default().insert(rest, index),
            Some((leaf, _)) if !leaf.is_empty() => self.presets.push(index),
            _ => self.presets.push(index),
        }
    }
}

pub(super) fn preset_tree(presets: &[EffectPreset], filter: &str) -> PresetNode {
    let mut root = PresetNode::default();
    for (i, p) in presets.iter().enumerate() {
        if !crate::i18n::matches_query(&p.name, filter) {
            continue;
        }
        let parts: Vec<&str> = p.name.split(" ▸ ").map(str::trim).filter(|s| !s.is_empty()).collect();
        root.insert(&parts, i);
    }
    root
}

/// The menu of a folder of the Presets bin, and what was chosen in it.
pub(super) fn folder_menu(over: &egui::Response) -> Option<Asked> {
    let mut asked = None;
    over.context_menu(|ui| asked = library(ui));
    asked
}

/// The commands about the whole library.
fn library(ui: &mut egui::Ui) -> Option<Asked> {
    let commands =
        [(tl!("Import Presets…"), "presets.import"), (tl!("Open Presets Folder"), "presets.revealFolder"), (tl!("Scan Presets Folder"), "presets.scan")];
    let chosen = commands.into_iter().filter(|c| ui.press(c.0).clicked()).last()?;
    ui.close();
    Some(Asked::Presets(chosen.1.to_owned(), String::new()))
}

/// The menu of a preset, and what was chosen in it.
pub(super) fn preset_menu(app: &TomaApp, over: &egui::Response, name: &str, own: bool) -> Option<Asked> {
    let source = app.session.presets.source_of(name).map(str::to_string);
    let mut asked = None;
    over.context_menu(|ui| {
        let mut about = |ui: &mut egui::Ui, words: &str, command: &str| {
            if ui.press(words).clicked() {
                asked = Some(Asked::Presets(command.to_owned(), name.to_owned()));
                ui.close();
            }
        };
        about(ui, tl!("Apply to Selected Clips"), "presets.apply");
        if let Some(path) = &source {
            ui.separator();
            ui.note(format!("{} {path}", tl!("From preset file:")));
        }
        if own && source.is_none() {
            about(ui, tl!("Delete Preset"), "presets.delete");
        }
        about(ui, tl!("Export Preset…"), "presets.export");
        if let Some(all) = library(ui) {
            asked = Some(all);
        }
    });
    asked
}

/// Run a Presets-bin action.
pub fn run(app: &mut TomaApp, ctx: &egui::Context, cmd: &str, name: &str) {
    match cmd {
        "presets.apply" => {
            if let Err(e) = app.session.execute(cmd, json!({"preset": name})) {
                app.ui.status = e.to_string();
            }
        }
        "presets.delete" => {
            if let Err(e) = app.session.execute(cmd, json!({"name": name})) {
                app.ui.status = e.to_string();
            }
        }
        "presets.revealFolder" => match app.session.presets.library_dir() {
            Some(dir) => {
                if let Err(e) = crate::panels::menu_dialogs::open_path(app, ctx, &dir.to_string_lossy(), false) {
                    app.ui.status = e;
                }
            }
            None => app.ui.status = tl!("No presets folder: the app has no data directory").to_string(),
        },
        "presets.export" => {
            let name = name.to_string();
            app.pick_ui(FileDialog::save_as(tl!("Effect presets"), &["json"], &format!("{name}.json")), move |app, paths| {
                let Some(path) = paths.into_iter().next() else { return };
                if let Err(e) = app.session.execute("presets.export", json!({"path": path, "names": [name]})) {
                    app.ui.status = e.to_string();
                }
            });
        }
        "presets.import" => {
            app.pick_ui(FileDialog::open_files(&["prfpset", "json"]), |app, paths| {
                let mut imported = 0usize;
                let mut skipped = 0usize;
                let mut warnings = 0usize;
                let mut errors = Vec::new();
                for path in paths {
                    match app.session.execute("presets.import", json!({"path": path})) {
                        Ok(v) => {
                            imported += v["imported"].as_array().map_or(0, Vec::len);
                            skipped += v["skipped"].as_array().map_or(0, Vec::len);
                            warnings += v["warning_count"].as_u64().unwrap_or(0) as usize;
                        }
                        Err(e) => errors.push(e.to_string()),
                    }
                }
                if imported > 0 && !app.ui.expanded_fx.contains(&"Presets".to_string()) {
                    app.ui.expanded_fx.push("Presets".to_string());
                }
                app.ui.status = if let Some(e) = errors.first() {
                    if imported > 0 { tlf!("Imported {n} preset(s); not imported: {error}", n = imported, error = e) } else { e.clone() }
                } else if skipped > 0 && warnings > 0 {
                    tlf!(
                        "Imported {n} preset(s); {skipped} skipped, {warnings} with unsupported parameters",
                        n = imported,
                        skipped = skipped,
                        warnings = warnings
                    )
                } else if skipped > 0 {
                    tlf!("Imported {n} preset(s); {skipped} skipped", n = imported, skipped = skipped)
                } else if warnings > 0 {
                    tlf!("Imported {n} preset(s); {warnings} with unsupported parameters", n = imported, warnings = warnings)
                } else {
                    tlf!("Imported {n} preset(s)", n = imported)
                };
            });
        }
        "presets.scan" => match app.session.execute("presets.scan", json!({})) {
            Ok(v) => {
                let imported = v["imported"].as_u64().unwrap_or(0);
                let removed = v["removed"].as_u64().unwrap_or(0);
                let changed = v["changed"].as_bool().unwrap_or(false);
                app.ui.status = if let Some(e) = v["errors"].as_array().and_then(|a| a.first()).and_then(|v| v.as_str()) {
                    e.to_string()
                } else if imported > 0 || removed > 0 {
                    tlf!("Preset library updated: {imported} loaded, {removed} removed", imported = imported, removed = removed)
                } else if changed {
                    tl!("Preset library updated").to_string()
                } else {
                    tl!("Preset library is up to date").to_string()
                };
            }
            Err(e) => app.ui.status = e.to_string(),
        },
        _ => {}
    }
}

/// Open the Save Preset dialog for effects of a clip.
pub fn open_save(app: &mut TomaApp, clip: u64, effects: Vec<usize>, name: &str) {
    app.ui.save_preset = Some(SavePresetDraft { clip, effects, name: name.to_string(), description: String::new(), keyframes: "scale".into() });
}

pub fn save_dialog(app: &mut TomaApp, ctx: &egui::Context) {
    let Some(mut d) = app.ui.save_preset.clone() else { return };
    let mut open = true;
    let mut close = false;
    let mut apply = false;
    egui::Window::new(tl!("Save Preset"))
        .title_bar(false)
        .open(&mut { open })
        .id(egui::Id::unique("Save Preset"))
        .collapsible(false)
        .resizable(false)
        .default_width(340.0)
        .show(ctx, |ui| {
            if crate::widgets::dialog_header(ui, &app.tokens, &*tl!("Save Preset")) {
                open = false;
            }
            ui.horizontal(|ui| {
                ui.label(tl!("Name:"));
                let r = crate::widgets::accessible_name(ui.add(crate::widgets::text_line(&mut d.name)), tl!("Name"));
                app.auto.add("savePreset.name", r.rect, "Name");
            });
            ui.add_space(4.0);
            ui.label(egui::RichText::new(tl!("Type")).strong());
            for (key, label) in [
                ("scale", tl!("Scale")),
                ("anchorIn", tl!("Anchor to In Point")),
                ("anchorOut", tl!("Anchor to Out Point")),
                ("none", tl!("Without keyframes")),
            ] {
                let r = ui.mark(d.keyframes == key, label);
                app.auto.add(&format!("savePreset.keyframes.{key}"), r.rect, label);
                if r.clicked() {
                    d.keyframes = key.into();
                }
            }
            ui.add_space(4.0);
            ui.label(tl!("Description:"));
            let r = crate::widgets::accessible_name(ui.add(crate::own::Field::lines(&mut d.description, 4)), tl!("Description"));
            app.auto.add("savePreset.description", r.rect, "Description");
            ui.add_space(6.0);
            crate::widgets::dialog_buttons(ui, |ui| {
                let c = ui.press(tl!("Cancel"));
                app.auto.add("savePreset.cancel", c.rect, "Cancel");
                let o = ui.add_enabled(!d.name.trim().is_empty(), crate::widgets::primary_button(tl!("OK"), &app.tokens));
                app.auto.add("savePreset.ok", o.rect, "OK");
                apply = o.clicked();
                close = apply || c.clicked();
            });
        });
    app.ui.save_preset = if close || !open { None } else { Some(d.clone()) };
    if apply {
        let r = app.session.execute(
            "presets.save",
            json!({"clip": d.clip, "effects": d.effects, "name": d.name.trim(), "description": d.description, "keyframes": d.keyframes}),
        );
        match r {
            Ok(_) => app.ui.status = tlf!("Saved preset “{name}”", name = d.name.trim()),
            Err(e) => app.ui.status = e.to_string(),
        }
    }
}

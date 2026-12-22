//! Adobe Premiere Pro effect preset (`.prfpset`) reader.
//!
//! A `.prfpset` is an XML `<PremiereData>` object graph: a bin tree whose leaves are
//! `FilterPresetItem`s. Each item holds one or more `FilterPreset`s, and each `FilterPreset`
//! names an effect (`FilterMatchName`) and points at a `VideoFilterComponent` /
//! `AudioFilterComponent` carrying the parameter values and keyframes.
//!
//! The effect and parameter mapping is `toma_interchange::premiere`, shared with the project
//! (`.prproj`) importer.
//!
//! Toma has no plugin API, so this reader maps Premiere effects and parameters onto the
//! built-in ones:
//!
//! * effects: known match names first, then a normalised comparison with the built-in display
//!   names (so `AE.ADBE Black & White`, `AE.BCC_BLACKANDWHITE` and a component display name of
//!   `BCC+Black and White` all reach the same effect);
//! * parameters: stable Premiere parameter ids where we know them, otherwise parameter names in
//!   English and Spanish (and common synonyms), so localised presets work too.
//!
//! A preset whose effects have no Toma counterpart is *skipped*, not fatal: the import
//! reports which effects were missing (Premiere itself refuses to apply a preset when a third-party
//! plugin is not installed). Parameters the target effect does not have are reported per preset.
//!
//! The reader treats the file as hostile input: bounded recursion, checked arithmetic, no panics,
//! a size cap, and an actionable error for anything it cannot read.

use std::collections::{HashMap, HashSet};

use roxmltree::{Document, Node};
use toma_interchange::premiere::{Objects, PointSpace, child_text, component_display_name, parse_component, parse_i64, resolve_effect, unsupported_name};
use toma_time::{TICKS_PER_SECOND, Tick};

use crate::presets::{EffectPreset, KeyframeMode};

/// Largest preset file this reader accepts. Real packs are a few megabytes; the cap keeps a
/// corrupt or hostile file from exhausting memory.
pub const MAX_BYTES: u64 = 256 * 1024 * 1024;
const MAX_DEPTH: usize = 64;
/// Aggregate expansion limits across an entire `.prfpset` file to prevent memory amplification
/// from repeated `ObjectRef` references.
const MAX_TOTAL_EFFECTS: usize = 10_000;
const MAX_TOTAL_KEYFRAMES: usize = 250_000;
const DEFAULT_DURATION: i64 = 5 * TICKS_PER_SECOND;

/// One preset whose effects Toma cannot reproduce.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SkippedPreset {
    pub name: String,
    /// The effects as Premiere names them, e.g. `BCC+Black and White (AE.BCC_BLACKANDWHITE)`.
    pub effects: Vec<String>,
    pub reason: String,
}

/// Everything one `.prfpset` file yielded.
#[derive(Clone, Debug, Default)]
pub struct PrfpsetImport {
    pub presets: Vec<EffectPreset>,
    pub skipped: Vec<SkippedPreset>,
    /// One line per preset that lost parameters the target effect does not have.
    pub warnings: Vec<String>,
}

impl PrfpsetImport {
    /// Human-readable summary used by the import command and the status bar.
    pub fn summary(&self) -> String {
        let mut s = format!("{} preset{}", self.presets.len(), if self.presets.len() == 1 { "" } else { "s" });
        if !self.skipped.is_empty() {
            s.push_str(&format!(", {} skipped", self.skipped.len()));
        }
        if !self.warnings.is_empty() {
            s.push_str(&format!(", {} with unsupported parameters", self.warnings.len()));
        }
        s
    }
}

/// Parse a Premiere `.prfpset` XML document.
pub fn parse_prfpset(text: &str) -> Result<PrfpsetImport, String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let doc = Document::parse(text).map_err(|e| format!("not valid XML: {e}"))?;
    let root = doc.root_element();
    if root.tag_name().name() != "PremiereData" {
        return Err("not a Premiere Pro preset file (expected a <PremiereData> document)".into());
    }

    let mut objects: Objects<'_, '_> = HashMap::new();
    for node in doc.descendants() {
        if let Some(id) = node.attribute("ObjectID") {
            objects.insert(id, node);
        }
    }
    if objects.is_empty() {
        return Err("the Premiere preset file has no objects".into());
    }

    let entries = collect_entries(&doc, &objects);
    if entries.is_empty() {
        return Err("no presets found in the Premiere preset file".into());
    }

    let mut out = PrfpsetImport::default();
    let mut seen = HashSet::new();
    let mut pending: Vec<(usize, Vec<String>, Vec<String>)> = Vec::new();
    let mut total_effects = 0usize;
    let mut total_keyframes = 0usize;
    for Entry { name, item_ref } in entries {
        if !seen.insert(item_ref.clone()) {
            continue;
        }
        let Some(item) = objects.get(item_ref.as_str()).copied() else { continue };
        if item.tag_name().name() != "FilterPresetItem" {
            continue;
        }
        match parse_item(&name, item, &objects) {
            Ok((preset, unsupported, dropped)) => {
                let fx_count = preset.effects.len();
                let kf_count: usize = preset.effects.iter().flat_map(|e| e.params.values()).map(|p| p.keyframes.len()).sum();
                if total_effects.saturating_add(fx_count) > MAX_TOTAL_EFFECTS || total_keyframes.saturating_add(kf_count) > MAX_TOTAL_KEYFRAMES {
                    out.skipped.push(SkippedPreset { name, effects: Vec::new(), reason: "preset expansion budget exceeded".into() });
                    continue;
                }
                total_effects += fx_count;
                total_keyframes += kf_count;
                if !unsupported.is_empty() || !dropped.is_empty() {
                    pending.push((out.presets.len(), unsupported, dropped));
                }
                out.presets.push(preset);
            }
            Err(skip) => out.skipped.push(skip),
        }
    }

    // Premiere allows two presets with the same name in the same bin. Keep both by giving the
    // later ones a numeric suffix (the import is still idempotent because the suffix is stable).
    let mut names: HashSet<String> = HashSet::new();
    for preset in &mut out.presets {
        if names.insert(preset.name.clone()) {
            continue;
        }
        let base = preset.name.clone();
        for n in 2..10_000u32 {
            let candidate = format!("{base} ({n})");
            if names.insert(candidate.clone()) {
                preset.name = candidate;
                break;
            }
        }
    }
    for (index, unsupported, dropped) in pending {
        if let Some(preset) = out.presets.get(index) {
            if !unsupported.is_empty() {
                let shown = unsupported.iter().take(6).cloned().collect::<Vec<_>>().join(", ");
                let more = if unsupported.len() > 6 { format!(" and {} more", unsupported.len() - 6) } else { String::new() };
                out.warnings.push(format!("{}: effects not supported by Toma: {shown}{more}", preset.name));
            }
            if !dropped.is_empty() {
                let shown = dropped.iter().take(6).cloned().collect::<Vec<_>>().join(", ");
                let more = if dropped.len() > 6 { format!(" and {} more", dropped.len() - 6) } else { String::new() };
                out.warnings.push(format!("{}: parameters not supported by Toma: {shown}{more}", preset.name));
            }
        }
    }

    if out.presets.is_empty() && out.skipped.is_empty() {
        return Err("no presets found in the Premiere preset file".into());
    }
    Ok(out)
}

// ---------------------------------------------------------------- tree walk

/// A preset leaf: its folder-qualified name and the `FilterPresetItem` object it points at.
struct Entry {
    name: String,
    item_ref: String,
}

/// Walk the document tree or recoverable `TreeItem` nodes to collect all preset entries.
fn collect_entries<'a, 'input>(doc: &'a Document<'input>, objects: &Objects<'a, 'input>) -> Vec<Entry> {
    let mut out = Vec::new();
    let tree = doc.descendants().find(|n| n.tag_name().name() == "Tree" && n.attribute("ObjectID").is_some());
    if let Some(tree) = tree
        && let Some(root_ref) = tree.children().find(|n| n.tag_name().name() == "RootBin").and_then(|n| n.attribute("ObjectRef"))
        && let Some(root) = objects.get(root_ref)
    {
        let mut seen = HashSet::new();
        let mut path = Vec::new();
        walk_tree(*root, &mut path, objects, &mut seen, 0, &mut out);
    }

    if out.is_empty() {
        // Older or hand-written files may have no usable Tree: recover the names from the
        // TreeItems that point at the FilterPresetItems.
        let mut by_item: HashMap<&str, String> = HashMap::new();
        for item in doc.descendants().filter(|n| n.tag_name().name() == "TreeItem") {
            let Some(data) = data_ref(item) else { continue };
            if let Some(name) = tree_item_name(item) {
                by_item.entry(data).or_insert(name);
            }
        }
        for (id, node) in objects.iter() {
            if node.tag_name().name() != "FilterPresetItem" {
                continue;
            }
            let name = by_item.get(id).cloned().unwrap_or_else(|| format!("Preset {id}"));
            out.push(Entry { name: sanitize_name(&name), item_ref: (*id).to_string() });
        }
        out.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.item_ref.cmp(&b.item_ref)));
    }
    out
}

/// Recursively traverse a Premiere bin hierarchy to collect leaf preset items.
fn walk_tree<'a, 'input>(
    node: Node<'a, 'input>,
    path: &mut Vec<String>,
    objects: &Objects<'a, 'input>,
    seen: &mut HashSet<String>,
    depth: usize,
    out: &mut Vec<Entry>,
) {
    if depth > MAX_DEPTH {
        return;
    }
    match node.tag_name().name() {
        "BinTreeItem" => {
            let Some(id) = node.attribute("ObjectID") else { return };
            if !seen.insert(id.to_string()) {
                return;
            }
            let name = tree_item_name(node).unwrap_or_default();
            // The outer "Root"/"Presets" containers are Premiere's scaffolding, not user bins.
            let scaffold = is_scaffold_bin(node, &name, path.is_empty());
            let push = !name.is_empty() && !scaffold;
            if push {
                path.push(sanitize_name(&name));
            }
            if let Some(items) = node.children().find(|n| n.tag_name().name() == "Items") {
                for item in items.children().filter(|n| n.tag_name().name() == "Item") {
                    let Some(child_ref) = item.attribute("ObjectRef") else { continue };
                    let Some(child) = objects.get(child_ref) else { continue };
                    walk_tree(*child, path, objects, seen, depth + 1, out);
                }
            }
            if push {
                path.pop();
            }
        }
        "TreeItem" => {
            let Some(id) = node.attribute("ObjectID") else { return };
            if !seen.insert(id.to_string()) {
                return;
            }
            let Some(item_ref) = data_ref(node) else { return };
            let Some(item) = objects.get(item_ref) else { return };
            if item.tag_name().name() != "FilterPresetItem" {
                return;
            }
            let leaf = tree_item_name(node).unwrap_or_else(|| "Preset".to_string());
            let leaf = sanitize_name(&leaf);
            let name = if path.is_empty() { leaf } else { format!("{} ▸ {leaf}", path.join(" ▸ ")) };
            out.push(Entry { name, item_ref: item_ref.to_string() });
        }
        _ => {}
    }
}

/// Determine if a bin is structural scaffold (such as Root or top-level Presets folder).
fn is_scaffold_bin(node: Node<'_, '_>, name: &str, path_is_empty: bool) -> bool {
    if name.eq_ignore_ascii_case("root") {
        return true;
    }
    if path_is_empty {
        if is_presets_bin(name) {
            return true;
        }
        if node.descendants().any(|n| n.tag_name().name() == "HandlerEffects.EffectItemTree.PresetsBin") {
            return true;
        }
    }
    false
}

/// Match localized names of the top-level Premiere Presets folder.
fn is_presets_bin(name: &str) -> bool {
    let lower = name.trim().to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "presets"
            | "ajustes preestablecidos"
            | "préconfigurations"
            | "preconfigurations"
            | "vorgaben"
            | "predefiniti"
            | "predefinições"
            | "predefinicoes"
            | "шаблоны настроек"
            | "プリセット"
            | "预设"
            | "預設"
            | "사전 설정"
    )
}

/// Extract the display name from a tree item or its base.
fn tree_item_name(node: Node<'_, '_>) -> Option<String> {
    node.children().find(|n| n.tag_name().name() == "TreeItemBase").and_then(|base| child_text(base, "Name")).or_else(|| child_text(node, "Name"))
}

/// Extract the target object reference ID associated with a tree item.
fn data_ref<'a>(node: Node<'a, 'a>) -> Option<&'a str> {
    node.children()
        .find(|n| n.tag_name().name() == "TreeItemBase")
        .and_then(|base| base.children().find(|n| n.tag_name().name() == "Data"))
        .or_else(|| node.children().find(|n| n.tag_name().name() == "Data"))
        .and_then(|d| d.attribute("ObjectRef"))
}

// ---------------------------------------------------------------- one preset

/// Parse an individual preset item and its associated filter preset components.
fn parse_item<'a, 'input>(
    name: &str,
    item: Node<'a, 'input>,
    objects: &Objects<'a, 'input>,
) -> Result<(EffectPreset, Vec<String>, Vec<String>), SkippedPreset> {
    let preset_nodes: Vec<Node<'_, '_>> = if let Some(list) = item.children().find(|n| n.tag_name().name() == "FilterPresets") {
        list.children().filter(|n| n.tag_name().name() == "FilterPreset").collect()
    } else {
        item.children().filter(|n| n.tag_name().name() == "FilterPreset").collect()
    };
    if preset_nodes.is_empty() {
        return Err(SkippedPreset { name: name.to_string(), effects: Vec::new(), reason: "no effects in this preset".into() });
    }

    let mut effects = Vec::new();
    let mut unsupported: Vec<String> = Vec::new();
    let mut dropped: Vec<String> = Vec::new();
    let mut description = String::new();
    let mut mode = KeyframeMode::Scale;
    let mut anchor_in = 0i64;
    let mut anchor_out: Option<i64> = None;
    let mut first = true;
    let mut anchors = false;

    for elem in preset_nodes {
        let fp = match elem.attribute("ObjectRef").and_then(|r| objects.get(r)).copied() {
            Some(n) => n,
            None if elem.attribute("ObjectID").is_some() => elem,
            None => continue,
        };
        let match_name = child_text(fp, "FilterMatchName").unwrap_or_default();
        let match_name = match_name.trim();
        let component = fp.children().find(|n| n.tag_name().name() == "Component").and_then(|c| c.attribute("ObjectRef")).and_then(|r| objects.get(r)).copied();
        let display = component.and_then(component_display_name).unwrap_or_default();

        let in_point = child_text(fp, "AnchorInPoint").and_then(|s| parse_i64(&s));
        let out_point = child_text(fp, "AnchorOutPoint").and_then(|s| parse_i64(&s));
        if first {
            mode = match child_text(fp, "Type").and_then(|s| parse_i64(&s)) {
                Some(1) => KeyframeMode::AnchorToIn,
                Some(2) => KeyframeMode::AnchorToOut,
                _ => KeyframeMode::Scale,
            };
            description = child_text(fp, "Description").map(|s| s.trim().to_string()).unwrap_or_default();
            first = false;
        }
        if !anchors && (in_point.is_some() || out_point.is_some()) {
            anchor_in = in_point.unwrap_or(0);
            anchor_out = out_point;
            anchors = true;
        }

        if match_name.is_empty() && display.is_empty() {
            continue;
        }
        let Some(effect_id) = resolve_effect(match_name, &display) else {
            unsupported.push(unsupported_name(match_name, &display));
            continue;
        };
        let Some(component) = component else {
            unsupported.push(unsupported_name(match_name, &display));
            continue;
        };
        match parse_component(effect_id, match_name, component, anchor_in, PointSpace::PRESET, objects) {
            Ok((instance, missing)) => {
                dropped.extend(missing);
                effects.push(instance);
            }
            Err(_) => unsupported.push(unsupported_name(match_name, &display)),
        }
    }

    if effects.is_empty() {
        let reason = if unsupported.is_empty() { "the preset has no effect data".to_string() } else { "none of its effects are supported by Toma".to_string() };
        return Err(SkippedPreset { name: name.to_string(), effects: unsupported, reason });
    }

    let duration = match anchor_out {
        Some(out) => {
            let d = out.checked_sub(anchor_in).unwrap_or(DEFAULT_DURATION);
            if d > 0 { d } else { DEFAULT_DURATION }
        }
        None => DEFAULT_DURATION,
    };

    Ok((
        EffectPreset {
            name: name.to_string(),
            description,
            keyframes: mode,
            source_duration: Tick(duration),
            source_size: (1920, 1080),
            effects,
            builtin: false,
        },
        unsupported,
        dropped,
    ))
}

/// Sanitize and clamp preset names, removing control characters.
fn sanitize_name(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        if ch.is_control() {
            out.push(' ');
        } else {
            out.push(ch);
        }
    }
    let trimmed = out.trim();
    if trimmed.chars().count() > 200 { trimmed.chars().take(200).collect::<String>().trim_end().to_string() } else { trimmed.to_string() }
}

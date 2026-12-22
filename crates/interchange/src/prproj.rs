//! Import of **Premiere Pro projects** (`.prproj`).
//!
//! A project is an XML document (`PremiereData`), gzip-compressed on disk, holding a flat list of
//! objects that point at each other by `ObjectID` / `ObjectUID`. The reader walks it from the root
//! bin: bins, media and sequences become a [`Project`](toma_project::Project) fragment, and each
//! sequence's tracks, clips, transitions, effects and keyframes are mapped onto Toma's own.
//!
//! Premiere counts time in the same ticks as Toma (254 016 000 000 per second), so edit points
//! arrive exactly. Nothing is written back: the format is Premiere's own, and other applications
//! exchange timelines with it through Final Cut Pro XML or AAF.
//!
//! What cannot be carried is always named in the [`Report`]: titles and other generated media
//! (their content is a private binary blob), variable speed, multi-camera selection and effects
//! without a built-in equivalent.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use roxmltree::{Document, Node};
use toma_geom::Vec2;
use toma_media::MediaKind;
use toma_project::{
    AudioChannels, BinId, ClipId, EffectInstance, ItemId, ItemKind, Label, Marker, MarkerId, MarkerKind, Param, ParamValue, Track, TrackItem, TrackKind,
    Transition, TransitionAlign, TransitionId,
};
use toma_time::{FrameRate, Tick, TimeRange};

use crate::common::{
    Builder, MAX_IMPORTED_TRACKS, MediaSpec, empty_sequence, file_name, kind_from_ext, plausible_rate, resolve_path, settings_for, transition_effect,
};
use crate::comp::MAX_TIME;
use crate::premiere::{
    Objects, PointSpace, child_text, component_display_name, number_param, parse_bool, parse_component, parse_i64, resolve_effect, unpack, unsupported_name,
};
use crate::{Error, Format, ImportOptions, Imported, MAX_NESTING_DEPTH, Report, Result};

/// Decompressed size of the largest project read; a small gzip can hold a very large document.
const MAX_XML: u64 = 256 << 20;
/// Bytes of effect parameters and markers interpreted over a whole import. Clips may share both, so
/// the size of the document alone does not bound the work.
const MAX_SHARED_BYTES: usize = 256 << 20;
/// Clips and transitions placed over a whole import, for the same reason.
const MAX_PLACED: usize = 1_000_000;
const TICKS: i64 = toma_time::TICKS_PER_SECOND;

/// A project read from disk.
pub struct Import {
    pub imported: Imported,
    /// Where each media path was relative to the project when it was saved (`/` separators), for
    /// media that moved together with it.
    pub relative_paths: HashMap<String, String>,
}

/// Import a project. Every sequence in it is imported.
pub fn import(bytes: &[u8], opts: &ImportOptions, report: &mut Report) -> Result<Import> {
    let bytes = unpack(bytes, MAX_XML).map_err(|e| Error::parse(Format::Prproj, e))?;
    let text = std::str::from_utf8(&bytes).map_err(|_| Error::parse(Format::Prproj, "the project is not UTF-8 text"))?;
    let doc = Document::parse(text.trim_start_matches('\u{feff}')).map_err(|e| Error::parse(Format::Prproj, e.to_string()))?;
    let root = doc.root_element();
    if root.tag_name().name() != "PremiereData" {
        return Err(Error::parse(Format::Prproj, "not a Premiere Pro project"));
    }
    let mut objects = Objects::new();
    for node in root.children().filter(Node::is_element) {
        if let Some(id) = node.attribute("ObjectID").or_else(|| node.attribute("ObjectUID")) {
            objects.insert(id, node);
        }
    }
    let mut reader = Reader {
        objects: &objects,
        b: Builder::new(opts.name.as_deref().unwrap_or("Premiere Pro project")),
        base_dir: opts.base_dir.as_deref(),
        report,
        shelved: Vec::new(),
        shelf: HashMap::new(),
        sources: HashMap::new(),
        sequences: HashMap::new(),
        open: Vec::new(),
        nested: HashSet::new(),
        relative_paths: HashMap::new(),
        shared_bytes: MAX_SHARED_BYTES,
        placed: 0,
    };
    let mut roots: Vec<Node> = root.children().filter(|n| n.tag_name().name() == "RootProjectItem").collect();
    roots.truncate(16);
    for node in roots {
        reader.bin_tree(node);
    }
    reader.read_shelved();
    // Sequences no bin shows (a damaged or trimmed project) are still worth having.
    for node in root.children().filter(|n| n.tag_name().name() == "Sequence") {
        reader.sequence(node, None, None);
    }
    let Reader { mut b, nested, relative_paths, .. } = reader;
    let all: Vec<ItemId> = b.p.items.values().filter(|i| matches!(i.kind, ItemKind::Sequence(_))).map(|i| i.id).collect();
    if all.is_empty() && b.p.items.is_empty() {
        return Err(Error::Empty);
    }
    b.top = all.iter().copied().filter(|id| !nested.contains(id)).collect();
    Ok(Import { imported: b.finish(), relative_paths })
}

// ---------------------------------------------------------------- XML access

fn child<'a, 'i>(node: Node<'a, 'i>, tag: &str) -> Option<Node<'a, 'i>> {
    node.children().find(|n| n.tag_name().name() == tag)
}

fn path<'a, 'i>(node: Node<'a, 'i>, tags: &[&str]) -> Option<Node<'a, 'i>> {
    tags.iter().try_fold(node, |n, tag| child(n, tag))
}

fn reference<'a>(node: Node<'a, '_>) -> Option<&'a str> {
    node.attribute("ObjectRef").or_else(|| node.attribute("ObjectURef"))
}

fn object_id<'a>(node: Node<'a, '_>) -> Option<&'a str> {
    node.attribute("ObjectUID").or_else(|| node.attribute("ObjectID"))
}

fn text(node: Node<'_, '_>, tag: &str) -> Option<String> {
    child_text(node, tag).map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

fn int(node: Node<'_, '_>, tag: &str) -> Option<i64> {
    child_text(node, tag).and_then(|s| parse_i64(&s))
}

fn flag(node: Node<'_, '_>, tag: &str) -> bool {
    child_text(node, tag).is_some_and(|s| parse_bool(&s))
}

/// A value of the object's property bag (`Node/Properties`).
fn property(node: Node<'_, '_>, name: &str) -> Option<String> {
    path(node, &["Node", "Properties"]).and_then(|p| text(p, name))
}

/// `left,top,right,bottom`.
fn frame_size(node: Node<'_, '_>) -> Option<(u32, u32)> {
    let raw = child_text(node, "FrameRect")?;
    let mut v = raw.split(',').map(|s| s.trim().parse::<i64>().ok());
    let (l, t, r, b) = (v.next()??, v.next()??, v.next()??, v.next()??);
    let side = |a: i64, b: i64| u32::try_from(b.checked_sub(a)?).ok().filter(|n| (1..=32_768).contains(n));
    Some((side(l, r)?, side(t, b)?))
}

/// Premiere stores a rate as the ticks one frame (or one audio sample) lasts.
fn rate(node: Node<'_, '_>) -> Option<FrameRate> {
    let ticks = int(node, "FrameRate").filter(|t| *t > 0)?;
    Some(FrameRate::new(TICKS, ticks)).filter(|r| plausible_rate(*r))
}

fn sample_rate(node: Node<'_, '_>) -> Option<u32> {
    let ticks = int(node, "FrameRate").filter(|t| *t > 0)?;
    u32::try_from(TICKS / ticks).ok().filter(|r| (1_000..=768_000).contains(r))
}

/// `BE.Prefs.LabelColors.N`: Premiere's sixteen labels in its own order, which is Toma's.
fn label(name: Option<String>) -> Option<Label> {
    let n = name?.rsplit('.').next()?.parse::<usize>().ok()?;
    Label::ALL.get(n).copied()
}

fn in_bounds(t: Tick) -> bool {
    (-MAX_TIME..=MAX_TIME).contains(&t)
}

// ---------------------------------------------------------------- project

/// What a master clip turned into.
#[derive(Clone, Copy)]
enum Source {
    Item(ItemId),
    /// Generated media Toma has no counterpart for; its clips are named in the report.
    Generated,
}

/// How the Project panel shows a master clip.
#[derive(Clone, Default)]
struct Shelf {
    name: Option<String>,
    label: Option<Label>,
    bin: Option<BinId>,
}

/// The `Clip` inside a `VideoClip` / `AudioClip` and where it comes from.
struct ClipSource<'a, 'i> {
    clip: Node<'a, 'i>,
    /// `Media` or `Sequence`.
    origin: Option<Node<'a, 'i>>,
}

struct Reader<'a, 'i, 'r> {
    objects: &'r Objects<'a, 'i>,
    b: Builder,
    base_dir: Option<&'r str>,
    report: &'r mut Report,
    /// Master clips in the order the bins list them.
    shelved: Vec<Node<'a, 'i>>,
    /// Where the bins keep each master clip, by its id: a sequence may use it before its bin's turn.
    shelf: HashMap<&'a str, Shelf>,
    /// By the id of the master clip.
    sources: HashMap<&'a str, Source>,
    /// By the id of the `Sequence` object.
    sequences: HashMap<&'a str, ItemId>,
    /// Sequences being read, outermost first: one of them inside itself would never end.
    open: Vec<&'a str>,
    /// Sequences used as a clip of another.
    nested: HashSet<ItemId>,
    relative_paths: HashMap<String, String>,
    shared_bytes: usize,
    placed: usize,
}

impl<'a, 'i> Reader<'a, 'i, '_> {
    /// The object a child element points at.
    fn follow(&self, node: Node<'a, 'i>, tag: &str) -> Option<Node<'a, 'i>> {
        self.deref(child(node, tag)?)
    }

    fn deref(&self, node: Node<'a, 'i>) -> Option<Node<'a, 'i>> {
        self.objects.get(reference(node)?).copied()
    }

    /// Bins in document order, without recursion: a file can nest them arbitrarily deep, or in a loop.
    fn bin_tree(&mut self, root: Node<'a, 'i>) {
        let mut seen: HashSet<Node<'a, 'i>> = HashSet::from([root]);
        let mut stack: Vec<(Node<'a, 'i>, Option<BinId>)> = vec![(root, None)];
        while let Some((node, bin)) = stack.pop() {
            match node.tag_name().name() {
                "RootProjectItem" | "BinProjectItem" => {
                    let bin = if node.tag_name().name() == "BinProjectItem" {
                        let name = child(node, "ProjectItem").and_then(|p| text(p, "Name")).unwrap_or_else(|| "Bin".into());
                        Some(self.b.bin(&name, bin))
                    } else {
                        bin
                    };
                    let items = path(node, &["ProjectItemContainer", "Items"]).into_iter().flat_map(|n| n.children()).filter(Node::is_element);
                    let children: Vec<_> = items.filter_map(|n| self.deref(n)).filter(|n| seen.insert(*n)).map(|n| (n, bin)).collect();
                    stack.extend(children.into_iter().rev());
                }
                "ClipProjectItem" => {
                    let item = child(node, "ProjectItem");
                    let shelf =
                        Shelf { name: item.and_then(|p| text(p, "Name")), label: item.and_then(|p| label(property(p, "Column.PropertyText.Label"))), bin };
                    if let Some(master) = self.follow(node, "MasterClip")
                        && let Some(key) = object_id(master)
                        && self.shelf.insert(key, shelf).is_none()
                    {
                        self.shelved.push(master);
                    }
                }
                other => {
                    if !other.is_empty() {
                        self.report.warn(format!("project item of type {other} is not supported and was left out"));
                    }
                }
            }
        }
    }

    /// The master clips of the bins: media first, because sequences are made of it.
    fn read_shelved(&mut self) {
        let is_sequence = |r: &Self, master: Node<'a, 'i>| {
            r.master_clips(master).iter().any(|c| r.clip_source(*c).and_then(|s| s.origin).is_some_and(|o| o.tag_name().name() == "Sequence"))
        };
        let (sequences, media): (Vec<_>, Vec<_>) = std::mem::take(&mut self.shelved).into_iter().partition(|m| is_sequence(self, *m));
        for master in media.into_iter().chain(sequences) {
            if let Some(Source::Generated) = self.master(master) {
                let name = text(master, "Name").unwrap_or_default();
                self.report.info(format!("\"{name}\" is a title or generated item, which cannot be read; it is not in the bins"));
            }
        }
    }

    fn master_clips(&self, master: Node<'a, 'i>) -> Vec<Node<'a, 'i>> {
        child(master, "Clips").into_iter().flat_map(|n| n.children()).filter_map(|n| self.deref(n)).take(64).collect()
    }

    fn clip_source(&self, node: Node<'a, 'i>) -> Option<ClipSource<'a, 'i>> {
        let clip = child(node, "Clip")?;
        let origin = self.follow(clip, "Source").and_then(|source| {
            // VideoMediaSource / AudioMediaSource / VideoSequenceSource … wrap one element that
            // holds the reference.
            source.children().find_map(|n| self.follow(n, "Media").or_else(|| self.follow(n, "Sequence")))
        });
        Some(ClipSource { clip, origin })
    }

    /// The project item of a master clip, read once.
    fn master(&mut self, master: Node<'a, 'i>) -> Option<Source> {
        let key = object_id(master)?;
        if let Some(source) = self.sources.get(key) {
            return Some(*source);
        }
        let clips = self.master_clips(master);
        let shelf = self.shelf.get(key).cloned().unwrap_or_default();
        let name = shelf.name.or_else(|| text(master, "Name"));
        let source = self.source_of(&clips, name.as_deref(), shelf.bin)?;
        if let Source::Item(id) = source
            && let Some(label) = shelf.label
            && let Some(item) = self.b.p.item_mut(id)
        {
            item.label = label;
        }
        self.sources.insert(key, source);
        Some(source)
    }

    /// The item of a group of clips (video and audio) made from the same media or sequence.
    fn source_of(&mut self, clips: &[Node<'a, 'i>], name: Option<&str>, bin: Option<BinId>) -> Option<Source> {
        let sources: Vec<ClipSource> = clips.iter().filter_map(|c| self.clip_source(*c)).collect();
        if clips.iter().any(|c| flag(*c, "AdjustmentLayer")) {
            let (width, height) = clips.iter().find_map(|c| frame_size(*c)).unwrap_or((1920, 1080));
            let kind = ItemKind::AdjustmentLayer { width, height, rate: FrameRate::new(30, 1), duration: Tick(3600 * TICKS) };
            return Some(Source::Item(self.b.p.add_item(name.unwrap_or("Adjustment Layer"), Label::Lavender, kind, bin)));
        }
        let origin = sources.iter().find_map(|s| s.origin)?;
        if origin.tag_name().name() == "Sequence" {
            return self.sequence(origin, name, bin).map(Source::Item);
        }
        let Some(file) = text(origin, "FilePath").or_else(|| text(origin, "ActualMediaFilePath")).filter(|p| p.contains(['/', '\\'])) else {
            return Some(Source::Generated);
        };
        let video = self.follow(origin, "VideoStream");
        let audio = self.follow(origin, "AudioStream");
        let still = video.is_some_and(is_still) || kind_from_ext(&file) == MediaKind::Still;
        let duration = video.into_iter().chain(audio).filter_map(|s| int(s, "Duration")).map(Tick).filter(|t| t.0 > 0 && in_bounds(*t)).max();
        let spec = MediaSpec {
            duration: if still { None } else { duration },
            video: video.map(|v| {
                let (w, h) = frame_size(v).unwrap_or((1920, 1080));
                (w, h, rate(v).unwrap_or(FrameRate::new(30, 1)))
            }),
            audio: audio.map(|a| (sample_rate(a).unwrap_or(48_000), channel_count(a).unwrap_or(2))),
            start_tc: None,
            kind: still.then_some(MediaKind::Still),
        };
        let path = resolve_path(&file, self.base_dir);
        let title = name.map(str::to_string).unwrap_or_else(|| file_name(&path).to_string());
        // Two master clips of one file stay two items, as in Premiere: the builder's own key is
        // the path, so the id keeps them apart.
        let key = format!("{}\u{0}{path}", self.sources.len());
        let id = self.b.file_media(&key, &title, &path, &spec, bin);
        if let Some(relative) = text(origin, "RelativePath").map(|r| r.replace('\\', "/")).filter(|r| !r.contains(':') && !r.starts_with('/')) {
            self.relative_paths.insert(path.clone(), relative.trim_start_matches("./").to_string());
        }
        if !still
            && let Some(clip) = sources.first().map(|s| s.clip)
            && let Some(media) = self.b.p.item_mut(id).and_then(|i| i.as_media_mut())
        {
            let (start, end) = (Tick(int(clip, "InPoint").unwrap_or(0)), int(clip, "OutPoint").map(Tick));
            let whole = duration.is_none_or(|d| start.0 <= 0 && end.is_none_or(|e| e >= d));
            if !whole && start.0 >= 0 && end.is_some_and(|e| e > start && in_bounds(e)) {
                (media.mark_in, media.mark_out) = (Some(start), end);
            }
        }
        if let Some(clip) = sources.first().map(|s| s.clip) {
            let markers = self.markers(clip, Tick::ZERO);
            if let Some(media) = self.b.p.item_mut(id).and_then(|i| i.as_media_mut()) {
                media.markers = markers;
            }
        }
        Some(Source::Item(id))
    }

    // ------------------------------------------------------------ sequences

    fn sequence(&mut self, node: Node<'a, 'i>, name: Option<&str>, bin: Option<BinId>) -> Option<ItemId> {
        let key = object_id(node)?;
        if self.open.contains(&key) {
            self.report.warn(format!("sequence \"{}\" contains itself; that clip was left out", name.unwrap_or("Sequence")));
            return None;
        }
        if let Some(id) = self.sequences.get(key) {
            return Some(*id);
        }
        let name = name.map(str::to_string).or_else(|| text(node, "Name")).unwrap_or_else(|| "Sequence".into());
        if self.open.len() >= MAX_NESTING_DEPTH {
            self.report.warn(format!("sequence \"{name}\" is nested too deeply; that clip was left out"));
            return None;
        }
        let groups: Vec<Node> = child(node, "TrackGroups").into_iter().flat_map(|n| n.children()).filter_map(|g| self.follow(g, "Second")).take(16).collect();
        let video = groups.iter().copied().find(|g| g.tag_name().name() == "VideoTrackGroup");
        let audio = groups.iter().copied().find(|g| g.tag_name().name() == "AudioTrackGroup");
        let (width, height) = video.and_then(frame_size).unwrap_or((1920, 1080));
        let fps = video.and_then(|v| child(v, "TrackGroup")).and_then(rate).unwrap_or(FrameRate::new(30, 1));
        // 102 is 29.97 drop-frame and 106 is 59.94 drop-frame; other codes are non-drop.
        let drop = matches!(property(node, "MZ.Sequence.VideoTimeDisplayFormat").as_deref(), Some("102" | "106"));
        let mut settings = settings_for(fps, width, height, drop);
        if let Some(par) = video.and_then(|v| child_text(v, "PixelAspectRatio")).and_then(|t| {
            let (n, d) = t.split_once(',')?;
            Some((n.trim().parse::<u32>().ok()?, d.trim().parse::<u32>().ok()?))
        }) && (1..=65_536).contains(&par.0)
            && (1..=65_536).contains(&par.1)
        {
            settings.par = par;
        }
        if let Some(hz) = audio.and_then(|a| child(a, "TrackGroup")).and_then(sample_rate).filter(|hz| (8_000..=192_000).contains(hz)) {
            settings.sample_rate = hz;
        }
        if let Err(why) = settings.validate() {
            self.report.warn(format!("sequence \"{name}\" has settings Toma does not support ({why}); it was left out"));
            return None;
        }
        let id = self.b.reserve_sequence(&name, settings.clone(), bin);
        self.sequences.insert(key, id);
        self.open.push(key);

        let mut seq = empty_sequence(settings);
        let time = |name: &str| property(node, name).and_then(|s| parse_i64(&s)).map(Tick).filter(|t| in_bounds(*t));
        if let (Some(a), Some(b)) = (time("MZ.WorkInPoint"), time("MZ.WorkOutPoint"))
            && a.0 >= 0
            && b > a
        {
            seq.work_area = Some(TimeRange::from_bounds(a, b));
        }
        seq.mark_in = time("MZ.InPoint").filter(|t| t.0 >= 0);
        seq.mark_out = time("MZ.OutPoint").filter(|t| t.0 > 0 && seq.mark_in.is_none_or(|a| *t > a));
        if let Some(zero) = time("MZ.ZeroPoint") {
            seq.start_timecode = fps.frame_at(zero);
        }
        seq.markers = self.markers(node, Tick::ZERO);
        // Clips by the id of their track item, for the links between them.
        let mut placed: HashMap<&'a str, ClipId> = HashMap::new();
        for (group, kind) in [(video, TrackKind::Video), (audio, TrackKind::Audio)] {
            let Some(group) = group else { continue };
            let nodes: Vec<Node> = path(group, &["TrackGroup", "Tracks"]).into_iter().flat_map(|n| n.children()).filter_map(|n| self.deref(n)).collect();
            if nodes.len() > MAX_IMPORTED_TRACKS {
                self.report.warn(format!("sequence \"{name}\" has more than {MAX_IMPORTED_TRACKS} tracks of one kind; the rest were left out"));
            }
            for (index, track) in nodes.into_iter().take(MAX_IMPORTED_TRACKS).enumerate() {
                let track = self.track(track, kind, index, (f64::from(width), f64::from(height)), &mut placed);
                seq.tracks_mut(kind).push(track);
            }
        }
        // Captions are in a data track group; Premiere writes an empty one for sequences without any.
        let data: usize = groups
            .iter()
            .filter(|g| !matches!(g.tag_name().name(), "VideoTrackGroup" | "AudioTrackGroup"))
            .filter_map(|g| path(*g, &["TrackGroup", "Tracks"]))
            .map(|tracks| tracks.children().filter(Node::is_element).count())
            .sum();
        if data > 0 {
            self.report.warn(format!("sequence \"{name}\" has {data} caption or data track(s), which are not supported; they were left out"));
        }
        self.links(node, &mut seq, &placed);
        self.open.pop();
        self.b.put_sequence(id, seq);
        Some(id)
    }

    fn track(&mut self, node: Node<'a, 'i>, kind: TrackKind, index: usize, frame: (f64, f64), placed: &mut HashMap<&'a str, ClipId>) -> Track {
        let mut track = self.b.track(kind, index);
        let Some(clip_track) = child(node, "ClipTrack") else { return track };
        if let Some(t) = child(clip_track, "Track") {
            if let Some(name) = text(t, "Name") {
                track.name = name;
            }
            track.locked = flag(t, "IsLocked");
            // Old projects don't say; sync lock is on by default.
            track.sync_lock = child(t, "IsSyncLocked").is_none() || flag(t, "IsSyncLocked");
            match kind {
                TrackKind::Video => track.enabled = !flag(t, "IsMuted"),
                TrackKind::Audio => track.muted = flag(t, "IsMuted"),
            }
        }
        if let Some(audio) = child(node, "AudioTrack") {
            track.solo = flag(audio, "Solo");
            track.channels = match int(audio, "ChannelType") {
                Some(0) => AudioChannels::Mono,
                Some(2) => AudioChannels::Surround51,
                _ => AudioChannels::Stereo,
            };
            self.track_mix(audio, &mut track);
        }
        let list = |tag: &str| -> Vec<Node<'a, 'i>> {
            path(clip_track, &[tag, "TrackItems"]).into_iter().flat_map(|n| n.children()).filter_map(|n| self.deref(n)).collect()
        };
        let (clips, transitions) = (list("ClipItems"), list("TransitionItems"));
        let mut items: Vec<(Option<&'a str>, TrackItem)> = Vec::new();
        for clip in clips {
            if !self.take_place() {
                break;
            }
            if let Some(item) = self.clip(clip, kind, frame) {
                items.push((clip.attribute("ObjectID"), item));
            }
        }
        // A track holds one clip at a time; a damaged file may say otherwise.
        items.sort_by_key(|(_, i)| i.start);
        for (key, item) in items {
            if track.items.last().is_some_and(|last| last.end() > item.start) {
                self.report.warn(format!("clip \"{}\" overlaps another on {}; it was left out", item.name, track.name));
                continue;
            }
            if let Some(key) = key {
                placed.insert(key, item.id);
            }
            track.items.push(item);
        }
        for node in transitions {
            if !self.take_place() {
                break;
            }
            if let Some(t) = self.transition(node, kind, &track.items) {
                track.transitions.push(t);
            }
        }
        track
    }

    /// The fader of an audio track. A panner off its centre (0.5) and inserts are named, not carried.
    fn track_mix(&mut self, audio: Node<'a, 'i>, track: &mut Track) {
        let params = |r: &Self, component: Node<'a, 'i>| -> Vec<Node<'a, 'i>> {
            let list = component.descendants().find(|n| n.tag_name().name() == "Params");
            list.into_iter().flat_map(|p| p.children()).filter_map(|p| r.deref(p)).take(64).collect()
        };
        if let Some(panner) = self.follow(audio, "Panner")
            && params(self, panner).into_iter().map(number_param).any(|(v, animated)| animated || v.is_some_and(|v| (v - 0.5).abs() > 1e-6))
        {
            self.report.warn(format!("the pan of {} was left out", track.name));
        }
        let Some(chain) = child(audio, "ComponentOwner").and_then(|o| self.follow(o, "Components")) else { return };
        let components: Vec<Node> =
            path(chain, &["ComponentChain", "Components"]).into_iter().flat_map(|n| n.children()).filter_map(|n| self.deref(n)).take(64).collect();
        for component in components {
            match component.tag_name().name() {
                // The fader is a plain gain: its upper bound, 5.623, is the +15 dB it stops at.
                "AudioFader" => {
                    let (gain, animated) = params(self, component).first().map_or((None, false), |p| number_param(*p));
                    if animated {
                        self.report.warn(format!("the volume automation of {} was left out", track.name));
                    }
                    if let Some(gain) = gain.filter(|g| *g > 0.0) {
                        track.volume_db = (20.0 * gain.log10()).clamp(-287.5, 15.0);
                    }
                }
                "AudioMeter" => {}
                _ => {
                    let match_name = text(component, "FilterMatchName").unwrap_or_default();
                    let shown = unsupported_name(&match_name, &component_display_name(component).unwrap_or_default());
                    self.report.warn(format!("track effect \"{shown}\" on {} was left out", track.name));
                }
            }
        }
    }

    /// Take `cost` bytes from the budget for data several clips may share.
    fn spend(&mut self, cost: usize) -> bool {
        match self.shared_bytes.checked_sub(cost) {
            Some(left) => {
                self.shared_bytes = left;
                true
            }
            None => {
                self.report.warn("the project has too many effects and markers; some were left out");
                false
            }
        }
    }

    fn take_place(&mut self) -> bool {
        self.placed += 1;
        if self.placed == MAX_PLACED + 1 {
            self.report.warn("the project has too many clips; the rest were left out");
        }
        self.placed <= MAX_PLACED
    }

    /// The timeline range of a clip or transition. A missing start is zero.
    fn range(&mut self, node: Node<'a, 'i>, what: &str) -> Option<(Tick, Tick)> {
        let item = child(node, "TrackItem")?;
        let (start, end) = (Tick(int(item, "Start").unwrap_or(0)), Tick(int(item, "End").unwrap_or(0)));
        if start.0 < 0 || end <= start || !in_bounds(end) {
            self.report.warn(format!("{what} has an invalid position; it was left out"));
            return None;
        }
        Some((start, end - start))
    }

    fn clip(&mut self, node: Node<'a, 'i>, kind: TrackKind, frame: (f64, f64)) -> Option<TrackItem> {
        let base = child(node, "ClipTrackItem")?;
        let sub = self.follow(base, "SubClip")?;
        let clip_node = self.follow(sub, "Clip")?;
        let name = text(sub, "Name");
        let master = self.follow(sub, "MasterClip");
        let found = match master {
            Some(master) => self.master(master),
            None => self.source_of(&[clip_node], name.as_deref(), None),
        };
        let name = name.or_else(|| master.and_then(|m| text(m, "Name"))).unwrap_or_else(|| "Clip".into());
        let (start, duration) = self.range(base, &format!("clip \"{name}\""))?;
        let ClipSource { clip, .. } = self.clip_source(clip_node)?;
        let id = match found {
            Some(Source::Item(id)) => id,
            Some(Source::Generated) => {
                self.report.warn(format!("\"{name}\" is a title or generated clip, whose content Premiere keeps in a private format; it was left out"));
                return None;
            }
            None => {
                self.report.warn(format!("the source of clip \"{name}\" is missing from the project; it was left out"));
                return None;
            }
        };
        if self.b.p.item(id).is_some_and(|i| i.as_sequence().is_some()) {
            self.nested.insert(id);
        }
        let in_point = Tick(int(clip, "InPoint").unwrap_or(0));
        if !in_bounds(in_point) {
            self.report.warn(format!("clip \"{name}\" has an invalid position; it was left out"));
            return None;
        }
        // Stills and adjustment layers have no time of their own: Premiere puts their In point an
        // hour into an endless source, and counts their keyframes from there.
        let timeless = self.b.p.item(id).is_some_and(|i| match &i.kind {
            ItemKind::Media(m) => m.info.kind == MediaKind::Still,
            ItemKind::AdjustmentLayer { .. } => true,
            _ => false,
        });
        let source_in = if timeless { Tick::ZERO } else { in_point };
        let mut item = self.b.clip(id, kind, &name, start, duration, source_in);
        if let Some(color) = label(property(clip, "asl.clip.label.name")) {
            item.label = color;
        }
        item.enabled = !child(base, "TrackItem").is_some_and(|t| flag(t, "IsMuted"));
        if !timeless {
            if let Some(speed) = text(clip, "PlaybackSpeed").and_then(|s| s.parse::<f64>().ok()).filter(|s| s.is_finite() && *s != 0.0) {
                item.speed = speed.abs().clamp(0.0001, 1000.0);
                item.reverse = speed < 0.0;
            }
            if flag(clip, "PlayBackwards") {
                item.reverse = true;
            }
        }
        if kind == TrackKind::Audio {
            item.source_channels = self.source_channels(clip_node, id);
        }
        item.markers = self.markers(clip, if timeless { in_point } else { Tick::ZERO });
        let source = self
            .b
            .p
            .item(id)
            .and_then(|i| match &i.kind {
                ItemKind::Media(m) => m.info.video.as_ref().map(|v| (v.width, v.height)),
                ItemKind::Sequence(s) => Some((s.settings.width, s.settings.height)),
                _ => None,
            })
            .map_or(frame, |(w, h)| (f64::from(w), f64::from(h)));
        let space = PointSpace { frame, source, normalized: true };
        if let Some(chain) = child(base, "ComponentOwner").and_then(|o| self.follow(o, "Components")) {
            self.effects(chain, &mut item, if timeless { in_point.0 } else { 0 }, space);
        }
        Some(item)
    }

    /// The channels of the source an audio clip plays; empty for the ordinary first two.
    fn source_channels(&self, clip: Node<'a, 'i>, id: ItemId) -> Vec<u16> {
        let channels: Vec<u16> = child(clip, "SecondaryContents")
            .into_iter()
            .flat_map(|n| n.children())
            .filter_map(|n| self.deref(n))
            .filter_map(|n| int(n, "ChannelIndex").or(Some(0)))
            .filter_map(|n| u16::try_from(n).ok())
            .take(3)
            .collect();
        let mono = self.b.p.item(id).and_then(|i| i.as_media()).is_some_and(|m| m.info.audio_streams.first().is_none_or(|a| a.channels < 2));
        match channels.as_slice() {
            [0, 1] => Vec::new(),
            [0] if mono => Vec::new(),
            [_] | [_, _] => channels,
            _ => Vec::new(),
        }
    }

    // ------------------------------------------------------------ effects

    fn effects(&mut self, chain: Node<'a, 'i>, item: &mut TrackItem, anchor_in: i64, space: PointSpace) {
        let components: Vec<Node> =
            path(chain, &["ComponentChain", "Components"]).into_iter().flat_map(|n| n.children()).filter_map(|n| self.deref(n)).take(1000).collect();
        for component in components {
            let params = component.descendants().find(|n| n.tag_name().name() == "Params");
            let cost =
                component.range().len() + params.into_iter().flat_map(|p| p.children()).filter_map(|p| self.deref(p)).map(|p| p.range().len()).sum::<usize>();
            if !self.spend(cost) {
                return;
            }
            let match_name = ["MatchName", "FilterMatchName"].iter().find_map(|t| text(component, t)).unwrap_or_default();
            let display = component_display_name(component).unwrap_or_default();
            let shown = unsupported_name(&match_name, &display);
            let Some(effect) = resolve_effect(&match_name, &display) else {
                self.report.warn(format!("effect \"{shown}\" has no equivalent and was left out"));
                continue;
            };
            if effect == "time_remap" {
                self.report.warn(format!("clip \"{}\" changes speed over time; it plays at its average speed", item.name));
                continue;
            }
            match parse_component(effect, &match_name, component, anchor_in, space, self.objects) {
                Ok((mut instance, dropped)) => {
                    if !dropped.is_empty() {
                        self.report.info(format!("effect \"{shown}\": not carried over: {}", dropped.join(", ")));
                    }
                    if child(component, "SubComponents").is_some_and(|s| s.children().any(|n| n.is_element())) {
                        self.report.warn(format!("the masks of effect \"{shown}\" were left out"));
                    }
                    centre_points(&mut instance, space);
                    match item.effect_mut(effect).filter(|e| e.def().is_some_and(|d| d.intrinsic)) {
                        Some(own) => *own = instance,
                        None => item.effects.push(instance),
                    }
                }
                Err(_) => self.report.warn(format!("effect \"{shown}\" could not be read and was left out")),
            }
        }
    }

    fn transition(&mut self, node: Node<'a, 'i>, kind: TrackKind, items: &[TrackItem]) -> Option<Transition> {
        let base = child(node, "TransitionTrackItem")?;
        let display = text(base, "DisplayName").unwrap_or_default();
        let (start, duration) = self.range(base, &format!("transition \"{display}\""))?;
        let cut = start + Tick(int(base, "Alignment").unwrap_or(0).clamp(0, duration.0));
        let near = |t: Tick| (t.0 - cut.0).unsigned_abs();
        // Clips meet the cut exactly in every file seen; one frame of slack costs nothing.
        let slack = (TICKS / 24) as u64;
        let from = items.iter().filter(|i| near(i.end()) <= slack).min_by_key(|i| near(i.end())).map(|i| i.id);
        let to = items.iter().filter(|i| near(i.start) <= slack).min_by_key(|i| near(i.start)).map(|i| i.id);
        // The flags say which sides take part, not which clips exist.
        let side = |tag: &str, id: Option<ClipId>| if child(base, tag).is_none() || flag(base, tag) { id } else { None };
        let (from, to) = (side("HasOutgoingClip", from), side("HasIncomingClip", to));
        if from.is_none() && to.is_none() {
            self.report.warn(format!("transition \"{display}\" touches no clip; it was left out"));
            return None;
        }
        let offset = (cut - start).0;
        let align = match (from, to) {
            (None, _) => TransitionAlign::StartAtCut,
            (_, None) => TransitionAlign::EndAtCut,
            _ if offset <= duration.0 / 4 => TransitionAlign::StartAtCut,
            _ if offset >= duration.0 / 4 * 3 => TransitionAlign::EndAtCut,
            _ => TransitionAlign::CenterAtCut,
        };
        let name = text(base, "MatchName").map(|m| plain_name(&m)).unwrap_or(display);
        let effect = transition_effect(&name, kind == TrackKind::Audio, self.report);
        Some(Transition { id: TransitionId(self.b.alloc()), effect, start, duration, from, to, align, reverse: flag(node, "Reverse") })
    }

    // ------------------------------------------------------------ links and markers

    /// Linked video and audio: each `Link` lists the track items that move together.
    fn links(&mut self, node: Node<'a, 'i>, seq: &mut toma_project::Sequence, placed: &HashMap<&'a str, ClipId>) {
        let Some(container) = path(node, &["PersistentGroupContainer", "LinkContainer"]) else { return };
        let mut link_of: BTreeMap<ClipId, u64> = BTreeMap::new();
        let mut seen = HashSet::new();
        let links: Vec<Node> = container.descendants().filter_map(|n| self.deref(n)).filter(|n| n.tag_name().name() == "Link" && seen.insert(*n)).collect();
        for link in links {
            let ids: BTreeSet<ClipId> = link.descendants().filter_map(reference).filter_map(|r| placed.get(r)).copied().collect();
            if ids.len() > 1 {
                let link = self.b.link_id();
                link_of.extend(ids.into_iter().map(|id| (id, link)));
            }
        }
        for item in seq.all_tracks_mut().flat_map(|t| &mut t.items) {
            if let Some(link) = link_of.get(&item.id) {
                item.link = Some(*link);
            }
        }
    }

    /// The markers of a clip or sequence, each a JSON description inside a `Marker` object.
    fn markers(&mut self, owner: Node<'a, 'i>, origin: Tick) -> Vec<Marker> {
        let Some(list) = child(owner, "MarkerOwner").and_then(|o| self.follow(o, "Markers")) else { return Vec::new() };
        let mut out = Vec::new();
        let nodes: Vec<Node> = list.descendants().filter_map(|n| self.deref(n)).filter(|n| n.tag_name().name() == "Marker").collect();
        if !self.spend(list.range().len() + nodes.iter().map(|n| n.range().len()).sum::<usize>()) {
            return out;
        }
        for node in nodes {
            let Some(json) = node.descendants().filter_map(|n| n.text()).find(|t| t.contains("mStartTime")) else { continue };
            let Ok(value) = serde_json::from_str::<serde_json::Value>(json) else {
                self.report.warn("a marker could not be read and was left out");
                continue;
            };
            let value = value.get("DVAMarker").unwrap_or(&value);
            let ticks = |key: &str| value.get(key).and_then(|t| t.get("ticks").unwrap_or(t).as_i64()).map(Tick);
            let string = |key: &str| value.get(key).and_then(|s| s.as_str()).unwrap_or_default().to_string();
            let start = ticks("mStartTime").unwrap_or(Tick::ZERO) - origin;
            let duration = ticks("mDuration").unwrap_or(Tick::ZERO);
            if start.0 < 0 || duration.0 < 0 || !in_bounds(start + duration) {
                continue;
            }
            out.push(Marker {
                url: String::new(),
                author: String::new(),
                custom_color: None,
                id: MarkerId(self.b.alloc()),
                start,
                duration,
                name: string("mName"),
                comment: string("mComment"),
                kind: match string("mType").as_str() {
                    "Chapter" => MarkerKind::Chapter,
                    "Segmentation" => MarkerKind::Segmentation,
                    "WebLink" => MarkerKind::WebLink,
                    "FLVCuePoint" => MarkerKind::FlashCue,
                    _ => MarkerKind::Comment,
                },
                color: Label::Green,
            });
        }
        out.sort_by_key(|m| m.start);
        out
    }
}

fn is_still(stream: Node<'_, '_>) -> bool {
    flag(stream, "IsStill") || flag(stream, "Infinite")
}

/// Channels of an `AudioChannelLayout` list.
fn channel_count(stream: Node<'_, '_>) -> Option<u32> {
    let layout: serde_json::Value = serde_json::from_str(&child_text(stream, "AudioChannelLayout")?).ok()?;
    u32::try_from(layout.as_array()?.len()).ok().filter(|n| (1..=64).contains(n))
}

/// `AE.ADBE Dip To Black New` → `Dip To Black`. Match names are English in every language.
fn plain_name(match_name: &str) -> String {
    let name = match_name.trim();
    let name = name.strip_prefix("AE.").unwrap_or(name);
    let name = name.strip_prefix("ADBE ").unwrap_or(name);
    name.strip_suffix(" New").unwrap_or(name).to_string()
}

/// A still Position or Anchor Point in the exact centre stays "auto", so it follows the picture's
/// real size once the file is linked.
fn centre_points(effect: &mut EffectInstance, space: PointSpace) {
    if effect.effect != "motion" {
        return;
    }
    for (name, size) in [("position", space.frame), ("anchor", space.source)] {
        let centre = Vec2::new(size.0 / 2.0, size.1 / 2.0);
        if let Some(param) = effect.params.get_mut(name)
            && param.keyframes.is_empty()
            && matches!(&param.value, ParamValue::Vec2(v) if (v.x - centre.x).abs() < 1e-6 && (v.y - centre.y).abs() < 1e-6)
        {
            *param = Param::new(ParamValue::Vec2(Vec2::new(f64::NAN, f64::NAN)));
        }
    }
}

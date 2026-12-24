//! The footage in the project: what there is, and what it looks like.

use std::sync::Arc;

use serde_json::{Value, json};
use toma_project::{ItemId, ItemKind, ProjectItem, SequenceSettings, TrackKind};
use toma_time::{Tick, TimeRange};

use crate::Editor;
use crate::args::{self, round};
use crate::look::{self, Sheet};
use crate::view::Plan;

/// Most media one answer lists.
const LISTED: usize = 150;

impl Editor<'_> {
    /// The media item `v` names: its id, or its exact name when only one has it.
    pub(crate) fn item(&self, v: &Value) -> Result<ItemId, String> {
        let known = "read_media lists the items and their ids";
        if let Some(n) = v.as_u64() {
            let id = ItemId(n);
            return if self.session.project.item(id).is_some() { Ok(id) } else { Err(format!("there is no media item {n}: {known}")) };
        }
        let name = v.as_str().ok_or_else(|| format!("`item` must be an item's id: {known}"))?;
        let mut same = self.session.project.items.iter().filter(|(_, i)| i.name == name && !matches!(i.kind, ItemKind::Graphic { .. }));
        match (same.next(), same.next()) {
            (Some((id, _)), None) => Ok(*id),
            (Some(_), Some(_)) => Err(format!("more than one item is called `{name}`: use its id")),
            _ => Err(format!("there is no media item called `{name}`: {known}")),
        }
    }

    fn media_entry(&self, id: ItemId, i: &ProjectItem) -> Value {
        let (video, audio) = self.session.project.source_streams(id);
        let mut out = json!({"item": id.0, "name": i.name, "type": i.type_label()});
        let still = matches!(&i.kind, ItemKind::Media(m) if matches!(m.info.kind, toma_media::MediaKind::Still));
        if let Some(o) = out.as_object_mut() {
            if !still {
                o.insert("seconds".into(), json!(round(i.duration().seconds())));
            }
            if video && let Some((w, h)) = self.session.project.source_size(id) {
                o.insert("size".into(), json!(format!("{w}x{h}")));
                if !still {
                    o.insert("fps".into(), json!(round(i.frame_rate().as_f64())));
                }
            }
            o.insert("sound".into(), json!(audio));
            if self.session.media.offline_status(id).is_some() {
                o.insert("offline".into(), json!(true));
            }
        }
        out
    }

    pub(crate) fn read_media(&self, input: &Value) -> Result<Value, String> {
        let wanted = args::text(input, "query")?.unwrap_or("").to_lowercase();
        let matching: Vec<_> =
            self.session.project.items.iter().filter(|(_, i)| !matches!(i.kind, ItemKind::Graphic { .. }) && i.name.to_lowercase().contains(&wanted)).collect();
        let listed: Vec<Value> = matching.iter().take(LISTED).map(|(id, i)| self.media_entry(**id, i)).collect();
        let mut out = json!({"items": listed});
        if let Some(o) = out.as_object_mut() {
            if matching.len() > LISTED {
                o.insert("note".into(), json!(format!("Only the first {LISTED} of {} are listed: narrow it with `query`.", matching.len())));
            }
            if self.session.project.items.is_empty() {
                o.insert("note".into(), json!("The project has no footage: ask the person to import it. Titles and colour cards need none."));
            }
        }
        Ok(out)
    }

    /// Frames of one item, or of several, in one picture.
    pub(crate) fn view_media(&self, input: &Value) -> Result<Plan, String> {
        let named = args::list(input, "items", look::MOST_FRAMES)?;
        let one = input.get("item").filter(|v| !v.is_null());
        let ids = match one {
            Some(v) => vec![self.item(v)?],
            None if !named.is_empty() => named.iter().map(|v| self.item(v)).collect::<Result<_, _>>()?,
            None => return Err("give `item`, or `items` to see one frame of each".into()),
        };
        if one.is_none() {
            let shots = ids.iter().map(|id| (*id, self.length(*id) / 2.0)).collect::<Vec<_>>();
            return self.source_sheet(&shots);
        }
        let Some(id) = ids.first().copied() else { return Err("give `item`".into()) };
        let length = self.length(id);
        let times = look::times(input, length, 9)?;
        self.source_sheet(&times.iter().map(|t| (id, *t)).collect::<Vec<_>>())
    }

    fn length(&self, id: ItemId) -> f64 {
        self.session.project.item(id).map_or(0.0, |i| i.duration().seconds())
    }

    /// Source frames are drawn through a throwaway copy of the project where each has a sequence of
    /// its own: the same decoding and colour as the monitors, and nothing changes.
    fn source_sheet(&self, shots: &[(ItemId, f64)]) -> Result<Plan, String> {
        let sheet = Sheet::new(shots.len());
        let mut copy = (*self.session.project).clone();
        let mut frames = Vec::with_capacity(shots.len());
        let mut listed = Vec::with_capacity(shots.len());
        for (id, at) in shots {
            let item = self.session.project.item(*id).ok_or("the item is gone")?;
            if !self.session.project.source_streams(*id).0 {
                return Err(format!("`{}` has no picture to look at", item.name));
            }
            let (width, height) = self.session.project.source_size(*id).ok_or_else(|| format!("`{}` is not available: its file may be offline", item.name))?;
            toma_project::validate_frame_size(width, height)?;
            let settings = SequenceSettings { width, height, frame_rate: item.frame_rate(), ..Default::default() };
            let rate = settings.frame_rate;
            let sequence = copy.new_sequence("view", settings, 1, 0, None);
            let t = rate.snap(Tick::from_seconds_f64(*at));
            let shown = TimeRange::new(t, rate.frame_duration());
            let clip = copy.make_track_item(*id, TrackKind::Video, Tick::ZERO, shown, rate).ok_or_else(|| format!("`{}` cannot be shown", item.name))?;
            if let Some(track) = copy.sequence_mut(sequence).and_then(|q| q.video_tracks.first_mut()) {
                track.items.push(clip);
            }
            frames.push((sequence, Tick::ZERO, sheet.scale(width, height)));
            listed.push(json!({"item": id.0, "name": item.name, "at": round(t.seconds())}));
        }
        Ok(Plan { sheet, project: Arc::new(copy), frames, listed, media: self.session.media.clone(), services: self.session.services.clone() })
    }
}

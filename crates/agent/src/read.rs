//! The open sequence as a model reads it: tracks and clips, in seconds.

use serde_json::{Map, Value, json};
use toma_project::{ItemKind, Track, TrackItem};

use crate::args::{self, round};
use crate::{Editor, NO_SEQUENCE};

/// Most clips one answer lists.
const LISTED: usize = 300;

impl Editor<'_> {
    pub(crate) fn read_sequence(&self, input: &Value) -> Result<Value, String> {
        let q = self.session.active_sequence().ok_or(NO_SEQUENCE)?;
        let from = args::seconds(input, "from")?.unwrap_or(0.0);
        let to = args::seconds(input, "to")?.unwrap_or(f64::INFINITY);
        let mut left = LISTED;
        let mut cut = false;
        let mut tracks = Vec::new();
        let named = |prefix: &str, i: usize| format!("{prefix}{}", i + 1);
        let all = q.video_tracks.iter().enumerate().map(|(i, t)| (named("V", i), t)).chain(q.audio_tracks.iter().enumerate().map(|(i, t)| (named("A", i), t)));
        for (name, t) in all {
            let inside: Vec<&TrackItem> = t.items.iter().filter(|i| i.end().seconds() > from && i.start.seconds() < to).collect();
            cut |= inside.len() > left;
            let clips: Vec<Value> = inside.iter().take(left).map(|i| self.clip_entry(i, t)).collect();
            left -= clips.len();
            let mut entry = json!({"track": name, "clips": clips});
            if let Some(o) = entry.as_object_mut() {
                flags(o, t);
            }
            tracks.push(entry);
        }
        let captions: Vec<Value> = q
            .caption_tracks
            .iter()
            .flat_map(|t| &t.captions)
            .filter(|c| (c.start + c.duration).seconds() > from && c.start.seconds() < to)
            .take(LISTED)
            .map(|c| json!({"caption": c.id.0, "start": round(c.start.seconds()), "end": round((c.start + c.duration).seconds()), "text": c.text}))
            .collect();
        let name = self.session.state.active_sequence.and_then(|s| self.session.project.item(s)).map_or("", |i| i.name.as_str());
        let mut out = json!({
            "name": name, "width": q.settings.width, "height": q.settings.height, "fps": round(q.settings.frame_rate.as_f64()),
            "seconds": round(q.duration().seconds()), "tracks": tracks, "captions": captions,
        });
        if cut && let Some(o) = out.as_object_mut() {
            o.insert("note".into(), json!(format!("Only {LISTED} clips are listed: read the rest with `from` and `to`.")));
        }
        Ok(out)
    }

    fn clip_entry(&self, i: &TrackItem, t: &Track) -> Value {
        let mut o = Map::new();
        o.insert("clip".into(), json!(i.id.0));
        o.insert("name".into(), json!(i.name));
        o.insert("start".into(), json!(round(i.start.seconds())));
        o.insert("end".into(), json!(round(i.end().seconds())));
        let graphic = self.session.project.item(i.item).is_some_and(|p| matches!(p.kind, ItemKind::Graphic { .. }));
        if graphic {
            let texts: Vec<String> = i.effects.iter().filter_map(|e| e.param("text")).filter_map(|p| p.text_ref_at(i.source_in).map(str::to_string)).collect();
            o.insert("texts".into(), json!(texts));
        } else {
            o.insert("item".into(), json!(i.item.0));
            o.insert("source_in".into(), json!(round(i.source_in.seconds())));
        }
        if (i.speed - 1.0).abs() > 1e-9 {
            o.insert("speed".into(), json!(round(i.speed)));
        }
        if i.reverse {
            o.insert("reverse".into(), json!(true));
        }
        if !i.enabled {
            o.insert("disabled".into(), json!(true));
        }
        if i.gain_db != 0.0 {
            o.insert("gain_db".into(), json!(round(i.gain_db)));
        }
        let added: Vec<&str> =
            i.effects.iter().filter(|e| !toma_project::graphic::is_layer(e)).filter_map(|e| e.def()).filter(|d| !d.intrinsic).map(|d| d.name).collect();
        if !added.is_empty() {
            o.insert("effects".into(), json!(added));
        }
        if let Some(tr) = t.transitions.iter().find(|x| x.to == Some(i.id)) {
            let name = tr.effect.def().map_or("", |d| d.name);
            o.insert("transition_in".into(), json!({"name": name, "seconds": round(tr.duration.seconds())}));
        }
        if t.transitions.iter().any(|x| x.from == Some(i.id) && x.to.is_none()) {
            o.insert("fades_out".into(), json!(true));
        }
        Value::Object(o)
    }
}

fn flags(o: &mut Map<String, Value>, t: &Track) {
    for (key, on) in [("locked", t.locked), ("muted", t.muted), ("hidden", !t.enabled)] {
        if on {
            o.insert(key.into(), json!(true));
        }
    }
    if t.volume_db != 0.0 {
        o.insert("volume_db".into(), json!(round(t.volume_db)));
    }
}

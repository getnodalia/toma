//! Music, narration and effects laid under the picture.

use serde_json::{Value, json};
use toma_project::{ClipId, TrackItem, TrackKind};
use toma_time::{Tick, TimeRange};

use crate::args::{self, round};
use crate::cut::Placed;
use crate::{Editor, NO_SEQUENCE};

/// What a sound is, with the level it usually sits at and its fades, in seconds.
const ROLES: [(&str, f64, f64, f64); 4] = [("music", -12.0, 1.0, 2.0), ("voice", 0.0, 0.0, 0.0), ("effect", -6.0, 0.0, 0.0), ("ambience", -18.0, 1.0, 1.0)];
pub const ROLE_NAMES: [&str; 4] = ["music", "voice", "effect", "ambience"];

impl Editor<'_> {
    /// The first audio track from A2 on with nothing in `range`, made when there is none. A1 is
    /// for the sound of the shots.
    fn free_audio_track(&mut self, range: TimeRange) -> Result<usize, String> {
        let q = self.session.active_sequence().ok_or(NO_SEQUENCE)?;
        let free = |t: &toma_project::Track| !t.locked && !t.items.iter().any(|i| i.range().overlaps(&range));
        let found = q.audio_tracks.iter().enumerate().skip(1).find(|(_, t)| free(t)).map(|(i, _)| i + 1);
        let number = found.unwrap_or(q.audio_tracks.len().max(1) + 1);
        self.track_up_to(TrackKind::Audio, number)?;
        Ok(number)
    }

    pub(crate) fn sound(&mut self, input: &Value, placed: &[Placed]) -> Result<Value, String> {
        let role = args::text(input, "role")?.unwrap_or("music");
        let (_, level, fade_in, fade_out) =
            *ROLES.iter().find(|r| r.0 == role).ok_or_else(|| format!("`role` must be one of {}, not `{role}`", ROLE_NAMES.join(", ")))?;
        let id = self.item(input.get("item").ok_or("give `item`")?)?;
        let item = self.session.project.item(id).ok_or("the item is gone")?;
        if !self.session.project.source_streams(id).1 {
            return Err(format!("`{}` has no sound", item.name));
        }
        let whole = item.duration().seconds();
        let from = args::seconds(input, "in")?.unwrap_or(0.0);
        if from >= whole {
            return Err(format!("`{}` lasts {} s", item.name, round(whole)));
        }
        let start = self.moment(input, placed, Tick::ZERO)?;
        // Without a length it runs to the end of the picture, or to its own.
        let picture = self.session.active_sequence().map_or(Tick::ZERO, picture_end);
        let left = (picture - start).seconds();
        let wanted = args::number(input, "seconds", 0.05, args::LONGEST)?.unwrap_or(if left > 0.0 && role != "effect" { left } else { whole });
        let length = wanted.min(whole - from);
        let track = self.free_audio_track(TimeRange::new(start, self.frame(length)))?;
        let made = self.exec(
            "timeline.place",
            json!({"item": id.0, "audioTrack": format!("A{track}"), "time": start.0, "sourceIn": {"seconds": from}, "duration": {"seconds": length}, "video": false}),
        )?;
        let clip = made.get("clips").and_then(|c| c.get(0)).and_then(Value::as_u64).ok_or("the sound could not be placed")?;
        let db = args::number(input, "volume_db", -60.0, 12.0)?.unwrap_or(level);
        self.exec("clip.audioGain", json!({"clips": [clip], "mode": "set", "db": db}))?;
        for (key, usual, edge) in [("fade_in", fade_in, "in"), ("fade_out", fade_out, "out")] {
            let fade = args::number(input, key, 0.0, 30.0)?.unwrap_or(usual).min(length / 2.0);
            if fade > 0.0 {
                self.exec("sequence.applyAudioTransition", json!({"clip": clip, "effect": "constant_power", "frames": self.frames(fade), "edge": edge}))?;
            }
        }
        let kind = match role {
            "voice" => "dialogue",
            "effect" => "sfx",
            other => other,
        };
        self.exec("essentialSound.setType", json!({"clips": [clip], "type": kind}))?;
        if args::flag(input, "duck")?.unwrap_or(false) && !matches!(role, "music" | "ambience") {
            return Err("only music and ambience can `duck`".into());
        }
        let i = self.clip(ClipId(clip)).ok_or("the sound did not stay on the timeline")?;
        let mut out = json!({"clip": clip, "track": format!("A{track}"), "start": round(i.start.seconds()), "end": round(i.end().seconds()), "volume_db": db});
        if wanted > length + 0.05
            && let Some(o) = out.as_object_mut()
        {
            o.insert("note".into(), json!(format!("it is {} s shorter than asked: the recording ends there", round(wanted - length))));
        }
        Ok(out)
    }

    /// Lowers a clip while anything else that is not music is heard. Done once every sound of the
    /// call is in its place.
    pub(crate) fn duck(&mut self, clip: u64) -> Result<(), String> {
        self.exec(
            "essentialSound.set",
            json!({"clips": [clip], "values": {"ducking.enabled": true, "ducking.against": ["dialogue"], "ducking.againstUntyped": true}}),
        )?;
        self.exec("essentialSound.generateDucking", json!({"clips": [clip]})).map(|_| ())
    }
}

/// Where the last picture ends.
pub fn picture_end(q: &toma_project::Sequence) -> Tick {
    q.video_tracks.iter().flat_map(|t| &t.items).map(TrackItem::end).max().unwrap_or(Tick::ZERO)
}

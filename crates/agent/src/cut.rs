//! `build_cut`: many shots with their titles, music and captions, in one call.

use serde_json::{Value, json};
use toma_project::{ClipId, TrackItem, TrackKind};
use toma_time::Tick;

use crate::args::{self, round};
use crate::{Editor, NO_SEQUENCE};

/// Most shots one call lays down.
pub const MOST_SHOTS: usize = 120;
/// Most titles, and most captions, one call adds.
pub const MOST_TEXTS: usize = 200;
/// How far a slow move goes: the picture grows by this much from one end of the shot to the other.
const MOVE: f64 = 0.08;
/// How much larger than the frame the picture is while it pans.
const PAN_ROOM: f64 = 0.12;
pub const MOVES: [&str; 4] = ["zoom_in", "zoom_out", "pan_left", "pan_right"];

/// Where a shot went.
#[derive(Clone, Copy)]
pub struct Placed {
    pub clip: ClipId,
    pub start: Tick,
    pub end: Tick,
}

impl Editor<'_> {
    pub(crate) fn clip(&self, id: ClipId) -> Option<&TrackItem> {
        self.session.active_sequence()?.find_item(id).map(|(_, i)| i)
    }

    /// Makes sure the sequence has the `number`th track of a kind (1 is V1 or A1).
    pub(crate) fn track_up_to(&mut self, kind: TrackKind, number: usize) -> Result<(), String> {
        let have = self.session.active_sequence().ok_or(NO_SEQUENCE)?.tracks(kind).len();
        let missing = number.saturating_sub(have);
        if missing > 0 {
            let (video, audio) = if kind == TrackKind::Video { (missing, 0) } else { (0, missing) };
            self.exec("sequence.addTracks", json!({"video": video, "audio": audio}))?;
        }
        Ok(())
    }

    pub(crate) fn build_cut(&mut self, input: &Value) -> Result<Value, String> {
        if self.session.active_sequence().is_none() {
            return Err(NO_SEQUENCE.into());
        }
        let shots = args::list(input, "shots", MOST_SHOTS)?;
        let titles = args::list(input, "titles", MOST_TEXTS)?;
        let sounds = args::list(input, "sounds", MOST_TEXTS)?;
        let captions = args::list(input, "captions", MOST_TEXTS)?;
        let fades = input.get("fade_in").or(input.get("fade_out")).is_some();
        if shots.is_empty() && titles.is_empty() && sounds.is_empty() && captions.is_empty() && !fades {
            return Err("give `shots`, `titles`, `sounds`, `captions` or a fade".into());
        }
        let named = |what: &str, i: usize, e: String| format!("{what} {}: {e}", i + 1);
        let mut placed: Vec<Placed> = Vec::with_capacity(shots.len());
        for (i, s) in shots.iter().enumerate() {
            let one = self.shot(s, placed.last().copied()).map_err(|e| named("shot", i, e))?;
            placed.push(one);
        }
        let mut out = json!({
            "shots": placed.iter().map(|p| json!({"clip": p.clip.0, "start": round(p.start.seconds()), "end": round(p.end.seconds())})).collect::<Vec<_>>(),
        });
        let mut added = Vec::new();
        for (i, t) in titles.iter().enumerate() {
            added.push(self.title(t, &placed).map_err(|e| named("title", i, e))?);
        }
        let mut heard = Vec::new();
        for (i, s) in sounds.iter().enumerate() {
            heard.push(self.sound(s, &placed).map_err(|e| named("sound", i, e))?);
        }
        for (s, made) in sounds.iter().zip(&heard) {
            if args::flag(s, "duck")?.unwrap_or(false)
                && let Some(clip) = made.get("clip").and_then(Value::as_u64)
            {
                self.duck(clip)?;
            }
        }
        for (i, c) in captions.iter().enumerate() {
            self.caption(c, &placed).map_err(|e| named("caption", i, e))?;
        }
        self.fades(input)?;
        self.session.state.selection.clear();
        if let Some(o) = out.as_object_mut() {
            o.insert("titles".into(), json!(added));
            o.insert("sounds".into(), json!(heard));
            o.insert("captions".into(), json!(captions.len()));
            let length = self.session.active_sequence().map_or(0.0, |q| q.duration().seconds());
            o.insert("sequence_seconds".into(), json!(round(length)));
        }
        Ok(out)
    }

    /// When something of a call happens: `at` in the sequence, or `on_shot` (from 1) with `at`
    /// counted from that shot's start. Without either it is `usual`.
    pub(crate) fn moment(&self, input: &Value, placed: &[Placed], usual: Tick) -> Result<Tick, String> {
        let at = args::seconds(input, "at")?;
        let Some(n) = input.get("on_shot").filter(|v| !v.is_null()) else { return Ok(at.map_or(usual, |t| self.frame(t))) };
        let shot = n.as_u64().and_then(|n| usize::try_from(n).ok()).and_then(|n| n.checked_sub(1)).and_then(|n| placed.get(n));
        let shot = shot.ok_or_else(|| format!("`on_shot` must be a shot of this call, from 1 to {}", placed.len()))?;
        Ok(shot.start + self.frame(at.unwrap_or(0.0)))
    }

    fn shot(&mut self, input: &Value, before: Option<Placed>) -> Result<Placed, String> {
        let track = args::number(input, "track", 1.0, 20.0)?.map_or(1, |n| n as usize);
        self.track_up_to(TrackKind::Video, track)?;
        let (item, from, length, room) = self.source_part(input)?;
        let speed = args::number(input, "speed", 0.05, 20.0)?.unwrap_or(1.0);
        let retimed = (speed - 1.0).abs() > 1e-9;
        let end_of_track = self.end_of(track);
        let at = args::seconds(input, "at")?.map(|t| self.frame(t));
        let insert = args::flag(input, "insert")?.unwrap_or(false);
        let sound = args::flag(input, "sound")?.unwrap_or(track == 1);
        if sound {
            self.track_up_to(TrackKind::Audio, track)?;
        }
        // A shot at another speed is as long as its source until the speed is set, so it is made
        // after everything else and then moved over what it replaces.
        let last = self.session.active_sequence().map_or(Tick::ZERO, |q| q.duration());
        let aside = at.filter(|_| retimed && !insert);
        let start = if aside.is_some() { last } else { at.unwrap_or(end_of_track) };
        // Two frames more than it needs, cut off once the speed is set: source and screen frames
        // rarely fall together, and a shot a frame short would leave a black flash.
        let taken = if retimed { room.min(length + 2.0 * speed.max(1.0) / self.session.sequence_rate().as_f64()) } else { length };
        let mut place = json!({"item": item, "track": format!("V{track}"), "time": start.0, "sourceIn": {"seconds": from}, "duration": {"seconds": taken}, "audio": sound, "insert": insert});
        if sound && let Some(o) = place.as_object_mut() {
            o.insert("audioTrack".into(), json!(format!("A{track}")));
        }
        let made = self.exec("timeline.place", place)?;
        let clip = self.picture_of(&made).ok_or("this item has no picture: use `sounds` for it")?;
        if retimed {
            self.exec("clip.speedDuration", json!({"clips": [clip.0], "speed": speed * 100.0, "ripple": insert, "maintainPitch": true}))?;
            let extra = self.clip(clip).map_or(Tick::ZERO, |i| i.end() - i.start) - self.frame(length / speed);
            if extra > Tick::ZERO {
                let mode = if insert { "ripple" } else { "regular" };
                self.exec("timeline.trim", json!({"clip": clip.0, "edge": "out", "mode": mode, "delta": -extra.0, "linked": true}))?;
            }
        }
        if let Some(at) = aside {
            self.exec("timeline.move", json!({"moves": [{"clip": clip.0, "track": format!("V{track}"), "time": at.0}], "linked": true}))?;
        }
        self.dress(clip, input)?;
        self.transition_in(clip, input, before)?;
        let i = self.clip(clip).ok_or("the shot did not stay on the timeline")?;
        Ok(Placed { clip, start: i.start, end: i.end() })
    }

    /// The item of a shot, where its part starts, how long it is and how much there is, in seconds.
    fn source_part(&mut self, input: &Value) -> Result<(u64, f64, f64, f64), String> {
        let seconds = args::number(input, "seconds", 0.02, args::LONGEST)?;
        if let Some(color) = args::color(input, "color")? {
            let length = seconds.unwrap_or(3.0);
            let made = self.exec("file.newColorMatte", json!({"color": color, "seconds": length.max(1.0)}))?;
            let item = made.get("item").and_then(Value::as_u64).ok_or("the colour card could not be made")?;
            return Ok((item, 0.0, length, f64::INFINITY));
        }
        let id = self.item(input.get("item").ok_or("give `item`, or `color` for a plain card")?)?;
        let item = self.session.project.item(id).ok_or("the item is gone")?;
        let still = matches!(&item.kind, toma_project::ItemKind::Media(m) if matches!(m.info.kind, toma_media::MediaKind::Still));
        let whole = if still { f64::INFINITY } else { item.duration().seconds() };
        let from = args::seconds(input, "in")?.unwrap_or(0.0);
        let to = args::seconds(input, "out")?;
        let length = match (to, seconds) {
            (Some(_), Some(_)) => return Err("give `out` or `seconds`, not both".into()),
            (Some(to), None) => to - from,
            // The time a shot lasts on screen; at another speed it uses more or less of its source.
            (None, Some(s)) => s * args::number(input, "speed", 0.05, 20.0)?.unwrap_or(1.0),
            (None, None) if still => 4.0,
            (None, None) => whole - from,
        };
        if length < 0.02 {
            return Err("the shot would have no length: `out` must be after `in`".into());
        }
        // A frame of slack: durations read from a file are rounded.
        if from + length > whole + 0.05 {
            return Err(format!("`{}` lasts {} s and the shot would run to {} s of it", item.name, round(whole), round(from + length)));
        }
        Ok((id.0, from, length.min(whole - from), whole - from))
    }

    fn end_of(&self, track: usize) -> Tick {
        let q = self.session.active_sequence();
        q.and_then(|q| q.video_tracks.get(track.saturating_sub(1))).and_then(|t| t.items.iter().map(TrackItem::end).max()).unwrap_or(Tick::ZERO)
    }

    /// The video clip among those `timeline.place` answered with.
    fn picture_of(&self, made: &Value) -> Option<ClipId> {
        let q = self.session.active_sequence()?;
        let clips = made.get("clips")?.as_array()?;
        clips.iter().filter_map(Value::as_u64).map(ClipId).find(|c| q.video_tracks.iter().any(|t| t.items.iter().any(|i| i.id == *c)))
    }

    /// Framing, movement, look and level of a shot.
    fn dress(&mut self, clip: ClipId, input: &Value) -> Result<(), String> {
        match args::text(input, "framing")?.unwrap_or("fill") {
            "fill" => self.exec("clip.fillFrame", json!({"clips": [clip.0]}))?,
            "fit" => self.exec("clip.fitToFrame", json!({"clips": [clip.0]}))?,
            "original" => Value::Null,
            other => return Err(format!("`framing` must be fill, fit or original, not `{other}`")),
        };
        if let Some(way) = args::text(input, "movement")? {
            self.slow_move(clip, way)?;
        }
        if let Some(look) = args::text(input, "look")? {
            let known = toma_render::lumetri_presets::presets();
            let preset = known.iter().find(|p| p.name.eq_ignore_ascii_case(look)).ok_or_else(|| {
                let names: Vec<&str> = known.iter().map(|p| p.name).collect();
                format!("there is no look called `{look}`; there are {}", names.join(", "))
            })?;
            self.exec("lumetri.applyPreset", json!({"name": preset.name, "clips": [clip.0]}))?;
        }
        if let Some(db) = args::number(input, "volume_db", -60.0, 12.0)? {
            self.exec("clip.audioGain", json!({"clips": self.linked(clip), "mode": "set", "db": db}))?;
        }
        Ok(())
    }

    /// The clip and those linked to it, which hold its sound.
    fn linked(&self, clip: ClipId) -> Vec<u64> {
        let Some(q) = self.session.active_sequence() else { return vec![clip.0] };
        let link = self.clip(clip).and_then(|i| i.link);
        let mut all: Vec<u64> = q.all_tracks().flat_map(|t| &t.items).filter(|i| link.is_some() && i.link == link).map(|i| i.id.0).collect();
        if all.is_empty() {
            all.push(clip.0);
        }
        all
    }

    fn slow_move(&mut self, clip: ClipId, way: &str) -> Result<(), String> {
        let q = self.session.active_sequence().ok_or(NO_SEQUENCE)?;
        let (w, h) = (f64::from(q.settings.width), f64::from(q.settings.height));
        let frame = q.settings.frame_rate.frame_duration();
        let i = self.clip(clip).ok_or("the shot is gone")?;
        let scale = i.effect("motion").ok_or("the shot has no picture to move")?.f64_at("scale", i.source_in);
        let (first, last) = (i.start, (i.end() - frame).max(i.start));
        let (param, from, to) = match way {
            "zoom_in" => ("scale", json!(scale), json!(scale * (1.0 + MOVE))),
            "zoom_out" => ("scale", json!(scale * (1.0 + MOVE)), json!(scale)),
            "pan_left" | "pan_right" => {
                self.exec("effects.setParam", json!({"clip": clip.0, "effect": "motion", "param": "scale", "value": scale * (1.0 + PAN_ROOM)}))?;
                let travel = w * PAN_ROOM * 0.45 * if way == "pan_left" { 1.0 } else { -1.0 };
                ("position", json!([w / 2.0 - travel, h / 2.0]), json!([w / 2.0 + travel, h / 2.0]))
            }
            other => return Err(format!("`movement` must be one of {}, not `{other}`", MOVES.join(", "))),
        };
        for (t, value) in [(first, from), (last, to)] {
            self.exec("effects.setParam", json!({"clip": clip.0, "effect": "motion", "param": param, "value": value, "time": t.0, "keyframe": true}))?;
        }
        Ok(())
    }

    /// `transition`: how the shot comes in after the one before it. The sound crosses with it.
    fn transition_in(&mut self, clip: ClipId, input: &Value, before: Option<Placed>) -> Result<(), String> {
        let Some(name) = args::text(input, "transition")?.filter(|n| !n.eq_ignore_ascii_case("cut")) else { return Ok(()) };
        let i = self.clip(clip).ok_or("the shot is gone")?;
        let mut room = i.duration.seconds();
        if let Some(b) = before.filter(|b| b.end == i.start) {
            room = room.min((b.end - b.start).seconds());
        }
        let wanted = args::number(input, "transition_seconds", 0.04, 10.0)?.unwrap_or(0.6);
        // Half of it lies on each shot: more than this and the shot would never be seen whole.
        let frames = self.frames(wanted.min(room * 0.8));
        self.exec("sequence.applyVideoTransition", json!({"clip": clip.0, "effect": name, "frames": frames, "edge": "in", "align": "center"}))?;
        for sound in self.linked(clip).into_iter().filter(|c| *c != clip.0) {
            self.exec("sequence.applyAudioTransition", json!({"clip": sound, "effect": "constant_power", "frames": frames, "edge": "in", "align": "center"}))?;
        }
        Ok(())
    }

    /// Whole frames of the sequence nearest to `seconds`, one at least.
    pub(crate) fn frames(&self, seconds: f64) -> i64 {
        ((seconds * self.session.sequence_rate().as_f64()).round() as i64).max(1)
    }

    /// Fades of the whole piece: the first shot from black, the last to black.
    fn fades(&mut self, input: &Value) -> Result<(), String> {
        for (key, edge) in [("fade_in", "in"), ("fade_out", "out")] {
            let Some(seconds) = args::number(input, key, 0.04, 10.0)? else { continue };
            let q = self.session.active_sequence().ok_or(NO_SEQUENCE)?;
            let shots = q.video_tracks.iter().find(|t| !t.items.is_empty()).map_or(&[][..], |t| &t.items);
            let shot = if edge == "in" { shots.first() } else { shots.last() };
            let shot = shot.ok_or_else(|| format!("`{key}` needs a shot to fade"))?;
            let (id, frames) = (shot.id, self.frames(seconds.min(shot.duration.seconds())));
            self.exec("sequence.applyVideoTransition", json!({"clip": id.0, "effect": "cross_dissolve", "frames": frames, "edge": edge}))?;
            for sound in self.linked(id).into_iter().filter(|c| *c != id.0) {
                self.exec("sequence.applyAudioTransition", json!({"clip": sound, "effect": "constant_power", "frames": frames, "edge": edge}))?;
            }
        }
        Ok(())
    }

    fn caption(&mut self, input: &Value, placed: &[Placed]) -> Result<(), String> {
        let text = args::text(input, "text")?.map(str::trim).filter(|t| !t.is_empty()).ok_or("give its `text`")?;
        let at = self.moment(input, placed, Tick::ZERO)?;
        let seconds = args::number(input, "seconds", 0.2, 60.0)?.unwrap_or(3.0);
        self.exec("captions.add", json!({"text": text, "time": at.0, "durationSeconds": seconds})).map(|_| ())
    }
}

//! What a careful editor would send back before showing the cut to anyone.

use serde_json::{Value, json};
use toma_project::{AudioType, ItemKind, Sequence, Track, TrackItem};
use toma_time::Tick;

use crate::args::round;
use crate::sound::picture_end;
use crate::{Editor, NO_SEQUENCE};

/// Shorter than this, a shot is a flash nobody meant.
const FLASH: f64 = 0.3;
/// Words a viewer reads in a second.
const WORDS: f64 = 3.0;
/// The part of the frame, at each side, where text may be cut off.
const EDGE: f64 = 0.035;
/// Most findings of one kind that are named.
const NAMED: usize = 8;

pub struct Finding {
    kind: &'static str,
    at: Tick,
    clip: Option<u64>,
    pub message: String,
}

fn found(kind: &'static str, at: Tick, clip: Option<&TrackItem>, message: String) -> Finding {
    Finding { kind, at, clip: clip.map(|c| c.id.0), message }
}

fn s(t: Tick) -> String {
    format!("{} s", round(t.seconds()))
}

fn seen(q: &Sequence) -> impl Iterator<Item = (&Track, &TrackItem)> {
    q.video_tracks.iter().filter(|t| t.enabled).flat_map(|t| t.items.iter().filter(|i| i.enabled).map(move |i| (t, i)))
}

fn heard(q: &Sequence) -> impl Iterator<Item = (&Track, &TrackItem)> {
    q.audio_tracks.iter().filter(|t| t.enabled && !t.muted).flat_map(|t| t.items.iter().filter(|i| i.enabled).map(move |i| (t, i)))
}

impl Editor<'_> {
    pub(crate) fn review_sequence(&self) -> Result<Value, String> {
        let q = self.session.active_sequence().ok_or(NO_SEQUENCE)?;
        let findings: Vec<Value> =
            self.findings().iter().map(|f| json!({"kind": f.kind, "at": round(f.at.seconds()), "clip": f.clip, "message": f.message})).collect();
        Ok(json!({"seconds": round(q.duration().seconds()), "findings": findings}))
    }

    pub(crate) fn findings(&self) -> Vec<Finding> {
        let Some(q) = self.session.active_sequence().filter(|q| q.duration() > Tick::ZERO) else { return Vec::new() };
        let mut all = Vec::new();
        for some in [self.offline(q), self.holes(q), self.shots(q), self.titles(q), self.sounds(q)] {
            let more = some.len().saturating_sub(NAMED);
            all.extend(some.into_iter().take(NAMED));
            if more > 0
                && let Some(last) = all.last_mut()
            {
                last.message.push_str(&format!(" (and {more} more like it)"));
            }
        }
        all
    }

    fn is_graphic(&self, i: &TrackItem) -> bool {
        self.session.project.item(i.item).is_some_and(|p| matches!(p.kind, ItemKind::Graphic { .. }))
    }

    fn offline(&self, q: &Sequence) -> Vec<Finding> {
        let missing = |i: &TrackItem| self.session.media.offline_status(i.item).is_some();
        seen(q)
            .chain(heard(q))
            .filter(|(_, i)| missing(i))
            .map(|(_, i)| {
                found("offline", i.start, Some(i), format!("The file of `{}` at {} is not available: the person must relink it.", i.name, s(i.start)))
            })
            .collect()
    }

    /// Stretches with no picture at all.
    fn holes(&self, q: &Sequence) -> Vec<Finding> {
        let covers = |i: &TrackItem| !self.session.project.item(i.item).is_some_and(|p| matches!(p.kind, ItemKind::AdjustmentLayer { .. }));
        let mut spans: Vec<(Tick, Tick)> = seen(q).filter(|(_, i)| covers(i)).map(|(_, i)| (i.start, i.end())).collect();
        spans.sort();
        let mut out = Vec::new();
        let mut reached = Tick::ZERO;
        for (from, to) in spans {
            if from > reached {
                out.push(found("black", reached, None, format!("There is no picture from {} to {}.", s(reached), s(from))));
            }
            reached = reached.max(to);
        }
        let end = q.duration();
        if (end - reached).seconds() > 0.5 {
            out.push(found("black", reached, None, format!("The picture ends at {} and the sound goes on to {}.", s(reached), s(end))));
        }
        out
    }

    fn shots(&self, q: &Sequence) -> Vec<Finding> {
        let mut out = Vec::new();
        for (t, i) in seen(q).filter(|(_, i)| !self.is_graphic(i)) {
            if i.duration.seconds() < FLASH {
                out.push(found("flash", i.start, Some(i), format!("`{}` at {} lasts only {}: a flash.", i.name, s(i.start), s(i.duration))));
            }
            let base = q.video_tracks.first().is_some_and(|v| v.id == t.id);
            if base && let Some((w, h)) = self.shown_size(q, i) {
                let (fw, fh) = (f64::from(q.settings.width), f64::from(q.settings.height));
                if w < fw - 2.0 || h < fh - 2.0 {
                    let message = format!(
                        "`{}` at {} does not fill the frame ({} x {} of {fw} x {fh}): clip.fillFrame fills it.",
                        i.name,
                        s(i.start),
                        w.round(),
                        h.round()
                    );
                    out.push(found("bars", i.start, Some(i), message));
                }
            }
        }
        out
    }

    /// The size of a clip's picture in the frame at its first moment.
    fn shown_size(&self, q: &Sequence, i: &TrackItem) -> Option<(f64, f64)> {
        let p = &self.session.project;
        if matches!(p.item(i.item)?.kind, ItemKind::AdjustmentLayer { .. }) {
            return None;
        }
        let (w, h) = p.conformed_source_size(i.item, q.settings.par)?;
        let (fw, fh) = (f64::from(q.settings.width), f64::from(q.settings.height));
        let fitted = if i.scale_to_frame { (fw / w.max(1.0)).min(fh / h.max(1.0)) } else { 1.0 };
        let motion = i.effect("motion")?;
        let across = if motion.param("uniform_scale").and_then(|p| p.value.as_bool()).unwrap_or(true) { "scale" } else { "scale_width" };
        let part = |id: &str| fitted * motion.f64_at(id, i.source_in) / 100.0;
        Some((w * part(across), h * part("scale")))
    }

    fn titles(&self, q: &Sequence) -> Vec<Finding> {
        let (fw, fh) = (f64::from(q.settings.width), f64::from(q.settings.height));
        let mut out = Vec::new();
        for (_, i) in seen(q).filter(|(_, i)| self.is_graphic(i)) {
            let texts: Vec<&str> = i.effects.iter().filter_map(|e| e.param("text")).filter_map(|p| p.text_ref_at(i.source_in)).collect();
            if texts.is_empty() {
                continue;
            }
            let words = texts.iter().map(|t| t.split_whitespace().count()).sum::<usize>();
            let needed = words as f64 / WORDS + 0.5;
            if i.duration.seconds() + 0.05 < needed {
                let message = format!(
                    "The title `{}` at {} lasts {}, too short to read its {words} words: give it {} s.",
                    i.name,
                    s(i.start),
                    s(i.duration),
                    needed.ceil()
                );
                out.push(found("title_too_short", i.start, Some(i), message));
            }
            let middle = Tick((i.start.0 + i.end().0) / 2);
            let still = i.graphic.as_deref().is_none_or(|g| g.roll.mode == toma_project::graphic_design::RollMode::Off);
            let past = |b: &[f64; 4]| b[0] < fw * EDGE || b[1] < fh * EDGE || b[2] > fw * (1.0 - EDGE) || b[3] > fh * (1.0 - EDGE);
            if still && crate::title::layers(i, middle, (q.settings.width, q.settings.height)).iter().any(past) {
                out.push(found(
                    "title_at_the_edge",
                    i.start,
                    Some(i),
                    format!("The title `{}` at {} touches or leaves the edge of the frame.", i.name, s(i.start)),
                ));
            }
        }
        out
    }

    fn sounds(&self, q: &Sequence) -> Vec<Finding> {
        let mut out = Vec::new();
        let alone = |i: &TrackItem| i.link.is_none();
        // What must be heard over music: speech, and the sound of the shots.
        let is = |i: &TrackItem, kind: AudioType| i.essential.as_ref().is_some_and(|e| e.kind == kind);
        let speech = |i: &TrackItem| is(i, AudioType::Dialogue) || !alone(i);
        for (t, i) in heard(q).filter(|(_, i)| alone(i)) {
            let followed = t.items.iter().any(|n| n.start == i.end());
            let fades = t.transitions.iter().any(|x| x.from == Some(i.id)) || i.effect("volume").is_some_and(|e| e.is_animated());
            let whole = self.session.project.item(i.item).map_or(Tick::ZERO, |p| p.duration());
            if !followed && !fades && (whole - i.source_out()).seconds() > 0.2 {
                out.push(found("sound_cut", i.end(), Some(i), format!("`{}` stops dead at {}: fade it out.", i.name, s(i.end()))));
            }
            let steady = i.effect("volume").is_none_or(|e| !e.is_animated());
            let voice = heard(q).find(|(_, v)| v.id != i.id && speech(v) && v.range().overlaps(&i.range()));
            let level = i.gain_db + t.volume_db + i.effect("volume").map_or(0.0, |e| e.f64_at("level", i.source_in));
            if steady
                && !is(i, AudioType::Dialogue)
                && level > -9.0
                && i.duration.seconds() > 5.0
                && let Some((_, v)) = voice
            {
                let message = format!("`{}` plays at {} dB over the sound of `{}` at {}: lower it or let it duck.", i.name, round(level), v.name, s(v.start));
                out.push(found("music_over_sound", v.start, Some(i), message));
            }
        }
        let end = picture_end(q);
        for (_, i) in heard(q).filter(|(_, i)| alone(i) && i.start >= end && end > Tick::ZERO) {
            out.push(found("sound_after_picture", i.start, Some(i), format!("`{}` starts at {}, after the picture ended.", i.name, s(i.start))));
        }
        out
    }
}

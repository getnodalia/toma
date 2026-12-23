//! Titles: text sized for the frame, measured, and put where its style wants it.

use serde_json::{Value, json};
use toma_project::{ClipId, TrackItem};
use toma_render::graphic_clip::{item_layer_specs, layer_bounds};
use toma_time::Tick;

use crate::args::{self, round};
use crate::cut::Placed;
use crate::{Editor, NO_SEQUENCE};

/// A title style: its size against the frame's shorter side, its weight, where it goes, whether it
/// has a plate behind it, and the size of its second line against the first.
struct Style {
    name: &'static str,
    size: f64,
    weight: &'static str,
    place: &'static str,
    plate: bool,
    second: f64,
}

const STYLES: [Style; 4] = [
    Style { name: "title", size: 0.115, weight: "Bold", place: "center", plate: false, second: 0.42 },
    Style { name: "heading", size: 0.075, weight: "Bold", place: "center", plate: false, second: 0.5 },
    Style { name: "lower_third", size: 0.052, weight: "SemiBold", place: "lower_left", plate: true, second: 0.68 },
    Style { name: "note", size: 0.042, weight: "Medium", place: "bottom", plate: true, second: 0.8 },
];
pub const STYLE_NAMES: [&str; 4] = ["title", "heading", "lower_third", "note"];
pub const PLACES: [&str; 9] = ["center", "top", "bottom", "left", "right", "upper_left", "upper_right", "lower_left", "lower_right"];
/// What a title keeps free at each side of the frame, against its width and height.
const MARGIN: f64 = 0.07;
/// The widest a line gets before it is broken, against the frame.
const WIDEST: f64 = 0.8;

type Box4 = [f64; 4];

/// The bounds of each layer of a graphic clip, in frame pixels.
pub fn layers(i: &TrackItem, at: Tick, canvas: (u32, u32)) -> Vec<Box4> {
    item_layer_specs(i, i.effect_time_at(at), canvas).iter().filter(|(_, l)| l.enabled).map(|(_, l)| layer_bounds(l)).collect()
}

fn width(b: &Box4) -> f64 {
    b[2] - b[0]
}

fn height(b: &Box4) -> f64 {
    b[3] - b[1]
}

/// Breaks a line of several words where its halves are most even.
fn halved(text: &str) -> Option<String> {
    let middle = text.chars().count() / 2;
    let spaces = text.char_indices().enumerate().filter(|(_, (_, c))| *c == ' ');
    let (_, at) = spaces.map(|(n, (byte, _))| (n.abs_diff(middle), byte)).min()?;
    Some(format!("{}\n{}", text.get(..at)?, text.get(at + 1..)?))
}

struct Line {
    layer: u64,
    size: f64,
}

impl Editor<'_> {
    pub(crate) fn title(&mut self, input: &Value, placed: &[Placed]) -> Result<Value, String> {
        let text = args::text(input, "text")?.map(str::trim).filter(|t| !t.is_empty()).ok_or("give its `text`")?;
        let wanted = args::text(input, "style")?.unwrap_or("title");
        let style = STYLES.iter().find(|s| s.name == wanted).ok_or_else(|| format!("`style` must be one of {}, not `{wanted}`", STYLE_NAMES.join(", ")))?;
        let place = args::text(input, "position")?.unwrap_or(style.place);
        if !PLACES.contains(&place) {
            return Err(format!("`position` must be one of {}, not `{place}`", PLACES.join(", ")));
        }
        let q = self.session.active_sequence().ok_or(NO_SEQUENCE)?;
        let (w, h) = (f64::from(q.settings.width), f64::from(q.settings.height));
        let start = self.moment(input, placed, Tick::ZERO)?;
        let seconds = args::number(input, "seconds", 0.2, args::LONGEST)?.unwrap_or(3.5);
        let times = args::number(input, "size", 0.3, 4.0)?.unwrap_or(1.0);
        let look = props(input, style, place)?;

        let mut new =
            json!({"text": text, "size": w.min(h) * style.size * times, "seconds": seconds, "time": start.0, "newClip": true, "fontStyle": style.weight});
        if let (Some(font), Some(o)) = (args::text(input, "font")?, new.as_object_mut()) {
            o.insert("font".into(), json!(font));
        }
        let made = self.exec("graphics.newText", new.clone())?;
        let clip = made.get("clip").and_then(Value::as_u64).ok_or("the title could not be made")?;
        let mut lines = vec![self.fitted(clip, 0, text, w.min(h) * style.size * times, w)?];
        if let Some(second) = args::text(input, "second_line")?.map(str::trim).filter(|t| !t.is_empty()) {
            let size = w.min(h) * style.size * times * style.second;
            if let Some(o) = new.as_object_mut() {
                for (k, v) in
                    [("text", json!(second)), ("size", json!(size)), ("clip", json!(clip)), ("newClip", json!(false)), ("fontStyle", json!("Regular"))]
                {
                    o.insert(k.into(), v);
                }
            }
            let layer = self.exec("graphics.newText", new)?.get("layer").and_then(Value::as_u64).ok_or("the second line could not be made")?;
            lines.push(self.fitted(clip, layer, second, size, w)?);
        }
        for l in &lines {
            self.exec("graphics.set", json!({"clip": clip, "layer": l.layer, "props": look}))?;
        }
        self.settle(clip, &lines, place, (w, h))?;

        let i = self.clip(ClipId(clip)).ok_or("the title did not stay on the timeline")?;
        let (from, to) = (i.start, i.end());
        let fade = args::number(input, "fade", 0.0, 5.0)?.unwrap_or(0.4).min((to - from).seconds() / 4.0);
        if fade > 0.0 {
            for edge in ["in", "out"] {
                self.exec("sequence.applyVideoTransition", json!({"clip": clip, "effect": "cross_dissolve", "frames": self.frames(fade), "edge": edge}))?;
            }
        }
        Ok(json!({"clip": clip, "start": round(from.seconds()), "end": round(to.seconds())}))
    }

    fn bounds(&self, clip: u64) -> Result<Vec<Box4>, String> {
        let q = self.session.active_sequence().ok_or(NO_SEQUENCE)?;
        let i = self.clip(ClipId(clip)).ok_or("the title is gone")?;
        Ok(layers(i, i.start, (q.settings.width, q.settings.height)))
    }

    /// Breaks a line that is too wide once, and makes what still does not fit smaller.
    fn fitted(&mut self, clip: u64, layer: u64, text: &str, size: f64, frame: f64) -> Result<Line, String> {
        let wide = |b: Vec<Box4>| b.get(layer as usize).map_or(0.0, width);
        let mut now = wide(self.bounds(clip)?);
        if now > frame * WIDEST
            && !text.contains('\n')
            && let Some(broken) = halved(text)
        {
            self.exec("graphics.set", json!({"clip": clip, "layer": layer, "props": {"text": broken}}))?;
            now = wide(self.bounds(clip)?);
        }
        let mut line = Line { layer, size };
        if now > frame * WIDEST {
            line.size = size * frame * WIDEST / now;
            self.exec("graphics.set", json!({"clip": clip, "layer": layer, "props": {"size": line.size}}))?;
        }
        Ok(line)
    }

    /// Stacks the lines and puts the group in its place, from what they measure.
    fn settle(&mut self, clip: u64, lines: &[Line], place: &str, (w, h): (f64, f64)) -> Result<(), String> {
        let boxes = self.bounds(clip)?;
        let gap = lines.first().map_or(0.0, |l| l.size * 0.22);
        let total = boxes.iter().map(height).sum::<f64>() + gap * boxes.len().saturating_sub(1) as f64;
        let widest = boxes.iter().map(width).fold(0.0, f64::max);
        // A phone's own controls cover the foot of a tall video.
        let foot = if h > w { 0.16 } else { MARGIN };
        let left = match side(place) {
            "left" => w * MARGIN,
            "right" => w * (1.0 - MARGIN) - widest,
            _ => (w - widest) / 2.0,
        };
        let mut top = match place {
            "top" | "upper_left" | "upper_right" => h * MARGIN,
            "bottom" | "lower_left" | "lower_right" => h * (1.0 - foot) - total,
            _ => (h - total) / 2.0,
        };
        for (l, b) in lines.iter().zip(&boxes) {
            let x = match side(place) {
                "left" => left,
                "right" => left + widest - width(b),
                _ => left + (widest - width(b)) / 2.0,
            };
            let i = self.clip(ClipId(clip)).ok_or("the title is gone")?;
            let layer = i.effects.iter().filter(|e| toma_project::graphic::is_layer(e)).nth(l.layer as usize).ok_or("the title's text is gone")?;
            let at = layer.vec2_at("position", i.source_in);
            let position = [at.x + x - b[0], at.y + top - b[1]];
            self.exec("graphics.set", json!({"clip": clip, "layer": l.layer, "props": {"position": position}}))?;
            top += height(b) + gap;
        }
        Ok(())
    }
}

/// Which way the lines of a place are aligned.
fn side(place: &str) -> &'static str {
    match place {
        "left" | "upper_left" | "lower_left" => "left",
        "right" | "upper_right" | "lower_right" => "right",
        _ => "center",
    }
}

/// How the text looks: its colour, and the plate or the shadow that keeps it readable.
fn props(input: &Value, style: &Style, place: &str) -> Result<Value, String> {
    let color = args::color(input, "color")?.unwrap_or("#ffffff");
    let mut props = json!({"align": side(place), "fill_color": color});
    let plate = args::color(input, "plate")?;
    let shown = args::flag(input, "plain")?.is_none_or(|p| !p);
    if let Some(o) = props.as_object_mut().filter(|_| shown) {
        if plate.is_some() || style.plate {
            for (k, v) in [("background", json!(true)), ("background_color", json!(plate.unwrap_or("#101418"))), ("background_opacity", json!(78.0))] {
                o.insert(k.into(), v);
            }
        } else {
            o.insert("shadow".into(), json!(true));
        }
    }
    Ok(props)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_line_breaks_near_its_middle() {
        assert_eq!(halved("a day in the old town").as_deref(), Some("a day in\nthe old town"));
        assert_eq!(halved("Niño añejo").as_deref(), Some("Niño\nañejo"));
        assert_eq!(halved("Kilimanjaro"), None);
    }

    #[test]
    fn the_styles_are_the_ones_the_tool_names() {
        assert!(STYLES.iter().map(|s| s.name).eq(STYLE_NAMES));
        assert!(STYLES.iter().all(|s| PLACES.contains(&s.place)));
    }
}

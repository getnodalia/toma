//! Pictures for the model: frames, one alone or many on a sheet.

use nodalia_assistant::{Image, ToolOutput};
use serde_json::{Value, json};
use toma_time::Tick;

use crate::args::{self, round};
use crate::view::Plan;
use crate::{Editor, NO_SEQUENCE};

/// Most frames one picture holds.
pub const MOST_FRAMES: usize = 24;
/// The longest side of a frame seen alone, in pixels.
const ALONE: f64 = 1280.0;
/// The widest a sheet gets.
const SHEET: f64 = 1560.0;
const GAP: u32 = 6;

/// Frames laid out in rows, in the order they come.
pub struct Sheet {
    count: usize,
    frames: Vec<image::RgbaImage>,
}

impl Sheet {
    pub fn new(count: usize) -> Self {
        Sheet { count: count.max(1), frames: Vec::new() }
    }

    fn columns(&self, wide: bool) -> usize {
        let most = if wide { 4 } else { 6 };
        match self.count {
            1 => 1,
            2..=4 if wide => 2,
            5..=9 if wide => 3,
            n => n.min(most),
        }
    }

    /// The scale at which a frame of this size fits its place.
    pub fn scale(&self, width: u32, height: u32) -> f32 {
        let (w, h) = (f64::from(width.max(1)), f64::from(height.max(1)));
        let fit = if self.count == 1 { ALONE / w.max(h) } else { SHEET / self.columns(w >= h) as f64 / w };
        fit.min(1.0) as f32
    }

    pub fn add(&mut self, frame: &toma_render::Image) {
        if let Some(f) = image::RgbaImage::from_raw(frame.w as u32, frame.h as u32, frame.over_black_rgba8()) {
            self.frames.push(f);
        }
    }

    /// The picture, with what each frame is, in reading order.
    pub fn finish(self, listed: Vec<Value>) -> Result<ToolOutput, String> {
        let cell_w = self.frames.iter().map(image::RgbaImage::width).max().filter(|w| *w > 0).ok_or("nothing could be drawn")?;
        let cell_h = self.frames.iter().map(image::RgbaImage::height).max().filter(|h| *h > 0).ok_or("nothing could be drawn")?;
        let columns = self.columns(cell_w >= cell_h).max(1) as u32;
        let rows = (self.frames.len() as u32).div_ceil(columns);
        let side = |cells: u32, cell: u32| cells * (cell + GAP) - GAP;
        let mut page = image::RgbaImage::from_pixel(side(columns, cell_w), side(rows, cell_h), image::Rgba([120, 120, 120, 255]));
        for (i, f) in self.frames.iter().enumerate() {
            let (column, row) = (i as u32 % columns, i as u32 / columns);
            let x = column * (cell_w + GAP) + (cell_w - f.width()) / 2;
            let y = row * (cell_h + GAP) + (cell_h - f.height()) / 2;
            image::imageops::replace(&mut page, f, i64::from(x), i64::from(y));
        }
        let mut png = std::io::Cursor::new(Vec::new());
        page.write_to(&mut png, image::ImageFormat::Png).map_err(|e| e.to_string())?;
        let value = json!({"frames": listed, "columns": columns, "order": "left to right, then down"});
        Ok(ToolOutput { value, images: vec![Image::png(png.get_ref())] })
    }
}

/// The moments a view asks for: `at` alone, or `frames` spread between `from` and `to`.
pub fn times(input: &Value, length: f64, usual: usize) -> Result<Vec<f64>, String> {
    let last = (length - 0.001).max(0.0);
    if let Some(at) = args::seconds(input, "at")? {
        return if at <= length { Ok(vec![at.min(last)]) } else { Err(format!("`at` is past the end, which is at {} s", round(length))) };
    }
    let from = args::seconds(input, "from")?.unwrap_or(0.0);
    let to = args::seconds(input, "to")?.unwrap_or(length).min(length);
    if from > last || to < from {
        return Err(format!("`from` and `to` must be in order and within {} s", round(length)));
    }
    let frames = args::number(input, "frames", 1.0, MOST_FRAMES as f64)?.map_or(usual, |n| n as usize);
    // The middle of each part, so the ends of the shots are not what is seen.
    let step = (to - from) / frames as f64;
    Ok((0..frames).map(|i| (from + step * (i as f64 + 0.5)).min(last)).collect())
}

impl Editor<'_> {
    pub(crate) fn view_sequence(&self, input: &Value) -> Result<Plan, String> {
        let q = self.session.active_sequence().ok_or(NO_SEQUENCE)?;
        let length = q.duration().seconds();
        if length <= 0.0 {
            return Err("the sequence is empty: add shots with build_cut".into());
        }
        let shots = args::flag(input, "each_shot")?.unwrap_or(false);
        let mut at = if shots { self.shot_middles(MOST_FRAMES) } else { times(input, length, 12)? };
        if at.is_empty() {
            at = times(input, length, 12)?;
        }
        let sheet = Sheet::new(at.len());
        let scale = sheet.scale(q.settings.width, q.settings.height);
        let id = self.session.state.active_sequence.ok_or(NO_SEQUENCE)?;
        let at: Vec<Tick> = at.iter().map(|t| q.settings.frame_rate.snap(Tick::from_seconds_f64(*t))).collect();
        Ok(Plan {
            sheet,
            project: self.session.project.clone(),
            frames: at.iter().map(|t| (id, *t, scale)).collect(),
            listed: at.iter().map(|t| json!({"at": round(t.seconds())})).collect(),
            media: self.session.media.clone(),
            services: self.session.services.clone(),
        })
    }

    /// The middle of each shot on the first video track that has any.
    fn shot_middles(&self, most: usize) -> Vec<f64> {
        let Some(q) = self.session.active_sequence() else { return Vec::new() };
        let shots = q.video_tracks.iter().find(|t| !t.items.is_empty()).map_or(&[][..], |t| &t.items);
        shots.iter().take(most).map(|i| (i.start.seconds() + i.end().seconds()) / 2.0).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moments_stay_inside() {
        assert_eq!(times(&json!({"at": 10}), 10.0, 4), Ok(vec![9.999]));
        assert!(times(&json!({"at": 11}), 10.0, 4).is_err());
        assert_eq!(times(&json!({"frames": 2}), 10.0, 4), Ok(vec![2.5, 7.5]));
        assert_eq!(times(&json!({"from": 4, "to": 8, "frames": 1}), 10.0, 4), Ok(vec![6.0]));
        assert!(times(&json!({"from": 8, "to": 4}), 10.0, 4).is_err());
        assert!(times(&json!({"frames": 99}), 10.0, 4).is_err());
        assert_eq!(times(&json!({}), 0.0, 1), Ok(vec![0.0]));
    }
}

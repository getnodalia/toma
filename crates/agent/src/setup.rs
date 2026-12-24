//! Starting a sequence in the format it will be watched in.

use serde_json::{Value, json};

use crate::Editor;
use crate::args;

/// The formats, with their frame at full HD.
pub const FORMATS: [(&str, u32, u32); 5] = [("16:9", 1920, 1080), ("9:16", 1080, 1920), ("1:1", 1080, 1080), ("4:5", 1080, 1350), ("21:9", 2560, 1080)];

impl Editor<'_> {
    pub(crate) fn start_sequence(&mut self, input: &Value) -> Result<Value, String> {
        let name = args::text(input, "name")?.map(str::trim).filter(|n| !n.is_empty()).ok_or("give the sequence a `name`")?;
        let format = args::text(input, "format")?.unwrap_or("16:9");
        let (_, width, height) = *FORMATS.iter().find(|(f, ..)| *f == format).ok_or_else(|| {
            let known: Vec<&str> = FORMATS.iter().map(|(f, ..)| *f).collect();
            format!("`format` must be one of {}", known.join(", "))
        })?;
        let double = if args::flag(input, "uhd")?.unwrap_or(false) { 2 } else { 1 };
        let fps = args::number(input, "fps", 1.0, 120.0)?.unwrap_or(25.0);
        let made = self.exec(
            "file.newSequence",
            json!({"name": name, "width": width * double, "height": height * double, "fps": fps, "sampleRate": 48000, "video": 3, "audio": 3}),
        )?;
        let settings = &self.session.active_sequence().ok_or("the sequence did not open")?.settings;
        Ok(json!({"sequence": made.get("sequence"), "name": name, "width": settings.width, "height": settings.height, "fps": settings.frame_rate.as_f64()}))
    }
}

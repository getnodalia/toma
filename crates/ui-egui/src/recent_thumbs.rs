//! Frames of the recent projects on Home, from the shared `nodalia_theme::thumbs`: drawn on a
//! background thread, cached by path, size and time, and bounded. Projects that cannot be read or
//! whose media are missing, and the web build, keep the icon.

use std::path::Path;
use std::sync::Arc;

use nodalia_theme::thumbs::{Thumbnail, Thumbs};

/// The longest side of a frame: Home shows them larger than a file list's card.
const SIDE: u32 = 720;

/// The store behind Recent projects. In memory until the desktop app asks for the disk cache
/// ([`crate::TomaApp::cache_recent_thumbnails`]), so tests and tools never write to it.
pub(crate) struct RecentThumbs(Thumbs);

impl Default for RecentThumbs {
    fn default() -> Self {
        Self(Thumbs::sized_in_dir(None, SIDE, Arc::new(render)))
    }
}

impl RecentThumbs {
    pub(crate) fn on_disk() -> Self {
        Self(Thumbs::sized("toma", SIDE, Arc::new(render)))
    }

    /// The thumbnail of `path` (its texture and size) once it is drawn; the first call starts it.
    pub(crate) fn get(&mut self, ctx: &egui::Context, path: &str) -> Option<(egui::TextureId, egui::Vec2)> {
        self.0.get(ctx, path)
    }

    pub(crate) fn set_enabled(&mut self, on: bool) {
        if self.0.enabled() != on {
            self.0.set_enabled(on);
        }
    }

    /// Forget every thumbnail, in memory and on disk.
    pub(crate) fn clear(&mut self) {
        self.0.clear();
    }

    pub(crate) fn cache_bytes(&self) -> u64 {
        self.0.cache_bytes()
    }
}

fn render(path: &Path) -> Option<Thumbnail> {
    let (w, h, rgba) = toma_engine::project_thumb::render(path.to_str()?, SIDE, Arc::new(toma_engine::FsServices))?;
    Thumbnail::fit_to(SIDE, u32::try_from(w).ok()?, u32::try_from(h).ok()?, &rgba)
}

impl crate::TomaApp {
    /// Keep the frames of recent projects in the user's cache folder, so they are drawn once and
    /// not at every start. The desktop app asks for it; without it they stay in memory.
    pub fn cache_recent_thumbnails(&mut self) {
        self.recent_thumbs = RecentThumbs::on_disk();
    }
}

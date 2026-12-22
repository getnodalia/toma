//! A small picture of a project file: one frame of its sequence, for the recent projects on Home.

use std::sync::Arc;

use toma_project::ItemId;
use toma_time::Tick;

use crate::{MediaPool, Services};

/// Project files larger than this are not read for a picture.
const MAX_BYTES: u64 = 64 * 1024 * 1024;

/// Draw a frame a third into the project's sequence, at most `side` pixels wide or high: width,
/// height and straight RGBA. `None` when the file cannot be read, holds no sequence with a picture,
/// or its media are missing (an offline slate says nothing about the project).
///
/// It opens the project beside the session and never touches it. Media are read through a pool of
/// its own with the built-in decoders and proxies, so the monitors never wait for it.
pub fn render(path: &str, side: u32, services: Arc<dyn Services>) -> Option<(usize, usize, Vec<u8>)> {
    let bytes = services.read_file_bounded(path, MAX_BYTES).ok()?;
    let loaded = toma_format::decode(&bytes).ok()?;
    let shown = loaded.view.and_then(|v| v.active_sequence);
    let project = Arc::new(loaded.project);
    let has_picture = |id: &ItemId| project.sequence(*id).is_some_and(|q| q.duration().0 > 0 && q.video_tracks.iter().any(|t| !t.items.is_empty()));
    let seq = shown.filter(has_picture).or_else(|| project.sequences().map(|i| i.id).find(has_picture))?;
    let sequence = project.sequence(seq)?;
    let time = Tick(sequence.duration().0 / 3);
    let largest = sequence.settings.width.max(sequence.settings.height).max(1);
    let scale = (side as f32 / largest as f32).min(1.0);

    let pool = Arc::new(MediaPool::default());
    pool.set_use_proxies(true);
    pool.add_stored(&project, Some(path));
    let provider = pool.provider(project.clone(), services);
    let options = toma_render::RenderOptions { scale, captions: true, ..Default::default() };
    let image = toma_render::render_sequence(&project, seq, time, options, &provider);
    if pool.any_offline() {
        return None;
    }
    Some((image.w, image.h, image.over_black_rgba8()))
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use std::sync::Arc;

    use serde_json::json;
    use toma_media::DemoScene;

    use super::render;
    use crate::FsServices;
    use crate::media_test_util::{make_movie, session_with, tmp_dir};

    #[test]
    fn a_project_shows_a_frame_and_missing_media_or_junk_show_none() {
        let dir = tmp_dir("project-thumb");
        let movie = dir.join("clip.mp4");
        make_movie(&movie, DemoScene::Dunes, 320, 180, 12);
        let (mut s, _, _) = session_with(&[&movie]);
        let project = dir.join("film.toma").to_string_lossy().into_owned();
        s.execute("file.saveAs", json!({"path": project})).unwrap();

        let (w, h, rgba) = render(&project, 160, Arc::new(FsServices)).expect("a frame");
        assert_eq!((w, h), (160, 90));
        assert_eq!(rgba.len(), w * h * 4);
        let first = &rgba[..3];
        assert!(rgba.as_chunks::<4>().0.iter().any(|p| p[..3].iter().zip(first).any(|(a, b)| a.abs_diff(*b) > 24)), "a picture, not a flat colour");

        std::fs::remove_file(&movie).unwrap();
        assert!(render(&project, 160, Arc::new(FsServices)).is_none(), "missing media keep the icon");
        let junk = dir.join("junk.toma");
        std::fs::write(&junk, b"not a project").unwrap();
        assert!(render(&junk.to_string_lossy(), 160, Arc::new(FsServices)).is_none());
        assert!(render(&dir.join("gone.toma").to_string_lossy(), 160, Arc::new(FsServices)).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}

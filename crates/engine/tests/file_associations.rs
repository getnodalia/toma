//! What Toma's installers promise to open really opens. The installers' own lists are checked in
//! `apps/toma/tests/it/file_associations.rs`; this is the other half: the projects and media they
//! name are the ones the engine reads, in any letter case, and a damaged file is refused.

use serde_json::json;
use toma_engine::{Session, is_project_path};

/// The projects the installers register.
const PROJECTS: &[&str] = &["tom", "toma", "fcproj"];
/// The media the installers offer Toma for (as Open with, never the default).
const MEDIA: &[&str] = &["mp4", "m4v", "mov", "mkv", "webm", "avi", "mxf", "ts", "mpg", "mpeg", "3gp"];

fn temp_dir(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("toma-assoc-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn every_registered_project_extension_is_recognised_in_any_case() {
    for ext in PROJECTS {
        assert!(is_project_path(std::path::Path::new(&format!("cut.{ext}"))), ".{ext}");
        assert!(is_project_path(std::path::Path::new(&format!("CUT.{}", ext.to_uppercase()))), ".{}", ext.to_uppercase());
    }
    assert!(!is_project_path(std::path::Path::new("clip.mp4")));
}

#[test]
fn every_registered_media_extension_is_one_the_importer_reads() {
    for ext in MEDIA {
        assert!(toma_media::VIDEO_EXTENSIONS.contains(ext), ".{ext} is registered with the installers but the importer does not read it");
    }
}

#[test]
fn a_saved_project_opens_again_under_each_registered_extension_and_case() {
    let dir = temp_dir("open");
    let mut s = Session::default();
    s.execute("file.openDemoProject", json!({})).unwrap();
    let source = dir.join("source.tom");
    s.execute("file.saveAs", json!({"path": source.to_string_lossy()})).unwrap();
    for ext in PROJECTS {
        for name in [format!("cut.{ext}"), format!("CUT.{}", ext.to_uppercase())] {
            let copy = dir.join(&name);
            std::fs::copy(&source, &copy).unwrap();
            let mut again = Session::default();
            again.execute("file.open", json!({"path": copy.to_string_lossy()})).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_eq!(*again.project, *s.project, "{name}");
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_damaged_project_of_each_registered_extension_is_refused_without_a_crash() {
    let dir = temp_dir("junk");
    for ext in PROJECTS {
        let path = dir.join(format!("junk.{ext}"));
        std::fs::write(&path, b"this is not a project").unwrap();
        let mut s = Session::default();
        assert!(s.execute("file.open", json!({"path": path.to_string_lossy()})).is_err(), ".{ext}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

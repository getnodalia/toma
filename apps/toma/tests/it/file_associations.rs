//! The files Toma opens from the file manager are the ones its installers say it opens: the Linux
//! MIME package and `.desktop`, the macOS document types and the Windows registrations name the
//! same projects and media.

use std::path::Path;

fn packaging(path: &str) -> String {
    let full = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packaging").join(path);
    std::fs::read_to_string(&full).unwrap_or_else(|e| panic!("{}: {e}", full.display()))
}

/// Media Toma offers itself for. Never made the default: macOS ranks it Alternate, Windows lists it
/// under Open with, and Linux only adds it to the handlers.
const MEDIA: &[&str] = &["mp4", "m4v", "mov", "mkv", "webm", "avi", "mxf", "ts", "mpg", "mpeg", "3gp"];
const PROJECTS: &[&str] = &["tom", "toma", "fcproj"];

#[test]
fn every_installer_names_projects_and_media() {
    let plist = packaging("macos/Info.plist.in");
    let wix = packaging("windows/toma.wxs");
    let mime = packaging("linux/dev.danielmiguelt.Toma.mime.xml");
    for ext in PROJECTS {
        assert!(plist.contains(&format!("<string>{ext}</string>")), "Info.plist.in: .{ext}");
        assert!(mime.contains(&format!("pattern=\"*.{ext}\"")), "mime.xml: .{ext}");
        assert!(wix.contains(&format!("Classes\\.{ext}\\OpenWithProgids")), "toma.wxs: .{ext}");
    }
    for ext in MEDIA {
        assert!(plist.contains(&format!("<string>{ext}</string>")), "Info.plist.in: .{ext}");
        assert!(wix.contains(&format!("Classes\\.{ext}\\OpenWithProgids")), "toma.wxs: .{ext}");
    }
}

#[test]
fn media_is_an_alternate_handler_on_macos() {
    let plist = packaging("macos/Info.plist.in");
    let video = plist.split("<string>Video</string>").nth(1).expect("a Video document type");
    let block = video.split("</dict>").next().unwrap_or_default();
    assert!(block.contains("<string>Alternate</string>"), "video must not be the default handler");
}

#[test]
fn the_desktop_entry_passes_files_and_lists_every_declared_mime_type() {
    let mime = packaging("linux/dev.danielmiguelt.Toma.mime.xml");
    let desktop = packaging("linux/dev.danielmiguelt.Toma.desktop");
    assert!(desktop.lines().any(|l| l.starts_with("Exec=") && l.contains("%F")), "Exec= takes the files");
    let line = desktop.lines().find_map(|l| l.strip_prefix("MimeType=")).expect("MimeType=");
    for part in mime.split("<mime-type type=\"").skip(1) {
        let name = part.split('"').next().unwrap_or_default();
        assert!(line.split(';').any(|m| m == name), "{name}");
    }
}

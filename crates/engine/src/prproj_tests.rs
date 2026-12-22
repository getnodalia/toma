//! Premiere projects through the commands: compressed on disk, opened or imported, and finding
//! media that moved together with them.

use std::io::Write;
use std::sync::Arc;

use serde_json::json;
use toma_project::MediaRef;

use crate::{Services, Session, presets_tests::MemFs};

fn gzip(text: &str) -> Vec<u8> {
    let mut e = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    e.write_all(text.as_bytes()).unwrap();
    e.finish().unwrap()
}

/// One second of a sound on one track, stored on a drive this computer does not have.
fn project() -> String {
    let s = toma_time::TICKS_PER_SECOND;
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><PremiereData Version="3">
<RootProjectItem ObjectUID="root"><ProjectItemContainer><Items><Item ObjectURef="p1"/></Items></ProjectItemContainer></RootProjectItem>
<ClipProjectItem ObjectUID="p1"><ProjectItem><Name>Rain</Name></ProjectItem><MasterClip ObjectURef="m1"/></ClipProjectItem>
<MasterClip ObjectUID="m1"><Clips><Clip ObjectRef="1"/></Clips><Name>rain.wav</Name></MasterClip>
<AudioClip ObjectID="1"><Clip><Source ObjectRef="2"/><InPoint>0</InPoint><OutPoint>{s}</OutPoint></Clip></AudioClip>
<AudioMediaSource ObjectID="2"><MediaSource><Media ObjectURef="media"/></MediaSource></AudioMediaSource>
<Media ObjectUID="media"><AudioStream ObjectRef="3"/><RelativePath>.\sound\rain.wav</RelativePath><FilePath>Q:\old\sound\rain.wav</FilePath></Media>
<AudioStream ObjectID="3"><FrameRate>5292000</FrameRate><Duration>{s}</Duration></AudioStream>
<Sequence ObjectUID="seq"><TrackGroups><TrackGroup><Second ObjectRef="4"/></TrackGroup></TrackGroups><Name>Storm</Name></Sequence>
<AudioTrackGroup ObjectID="4"><TrackGroup><Tracks><Track ObjectURef="t1"/></Tracks><FrameRate>5292000</FrameRate></TrackGroup></AudioTrackGroup>
<AudioClipTrack ObjectUID="t1"><ClipTrack><Track/><ClipItems><TrackItems><TrackItem ObjectRef="5"/></TrackItems></ClipItems></ClipTrack></AudioClipTrack>
<AudioClipTrackItem ObjectID="5"><ClipTrackItem><TrackItem><End>{s}</End></TrackItem><SubClip ObjectRef="6"/></ClipTrackItem></AudioClipTrackItem>
<SubClip ObjectID="6"><Clip ObjectRef="1"/><MasterClip ObjectURef="m1"/><Name>Rain</Name></SubClip>
</PremiereData>"#
    )
}

fn session() -> Session {
    let fs = Arc::new(MemFs::default());
    fs.write_file("/films/storm.prproj", &gzip(&project())).unwrap();
    fs.write_file("/films/sound/rain.wav", &toma_media::wav::write_wav16(&[0.1; 96_000], 2, 48_000)).unwrap();
    Session::new(fs)
}

fn rain_path(s: &Session) -> String {
    match &s.project.items.values().find(|i| i.name == "Rain").unwrap().as_media().unwrap().media {
        MediaRef::File { path } => path.clone(),
        other => panic!("{other:?}"),
    }
}

#[test]
fn import_links_media_beside_the_project() {
    let mut s = session();
    let r = s.execute("file.import", json!({"paths": ["/films/storm.prproj"]})).unwrap();
    assert_eq!(r["errors"].as_array().map_or(0, Vec::len), 0, "{r}");
    assert_eq!(r["documents"][0]["linkedMedia"], 1, "{r}");
    assert!(rain_path(&s).replace('\\', "/").ends_with("films/sound/rain.wav"), "{}", rain_path(&s));
    assert_eq!(s.active_sequence().unwrap().audio_tracks[0].items.len(), 1);
}

#[test]
fn open_makes_a_new_unsaved_project() {
    let mut s = session();
    s.execute("file.openDemoProject", json!({})).unwrap();
    s.execute("file.open", json!({"path": "/films/storm.prproj"})).unwrap();
    assert_eq!(s.project.name, "storm");
    assert_eq!(s.path, None, "saving must not write over the Premiere project");
    assert!(s.is_dirty());
    assert_eq!(s.project.items.values().filter(|i| i.as_sequence().is_some()).count(), 1);
}

#[test]
fn a_damaged_project_keeps_the_open_one() {
    let mut s = session();
    s.services.write_file("/films/bad.prproj", b"\x1f\x8b\x08\x00nothing").unwrap();
    s.execute("file.openDemoProject", json!({})).unwrap();
    let before = s.project.clone();
    assert!(s.execute("file.open", json!({"path": "/films/bad.prproj"})).is_err());
    assert_eq!(s.project.name, before.name);
}

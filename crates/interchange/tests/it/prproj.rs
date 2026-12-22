//! Premiere Pro projects: a hand-written document with the object graph real projects have (bins,
//! master clips, stills an hour into their source, nested sequences, transitions placed by their
//! alignment, normalised motion and gains below +15 dB), and damaged ones.

use toma_interchange::{Format, ImportOptions, Report, detect, import, prproj};
use toma_media::MediaKind;
use toma_project::{ItemKind, Label, MarkerKind, MediaRef, ParamValue, Project, Sequence, TransitionAlign};
use toma_time::{FrameRate, TICKS_PER_SECOND, Tick};

const S: i64 = TICKS_PER_SECOND;

fn track_item(tag: &str, id: u32, start: i64, end: i64, sub: u32, chain: u32) -> String {
    let start = if start == 0 { String::new() } else { format!("<Start>{start}</Start>") };
    format!(
        r#"<{tag} ObjectID="{id}"><ClipTrackItem><ComponentOwner><Components ObjectRef="{chain}"/></ComponentOwner>
        <TrackItem>{start}<End>{end}</End></TrackItem><SubClip ObjectRef="{sub}"/></ClipTrackItem></{tag}>"#
    )
}

fn clip(tag: &str, id: u32, source: u32, a: i64, b: i64, extra: &str) -> String {
    format!(r#"<{tag} ObjectID="{id}"><Clip><Source ObjectRef="{source}"/><InPoint>{a}</InPoint><OutPoint>{b}</OutPoint>{extra}</Clip></{tag}>"#)
}

fn sub_clip(id: u32, clip: u32, master: &str, name: &str) -> String {
    format!(r#"<SubClip ObjectID="{id}"><Clip ObjectRef="{clip}"/><MasterClip ObjectURef="{master}"/><Name>{name}</Name></SubClip>"#)
}

fn master(uid: &str, clips: &[u32], name: &str) -> String {
    let clips: String = clips.iter().enumerate().map(|(i, c)| format!(r#"<Clip Index="{i}" ObjectRef="{c}"/>"#)).collect();
    format!(r#"<MasterClip ObjectUID="{uid}"><Clips>{clips}</Clips><Name>{name}</Name></MasterClip>"#)
}

fn bin_item(uid: &str, master: &str, name: &str, label: usize) -> String {
    format!(
        r#"<ClipProjectItem ObjectUID="{uid}"><ProjectItem><Node><Properties>
        <Column.PropertyText.Label>BE.Prefs.LabelColors.{label}</Column.PropertyText.Label></Properties></Node><Name>{name}</Name></ProjectItem>
        <MasterClip ObjectURef="{master}"/></ClipProjectItem>"#
    )
}

fn track(tag: &str, uid: &str, state: &str, clips: &[u32], transitions: &[u32]) -> String {
    let refs = |ids: &[u32]| ids.iter().map(|i| format!(r#"<TrackItem ObjectRef="{i}"/>"#)).collect::<String>();
    format!(
        r#"<{tag} ObjectUID="{uid}"><ClipTrack><Track>{state}</Track><ClipItems><TrackItems>{}</TrackItems></ClipItems>
        <TransitionItems><TrackItems>{}</TrackItems></TransitionItems></ClipTrack></{tag}>"#,
        refs(clips),
        refs(transitions)
    )
}

fn sequence(uid: &str, name: &str, groups: [u32; 2], extra: &str) -> String {
    format!(
        r#"<Sequence ObjectUID="{uid}">{extra}<TrackGroups><TrackGroup Index="0"><Second ObjectRef="{}"/></TrackGroup>
        <TrackGroup Index="1"><Second ObjectRef="{}"/></TrackGroup></TrackGroups><Name>{name}</Name></Sequence>"#,
        groups[0], groups[1]
    )
}

fn groups(video: u32, audio: u32, v: &[&str], a: &[&str]) -> String {
    let refs = |ids: &[&str]| ids.iter().map(|i| format!(r#"<Track ObjectURef="{i}"/>"#)).collect::<String>();
    // 10594584000 ticks a frame is 23.976 fps, 5292000 a sample 48 kHz
    format!(
        r#"<VideoTrackGroup ObjectID="{video}"><TrackGroup><Tracks>{}</Tracks><FrameRate>10594584000</FrameRate></TrackGroup>
        <FrameRect>0,0,1000,500</FrameRect><PixelAspectRatio>1,1</PixelAspectRatio></VideoTrackGroup>
        <AudioTrackGroup ObjectID="{audio}"><TrackGroup><Tracks>{}</Tracks><FrameRate>5292000</FrameRate></TrackGroup></AudioTrackGroup>"#,
        refs(v),
        refs(a)
    )
}

fn param(id: u32, pid: u32, value: &str, keys: &str) -> String {
    let keys = if keys.is_empty() { String::new() } else { format!("<Keyframes>{keys}</Keyframes>") };
    format!(
        r#"<VideoComponentParam ObjectID="{id}"><Name>x{id}</Name><ParameterID>{pid}</ParameterID>
        <StartKeyframe>-91445760000000000,{value},0,0,0,0,0,0</StartKeyframe>{keys}</VideoComponentParam>"#
    )
}

fn document() -> String {
    let hour = 3600 * S;
    let mut d = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<PremiereData Version=\"3\"><Project ObjectRef=\"1\"/>");
    // bins: the sequence first, so its clips are met before the bin that holds them
    d += r#"<RootProjectItem ObjectUID="root"><ProjectItemContainer><Items><Item Index="0" ObjectURef="pi-seq"/><Item Index="1" ObjectURef="bin"/>
        <Item Index="2" ObjectURef="pi-nest"/><Item Index="3" ObjectURef="pi-title"/></Items></ProjectItemContainer></RootProjectItem>"#;
    d += r#"<BinProjectItem ObjectUID="bin"><ProjectItem><Name>Ríos</Name></ProjectItem><ProjectItemContainer><Items>
        <Item Index="0" ObjectURef="pi-river"/><Item Index="1" ObjectURef="pi-still"/><Item Index="2" ObjectURef="bin"/></Items></ProjectItemContainer></BinProjectItem>"#;
    d += &bin_item("pi-seq", "m-seq", "Cut", 5);
    d += &bin_item("pi-nest", "m-nest", "Opening", 5);
    d += &bin_item("pi-river", "m-river", "River", 7);
    d += &bin_item("pi-still", "m-still", "Leaf", 3);
    d += &bin_item("pi-title", "m-title", "Title", 0);
    // media
    d += r#"<Media ObjectUID="river"><AudioStream ObjectRef="101"/><VideoStream ObjectRef="102"/><RelativePath>.\media\river.mp4</RelativePath>
        <FilePath>D:\films\media\river.mp4</FilePath></Media>
        <AudioStream ObjectID="101"><AudioChannelLayout>[{"channellabel":100},{"channellabel":101}]</AudioChannelLayout><FrameRate>5292000</FrameRate></AudioStream>"#;
    d += &format!(
        r#"<VideoStream ObjectID="102"><FrameRate>10594584000</FrameRate><Duration>{}</Duration><FrameRect>0,0,2000,1000</FrameRect></VideoStream>"#,
        60 * S
    );
    d += r#"<Media ObjectUID="leaf"><VideoStream ObjectRef="103"/><FilePath>/films/leaf.png</FilePath></Media>
        <VideoStream ObjectID="103"><FrameRate>10594584000</FrameRate><IsStill>true</IsStill><FrameRect>0,0,400,300</FrameRect></VideoStream>
        <Media ObjectUID="title"><FilePath>1196574324</FilePath></Media>"#;
    for (id, media) in [(110, "river"), (111, "leaf"), (112, "title")] {
        d += &format!(r#"<VideoMediaSource ObjectID="{id}"><MediaSource><Media ObjectURef="{media}"/></MediaSource></VideoMediaSource>"#);
    }
    d += r#"<AudioMediaSource ObjectID="113"><MediaSource><Media ObjectURef="river"/></MediaSource></AudioMediaSource>"#;
    for (id, seq) in [(114, "seq"), (115, "nest")] {
        d += &format!(r#"<VideoSequenceSource ObjectID="{id}"><SequenceSource><Sequence ObjectURef="{seq}"/></SequenceSource></VideoSequenceSource>"#);
    }
    d += &(master("m-river", &[120, 121], "river.mp4") + &master("m-still", &[122], "leaf.png") + &master("m-title", &[123], "Title"));
    d += &(master("m-seq", &[124], "Cut") + &master("m-nest", &[125], "Opening"));
    d += &(clip("VideoClip", 120, 110, 10 * S, 20 * S, "") + &clip("AudioClip", 121, 113, 10 * S, 20 * S, ""));
    d += &(clip("VideoClip", 122, 111, hour, hour + 5 * S, "") + &clip("VideoClip", 123, 112, hour, hour + S, ""));
    d += &(clip("VideoClip", 124, 114, 0, 9 * S, "") + &clip("VideoClip", 125, 115, 0, 2 * S, ""));
    // the cut: river at half speed, leaf, title, nested sequence
    let props = format!(
        "<Node><Properties><MZ.WorkInPoint>{S}</MZ.WorkInPoint><MZ.WorkOutPoint>{}</MZ.WorkOutPoint></Properties></Node>
        <MarkerOwner><Markers ObjectRef=\"300\"/></MarkerOwner>
        <PersistentGroupContainer><LinkContainer><Links><Link ObjectRef=\"310\"/></Links></LinkContainer></PersistentGroupContainer>",
        4 * S
    );
    d += &(sequence("seq", "Cut", [200, 201], &props) + &groups(200, 201, &["v1", "v2"], &["a1"]));
    d += &track(
        "VideoClipTrack",
        "v1",
        "<IsLocked>true</IsLocked><IsMuted>false</IsMuted><IsSyncLocked>false</IsSyncLocked>",
        &[210, 211, 212, 213],
        &[230, 231],
    );
    d += &track("VideoClipTrack", "v2", "<IsMuted>true</IsMuted>", &[], &[]);
    d += &track("AudioClipTrack", "a1", "<IsMuted>true</IsMuted>", &[214], &[]);
    d += &track_item("VideoClipTrackItem", 210, 0, 4 * S, 220, 240);
    d += &track_item("VideoClipTrackItem", 211, 4 * S, 6 * S, 221, 241);
    d += &track_item("VideoClipTrackItem", 212, 6 * S, 7 * S, 222, 0);
    d += &track_item("VideoClipTrackItem", 213, 7 * S, 9 * S, 223, 0);
    d += &track_item("AudioClipTrackItem", 214, 0, 4 * S, 224, 242);
    d += &(sub_clip(220, 225, "m-river", "River") + &clip("VideoClip", 225, 110, 12 * S, 14 * S, "<PlaybackSpeed>0.5</PlaybackSpeed>"));
    d += &(sub_clip(221, 226, "m-still", "Leaf") + &clip("VideoClip", 226, 111, hour, hour + 2 * S, ""));
    d += &(sub_clip(222, 227, "m-title", "Title") + &clip("VideoClip", 227, 112, hour, hour + S, ""));
    d += &(sub_clip(223, 228, "m-nest", "Opening") + &clip("VideoClip", 228, 115, 0, 2 * S, ""));
    d += &sub_clip(224, 229, "m-river", "River");
    d += &format!(
        r#"<AudioClip ObjectID="229"><Clip><Source ObjectRef="113"/><InPoint>{}</InPoint><OutPoint>{}</OutPoint></Clip><SecondaryContents>
        <SecondaryContentItem ObjectRef="250"/></SecondaryContents></AudioClip><SecondaryContent ObjectID="250"><Content ObjectRef="113"/><ChannelIndex>1</ChannelIndex></SecondaryContent>"#,
        12 * S,
        16 * S
    );
    for (id, start, align, out, name) in [(230, 4 * S - S / 2, S / 2, true, "ADBE Cross Dissolve New"), (231, 6 * S - S, S, false, "AE.ADBE Dip To Black")] {
        d += &format!(
            r#"<VideoTransitionTrackItem ObjectID="{id}"><TransitionTrackItem><TrackItem><Start>{start}</Start><End>{}</End></TrackItem><Alignment>{align}</Alignment>
            <DisplayName>Disolución</DisplayName><MatchName>{name}</MatchName><HasOutgoingClip>true</HasOutgoingClip><HasIncomingClip>{out}</HasIncomingClip>
            </TransitionTrackItem></VideoTransitionTrackItem>"#,
            start + S
        );
    }
    // effects: motion and an unknown filter on the leaf, a level on the sound
    let chain = |id: u32, components: &[u32]| {
        let refs: String = components.iter().map(|c| format!(r#"<Component ObjectRef="{c}"/>"#)).collect();
        format!(r#"<VideoComponentChain ObjectID="{id}"><ComponentChain><Components>{refs}</Components></ComponentChain></VideoComponentChain>"#)
    };
    d += &(chain(240, &[]) + &chain(241, &[260, 261]) + &chain(242, &[262]));
    d += r#"<VideoFilterComponent ObjectID="260"><Component><Params><Param Index="0" ObjectRef="270"/><Param Index="1" ObjectRef="271"/><Param Index="2" ObjectRef="272"/>
        </Params><DisplayName>Movimiento</DisplayName></Component><MatchName>AE.ADBE Motion</MatchName></VideoFilterComponent>
        <VideoFilterComponent ObjectID="261"><Component><DisplayName>Sparkle</DisplayName></Component><MatchName>AE.VENDOR Sparkle</MatchName></VideoFilterComponent>
        <AudioFilterComponent ObjectID="262"><AudioComponent><Component><Params><Param Index="0" ObjectRef="273"/><Param Index="1" ObjectRef="274"/></Params>
        <DisplayName>Volumen</DisplayName></Component></AudioComponent><FilterMatchName>Internal Volume Stereo</FilterMatchName></AudioFilterComponent>"#;
    d += &param(270, 1, "0.25:0.5", &format!("{hour},0.25:0.5,0,0,0,0,0,0;{},0.75:1.5,0,0,0,0,0,0;", hour + S));
    d += &(param(271, 2, "57", "") + &param(272, 6, "0.5:0.5", "") + &param(273, 0, "false", "") + &param(274, 0, "0.10000000149", ""));
    // a marker and a link
    d += r#"<Markers ObjectID="300"><Markers><Marker Index="0"><Second ObjectRef="301"/></Marker></Markers></Markers>"#;
    d += &format!(
        r#"<Marker ObjectID="301"><DVAMarker>{{"DVAMarker":{{"mComment":"aquí","mDuration":{{"ticks":{S}}},"mName":"Beat","mStartTime":{{"ticks":{}}},"mType":"Chapter"}}}}</DVAMarker></Marker>"#,
        2 * S
    );
    d += r#"<Link ObjectID="310"><TrackItems><TrackItem ObjectRef="210"/><TrackItem ObjectRef="214"/></TrackItems></Link>"#;
    // the nested sequence, which also holds the cut it is in
    d += &(sequence("nest", "Opening", [400, 401], "") + &groups(400, 401, &["nv1"], &[]));
    d += &track("VideoClipTrack", "nv1", "", &[410, 411], &[]);
    d += &(track_item("VideoClipTrackItem", 410, 0, S, 420, 0) + &sub_clip(420, 421, "m-river", "River") + &clip("VideoClip", 421, 110, 0, S, ""));
    d += &(track_item("VideoClipTrackItem", 411, S, 2 * S, 422, 0) + &sub_clip(422, 423, "m-seq", "Cut") + &clip("VideoClip", 423, 114, 0, S, ""));
    d + "</PremiereData>"
}

fn read(text: &str) -> (Project, Vec<toma_project::ItemId>, Report) {
    let (imported, report) = import(text.as_bytes(), Format::Prproj, Some("/home/me/films")).unwrap();
    (imported.project, imported.sequences, report)
}

fn sequence_named<'a>(p: &'a Project, name: &str) -> &'a Sequence {
    p.items.values().find(|i| i.name == name && i.as_sequence().is_some()).unwrap().as_sequence().unwrap()
}

#[test]
fn bins_and_media() {
    let (p, top, report) = read(&document());
    let river = p.items.values().find(|i| i.name == "River").unwrap();
    assert_eq!(river.label, Label::Mango);
    let media = river.as_media().unwrap();
    assert!(matches!(&media.media, MediaRef::File { path } if path.ends_with("river.mp4")), "{:?}", media.media);
    assert_eq!(media.info.video.as_ref().map(|v| (v.width, v.height, v.frame_rate)), Some((2000, 1000, FrameRate::FPS_23_976)));
    assert_eq!((media.mark_in, media.mark_out), (Some(Tick(10 * S)), Some(Tick(20 * S))));
    let leaf = p.items.values().find(|i| i.name == "Leaf").unwrap();
    assert_eq!(leaf.as_media().unwrap().info.kind, MediaKind::Still);
    // Media a sequence uses is in its own bin, not where the sequence is.
    let at_root = |id| p.root.children.iter().any(|e| matches!(e, toma_project::BinEntry::Item(i) if *i == id));
    assert!(!at_root(river.id) && !at_root(leaf.id));
    assert_eq!(p.items.values().filter(|i| i.name == "River").count(), 1);
    assert_eq!(top.len(), 1, "the nested sequence is not a top one");
    assert_eq!(p.item(top[0]).unwrap().name, "Cut");
    assert!(report.mentions("\"Title\" is a title or generated"), "{report}");
}

#[test]
fn sequence_clips_and_transitions() {
    let (p, _, report) = read(&document());
    let seq = sequence_named(&p, "Cut");
    assert_eq!((seq.settings.width, seq.settings.height, seq.settings.frame_rate, seq.settings.sample_rate), (1000, 500, FrameRate::FPS_23_976, 48_000));
    assert_eq!(seq.work_area.map(|r| (r.start, r.end())), Some((Tick(S), Tick(4 * S))));
    let v1 = &seq.video_tracks[0];
    assert!(v1.locked && !v1.sync_lock && v1.enabled);
    assert!(!seq.video_tracks[1].enabled && seq.audio_tracks[0].muted);
    v1.check().unwrap();
    // the title is named in the report and leaves a gap
    let names: Vec<_> = v1.items.iter().map(|i| (i.name.as_str(), i.start.0 / S, i.duration.0 / S)).collect();
    assert_eq!(names, [("River", 0, 4), ("Leaf", 4, 2), ("Opening", 7, 2)]);
    assert!(report.mentions("\"Title\" is a title"), "{report}");
    let river = &v1.items[0];
    assert_eq!((river.source_in, river.speed, river.source_out()), (Tick(12 * S), 0.5, Tick(14 * S)));
    let sound = &seq.audio_tracks[0].items[0];
    assert!(river.link.is_some() && river.link == sound.link);
    assert_eq!(sound.source_channels, [1]);
    // transitions, by their match names whatever language the project was made in
    let [dissolve, dip] = v1.transitions.as_slice() else { panic!("{:?}", v1.transitions) };
    assert_eq!((dissolve.effect.effect.as_str(), dissolve.align), ("cross_dissolve", TransitionAlign::CenterAtCut));
    assert_eq!((dissolve.from, dissolve.to), (Some(river.id), Some(v1.items[1].id)));
    assert_eq!((dip.effect.effect.as_str(), dip.align, dip.from, dip.to), ("dip_to_black", TransitionAlign::EndAtCut, Some(v1.items[1].id), None));
    let [marker] = seq.markers.as_slice() else { panic!("{:?}", seq.markers) };
    assert_eq!((marker.name.as_str(), marker.comment.as_str(), marker.kind), ("Beat", "aquí", MarkerKind::Chapter));
    assert_eq!((marker.start, marker.duration), (Tick(2 * S), Tick(S)));
}

#[test]
fn effects_and_keyframes() {
    let (p, _, report) = read(&document());
    let seq = sequence_named(&p, "Cut");
    let leaf = &seq.video_tracks[0].items[1];
    assert_eq!(leaf.source_in, Tick::ZERO, "a still has no time of its own");
    let motion = leaf.effect("motion").unwrap();
    let point = |v: &ParamValue| v.as_vec2().map(|v| (v.x, v.y)).unwrap();
    let position = motion.param("position").unwrap();
    // positions are fractions of the sequence frame, and keyframes count from the still's In point
    let keys: Vec<_> = position.keyframes.iter().map(|k| (k.time.0 / S, point(&k.value))).collect();
    assert_eq!(keys, [(0, (250.0, 250.0)), (1, (750.0, 750.0))]);
    assert_eq!(motion.param("scale").unwrap().value.as_f64(), Some(57.0));
    assert!(point(&motion.param("anchor").unwrap().value).0.is_nan(), "a centred anchor follows the picture's real size");
    assert!(report.mentions("Sparkle"), "{report}");
    let sound = &seq.audio_tracks[0].items[0];
    assert_eq!(sound.effect("volume").unwrap().param("level").unwrap().value.as_f64(), Some(-5.0));
}

#[test]
fn a_sequence_inside_itself_is_left_out() {
    let (p, _, report) = read(&document());
    let nest = sequence_named(&p, "Opening");
    assert_eq!(nest.video_tracks[0].items.iter().map(|i| i.name.as_str()).collect::<Vec<_>>(), ["River"]);
    assert!(report.mentions("contains itself"), "{report}");
}

#[test]
fn relative_paths_come_with_the_media() {
    let read = prproj::import(document().as_bytes(), &ImportOptions::default(), &mut Report::default()).unwrap();
    assert_eq!(read.relative_paths.values().collect::<Vec<_>>(), ["media/river.mp4"]);
    assert!(read.relative_paths.keys().all(|k| k.ends_with("river.mp4")));
}

#[test]
fn an_adjustment_layer_and_generated_media() {
    let text = document().replace(r#"<VideoClip ObjectID="122">"#, r#"<VideoClip ObjectID="122"><AdjustmentLayer>true</AdjustmentLayer>"#);
    let (p, _, _) = read(&text);
    assert!(p.items.values().any(|i| i.name == "Leaf" && matches!(i.kind, ItemKind::AdjustmentLayer { .. })));
}

#[test]
fn caption_tracks_are_named_in_the_report() {
    let with = |tracks: &str| {
        document()
            .replacen(
                r#"<TrackGroup Index="1"><Second ObjectRef="201"/></TrackGroup>"#,
                r#"<TrackGroup Index="1"><Second ObjectRef="201"/></TrackGroup><TrackGroup Index="2"><Second ObjectRef="900"/></TrackGroup>"#,
                1,
            )
            .replacen("</PremiereData>", &format!(r#"<DataTrackGroup ObjectID="900"><TrackGroup>{tracks}</TrackGroup></DataTrackGroup></PremiereData>"#), 1)
    };
    let named = |text: &str| read(text).2.to_string().contains("caption or data track");
    assert!(named(&with(r#"<Tracks><Track Index="0" ObjectURef="c1"/></Tracks>"#)));
    assert!(!named(&with("")), "every sequence has an empty data group");
}

#[test]
fn detection_and_errors() {
    let text = document();
    assert_eq!(detect(text.as_bytes(), Some("prproj")), Some(Format::Prproj));
    assert_eq!(detect(text.as_bytes(), Some("prfpset")), None, "presets are the same kind of XML");
    assert_eq!(detect(&[0x1f, 0x8b, 8, 0], Some("prproj")), Some(Format::Prproj));
    assert_eq!(detect(&[0x1f, 0x8b, 8, 0], Some("gz")), None);
    for bad in [&b""[..], b"<PremiereData", b"<xmeml/>", b"<PremiereData/>", &[0x1f, 0x8b, 8, 0], &[0xff, 0xfe]] {
        assert!(import(bad, Format::Prproj, None).is_err());
    }
}

/// Every truncation of the values and every dangling reference is an odd project, not a crash.
#[test]
fn damaged_projects_do_not_panic() {
    let text = document();
    let numbers: Vec<_> = text.match_indices("<Start>").chain(text.match_indices("<End>")).chain(text.match_indices("<InPoint>")).collect();
    for value in ["-1", "9223372036854775807", "-9223372036854775808", "", "x"] {
        for (at, tag) in &numbers {
            let start = at + tag.len();
            let end = start + text[start..].find('<').unwrap();
            let (p, _, _) = read(&format!("{}{value}{}", &text[..start], &text[end..]));
            for seq in p.items.values().filter_map(|i| i.as_sequence()) {
                seq.all_tracks().for_each(|t| t.check().unwrap());
            }
        }
    }
    let refs: Vec<_> = text.match_indices("ObjectRef=\"").chain(text.match_indices("ObjectURef=\"")).collect();
    for (at, tag) in refs {
        let start = at + tag.len();
        let end = start + text[start..].find('"').unwrap();
        // to nothing, and to an object of another type
        for to in ["none", "root", "seq", "210"] {
            let _ = import(format!("{}{to}{}", &text[..start], &text[end..]).as_bytes(), Format::Prproj, None);
        }
    }
}

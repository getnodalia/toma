//! Whole jobs through the tools, on Toma's own generated footage.

use nodalia_assistant::{Host, Lang};
use serde_json::{Value, json};
use toma_agent::Editor;
use toma_engine::Session;

fn with_footage() -> Session {
    let mut s = Session::new(std::sync::Arc::new(toma_engine::FsServices));
    s.execute("file.importDemoFootage", json!({})).unwrap();
    s
}

fn items(e: &mut Editor) -> Vec<(u64, bool, f64)> {
    let read = e.call("read_media", &json!({})).unwrap();
    let all = read["items"].as_array().unwrap();
    all.iter().filter(|i| i["type"] != "Sequence").map(|i| (i["item"].as_u64().unwrap(), i["sound"] == true, i["seconds"].as_f64().unwrap_or(0.0))).collect()
}

fn findings(e: &mut Editor) -> Vec<String> {
    let r = e.call("review_sequence", &json!({})).unwrap();
    r["findings"].as_array().unwrap().iter().map(|f| f["message"].as_str().unwrap().to_string()).collect()
}

fn save(name: &str, out: &nodalia_assistant::ToolOutput) {
    use base64::Engine as _;
    let Some(dir) = std::env::var_os("TOMA_AGENT_SHOWCASE_DIR") else { return };
    for (i, p) in out.images.iter().enumerate() {
        let png = base64::engine::general_purpose::STANDARD.decode(&p.data).unwrap();
        std::fs::write(std::path::Path::new(&dir).join(format!("{name}-{i}.png")), png).unwrap();
    }
}

/// The job the tools exist for: a finished piece from footage, in one call, clean on review and
/// gone with one undo.
#[test]
fn a_whole_video_is_one_call_and_one_undo_step() {
    let mut s = with_footage();
    let mut e = Editor::new(&mut s, Lang::English);
    let all = items(&mut e);
    assert!(all.len() >= 4, "{all:?}");
    save("media", &e.call_rich("view_media", &json!({"items": all.iter().map(|i| i.0).collect::<Vec<_>>()})).unwrap());
    e.call("start_sequence", &json!({"name": "Trip", "format": "16:9", "fps": 25})).unwrap();
    let before = e.undo_depth();
    let cut = e
        .call(
            "build_cut",
            &json!({
                "shots": [
                    {"item": all[0].0, "seconds": 4, "look": "Golden Dusk"},
                    {"item": all[1].0, "in": 1, "out": 4, "transition": "Cross Dissolve"},
                    {"item": all[2].0, "seconds": 3, "speed": 0.5, "movement": "zoom_in"},
                    {"color": "#101418", "seconds": 3, "transition": "Cross Dissolve"},
                ],
                "titles": [
                    {"text": "A day by the sea", "second_line": "Summer 2026", "on_shot": 1, "at": 0.5, "seconds": 3},
                    {"text": "Marta Ruiz", "second_line": "Guide", "style": "lower_third", "on_shot": 2, "at": 0.4, "seconds": 2.4},
                    {"text": "Thank you", "on_shot": 4, "at": 0.3, "seconds": 2.6},
                ],
                "captions": [{"text": "The coast at dusk", "on_shot": 3, "at": 0.2, "seconds": 2}],
                "fade_in": 0.5, "fade_out": 0.8,
            }),
        )
        .unwrap();
    assert_eq!(cut["sequence_seconds"], 13.0, "{cut}");
    let starts: Vec<f64> = cut["shots"].as_array().unwrap().iter().map(|s| s["start"].as_f64().unwrap()).collect();
    assert_eq!(starts, [0.0, 4.0, 7.0, 10.0]);
    assert_eq!(e.undo_depth(), before + 1);
    assert_eq!(findings(&mut e), Vec::<String>::new());
    let read = e.call("read_sequence", &json!({})).unwrap();
    assert_eq!(read["captions"][0]["start"], 7.2);
    let shots = &read["tracks"][0]["clips"];
    assert_eq!(shots[1]["transition_in"]["name"], "Cross Dissolve");
    assert_eq!(shots[2]["speed"], 0.5);
    save("cut-shots", &e.call_rich("view_sequence", &json!({"each_shot": true})).unwrap());
    save("cut-title", &e.call_rich("view_sequence", &json!({"at": 2})).unwrap());
    save("cut-lower-third", &e.call_rich("view_sequence", &json!({"at": 5.5})).unwrap());
    e.undo(1).unwrap();
    assert_eq!(e.call("read_sequence", &json!({})).unwrap()["seconds"], 0.0);
}

#[test]
fn a_vertical_video_is_filled_and_its_titles_stay_inside() {
    let mut s = with_footage();
    let mut e = Editor::new(&mut s, Lang::English);
    let all = items(&mut e);
    let made = e.call("start_sequence", &json!({"name": "Reel", "format": "9:16", "fps": 30})).unwrap();
    assert_eq!((made["width"].as_u64(), made["height"].as_u64()), (Some(1080), Some(1920)));
    e.call(
        "build_cut",
        &json!({
            "shots": [{"item": all[0].0, "seconds": 5, "movement": "pan_left"}, {"item": all[3].0, "seconds": 2}],
            "titles": [{"text": "Everything that happened that long summer", "at": 0.2, "seconds": 4.5}],
        }),
    )
    .unwrap();
    assert_eq!(findings(&mut e), Vec::<String>::new());
    save("vertical", &e.call_rich("view_sequence", &json!({"frames": 6})).unwrap());
}

#[test]
fn a_part_that_is_wrong_changes_nothing_and_is_named() {
    let mut s = with_footage();
    let mut e = Editor::new(&mut s, Lang::English);
    let all = items(&mut e);
    let none = e.call("build_cut", &json!({"shots": [{"item": all[0].0}]})).unwrap_err();
    assert!(none.contains("start_sequence"), "{none}");
    e.call("start_sequence", &json!({"name": "Trip"})).unwrap();
    let good = json!({"item": all[0].0, "seconds": 2});
    let bad: [(Value, &str); 9] = [
        (json!({"shots": [good, {"item": 999_999}]}), "shot 2"),
        (json!({"shots": [good, {"item": all[0].0, "in": 0, "out": 1e5}]}), "shot 2"),
        (json!({"shots": [{"item": all[0].0, "in": 3, "out": 2}]}), "no length"),
        (json!({"shots": [{"item": all[0].0, "seconds": 2, "look": "nope"}]}), "Golden Dusk"),
        (json!({"shots": [good], "titles": [{"text": "a", "on_shot": 4}]}), "title 1"),
        (json!({"shots": [good], "titles": [{"text": "a", "color": "red"}]}), "colour"),
        (json!({"shots": [good, {"item": all[1].0, "seconds": 2, "transition": "Sparkle"}]}), "Sparkle"),
        (json!({"shots": "all"}), "list"),
        (json!({}), "shots"),
    ];
    let depth = e.undo_depth();
    for (input, says) in bad {
        let err = e.call("build_cut", &input).unwrap_err();
        assert!(err.contains(says) && err.contains("Nothing was changed"), "{input}: {err}");
        assert_eq!(e.undo_depth(), depth, "{input}");
        assert_eq!(e.call("read_sequence", &json!({})).unwrap()["seconds"], 0.0, "{input}");
    }
}

#[test]
fn a_shot_at_another_speed_replaces_only_its_place() {
    let mut s = with_footage();
    let mut e = Editor::new(&mut s, Lang::English);
    let all = items(&mut e);
    e.call("start_sequence", &json!({"name": "Trip", "fps": 25})).unwrap();
    e.call("build_cut", &json!({"shots": [{"item": all[0].0, "seconds": 3}, {"item": all[1].0, "seconds": 3}]})).unwrap();
    let fast = e.call("build_cut", &json!({"shots": [{"item": all[2].0, "seconds": 1, "speed": 3, "at": 1}]})).unwrap();
    assert_eq!((fast["shots"][0]["start"].as_f64(), fast["shots"][0]["end"].as_f64()), (Some(1.0), Some(2.0)));
    assert_eq!(fast["sequence_seconds"], 6.0);
    assert_eq!(findings(&mut e), Vec::<String>::new());
    // One shot in slow motion that fills its place to the frame: nothing black is left behind it.
    e.call("build_cut", &json!({"shots": [{"item": all[2].0, "seconds": 1, "speed": 0.7, "at": 3}]})).unwrap();
    assert_eq!(findings(&mut e), Vec::<String>::new());
    let pushed = e.call("build_cut", &json!({"shots": [{"item": all[3].0, "seconds": 2, "at": 3, "insert": true}]})).unwrap();
    assert_eq!(pushed["sequence_seconds"], 8.0);
}

#[test]
fn a_careless_cut_is_told_what_is_wrong() {
    let mut s = with_footage();
    let mut e = Editor::new(&mut s, Lang::English);
    let all = items(&mut e);
    e.call("start_sequence", &json!({"name": "Trip", "format": "9:16"})).unwrap();
    e.call(
        "build_cut",
        &json!({
            "shots": [{"item": all[0].0, "seconds": 2, "framing": "fit"}, {"item": all[1].0, "seconds": 0.1}, {"item": all[1].0, "seconds": 2, "at": 4}],
            "titles": [{"text": "one two three four five six seven eight nine", "seconds": 1}],
        }),
    )
    .unwrap();
    let said = findings(&mut e).join("\n");
    for part in ["no picture from 2.08", "a flash", "does not fill the frame", "too short to read its 9 words"] {
        assert!(said.contains(part), "{part}: {said}");
    }
    assert!(e.review().is_some());
}

#[test]
fn commands_run_in_batches_and_files_stay_out_of_reach() {
    let mut s = with_footage();
    let mut e = Editor::new(&mut s, Lang::English);
    let all = items(&mut e);
    e.call("start_sequence", &json!({"name": "Trip"})).unwrap();
    let before = e.undo_depth();
    e.call(
        "run_commands",
        &json!({"steps": [
            {"command": "timeline.place", "params": {"item": all[0].0, "track": "V1", "seconds": 0, "duration": {"seconds": 2}}},
            {"command": "effects.apply", "params": {"clips": [{"$ref": "1.clips.0"}], "effect": "gaussian_blur"}},
        ]}),
    )
    .unwrap();
    assert_eq!(e.undo_depth(), before + 1);
    for (command, params) in [("file.saveAs", json!({})), ("export.quick", json!({})), ("captions.add", json!({"path": "/tmp/a.srt"}))] {
        assert!(e.call("run_command", &json!({"command": command, "params": params})).is_err(), "{command}");
    }
    let listed = e.call("list_commands", &json!({"query": "save project"})).unwrap().to_string();
    assert!(!listed.contains("file.save"), "{listed}");
}

/// An agent's work does not push the person's own steps out of the history.
#[test]
fn the_history_makes_room() {
    let mut s = with_footage();
    s.history.limit = 3;
    let mut e = Editor::new(&mut s, Lang::English);
    for i in 0..5 {
        let depth = e.undo_depth();
        e.call("start_sequence", &json!({"name": format!("S{i}")})).unwrap();
        assert_eq!(e.undo_depth(), depth + 1);
    }
}

#[test]
fn hostile_input_is_refused() {
    let mut s = with_footage();
    let mut e = Editor::new(&mut s, Lang::English);
    e.call("start_sequence", &json!({"name": "Trip"})).unwrap();
    let odd = [json!(null), json!(-1), json!(1e300), json!("x"), json!([]), json!({"a": [1]}), json!(true)];
    for t in e.tools() {
        let keys: Vec<String> = t.schema["properties"].as_object().unwrap().keys().cloned().collect();
        for k in &keys {
            for v in &odd {
                let _ = e.call_rich(&t.name, &json!({k.as_str(): v}));
            }
        }
        for v in &odd {
            let _ = e.call_rich(&t.name, v);
        }
    }
    for (part, keys) in [
        ("shots", ["item", "in", "speed", "track", "at"]),
        ("titles", ["text", "on_shot", "size", "at", "position"]),
        ("sounds", ["item", "in", "role", "at", "duck"]),
    ] {
        for k in keys {
            for v in &odd {
                let _ = e.call("build_cut", &json!({part: [{k: v}, v]}));
            }
        }
    }
}

#[test]
fn music_runs_under_the_shots_and_gives_way_to_a_voice() {
    let mut s = with_footage();
    let mut e = Editor::new(&mut s, Lang::English);
    let all: Vec<(u64, bool, f64)> = items(&mut e).into_iter().filter(|i| i.1).collect();
    assert!(all.len() >= 3, "{all:?}");
    e.call("start_sequence", &json!({"name": "Trip"})).unwrap();
    let cut = e
        .call(
            "build_cut",
            &json!({
                "shots": [{"item": all[0].0, "seconds": 4, "sound": false}, {"item": all[1].0, "seconds": 4, "sound": false}],
                "sounds": [{"item": all[2].0, "duck": true}, {"item": all[1].0, "role": "voice", "on_shot": 2, "at": 0.5, "seconds": 2}],
            }),
        )
        .unwrap();
    let (music, voice) = (&cut["sounds"][0], &cut["sounds"][1]);
    assert_eq!((music["track"].as_str(), music["end"].as_f64()), (Some("A2"), Some(8.0)), "{cut}");
    assert_eq!((voice["track"].as_str(), voice["start"].as_f64()), (Some("A3"), Some(4.48)), "{cut}");
    let said = findings(&mut e);
    assert!(!said.iter().any(|f| f.contains("over")), "{said:?}");
    // The level dips: it is keyframed around the voice.
    let clip = toma_project::ClipId(music["clip"].as_u64().unwrap());
    let effects = format!("{:?}", s.active_sequence().unwrap().find_item(clip).unwrap().1.effects);
    assert!(effects.matches("Keyframe").count() >= 2, "{effects}");
    let mut e = Editor::new(&mut s, Lang::English);
    // Without ducking, the review hears it.
    e.undo(1).unwrap();
    e.call(
        "build_cut",
        &json!({
            "shots": [{"item": all[0].0, "seconds": 6, "sound": false}],
            "sounds": [{"item": all[2].0, "volume_db": 0}, {"item": all[1].0, "role": "voice", "at": 1, "seconds": 3}],
        }),
    )
    .unwrap();
    let said = findings(&mut e).join(" ");
    assert!(said.contains("over the sound of"), "{said}");
}

/// In a window the frames are drawn beside it: the call is not ready until they are, and a change
/// meanwhile starts them again.
#[test]
fn pictures_are_drawn_beside_the_window() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    let mut s = with_footage();
    let woken = Arc::new(AtomicUsize::new(0));
    let count = woken.clone();
    let mut views = toma_agent::Views::new(Arc::new(move || {
        count.fetch_add(1, Ordering::SeqCst);
    }));
    let mut e = Editor::new(&mut s, Lang::English).with_views(&mut views);
    let first = items(&mut e)[0].0;
    let ask = json!({"item": first, "frames": 4});
    let wait = |e: &mut Editor, more: usize| {
        let until = std::time::Instant::now() + std::time::Duration::from_secs(60);
        while woken.load(Ordering::SeqCst) < more {
            assert!(std::time::Instant::now() < until, "the picture never came");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(e.ready("view_media", &ask));
    };
    assert!(!e.ready("view_media", &ask));
    wait(&mut e, 1);
    e.call("start_sequence", &json!({"name": "Trip"})).unwrap();
    assert!(!e.ready("view_media", &ask), "the project is another now");
    wait(&mut e, 2);
    let seen = e.call_rich("view_media", &ask).unwrap();
    assert_eq!((seen.images.len(), seen.value["frames"].as_array().unwrap().len()), (1, 4));
    // What is wrong, and what draws nothing, answers at once.
    assert!(e.ready("view_media", &json!({"item": 999_999})));
    assert!(e.call_rich("view_media", &json!({"item": 999_999})).is_err());
    assert!(e.ready("read_media", &json!({})));
}

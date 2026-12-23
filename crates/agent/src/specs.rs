//! The tools as a model reads them: what each does, and what it takes.

use nodalia_assistant::ToolSpec;
use serde_json::{Value, json};

use crate::cut::{MOST_SHOTS, MOST_TEXTS, MOVES};
use crate::look::MOST_FRAMES;
use crate::setup::FORMATS;
use crate::sound::ROLE_NAMES;
use crate::title::{PLACES, STYLE_NAMES};

fn tool(name: &str, description: &str, schema: Value, read_only: bool, visual: bool) -> ToolSpec {
    ToolSpec { name: name.into(), description: description.into(), schema, read_only, visual }
}

fn object(properties: Value, required: &[&str]) -> Value {
    json!({"type": "object", "properties": properties, "required": required})
}

fn words(description: &str) -> Value {
    json!({"type": "string", "description": description})
}

fn number(description: &str) -> Value {
    json!({"type": "number", "description": description})
}

fn yes(description: &str) -> Value {
    json!({"type": "boolean", "description": description})
}

fn one_of(values: &[&str], description: &str) -> Value {
    json!({"type": "string", "enum": values, "description": description})
}

fn many(most: usize, items: Value) -> Value {
    json!({"type": "array", "maxItems": most, "items": items})
}

fn item() -> Value {
    json!({"type": ["integer", "string"], "description": "The media item's number from read_media, or its exact name"})
}

const ON_SHOT: &str = "Counts `at` from the start of this shot of the call (the first is 1)";

fn shot() -> Value {
    object(
        json!({
            "item": item(),
            "color": words("Instead of `item`: a plain card of this colour, \"#101418\""),
            "in": number("Where the part starts in the source, in seconds; 0 by default"),
            "out": number("Where it ends in the source"),
            "seconds": number("Instead of `out`: how long the shot lasts on screen"),
            "speed": number("1 is normal, 0.5 half speed, 2 double"),
            "framing": one_of(&["fill", "fit", "original"], "fill crops to fill the frame (default); fit shows it all, with bars"),
            "movement": one_of(&MOVES, "A slow move over the shot, for stills"),
            "look": words("A colour grading preset; lumetri.presets lists them"),
            "transition": words("How it comes in after the shot before: \"Cross Dissolve\", \"Dip to Black\"…; effects.list with kind VideoTransition lists them. A plain cut by default"),
            "transition_seconds": number("0.6 by default"),
            "sound": yes("Whether its own sound is used; true on V1, false above it"),
            "volume_db": number("Gain of its own sound"),
            "track": json!({"type": "integer", "minimum": 1, "maximum": 20, "description": "1 (V1) by default; 2 and up lie over it"}),
            "at": number("Where it starts in the sequence; after the last clip of its track by default. What is there is replaced"),
            "insert": yes("With `at`: push what follows later instead of replacing it"),
        }),
        &[],
    )
}

fn title() -> Value {
    object(
        json!({
            "text": words("\\n starts a new line; long lines are broken and sized to fit"),
            "second_line": words("Smaller, under it: a subtitle, or the role under a name"),
            "style": one_of(&STYLE_NAMES, "title: large and centred; heading: smaller; lower_third: name and role on a plate; note: a short line at the foot"),
            "position": one_of(&PLACES, "By default where the style goes"),
            "at": number("When it appears, in seconds"),
            "on_shot": json!({"type": "integer", "minimum": 1, "description": ON_SHOT}),
            "seconds": number("3.5 by default"),
            "fade": number("Seconds it takes to come and go; 0.4 by default"),
            "color": words("\"#ffffff\" by default"),
            "plate": words("Colour of a plate behind the text"),
            "plain": yes("No plate and no shadow"),
            "size": number("Times the style's size"),
            "font": words("A font's name; fonts.list lists them"),
        }),
        &["text"],
    )
}

fn sound() -> Value {
    object(
        json!({
            "item": item(),
            "role": one_of(&ROLE_NAMES, "music by default. Sets its usual level and fades"),
            "at": number("When it starts, in seconds; 0 by default"),
            "on_shot": json!({"type": "integer", "minimum": 1, "description": ON_SHOT}),
            "in": number("Where it starts in the recording"),
            "seconds": number("By default to the end of the picture, or of the recording"),
            "volume_db": number("Music -12, voice 0, effect -6, ambience -18 by default"),
            "fade_in": number("Seconds"),
            "fade_out": number("Seconds"),
            "duck": yes("Music and ambience: lower it by itself while there is speech or the shots' own sound"),
        }),
        &["item"],
    )
}

fn caption() -> Value {
    object(
        json!({
            "text": json!({"type": "string"}),
            "at": number("Seconds"),
            "on_shot": json!({"type": "integer", "minimum": 1, "description": ON_SHOT}),
            "seconds": number("3 by default"),
        }),
        &["text"],
    )
}

fn view(of: Value) -> Value {
    let mut all = json!({
        "at": number("One frame, at this second"),
        "from": number("Start of the stretch to see, in seconds"),
        "to": number("Its end"),
        "frames": json!({"type": "integer", "minimum": 1, "maximum": MOST_FRAMES, "description": "How many, evenly spread"}),
    });
    if let (Some(a), Value::Object(more)) = (all.as_object_mut(), of) {
        a.extend(more);
    }
    object(all, &[])
}

/// The tools that are Toma's own; the command registry's come after them.
pub fn own() -> Vec<ToolSpec> {
    let formats: Vec<&str> = FORMATS.iter().map(|(f, ..)| *f).collect();
    vec![
        tool(
            "read_media",
            "List the project's footage, stills, sound and sequences: number, name, length, size, frame rate and whether it has sound.",
            object(json!({"query": words("Only names that contain this")}), &[]),
            true,
            false,
        ),
        tool(
            "view_media",
            "Look at footage before cutting it. With `item`, frames of it spread over its length (or over `from` to `to`, to find the exact moment); with `items`, one frame of each. The answer says which second each frame is.",
            view(json!({"item": item(), "items": many(MOST_FRAMES, item())})),
            true,
            true,
        ),
        tool(
            "read_sequence",
            "Read the open sequence: its format and length, and the clips of each track with their numbers, times, source, speed, effects, transitions and texts, and the captions.",
            object(json!({"from": number("Only what lies after this second"), "to": number("Only what lies before it")}), &[]),
            true,
            false,
        ),
        tool(
            "view_sequence",
            "Look at the open sequence as it plays: one frame with `at`, one of each shot with `each_shot`, or frames spread over it. Use it after every change to the picture, and with `at` where there is a title.",
            view(json!({"each_shot": yes("The middle of each shot")})),
            true,
            true,
        ),
        tool(
            "review_sequence",
            "Check the open sequence for what a careful editor would fix: missing files, stretches without picture, flash frames, shots that do not fill the frame, titles too short to read or at the edge, sounds that stop dead, and music over speech.",
            object(json!({}), &[]),
            true,
            false,
        ),
        tool(
            "start_sequence",
            "Make a new, empty sequence and open it. The others stay in the project. Choose the format it will be watched in.",
            object(
                json!({
                    "name": words("In the person's language: \"Viaje a Lisboa\""),
                    "format": one_of(&formats, "16:9 for screens (default), 9:16 for phones, 1:1 and 4:5 for feeds, 21:9 for a cinema look"),
                    "fps": number("25 by default; the footage's own rate when it is all the same"),
                    "uhd": yes("Twice the pixels each way: 3840 x 2160 for 16:9"),
                }),
                &["name"],
            ),
            false,
            false,
        ),
        tool(
            "build_cut",
            "Lay down shots in order on the open sequence, with titles, sounds, captions and fades, as one undo step: if one part is wrong nothing changes and you are told which. Shots go one after another from the end of the track, so a whole video is one call; call it again to add to it. Answers with the clip numbers and times.",
            object(
                json!({
                    "shots": many(MOST_SHOTS, shot()),
                    "titles": many(MOST_TEXTS, title()),
                    "sounds": many(MOST_TEXTS, sound()),
                    "captions": many(MOST_TEXTS, caption()),
                    "fade_in": number("Seconds the first shot takes to come from black"),
                    "fade_out": number("Seconds the last shot takes to go to black; give it with the last shots"),
                }),
                &[],
            ),
            false,
            false,
        ),
    ]
}

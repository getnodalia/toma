//! Color workspace ▸ Looks: the built-in looks as thumbnails of the clip being graded; a click
//! applies one (`lumetri.setLook`). Automation ids: `looks.none`, `looks.<reference>`.

use std::rc::Rc;

use egui::{Color32, Rect, vec2};
use nodui_kit_core::access::Role;
use nodui_kit_core::geometry::Point;
use nodui_kit_core::reactive::{Memo, Signal};
use nodui_kit_core::scene::{Bitmap, Stroke, TextStyle};
use nodui_kit_core::view::{self, Align, FrameStyle, PressState, Scroll, Tiles, View};
use nodui_kit_egui::Host;
use serde_json::json;
use toma_project::{ClipId, ParamValue};

use super::lumetri::{grade_of, selected};
use crate::TomaApp;
use crate::frames::{FrameKey, Rgba, Target};
use crate::own::{color, scroll_bar};
use crate::theme::Tokens;

const TILES: Tiles = Tiles { narrowest: 120.0, gap: 10.0, most: 4 };
const ROUND: f32 = 10.0;

type Picture = Signal<Option<Rc<Bitmap>>>;

/// The panel, kept between passes.
#[derive(Default)]
pub(crate) struct Looks(Option<Panel>);

struct Panel {
    host: Host,
    /// What it is made from; another theme or language makes another one.
    made_of: (Vec<String>, Tokens),
    chosen: Signal<usize>,
    cards: Vec<Card>,
    clip: ClipId,
}

struct Card {
    picture: Picture,
    /// The frame its picture is made from.
    frame: Option<FrameKey>,
}

impl Panel {
    fn new(names: Vec<String>, t: Tokens, clip: ClipId) -> Self {
        let chosen = Signal::new(usize::MAX);
        let cards: Vec<Card> = names.iter().map(|_| Card { picture: Signal::new(None), frame: None }).collect();
        let faces = names
            .iter()
            .zip(&cards)
            .enumerate()
            .map(|(i, (name, card))| view::radio(name.as_str(), i, chosen.clone(), |state, on| face(name, card.picture.clone(), state, on, t)));
        let scroll = Scroll::default();
        let content = view::scroll(scroll.clone(), view::tiles(TILES, faces));
        let host = Host::new(view::leave_keyboard(view::row([content.flex(1.0), scroll_bar(scroll, &t)])));
        Self { host, made_of: (names, t), chosen, cards, clip }
    }
}

/// A look: its picture over its name.
fn face(name: &str, picture: Picture, state: PressState, on: Memo<bool>, t: Tokens) -> View {
    let shown = name.to_string();
    let ink = {
        let on = on.clone();
        move || color(if on.get() { t.text } else { t.text_dim })
    };
    let ring = move || {
        let line = if on.get() {
            t.accent
        } else if state.focused.get() {
            t.text
        } else if state.hovered.get() {
            Color32::from_white_alpha(70)
        } else {
            Color32::TRANSPARENT
        };
        FrameStyle { stroke: Stroke { width: 2.0, color: color(line) }, radius: ROUND, ..FrameStyle::default() }
    };
    let picture = view::dynamic(move || picture.get().map_or_else(view::empty, |bitmap| view::image(&shown, bitmap, ROUND)));
    let field = FrameStyle { fill: color(t.field_bg), radius: ROUND, ..FrameStyle::default() };
    let picture = view::stack(Align::Stretch, [view::frame(Point::ZERO, field, view::empty()), picture, view::frame(Point::ZERO, ring, view::empty())]);
    let name = view::styled_text(name, TextStyle::new(11.5).one_line(), ink).flex(1.0);
    let name = view::sized(None, Some(20.0), view::row_with(0.0, Align::Center, [name]));
    view::column_with(
        0.0,
        Align::Stretch,
        [view::proportion(16.0 / 9.0, picture), view::sized(None, Some(2.0), view::empty()), view::frame(Point::new(2.0, 0.0), FrameStyle::default(), name)],
    )
}

/// `img` graded with `lut`.
fn graded(img: &Rgba, lut: Option<&toma_color::lut::Lut>) -> Bitmap {
    let mut pixels = img.px.clone();
    for p in pixels.chunks_exact_mut(4) {
        if let (Some(lut), [r, g, b, _]) = (lut, p) {
            let out = lut.apply([f32::from(*r) / 255.0, f32::from(*g) / 255.0, f32::from(*b) / 255.0]);
            let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
            [*r, *g, *b] = [byte(out[0]), byte(out[1]), byte(out[2])];
        }
    }
    Bitmap { width: img.w as u32, height: img.h as u32, pixels }
}

pub fn show(app: &mut TomaApp, ui: &mut egui::Ui, rect: Rect) {
    let t = app.tokens;
    let Some((clip, it)) = selected(app) else {
        crate::dock::placeholder(ui, rect, &t, tl!("(no clip selected)"));
        return;
    };
    let current = grade_of(&it)
        .and_then(|(e, _)| match e.param("look_lut").map(|p| &p.value) {
            Some(ParamValue::Text(s)) => Some(s.clone()),
            _ => None,
        })
        .unwrap_or_default();
    // the clip's own picture, before any grade
    let at = it.source_time_at(app.session.playhead().clamp(it.start, it.end() - toma_time::Tick(1)));
    let key = FrameKey { target: Target::Item(it.item), frame: at.0, size: 240, revision: app.session.revision, draft: false };
    let project = app.session.project.clone();
    app.frames.request(key, at, 0.25, &project, 0);
    let img = app.frames.get(&key);

    let mut looks: Vec<(String, String)> = vec![(String::new(), tl!("Original").into())];
    looks.extend(toma_render::luts::builtins().iter().filter(|b| b.id.starts_with("look-")).map(|b| (format!("builtin:{}", b.id), b.label.clone())));

    let names: Vec<String> = looks.iter().map(|(_, label)| crate::i18n::t(label).to_string()).collect();
    let now = looks.iter().position(|(spec, _)| *spec == current).unwrap_or(usize::MAX);

    let mut kept = std::mem::take(&mut app.looks);
    let panel = match &mut kept.0 {
        Some(panel) if panel.made_of.0 == names && panel.made_of.1 == t => panel,
        slot => slot.insert(Panel::new(names, t, clip)),
    };
    if panel.clip != clip {
        // never the picture of another clip
        panel.clip = clip;
        for card in &mut panel.cards {
            card.frame = None;
            card.picture.set(None);
        }
    }
    panel.chosen.set(now);
    let body = Rect::from_min_max(rect.min + vec2(16.0, 8.0), rect.max - vec2(16.0, 0.0));
    let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(body).id_salt("color-looks"));
    inside.set_clip_rect(body.intersect(ui.clip_rect()));
    panel.host.show_as(&mut inside, egui::Id::unique("color-looks"), body.size());

    let nodes = panel.host.core().semantics();
    let places = nodes.iter().filter(|n| n.semantics.role == Role::RadioButton).map(|n| n.bounds);
    for (((spec, label), card), b) in looks.iter().zip(&mut panel.cards).zip(places) {
        let r = Rect::from_min_max(egui::pos2(b.min.x, b.min.y), egui::pos2(b.max.x, b.max.y)).translate(body.min.to_vec2()).intersect(body);
        if !r.is_positive() {
            continue;
        }
        let id = if spec.is_empty() { "looks.none".to_string() } else { format!("looks.{spec}") };
        app.auto.add(&id, r, label);
        if let Some(img) = &img
            && card.frame != Some(key)
        {
            let lut = toma_render::luts::resolve(Some(&project), spec);
            card.picture.set(Some(Rc::new(graded(img, lut.as_deref()))));
            card.frame = Some(key);
        }
    }
    let chosen = panel.chosen.get();
    app.looks = kept;
    if chosen != now
        && let Some((spec, _)) = looks.get(chosen)
        && let Err(e) = app.session.execute("lumetri.setLook", json!({"clip": clip.0, "lut": spec}))
    {
        app.ui.status = e.to_string();
    }
}

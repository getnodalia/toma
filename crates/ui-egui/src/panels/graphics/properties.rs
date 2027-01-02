use super::{
    Align2, ClipId, Color32, EffectInstance, HotNumberOptions, Icon, ParamValue, Rect, Sense, Stroke, TextPropsDialog, Tick, Tokens, TomaApp, TrackItem, Value,
    graphic, icons, is_graphic_clip, json, layer_display_name, layer_indices, pos2, selected_graphic, vec2,
};
use crate::own::Controls as _;
use crate::own::Drawn as _;
use crate::own::{Spot, Swatch};
use toma_project::graphic_design::{CharStyle, char_style_at, range_styles};

// ---------------------------------------------------------------------------------------------
// Properties / Essential Graphics
// ---------------------------------------------------------------------------------------------

const ROW: f32 = 28.0;
/// The room at the right of a row, and that of the names beside a list.
const ROW_END: f32 = 6.0;
const NAMES: f32 = 130.0;

fn pv(e: &EffectInstance, id: &str, mt: Tick) -> ParamValue {
    e.params.get(id).map(|p| p.value_at(mt)).or_else(|| e.def().and_then(|d| d.param(id)).map(|d| d.default.clone())).unwrap_or(ParamValue::Float(0.0))
}

/// `#rrggbb`, or `#rrggbbaa` when `with_alpha` and the colour is not fully opaque.
fn color_hex([r, g, b, a]: [u8; 4], with_alpha: bool) -> String {
    if with_alpha && a != 255 { format!("#{r:02x}{g:02x}{b:02x}{a:02x}") } else { format!("#{r:02x}{g:02x}{b:02x}") }
}

fn color32(c: [f32; 4]) -> Color32 {
    let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    Color32::from_rgba_unmultiplied(q(c[0]), q(c[1]), q(c[2]), q(c[3]))
}

/// The formatting knobs of an inline graphics number field.
struct NumberField<'a> {
    id: &'a str,
    speed: f64,
    range: (f64, f64),
    decimals: usize,
    unit: &'a str,
}

struct Ctx<'a> {
    clip: ClipId,
    layer: usize,
    /// The layer's index in the clip's effect list (what `effects.toggleAnimation` addresses).
    eidx: usize,
    e: &'a EffectInstance,
    mt: Tick,
    t: Tokens,
    actions: Vec<(String, Value)>,
    autos: Vec<(String, Rect, String)>,
    /// Characters selected with the Type tool in this layer: character properties apply to them.
    range: Option<(usize, usize)>,
}

/// Character properties a Type-tool selection can carry, with their `graphics.setCharStyle` names.
fn char_style_key(id: &str) -> Option<&'static str> {
    Some(match id {
        "font" => "font",
        "font_style" => "fontStyle",
        "size" => "size",
        "fill_color" => "color",
        "stroke_color" => "strokeColor",
        "stroke2_color" => "stroke2Color",
        "stroke" => "stroke",
        "stroke_width" => "strokeWidth",
        "stroke_type" => "strokeType",
        "stroke2" => "stroke2",
        "stroke2_width" => "stroke2Width",
        "stroke2_type" => "stroke2Type",
        "faux_bold" => "bold",
        "faux_italic" => "italic",
        "underline" => "underline",
        "strikethrough" => "strikethrough",
        "tracking" => "tracking",
        "baseline_shift" => "baselineShift",
        "caps" => "caps",
        _ => return None,
    })
}

impl Ctx<'_> {
    /// What a control shows for `id`: with a Type-tool selection, a character property reads the
    /// selected characters' own style (what [`Ctx::set`] writes there), so the Fill colour and the
    /// other character controls follow an edit made with text selected (#1996); otherwise, and for
    /// characters without an override, the layer's value. The style is read at the start of the
    /// selection, so a selection with mixed styles shows its first character's.
    fn value(&self, id: &str) -> ParamValue {
        let layer = pv(self.e, id, self.mt);
        let Some((a, _)) = self.range else { return layer };
        let Some(runs) = self.e.layer.as_ref().map(|x| x.runs.as_slice()) else { return layer };
        let s = char_style_at(runs, a);
        let own = match id {
            "font" => s.font.map(ParamValue::Text),
            "font_style" => s.font_style.map(ParamValue::Text),
            "size" => s.size.map(|v| ParamValue::Float(v as f64)),
            "fill_color" => s.fill.map(ParamValue::Color),
            "stroke_color" => s.stroke_color.map(ParamValue::Color),
            "stroke2_color" => s.stroke2_color.map(ParamValue::Color),
            "stroke" => s.stroke.map(ParamValue::Bool),
            "stroke_width" => s.stroke_width.map(|v| ParamValue::Float(v as f64)),
            "stroke_type" => s.stroke_type.map(ParamValue::Choice),
            "stroke2" => s.stroke2.map(ParamValue::Bool),
            "stroke2_width" => s.stroke2_width.map(|v| ParamValue::Float(v as f64)),
            "stroke2_type" => s.stroke2_type.map(ParamValue::Choice),
            "faux_bold" => s.faux_bold.map(ParamValue::Bool),
            "faux_italic" => s.faux_italic.map(ParamValue::Bool),
            "underline" => s.underline.map(ParamValue::Bool),
            "strikethrough" => s.strikethrough.map(ParamValue::Bool),
            "tracking" => s.tracking.map(|v| ParamValue::Float(v as f64)),
            "baseline_shift" => s.baseline_shift.map(|v| ParamValue::Float(v as f64)),
            "caps" => s.caps.map(ParamValue::Choice),
            _ => None,
        };
        own.unwrap_or(layer)
    }
    /// The character overrides of each character of the Type-tool selection (empty without one).
    fn selected(&self) -> Vec<CharStyle> {
        let (Some((a, b)), Some(x)) = (self.range, self.e.layer.as_ref()) else { return Vec::new() };
        range_styles(&x.runs, graphic::text_chars(self.e, self.mt), a, b)
    }
    /// Whether the Style row's button for the boolean property `id` (bold, italic, underline,
    /// strikethrough) is on. With a Type-tool selection it is on only when every selected
    /// character has the style (its own override, else the layer's value), so a click on a mixed
    /// selection styles all of it instead of unstyling the characters that had it.
    fn flag(&self, id: &str) -> bool {
        let chars = self.selected();
        if chars.is_empty() {
            return self.value(id).as_bool().unwrap_or(false);
        }
        let layer = pv(self.e, id, self.mt).as_bool().unwrap_or(false);
        chars.iter().all(|c| {
            match id {
                "faux_bold" => c.faux_bold,
                "faux_italic" => c.faux_italic,
                "underline" => c.underline,
                "strikethrough" => c.strikethrough,
                _ => None,
            }
            .unwrap_or(layer)
        })
    }
    /// The caps the All Caps / Small Caps buttons show: 0 none, 1 all caps, 2 small caps. With a
    /// Type-tool selection the mode all selected characters share, 0 when they mix modes.
    fn caps(&self) -> u32 {
        let choice = |v: ParamValue| match v {
            ParamValue::Choice(c) => c,
            _ => 0,
        };
        let chars = self.selected();
        if chars.is_empty() {
            return choice(self.value("caps"));
        }
        let layer = choice(pv(self.e, "caps", self.mt));
        let mut caps = chars.iter().map(|c| c.caps.unwrap_or(layer));
        let first = caps.next().unwrap_or(layer);
        if caps.all(|c| c == first) { first } else { 0 }
    }
    fn set(&mut self, id: &str, v: Value) {
        if let (Some((a, b)), Some(k)) = (self.range, char_style_key(id)) {
            self.actions.push(("graphics.setCharStyle".into(), json!({"clip": self.clip.0, "layer": self.layer, "start": a, "end": b, "style": {k: v}})));
            return;
        }
        self.actions.push(("graphics.set".into(), json!({"clip": self.clip.0, "layer": self.layer, "props": {id: v}})));
    }
    fn auto(&mut self, id: &str, r: Rect, label: &str) {
        self.autos.push((format!("graphics.prop.{id}"), r, label.to_string()));
    }
    /// A row with its name at the left and what `add` shows at the right edge of the panel, as wide as it
    /// was in the pass before.
    fn row<R>(&mut self, ui: &mut egui::Ui, label: &str, add: impl FnOnce(&mut Self, &mut egui::Ui) -> R) -> (Rect, R) {
        let (r, place) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
        let key = place.id.with("wide");
        let wide = ui.data(|d| d.get_temp::<f32>(key)).unwrap_or(0.0);
        let mut vui = self.values(ui, r, r.max.x - ROW_END - wide, label);
        let out = add(self, &mut vui);
        let now = vui.min_rect().width();
        if (now - wide).abs() > 0.1 {
            ui.data_mut(|d| d.insert_temp(key, now));
            ui.ctx().request_discard("a value of the graphics panel is as wide as another");
        }
        (r, out)
    }
    /// A row whose value takes all the room beside the names, such as a list.
    fn wide_row(&self, ui: &mut egui::Ui, label: &str) -> egui::Ui {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
        self.values(ui, r, r.min.x + NAMES, label)
    }
    /// The name of a row, cut before `from`, and where its values go.
    fn values(&self, ui: &mut egui::Ui, r: Rect, from: f32, label: &str) -> egui::Ui {
        let at = r.min.x + 18.0;
        let name = crate::panels::project_views::elided_name(ui, label, Tokens::ui(12.0), self.t.text_dim, from - at - 8.0);
        ui.painter().galley(pos2(at, r.center().y - name.size().y / 2.0), name, self.t.text_dim);
        let place = Rect::from_min_max(pos2(from, r.min.y + 3.0), pos2(r.max.x - ROW_END, r.max.y - 3.0));
        ui.new_child(egui::UiBuilder::new().max_rect(place).layout(egui::Layout::left_to_right(egui::Align::Center)))
    }
    /// The stopwatch in front of an animatable property's label (#2358): turns keyframing on or
    /// off at the playhead, like the one in Effect Controls. While a property animates, changing
    /// it here adds or updates a keyframe at the playhead instead of changing it everywhere. A
    /// Type-tool selection edits the selected characters, which have no keyframes: no stopwatch.
    fn stopwatch(&mut self, ui: &mut egui::Ui, row: Rect, id: &str) {
        let animatable = self.e.def().and_then(|d| d.param(id)).is_some_and(|d| d.animatable);
        if !animatable || (self.range.is_some() && char_style_key(id).is_some()) {
            return;
        }
        let animated = self.e.params.get(id).is_some_and(|p| p.is_animated());
        let sw = Rect::from_center_size(pos2(row.min.x + 8.0, row.center().y), vec2(12.0, 12.0));
        let watch = Spot::new(sw.expand(2.0), egui::Id::unique(("gfxsw", self.clip.0, self.layer, id)), tl!("Toggle animation")).on(animated);
        let resp = watch.icon(ui, Icon::Stopwatch, 12.0, if animated { [self.t.accent; 2] } else { [self.t.text_faint, self.t.text] });
        self.autos.push((format!("graphics.prop.{id}.stopwatch"), sw, "Toggle animation".to_string()));
        if resp.clicked() {
            self.actions.push(("effects.toggleAnimation".into(), json!({"clip": self.clip.0, "effect": self.eidx, "param": id})));
        }
    }
    /// Draw a labeled hot number for this clip/layer/`id`, register it for automation and emit the changed value through `Ctx::set`; `range` bounds typed and
    /// dragged input.
    fn number(&mut self, ui: &mut egui::Ui, label: &str, field: NumberField<'_>) {
        let NumberField { id, speed, range, decimals: dec, unit } = field;
        let v = self.value(id).as_f64().unwrap_or(0.0);
        let t = self.t;
        let options = HotNumberOptions::new(speed, range, dec, unit, &t);
        let key = egui::Id::unique(("gfxp", self.clip.0, self.layer, id));
        let (r, (resp, nv)) = self.row(ui, label, |_, vui| crate::widgets::hot_number(vui, label, key, v, options));
        self.auto(id, resp.rect, label);
        self.stopwatch(ui, r, id);
        if let Some(nv) = nv {
            self.set(id, json!(nv));
        }
    }
    /// Draw X and Y hot numbers for this clip/layer/`id` with independent ids and ±100,000 bounds, register both and emit both components when either changes.
    fn point(&mut self, ui: &mut egui::Ui, label: &str, id: &str) {
        let v = pv(self.e, id, self.mt).as_vec2().unwrap_or_default();
        let (r, ((rx, nx), (ry, ny))) = self.row(ui, label, |cx, vui| {
            let axis = |vui: &mut egui::Ui, name: &str, value: f64, key: &str| {
                let options = HotNumberOptions::new(1.0, (-100_000.0, 100_000.0), 1, name, &cx.t);
                crate::widgets::hot_number(vui, &format!("{label}{name}"), egui::Id::unique(("gfxp", cx.clip.0, cx.layer, id, key)), value, options)
            };
            let x = axis(vui, " X", v.x, "x");
            vui.add_space(10.0);
            (x, axis(vui, " Y", v.y, "y"))
        });
        self.stopwatch(ui, r, id);
        self.auto(&format!("{id}.x"), rx.rect, label);
        self.auto(&format!("{id}.y"), ry.rect, label);
        if nx.is_some() || ny.is_some() {
            self.set(id, json!([nx.unwrap_or(v.x), ny.unwrap_or(v.y)]));
        }
    }
    /// A row that is only on or off.
    fn flag_row(&mut self, ui: &mut egui::Ui, id: &str, label: &str) {
        self.row(ui, label, |cx, vui| cx.check(vui, id, label));
    }
    /// A check box called `label`, which the row says.
    fn check(&mut self, vui: &mut egui::Ui, id: &str, label: &str) -> bool {
        let mut b = self.value(id).as_bool().unwrap_or(false);
        let r = crate::widgets::accessible_name(vui.check(&mut b, ""), label);
        self.auto(id, r.rect, label);
        if r.changed() {
            self.set(id, json!(b));
        }
        b
    }
    /// A row that is on or off and has a color. Whether it is on.
    fn switched_color(&mut self, ui: &mut egui::Ui, id: &str, color: &str, label: &str) -> bool {
        let (_, on) = self.row(ui, label, |cx, vui| {
            let on = cx.check(vui, id, label);
            cx.color(vui, color);
            on
        });
        on
    }
    fn color(&mut self, vui: &mut egui::Ui, id: &str) {
        let c = self.value(id).as_color().unwrap_or([1.0; 4]);
        let mut c32 = color32(c);
        // gradient stops carry opacity (#3094); the other colours stay opaque (the layer has its own opacity)
        let opacity = id.starts_with("gradient_");
        let salt = ("gfxp", self.clip.0, self.layer, id);
        let r = Swatch::new(salt, tl!("Color")).opacity(opacity).show(vui, &mut c32).response;
        self.auto(id, r.rect, id);
        if r.changed() {
            self.set(id, json!(color_hex(c32.to_srgba_unmultiplied(), opacity)));
        }
    }
    /// Draw a row with a combo box for a choice parameter, register it for automation and emit the selected
    /// index through `Ctx::set` when it changes. An out-of-range current value displays as an
    /// empty selection.
    fn choice(&mut self, ui: &mut egui::Ui, id: &str, label: &str, opts: &[&str]) {
        let mut vui = self.wide_row(ui, label);
        let cur = match self.value(id) {
            ParamValue::Choice(c) => c as usize,
            _ => 0,
        };
        let mut sel = cur;
        let r = crate::own::Combo::new(("gfxc", self.clip.0, self.layer, id))
            .selected_text(opts.get(cur).map_or("", |o| crate::i18n::t(o)))
            .width(vui.available_width())
            .truncate()
            .show_ui(&mut vui, |ui| {
                for (i, o) in opts.iter().enumerate() {
                    ui.choose(&mut sel, i, crate::i18n::t(o));
                }
            });
        let response = crate::widgets::accessible_name(r.response, label);
        self.auto(id, response.rect, id);
        if sel != cur {
            self.set(id, json!(sel));
        }
    }
}

fn section(ui: &mut egui::Ui, app: &mut TomaApp, name: &str, t: &Tokens) -> bool {
    section_header(ui, app, name, t).0
}

/// A collapsible section's header row: whether the section is open, and the row.
fn section_header(ui: &mut egui::Ui, app: &mut TomaApp, name: &str, t: &Tokens) -> (bool, Rect) {
    ui.add_space(4.0);
    let key = format!("gfx:{name}");
    let open = !app.ui.collapsed_fx.contains(&key);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
    let resp = Spot::new(r, egui::Id::unique(&key), crate::i18n::t(name)).quiet().on(open).show(ui);
    ui.painter().line_segment([r.left_top(), r.right_top()], Stroke::new(1.0, t.separator));
    icons::paint(
        ui.painter(),
        Rect::from_center_size(pos2(r.min.x + 6.0, r.center().y), vec2(10.0, 10.0)),
        if open { Icon::ChevronDown } else { Icon::ChevronRight },
        t.text_dim,
    );
    ui.painter().text(pos2(r.min.x + 18.0, r.center().y), Align2::LEFT_CENTER, crate::i18n::t(name), Tokens::semibold(13.0), t.text);
    app.auto.add(&format!("graphics.section.{}", name.replace(' ', "")), r, name);
    if resp.clicked() {
        if open {
            app.ui.collapsed_fx.push(key);
        } else {
            app.ui.collapsed_fx.retain(|k| *k != key);
        }
    }
    (open, r)
}

/// A button of the panel with `tip` for a name; the ground of the ones that are on is a shade brighter.
fn tool<'a>(ui: &mut egui::Ui, width: f32, tip: &'a str, on: Option<bool>, t: &Tokens) -> Spot<'a> {
    let (r, place) = ui.allocate_exact_size(vec2(width, 22.0), Sense::hover());
    let mut spot = Spot::new(r, place.id.with("tool"), tip);
    if let Some(on) = on {
        spot = spot.on(on);
    }
    spot.lit(t)
}

pub(crate) fn icon_button(ui: &mut egui::Ui, icon: &str, tip: &str, on: Option<bool>, t: &Tokens) -> egui::Response {
    let ink = if on == Some(true) { t.text } else { t.text_dim };
    tool(ui, 24.0, tip, on, t).named_icon(ui, icon, 16.0, [ink, t.text])
}

/// The stroke some letter buttons draw over their letter: slanted for Faux Italic, through it for
/// Strikethrough.
fn letter_button_mark(ui: &egui::Ui, id: &str, r: &egui::Response, on: bool, t: &Tokens) {
    let c = r.rect.center();
    match id {
        "faux_italic" => {
            ui.painter().line_segment([c + vec2(-5.0, 6.0), c + vec2(5.0, -6.0)], Stroke::new(0.8, t.text_faint));
        }
        "strikethrough" => {
            let col = if on || r.hovered() { t.text } else { t.text_dim };
            ui.painter().line_segment([c + vec2(-6.0, 0.5), c + vec2(6.0, 0.5)], Stroke::new(1.0, col));
        }
        _ => {}
    }
}

fn letter_button(ui: &mut egui::Ui, text: &str, tip: &str, on: bool, t: &Tokens, font: egui::FontId) -> egui::Response {
    let ink = if on { t.text } else { t.text_dim };
    tool(ui, 26.0, tip, Some(on), t).text(ui, text, font, [ink, t.text])
}

/// The graphic editor (Properties panel / Essential Graphics ▸ Edit).
/// The Layers section of the Essential Graphics panel: new-layer buttons, arrange and delete,
/// and the front-first list of the clip's layers.
#[allow(clippy::too_many_arguments)]
fn layers_section(
    app: &mut TomaApp,
    ui: &mut egui::Ui,
    clip: ClipId,
    it: &TrackItem,
    sel: Option<usize>,
    autos: &mut Vec<(String, Rect, String)>,
    actions: &mut Vec<(String, Value)>,
) {
    let t = app.tokens;
    let idx = layer_indices(&it.effects);
    // ---- layers (front first)
    if section(ui, app, "Layers", &t) {
        ui.horizontal(|ui| {
            ui.add_space(14.0);
            for (icon, key, tip, cmd, p) in [
                ("text", "NewTextLayer", tl!("New Text Layer"), "graphics.newText", json!({"clip": clip.0, "text": tl!("New Text")})),
                ("rectangle", "NewRectangle", tl!("New Rectangle"), "graphics.newShape", json!({"clip": clip.0, "shape": "rectangle"})),
                ("ellipse", "NewEllipse", tl!("New Ellipse"), "graphics.newShape", json!({"clip": clip.0, "shape": "ellipse", "size": [200, 200]})),
            ] {
                let r = icon_button(ui, icon, tip, None, &t);
                autos.push((format!("graphics.{key}"), r.rect, tip.into()));
                if r.clicked() {
                    actions.push((cmd.into(), p));
                }
            }
            ui.add_space(8.0);
            if let Some(l) = sel {
                for (icon, tip, to) in [("bring-forward", tl!("Bring Forward"), "forward"), ("send-backward", tl!("Send Backward"), "backward")] {
                    let r = icon_button(ui, icon, tip, None, &t);
                    autos.push((format!("graphics.arrange.{to}"), r.rect, tip.into()));
                    if r.clicked() {
                        actions.push(("graphics.arrangeLayer".into(), json!({"clip": clip.0, "layer": l, "to": to})));
                    }
                }
                let r = icon_button(ui, "delete", tl!("Delete Layer"), None, &t);
                autos.push(("graphics.deleteLayer".into(), r.rect, "Delete Layer".into()));
                if r.clicked() {
                    actions.push(("graphics.deleteLayer".into(), json!({"clip": clip.0, "layer": l})));
                }
            }
        });
        for (li, &ei) in idx.iter().enumerate().rev() {
            let e = &it.effects[ei];
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
            let on = sel == Some(li);
            let name = layer_display_name(e, li);
            let ground = if on { [t.row_selected; 3] } else { [Color32::TRANSPARENT, t.hover, t.hover] };
            let resp = Spot::new(r, egui::Id::unique(("gfx-layer", clip.0, li)), &name).quiet().on(on).ground(ground, t.radius_sm).show(ui);
            let kind = if e.effect == graphic::TEXT_LAYER { Icon::Type } else { Icon::Rectangle };
            icons::paint(ui.painter(), Rect::from_center_size(pos2(r.min.x + 22.0, r.center().y), vec2(14.0, 14.0)), kind, t.text_dim);
            let shown = crate::panels::project_views::elided_name(ui, &name, Tokens::ui(12.0), t.text, (r.width() - 66.0).max(0.0));
            ui.painter().galley(pos2(r.min.x + 38.0, r.center().y - shown.size().y / 2.0), shown, t.text);
            // visibility
            let er = Rect::from_center_size(pos2(r.max.x - 14.0, r.center().y), vec2(16.0, 16.0));
            let eye = Spot::new(er, egui::Id::unique(("gfx-eye", clip.0, li)), tl!("Show Layer")).quiet().on(e.enabled);
            let eresp = eye.icon(ui, if e.enabled { Icon::Eye } else { Icon::EyeOff }, 12.0, [t.text_dim, t.text]);
            autos.push((format!("graphics.layers.{li}.visible"), er, "Toggle visibility".into()));
            autos.push((format!("graphics.layers.{li}"), r, name));
            if eresp.clicked() {
                actions.push(("graphics.set".into(), json!({"clip": clip.0, "layer": li, "props": {"enabled": !e.enabled}})));
            } else if resp.clicked() {
                actions.push(("graphics.selectLayer".into(), json!({"clip": clip.0, "layers": [li]})));
            }
        }
    }
}

/// The Text section header and its wrench: opens the Text Properties dialog and reports
/// whether the section itself is open.
#[allow(clippy::too_many_arguments)]
fn text_section_header(
    ui: &mut egui::Ui,
    app: &mut TomaApp,
    clip: ClipId,
    l: usize,
    e: &EffectInstance,
    mt: Tick,
    autos: &mut Vec<(String, Rect, String)>,
) -> bool {
    let t = app.tokens;
    let (open, head) = section_header(ui, app, "Text", &t);
    // Text Properties: the layer type (point / paragraph) and text styling
    let wr = Rect::from_center_size(pos2(head.max.x - 16.0, head.center().y), vec2(22.0, 22.0));
    let wrench = Spot::new(wr, egui::Id::unique(("gfx-text-props", clip.0, l)), tl!("Text Properties"));
    let wresp = wrench.icon(ui, Icon::Wrench, 14.0, [t.text_dim, t.text]);
    autos.push(("graphics.textProperties".into(), wr, "Text Properties".into()));
    if wresp.clicked() {
        let flag = |id: &str| pv(e, id, mt).as_bool().unwrap_or(false);
        let ligatures = flag("ligatures");
        app.ui.text_props_dialog = Some(TextPropsDialog {
            clip: clip.0,
            layer: l,
            paragraph: pv(e, "box_width", mt).as_f64().unwrap_or(0.0) > 0.0 && !flag("vertical"),
            vertical: flag("vertical"),
            ligatures,
            ligatures_was: ligatures,
        });
    }
    open
}

/// The clips a layer property change in the editor goes to (#4625): `clip`, the one it shows,
/// then each other selected graphic clip whose layer `l` is the same kind of layer (text or
/// shape), outside locked tracks. With several text clips selected, a Font or Font Size change
/// sets that value on all of them.
fn property_targets(app: &TomaApp, clip: ClipId, it: &TrackItem, l: usize) -> Vec<u64> {
    let mut ids = vec![clip.0];
    let layer_kind = |it: &TrackItem| layer_indices(&it.effects).get(l).and_then(|&i| it.effects.get(i)).map(|e| e.effect.clone());
    let (Some(q), Some(kind)) = (app.session.active_sequence(), layer_kind(it)) else { return ids };
    for &c in &app.session.state.selection {
        let Some((track, other)) = q.find_item(c) else { continue };
        if !ids.contains(&c.0) && q.track(track).is_some_and(|t| !t.locked) && is_graphic_clip(app, c) && layer_kind(other).as_ref() == Some(&kind) {
            ids.push(c.0);
        }
    }
    ids
}

pub fn properties(app: &mut TomaApp, ui: &mut egui::Ui, rect: Rect) {
    let t = app.tokens;
    let Some((clip, it)) = selected_graphic(app) else {
        crate::dock::placeholder(ui, rect, &t, tl!("Select a graphic clip, or use the Type tool (T) on the Program monitor"));
        let br = Rect::from_center_size(rect.center() + vec2(0.0, 30.0), vec2(150.0, 26.0));
        let resp = ui.put(br, crate::own::Button::new(tl!("Create new graphic")));
        app.auto.add("graphics.createNew", br, "Create new graphic");
        if resp.clicked()
            && let Err(e) = app.session.execute("graphics.newText", json!({"text": "New Text"}))
        {
            app.ui.status = e.to_string();
        }
        return;
    };
    let ph = app.session.playhead();
    let mt = it.effect_time_at(ph.clamp(it.start, it.end() - Tick(1)));
    let idx = layer_indices(&it.effects);
    let sel = app.session.state.graphic_layers.first().copied().filter(|l| *l < idx.len());
    let group = sel.map_or_else(Vec::new, |l| property_targets(app, clip, &it, l));
    let mut actions: Vec<(String, Value)> = Vec::new();
    let mut autos: Vec<(String, Rect, String)> = Vec::new();
    let mut bui = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink2(vec2(12.0, 6.0))).id_salt("gfx-props"));
    bui.set_clip_rect(rect);
    crate::own::Area::vertical().beside().id_salt("gfx-props-scroll").auto_shrink([false, false]).show(&mut bui, |ui| {
        // header
        let (hr, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
        let lc = app.session.prefs.labels.rgb(it.label);
        ui.painter().rect_filled(Rect::from_center_size(pos2(hr.min.x + 8.0, hr.center().y), vec2(12.0, 12.0)), 2.0, Color32::from_rgb(lc[0], lc[1], lc[2]));
        ui.painter().text(pos2(hr.min.x + 22.0, hr.center().y), Align2::LEFT_CENTER, &it.name, Tokens::semibold(12.5), t.text);
        // ---- layers (front first)
        layers_section(app, ui, clip, &it, sel, &mut autos, &mut actions);
        // ---- template properties (a graphic made from a graphics template)
        if it.graphic.as_ref().is_some_and(|m| m.template.is_some()) && section(ui, app, "Template Properties", &t) {
            crate::panels::graphics_templates::template_controls(app, ui, clip, &it, mt, &mut autos, &mut actions);
        }
        let Some(l) = sel else {
            if section(ui, app, "Responsive Design - Time", &t) {
                crate::panels::graphics_templates::responsive_time(app, ui, clip, &it, &mut autos, &mut actions);
            }
            ui.add_space(12.0);
            ui.label(egui::RichText::new(tl!("Select a layer to edit its properties.")).color(t.text_faint));
            return;
        };
        let e = &it.effects[idx[l]];
        // a Type-tool selection in this layer: character properties apply to the selected characters
        let range = app.ui.gfx_edit.as_ref().filter(|ed| ed.clip == clip.0 && ed.layer == l && ed.caret != ed.anchor).and_then(|ed| {
            let text = match pv(e, "text", mt) {
                ParamValue::Text(s) => s,
                _ => return None,
            };
            let ch = |b: usize| text.get(..b.min(text.len())).map_or(0, |s| s.chars().count());
            Some((ch(ed.caret.min(ed.anchor)), ch(ed.caret.max(ed.anchor))))
        });
        let mut cx = Ctx { clip, layer: l, eidx: idx[l], e, mt, t, actions: Vec::new(), autos: Vec::new(), range };
        if section(ui, app, "Responsive Design - Position", &t) {
            crate::panels::graphics_templates::responsive_position(app, ui, clip, &it, l, &mut cx.autos, &mut cx.actions);
        }
        // ---- align and transform
        if section(ui, app, "Align and Transform", &t) {
            ui.horizontal(|ui| {
                ui.add_space(14.0);
                for (how, icon, tip) in [
                    ("left", "align-objects-left", tl!("Align Left")),
                    ("hcenter", "align-objects-center", tl!("Align Center Horizontally")),
                    ("right", "align-objects-right", tl!("Align Right")),
                    ("top", "align-objects-top", tl!("Align Top")),
                    ("vcenter", "align-objects-middle", tl!("Align Center Vertically")),
                    ("bottom", "align-objects-bottom", tl!("Align Bottom")),
                ] {
                    let r = icon_button(ui, icon, tip, None, &t);
                    cx.autos.push((format!("graphics.align.{how}"), r.rect, tip.into()));
                    if r.clicked() {
                        cx.actions.push(("graphics.align".into(), json!({"clip": clip.0, "align": how})));
                    }
                }
                ui.add_space(6.0);
                for (icon, axis, tip) in
                    [("distribute", "horizontal", tl!("Distribute Horizontally")), ("distribute-vertical", "vertical", tl!("Distribute Vertically"))]
                {
                    let r = icon_button(ui, icon, tip, None, &t);
                    cx.autos.push((format!("graphics.distribute.{axis}"), r.rect, tip.into()));
                    if r.clicked() {
                        cx.actions.push(("graphics.distribute".into(), json!({"clip": clip.0, "axis": axis, "layers": (0..idx.len()).collect::<Vec<_>>()})));
                    }
                }
            });
            cx.point(ui, tl!("Position"), "position");
            cx.point(ui, tl!("Anchor point"), "anchor");
            cx.number(ui, tl!("Scale"), NumberField { id: "scale", speed: 0.5, range: (0.0, 100_000.0), decimals: 0, unit: " %" });
            cx.number(ui, tl!("Rotation"), NumberField { id: "rotation", speed: 0.5, range: (-36_000.0, 36_000.0), decimals: 1, unit: " °" });
            cx.number(ui, tl!("Opacity"), NumberField { id: "opacity", speed: 0.5, range: (0.0, 100.0), decimals: 0, unit: " %" });
        }
        // ---- text
        let text_open = e.effect == graphic::TEXT_LAYER && text_section_header(ui, app, clip, l, e, mt, &mut cx.autos);
        if text_open {
            // source text (multi-line), committed as it is typed
            let mut s = match pv(e, "text", mt) {
                ParamValue::Text(s) => s,
                _ => String::new(),
            };
            let before = s.clone();
            ui.horizontal(|ui| {
                ui.add_space(14.0);
                let r = crate::widgets::accessible_name(
                    ui.add(crate::own::Field::lines(&mut s, 2).desired_width(ui.available_width() - 8.0).font(Tokens::ui(12.0))),
                    "Source Text",
                );
                cx.autos.push(("graphics.sourceText".into(), r.rect, "Source Text".into()));
            });
            if s != before {
                cx.actions.push(("graphics.setText".into(), json!({"clip": clip.0, "layer": l, "text": s, "merge": true})));
            }
            let family = match cx.value("font") {
                ParamValue::Text(f) => f,
                _ => String::new(),
            };
            let style = match cx.value("font_style") {
                ParamValue::Text(f) => f,
                _ => String::new(),
            };
            let fams = toma_text::picker_families();
            let mut vui = cx.wide_row(ui, tl!("Font"));
            let r = crate::own::Combo::new(("gfx-font", clip.0, l)).selected_text(&family).width(vui.available_width()).truncate().height(400.0).show_ui(
                &mut vui,
                |ui| {
                    for (f, _) in &fams {
                        if ui.choice(*f == family, f).clicked() {
                            cx.set("font", json!(f));
                        }
                    }
                },
            );
            let response = crate::widgets::accessible_name(r.response, "Font");
            cx.auto("font", response.rect, "Font");
            let styles: Vec<String> = fams.iter().find(|(f, _)| f.eq_ignore_ascii_case(&family)).map(|(_, s)| s.clone()).unwrap_or_default();
            let mut vui = cx.wide_row(ui, tl!("Font Style"));
            let r = crate::own::Combo::new(("gfx-style", clip.0, l)).selected_text(&style).width(vui.available_width()).truncate().show_ui(&mut vui, |ui| {
                for st in styles.iter().map(String::as_str).chain(["Bold", "Italic", "Bold Italic"]).filter({
                    let mut seen = Vec::new();
                    move |x: &&str| {
                        if seen.contains(x) {
                            false
                        } else {
                            seen.push(*x);
                            true
                        }
                    }
                }) {
                    if ui.choice(st == style, st).clicked() {
                        cx.set("font_style", json!(st));
                    }
                }
            });
            let response = crate::widgets::accessible_name(r.response, "Font Style");
            cx.auto("font_style", response.rect, "Font Style");
            cx.number(ui, tl!("Font Size"), NumberField { id: "size", speed: 0.5, range: (1.0, 2000.0), decimals: 0, unit: "" });
            let align = match pv(e, "align", mt) {
                ParamValue::Choice(c) => c,
                _ => 0,
            };
            cx.row(ui, tl!("Alignment"), |cx, vui| {
                for (i, (icon, tip)) in [
                    ("align-left", tl!("Left Align Text")),
                    ("align-center", tl!("Center Align Text")),
                    ("align-right", tl!("Right Align Text")),
                    ("align-justify", tl!("Justify")),
                ]
                .iter()
                .enumerate()
                {
                    let r = icon_button(vui, icon, tip, Some(align == i as u32), &t);
                    cx.auto(&format!("align.{i}"), r.rect, tip);
                    if r.clicked() {
                        cx.set("align", json!(i));
                    }
                }
            });
            cx.number(ui, tl!("Tracking"), NumberField { id: "tracking", speed: 1.0, range: (-1000.0, 10_000.0), decimals: 0, unit: "" });
            cx.number(ui, tl!("Leading"), NumberField { id: "leading", speed: 0.5, range: (-5000.0, 5000.0), decimals: 0, unit: "" });
            cx.number(ui, tl!("Baseline Shift"), NumberField { id: "baseline_shift", speed: 0.5, range: (-5000.0, 5000.0), decimals: 0, unit: "" });
            cx.flag_row(ui, "vertical", tl!("Vertical Text"));
            cx.number(ui, tl!("Text Box Width"), NumberField { id: "box_width", speed: 2.0, range: (0.0, 100_000.0), decimals: 0, unit: "" });
            cx.number(ui, tl!("Text Box Height"), NumberField { id: "box_height", speed: 2.0, range: (0.0, 100_000.0), decimals: 0, unit: "" });
            let caps = cx.caps();
            cx.row(ui, tl!("Style"), |cx, vui| {
                vui.spacing_mut().item_spacing.x = 0.0;
                for (id, label, tip, on, font) in [
                    ("faux_bold", "T", tl!("Faux Bold"), cx.flag("faux_bold"), Tokens::semibold(14.0)),
                    ("faux_italic", "T", tl!("Faux Italic"), cx.flag("faux_italic"), egui::FontId::new(14.0, egui::FontFamily::Proportional)),
                    ("all_caps", "TT", tl!("All Caps"), caps == 1, Tokens::ui(12.0)),
                    ("small_caps", "Tt", tl!("Small Caps"), caps == 2, Tokens::ui(12.0)),
                    ("underline", "U", tl!("Underline"), cx.flag("underline"), Tokens::ui(13.0)),
                    ("strikethrough", "S", tl!("Strikethrough"), cx.flag("strikethrough"), Tokens::ui(13.0)),
                ] {
                    let r = letter_button(vui, label, tip, on, &t, font);
                    letter_button_mark(vui, id, &r, on, &t);
                    cx.auto(id, r.rect, tip);
                    if r.clicked() {
                        match id {
                            "all_caps" => cx.set("caps", json!(if caps == 1 { 0 } else { 1 })),
                            "small_caps" => cx.set("caps", json!(if caps == 2 { 0 } else { 2 })),
                            _ => cx.set(id, json!(!on)),
                        }
                    }
                }
            });
            cx.flag_row(ui, "kerning", tl!("Kerning"));
            cx.flag_row(ui, "ligatures", tl!("Ligatures"));
        }
        if e.effect == graphic::SHAPE_LAYER && section(ui, app, "Shape", &t) {
            cx.choice(ui, "shape", tl!("Shape"), graphic::SHAPE_OPTS);
            cx.point(ui, tl!("Size"), "size");
            cx.number(ui, tl!("Corner Radius"), NumberField { id: "corner_radius", speed: 0.5, range: (0.0, 10_000.0), decimals: 0, unit: "" });
            cx.number(ui, tl!("Polygon Sides"), NumberField { id: "sides", speed: 0.05, range: (3.0, 64.0), decimals: 0, unit: "" });
        }
        // ---- appearance
        if section(ui, app, "Appearance", &t) {
            let fill_on = cx.switched_color(ui, "fill", "fill_color", tl!("Fill"));
            if fill_on {
                cx.choice(ui, "fill_kind", tl!("Fill Type"), graphic::FILL_KIND_OPTS);
            }
            let fill_kind = match pv(e, "fill_kind", mt) {
                ParamValue::Choice(c) => c,
                _ => 0,
            };
            if fill_on && fill_kind == 1 {
                cx.row(ui, tl!("Gradient"), |cx, vui| {
                    cx.color(vui, "gradient_start");
                    cx.color(vui, "gradient_end");
                });
                cx.number(ui, tl!("   Angle"), NumberField { id: "gradient_angle", speed: 0.5, range: (-3600.0, 3600.0), decimals: 0, unit: " °" });
            }
            for (on, col, w, kind, label, width_label, type_label) in [
                ("stroke", "stroke_color", "stroke_width", "stroke_type", tl!("Stroke"), tl!("Stroke Width"), tl!("Stroke Type")),
                ("stroke2", "stroke2_color", "stroke2_width", "stroke2_type", tl!("Stroke 2"), tl!("Stroke 2 Width"), tl!("Stroke 2 Type")),
            ] {
                if cx.switched_color(ui, on, col, label) {
                    cx.choice(ui, kind, type_label, graphic::STROKE_OPTS);
                    cx.number(ui, width_label, NumberField { id: w, speed: 0.2, range: (0.0, 1000.0), decimals: 1, unit: "" });
                }
            }
            let bg = cx.switched_color(ui, "background", "background_color", tl!("Background"));
            if bg {
                cx.number(ui, tl!("   Opacity"), NumberField { id: "background_opacity", speed: 0.5, range: (0.0, 100.0), decimals: 0, unit: " %" });
                cx.number(ui, tl!("   Size"), NumberField { id: "background_size", speed: 0.5, range: (0.0, 1000.0), decimals: 0, unit: "" });
                cx.number(ui, tl!("   Corner Radius"), NumberField { id: "background_radius", speed: 0.5, range: (0.0, 1000.0), decimals: 0, unit: "" });
            }
            let sh = cx.switched_color(ui, "shadow", "shadow_color", tl!("Shadow"));
            if sh {
                cx.number(ui, tl!("   Opacity"), NumberField { id: "shadow_opacity", speed: 0.5, range: (0.0, 100.0), decimals: 0, unit: " %" });
                cx.number(ui, tl!("   Angle"), NumberField { id: "shadow_angle", speed: 0.5, range: (-36_000.0, 36_000.0), decimals: 0, unit: " °" });
                cx.number(ui, tl!("   Distance"), NumberField { id: "shadow_distance", speed: 0.5, range: (0.0, 1000.0), decimals: 0, unit: "" });
                cx.number(ui, tl!("   Size"), NumberField { id: "shadow_size", speed: 0.5, range: (0.0, 1000.0), decimals: 0, unit: "" });
                cx.number(ui, tl!("   Blur"), NumberField { id: "shadow_blur", speed: 0.5, range: (0.0, 1000.0), decimals: 0, unit: "" });
            }
        }
        // a property change goes to the layer of every clip in the group (#4625); character styles
        // of a Type-tool selection stay on their own clip
        if group.len() > 1 {
            for (cmd, p) in &mut cx.actions {
                if cmd == "graphics.set"
                    && let Some(o) = p.as_object_mut()
                {
                    o.remove("clip");
                    o.insert("clips".into(), json!(group));
                }
            }
        }
        actions.append(&mut cx.actions);
        autos.append(&mut cx.autos);
    });
    for (id, r, label) in autos {
        app.auto.add(&id, r, &label);
    }
    let (down, press) = ui.ctx().input(|i| (i.pointer.any_down(), i.pointer.press_start_time()));
    let key = egui::Id::unique("gfx-props-drag-step");
    let begun = ui.ctx().data(|d| d.get_temp::<Option<f64>>(key)).flatten();
    let mut wrote = false;
    for (cmd, mut p) in actions {
        // a drag of a property is one undo step: the first change of each press begins a new one,
        // the rest fold into it (like Effect Controls, #201 / #887)
        if matches!(cmd.as_str(), "graphics.set" | "graphics.setCharStyle") && down {
            p["merge"] = json!(true);
            p["begin"] = json!(begun != press);
            wrote = true;
        }
        if let Err(e) = app.session.execute(&cmd, p) {
            app.ui.status = e.to_string();
        }
    }
    if down && (wrote || begun.is_some()) {
        ui.ctx().data_mut(|d| d.insert_temp(key, press));
    } else if !down {
        ui.ctx().data_mut(|d| d.remove::<Option<f64>>(key));
    }
}

/// Text Properties (the wrench in the Text section): Text Layer Type and Text Styling.
pub fn dialogs(app: &mut TomaApp, ctx: &egui::Context) {
    let Some(mut d) = app.ui.text_props_dialog.clone() else { return };
    let mut elems: Vec<(String, Rect, &str)> = Vec::new();
    let mut close = false;
    let mut ok = false;
    let name = |paragraph: bool| if paragraph { tl!("Paragraph Text") } else { tl!("Point Text") };
    let id = egui::Id::unique("gfx-text-properties");
    let closed = crate::own::Dialog::new(id, tl!("Text Properties")).show(ctx, app.tokens, |ui| {
        ui.label(tl!("Text Layer Type"));
        let r = crate::own::Combo::new("gfx-text-type").selected_text(name(d.paragraph)).width(190.0).show_ui(ui, |ui| {
            for paragraph in [false, true] {
                // vertical text has no box to wrap in
                let r = ui.add_enabled_ui(!(paragraph && d.vertical), |ui| ui.choice(d.paragraph == paragraph, name(paragraph))).inner;
                elems.push((format!("graphics.textProperties.type.{}", if paragraph { "paragraph" } else { "point" }), r.rect, name(paragraph)));
                if r.clicked() {
                    d.paragraph = paragraph;
                }
            }
        });
        elems.push(("graphics.textProperties.type".into(), r.response.rect, "Text Layer Type"));
        ui.add_space(6.0);
        ui.label(tl!("Text Styling"));
        let r = ui.check(&mut d.ligatures, tl!("Ligatures"));
        elems.push(("graphics.textProperties.ligatures".into(), r.rect, "Ligatures"));
        ui.add_space(6.0);
        crate::widgets::dialog_buttons(ui, |ui| {
            let r = ui.press(tl!("Cancel"));
            elems.push(("graphics.textProperties.cancel".into(), r.rect, "Cancel"));
            close |= r.clicked();
            let r = ui.add(crate::widgets::primary_button(tl!("OK"), &app.tokens));
            elems.push(("graphics.textProperties.ok".into(), r.rect, "OK"));
            ok |= r.clicked();
        });
    });
    if closed {
        close = true;
    }
    for (id, r, l) in elems {
        app.auto.add(&id, r, l);
    }
    if ok {
        let target = json!({"clip": d.clip, "layer": d.layer});
        let mut run = |cmd: &str, extra: Value| {
            let mut p = target.clone();
            if let (Some(p), Some(x)) = (p.as_object_mut(), extra.as_object()) {
                p.extend(x.clone());
            }
            if let Err(e) = app.session.execute(cmd, p) {
                app.ui.status = e.to_string();
            }
        };
        // a layer already of that type is left alone (no undo step)
        run("graphics.setTextType", json!({"type": if d.paragraph { "paragraph" } else { "point" }}));
        if d.ligatures != d.ligatures_was {
            run("graphics.set", json!({"props": {"ligatures": d.ligatures}}));
        }
        // the text being typed into may have been rewritten
        app.ui.gfx_edit = None;
    }
    app.ui.text_props_dialog = if ok || close { None } else { Some(d) };
}

#[cfg(test)]
mod tests {
    use toma_project::graphic_design::{CharStyle, LayerExtra, apply_char_style};

    use super::*;
    use toma_geom::Vec2;

    /// With text selected, the Properties controls show the selected characters' own style, not the
    /// layer's (which an edit with a selection leaves unchanged), so the Fill colour and the RGB
    /// fields follow the change (#1996).
    #[test]
    fn controls_read_the_selected_characters_style() {
        let mut e = graphic::new_text_layer("Night Drive", Vec2::new(100.0, 100.0), 72.0);
        let (layer_fill, layer_size) = (pv(&e, "fill_color", Tick(0)).as_color(), pv(&e, "size", Tick(0)).as_f64());
        assert!(layer_fill.is_some_and(|c| c != [1.0, 0.0, 0.0, 1.0]) && layer_size == Some(72.0), "{layer_fill:?} {layer_size:?}");
        let red = CharStyle {
            fill: Some([1.0, 0.0, 0.0, 1.0]),
            size: Some(120.0),
            faux_bold: Some(true),
            underline: Some(true),
            caps: Some(1),
            ..Default::default()
        };
        e.layer = Some(Box::new(LayerExtra { runs: apply_char_style(&[], 11, 6, 11, &red), ..Default::default() }));
        let cx = |range| Ctx {
            clip: ClipId(1),
            layer: 0,
            eidx: 0,
            e: &e,
            mt: Tick(0),
            t: Tokens::for_kind(crate::theme::ThemeKind::Dark),
            actions: Vec::new(),
            autos: Vec::new(),
            range,
        };
        // "Drive" selected: its own colour, size and bold
        let sel = cx(Some((6, 11)));
        assert_eq!(sel.value("fill_color").as_color(), Some([1.0, 0.0, 0.0, 1.0]));
        assert_eq!(sel.value("size").as_f64(), Some(120.0));
        assert_eq!(sel.value("faux_bold").as_bool(), Some(true));
        // the Style row's buttons: T (bold), U and TT on, T (italic) and Tt off
        assert!(sel.flag("faux_bold") && sel.flag("underline") && !sel.flag("faux_italic"));
        assert_eq!(sel.caps(), 1);
        // a property the selection doesn't override, and the layer's position: the layer's values
        assert_eq!(sel.value("tracking").as_f64(), Some(0.0));
        assert_eq!(sel.value("position").as_vec2(), Some(Vec2::new(100.0, 100.0)));
        // "Night" selected, or nothing: the layer's colour and size
        for c in [cx(Some((0, 5))), cx(None)] {
            assert_eq!(c.value("fill_color").as_color(), layer_fill);
            assert_eq!(c.value("size").as_f64(), layer_size);
            assert!(!c.flag("faux_bold") && !c.flag("underline"));
            assert_eq!(c.caps(), 0);
        }
    }

    #[test]
    fn stroke_controls_write_and_read_the_selected_characters() {
        let mut e = graphic::new_text_layer("1234", Vec2::new(100.0, 100.0), 72.0);
        let mut cx = Ctx {
            clip: ClipId(1),
            layer: 0,
            eidx: 0,
            e: &e,
            mt: Tick(0),
            t: Tokens::for_kind(crate::theme::ThemeKind::Dark),
            actions: Vec::new(),
            autos: Vec::new(),
            range: Some((0, 2)),
        };
        for (id, key, value) in [
            ("stroke_color", "strokeColor", json!("#ff0000")),
            ("stroke2_color", "stroke2Color", json!("#00ff00")),
            ("stroke", "stroke", json!(false)),
            ("stroke_width", "strokeWidth", json!(24.0)),
            ("stroke_type", "strokeType", json!(1)),
            ("stroke2", "stroke2", json!(true)),
            ("stroke2_width", "stroke2Width", json!(48.0)),
            ("stroke2_type", "stroke2Type", json!(2)),
        ] {
            cx.set(id, value.clone());
            assert_eq!(
                cx.actions.last(),
                Some(&(
                    "graphics.setCharStyle".into(),
                    json!({
                        "clip": 1, "layer": 0, "start": 0, "end": 2, "style": {key: value}
                    })
                ))
            );
        }
        cx.range = None;
        cx.set("stroke_color", json!("#0000ff"));
        assert_eq!(cx.actions.last(), Some(&("graphics.set".into(), json!({"clip": 1, "layer": 0, "props": {"stroke_color": "#0000ff"}}))));
        drop(cx);
        let red = serde_json::from_value(json!({"strokeColor": [1.0, 0.0, 0.0, 1.0], "stroke2Color": [0.0, 1.0, 0.0, 1.0],
            "stroke": false, "strokeWidth": 24.0, "strokeType": 1, "stroke2": true, "stroke2Width": 48.0, "stroke2Type": 2}))
        .unwrap();
        e.layer = Some(Box::new(LayerExtra { runs: apply_char_style(&[], 4, 0, 2, &red), ..Default::default() }));
        for range in [Some((0, 2)), Some((2, 4)), None] {
            let cx = Ctx {
                clip: ClipId(1),
                layer: 0,
                eidx: 0,
                e: &e,
                mt: Tick(0),
                t: Tokens::for_kind(crate::theme::ThemeKind::Dark),
                actions: Vec::new(),
                autos: Vec::new(),
                range,
            };
            for (id, colour) in [("stroke_color", [1.0, 0.0, 0.0, 1.0]), ("stroke2_color", [0.0, 1.0, 0.0, 1.0])] {
                let expected = if range == Some((0, 2)) { Some(colour) } else { pv(&e, id, Tick(0)).as_color() };
                assert_eq!(cx.value(id).as_color(), expected, "{id} {range:?}");
            }
            for (id, own) in [
                ("stroke", ParamValue::Bool(false)),
                ("stroke_width", ParamValue::Float(24.0)),
                ("stroke_type", ParamValue::Choice(1)),
                ("stroke2", ParamValue::Bool(true)),
                ("stroke2_width", ParamValue::Float(48.0)),
                ("stroke2_type", ParamValue::Choice(2)),
            ] {
                assert_eq!(cx.value(id), if range == Some((0, 2)) { own } else { pv(&e, id, Tick(0)) }, "{id} {range:?}");
            }
        }
    }

    #[test]
    fn colour_hex_carries_alpha_only_when_asked_and_not_opaque() {
        assert_eq!(color_hex([255, 0, 16, 128], true), "#ff001080");
        assert_eq!(color_hex([255, 0, 16, 255], true), "#ff0010");
        assert_eq!(color_hex([255, 0, 16, 128], false), "#ff0010");
        // what the control writes parses back to the same half-transparent stop
        let c = toma_color::parse_hex(&color_hex([255, 0, 0, 128], true)).unwrap_or_default();
        assert!((c[3] - 128.0 / 255.0).abs() < 1e-6 && c[0] == 1.0);
    }
}

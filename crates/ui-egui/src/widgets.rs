//! Small custom widgets in Premiere's visual language.

pub mod color_picker;

use crate::own::Spot;
use egui::{Align2, Color32, Rect, Response, Sense, Stroke, Ui, pos2, vec2};
use toma_time::{FrameRate, Tick, TimeDisplay, parse_time_display};

use crate::icons::{self, Icon};
use crate::own::{Hot, Number};
use crate::theme::Tokens;

#[derive(Clone, Copy)]
pub(crate) enum MarkerPart {
    Whole,
    Left,
    Right,
}

/// Point markers use the whole flag; a range places its two halves at its endpoints.
pub(crate) fn marker_glyph(painter: &egui::Painter, rect: Rect, tip_height: f32, part: MarkerPart, color: Color32) {
    let x = rect.center().x;
    let y = rect.top();
    let shoulder = rect.bottom() - tip_height;
    let points = match part {
        MarkerPart::Whole => {
            vec![pos2(rect.left(), y), pos2(rect.right(), y), pos2(rect.right(), shoulder), pos2(x, rect.bottom()), pos2(rect.left(), shoulder)]
        }
        MarkerPart::Left => vec![pos2(rect.left(), y), pos2(x, y), pos2(x, rect.bottom()), pos2(rect.left(), shoulder)],
        MarkerPart::Right => vec![pos2(x, y), pos2(rect.right(), y), pos2(rect.right(), shoulder), pos2(x, rect.bottom())],
    };
    painter.add(egui::Shape::convex_polygon(points, color, Stroke::NONE));
}

/// Give a widget an explicit accessible name without changing its visible hint text.
///
/// `egui_kittest` 0.37 hard-fails visible input roles that have neither a label nor a placeholder.
/// Text fields that sit beside a drawn label (or that have no room for a placeholder) still need a
/// stable name for screen readers and `get_by_label`.
pub fn accessible_name(response: Response, name: impl Into<String>) -> Response {
    let name = name.into();
    if response.ctx.has_accesskit_node(response.id) {
        response.ctx.accesskit_node_builder(response.id, |node| {
            if node.label().is_none_or(|label| label.trim().is_empty()) {
                node.set_label(name);
            }
        });
    }
    response
}

/// Numeric formatting and theme context for a [`hot_number`] field.
///
/// Grouping the related knobs keeps the widget's call sites readable and below the argument-count
/// limit; the fields are exactly the values the hot-number editor and drag handling need.
pub struct HotNumberOptions<'a> {
    /// Value change per dragged point at the normal modifier setting.
    pub speed: f64,
    /// Inclusive value bounds used when committing a drag or a typed calculation.
    pub range: (f64, f64),
    /// Digits after the decimal point in the displayed value.
    pub decimals: usize,
    /// Unit text drawn after the value and stripped from typed expressions.
    pub suffix: &'a str,
    /// Theme tokens for the hot-text colours.
    pub tokens: &'a Tokens,
}

impl<'a> HotNumberOptions<'a> {
    /// Const constructor grouping speed, range, decimals, suffix and theme tokens; it performs no validation.
    pub const fn new(speed: f64, range: (f64, f64), decimals: usize, suffix: &'a str, tokens: &'a Tokens) -> Self {
        Self { speed, range, decimals, suffix, tokens }
    }
}

/// Premiere "hot text": a blue number you drag horizontally to scrub, click to type a number or a
/// calculation ([`crate::calc`]). `label` is the property's accessible name (for example
/// "Position X"), used when the field switches to a text editor so screen readers can tell the
/// value fields apart.
/// Returns (response, Some(new value) when changed).
pub fn hot_number(ui: &mut Ui, label: &str, id: egui::Id, value: f64, options: HotNumberOptions<'_>) -> (Response, Option<f64>) {
    let HotNumberOptions { speed, range: (min, max), decimals, suffix, tokens: t } = options;
    let unit = suffix.trim().to_owned();
    // the field's own unit can be typed anywhere; calc ignores the common ones
    let parse = move |text: &str, was: f64| if unit.is_empty() { crate::calc::eval(text, was) } else { crate::calc::eval(&text.replace(&unit, ""), was) };
    let hot = Hot { font: Tokens::medium(12.5), ink: t.text, lit: Some(t.hot_text), size: None };
    let mut now = value;
    let number = Number::new(&mut now).id(id).hot(hot).speed(speed).range(min..=max).fixed_decimals(decimals).suffix(suffix).parse(parse);
    let response = accessible_name(number.show(ui).response, label);
    let changed = response.changed().then_some(now);
    (response, changed)
}

/// Select the whole text of a single-line field when a click or Tab focuses it, so typing replaces the value as in Premiere.
/// A drag that focuses the field still selects from where it started.
pub fn select_all_on_focus(ui: &Ui, r: &Response, text: &str) {
    let pending_id = r.id.with("select-all-on-click");
    if r.gained_focus() && r.is_pointer_button_down_on() {
        // wait for the release: only a click (not a drag) selects everything
        ui.data_mut(|d| d.insert_temp(pending_id, true));
        return;
    }
    let pending = ui.data(|d| d.get_temp::<bool>(pending_id)).is_some();
    if pending && (r.clicked() || r.dragged() || !r.is_pointer_button_down_on()) {
        ui.data_mut(|d| d.remove_temp::<bool>(pending_id));
    }
    let select = if pending { r.clicked() } else { r.gained_focus() };
    if select {
        let mut st = egui::text_edit::TextEditState::load(ui.ctx(), r.id).unwrap_or_default();
        st.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(text.chars().count()))));
        st.store(ui.ctx(), r.id);
        ui.ctx().request_repaint();
    }
}

/// A large blue timecode readout (monitors/timeline) that moves its playhead: drag horizontally to
/// scrub (1 frame per point, Shift ×10), click to type a time (Enter or clicking away commits,
/// Escape cancels). Returns the time to go to (never before `min`), or why a typed time is invalid.
#[allow(clippy::too_many_arguments)]
pub fn timecode_field(
    ui: &mut Ui,
    id: egui::Id,
    rect: Rect,
    text: &str,
    time: Tick,
    min: Tick,
    rate: FrameRate,
    drop_frame: bool,
    display: TimeDisplay,
    color: Color32,
) -> Option<Result<Tick, String>> {
    let (frame, first) = (rate.frame_at(time), rate.frame_at(min));
    let shown = text.to_owned();
    let format = move |v: f64| {
        let at = v as i64;
        if at == frame { shown.clone() } else { toma_time::format_time(rate.tick_of(at), rate, drop_frame, display, 48_000) }
    };
    let read = move |text: &str| parse_time_display(text, rate, drop_frame, display, frame);
    let mut now = frame as f64;
    // written, it has an edge around its text, which at rest goes where `rect` begins
    let place = Rect::from_center_size(rect.center() - vec2(2.0, 0.0), vec2(rect.width() + 4.0, rect.height().max(26.0)));
    let number = Number::new(&mut now)
        .id(id)
        .hot(Hot { font: Tokens::timecode(), ink: color, lit: None, size: Some(place.size()) })
        .range(first as f64..=1e12)
        .fixed_decimals(0)
        .reads(format, move |text, _| read(text).ok().map(|f| f as f64));
    let told = ui.scope_builder(egui::UiBuilder::new().max_rect(place), |ui| number.show(ui)).inner;
    let resp = accessible_name(told.response, "Timecode");
    // hidden while scrubbing, put back where it was pressed on release
    let pressed_id = id.with("pressed");
    if resp.drag_started() {
        let origin = ui.input(|i| i.pointer.press_origin()).unwrap_or(rect.center());
        ui.data_mut(|d| d.insert_temp(pressed_id, origin));
    }
    if resp.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::None);
    }
    if resp.drag_stopped()
        && let Some(origin) = ui.data_mut(|d| d.remove_temp::<egui::Pos2>(pressed_id))
    {
        ui.ctx().send_viewport_cmd(egui::ViewportCommand::CursorPosition(origin));
    }
    if let Some(Err(e)) = told.refused.map(|t| read(&t)) {
        return Some(Err(e.to_string()));
    }
    resp.changed().then(|| Ok(rate.tick_of(now as i64).max(min)))
}

/// Escape closes a dialog or popup only when no mouse button is held: with one held it cancels the
/// drag in progress instead (#580).
pub fn escape_closes(ctx: &egui::Context) -> bool {
    ctx.input(|i| i.key_pressed(egui::Key::Escape) && !i.pointer.any_down())
}

/// Keep a dialog's `draft` as a mouse press begins; Escape while the button is held puts it back,
/// so a dragged number, slider or color returns to its value (#580). Call before drawing the
/// dialog's widgets, and close the dialog with [`escape_closes`] so the same Escape keeps it open.
/// The draft is put back on every frame until the button comes up: on the Escape frame itself a
/// color picker's popup, drawn after this call, still sets its color from the pointer.
pub fn revert_drag_on_escape<T: Clone + Send + Sync + 'static>(ctx: &egui::Context, id: egui::Id, draft: &mut T) {
    let (pressed, down, escape) = ctx.input(|i| (i.pointer.any_pressed(), i.pointer.any_down(), i.key_pressed(egui::Key::Escape)));
    if pressed && down {
        ctx.data_mut(|d| d.insert_temp(id, (draft.clone(), false)));
        return;
    }
    // (the draft when the press began, whether Escape cancelled the drag)
    let Some((before, cancelled)) = ctx.data(|d| d.get_temp::<(T, bool)>(id)) else { return };
    if escape || cancelled {
        *draft = before.clone();
    }
    if !down {
        ctx.data_mut(|d| d.remove::<(T, bool)>(id));
    } else if escape && !cancelled {
        ctx.data_mut(|d| d.insert_temp(id, (before, true)));
    }
}

/// A twirl-down section header (Effect Controls / Color Grading style). Returns open state.
pub fn section_header(ui: &mut Ui, id: egui::Id, title: &str, open: bool, t: &Tokens, bold: bool) -> (Response, bool) {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(w, 22.0), Sense::hover());
    let resp = Spot::new(rect, id, title).quiet().on(open).ground([Color32::TRANSPARENT, t.hover, t.hover], 0.0).show(ui);
    let chev = Rect::from_center_size(pos2(rect.min.x + 10.0, rect.center().y), vec2(12.0, 12.0));
    icons::paint(ui.painter(), chev, if open { Icon::ChevronDown } else { Icon::ChevronRight }, t.text_dim);
    ui.painter().text(
        pos2(rect.min.x + 20.0, rect.center().y),
        Align2::LEFT_CENTER,
        title,
        if bold { Tokens::semibold(12.0) } else { Tokens::ui(12.0) },
        t.text,
    );
    let open = if resp.clicked() { !open } else { open };
    (resp, open)
}

/// A one-line text field with its text centred across the height, as every other control has it.
pub(crate) fn text_line(text: &mut dyn egui::TextBuffer) -> crate::own::Field<'_> {
    crate::own::Field::line(text)
}

/// The button that confirms a dialog, as the creator suite's dialogs have it: filled with the text's
/// colour, so it reads in every theme and leaves the accent to selections.
pub(crate) fn primary_button(label: &str, t: &Tokens) -> crate::own::Button {
    crate::own::Button::new(egui::RichText::new(label.to_string()).color(t.panel_bg)).fill(t.text)
}

/// The row of buttons that ends a dialog, against its right edge and in the order they are added:
/// Cancel first, the one that confirms last, as in every dialog of the creator suite.
pub fn dialog_buttons<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> egui::InnerResponse<R> {
    ui.add_space(4.0);
    let id = ui.scope_id().with("dialog-buttons");
    let width = ui.data(|d| d.get_temp::<f32>(id));
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        ui.spacing_mut().button_padding = vec2(14.0, 5.0);
        if let Some(w) = width {
            ui.add_space((ui.available_width() - w).max(0.0));
        }
        let start = ui.cursor().min.x;
        let inner = add(ui);
        let w = ui.min_rect().max.x - start;
        if width != Some(w) {
            ui.data_mut(|d| d.insert_temp(id, w));
            ui.ctx().request_repaint();
        }
        inner
    })
}

/// A set of related controls in a dialog: a faint rounded fill, never an outline.
pub fn group<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> egui::InnerResponse<R> {
    egui::Frame::new().inner_margin(egui::Margin::symmetric(4, 6)).show(ui, add)
}

/// Search field with a magnifier icon.
pub fn search_field(ui: &mut Ui, text: &mut String, hint: &str, width: f32, t: &Tokens) -> Response {
    let h = 22.0;
    let (rect, _) = ui.allocate_exact_size(vec2(width, h), Sense::hover());
    ui.painter().rect_filled(rect, h / 2.0, t.field_bg);
    icons::paint(ui.painter(), Rect::from_center_size(pos2(rect.min.x + 12.0, rect.center().y), vec2(12.0, 12.0)), Icon::Search, t.text_dim);
    let inner = Rect::from_min_max(pos2(rect.min.x + 22.0, rect.min.y + 2.0), pos2(rect.max.x - 8.0, rect.max.y - 2.0));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner));
    let field = text_line(text).hint_text(hint).bare().desired_width(inner.width()).font(Tokens::ui(12.0));
    let resp = accessible_name(child.put(inner, field), hint);
    // Select Find Box (Shift+F) / Open Search (Cmd+Shift+F)
    crate::panels::keyboard::take_search_focus(ui, rect, &resp);
    resp
}

/// The faint edge that keeps a white knob visible on a light groove.
pub const KNOB_EDGE: Color32 = Color32::from_black_alpha(48);

/// One choice of a panel's own tabs (Browse | Edit): a capsule, brighter while its page is shown.
pub fn pill_tab(p: &egui::Painter, r: Rect, label: &str, on: bool, hovered: bool, t: &Tokens) {
    p.rect_filled(
        r,
        r.height() / 2.0,
        if on {
            t.pressed
        } else if hovered {
            t.hover
        } else {
            t.field_bg
        },
    );
    let font = if on { Tokens::semibold(12.0) } else { Tokens::ui(12.0) };
    p.text(r.center(), egui::Align2::CENTER_CENTER, label, font, if on || hovered { t.tab_text_active } else { t.tab_text });
}

/// A zoom scroll bar: Nodalia's thick capsule, with a short grip at each end of the thumb where a
/// drag zooms instead of scrolling.
pub fn zoom_capsule(p: &egui::Painter, bar: Rect, thumb: Rect, hover: bool, t: &Tokens) {
    let track = bar.shrink2(vec2(0.0, 1.0));
    p.rect_filled(track, track.height() / 2.0, t.hover.gamma_multiply(0.6));
    let body = thumb.shrink2(vec2(0.0, 1.0));
    p.rect_filled(body, body.height() / 2.0, if hover { t.scroll_thumb_hover } else { t.scroll_thumb });
    let half = (body.height() / 2.0 - 3.0).max(1.0);
    for x in [body.min.x + body.height() * 0.6, body.max.x - body.height() * 0.6] {
        let grip = Rect::from_center_size(pos2(x, body.center().y), vec2(2.0, half * 2.0));
        p.rect_filled(grip, 1.0, t.text.gamma_multiply(0.55));
    }
}

/// Premiere-style dropdown text ("Fit ▾").
pub fn dropdown_text(ui: &mut Ui, rect: Rect, text: &str, t: &Tokens, id: egui::Id) -> Response {
    // No outline: the fill, a shade off the panel, shows the control; hovering changes the shade.
    let resp = Spot::new(rect, id, text).quiet().ground([t.field_bg, t.hover, t.hover], t.radius_sm).show(ui);
    let words = crate::panels::project_views::elided_name(ui, text, Tokens::ui(12.0), t.text, (rect.width() - 29.0).max(0.0));
    ui.painter().galley(pos2(rect.min.x + 9.0, rect.center().y - words.size().y / 2.0), words, t.text);
    icons::paint(ui.painter(), Rect::from_center_size(pos2(rect.max.x - 11.0, rect.center().y), vec2(9.0, 9.0)), Icon::ChevronDown, t.text_dim);
    resp
}

/// The top of a dialog drawn without egui's title bar (`Window::title_bar(false)`): its title and
/// Nodalia's round close button at the right end, as every creator dialog. Returns true when the
/// close button was clicked.
pub fn dialog_header(ui: &mut egui::Ui, t: &crate::theme::Tokens, title: &str) -> bool {
    let (row, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 28.0), egui::Sense::hover());
    let mut job = egui::text::LayoutJob::simple_singleline(title.to_owned(), crate::theme::Tokens::semibold(15.0), t.text);
    job.wrap = egui::text::TextWrapping::truncate_at_width((row.width() - 40.0).max(0.0));
    let galley = ui.painter().layout_job(job);
    ui.painter().galley(egui::pos2(row.left(), row.center().y - galley.size().y / 2.0), galley, t.text);
    let close = egui::Rect::from_center_size(egui::pos2(row.right() - 12.0, row.center().y), egui::vec2(24.0, 24.0));
    let id = ui.scope_id().with("ndl-dialog-close");
    let clicked = nodalia_theme::creator::close_button(ui, &t.creator(), close, id);
    // NDL names the button in English; screen readers get it in the interface's language.
    ui.ctx().accesskit_node_builder(id, |n| n.set_label(tl!("Close")));
    ui.add_space(8.0);
    clicked
}

/// Where dialogs open: the centre of the app window. Dialogs use it as `default_pos` with a
/// centre pivot instead of `Window::anchor`, which would pin them: egui makes anchored windows
/// immovable, so they could not be dragged by the title bar.
pub fn dialog_center(ctx: &egui::Context) -> egui::Pos2 {
    ctx.content_rect().center()
}

/// `.pivot(CENTER_CENTER).default_pos(dialog_center(ctx))` in one call, for short window chains.
pub trait CenteredDialog {
    fn centered(self, ctx: &egui::Context) -> Self;
}

impl CenteredDialog for egui::Window<'_> {
    fn centered(self, ctx: &egui::Context) -> Self {
        self.pivot(Align2::CENTER_CENTER).default_pos(dialog_center(ctx))
    }
}

/// Level meter bar (dBFS), vertical.
pub fn meter_bar(painter: &egui::Painter, rect: Rect, db: f32, peak_db: f32, t: &Tokens) {
    // Premiere: green gradient (#579f51 → #70dc5d), yellow above −12 dB, red above −3 dB.
    let norm = |d: f32| ((d + 60.0) / 60.0).clamp(0.0, 1.0);
    let h = rect.height() * norm(db);
    if h > 0.0 {
        let n = 40;
        for i in 0..n {
            let f0 = i as f32 / n as f32;
            let f1 = (i + 1) as f32 / n as f32;
            if f0 * rect.height() > h {
                break;
            }
            let y1 = rect.max.y - f0 * rect.height();
            let y0 = rect.max.y - (f1 * rect.height()).min(h);
            let db_here = -60.0 + f1 * 60.0;
            let c = if db_here > -3.0 {
                Color32::from_rgb(0xe3, 0x48, 0x50)
            } else if db_here > -12.0 {
                Color32::from_rgb(0xf0, 0xf0, 0x4f)
            } else {
                let k = f1 / 0.8;
                let lerp = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * k) as u8;
                Color32::from_rgb(lerp(0x57, 0x70), lerp(0x9f, 0xdc), lerp(0x51, 0x5d))
            };
            painter.rect_filled(Rect::from_min_max(pos2(rect.min.x, y0), pos2(rect.max.x, y1)), 0.0, c);
        }
    }
    if norm(peak_db) <= 0.0 {
        return;
    }
    let py = (rect.max.y - rect.height() * norm(peak_db)).min(rect.max.y - 1.0);
    painter.line_segment(
        [pos2(rect.min.x, py), pos2(rect.max.x, py)],
        Stroke::new(1.0, if peak_db > -0.5 { t.danger } else { Color32::from_rgb(0xf0, 0xf0, 0x4f) }),
    );
}

/// What a pointer is over on a zoom scroll bar (the Timeline's and the monitors'): the circular
/// handle at either end of the thumb zooms, the middle scrolls, and a press beside the thumb brings
/// it there. The press and the hover cursor ask the same question here, so they cannot disagree.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ZoomThumbPart {
    Beside,
    Left,
    Middle,
    Right,
}

impl ZoomThumbPart {
    pub(crate) fn at(thumb: Rect, pos: egui::Pos2) -> Self {
        if !thumb.expand2(vec2(0.0, 4.0)).contains(pos) {
            Self::Beside
        } else if (pos.x - thumb.min.x).abs() < 9.0 {
            Self::Left
        } else if (pos.x - thumb.max.x).abs() < 9.0 {
            Self::Right
        } else {
            Self::Middle
        }
    }
}

/// The horizontal resize cursor of a zoom scroll bar: over either handle of its `thumb`, and for as
/// long as a drag of a handle goes on (`handle_grabbed`), which the pointer can take off the bar.
/// `resp` is the bar's response.
pub(crate) fn zoom_thumb_cursor(ui: &Ui, resp: &Response, thumb: Rect, handle_grabbed: bool) {
    let on_handle = if resp.dragged() {
        handle_grabbed
    } else {
        resp.hover_pos().is_some_and(|pos| matches!(ZoomThumbPart::at(thumb, pos), ZoomThumbPart::Left | ZoomThumbPart::Right))
    };
    if on_handle {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
    }
}

/// `text` laid out with each digit centred in a cell as wide as the widest digit (tabular figures,
/// which egui's fonts don't switch on), so a number that changes doesn't move the text after it:
/// the pieces with their x offsets, and the width of the whole.
pub fn tabular_text(painter: &egui::Painter, text: &str, font: &egui::FontId, color: Color32) -> (Vec<(f32, std::sync::Arc<egui::Galley>)>, f32) {
    let layout = |s: String| painter.layout_no_wrap(s, font.clone(), color);
    let cell = ('0'..='9').map(|c| layout(c.to_string()).size().x).fold(0.0, f32::max);
    // each digit alone; the runs between them whole, keeping their kerning
    let mut runs: Vec<(bool, String)> = Vec::new();
    for c in text.chars() {
        match runs.last_mut() {
            Some((false, run)) if !c.is_ascii_digit() => run.push(c),
            _ => runs.push((c.is_ascii_digit(), c.to_string())),
        }
    }
    let (mut pieces, mut x) = (Vec::with_capacity(runs.len()), 0.0);
    for (digit, run) in runs {
        let g = layout(run);
        let w = g.size().x;
        pieces.push((if digit { x + (cell - w) / 2.0 } else { x }, g));
        x += if digit { cell } else { w };
    }
    (pieces, x)
}

/// Paint [`tabular_text`]'s pieces with their left edge at `left_center.x`, centred on its y.
pub fn paint_tabular(painter: &egui::Painter, left_center: egui::Pos2, pieces: Vec<(f32, std::sync::Arc<egui::Galley>)>, color: Color32) {
    for (dx, g) in pieces {
        let y = left_center.y - g.size().y / 2.0;
        painter.galley(pos2(left_center.x + dx, y), g, color);
    }
}

/// [`tabular_text`] as a label in `ui`'s layout, read by screen readers as `egui::Label` is.
pub fn tabular_label(ui: &mut egui::Ui, text: &str, font: &egui::FontId, color: Color32) -> egui::Response {
    let (pieces, width) = tabular_text(ui.painter(), text, font, color);
    let height = pieces.iter().map(|(_, g)| g.size().y).fold(font.size, f32::max);
    let sense = if ui.memory(|m| m.options.screen_reader) { egui::Sense::focusable_noninteractive() } else { egui::Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(vec2(width, height), sense);
    paint_tabular(ui.painter(), pos2(rect.min.x, rect.center().y), pieces, color);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, ui.is_enabled(), text));
    resp
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::ThemeKind;

    /// The vertical centres of the text shapes `search_field` draws, for a field 22 points tall
    /// drawn at the top of the Ui (its centre is at y = 11).
    fn search_text_centres(text: &str) -> Vec<f32> {
        let ctx = egui::Context::default();
        let t = Tokens::for_kind(ThemeKind::Dark);
        crate::theme::install(&ctx, &t); // what a button is high in the app, more than what the field leaves
        let mut out = ctx.run_ui(egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 200.0))), ..Default::default() }, |ui| {
            let mut value = text.to_string();
            search_field(ui, &mut value, "Search", 200.0, &t);
        });
        out.textures_delta.clear();
        out.shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => Some(t.visual_bounding_rect().center().y),
                _ => None,
            })
            // (an empty text has no extent)
            .filter(|c| c.is_finite())
            .collect()
    }

    /// Tabular text: every digit takes the same room, so `11:11` and `88:08` are as wide.
    #[test]
    fn tabular_text_gives_every_digit_the_same_room() {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx, &Tokens::for_kind(ThemeKind::Dark)); // the app's UI font
        let mut widths = Vec::new();
        ctx.run_ui(egui::RawInput::default(), |ui| {
            for s in ["Exporting… 11% · 11:11 left", "Exporting… 88% · 88:08 left"] {
                widths.push(tabular_text(ui.painter(), s, &Tokens::ui(11.0), Color32::WHITE).1);
            }
            let plain = |s: &str| ui.painter().layout_no_wrap(s.to_string(), Tokens::ui(11.0), Color32::WHITE).size().x;
            // Nodalia Arco's own digits share one width; the cells keep it so for any fallback face.
            assert!((plain("11:11") - plain("88:08")).abs() < 0.01, "the UI font's digits differ in width");
        })
        .textures_delta
        .clear();
        assert!((widths[0] - widths[1]).abs() < 0.01, "{widths:?}");
    }

    #[test]
    fn the_text_of_a_search_field_is_centred_vertically_in_it() {
        for text in ["", "effects"] {
            let centres = search_text_centres(text);
            assert!(!centres.is_empty(), "no text drawn for {text:?}");
            for c in centres {
                assert!((c - 11.0).abs() <= 1.0, "{text:?}: text centred at {c}, the field's centre is 11");
            }
        }
    }

    fn frame(ctx: &egui::Context, events: Vec<egui::Event>, id: egui::Id) {
        let t = Tokens::for_kind(ThemeKind::Dark);
        let input = egui::RawInput { events, ..Default::default() };
        // no renderer takes the font atlas upload here; drop it explicitly (epaint panics otherwise)
        ctx.run_ui(input, |ui| {
            hot_number(ui, "Value", id, 123.5, HotNumberOptions::new(1.0, (0.0, 1000.0), 1, "", &t));
        })
        .textures_delta
        .clear();
    }

    /// The queue's progress line is painted digit by digit; a screen reader still reads it whole.
    #[test]
    fn a_tabular_label_is_read_as_its_text() {
        use egui_kittest::Harness;
        use egui_kittest::kittest::Queryable;
        let mut harness = Harness::builder().with_size(egui::vec2(240.0, 60.0)).build_ui_state(
            |ui, _: &mut ()| {
                tabular_label(ui, "Encoding 88% · 37:00 left", &Tokens::ui(11.0), Color32::WHITE);
            },
            (),
        );
        harness.run_steps(2);
        harness.check_accessibility();
        assert!(harness.query_by_label("Encoding 88% · 37:00 left").is_some());
    }

    /// The edit field behind a hot number uses the caller's property label, not the generic
    /// "Value", so Effect Controls and graphics fields are distinguishable by screen readers.
    #[test]
    fn a_hot_number_edit_field_uses_the_parameter_label() {
        use egui_kittest::Harness;
        use egui_kittest::kittest::Queryable;
        let t = Tokens::for_kind(ThemeKind::Dark);
        let mut ready = false;
        let mut harness = Harness::builder().with_size(egui::vec2(240.0, 60.0)).build_ui_state(
            move |ui, _: &mut ()| {
                if !std::mem::replace(&mut ready, true) {
                    crate::theme::install(ui.ctx(), &t);
                    return;
                }
                hot_number(ui, "Position X", egui::Id::unique("hot-labelled"), 12.5, HotNumberOptions::new(1.0, (-1000.0, 1000.0), 1, "", &t));
            },
            (),
        );
        harness.run_steps(2);
        harness.get_by_label("Position X").click();
        harness.run_steps(2);
        assert!(harness.ctx.text_edit_focused());
        harness.check_accessibility();
        assert!(harness.query_by_label("Position X").is_some(), "the field is reachable by its parameter label");
        assert!(harness.query_by_label("Value").is_none(), "the generic label is gone");
    }

    /// A Timeline track's Mute and Solo buttons drew their letter outside the header once its track
    /// was scrolled out of the audio half, over the video tracks: what a cut button
    /// draws stays inside the clip, and nothing is drawn once it is out entirely.
    #[test]
    fn a_cut_button_draws_only_inside_its_clip() {
        let t = Tokens::for_kind(ThemeKind::Dark);
        let ctx = egui::Context::default();
        crate::theme::install(&ctx, &t); // the letters' semibold font
        let clip = Rect::from_min_max(pos2(0.0, 100.0), pos2(200.0, 300.0));
        for (y, shows) in [(80.0, false), (95.0, true), (150.0, true), (295.0, true), (310.0, false)] {
            for _ in 0..2 {
                let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                    let r = Rect::from_min_size(pos2(20.0, y), vec2(14.0, 14.0));
                    Spot::new(r, egui::Id::unique("m"), "Mute").within(clip).on(false).letter(ui, "M", Color32::WHITE, &t);
                    let s = r.translate(vec2(20.0, 0.0));
                    Spot::new(s, egui::Id::unique("s"), "Solo").within(clip).on(true).letter(ui, "S", Color32::YELLOW, &t);
                });
                out.textures_delta.clear();
                assert_eq!(!out.shapes.is_empty(), shows, "button at y {y}");
                for s in &out.shapes {
                    assert!(clip.contains_rect(s.clip_rect), "button at y {y} draws outside its clip: {:?}", s.clip_rect);
                }
            }
        }
    }

    #[test]
    fn clicking_a_hot_number_selects_its_whole_value() {
        let ctx = egui::Context::default();
        let id = egui::Id::unique("hot");
        let pos = egui::pos2(14.0, 12.0);
        let button = |pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
        frame(&ctx, vec![egui::Event::PointerMoved(pos)], id);
        frame(&ctx, vec![button(true)], id);
        frame(&ctx, vec![button(false)], id);
        for _ in 0..4 {
            frame(&ctx, vec![], id);
        }
        let st = egui::text_edit::TextEditState::load(&ctx, id).unwrap_or_default();
        let range = st.cursor.char_range().map(|c| c.sorted_cursors());
        assert_eq!(range, Some([egui::text::CCursor::new(0), egui::text::CCursor::new(5)]));
    }

    /// Runs one frame per entry of `frames` over a "Hello" field using [`select_all_on_focus`] and returns its sorted selection.
    fn text_field_selection(frames: Vec<Vec<egui::Event>>) -> Option<[egui::text::CCursor; 2]> {
        let ctx = egui::Context::default();
        let mut buf = "Hello".to_string();
        let mut field_id = egui::Id::NULL;
        for events in frames.into_iter().chain(std::iter::repeat_with(Vec::new).take(3)) {
            ctx.run_ui(egui::RawInput { events, ..Default::default() }, |ui| {
                let r = ui.add(text_line(&mut buf).desired_width(160.0));
                select_all_on_focus(ui, &r, &buf);
                field_id = r.id;
            })
            .textures_delta
            .clear();
        }
        let st = egui::text_edit::TextEditState::load(&ctx, field_id).unwrap_or_default();
        st.cursor.char_range().map(|c| c.sorted_cursors())
    }

    fn primary_button(pos: egui::Pos2, pressed: bool) -> egui::Event {
        egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE }
    }

    #[test]
    fn clicking_a_single_line_text_field_selects_its_whole_text() {
        let pos = egui::pos2(14.0, 12.0);
        let range = text_field_selection(vec![vec![egui::Event::PointerMoved(pos)], vec![primary_button(pos, true)], vec![primary_button(pos, false)]]);
        assert_eq!(range, Some([egui::text::CCursor::new(0), egui::text::CCursor::new(5)]));
    }

    /// A drag that focuses the field selects from where it started, not from the start of the text.
    #[test]
    fn dragging_into_a_single_line_text_field_keeps_drag_selection() {
        let start = egui::pos2(34.0, 12.0);
        let end = egui::pos2(150.0, 12.0);
        let range = text_field_selection(vec![
            vec![egui::Event::PointerMoved(start)],
            vec![primary_button(start, true)],
            vec![egui::Event::PointerMoved(egui::pos2(80.0, 12.0))],
            vec![egui::Event::PointerMoved(end)],
            vec![primary_button(end, false)],
        ]);
        let Some([from, to]) = range else { panic!("the drag leaves a selection") };
        assert_ne!(from, egui::text::CCursor::new(0), "the selection starts where the drag began");
        assert_eq!(to, egui::text::CCursor::new(5));
    }

    /// Dialogs open centred and can be dragged by their title bar (anchored ones could not).
    #[test]
    fn dialogs_open_centered_and_drag() {
        let ctx = egui::Context::default();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 800.0));
        let frame = |events: Vec<egui::Event>| {
            let input = egui::RawInput { screen_rect: Some(screen), events, ..Default::default() };
            let mut rect = egui::Rect::NOTHING;
            let mut out = ctx.run_ui(input, |ui| {
                let ctx = ui.ctx().clone();
                let win = egui::Window::new("Dialog").collapsible(false).resizable(false);
                if let Some(r) = win.pivot(egui::Align2::CENTER_CENTER).default_pos(super::dialog_center(&ctx)).show(&ctx, |ui| ui.label("body")) {
                    rect = r.response.rect;
                }
            });
            out.textures_delta.clear();
            rect
        };
        frame(Vec::new());
        let start = frame(Vec::new());
        assert!((start.center() - screen.center()).length() < 1.0, "opens centred: {start:?}");
        let grab = egui::pos2(start.center().x, start.min.y + 8.0);
        let to = grab + egui::vec2(-200.0, -150.0);
        let press = |p, pressed| egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
        frame(vec![egui::Event::PointerMoved(grab), press(grab, true)]);
        frame(vec![egui::Event::PointerMoved(grab + egui::vec2(-100.0, -75.0))]);
        frame(vec![egui::Event::PointerMoved(to)]);
        frame(vec![press(to, false)]);
        let end = frame(Vec::new());
        assert!((end.center() - (start.center() + egui::vec2(-200.0, -150.0))).length() < 2.0, "moved with the drag: {start:?} -> {end:?}");
    }
}

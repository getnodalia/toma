//! The app bar: the main menu (≡) with the menus, the workspaces, Preferences and Quit, Home and
//! the document's name at the left; the four screens (Edit, Color, Audio, Deliver) in the middle;
//! search and Export at the right. On Linux, with Nodalia's window controls
//! ([`TomaApp::custom_titlebar`]), the bar is the window's title bar too: its empty space drags
//! the window and the round controls take its right end.

use crate::own::Controls as _;
use egui::{Rect, Sense, pos2, vec2};

use crate::TomaApp;
use crate::state::Mode;
use crate::theme::Tokens;

/// Height of the app bar. With `integrated_titlebar` it sits in the macOS title-bar strip.
pub const HEIGHT: f32 = 44.0;
/// A bar button's side.
const BUTTON: f32 = 28.0;

/// A 28 pt icon button of the bar: Nodalia's icon `icon`, a rounded fill under the pointer and
/// while `selected`.
fn icon_button(ui: &mut egui::Ui, t: &Tokens, rect: Rect, icon: &str, id: &str, tip: &str, selected: bool) -> egui::Response {
    let resp = ui.interact(rect, egui::Id::unique(("hdr", id)), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, tip));
    let fill = if selected {
        t.pressed
    } else if resp.hovered() {
        t.hover
    } else {
        egui::Color32::TRANSPARENT
    };
    ui.painter().rect_filled(rect, nodalia_theme::component::CONTROL_RADIUS, fill);
    if let Some(glyph) = nodalia_theme::icons::get(icon) {
        let ink = if selected || resp.hovered() { t.text } else { t.text_dim };
        let accent = ui.visuals().hyperlink_color;
        nodalia_theme::icons::suite::paint_tool(ui.painter(), rect.shrink(6.0), glyph, ink, accent);
    }
    resp
}

/// The main menu's entries: label, command.
const MAIN_MENU: [(&str, &str); 4] =
    [("About Toma", "app.about"), ("Preferences…", "app.settings.general"), ("Keyboard Shortcuts…", "app.keyboardShortcuts"), ("Quit", "app.quit")];

/// One of the four screens of the bar's middle.
#[derive(Clone, Copy, PartialEq)]
enum Screen {
    Edit,
    Color,
    Audio,
    Deliver,
}

impl Screen {
    const ALL: [Self; 4] = [Self::Edit, Self::Color, Self::Audio, Self::Deliver];

    /// The automation name of its button.
    fn id(self) -> &'static str {
        match self {
            Self::Edit => "header.mode.edit",
            Self::Color => "header.mode.color",
            Self::Audio => "header.mode.audio",
            Self::Deliver => "header.mode.export",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Edit => tl!("Edit"),
            Self::Color => tl!("Color"),
            Self::Audio => tl!("Audio"),
            Self::Deliver => tl!("Deliver"),
        }
    }

    /// The screen being shown. Home is none of them.
    fn current(app: &TomaApp) -> Option<Self> {
        match app.ui.mode {
            Mode::Import => None,
            Mode::Export => Some(Self::Deliver),
            Mode::Edit => Some(match app.ui.workspace.as_str() {
                "Color" => Self::Color,
                "Audio" => Self::Audio,
                _ => Self::Edit,
            }),
        }
    }

    /// Color and Audio are the workspaces of the same names; Edit keeps any other workspace the
    /// person chose.
    fn open(self, app: &mut TomaApp) {
        let shown = Self::current(app);
        let workspace = match self {
            Self::Deliver => {
                app.ui.mode = Mode::Export;
                return;
            }
            Self::Color => Some("Color"),
            Self::Audio => Some("Audio"),
            Self::Edit => matches!(app.ui.workspace.as_str(), "Color" | "Audio").then_some("Editing"),
        };
        app.ui.mode = Mode::Edit;
        if let Some(name) = workspace
            && (shown != Some(self) || app.ui.workspace != name)
        {
            app.set_workspace(name);
        }
    }
}

/// The four screens as one capsule centred on `center`, the shown one inverted. Returns its rect.
fn screens(app: &mut TomaApp, ui: &mut egui::Ui, center: egui::Pos2, least_x: f32) -> Rect {
    let t = app.tokens;
    let font = egui::FontId::new(13.0, egui::FontFamily::Name("medium".into()));
    let widths = Screen::ALL.map(|screen| ui.painter().layout_no_wrap(screen.label().into(), font.clone(), t.text).size().x + 34.0);
    let width = widths.iter().sum::<f32>() + 6.0;
    let left = (center.x - width / 2.0).max(least_x);
    let well = Rect::from_min_size(pos2(left, center.y - 18.0), vec2(width, 36.0));
    ui.painter().rect_filled(well, 18.0, t.panel_bg);
    let current = Screen::current(app);
    let mut x = well.min.x + 3.0;
    for (screen, w) in Screen::ALL.into_iter().zip(widths) {
        let rect = Rect::from_min_size(pos2(x, well.min.y + 3.0), vec2(w, 30.0));
        x += w;
        let response = ui.interact(rect, egui::Id::unique(("screen", screen.id())), Sense::click());
        let selected = current == Some(screen);
        response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, screen.label()));
        app.auto.add(screen.id(), rect, screen.label());
        let ink = if selected {
            ui.painter().rect_filled(rect, 15.0, t.text);
            t.panel_bg
        } else if response.hovered() {
            ui.painter().rect_filled(rect, 15.0, t.hover);
            t.text
        } else {
            t.text_dim
        };
        if response.has_focus() {
            ui.painter().rect_stroke(rect, 15.0, egui::Stroke::new(1.5, t.focus), egui::StrokeKind::Inside);
        }
        ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, screen.label(), font.clone(), ink);
        if response.clicked() {
            screen.open(app);
        }
    }
    well
}

/// The workspaces, as a submenu of the main menu.
fn workspaces_menu(app: &mut TomaApp, ui: &mut egui::Ui, chosen: &mut Option<String>) {
    let names = crate::dock::names(&app.workspaces);
    let response = ui.menu(tl!("Workspaces"), |ui| {
        ui.set_min_width(240.0);
        for name in &names {
            let row = ui.add(crate::own::Button::new(crate::i18n::t(name)).selected(*name == app.ui.workspace));
            app.auto.add(&format!("header.workspace.{name}"), row.rect, name);
            if row.clicked() {
                app.ui.mode = Mode::Edit;
                app.set_workspace(name);
                ui.close();
            }
        }
        ui.separator();
        for (action, label) in [
            ("reset", tl!("Reset to Saved Layout")),
            ("saveChanges", tl!("Save Changes to this Workspace")),
            ("saveAs", tl!("Save as New Workspace…")),
            ("edit", tl!("Edit Workspaces…")),
        ] {
            let row = ui.press(label);
            app.auto.add(&format!("header.workspaces.{action}"), row.rect, label);
            if row.clicked() {
                *chosen = Some(format!("window.workspace.{action}"));
                ui.close();
            }
        }
    });
    app.auto.add("header.workspaces", response.response.rect, "Workspaces");
}

/// Nodalia's main menu: a hamburger at the start of the bar with the menus, the workspaces and the
/// app's own entries.
fn main_menu(app: &mut TomaApp, ui: &mut egui::Ui, rect: Rect) {
    let t = app.tokens;
    let button = icon_button(ui, &t, rect, "menu", "mainMenu", tl!("Main Menu"), false);
    app.auto.add("header.mainMenu", rect, "Main Menu");
    let mut chosen: Option<String> = None;
    egui::Popup::menu(&button).show(|ui| {
        ui.set_min_width(230.0);
        if !app.ui.show_menu_bar {
            crate::menus::menu_column(app, ui);
        }
        workspaces_menu(app, ui, &mut chosen);
        ui.separator();
        for (i, (label, id)) in MAIN_MENU.iter().enumerate() {
            if i == 3 {
                ui.separator();
            }
            let shortcut = crate::menus::UI_COMMANDS.iter().find(|c| c.id == *id).and_then(|c| c.shortcut).map(crate::menus::shortcut_text).unwrap_or_default();
            let row = ui.add(crate::own::Button::new(crate::i18n::t(label)).shortcut_text(shortcut));
            app.auto.add(&format!("header.mainMenu.{id}"), row.rect, label);
            if row.clicked() {
                chosen = Some((*id).to_string());
                ui.close();
            }
        }
    });
    if let Some(id) = chosen {
        let ctx = ui.ctx().clone();
        if id == "app.quit" {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        } else if let Err(e) = crate::menus::invoke(app, &ctx, &id, serde_json::json!({})) {
            app.ui.status = e;
        }
    }
}

/// Draws the app bar in `rect` and handles its clicks.
pub fn show(app: &mut TomaApp, ui: &mut egui::Ui, rect: Rect) {
    let t = app.tokens;
    let p = ui.painter().clone();
    // The bar is the window's frame around the islands: window colour, no line under it.
    p.rect_filled(rect, 0.0, t.app_bg);
    if app.custom_titlebar || app.integrated_titlebar {
        crate::titlebar::drag_area(ui, rect);
    }
    let cy = rect.center().y;
    // Nodalia's window controls at the left (the desktop's choice on Linux) take the bar's first
    // stretch and the right end is free; otherwise they end the bar.
    let controls_left = crate::titlebar::side(app) == Some(nodalia_theme::titlebar::Side::Left);
    let mut x = rect.min.x
        + if app.integrated_titlebar {
            nodalia_theme::titlebar::MAC_LIGHTS
        } else if controls_left {
            crate::titlebar::WIDTH + nodalia_theme::titlebar::CONTENT_GAP
        } else {
            crate::theme::ISLAND_GAP + 2.0
        };
    let square = |x: f32| Rect::from_min_size(pos2(x, cy - BUTTON / 2.0), vec2(BUTTON, BUTTON));
    main_menu(app, ui, square(x));
    x += BUTTON + 4.0;
    // Home: the Import page, which is Toma's Home screen.
    let home = square(x);
    app.auto.add("header.home", home, "Home");
    if icon_button(ui, &t, home, "home", "home", tl!("Home"), app.ui.mode == Mode::Import).on_hover_text(tl!("Home")).clicked() {
        app.ui.mode = Mode::Import;
    }
    x = home.max.x + 8.0;
    // In-window menus, when the person asked for them and the desktop has no menu bar.
    if app.ui.show_menu_bar && !app.hooks.global_menu_shown.as_ref().is_some_and(|shown| shown()) {
        let menu_rect = Rect::from_min_max(pos2(x, rect.min.y + 12.0), pos2(x + 520.0, rect.max.y - 12.0));
        let mut mu = ui.new_child(egui::UiBuilder::new().max_rect(menu_rect).layout(egui::Layout::left_to_right(egui::Align::Center)));
        mu.style_mut().visuals.widgets.inactive.weak_bg_fill = egui::Color32::TRANSPARENT;
        mu.style_mut().visuals.widgets.inactive.bg_stroke = egui::Stroke::NONE;
        mu.style_mut().visuals.override_text_color = Some(t.text_dim);
        crate::menus::menu_bar(app, &mut mu);
        x = mu.min_rect().max.x + 10.0;
    }
    // Right group, from the right: window controls, Export, the assistant, search.
    let mut rx = rect.max.x - if app.custom_titlebar && !controls_left { crate::titlebar::WIDTH + 12.0 } else { crate::theme::ISLAND_GAP + 2.0 };
    if app.custom_titlebar {
        crate::titlebar::window_controls(app, ui, rect);
    }
    // Quick Export: a popup with File Name & Location, a preset list and Export.
    let export = tl!("Export");
    let font = egui::FontId::new(13.0, egui::FontFamily::Name("medium".into()));
    let width = p.layout_no_wrap(export.into(), font.clone(), t.text).size().x + 36.0;
    let qe = Rect::from_min_size(pos2(rx - width, cy - 16.0), vec2(width, 32.0));
    rx = qe.min.x - 8.0;
    let response = ui.interact(qe, egui::Id::unique(("hdr", "quickExport")), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tl!("Quick Export")));
    let fill = if response.hovered() || app.ui.export.quick_open { t.accent.gamma_multiply(0.85) } else { t.accent };
    p.rect_filled(qe, 16.0, fill);
    if response.has_focus() {
        p.rect_stroke(qe, 16.0, egui::Stroke::new(1.5, t.focus), egui::StrokeKind::Outside);
    }
    p.text(qe.center(), egui::Align2::CENTER_CENTER, export, font, crate::theme::Tokens::ink_on(t.accent));
    app.auto.add("header.quickExport", qe, "Quick Export");
    if response.on_hover_text(tl!("Quick Export")).clicked() {
        app.ui.export.quick_open = !app.ui.export.quick_open;
        ui.ctx().data_mut(|d| d.insert_temp(egui::Id::unique("quick-export-toggled"), true));
    }
    crate::panels::export_mode::quick_export(app, ui.ctx(), pos2((qe.right() - 340.0).max(rect.min.x + 8.0), rect.max.y + 4.0));
    #[cfg(not(target_arch = "wasm32"))]
    {
        rx = app.assistant_button(ui, rx, cy, BUTTON);
    }
    // Search: the Effects panel, where effects and presets are found.
    let search = square(rx - BUTTON);
    rx = search.min.x;
    app.auto.add("header.search", search, "Search");
    if icon_button(ui, &t, search, "search", "search", tl!("Search"), false).on_hover_text(tl!("Search")).clicked() {
        app.show_panel(crate::dock::PanelKind::Effects);
    }
    let well = screens(app, ui, rect.center(), x);
    // The document's name, between Home and the screens while there is room.
    let title = title(&app.session.project.name, app.session.is_dirty());
    let right = well.min.x.min(rx) - 12.0;
    if right > x + 40.0 {
        let mut job = egui::text::LayoutJob::simple_singleline(title, egui::FontId::new(13.5, egui::FontFamily::Name("medium".into())), t.text);
        job.wrap.max_width = right - x;
        job.wrap.max_rows = 1;
        let galley = p.layout_job(job);
        p.galley(pos2(x, cy - galley.size().y / 2.0), galley, t.text);
    }
}

/// The document's name in the title bar. A project that was never named is called "Untitled" in the
/// file; here it reads in the interface's language.
fn title(name: &str, edited: bool) -> String {
    let name = if name == "Untitled" { tl!("Untitled") } else { name };
    if edited { tlf!("{name} - Edited", name = name) } else { name.to_string() }
}

#[cfg(test)]
mod tests {
    use crate::i18n::Language;

    #[test]
    fn an_unnamed_project_reads_in_the_interface_language() {
        use crate::i18n::{Language, set_current};
        set_current(Language::Es);
        let shown = (super::title("Untitled", false), super::title("Dunas", false));
        set_current(Language::En);
        assert_eq!(shown, ("Sin título".to_string(), "Dunas".to_string()));
    }

    #[test]
    fn workspace_name_uppercasing_is_turkish_aware() {
        crate::i18n::set_current(crate::i18n::Language::Tr);
        assert_eq!(crate::i18n::to_uppercase("Birleştirme"), "BİRLEŞTİRME");
        assert_eq!(crate::i18n::to_uppercase("Altyazılar ve Grafikler"), "ALTYAZILAR VE GRAFİKLER");
        crate::i18n::set_current(crate::i18n::Language::En);
        assert_eq!(crate::i18n::to_uppercase("Birleştirme"), "BIRLEŞTIRME");
    }

    #[test]
    fn the_main_menu_is_in_every_language() {
        for language in Language::ALL.into_iter().filter(|l| *l != Language::En) {
            for (label, _) in super::MAIN_MENU {
                assert_ne!(language.tr(label), label, "{language:?}");
            }
        }
    }
}

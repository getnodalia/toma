//! The loading banner: Toma's icon beside a frame of Méliès's *A Trip to the Moon* while the window gets
//! ready. The Nodalia apps share it (`nodalia-splash`).

use nodalia_splash::{Colors, Splash};
use toma_engine::autosave::Preferences;
use toma_ui_egui::i18n::Language;
use toma_ui_egui::theme::{ThemeKind, Tokens};

const BACKDROP: &[u8] = include_bytes!("../../../assets/splash/toma.jpg");
/// Who made the picture, as the banner prints it.
const CREDIT: &str = "Georges Méliès, 1902";

/// The banner in the saved theme and language, or `None` when it was switched off.
pub fn banner(ctx: &egui::Context, data_dir: Option<&std::path::Path>) -> Option<Splash> {
    let prefs = data_dir.map(|d| Preferences::load(&d.join("preferences.json"))).unwrap_or_default();
    let look = &prefs.appearance;
    if !look.loading_banner {
        return None;
    }
    let system_light = ctx.system_theme().map(|t| t == egui::Theme::Light);
    let highlight = toma_engine::settings::parse_hex(&look.highlight_color);
    let t = Tokens::for_kind(ThemeKind::from_pref(look.shown_theme(system_light))).with_appearance(highlight, look.accessible_contrast);
    let colors = Colors::new(t.app_bg, t.panel_bg, t.text, t.text_dim, t.accent, t.separator);
    // "System Language" (the default) is what the computer is set to.
    let language = Language::parse(&prefs.general.interface_language).unwrap_or_else(|| Language::from_locales(&sys_locale::get_locales().collect::<Vec<_>>()));
    let icon = crate::app_icon(data_dir).picture(256);
    let mut splash =
        Splash::new("Toma", env!("CARGO_PKG_VERSION"), colors).with_status(language.tr("Starting…")).with_backdrop_jpeg(BACKDROP).with_credit(CREDIT);
    if icon.width > 0 && icon.height > 0 {
        splash = splash.with_icon_rgba(icon.rgba, icon.width, icon.height);
    }
    splash = splash.with_home(data_dir.map(std::path::Path::to_path_buf), &["preferences.json"], language.code());
    // Preferences: keep the banner at least this long.
    if let Some(seconds) = look.loading_banner_stay.parse::<u64>().ok().filter(|s| *s > 0) {
        splash = splash.with_min_visible(std::time::Duration::from_secs(seconds.min(10)));
    }
    Some(splash)
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_banner_shows_until_it_is_switched_off() {
        let ctx = egui::Context::default();
        assert!(super::banner(&ctx, None).is_some());
        let dir = std::env::temp_dir().join(format!("toma-splash-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("preferences.json"), r#"{"appearance": {"loadingBanner": false}}"#).unwrap();
        assert!(super::banner(&ctx, Some(&dir)).is_none());
        let _ = std::fs::remove_dir_all(dir);
    }
}

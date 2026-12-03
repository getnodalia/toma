//! The Linux desktop's global menu: Toma's menus exported to the desktop's top bar through
//! `nodalia-global-menu`, the exporter every Nodalia app shares. The menus are the in-window
//! bar's ([`menu_items`]); this file maps them to the exporter's menus, and a chosen item reaches
//! the app's command inbox as a native menu's does.
//!
//! Only a registrar that pairs a menu with its window by process (Nodalix's) shows it. With any
//! other registrar, none, or one that goes away, the menus stay in (or come back to) the window.
//! Keys stay with the window: the shortcuts run as they do without a global menu.

use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use nodalia_global_menu::{Action, Entry, GlobalMenu as Exporter, Menu};
use toma_ui_egui::TomaApp;
use toma_ui_egui::menus::{MENUS, MenuItem as Item, menu_items};

/// The exporter's menus for `items`, in the in-window bar's order: the menus in [`MENUS`] order,
/// and a submenu where its first item would be.
fn menus(items: &[Item]) -> Vec<Menu> {
    fn level(items: &[&Item], depth: usize) -> Vec<Entry> {
        let mut entries = Vec::new();
        let mut subs: Vec<&str> = Vec::new();
        for it in items {
            match it.path.get(depth).map(String::as_str) {
                Some(sub) => {
                    if subs.contains(&sub) {
                        continue;
                    }
                    subs.push(sub);
                    let inner: Vec<&Item> = items.iter().copied().filter(|x| x.path.get(depth).map(String::as_str) == Some(sub)).collect();
                    entries.push(Entry::Submenu(Menu::new(toma_ui_egui::i18n::t(sub).to_string(), level(&inner, depth.saturating_add(1)))));
                }
                None => {
                    let mut action = Action::new(it.id.clone(), it.label.clone()).enabled(it.enabled);
                    if let Some(on) = it.checked {
                        action = action.checked(on);
                    }
                    entries.push(Entry::Action(action));
                }
            }
        }
        entries
    }
    MENUS
        .iter()
        .filter_map(|top| {
            let mine: Vec<&Item> = items.iter().filter(|i| i.path.first().map(String::as_str) == Some(top)).collect();
            (!mine.is_empty()).then(|| Menu::new(toma_ui_egui::i18n::t(top).to_string(), level(&mine, 1)))
        })
        .collect()
}

/// What the app keeps of the global menu.
pub struct GlobalMenu {
    /// The chosen items' command ids, for [`TomaApp::command_inbox`].
    pub commands: Receiver<String>,
    /// Takes a changed menu tree to the desktop.
    pub update: Box<dyn FnMut(&[Item])>,
    /// Whether the desktop shows the menus now (the in-window bar hides while it does).
    pub shown: Box<dyn Fn() -> bool>,
}

/// Move the items chosen in the top bar to the app's inbox.
fn forward(exporter: &Exporter, tx: &Mutex<Sender<String>>) {
    for id in exporter.take() {
        // The app gone means nothing is left to run it.
        let _ = tx.lock().unwrap_or_else(PoisonError::into_inner).send(id);
    }
}

/// Export the menus and register them with the desktop's registrar, now and whenever a registrar
/// appears. `None` (the menus stay in the window) without a session bus.
pub fn install(ctx: &egui::Context, app: &TomaApp) -> Option<GlobalMenu> {
    let (tx, commands) = channel();
    let tx = Arc::new(Mutex::new(tx));
    // The exporter's wake runs when an item is chosen, and needs the exporter to read it.
    let cell: Arc<OnceLock<Arc<Exporter>>> = Arc::new(OnceLock::new());
    let (wake_cell, wake_tx, wake_ctx) = (cell.clone(), tx.clone(), ctx.clone());
    let exporter = Arc::new(Exporter::start(&menus(&menu_items(app)), move || {
        if let Some(exporter) = wake_cell.get() {
            forward(exporter, &wake_tx);
        }
        wake_ctx.request_repaint();
    })?);
    let _ = cell.set(exporter.clone());
    let (publisher, reader) = (exporter.clone(), exporter);
    let update = Box::new(move |items: &[Item]| {
        forward(&publisher, &tx);
        publisher.update(&menus(items));
    });
    Some(GlobalMenu { commands, update, shown: Box::new(move || reader.shown()) })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: &str, label: &str, path: &[&str], enabled: bool) -> Item {
        Item { id: id.into(), label: label.into(), path: path.iter().map(|s| s.to_string()).collect(), shortcut: None, enabled, checked: Some(false) }
    }

    fn items() -> Vec<Item> {
        vec![
            item("edit.undo", "Undo", &["Edit"], true),
            item("file.new_doc", "New_Doc", &["File"], true),
            item("file.openRecent.0", "a.toma", &["File", "Open Recent"], true),
            item("file.clearRecent", "Clear", &["File", "Open Recent"], false),
            item("file.save", "Save", &["File"], true),
            item("nowhere", "Lost", &["Nowhere"], true),
        ]
    }

    #[test]
    fn menus_follow_the_in_window_bar() {
        let m = menus(&items());
        // File comes before Edit, as in the bar; a menu not in the bar is left out.
        assert_eq!(m.iter().map(|m| m.title.as_str()).collect::<Vec<_>>(), vec!["File", "Edit"]);
        // The submenu sits where its first item was, and checks are shown.
        let file = &m[0].entries;
        assert_eq!(file.len(), 3);
        assert_eq!(file[0], Entry::Action(Action::new("file.new_doc", "New_Doc").enabled(true).checked(false)));
        let Entry::Submenu(recent) = &file[1] else { panic!("Open Recent is a submenu") };
        assert_eq!(recent.entries.len(), 2);
        assert_eq!(recent.entries[1], Entry::Action(Action::new("file.clearRecent", "Clear").enabled(false).checked(false)));
        assert_eq!(file[2], Entry::Action(Action::new("file.save", "Save").enabled(true).checked(false)));
    }
}

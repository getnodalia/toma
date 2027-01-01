//! A separate project palette manager, shared by marker and clip menus.
use crate::own::Controls as _;
use crate::{
    TomaApp,
    widgets::color_picker::{self, ColorDraft},
};
use serde_json::json;
use std::sync::Arc;
use toma_project::HexColor;
#[derive(Clone, Debug)]
pub struct Draft {
    project: Arc<()>,
    editing: bool,
    old: Option<HexColor>,
    color: ColorDraft,
    name: String,
    error: String,
}
pub fn open(app: &mut TomaApp) {
    app.ui.palette_manager = Some(Draft {
        project: app.session.project_instance.clone(),
        editing: false,
        old: None,
        color: ColorDraft::new([128, 128, 128]),
        name: String::new(),
        error: String::new(),
    });
}
pub fn show(app: &mut TomaApp, ctx: &egui::Context) {
    let Some(mut draft) = app.ui.palette_manager.take() else { return };
    if !Arc::ptr_eq(&draft.project, &app.session.project_instance) {
        return;
    }
    let mut close = false;
    let title = match (draft.editing, draft.old) {
        (true, Some(_)) => tl!("Edit Custom Color"),
        (true, None) => tl!("Add Custom Color"),
        (false, _) => tl!("Project Colors"),
    };
    let shown = crate::own::Dialog::new(egui::Id::unique("palette-manager"), title).width(360.0).over().open(ctx, app.tokens, |ui| {
        if draft.editing {
            ui.label(tl!("Name"));
            let r = ui.add(crate::widgets::text_line(&mut draft.name));
            app.auto.add_response("palette.name", &r, tl!("Name"));
            color_picker::show(ui, &mut app.auto, &mut app.hooks, "paletteColor", &mut draft.color);
            ui.horizontal(|ui| {
                let r = ui.add_enabled(draft.color.value().is_some(), crate::own::Button::new(tl!("Save")));
                app.auto.add_response("palette.save", &r, tl!("Save color"));
                if r.clicked()
                    && let Some(color) = draft.color.value()
                {
                    let result = if let Some(old) = draft.old {
                        app.session.execute("colors.updateCustom", json!({"color":old,"replacement":color,"name":draft.name}))
                    } else {
                        app.session.execute("colors.addCustom", json!({"color":color,"name":draft.name}))
                    };
                    match result {
                        Ok(_) => {
                            draft.editing = false;
                            draft.color.close_native();
                            draft.error.clear();
                        }
                        Err(e) => draft.error = e.to_string(),
                    }
                }
                let r = ui.press(tl!("Cancel"));
                app.auto.add_response("palette.cancelEdit", &r, tl!("Cancel"));
                if r.clicked() {
                    draft.editing = false;
                    draft.color.close_native();
                    draft.error.clear();
                }
            });
        } else {
            let colors = app.session.project.custom_colors.clone();
            crate::own::Area::vertical().max_height(300.0).show(ui, |ui| {
                if colors.is_empty() {
                    ui.label(tl!("No saved colors"));
                }
                for color in colors.into_iter().take(64) {
                    ui.horizontal(|ui| {
                        let r = super::marker_properties::swatch(ui, color.0, false);
                        app.auto.add_response(&format!("palette.swatch.{}", color.hex()), &r, &color.hex());
                        ui.label(super::custom_colors::name(app, color));
                        let edit = ui.press(tl!("Edit"));
                        app.auto.add_response(&format!("palette.edit.{}", color.hex()), &edit, tl!("Edit color"));
                        if edit.clicked() || r.clicked() {
                            draft.old = Some(color);
                            draft.color = ColorDraft::new(color.0);
                            draft.name = app.session.project.custom_color_names.get(&color).cloned().unwrap_or_default();
                            draft.editing = true;
                            draft.error.clear();
                        }
                        let r = ui.press(tl!("Remove"));
                        app.auto.add_response(&format!("palette.remove.{}", color.hex()), &r, tl!("Remove saved color"));
                        if r.clicked()
                            && let Err(e) = app.session.execute("colors.removeCustom", json!({"color":color}))
                        {
                            draft.error = e.to_string();
                        }
                    });
                }
            });
            ui.small(tl!("Editing or removing a swatch leaves assigned colors unchanged."));
            ui.horizontal(|ui| {
                let r = ui.press("+");
                app.auto.add_response("palette.add", &r, tl!("Add custom color"));
                if r.clicked() {
                    draft.editing = true;
                    draft.old = None;
                    draft.name.clear();
                    draft.color = ColorDraft::new([128, 128, 128]);
                    draft.error.clear();
                }
                let r = ui.press(tl!("Done"));
                app.auto.add_response("palette.close", &r, tl!("Done"));
                close = r.clicked();
            });
        }
        if !draft.error.is_empty() {
            crate::widgets::dialog_error(ui, &draft.error);
        }
    });
    app.auto.add("palette.dialog", shown.rect, tl!("Project Colors"));
    if !close && !shown.closed {
        app.ui.palette_manager = Some(draft);
    }
}

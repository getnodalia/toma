/// Source, with Effect Controls behind it, beside Program, with the inspectors, the media and the
/// Timeline in view: for the tests that use several of those panels at once, whatever the built-in
/// workspaces show.
fn two_monitors(app: &mut toma_ui_egui::TomaApp) {
    use nodalia_ui::docking::{Layout, Node};
    use nodalia_ui::layout::{SplitAxis::*, SplitSize::*};
    use toma_ui_egui::dock::PanelKind::{self, *};
    let tabs = |panels: &[PanelKind]| Node::Tabs { panels: panels.to_vec(), active: 0 };
    let split = |axis, size, a, b| Node::Split { axis, size, first: Box::new(a), second: Box::new(b) };
    let monitors = split(Horizontal, Ratio(0.5), tabs(&[Source, EffectControls, AudioClipMixer, Metadata]), tabs(&[Program]));
    let top = split(Horizontal, Ratio(0.72), monitors, tabs(&[Properties, EssentialGraphics, Text]));
    let timeline = split(Horizontal, FixedSecond(108.0), tabs(&[Timeline]), tabs(&[AudioMeters]));
    let media = tabs(&[Project, MediaBrowser, Libraries, Info, Effects, Markers, History]);
    let bottom = split(Horizontal, Ratio(0.29), media, split(Horizontal, FixedFirst(48.0), tabs(&[Tools]), timeline));
    app.ui.dock = Layout { root: Some(split(Vertical, Ratio(0.57), top, bottom)), floating: vec![] };
}

/// The Editing layout with everything docked: media, the monitor and the inspectors over Tools, the
/// Timeline and the Audio Meters. For the tests of those panels, whatever the built-in workspaces
/// show.
fn classic_editing(app: &mut toma_ui_egui::TomaApp) {
    use nodalia_ui::docking::{Layout, Node};
    use nodalia_ui::layout::{SplitAxis::*, SplitSize::*};
    use toma_ui_egui::dock::PanelKind::{self, *};
    let tabs = |panels: &[PanelKind], active| Node::Tabs { panels: panels.to_vec(), active };
    let split = |axis, size, a, b| Node::Split { axis, size, first: Box::new(a), second: Box::new(b) };
    let monitors =
        split(Horizontal, Ratio(0.68), tabs(&[Source, Program], 1), tabs(&[Properties, EffectControls, EssentialGraphics, Text, AudioClipMixer, Metadata], 0));
    let top = split(Horizontal, Ratio(0.25), tabs(&[Project, Effects, MediaBrowser, Libraries, Info, Markers, History], 0), monitors);
    let timeline = split(Horizontal, FixedSecond(108.0), tabs(&[Timeline], 0), tabs(&[AudioMeters], 0));
    let bottom = split(Horizontal, FixedFirst(48.0), tabs(&[Tools], 0), timeline);
    app.ui.dock = Layout { root: Some(split(Vertical, Ratio(0.56), top, bottom)), floating: vec![] };
}

/// The grade down the whole right side, over the Program and the Timeline, for the tests that reach
/// every Color Grading section.
fn classic_color(app: &mut toma_ui_egui::TomaApp) {
    use nodalia_ui::docking::{Layout, Node};
    use nodalia_ui::layout::{SplitAxis::*, SplitSize::*};
    use toma_ui_egui::dock::PanelKind::{self, *};
    let tabs = |panels: &[PanelKind], active| Node::Tabs { panels: panels.to_vec(), active };
    let split = |axis, size, a, b| Node::Split { axis, size, first: Box::new(a), second: Box::new(b) };
    let top = split(Horizontal, Ratio(0.36), tabs(&[LumetriScopes, Source, EffectControls, Project], 0), tabs(&[Program], 0));
    let timeline = split(Horizontal, FixedSecond(108.0), tabs(&[Timeline], 0), tabs(&[AudioMeters], 0));
    let bottom = split(Horizontal, FixedFirst(48.0), tabs(&[Tools], 0), timeline);
    let left = split(Vertical, Ratio(0.58), top, bottom);
    app.ui.dock = Layout { root: Some(split(Horizontal, Ratio(0.79), left, tabs(&[LumetriColor, Effects], 0))), floating: vec![] };
}

mod assistant_ui;
mod audio51_ui;
mod audio_fx_editor_ui;
mod caption_copy_paste_ui;
mod caption_export_ui;
mod caption_list_follow_ui;
mod caption_option_drag_ui;
mod caption_properties_ui;
mod caption_razor_ui;
mod captions_font_ui;
mod chrome_ui;
mod cinema_ui;
mod clip_audio_ui;
mod clip_dialogs_ui;
mod clip_mismatch_ui;
mod clipboard_paste_ui;
mod color_ui;
mod delete_caption_tracks_ui;
mod deselect_ui;
mod dialog_buttons_ui;
mod drop_preview_ui;
mod edit_point_menu_ui;
mod engine_toast_ui;
mod escape_drag_ui;
mod essential_sound_ui;
mod export_menu_ui;
mod export_ui;
mod frame_export_ui;
mod graphics_handles_ui;
mod graphics_notice_ui;
mod graphics_templates_ui;
mod graphics_ui;
mod hot_number_ui;
mod interchange_export_ui;
mod interface_zoom_ui;
mod island_corners;
mod keyboard_ui;
mod keyframes_ui;
mod links_ui;
mod marked_playback_position;
mod marker_edit_ui;
mod mask_roundness_ui;
mod masks_ui;
mod media_ui;
mod menus_ui;
mod meters_ui;
mod mixer_ui;
mod monitor_geometry;
mod multicam_ui;
mod native_dialogs_ui;
mod native_menu_text_keys;
mod native_windows_ui;
mod nest_editing_ui;
mod nest_rendering_ui;
mod nested_ui;
mod open_from_file_manager_ui;
mod open_project_prompt_ui;
mod panels_ui;
mod par_ui;
mod perf_ui;
mod playback_clock_ui;
mod project_panel_ui;
mod properties_scroll_ui;
mod remix_ui;
mod scripted;
mod scrub_stop_ui;
mod scrub_stream_ui;
mod selection_highlight_ui;
mod sequence_tabs_ui;
mod sequence_ui;
mod settings_menus_ui;
mod settings_ui;
mod shared_docking_ui;
mod source_drag_ui;
mod source_playback_ui;
mod status_bar_ui;
mod timecode_ui;
mod timeline_drop_ui;
mod timeline_escape_ui;
mod timeline_gap_ui;
mod timeline_marquee_ui;
mod timeline_middle_pan_ui;
mod timeline_option_drag_ui;
mod timeline_ruler_menu_ui;
mod timeline_scroll_ui;
mod timeline_show_names_ui;
mod timeline_tabs_ui;
mod timeline_track_height_ui;
mod timeline_track_menu_ui;
mod timeline_transition_move_ui;
mod timeline_transition_size_ui;
mod timeline_transition_snap_ui;
mod timeline_trim_ui;
mod timeline_work_area_ui;
mod track_color_ui;
mod track_select_drag_ui;
mod transcript_ui;
mod transform_handles_ui;
mod transition_drop_ui;
mod transitions_ui;
mod translated_interface;
mod tts_ui;
mod ui_control_input;
mod ui_dock_resize;
mod ui_keyboard_focus;
mod unlink_ui;
mod view_ui;
mod voiceover_ui;
mod workspaces_ui;

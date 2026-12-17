use crate::core::layers::{KeybindEntry, LayerKind, PanelCornerMode, TextAlign, TextSpan};
use crate::core::model::{ImageFitMode, Resolution};
use crate::core::nine_slice::{CardStyle, CornerStyle, ProgressBarStyle, ProgressFillKind};
use crate::ui::app::{CanvasSelection, GrubThemeApp, SidebarTab};
use crate::ui::color_picker::{color_picker_hex_str, color_picker_rgba};
use crate::ui::i18n::{tr, Strings};
use eframe::egui;

fn hex_color_picker(ui: &mut egui::Ui, label: &str, hex: &mut String) {
    color_picker_hex_str(ui, label, label, hex);
}

fn rgba_picker(ui: &mut egui::Ui, label: &str, rgba: &mut [u8; 4]) {
    color_picker_rgba(ui, label, label, rgba);
}

pub fn show_controls(app: &mut GrubThemeApp, ui: &mut egui::Ui) {
    let s = tr(app.language);

    ui.horizontal(|ui| {
        ui.selectable_value(&mut app.sidebar_tab, SidebarTab::Layout, s.tab_layout);
        ui.selectable_value(&mut app.sidebar_tab, SidebarTab::Layers, s.tab_layers);
        ui.selectable_value(&mut app.sidebar_tab, SidebarTab::CardsAndBar, s.tab_cards);
        ui.selectable_value(&mut app.sidebar_tab, SidebarTab::Export, s.tab_export);
    });
    ui.separator();

    egui::ScrollArea::vertical()
        .auto_shrink([false; 2])
        .show(ui, |ui| match app.sidebar_tab {
            SidebarTab::Layout => show_layout_tab(app, ui, s),
            SidebarTab::Layers => show_layers_tab(app, ui, s),
            SidebarTab::CardsAndBar => show_cards_tab(app, ui, s),
            SidebarTab::Export => show_export_tab(app, ui, s),
        });
}

fn show_layout_tab(app: &mut GrubThemeApp, ui: &mut egui::Ui, s: &Strings) {
    egui::CollapsingHeader::new(s.sec_general)
        .id_salt("sec_general")
        .default_open(true)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(s.theme_name);
                ui.text_edit_singleline(&mut app.config.name);
            });
            ui.horizontal(|ui| {
                ui.label(s.title_label);
                ui.text_edit_singleline(&mut app.config.title_text);
            });
            hex_color_picker(ui, s.title_color, &mut app.config.title_color);
            let max_w = app.config.resolution.width as i32;
            let max_h = app.config.resolution.height as i32;
            ui.horizontal(|ui| {
                ui.label("left:");
                ui.add(egui::DragValue::new(&mut app.config.title_left).range(0..=max_w));
                ui.label("top:");
                ui.add(egui::DragValue::new(&mut app.config.title_top).range(0..=max_h));
            });
        });

    ui.add_space(6.0);

    egui::CollapsingHeader::new(s.sec_resolution)
        .id_salt("sec_resolution")
        .default_open(true)
        .show(ui, |ui| {
            ui.checkbox(&mut app.auto_scale_on_res_change, s.auto_scale);
            let current_label = format!(
                "{}x{}",
                app.config.resolution.width, app.config.resolution.height
            );
            let mut chosen_preset: Option<Resolution> = None;
            egui::ComboBox::from_id_salt("res_preset")
                .selected_text(current_label)
                .show_ui(ui, |ui| {
                    for (name, res) in Resolution::presets() {
                        if ui
                            .selectable_label(app.config.resolution == *res, *name)
                            .clicked()
                        {
                            chosen_preset = Some(*res);
                        }
                    }
                });
            if let Some(res) = chosen_preset {
                app.apply_resolution(res);
            }
            ui.horizontal(|ui| {
                ui.label(s.custom);
                ui.add(egui::DragValue::new(&mut app.custom_width).range(640..=7680).prefix("W "));
                ui.label("×");
                ui.add(egui::DragValue::new(&mut app.custom_height).range(480..=4320).prefix("H "));
                if ui.button(s.apply).clicked() {
                    app.apply_resolution(Resolution::new(app.custom_width, app.custom_height));
                }
            });
            if ui.button(s.import_scale_theme).clicked() {
                app.import_and_scale_theme();
            }
        });

    ui.add_space(6.0);

    egui::CollapsingHeader::new(s.sec_background)
        .id_salt("sec_background")
        .default_open(true)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                if ui.button(s.choose_image).clicked() {
                    if let Some(file) = rfd::FileDialog::new()
                        .add_filter("Images", &["png", "jpg", "jpeg", "webp"])
                        .pick_file()
                    {
                        app.config.background.source_path = Some(file);
                    }
                }
                if app.config.background.source_path.is_some() && ui.button(s.remove).clicked() {
                    app.config.background.source_path = None;
                }
            });
            if let Some(path) = &app.config.background.source_path {
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| path.display().to_string());
                ui.small(format!("{} {name}", s.selected_file));
            } else {
                ui.small(s.default_dark_bg);
            }
            ui.horizontal(|ui| {
                ui.label(s.fit_mode);
                ui.radio_value(&mut app.config.background.fit_mode, ImageFitMode::CropFill, s.crop_fill);
                ui.radio_value(&mut app.config.background.fit_mode, ImageFitMode::FitContain, s.fit_contain);
            });
            ui.add(
                egui::Slider::new(&mut app.config.background.overlay_opacity, 0.0..=0.9)
                    .text(s.darken_overlay),
            );
        });

    ui.add_space(6.0);

    egui::CollapsingHeader::new(s.sec_boot_menu)
        .id_salt("sec_boot_menu")
        .default_open(true)
        .show(ui, |ui| {
            let max_w = app.config.resolution.width as i32;
            let max_h = app.config.resolution.height as i32;
            let m = &mut app.config.boot_menu;
            egui::Grid::new("boot_menu_grid")
                .num_columns(2)
                .spacing([8.0, 4.0])
                .show(ui, |ui| {
                    ui.label("left:");
                    ui.add(egui::DragValue::new(&mut m.left).range(0..=max_w).suffix(" px"));
                    ui.end_row();
                    ui.label("top:");
                    ui.add(egui::DragValue::new(&mut m.top).range(0..=max_h).suffix(" px"));
                    ui.end_row();
                    ui.label("width:");
                    ui.add(egui::DragValue::new(&mut m.width).range(100..=app.config.resolution.width).suffix(" px"));
                    ui.end_row();
                    ui.label("height:");
                    ui.add(egui::DragValue::new(&mut m.height).range(80..=app.config.resolution.height).suffix(" px"));
                    ui.end_row();
                    ui.label("item_height:");
                    ui.add(egui::DragValue::new(&mut m.item_height).range(20..=160).suffix(" px"));
                    ui.end_row();
                    ui.label("item_spacing:");
                    ui.add(egui::DragValue::new(&mut m.item_spacing).range(0..=64).suffix(" px"));
                    ui.end_row();
                });
            ui.add_space(4.0);
            hex_color_picker(ui, s.item_color, &mut m.item_color);
            hex_color_picker(ui, s.selected_item_color, &mut m.selected_item_color);
        });

    ui.add_space(6.0);

    egui::CollapsingHeader::new(s.sec_font)
        .id_salt("sec_font")
        .default_open(false)
        .show(ui, |ui| {
            if let Some(tool) = &app.mkfont_tool {
                ui.small(format!("{} {}", s.mkfont_tool_label, tool.display()));
            } else {
                ui.colored_label(egui::Color32::from_rgb(250, 204, 21), s.mkfont_missing);
            }
            if ui.button(s.choose_font_file).clicked() {
                if let Some(file) = rfd::FileDialog::new()
                    .add_filter("Fonts", &["ttf", "otf"])
                    .pick_file()
                {
                    if let Some(stem) = file.file_stem() {
                        app.config.font.family_name = stem.to_string_lossy().to_string();
                    }
                    app.config.font.source_ttf = Some(file);
                }
            }
            if !app.system_fonts.is_empty() {
                let selected_name = app
                    .config
                    .font
                    .source_ttf
                    .as_ref()
                    .and_then(|p| p.file_name())
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| s.choose_from_system.to_string());
                egui::ComboBox::from_id_salt("sys_font_combo")
                    .selected_text(selected_name)
                    .width(200.0)
                    .show_ui(ui, |ui| {
                        for path in app.system_fonts.iter().take(120) {
                            let label = path
                                .file_name()
                                .map(|n| n.to_string_lossy().to_string())
                                .unwrap_or_default();
                            let is_sel = app.config.font.source_ttf.as_ref() == Some(path);
                            if ui.selectable_label(is_sel, &label).clicked() {
                                if let Some(stem) = path.file_stem() {
                                    app.config.font.family_name = stem.to_string_lossy().to_string();
                                }
                                app.config.font.source_ttf = Some(path.clone());
                            }
                        }
                    });
            }
            ui.add(egui::Slider::new(&mut app.config.font.size_px, 10..=72).text(s.font_size_px));
        });

    ui.add_space(6.0);

    egui::CollapsingHeader::new(s.sec_timer)
        .id_salt("sec_timer")
        .default_open(false)
        .show(ui, |ui| {
            ui.checkbox(&mut app.config.show_progress_bar, s.show_progress_bar);
            ui.horizontal(|ui| {
                ui.label("bar left:");
                ui.add(egui::DragValue::new(&mut app.config.progress_bar_left).range(0..=7680));
                ui.label("top:");
                ui.add(egui::DragValue::new(&mut app.config.progress_bar_top).range(0..=4320));
                ui.label("w:");
                ui.add(egui::DragValue::new(&mut app.config.progress_bar_width).range(60..=7680));
            });
            ui.separator();
            let t = &mut app.config.timer;
            ui.checkbox(&mut t.enabled, s.show_timer);
            ui.horizontal(|ui| {
                ui.label("left:");
                ui.add(egui::DragValue::new(&mut t.left).range(0..=7680));
                ui.label("top:");
                ui.add(egui::DragValue::new(&mut t.top).range(0..=4320));
            });
            ui.horizontal(|ui| {
                ui.label(s.timer_format);
                ui.text_edit_singleline(&mut app.config.timer_format);
            });
            hex_color_picker(ui, s.timer_color, &mut app.config.timer.text_color);
        });
}

fn show_layers_tab(app: &mut GrubThemeApp, ui: &mut egui::Ui, s: &Strings) {
    ui.horizontal_wrapped(|ui| {
        if ui.button(s.add_hud_panel).clicked() {
            app.add_default_hud();
        }
        if ui.button(s.add_image).clicked() {
            app.add_default_image();
        }
        if ui.button(s.add_text).clicked() {
            app.add_default_text();
        }
        if ui.button(s.add_keybind).clicked() {
            app.add_default_keybind();
        }
    });
    ui.separator();

    if app.config.layers.is_empty() {
        ui.weak(s.no_layers);
        return;
    }

    let mut swap_pair: Option<(usize, usize)> = None;
    let mut delete_idx: Option<usize> = None;
    let mut dup_idx: Option<usize> = None;
    let len = app.config.layers.len();

    // Display top-most layer first
    for idx in (0..len).rev() {
        let is_sel = app.selection == CanvasSelection::Layer(idx);
        ui.horizontal(|ui| {
            let vis = &mut app.config.layers[idx].visible;
            let eye = if *vis { "●" } else { "○" };
            if ui.small_button(eye).on_hover_text("Show / Hide").clicked() {
                *vis = !*vis;
            }
            let locked = &mut app.config.layers[idx].locked;
            let lock_label = if *locked { "L" } else { "U" };
            let lock_btn = egui::Button::new(
                egui::RichText::new(lock_label).color(if *locked {
                    egui::Color32::from_rgb(250, 204, 21)
                } else {
                    egui::Color32::GRAY
                }),
            )
            .small();
            if ui.add(lock_btn).on_hover_text("Lock / Unlock").clicked() {
                *locked = !*locked;
            }
            if ui
                .selectable_label(is_sel, &app.config.layers[idx].name)
                .clicked()
            {
                app.selection = CanvasSelection::Layer(idx);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button("×").on_hover_text("Delete").clicked() {
                    delete_idx = Some(idx);
                }
                if ui.small_button("+2").on_hover_text("Duplicate").clicked() {
                    dup_idx = Some(idx);
                }
                if ui.add_enabled(idx > 0, egui::Button::new("↓").small()).clicked() {
                    swap_pair = Some((idx, idx - 1));
                }
                if ui.add_enabled(idx + 1 < len, egui::Button::new("↑").small()).clicked() {
                    swap_pair = Some((idx, idx + 1));
                }
            });
        });
    }

    if let Some((a, b)) = swap_pair {
        app.config.layers.swap(a, b);
        if app.selection == CanvasSelection::Layer(a) {
            app.selection = CanvasSelection::Layer(b);
        } else if app.selection == CanvasSelection::Layer(b) {
            app.selection = CanvasSelection::Layer(a);
        }
    }
    if let Some(di) = dup_idx {
        app.duplicate_layer(di);
    }
    if let Some(d) = delete_idx {
        app.config.layers.remove(d);
        app.selection = CanvasSelection::None;
    }

    ui.separator();

    let CanvasSelection::Layer(sel_idx) = app.selection else {
        return;
    };
    if sel_idx >= app.config.layers.len() {
        return;
    }

    let mut do_align_hud = false;
    ui.strong(s.layer_props);
    {
        let layer = &mut app.config.layers[sel_idx];
        ui.horizontal(|ui| {
            ui.label(s.layer_name);
            ui.text_edit_singleline(&mut layer.name);
        });

        match &mut layer.kind {
            LayerKind::HudPanel(p) => {
                ui.horizontal(|ui| {
                    ui.label("x:");
                    ui.add(egui::DragValue::new(&mut p.x).speed(1.0));
                    ui.label("y:");
                    ui.add(egui::DragValue::new(&mut p.y).speed(1.0));
                });
                ui.horizontal(|ui| {
                    ui.label("w:");
                    ui.add(egui::DragValue::new(&mut p.w).range(16.0..=7680.0));
                    ui.label("h:");
                    ui.add(egui::DragValue::new(&mut p.h).range(16.0..=4320.0));
                });

                ui.label(s.corner_style);
                let mode_tag = match p.corner_mode {
                    PanelCornerMode::Square => 0,
                    PanelCornerMode::Rounded(_) => 1,
                    PanelCornerMode::Chamfer { .. } => 2,
                };
                let mut new_tag = mode_tag;
                ui.horizontal(|ui| {
                    ui.radio_value(&mut new_tag, 0, "Square");
                    ui.radio_value(&mut new_tag, 1, "Rounded");
                    ui.radio_value(&mut new_tag, 2, "Chamfer 45°");
                });
                if new_tag != mode_tag {
                    p.corner_mode = match new_tag {
                        0 => PanelCornerMode::Square,
                        1 => PanelCornerMode::Rounded(16.0),
                        _ => PanelCornerMode::Chamfer { tl: 20.0, tr: 20.0, br: 20.0, bl: 20.0 },
                    };
                }
                match &mut p.corner_mode {
                    PanelCornerMode::Square => {}
                    PanelCornerMode::Rounded(r) => {
                        ui.add(egui::Slider::new(r, 0.0..=160.0).text("r"));
                    }
                    PanelCornerMode::Chamfer { tl, tr, br, bl } => {
                        ui.horizontal(|ui| {
                            ui.add(egui::DragValue::new(tl).range(0.0..=160.0).prefix("TL "));
                            ui.add(egui::DragValue::new(tr).range(0.0..=160.0).prefix("TR "));
                            ui.add(egui::DragValue::new(br).range(0.0..=160.0).prefix("BR "));
                            ui.add(egui::DragValue::new(bl).range(0.0..=160.0).prefix("BL "));
                        });
                    }
                }

                rgba_picker(ui, s.fill_color, &mut p.fill_color);
                let mut has_grad = p.fill_end_color.is_some();
                if ui.checkbox(&mut has_grad, s.use_gradient).changed() {
                    p.fill_end_color = if has_grad { Some(p.fill_color) } else { None };
                }
                if let Some(end) = &mut p.fill_end_color {
                    rgba_picker(ui, "End RGBA:", end);
                }

                rgba_picker(ui, s.stroke_color, &mut p.stroke_color);
                ui.add(egui::Slider::new(&mut p.stroke_width, 0.0..=16.0).text(s.stroke_width));

                rgba_picker(ui, s.glow_label, &mut p.glow_color);
                ui.add(egui::Slider::new(&mut p.glow_radius, 0..=24).text("radius"));
                ui.add(egui::Slider::new(&mut p.glow_intensity, 0.0..=1.0).text("intensity"));

                ui.checkbox(&mut p.hud_brackets, s.hud_brackets);
                if p.hud_brackets {
                    rgba_picker(ui, "Bracket:", &mut p.bracket_color);
                    ui.add(egui::Slider::new(&mut p.bracket_len, 4.0..=80.0).text("len"));
                }
                ui.checkbox(&mut p.top_accent_bar, "Top accent bar");
                ui.checkbox(&mut p.bottom_accent_bar, "Bottom accent bar");
                if p.top_accent_bar || p.bottom_accent_bar {
                    rgba_picker(ui, "Accent:", &mut p.accent_color);
                }
            }
            LayerKind::Image(img) => {
                if ui.button(s.choose_image).clicked() {
                    if let Some(file) = rfd::FileDialog::new()
                        .add_filter("Images", &["png", "jpg", "jpeg", "webp"])
                        .pick_file()
                    {
                        img.path = Some(file);
                    }
                }
                ui.horizontal(|ui| {
                    ui.label("x:");
                    ui.add(egui::DragValue::new(&mut img.x).speed(1.0));
                    ui.label("y:");
                    ui.add(egui::DragValue::new(&mut img.y).speed(1.0));
                });
                ui.horizontal(|ui| {
                    ui.label("w:");
                    ui.add(egui::DragValue::new(&mut img.w).range(8.0..=4096.0));
                    ui.label("h:");
                    ui.add(egui::DragValue::new(&mut img.h).range(8.0..=4096.0));
                });
                ui.checkbox(&mut img.keep_aspect, s.shift_free_resize);
                ui.add(egui::Slider::new(&mut img.opacity, 0.0..=1.0).text("Opacity"));
                ui.add(egui::Slider::new(&mut img.rotation_deg, -180.0..=180.0).text(s.rotation));
                ui.horizontal(|ui| {
                    ui.checkbox(&mut img.flip_h, s.flip_h);
                    ui.checkbox(&mut img.flip_v, s.flip_v);
                });
                rgba_picker(ui, s.glow_label, &mut img.glow_color);
                ui.add(egui::Slider::new(&mut img.glow_radius, 0..=20).text("radius"));
                ui.add(egui::Slider::new(&mut img.glow_intensity, 0.0..=1.0).text("intensity"));
            }
            LayerKind::Text(t) => {
                if t.looks_like_dynamic_version_or_os() {
                    ui.colored_label(
                        egui::Color32::from_rgb(250, 204, 21),
                        s.static_text_warning,
                    );
                }
                ui.horizontal(|ui| {
                    ui.label("x:");
                    ui.add(egui::DragValue::new(&mut t.x).speed(1.0));
                    ui.label("y:");
                    ui.add(egui::DragValue::new(&mut t.y).speed(1.0));
                });
                ui.horizontal(|ui| {
                    let mut has_mw = t.max_width.is_some();
                    if ui.checkbox(&mut has_mw, s.max_width).changed() {
                        t.max_width = if has_mw { Some(600.0) } else { None };
                    }
                    if let Some(mw) = &mut t.max_width {
                        ui.add(egui::DragValue::new(mw).range(40.0..=7680.0).suffix(" px"));
                    }
                });
                ui.add(egui::Slider::new(&mut t.default_size_px, 8.0..=160.0).text("Size px"));
                ui.add(egui::Slider::new(&mut t.line_height, 0.8..=2.5).text(s.line_height));
                ui.horizontal(|ui| {
                    ui.label(s.text_align);
                    ui.radio_value(&mut t.align, TextAlign::Left, "L");
                    ui.radio_value(&mut t.align, TextAlign::Center, "C");
                    ui.radio_value(&mut t.align, TextAlign::Right, "R");
                });
                if ui.button(s.choose_font_file).clicked() {
                    if let Some(file) = rfd::FileDialog::new()
                        .add_filter("Fonts", &["ttf", "otf"])
                        .pick_file()
                    {
                        t.default_font = Some(file);
                    }
                }
                color_picker_rgba(ui, ("txt_shadow", layer.id), s.shadow_label, &mut t.shadow_color);
                if t.shadow_color[3] > 0 {
                    ui.horizontal(|ui| {
                        ui.label("dx:");
                        ui.add(egui::DragValue::new(&mut t.shadow_offset[0]).speed(0.5));
                        ui.label("dy:");
                        ui.add(egui::DragValue::new(&mut t.shadow_offset[1]).speed(0.5));
                    });
                }
                color_picker_rgba(ui, ("txt_glow", layer.id), s.glow_label, &mut t.glow_color);
                if t.glow_color[3] > 0 {
                    ui.add(egui::Slider::new(&mut t.glow_radius, 0..=12).text("radius"));
                    ui.add(egui::Slider::new(&mut t.glow_intensity, 0.0..=1.0).text("intensity"));
                }

                ui.separator();
                let span_count = t.spans.len();
                let mut span_swap: Option<(usize, usize)> = None;
                let mut span_del: Option<usize> = None;

                for (si, sp) in t.spans.iter_mut().enumerate() {
                    ui.group(|ui| {
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::TextEdit::singleline(&mut sp.text)
                                    .id_salt(("span_txt", layer.id, si))
                                    .desired_width(140.0),
                            );
                            ui.checkbox(&mut sp.bold, "B");
                            if ui.add_enabled(si > 0, egui::Button::new("↑").small()).clicked() {
                                span_swap = Some((si, si - 1));
                            }
                            if ui
                                .add_enabled(si + 1 < span_count, egui::Button::new("↓").small())
                                .clicked()
                            {
                                span_swap = Some((si, si + 1));
                            }
                            if ui
                                .add_enabled(span_count > 1, egui::Button::new("×").small())
                                .clicked()
                            {
                                span_del = Some(si);
                            }
                        });
                        color_picker_rgba(ui, ("span_col", layer.id, si), "", &mut sp.color);
                        ui.horizontal(|ui| {
                            let mut has_sz = sp.font_size_override.is_some();
                            if ui.checkbox(&mut has_sz, "px").changed() {
                                sp.font_size_override =
                                    if has_sz { Some(t.default_size_px) } else { None };
                            }
                            if let Some(sz) = &mut sp.font_size_override {
                                ui.add(egui::DragValue::new(sz).range(6.0..=200.0));
                            }
                            ui.label("ls:");
                            ui.add(
                                egui::DragValue::new(&mut sp.letter_spacing)
                                    .range(-0.2..=1.5)
                                    .speed(0.01),
                            );
                            if ui.small_button("Font...").clicked() {
                                if let Some(file) = rfd::FileDialog::new()
                                    .add_filter("Fonts", &["ttf", "otf"])
                                    .pick_file()
                                {
                                    sp.font_override = Some(file);
                                }
                            }
                            if sp.font_override.is_some() && ui.small_button("×").clicked() {
                                sp.font_override = None;
                            }
                        });
                    });
                }

                if let Some((a, b)) = span_swap {
                    t.spans.swap(a, b);
                }
                if let Some(d) = span_del {
                    t.spans.remove(d);
                }
                if ui.small_button(s.add_span).clicked() {
                    t.spans.push(TextSpan::default());
                }
            }
            LayerKind::KeybindBar(k) => {
                if ui.button(s.align_to_hud).clicked() {
                    do_align_hud = true;
                }
                ui.horizontal(|ui| {
                    ui.label("x:");
                    ui.add(egui::DragValue::new(&mut k.x).speed(1.0));
                    ui.label("y:");
                    ui.add(egui::DragValue::new(&mut k.y).speed(1.0));
                    ui.label("w:");
                    ui.add(egui::DragValue::new(&mut k.w).range(80.0..=7680.0));
                });
                ui.add(egui::Slider::new(&mut k.font_size, 10.0..=36.0).text("Font px"));
                ui.add(egui::Slider::new(&mut k.spacing, 4.0..=80.0).text("Spacing"));
                rgba_picker(ui, "Key BG:", &mut k.key_bg);
                rgba_picker(ui, "Key Border:", &mut k.key_border);
                rgba_picker(ui, "Key Text:", &mut k.key_text);
                rgba_picker(ui, "Label Text:", &mut k.label_text);
                ui.separator();
                let mut rem = None;
                for (i, item) in k.items.iter_mut().enumerate() {
                    ui.horizontal(|ui| {
                        ui.add(egui::TextEdit::singleline(&mut item.key).desired_width(60.0));
                        ui.add(egui::TextEdit::singleline(&mut item.label).desired_width(110.0));
                        if ui.small_button("×").clicked() {
                            rem = Some(i);
                        }
                    });
                }
                if let Some(i) = rem {
                    k.items.remove(i);
                }
                if ui.small_button("+ Add keybind").clicked() {
                    k.items.push(KeybindEntry {
                        key: "F1".to_string(),
                        label: "Help".to_string(),
                    });
                }
            }
        }
    }
    if do_align_hud {
        app.align_keybind_to_hud_panel(sel_idx);
    }
}

fn edit_card_style(ui: &mut egui::Ui, s: &Strings, id_prefix: &str, c: &mut CardStyle) {
    rgba_picker(ui, s.fill_color, &mut c.fill_color);
    let mut has_grad = c.fill_end_color.is_some();
    if ui.checkbox(&mut has_grad, s.use_gradient).changed() {
        c.fill_end_color = if has_grad { Some(c.fill_color) } else { None };
    }
    if let Some(end) = &mut c.fill_end_color {
        rgba_picker(ui, "End RGBA:", end);
    }
    rgba_picker(ui, s.stroke_color, &mut c.stroke_color);
    ui.add(egui::Slider::new(&mut c.stroke_width, 0.0..=8.0).text(s.stroke_width));

    let tag = match c.corner_style {
        CornerStyle::Square => 0,
        CornerStyle::Rounded(_) => 1,
        CornerStyle::Chamfer(_) => 2,
    };
    let mut new_tag = tag;
    ui.horizontal(|ui| {
        ui.push_id(id_prefix, |ui| {
            ui.radio_value(&mut new_tag, 0, "Square");
            ui.radio_value(&mut new_tag, 1, "Rounded");
            ui.radio_value(&mut new_tag, 2, "Chamfer");
        });
    });
    if new_tag != tag {
        c.corner_style = match new_tag {
            0 => CornerStyle::Square,
            1 => CornerStyle::Rounded(6.0),
            _ => CornerStyle::Chamfer(8.0),
        };
    }
    match &mut c.corner_style {
        CornerStyle::Square => {}
        CornerStyle::Rounded(r) | CornerStyle::Chamfer(r) => {
            ui.add(egui::Slider::new(r, 0.0..=30.0).text("size"));
        }
    }

    ui.checkbox(&mut c.hud_brackets, s.hud_brackets);
    if c.hud_brackets {
        rgba_picker(ui, "Bracket:", &mut c.bracket_color);
        ui.add(egui::Slider::new(&mut c.bracket_len, 4.0..=30.0).text("len"));
    }

    rgba_picker(ui, s.glow_label, &mut c.glow_color);
    ui.add(egui::Slider::new(&mut c.glow_radius, 0..=14).text("radius"));
    ui.add(egui::Slider::new(&mut c.glow_intensity, 0.0..=1.0).text("intensity"));

    ui.checkbox(&mut c.left_indicator, s.left_indicator);
    if c.left_indicator {
        rgba_picker(ui, "▶ Color:", &mut c.indicator_color);
    }

    ui.horizontal(|ui| {
        ui.label(s.right_badge);
        ui.text_edit_singleline(&mut c.right_badge);
    });
    if !c.right_badge.trim().is_empty() {
        rgba_picker(ui, "Badge text:", &mut c.badge_color);
        rgba_picker(ui, "Badge BG:", &mut c.badge_bg_color);
    }
}

fn edit_progress_bar(ui: &mut egui::Ui, s: &Strings, pb: &mut ProgressBarStyle) {
    ui.add(egui::Slider::new(&mut pb.height, 8..=64).text("Height px"));
    color_picker_rgba(ui, "pb_bar_fill", "Bar fill:", &mut pb.bar_fill);
    color_picker_rgba(ui, "pb_bar_stroke", "Bar stroke:", &mut pb.bar_stroke);

    let kind_label = match pb.prog_kind {
        ProgressFillKind::Solid => "Solid",
        ProgressFillKind::DiagonalStripes => "Diagonal Stripes",
        ProgressFillKind::Segmented => "Segmented",
        ProgressFillKind::EnergyCells => "Energy Cells",
        ProgressFillKind::SlantedEnergy => "Slanted Energy (HUD)",
        ProgressFillKind::ChevronEnergy => "Chevron Energy (>>>)",
        ProgressFillKind::PlasmaGradient => "Plasma Gradient",
    };
    egui::ComboBox::from_id_salt("pb_kind_combo")
        .selected_text(kind_label)
        .show_ui(ui, |ui| {
            ui.selectable_value(&mut pb.prog_kind, ProgressFillKind::SlantedEnergy, "Slanted Energy (HUD)");
            ui.selectable_value(&mut pb.prog_kind, ProgressFillKind::EnergyCells, "Energy Cells");
            ui.selectable_value(&mut pb.prog_kind, ProgressFillKind::ChevronEnergy, "Chevron Energy (>>>)");
            ui.selectable_value(&mut pb.prog_kind, ProgressFillKind::PlasmaGradient, "Plasma Gradient");
            ui.selectable_value(&mut pb.prog_kind, ProgressFillKind::DiagonalStripes, "Diagonal Stripes");
            ui.selectable_value(&mut pb.prog_kind, ProgressFillKind::Segmented, "Segmented");
            ui.selectable_value(&mut pb.prog_kind, ProgressFillKind::Solid, "Solid");
        });

    color_picker_rgba(ui, "pb_prog_color", "Start / Color:", &mut pb.prog_color);
    if pb.prog_kind != ProgressFillKind::Solid {
        color_picker_rgba(ui, "pb_prog_accent", "End / Accent:", &mut pb.prog_accent_color);
    }

    if matches!(
        pb.prog_kind,
        ProgressFillKind::EnergyCells
            | ProgressFillKind::SlantedEnergy
            | ProgressFillKind::ChevronEnergy
    ) {
        ui.add(egui::Slider::new(&mut pb.cell_width, 4.0..=40.0).text("Cell width"));
        ui.add(egui::Slider::new(&mut pb.cell_gap, 1.0..=20.0).text("Cell gap"));
        if matches!(
            pb.prog_kind,
            ProgressFillKind::SlantedEnergy | ProgressFillKind::ChevronEnergy
        ) {
            ui.add(egui::Slider::new(&mut pb.slant_px, 0.0..=20.0).text("Slant px"));
        }
    }

    color_picker_rgba(ui, "pb_prog_glow", s.glow_label, &mut pb.prog_glow_color);
    ui.add(egui::Slider::new(&mut pb.prog_glow_radius, 0..=10).text("radius"));
    ui.add(egui::Slider::new(&mut pb.prog_glow_intensity, 0.0..=1.0).text("intensity"));
}

fn show_cards_tab(app: &mut GrubThemeApp, ui: &mut egui::Ui, s: &Strings) {
    egui::CollapsingHeader::new(s.selected_card)
        .id_salt("sel_card_hdr")
        .default_open(true)
        .show(ui, |ui| {
            edit_card_style(ui, s, "sel", &mut app.config.selected_card);
        });
    ui.add_space(6.0);
    egui::CollapsingHeader::new(s.unselected_card)
        .id_salt("unsel_card_hdr")
        .default_open(false)
        .show(ui, |ui| {
            edit_card_style(ui, s, "unsel", &mut app.config.unselected_card);
        });
    ui.add_space(6.0);
    let max_w = app.config.resolution.width;
    let max_h = app.config.resolution.height as i32;
    egui::CollapsingHeader::new(s.progress_bar_sec)
        .id_salt("pb_hdr")
        .default_open(true)
        .show(ui, |ui| {
            ui.checkbox(&mut app.config.show_progress_bar, s.show_progress_bar);
            ui.add(
                egui::Slider::new(&mut app.config.progress_bar_width, 60..=max_w).text("Width px"),
            );
            ui.horizontal(|ui| {
                ui.label("left:");
                ui.add(egui::DragValue::new(&mut app.config.progress_bar_left).range(0..=max_w as i32));
                ui.label("top:");
                ui.add(egui::DragValue::new(&mut app.config.progress_bar_top).range(0..=max_h));
            });
            edit_progress_bar(ui, s, &mut app.config.progress_bar);
        });
}

fn show_export_tab(app: &mut GrubThemeApp, ui: &mut egui::Ui, s: &Strings) {
    ui.add_space(8.0);
    if ui
        .add_sized([ui.available_width(), 40.0], egui::Button::new(s.export_folder_btn))
        .clicked()
    {
        app.export_folder();
    }
    ui.add_space(10.0);
    if ui
        .add_sized([ui.available_width(), 40.0], egui::Button::new(s.apply_system_btn))
        .clicked()
    {
        app.open_install_dry_run();
    }
}

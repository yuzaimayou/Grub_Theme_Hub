use crate::core::exporter::parse_hex_rgb;
use crate::core::layers::LayerKind;
use crate::core::model::Resolution;
use crate::ui::app::{
    CanvasSelection, DragKind, GrubThemeApp, NineSliceTextures, PointerDrag, ResizeHandle,
};
use crate::ui::color_picker::{
    cancel_eyedropper, complete_eyedropper, format_hex_rgba, is_eyedropper_active,
};
use crate::ui::i18n::tr;
use eframe::egui::{
    self, Align2, Color32, CursorIcon, FontId, Pos2, Rect, Rounding, Sense, Stroke, Vec2,
};

// Strictly 1-line OS labels to match real GRUB2 boot_menu rendering accurately.
const MOCK_OS_ENTRIES: &[(&str, [u8; 3])] = &[
    ("Fedora Linux (6.11.4) 43 (KDE Plasma)", [60, 110, 180]),
    ("Windows Boot Manager (on /dev/nvme0n1p1)", [0, 164, 239]),
    ("UEFI Firmware Settings", [148, 163, 184]),
];

const DRAG_THRESHOLD_PX: f32 = 4.0;
const SNAP_THRESHOLD_THEME_PX: f32 = 12.0;
const HANDLE_HALF_SIZE: f32 = 5.0;
const HANDLE_HIT_RADIUS: f32 = 8.0;
const MIN_MENU_W: i32 = 160;
const MIN_MENU_H: i32 = 80;
const MIN_LAYER_SIZE: f32 = 16.0;
const TIMEOUT_TOTAL_SECS: f32 = 5.0;

pub struct CanvasTransform {
    pub canvas_rect: Rect,
    pub scale: f32,
    pub res: Resolution,
}

impl CanvasTransform {
    pub fn canvas_to_theme(&self, pos: Pos2) -> Vec2 {
        let x = ((pos.x - self.canvas_rect.min.x) / self.scale).clamp(0.0, self.res.width as f32);
        let y = ((pos.y - self.canvas_rect.min.y) / self.scale).clamp(0.0, self.res.height as f32);
        Vec2::new(x, y)
    }

    pub fn theme_to_canvas(&self, x: f32, y: f32) -> Pos2 {
        Pos2::new(
            self.canvas_rect.min.x + x * self.scale,
            self.canvas_rect.min.y + y * self.scale,
        )
    }

    pub fn theme_rect_to_canvas(&self, left: f32, top: f32, w: f32, h: f32) -> Rect {
        Rect::from_min_size(
            self.theme_to_canvas(left, top),
            Vec2::new(w * self.scale, h * self.scale),
        )
    }
}

fn hex_to_color32(hex: &str, fallback: Color32) -> Color32 {
    parse_hex_rgb(hex)
        .map(|[r, g, b]| Color32::from_rgb(r, g, b))
        .unwrap_or(fallback)
}

fn draw_nine_slice(painter: &egui::Painter, rect: Rect, ns: &NineSliceTextures, scale: f32) {
    let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
    let lw = (ns.left_w as f32 * scale).min(rect.width() * 0.5);
    let rw = (ns.right_w as f32 * scale).min(rect.width() - lw);
    let cw = (rect.width() - lw - rw).max(0.0);

    let th = (ns.top_h as f32 * scale).min(rect.height() * 0.5);
    let bh = (ns.bot_h as f32 * scale).min(rect.height() - th);
    let mh = (rect.height() - th - bh).max(0.0);

    let x0 = rect.left();
    let x1 = x0 + lw;
    let x2 = x1 + cw;
    let y0 = rect.top();
    let y1 = y0 + th;
    let y2 = y1 + mh;

    let blit = |tex: &egui::TextureHandle, x: f32, y: f32, w: f32, h: f32| {
        if w > 0.25 && h > 0.25 {
            painter.image(tex.id(), Rect::from_min_size(Pos2::new(x, y), Vec2::new(w, h)), uv, Color32::WHITE);
        }
    };

    blit(&ns.nw, x0, y0, lw, th);
    blit(&ns.n, x1, y0, cw, th);
    blit(&ns.ne, x2, y0, rw, th);
    blit(&ns.w, x0, y1, lw, mh);
    blit(&ns.c, x1, y1, cw, mh);
    blit(&ns.e, x2, y1, rw, mh);
    blit(&ns.sw, x0, y2, lw, bh);
    blit(&ns.s, x1, y2, cw, bh);
    blit(&ns.se, x2, y2, rw, bh);
}

fn handle_positions(rect: Rect) -> [(ResizeHandle, Pos2); 8] {
    [
        (ResizeHandle::Nw, rect.left_top()),
        (ResizeHandle::N, Pos2::new(rect.center().x, rect.top())),
        (ResizeHandle::Ne, rect.right_top()),
        (ResizeHandle::E, Pos2::new(rect.right(), rect.center().y)),
        (ResizeHandle::Se, rect.right_bottom()),
        (ResizeHandle::S, Pos2::new(rect.center().x, rect.bottom())),
        (ResizeHandle::Sw, rect.left_bottom()),
        (ResizeHandle::W, Pos2::new(rect.left(), rect.center().y)),
    ]
}

fn handle_cursor(handle: ResizeHandle) -> CursorIcon {
    match handle {
        ResizeHandle::N | ResizeHandle::S => CursorIcon::ResizeVertical,
        ResizeHandle::E | ResizeHandle::W => CursorIcon::ResizeHorizontal,
        ResizeHandle::Nw | ResizeHandle::Se => CursorIcon::ResizeNwSe,
        ResizeHandle::Ne | ResizeHandle::Sw => CursorIcon::ResizeNeSw,
    }
}

fn hit_test_handle(rect: Rect, pos: Pos2) -> Option<ResizeHandle> {
    for (handle, center) in handle_positions(rect) {
        if pos.distance(center) <= HANDLE_HIT_RADIUS {
            return Some(handle);
        }
    }
    None
}

fn draw_resize_handles(painter: &egui::Painter, rect: Rect) {
    let accent = Color32::from_rgb(56, 189, 248);
    painter.rect_stroke(rect, Rounding::ZERO, Stroke::new(1.5_f32, accent));
    for (_, center) in handle_positions(rect) {
        let hr = Rect::from_center_size(center, Vec2::splat(HANDLE_HALF_SIZE * 2.0));
        painter.rect_filled(hr, Rounding::same(1.5), Color32::WHITE);
        painter.rect_stroke(hr, Rounding::same(1.5), Stroke::new(1.2_f32, accent));
    }
}

fn snap_center_pos_f32(
    raw_left: f32,
    raw_top: f32,
    w: f32,
    h: f32,
    res: Resolution,
) -> (f32, f32, bool, bool) {
    let max_x = (res.width as f32 - w).max(0.0);
    let max_y = (res.height as f32 - h).max(0.0);
    let mut x = raw_left.clamp(0.0, max_x);
    let mut y = raw_top.clamp(0.0, max_y);

    let center_x = res.width as f32 / 2.0;
    let center_y = res.height as f32 / 2.0;
    let mut snapped_x = false;
    let mut snapped_y = false;

    if ((x + w / 2.0) - center_x).abs() <= SNAP_THRESHOLD_THEME_PX {
        x = (center_x - w / 2.0).clamp(0.0, max_x);
        snapped_x = true;
    }
    if ((y + h / 2.0) - center_y).abs() <= SNAP_THRESHOLD_THEME_PX {
        y = (center_y - h / 2.0).clamp(0.0, max_y);
        snapped_y = true;
    }

    (x, y, snapped_x, snapped_y)
}

fn draw_dashed_line(painter: &egui::Painter, start: Pos2, end: Pos2, color: Color32) {
    let delta = end - start;
    let len = delta.length();
    if len <= 1.0 {
        return;
    }
    let dir = delta / len;
    let mut d = 0.0_f32;
    while d < len {
        let seg_end = (d + 6.0).min(len);
        painter.line_segment([start + dir * d, start + dir * seg_end], Stroke::new(1.0_f32, color));
        d += 11.0;
    }
}

pub fn show_preview(app: &mut GrubThemeApp, ui: &mut egui::Ui) {
    let s = tr(app.language);
    let res = app.config.resolution;

    ui.horizontal_wrapped(|ui| {
        ui.heading(s.live_preview);
        ui.separator();
        ui.label(format!(
            "{}: {}x{}  |  {}: {}px",
            s.preview_res, res.width, res.height, s.preview_font, app.config.font.size_px
        ));
        ui.separator();
        if app.timeout_playing {
            if ui.button(s.stop_timeout).clicked() {
                app.timeout_playing = false;
                app.timeout_remaining = TIMEOUT_TOTAL_SECS;
            }
        } else if ui.button(s.play_timeout).clicked() {
            app.timeout_remaining = TIMEOUT_TOTAL_SECS;
            app.timeout_playing = true;
        }
        ui.separator();
        if ui.button(s.wrap_boot_menu).clicked() {
            app.wrap_boot_menu_with_hud();
        }
        ui.label(s.padding);
        ui.add(egui::DragValue::new(&mut app.wrap_padding).range(0..=200).suffix(" px"));
    });
    ui.separator();

    let available = ui.available_size();
    let target_aspect = res.width as f32 / res.height.max(1) as f32;
    let avail_aspect = available.x / available.y.max(1.0);

    let (canvas_w, canvas_h) = if avail_aspect > target_aspect {
        let h = (available.y - 16.0).max(120.0);
        (h * target_aspect, h)
    } else {
        let w = (available.x - 16.0).max(160.0);
        (w, w / target_aspect)
    };

    let (outer_rect, response) = ui.allocate_exact_size(available, Sense::click_and_drag());
    let origin = Pos2::new(
        outer_rect.center().x - canvas_w / 2.0,
        outer_rect.center().y - canvas_h / 2.0,
    );
    let canvas_rect = Rect::from_min_size(origin, Vec2::new(canvas_w, canvas_h));
    let scale = canvas_w / res.width.max(1) as f32;
    let tf = CanvasTransform { canvas_rect, scale, res };

    let menu_rect = tf.theme_rect_to_canvas(
        app.config.boot_menu.left as f32,
        app.config.boot_menu.top as f32,
        app.config.boot_menu.width as f32,
        app.config.boot_menu.height as f32,
    );
    let title_rect = tf.theme_rect_to_canvas(
        app.config.title_left as f32,
        app.config.title_top as f32,
        app.config.title_width as f32,
        app.config.title_height as f32,
    );
    let timer_rect = tf.theme_rect_to_canvas(
        app.config.timer.left as f32,
        app.config.timer.top as f32,
        app.config.timer.width as f32,
        app.config.timer.height as f32,
    );
    let pb_rect = tf.theme_rect_to_canvas(
        app.config.progress_bar_left as f32,
        app.config.progress_bar_top as f32,
        app.config.progress_bar_width as f32,
        app.config.progress_bar.height as f32,
    );

    let mut snap_x = false;
    let mut snap_y = false;

    let pointer_pos = ui.input(|i| i.pointer.interact_pos());
    let hover_pos = response.hover_pos();
    let primary_pressed =
        response.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_pressed());
    let primary_down = ui.input(|i| i.pointer.primary_down());
    let primary_released = ui.input(|i| i.pointer.primary_released());

    let eyedropper_on = is_eyedropper_active(ui.ctx());
    if eyedropper_on {
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            cancel_eyedropper(ui.ctx());
        } else if primary_pressed {
            if let Some(pos) = pointer_pos {
                if canvas_rect.contains(pos) {
                    let u = (pos.x - canvas_rect.min.x) / canvas_rect.width().max(1.0);
                    let v = (pos.y - canvas_rect.min.y) / canvas_rect.height().max(1.0);
                    let rgb = app.sample_preview_rgb(u, v);
                    complete_eyedropper(ui.ctx(), rgb);
                }
            }
        }
    }

    if !eyedropper_on && primary_pressed {
        if let Some(pos) = pointer_pos {
            let press_theme = tf.canvas_to_theme(pos);
            let mut started: Option<PointerDrag> = None;

            // 1. Selected resize handles
            match app.selection {
                CanvasSelection::ProgressBar => {
                    if app.config.show_progress_bar {
                        if let Some(handle) = hit_test_handle(pb_rect, pos) {
                            started = Some(PointerDrag {
                                press_canvas: pos,
                                press_theme,
                                active: false,
                                kind: DragKind::ResizeProgressBar {
                                    handle,
                                    orig_left: app.config.progress_bar_left,
                                    orig_top: app.config.progress_bar_top,
                                    orig_w: app.config.progress_bar_width,
                                    orig_h: app.config.progress_bar.height,
                                },
                                clicked_os_index: None,
                            });
                        }
                    }
                }
                CanvasSelection::BootMenu => {
                    if let Some(handle) = hit_test_handle(menu_rect, pos) {
                        let m = &app.config.boot_menu;
                        started = Some(PointerDrag {
                            press_canvas: pos,
                            press_theme,
                            active: false,
                            kind: DragKind::ResizeBootMenu {
                                handle,
                                orig_left: m.left,
                                orig_top: m.top,
                                orig_w: m.width,
                                orig_h: m.height,
                            },
                            clicked_os_index: None,
                        });
                    }
                }
                CanvasSelection::Layer(idx) => {
                    if let Some(layer) = app.config.layers.get(idx) {
                        if layer.visible && !layer.locked && !matches!(layer.kind, LayerKind::Text(_)) {
                            let (lx, ly, lw, lh) = layer.bounds();
                            let lr = tf.theme_rect_to_canvas(lx, ly, lw, lh);
                            if let Some(handle) = hit_test_handle(lr, pos) {
                                started = Some(PointerDrag {
                                    press_canvas: pos,
                                    press_theme,
                                    active: false,
                                    kind: DragKind::ResizeLayer {
                                        idx,
                                        handle,
                                        orig_x: lx,
                                        orig_y: ly,
                                        orig_w: lw,
                                        orig_h: lh,
                                    },
                                    clicked_os_index: None,
                                });
                            }
                        }
                    }
                }
                _ => {}
            }

            // 2. Title
            if started.is_none() && !app.config.title_text.is_empty() && title_rect.contains(pos) {
                app.selection = CanvasSelection::Title;
                started = Some(PointerDrag {
                    press_canvas: pos,
                    press_theme,
                    active: false,
                    kind: DragKind::MoveTitle {
                        orig_left: app.config.title_left,
                        orig_top: app.config.title_top,
                    },
                    clicked_os_index: None,
                });
            }

            // 3. Timer
            if started.is_none() && app.config.timer.enabled && timer_rect.contains(pos) {
                app.selection = CanvasSelection::Timer;
                started = Some(PointerDrag {
                    press_canvas: pos,
                    press_theme,
                    active: false,
                    kind: DragKind::MoveTimer {
                        orig_left: app.config.timer.left,
                        orig_top: app.config.timer.top,
                    },
                    clicked_os_index: None,
                });
            }

            // 4. Progress bar
            if started.is_none() && app.config.show_progress_bar && pb_rect.expand(4.0).contains(pos) {
                app.selection = CanvasSelection::ProgressBar;
                started = Some(PointerDrag {
                    press_canvas: pos,
                    press_theme,
                    active: false,
                    kind: DragKind::MoveProgressBar {
                        orig_left: app.config.progress_bar_left,
                        orig_top: app.config.progress_bar_top,
                    },
                    clicked_os_index: None,
                });
            }

            // 5. Boot menu
            if started.is_none() && menu_rect.contains(pos) {
                app.selection = CanvasSelection::BootMenu;
                let clicked_os = hit_test_os_entry(menu_rect, app, scale, pos);
                let m = &app.config.boot_menu;
                started = Some(PointerDrag {
                    press_canvas: pos,
                    press_theme,
                    active: false,
                    kind: DragKind::MoveBootMenu {
                        orig_left: m.left,
                        orig_top: m.top,
                    },
                    clicked_os_index: clicked_os,
                });
            }

            // 6. Parametric layers (top-most first, skipping hidden or locked layers)
            if started.is_none() {
                for idx in (0..app.config.layers.len()).rev() {
                    let layer = &app.config.layers[idx];
                    if !layer.visible || layer.locked {
                        continue;
                    }
                    let (lx, ly, lw, lh) = layer.bounds();
                    let lr = tf.theme_rect_to_canvas(lx, ly, lw, lh).expand(3.0);
                    if lr.contains(pos) {
                        let (orig_x, orig_y) = match &layer.kind {
                            LayerKind::Text(t) => (t.x, t.y),
                            _ => (lx, ly),
                        };
                        app.selection = CanvasSelection::Layer(idx);
                        started = Some(PointerDrag {
                            press_canvas: pos,
                            press_theme,
                            active: false,
                            kind: DragKind::MoveLayer { idx, orig_x, orig_y },
                            clicked_os_index: None,
                        });
                        break;
                    }
                }
            }

            if started.is_none() {
                app.selection = CanvasSelection::None;
            }
            app.pointer_drag = started;
        }
    }

    if primary_down {
        if let (Some(pos), Some(mut drag)) = (pointer_pos, app.pointer_drag) {
            if !drag.active && pos.distance(drag.press_canvas) >= DRAG_THRESHOLD_PX {
                drag.active = true;
            }
            if drag.active {
                let cur_theme = tf.canvas_to_theme(pos);
                let delta = cur_theme - drag.press_theme;
                match drag.kind {
                    DragKind::MoveBootMenu { orig_left, orig_top } => {
                        let (nx, ny, sx, sy) = snap_center_pos_f32(
                            orig_left as f32 + delta.x,
                            orig_top as f32 + delta.y,
                            app.config.boot_menu.width as f32,
                            app.config.boot_menu.height as f32,
                            res,
                        );
                        app.config.boot_menu.left = nx.round() as i32;
                        app.config.boot_menu.top = ny.round() as i32;
                        snap_x = sx;
                        snap_y = sy;
                        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
                    }
                    DragKind::ResizeBootMenu { handle, orig_left, orig_top, orig_w, orig_h } => {
                        let (nl, nt, nw, nh) = apply_resize(
                            handle,
                            orig_left,
                            orig_top,
                            orig_w as i32,
                            orig_h as i32,
                            delta.x.round() as i32,
                            delta.y.round() as i32,
                            res,
                            MIN_MENU_W,
                            MIN_MENU_H,
                        );
                        app.config.boot_menu.left = nl;
                        app.config.boot_menu.top = nt;
                        app.config.boot_menu.width = nw;
                        app.config.boot_menu.height = nh;
                        ui.ctx().set_cursor_icon(handle_cursor(handle));
                    }
                    DragKind::MoveTitle { orig_left, orig_top } => {
                        let (nx, ny, sx, sy) = snap_center_pos_f32(
                            orig_left as f32 + delta.x,
                            orig_top as f32 + delta.y,
                            app.config.title_width as f32,
                            app.config.title_height as f32,
                            res,
                        );
                        app.config.title_left = nx.round() as i32;
                        app.config.title_top = ny.round() as i32;
                        snap_x = sx;
                        snap_y = sy;
                        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
                    }
                    DragKind::MoveTimer { orig_left, orig_top } => {
                        let (nx, ny, sx, sy) = snap_center_pos_f32(
                            orig_left as f32 + delta.x,
                            orig_top as f32 + delta.y,
                            app.config.timer.width as f32,
                            app.config.timer.height as f32,
                            res,
                        );
                        app.config.timer.left = nx.round() as i32;
                        app.config.timer.top = ny.round() as i32;
                        snap_x = sx;
                        snap_y = sy;
                        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
                    }
                    DragKind::MoveProgressBar { orig_left, orig_top } => {
                        let (nx, ny, sx, sy) = snap_center_pos_f32(
                            orig_left as f32 + delta.x,
                            orig_top as f32 + delta.y,
                            app.config.progress_bar_width as f32,
                            app.config.progress_bar.height as f32,
                            res,
                        );
                        app.config.progress_bar_left = nx.round() as i32;
                        app.config.progress_bar_top = ny.round() as i32;
                        snap_x = sx;
                        snap_y = sy;
                        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
                    }
                    DragKind::ResizeProgressBar { handle, orig_left, orig_top, orig_w, orig_h } => {
                        let (nl, nt, nw, nh) = apply_resize(
                            handle,
                            orig_left,
                            orig_top,
                            orig_w as i32,
                            orig_h as i32,
                            delta.x.round() as i32,
                            delta.y.round() as i32,
                            res,
                            60,
                            8,
                        );
                        app.config.progress_bar_left = nl;
                        app.config.progress_bar_top = nt;
                        app.config.progress_bar_width = nw;
                        app.config.progress_bar.height = nh.clamp(8, 64);
                        ui.ctx().set_cursor_icon(handle_cursor(handle));
                    }
                    DragKind::MoveLayer { idx, orig_x, orig_y } => {
                        if let Some(layer) = app.config.layers.get_mut(idx) {
                            if matches!(layer.kind, LayerKind::Text(_)) {
                                let nx = (orig_x + delta.x).clamp(0.0, res.width as f32);
                                let ny = (orig_y + delta.y).clamp(0.0, res.height as f32);
                                layer.set_position(nx, ny);
                            } else {
                                let (_, _, lw, lh) = layer.bounds();
                                let (nx, ny, sx, sy) = snap_center_pos_f32(
                                    orig_x + delta.x,
                                    orig_y + delta.y,
                                    lw,
                                    lh,
                                    res,
                                );
                                layer.set_position(nx, ny);
                                snap_x = sx;
                                snap_y = sy;
                            }
                        }
                        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
                    }
                    DragKind::ResizeLayer { idx, handle, orig_x, orig_y, orig_w, orig_h } => {
                        let shift_held = ui.input(|i| i.modifiers.shift);
                        if let Some(layer) = app.config.layers.get_mut(idx) {
                            let (mut nl, mut nt, nw, mut nh) = apply_resize_f32(
                                handle,
                                orig_x,
                                orig_y,
                                orig_w,
                                orig_h,
                                delta.x,
                                delta.y,
                                res,
                                MIN_LAYER_SIZE,
                            );
                            // Lock aspect ratio on corner resize for ImageLayer unless Shift is held
                            let is_corner = matches!(
                                handle,
                                ResizeHandle::Nw | ResizeHandle::Ne | ResizeHandle::Sw | ResizeHandle::Se
                            );
                            if let LayerKind::Image(img) = &layer.kind {
                                if img.keep_aspect && is_corner && !shift_held && orig_h > 0.0 {
                                    let aspect = orig_w / orig_h;
                                    nh = (nw / aspect).max(MIN_LAYER_SIZE);
                                    if matches!(handle, ResizeHandle::Nw | ResizeHandle::Ne) {
                                        nt = (orig_y + orig_h - nh).clamp(0.0, res.height as f32);
                                    }
                                    nl = nl.clamp(0.0, (res.width as f32 - nw).max(0.0));
                                }
                            }
                            match &mut layer.kind {
                                LayerKind::HudPanel(p) => { p.x = nl; p.y = nt; p.w = nw; p.h = nh; }
                                LayerKind::Image(i) => { i.x = nl; i.y = nt; i.w = nw; i.h = nh; }
                                LayerKind::KeybindBar(k) => { k.x = nl; k.y = nt; k.w = nw; k.h = nh; }
                                LayerKind::Text(_) => {}
                            }
                        }
                        ui.ctx().set_cursor_icon(handle_cursor(handle));
                    }
                }
            }
            app.pointer_drag = Some(drag);
        }
    }

    if primary_released {
        if let Some(drag) = app.pointer_drag.take() {
            if !drag.active {
                if let Some(idx) = drag.clicked_os_index {
                    app.selected_os_index = idx;
                }
            }
        }
    }

    if app.pointer_drag.is_none() {
        if let Some(pos) = hover_pos {
            let mut set = false;
            match app.selection {
                CanvasSelection::ProgressBar => {
                    if app.config.show_progress_bar {
                        if let Some(h) = hit_test_handle(pb_rect, pos) {
                            ui.ctx().set_cursor_icon(handle_cursor(h));
                            set = true;
                        }
                    }
                }
                CanvasSelection::BootMenu => {
                    if let Some(h) = hit_test_handle(menu_rect, pos) {
                        ui.ctx().set_cursor_icon(handle_cursor(h));
                        set = true;
                    }
                }
                CanvasSelection::Layer(idx) => {
                    if let Some(layer) = app.config.layers.get(idx) {
                        if layer.visible && !matches!(layer.kind, LayerKind::Text(_)) {
                            let (lx, ly, lw, lh) = layer.bounds();
                            if let Some(h) = hit_test_handle(tf.theme_rect_to_canvas(lx, ly, lw, lh), pos) {
                                ui.ctx().set_cursor_icon(handle_cursor(h));
                                set = true;
                            }
                        }
                    }
                }
                _ => {}
            }
            if !set && canvas_rect.contains(pos) {
                ui.ctx().set_cursor_icon(CursorIcon::Default);
            }
        }
    }

    // Recompute rects after drag
    let menu_rect = tf.theme_rect_to_canvas(
        app.config.boot_menu.left as f32,
        app.config.boot_menu.top as f32,
        app.config.boot_menu.width as f32,
        app.config.boot_menu.height as f32,
    );
    let title_rect = tf.theme_rect_to_canvas(
        app.config.title_left as f32,
        app.config.title_top as f32,
        app.config.title_width as f32,
        app.config.title_height as f32,
    );
    let timer_rect = tf.theme_rect_to_canvas(
        app.config.timer.left as f32,
        app.config.timer.top as f32,
        app.config.timer.width as f32,
        app.config.timer.height as f32,
    );
    let pb_rect = tf.theme_rect_to_canvas(
        app.config.progress_bar_left as f32,
        app.config.progress_bar_top as f32,
        app.config.progress_bar_width as f32,
        app.config.progress_bar.height as f32,
    );

    let painter = ui.painter_at(outer_rect);
    let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
    painter.rect_filled(outer_rect, Rounding::ZERO, Color32::from_rgb(12, 13, 17));

    // Background
    if let Some(tex) = &app.bg_texture {
        painter.image(tex.id(), canvas_rect, uv, Color32::WHITE);
    } else {
        painter.rect_filled(canvas_rect, Rounding::ZERO, Color32::from_rgb(10, 12, 18));
    }

    // Overlay darkening
    let alpha = (app.config.background.overlay_opacity.clamp(0.0, 0.95) * 255.0).round() as u8;
    if alpha > 0 {
        painter.rect_filled(canvas_rect, Rounding::ZERO, Color32::from_rgba_unmultiplied(0, 0, 0, alpha));
    }

    // Rasterized parametric layers (exact tiny-skia output matching exported background.png)
    if let Some(ltex) = &app.layers_texture {
        painter.image(ltex.id(), canvas_rect, uv, Color32::WHITE);
    }

    painter.rect_stroke(canvas_rect, Rounding::ZERO, Stroke::new(1.0_f32, Color32::from_rgb(70, 75, 88)));

    let canvas_painter = ui.painter_at(canvas_rect);
    let font_size_scaled = (app.config.font.size_px as f32 * scale).clamp(8.0, 48.0);
    let title_font_scaled = (font_size_scaled * 1.25).clamp(10.0, 56.0);

    // Dynamic GRUB title label (if non-empty)
    if !app.config.title_text.is_empty() {
        let title_color = hex_to_color32(&app.config.title_color, Color32::WHITE);
        canvas_painter.text(
            title_rect.center(),
            Align2::CENTER_CENTER,
            &app.config.title_text,
            FontId::proportional(title_font_scaled),
            title_color,
        );
    }

    // Boot menu with real 9-slice card textures (strictly 1-line OS label)
    let m = &app.config.boot_menu;
    let item_color = hex_to_color32(&m.item_color, Color32::LIGHT_GRAY);
    let selected_color = hex_to_color32(&m.selected_item_color, Color32::WHITE);
    let item_h = m.item_height as f32 * scale;
    let item_gap = m.item_spacing as f32 * scale;
    let icon_w = m.icon_width as f32 * scale;
    let icon_h = m.icon_height as f32 * scale;
    let pad = 8.0 * scale;

    for (idx, (label, icon_rgb)) in MOCK_OS_ENTRIES.iter().enumerate() {
        let y = menu_rect.top() + pad + idx as f32 * (item_h + item_gap);
        let item_rect = Rect::from_min_size(
            Pos2::new(menu_rect.left() + pad, y),
            Vec2::new((menu_rect.width() - pad * 2.0).max(20.0), item_h),
        );
        let is_selected = idx == app.selected_os_index;

        if is_selected {
            if let Some(ns) = &app.select_ns_tex {
                let glow_pad = (app.config.selected_card.glow_radius as f32 * scale)
                    .max(0.0);
                draw_nine_slice(&canvas_painter, item_rect.expand(glow_pad), ns, scale);
            }
        } else if let Some(ns) = &app.item_ns_tex {
            let glow_pad = (app.config.unselected_card.glow_radius as f32 * scale).max(0.0);
            draw_nine_slice(&canvas_painter, item_rect.expand(glow_pad), ns, scale);
        }

        let left_inset = if is_selected && app.config.selected_card.left_indicator {
            pad + 18.0 * scale
        } else {
            pad + 4.0 * scale
        };
        let icon_center = Pos2::new(item_rect.left() + left_inset + icon_w / 2.0, item_rect.center().y);
        let radius = icon_w.min(icon_h) * 0.36;
        canvas_painter.circle_filled(
            icon_center,
            radius,
            Color32::from_rgb(icon_rgb[0], icon_rgb[1], icon_rgb[2]),
        );

        let text_pos = Pos2::new(item_rect.left() + left_inset + icon_w + 12.0 * scale, item_rect.center().y);
        canvas_painter.text(
            text_pos,
            Align2::LEFT_CENTER,
            *label,
            FontId::proportional(font_size_scaled),
            if is_selected { selected_color } else { item_color },
        );
    }

    // Styled Progress Bar using real 9-slice textures (or crisp clipped energy bar texture)
    if app.config.show_progress_bar {
        if let Some(bar_ns) = &app.bar_ns_tex {
            draw_nine_slice(&canvas_painter, pb_rect, bar_ns, scale);
        }
        let frac = (app.timeout_remaining / TIMEOUT_TOTAL_SECS).clamp(0.0, 1.0);
        if frac > 0.01 {
            if let Some(energy_tex) = &app.prog_energy_tex {
                let pad = if app.config.progress_bar.prog_glow_intensity > 0.01 {
                    app.config.progress_bar.prog_glow_radius.min(4) as f32 * scale
                } else {
                    0.0
                };
                let fill_w = (pb_rect.width() * frac).max(2.0);
                let fill_rect = Rect::from_min_size(
                    Pos2::new(pb_rect.min.x, pb_rect.min.y - pad),
                    Vec2::new(fill_w, pb_rect.height() + pad * 2.0),
                );
                let fill_uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(frac, 1.0));
                canvas_painter.image(energy_tex.id(), fill_rect, fill_uv, Color32::WHITE);
            } else if let Some(prog_ns) = &app.prog_ns_tex {
                let fill_w = (pb_rect.width() * frac).max(8.0 * scale);
                let fill_rect = Rect::from_min_size(pb_rect.min, Vec2::new(fill_w, pb_rect.height()));
                draw_nine_slice(&canvas_painter, fill_rect, prog_ns, scale);
            }
        }
    }

    // Countdown timer label
    if app.config.timer.enabled {
        let timer_color = hex_to_color32(&app.config.timer.text_color, Color32::GRAY);
        let secs = app.timeout_remaining.ceil() as i32;
        let fmt = if app.config.timer_format.trim().is_empty() {
            s.preview_timeout_text.to_string()
        } else {
            app.config.timer_format.replace("%d", &secs.to_string())
        };
        canvas_painter.text(
            timer_rect.center(),
            Align2::CENTER_CENTER,
            fmt,
            FontId::proportional((font_size_scaled * 0.92).clamp(8.0, 36.0)),
            timer_color,
        );
    }

    // Selection overlay & handles
    let accent = Color32::from_rgb(56, 189, 248);
    match app.selection {
        CanvasSelection::BootMenu => draw_resize_handles(&painter, menu_rect),
        CanvasSelection::Title => {
            painter.rect_stroke(title_rect, Rounding::same(2.0), Stroke::new(1.5_f32, accent));
        }
        CanvasSelection::Timer => {
            painter.rect_stroke(timer_rect, Rounding::same(2.0), Stroke::new(1.5_f32, accent));
        }
        CanvasSelection::ProgressBar => draw_resize_handles(&painter, pb_rect),
        CanvasSelection::Layer(idx) => {
            if let Some(layer) = app.config.layers.get(idx) {
                if layer.visible {
                    let (lx, ly, lw, lh) = layer.bounds();
                    let lr = tf.theme_rect_to_canvas(lx, ly, lw, lh);
                    if layer.locked {
                        painter.rect_stroke(
                            lr,
                            Rounding::same(2.0),
                            Stroke::new(1.2_f32, Color32::from_rgb(250, 204, 21)),
                        );
                    } else if matches!(layer.kind, LayerKind::Text(_)) {
                        painter.rect_stroke(lr, Rounding::same(2.0), Stroke::new(1.2_f32, accent));
                    } else {
                        draw_resize_handles(&painter, lr);
                    }
                }
            }
        }
        CanvasSelection::None => {}
    }

    // Center snap guides
    let guide_color = Color32::from_rgb(34, 211, 238);
    if snap_x {
        let cx = tf.theme_to_canvas(res.width as f32 / 2.0, 0.0).x;
        draw_dashed_line(&canvas_painter, Pos2::new(cx, canvas_rect.top()), Pos2::new(cx, canvas_rect.bottom()), guide_color);
    }
    if snap_y {
        let cy = tf.theme_to_canvas(0.0, res.height as f32 / 2.0).y;
        draw_dashed_line(&canvas_painter, Pos2::new(canvas_rect.left(), cy), Pos2::new(canvas_rect.right(), cy), guide_color);
    }

    // Eyedropper crosshair & live swatch popup next to cursor
    if is_eyedropper_active(ui.ctx()) {
        if let Some(pos) = hover_pos {
            if canvas_rect.contains(pos) {
                ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
                let u = (pos.x - canvas_rect.min.x) / canvas_rect.width().max(1.0);
                let v = (pos.y - canvas_rect.min.y) / canvas_rect.height().max(1.0);
                let rgb = app.sample_preview_rgb(u, v);
                let hex = format_hex_rgba([rgb[0], rgb[1], rgb[2], 255], false);
                let box_pos = Pos2::new(
                    (pos.x + 14.0).min(outer_rect.right() - 104.0),
                    (pos.y + 14.0).min(outer_rect.bottom() - 32.0),
                );
                let box_rect = Rect::from_min_size(box_pos, Vec2::new(98.0, 26.0));
                let fg_painter = ui.ctx().layer_painter(egui::LayerId::new(
                    egui::Order::Tooltip,
                    egui::Id::new("eyedropper_tooltip"),
                ));
                fg_painter.rect_filled(box_rect, Rounding::same(4.0), Color32::from_rgb(15, 23, 42));
                fg_painter.rect_stroke(box_rect, Rounding::same(4.0), Stroke::new(1.0_f32, Color32::WHITE));
                let swatch = Rect::from_min_size(box_pos + Vec2::new(4.0, 4.0), Vec2::splat(18.0));
                fg_painter.rect_filled(swatch, Rounding::same(2.0), Color32::from_rgb(rgb[0], rgb[1], rgb[2]));
                fg_painter.text(
                    Pos2::new(swatch.right() + 6.0, box_rect.center().y),
                    Align2::LEFT_CENTER,
                    hex,
                    FontId::monospace(12.0),
                    Color32::WHITE,
                );
            }
        }
    }
}

fn hit_test_os_entry(menu_rect: Rect, app: &GrubThemeApp, scale: f32, pos: Pos2) -> Option<usize> {
    let m = &app.config.boot_menu;
    let item_h = m.item_height as f32 * scale;
    let item_gap = m.item_spacing as f32 * scale;
    let pad = 8.0 * scale;
    for idx in 0..MOCK_OS_ENTRIES.len() {
        let y = menu_rect.top() + pad + idx as f32 * (item_h + item_gap);
        let item_rect = Rect::from_min_size(
            Pos2::new(menu_rect.left() + pad, y),
            Vec2::new((menu_rect.width() - pad * 2.0).max(10.0), item_h),
        );
        if item_rect.contains(pos) {
            return Some(idx);
        }
    }
    None
}

#[allow(clippy::too_many_arguments)]
fn apply_resize(
    handle: ResizeHandle,
    orig_l: i32,
    orig_t: i32,
    orig_w: i32,
    orig_h: i32,
    dx: i32,
    dy: i32,
    res: Resolution,
    min_w: i32,
    min_h: i32,
) -> (i32, i32, u32, u32) {
    let mut l = orig_l;
    let mut t = orig_t;
    let mut r = orig_l + orig_w;
    let mut b = orig_t + orig_h;
    let max_w = res.width as i32;
    let max_h = res.height as i32;
    match handle {
        ResizeHandle::W | ResizeHandle::Nw | ResizeHandle::Sw => l = (orig_l + dx).clamp(0, r - min_w),
        ResizeHandle::E | ResizeHandle::Ne | ResizeHandle::Se => r = (orig_l + orig_w + dx).clamp(l + min_w, max_w),
        _ => {}
    }
    match handle {
        ResizeHandle::N | ResizeHandle::Nw | ResizeHandle::Ne => t = (orig_t + dy).clamp(0, b - min_h),
        ResizeHandle::S | ResizeHandle::Sw | ResizeHandle::Se => b = (orig_t + orig_h + dy).clamp(t + min_h, max_h),
        _ => {}
    }
    (l, t, (r - l).max(min_w) as u32, (b - t).max(min_h) as u32)
}

#[allow(clippy::too_many_arguments)]
fn apply_resize_f32(
    handle: ResizeHandle,
    orig_l: f32,
    orig_t: f32,
    orig_w: f32,
    orig_h: f32,
    dx: f32,
    dy: f32,
    res: Resolution,
    min_size: f32,
) -> (f32, f32, f32, f32) {
    let mut l = orig_l;
    let mut t = orig_t;
    let mut r = orig_l + orig_w;
    let mut b = orig_t + orig_h;
    let max_w = res.width as f32;
    let max_h = res.height as f32;
    match handle {
        ResizeHandle::W | ResizeHandle::Nw | ResizeHandle::Sw => l = (orig_l + dx).clamp(0.0, (r - min_size).max(0.0)),
        ResizeHandle::E | ResizeHandle::Ne | ResizeHandle::Se => r = (orig_l + orig_w + dx).clamp(l + min_size, max_w),
        _ => {}
    }
    match handle {
        ResizeHandle::N | ResizeHandle::Nw | ResizeHandle::Ne => t = (orig_t + dy).clamp(0.0, (b - min_size).max(0.0)),
        ResizeHandle::S | ResizeHandle::Sw | ResizeHandle::Se => b = (orig_t + orig_h + dy).clamp(t + min_size, max_h),
        _ => {}
    }
    (l, t, (r - l).max(min_size), (b - t).max(min_size))
}

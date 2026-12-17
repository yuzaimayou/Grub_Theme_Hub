use crate::core::exporter::{export_theme_to_dir, sanitize_theme_name};
use crate::core::font_gen::{detect_mkfont_tool, scan_system_fonts};
use crate::core::image_proc::process_dynamic_image;
use crate::core::installer::{build_install_plan, is_running_as_root, InstallPlan};
use crate::core::layers::{
    rasterize_layers_onto_pixmap, HudPanelLayer, ImageLayer, KeybindBarLayer, LayerItem,
    LayerKind, PanelCornerMode, TextLayer,
};
use crate::core::model::{ImageFitMode, Resolution, ThemeConfig};
use crate::core::nine_slice::{
    generate_card_nine_slice, generate_progress_bar_nine_slice, pixmap_to_rgba_image,
    render_discrete_energy_cells, NineSliceSet, ProgressFillKind,
};
use crate::core::presets::{
    load_grubproj, preset_cyber_esports_hud, preset_minimal_clean, save_grubproj,
};
use crate::core::theme_io::parse_and_scale_theme_txt;
use crate::ui::i18n::{tr, Language};
use crate::ui::{controls, install_modal, preview};
use eframe::egui;
use image::{Rgb, RgbImage, RgbaImage};
use std::path::{Path, PathBuf};
use std::time::Instant;
use tiny_skia::Pixmap;

const PREFERRED_UI_FONT_STEMS: &[&str] = &[
    "NotoSans-Regular",
    "Inter-Regular",
    "DejaVuSans",
    "Cantarell-Regular",
    "LiberationSans-Regular",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidebarTab {
    Layout,
    Layers,
    CardsAndBar,
    Export,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CanvasSelection {
    None,
    BootMenu,
    Title,
    Timer,
    ProgressBar,
    Layer(usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResizeHandle {
    Nw,
    N,
    Ne,
    E,
    Se,
    S,
    Sw,
    W,
}

#[derive(Debug, Clone, Copy)]
pub enum DragKind {
    MoveBootMenu { orig_left: i32, orig_top: i32 },
    ResizeBootMenu {
        handle: ResizeHandle,
        orig_left: i32,
        orig_top: i32,
        orig_w: u32,
        orig_h: u32,
    },
    MoveTitle { orig_left: i32, orig_top: i32 },
    MoveTimer { orig_left: i32, orig_top: i32 },
    MoveProgressBar { orig_left: i32, orig_top: i32 },
    ResizeProgressBar {
        handle: ResizeHandle,
        orig_left: i32,
        orig_top: i32,
        orig_w: u32,
        orig_h: u32,
    },
    MoveLayer { idx: usize, orig_x: f32, orig_y: f32 },
    ResizeLayer {
        idx: usize,
        handle: ResizeHandle,
        orig_x: f32,
        orig_y: f32,
        orig_w: f32,
        orig_h: f32,
    },
}

#[derive(Debug, Clone, Copy)]
pub struct PointerDrag {
    pub press_canvas: egui::Pos2,
    pub press_theme: egui::Vec2,
    pub active: bool,
    pub kind: DragKind,
    pub clicked_os_index: Option<usize>,
}

pub struct NineSliceTextures {
    pub nw: egui::TextureHandle,
    pub n: egui::TextureHandle,
    pub ne: egui::TextureHandle,
    pub w: egui::TextureHandle,
    pub c: egui::TextureHandle,
    pub e: egui::TextureHandle,
    pub sw: egui::TextureHandle,
    pub s: egui::TextureHandle,
    pub se: egui::TextureHandle,
    pub left_w: u32,
    pub right_w: u32,
    pub top_h: u32,
    pub bot_h: u32,
}

impl NineSliceTextures {
    pub fn from_set(ctx: &egui::Context, prefix: &str, set: &NineSliceSet) -> Self {
        let load = |suffix: &str, img: &RgbaImage| {
            let ci = egui::ColorImage::from_rgba_unmultiplied(
                [img.width() as usize, img.height() as usize],
                img.as_raw(),
            );
            ctx.load_texture(format!("ns_{prefix}_{suffix}"), ci, egui::TextureOptions::LINEAR)
        };
        Self {
            nw: load("nw", &set.nw),
            n: load("n", &set.n),
            ne: load("ne", &set.ne),
            w: load("w", &set.w),
            c: load("c", &set.c),
            e: load("e", &set.e),
            sw: load("sw", &set.sw),
            s: load("s", &set.s),
            se: load("se", &set.se),
            left_w: set.nw.width(),
            right_w: set.ne.width(),
            top_h: set.nw.height(),
            bot_h: set.sw.height(),
        }
    }
}

pub struct StatusBanner {
    pub is_error: bool,
    pub message: String,
}

pub struct InstallModalState {
    pub plan: InstallPlan,
    pub execution_output: Option<Result<String, String>>,
}

pub struct GrubThemeApp {
    pub config: ThemeConfig,
    pub language: Language,
    pub sidebar_tab: SidebarTab,
    pub custom_width: u32,
    pub custom_height: u32,
    pub auto_scale_on_res_change: bool,
    pub selected_os_index: usize,
    pub selection: CanvasSelection,
    pub pointer_drag: Option<PointerDrag>,
    pub wrap_padding: u32,

    // Timeout preview playback (5s -> 0s)
    pub timeout_playing: bool,
    pub timeout_remaining: f32,
    pub timeout_last_tick: Option<Instant>,

    pub system_fonts: Vec<PathBuf>,
    pub default_font_bytes: Option<Vec<u8>>,
    pub mkfont_tool: Option<PathBuf>,
    pub running_as_root: bool,

    // Cached preview textures
    pub bg_texture: Option<egui::TextureHandle>,
    pub bg_cache_key: Option<(PathBuf, ImageFitMode, u32, u32)>,
    pub bg_rgb_cache: Option<RgbImage>,
    pub layers_texture: Option<egui::TextureHandle>,
    pub layers_cache_key: String,
    pub layers_rgba_cache: Option<RgbaImage>,
    pub item_ns_tex: Option<NineSliceTextures>,
    pub item_ns_key: String,
    pub select_ns_tex: Option<NineSliceTextures>,
    pub select_ns_key: String,
    pub bar_ns_tex: Option<NineSliceTextures>,
    pub prog_ns_tex: Option<NineSliceTextures>,
    pub prog_energy_tex: Option<egui::TextureHandle>,
    pub pb_ns_key: String,

    pub status: Option<StatusBanner>,
    pub install_modal: Option<InstallModalState>,
}

fn find_font_in_dir(dir: &Path) -> Option<PathBuf> {
    if !dir.is_dir() {
        return None;
    }
    let mut found = Vec::new();
    collect_fonts(dir, &mut found);
    pick_preferred_font(&found)
}

fn collect_fonts(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            collect_fonts(&p, out);
        } else if let Some(ext) = p.extension().and_then(|e| e.to_str()) {
            let ext = ext.to_ascii_lowercase();
            if ext == "ttf" || ext == "otf" {
                out.push(p);
            }
        }
    }
}

fn pick_preferred_font(fonts: &[PathBuf]) -> Option<PathBuf> {
    for wanted in PREFERRED_UI_FONT_STEMS {
        if let Some(p) = fonts.iter().find(|p| {
            p.file_stem()
                .and_then(|s| s.to_str())
                .map(|stem| stem.eq_ignore_ascii_case(wanted))
                .unwrap_or(false)
        }) {
            return Some(p.clone());
        }
    }
    for wanted in PREFERRED_UI_FONT_STEMS {
        let needle = wanted.to_ascii_lowercase();
        if let Some(p) = fonts.iter().find(|p| {
            p.file_stem()
                .and_then(|s| s.to_str())
                .map(|stem| stem.to_ascii_lowercase().contains(&needle))
                .unwrap_or(false)
        }) {
            return Some(p.clone());
        }
    }
    None
}

fn load_vietnamese_ui_font(ctx: &egui::Context, system_fonts: &[PathBuf]) -> Option<Vec<u8>> {
    let mut local_candidates = vec![PathBuf::from("assets/fonts")];
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            local_candidates.push(dir.join("assets/fonts"));
        }
    }

    let font_path = local_candidates
        .iter()
        .find_map(|d| find_font_in_dir(d))
        .or_else(|| pick_preferred_font(system_fonts))?;
    let bytes = std::fs::read(&font_path).ok()?;

    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        "ui_unicode_vi".to_owned(),
        egui::FontData::from_owned(bytes.clone()),
    );
    fonts
        .families
        .entry(egui::FontFamily::Proportional)
        .or_default()
        .insert(0, "ui_unicode_vi".to_owned());
    fonts
        .families
        .entry(egui::FontFamily::Monospace)
        .or_default()
        .push("ui_unicode_vi".to_owned());

    ctx.set_fonts(fonts);
    Some(bytes)
}

impl GrubThemeApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let mut config = preset_cyber_esports_hud();
        let system_fonts = scan_system_fonts();
        let mkfont_tool = detect_mkfont_tool();
        let running_as_root = is_running_as_root();

        let default_font_bytes = load_vietnamese_ui_font(&cc.egui_ctx, &system_fonts);

        if let Some(default_font) = pick_preferred_font(&system_fonts) {
            if let Some(stem) = default_font.file_stem() {
                config.font.family_name = stem.to_string_lossy().to_string();
            }
            config.font.source_ttf = Some(default_font);
        }

        Self {
            custom_width: config.resolution.width,
            custom_height: config.resolution.height,
            language: Language::Vi,
            sidebar_tab: SidebarTab::Layers,
            auto_scale_on_res_change: true,
            selected_os_index: 0,
            selection: CanvasSelection::Layer(0),
            pointer_drag: None,
            wrap_padding: 24,
            timeout_playing: false,
            timeout_remaining: 5.0,
            timeout_last_tick: None,
            system_fonts,
            default_font_bytes,
            mkfont_tool,
            running_as_root,
            bg_texture: None,
            bg_cache_key: None,
            bg_rgb_cache: None,
            layers_texture: None,
            layers_cache_key: String::new(),
            layers_rgba_cache: None,
            item_ns_tex: None,
            item_ns_key: String::new(),
            select_ns_tex: None,
            select_ns_key: String::new(),
            bar_ns_tex: None,
            prog_ns_tex: None,
            prog_energy_tex: None,
            pb_ns_key: String::new(),
            status: None,
            install_modal: None,
            config,
        }
    }

    pub fn next_layer_id(&self) -> u64 {
        self.config.layers.iter().map(|l| l.id).max().unwrap_or(0) + 1
    }

    pub fn add_layer(&mut self, name: &str, kind: LayerKind) {
        let id = self.next_layer_id();
        self.config.layers.push(LayerItem {
            id,
            name: format!("{name} {id}"),
            visible: true,
            locked: false,
            kind,
        });
        self.selection = CanvasSelection::Layer(self.config.layers.len() - 1);
    }

    pub fn duplicate_layer(&mut self, idx: usize) {
        if let Some(orig) = self.config.layers.get(idx).cloned() {
            let new_id = self.next_layer_id();
            let copy = orig.duplicate(new_id);
            let insert_at = idx + 1;
            self.config.layers.insert(insert_at, copy);
            self.selection = CanvasSelection::Layer(insert_at);
        }
    }

    pub fn wrap_boot_menu_with_hud(&mut self) {
        let pad = self.wrap_padding as f32;
        let m = &self.config.boot_menu;
        let max_w = self.config.resolution.width as f32;
        let max_h = self.config.resolution.height as f32;
        let x = (m.left as f32 - pad).max(0.0);
        let y = (m.top as f32 - pad).max(0.0);
        let r = (m.left as f32 + m.width as f32 + pad).min(max_w);
        let b = (m.top as f32 + m.height as f32 + pad).min(max_h);
        let id = self.next_layer_id();
        let panel = HudPanelLayer {
            x,
            y,
            w: (r - x).max(40.0),
            h: (b - y).max(40.0),
            corner_mode: PanelCornerMode::Chamfer {
                tl: 16.0,
                tr: 16.0,
                br: 16.0,
                bl: 16.0,
            },
            ..HudPanelLayer::default()
        };
        self.config.layers.insert(
            0,
            LayerItem {
                id,
                name: format!("HUD Frame {id}"),
                visible: true,
                locked: false,
                kind: LayerKind::HudPanel(panel),
            },
        );
        self.selection = CanvasSelection::Layer(0);
    }

    pub fn align_keybind_to_hud_panel(&mut self, layer_idx: usize) {
        let hud_bounds = self.config.layers.iter().find_map(|l| match &l.kind {
            LayerKind::HudPanel(p) if l.visible => Some((p.x, p.y, p.w, p.h)),
            _ => None,
        });
        let Some((hx, hy, hw, hh)) = hud_bounds else {
            return;
        };
        if let Some(layer) = self.config.layers.get_mut(layer_idx) {
            if let LayerKind::KeybindBar(k) = &mut layer.kind {
                k.x = hx + 20.0;
                k.w = (hw - 40.0).max(120.0);
                k.y = hy + hh - k.h - 14.0;
            }
        }
    }

    pub fn add_default_hud(&mut self) {
        self.add_layer("HUD Panel", LayerKind::HudPanel(HudPanelLayer::default()));
    }

    pub fn add_default_image(&mut self) {
        let mut img = ImageLayer::default();
        if let Some(file) = rfd::FileDialog::new()
            .add_filter("Images", &["png", "jpg", "jpeg", "webp"])
            .pick_file()
        {
            img.path = Some(file);
        }
        self.add_layer("Image", LayerKind::Image(img));
    }

    pub fn add_default_text(&mut self) {
        self.add_layer("Text", LayerKind::Text(TextLayer::default()));
    }

    pub fn add_default_keybind(&mut self) {
        self.add_layer("Keybind Bar", LayerKind::KeybindBar(KeybindBarLayer::default()));
        let idx = self.config.layers.len() - 1;
        self.align_keybind_to_hud_panel(idx);
    }

    pub fn apply_preset(&mut self, mut preset: ThemeConfig) {
        let target = self.config.resolution;
        if preset.resolution != target {
            preset = preset.scale_to(target);
        }
        preset.font.source_ttf = self.config.font.source_ttf.clone();
        preset.font.family_name = self.config.font.family_name.clone();
        preset.background.source_path = self.config.background.source_path.clone();
        self.config = preset;
        self.selection = if self.config.layers.is_empty() {
            CanvasSelection::BootMenu
        } else {
            CanvasSelection::Layer(0)
        };
    }

    pub fn save_project(&mut self) {
        let s = tr(self.language);
        let Some(file) = rfd::FileDialog::new()
            .set_file_name(format!("{}.grubproj", sanitize_theme_name(&self.config.name)))
            .add_filter("GRUB Theme Project", &["grubproj"])
            .save_file()
        else {
            return;
        };
        match save_grubproj(&self.config, &file) {
            Ok(()) => {
                self.status = Some(StatusBanner {
                    is_error: false,
                    message: format!("{} {}", s.msg_saved_prefix, file.display()),
                });
            }
            Err(e) => {
                self.status = Some(StatusBanner {
                    is_error: true,
                    message: format!("{} {e}", s.err_export_failed),
                });
            }
        }
    }

    pub fn load_project(&mut self) {
        let s = tr(self.language);
        let Some(file) = rfd::FileDialog::new()
            .add_filter("GRUB Theme Project", &["grubproj", "json"])
            .pick_file()
        else {
            return;
        };
        match load_grubproj(&file) {
            Ok(cfg) => {
                self.custom_width = cfg.resolution.width;
                self.custom_height = cfg.resolution.height;
                self.config = cfg;
                self.selection = CanvasSelection::BootMenu;
                self.status = Some(StatusBanner {
                    is_error: false,
                    message: format!("{} {}", s.msg_loaded_prefix, file.display()),
                });
            }
            Err(e) => {
                self.status = Some(StatusBanner {
                    is_error: true,
                    message: format!("{} {e}", s.err_read_file),
                });
            }
        }
    }

    /// Samples the exact composited RGB pixel (background + darkening overlay + layers)
    /// at normalized coordinates `(u, v)` in `0.0..=1.0`.
    pub fn sample_preview_rgb(&self, u: f32, v: f32) -> [u8; 3] {
        let u = u.clamp(0.0, 1.0);
        let v = v.clamp(0.0, 1.0);
        let base = if let Some(bg) = &self.bg_rgb_cache {
            let x = ((u * (bg.width().saturating_sub(1)) as f32).round() as u32).min(bg.width() - 1);
            let y = ((v * (bg.height().saturating_sub(1)) as f32).round() as u32).min(bg.height() - 1);
            bg.get_pixel(x, y).0
        } else {
            Rgb([10, 12, 18]).0
        };
        let dark = 1.0 - self.config.background.overlay_opacity.clamp(0.0, 0.95);
        let mut r = base[0] as f32 * dark;
        let mut g = base[1] as f32 * dark;
        let mut b = base[2] as f32 * dark;

        if let Some(layer_img) = &self.layers_rgba_cache {
            let x = ((u * (layer_img.width().saturating_sub(1)) as f32).round() as u32)
                .min(layer_img.width() - 1);
            let y = ((v * (layer_img.height().saturating_sub(1)) as f32).round() as u32)
                .min(layer_img.height() - 1);
            let lp = layer_img.get_pixel(x, y).0;
            let a = lp[3] as f32 / 255.0;
            r = lp[0] as f32 * a + r * (1.0 - a);
            g = lp[1] as f32 * a + g * (1.0 - a);
            b = lp[2] as f32 * a + b * (1.0 - a);
        }

        [
            r.round().clamp(0.0, 255.0) as u8,
            g.round().clamp(0.0, 255.0) as u8,
            b.round().clamp(0.0, 255.0) as u8,
        ]
    }

    pub fn apply_resolution(&mut self, target: Resolution) {
        let s = tr(self.language);
        if target.width < 640 || target.height < 480 {
            self.status = Some(StatusBanner {
                is_error: true,
                message: s.err_min_resolution.to_string(),
            });
            return;
        }
        if self.auto_scale_on_res_change {
            self.config = self.config.scale_to(target);
        } else {
            self.config.resolution = target;
        }
        self.custom_width = target.width;
        self.custom_height = target.height;
    }

    pub fn refresh_textures_if_needed(&mut self, ctx: &egui::Context) {
        // 1. Background image texture
        let aspect =
            self.config.resolution.width as f32 / self.config.resolution.height.max(1) as f32;
        let prev_w = self.config.resolution.width.min(1280);
        let prev_h = ((prev_w as f32) / aspect).round().max(1.0) as u32;

        if let Some(path) = self.config.background.source_path.clone() {
            let key = (path.clone(), self.config.background.fit_mode, prev_w, prev_h);
            if self.bg_cache_key.as_ref() != Some(&key) {
                let s = tr(self.language);
                match image::open(&path) {
                    Ok(img) => {
                        let rgb = process_dynamic_image(
                            &img,
                            Resolution::new(prev_w, prev_h),
                            self.config.background.fit_mode,
                            0.0,
                        );
                        let ci = egui::ColorImage::from_rgb(
                            [rgb.width() as usize, rgb.height() as usize],
                            rgb.as_raw(),
                        );
                        self.bg_rgb_cache = Some(rgb);
                        self.bg_texture = Some(ctx.load_texture(
                            "grub_bg_preview",
                            ci,
                            egui::TextureOptions::LINEAR,
                        ));
                        self.bg_cache_key = Some(key);
                    }
                    Err(e) => {
                        self.bg_texture = None;
                        self.bg_cache_key = None;
                        self.bg_rgb_cache = None;
                        self.status = Some(StatusBanner {
                            is_error: true,
                            message: format!("{} {e}", s.err_read_bg),
                        });
                    }
                }
            }
        } else {
            self.bg_texture = None;
            self.bg_cache_key = None;
            self.bg_rgb_cache = None;
        }

        // 2. Parametric layers overlay texture (rendered with tiny-skia at preview resolution)
        let layers_key = format!(
            "{}x{}|{}",
            prev_w,
            prev_h,
            serde_json::to_string(&self.config.layers).unwrap_or_default()
        );
        if self.layers_cache_key != layers_key {
            self.layers_cache_key = layers_key;
            if self.config.layers.iter().any(|l| l.visible) {
                let s = prev_w as f64 / self.config.resolution.width.max(1) as f64;
                let scaled_layers: Vec<LayerItem> =
                    self.config.layers.iter().map(|l| l.scale_by(s, s, s)).collect();
                if let Some(mut pm) = Pixmap::new(prev_w, prev_h) {
                    rasterize_layers_onto_pixmap(
                        &mut pm,
                        &scaled_layers,
                        self.default_font_bytes.as_deref(),
                    );
                    let rgba = pixmap_to_rgba_image(&pm);
                    let ci = egui::ColorImage::from_rgba_unmultiplied(
                        [rgba.width() as usize, rgba.height() as usize],
                        rgba.as_raw(),
                    );
                    self.layers_rgba_cache = Some(rgba);
                    self.layers_texture = Some(ctx.load_texture(
                        "grub_layers_preview",
                        ci,
                        egui::TextureOptions::LINEAR,
                    ));
                }
            } else {
                self.layers_texture = None;
                self.layers_rgba_cache = None;
            }
        }

        let font_ref = self.default_font_bytes.as_deref();

        // 3. Unselected card 9-slice
        let item_key = format!(
            "{}|{}",
            self.config.boot_menu.item_height,
            serde_json::to_string(&self.config.unselected_card).unwrap_or_default()
        );
        if self.item_ns_key != item_key {
            self.item_ns_key = item_key;
            let set = generate_card_nine_slice(
                &self.config.unselected_card,
                self.config.boot_menu.item_height,
                font_ref,
            );
            self.item_ns_tex = Some(NineSliceTextures::from_set(ctx, "item", &set));
        }

        // 4. Selected card 9-slice
        let sel_key = format!(
            "{}|{}",
            self.config.boot_menu.item_height,
            serde_json::to_string(&self.config.selected_card).unwrap_or_default()
        );
        if self.select_ns_key != sel_key {
            self.select_ns_key = sel_key;
            let set = generate_card_nine_slice(
                &self.config.selected_card,
                self.config.boot_menu.item_height,
                font_ref,
            );
            self.select_ns_tex = Some(NineSliceTextures::from_set(ctx, "select", &set));
        }

        // 5. Progress bar 9-slices + full-width crisp energy texture for discrete modes
        let pb_key = format!(
            "{}|{}",
            self.config.progress_bar_width,
            serde_json::to_string(&self.config.progress_bar).unwrap_or_default()
        );
        if self.pb_ns_key != pb_key {
            self.pb_ns_key = pb_key;
            let (bar_set, prog_set) = generate_progress_bar_nine_slice(&self.config.progress_bar);
            self.bar_ns_tex = Some(NineSliceTextures::from_set(ctx, "bar", &bar_set));
            self.prog_ns_tex = Some(NineSliceTextures::from_set(ctx, "prog", &prog_set));

            let is_discrete = matches!(
                self.config.progress_bar.prog_kind,
                ProgressFillKind::EnergyCells
                    | ProgressFillKind::SlantedEnergy
                    | ProgressFillKind::ChevronEnergy
            );
            if is_discrete {
                let w = self.config.progress_bar_width.clamp(40, 2400);
                let h = self.config.progress_bar.height.clamp(8, 64);
                let pad = if self.config.progress_bar.prog_glow_intensity > 0.01 {
                    self.config.progress_bar.prog_glow_radius.min(4)
                } else {
                    0
                };
                if let Some(mut pm) = Pixmap::new(w, h + pad * 2) {
                    let iy = pad as f32 + 3.0;
                    let ih = (h as f32 - 6.0).max(2.0);
                    render_discrete_energy_cells(
                        &mut pm,
                        &self.config.progress_bar,
                        4.0,
                        iy,
                        (w as f32 - 8.0).max(4.0),
                        ih,
                    );
                    let rgba = pixmap_to_rgba_image(&pm);
                    let ci = egui::ColorImage::from_rgba_unmultiplied(
                        [rgba.width() as usize, rgba.height() as usize],
                        rgba.as_raw(),
                    );
                    self.prog_energy_tex = Some(ctx.load_texture(
                        "pb_energy_full",
                        ci,
                        egui::TextureOptions::LINEAR,
                    ));
                }
            } else {
                self.prog_energy_tex = None;
            }
        }
    }

    pub fn import_and_scale_theme(&mut self) {
        let s = tr(self.language);
        let Some(file) = rfd::FileDialog::new()
            .add_filter("GRUB2 theme", &["txt"])
            .pick_file()
        else {
            return;
        };
        match std::fs::read_to_string(&file) {
            Ok(content) => {
                match parse_and_scale_theme_txt(
                    &content,
                    Resolution::FHD_1080P,
                    self.config.resolution,
                ) {
                    Ok(mut scaled) => {
                        scaled.name = self.config.name.clone();
                        scaled.background = self.config.background.clone();
                        scaled.font.source_ttf = self.config.font.source_ttf.clone();
                        scaled.layers = self.config.layers.clone();
                        scaled.unselected_card = self.config.unselected_card.clone();
                        scaled.selected_card = self.config.selected_card.clone();
                        scaled.progress_bar = self.config.progress_bar.clone();
                        self.config = scaled;
                        self.status = Some(StatusBanner {
                            is_error: false,
                            message: format!(
                                "{} {} -> {}x{}",
                                s.msg_imported_prefix,
                                file.display(),
                                self.config.resolution.width,
                                self.config.resolution.height
                            ),
                        });
                    }
                    Err(e) => {
                        self.status = Some(StatusBanner {
                            is_error: true,
                            message: format!("{} {e}", s.err_parse_theme),
                        });
                    }
                }
            }
            Err(e) => {
                self.status = Some(StatusBanner {
                    is_error: true,
                    message: format!("{} {e}", s.err_read_file),
                });
            }
        }
    }

    pub fn export_folder(&mut self) {
        let s = tr(self.language);
        let Some(parent) = rfd::FileDialog::new().pick_folder() else {
            return;
        };
        let safe_name = sanitize_theme_name(&self.config.name);
        let target_dir = parent.join(&safe_name);

        match export_theme_to_dir(&self.config, &target_dir) {
            Ok(report) => {
                let mut msg = format!("{} {}", s.msg_exported_prefix, report.output_dir.display());
                if !report.warnings.is_empty() {
                    msg.push_str(&format!("\n{}\n- ", s.warnings_header));
                    msg.push_str(&report.warnings.join("\n- "));
                }
                self.status = Some(StatusBanner {
                    is_error: false,
                    message: msg,
                });
            }
            Err(e) => {
                self.status = Some(StatusBanner {
                    is_error: true,
                    message: format!("{} {e}", s.err_export_failed),
                });
            }
        }
    }

    pub fn open_install_dry_run(&mut self) {
        let s = tr(self.language);
        match build_install_plan(&self.config) {
            Ok(plan) => {
                self.install_modal = Some(InstallModalState {
                    plan,
                    execution_output: None,
                });
            }
            Err(e) => {
                self.status = Some(StatusBanner {
                    is_error: true,
                    message: format!("{} {e}", s.err_dry_run_failed),
                });
            }
        }
    }
}

impl eframe::App for GrubThemeApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Advance timeout preview playback
        if self.timeout_playing {
            let now = Instant::now();
            if let Some(last) = self.timeout_last_tick {
                let dt = (now - last).as_secs_f32();
                self.timeout_remaining -= dt;
                if self.timeout_remaining <= 0.0 {
                    self.timeout_remaining = 0.0;
                    self.timeout_playing = false;
                }
            }
            self.timeout_last_tick = Some(now);
            ctx.request_repaint();
        } else {
            self.timeout_last_tick = None;
        }

        self.refresh_textures_if_needed(ctx);
        let s = tr(self.language);

        let mut apply_minimal = false;
        let mut apply_cyber = false;
        let mut do_save = false;
        let mut do_load = false;

        egui::TopBottomPanel::top("top_bar").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.heading(s.app_title);
                ui.separator();
                ui.label(s.preset_menu);
                if ui.button("Minimal Clean").clicked() {
                    apply_minimal = true;
                }
                if ui.button("Cyber Esports HUD").clicked() {
                    apply_cyber = true;
                }
                ui.separator();
                if ui.button(s.save_project).clicked() {
                    do_save = true;
                }
                if ui.button(s.load_project).clicked() {
                    do_load = true;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.selectable_value(&mut self.language, Language::En, "EN");
                    ui.label("/");
                    ui.selectable_value(&mut self.language, Language::Vi, "VI");
                });
            });
        });

        if apply_minimal {
            self.apply_preset(preset_minimal_clean());
        }
        if apply_cyber {
            self.apply_preset(preset_cyber_esports_hud());
        }
        if do_save {
            self.save_project();
        }
        if do_load {
            self.load_project();
        }

        let s = tr(self.language);
        if self.running_as_root {
            egui::TopBottomPanel::top("root_warning").show(ctx, |ui| {
                ui.colored_label(egui::Color32::from_rgb(248, 113, 113), s.root_warning);
            });
        }

        if let Some(banner) = &self.status {
            let mut dismiss = false;
            let close_text = tr(self.language).close;
            egui::TopBottomPanel::bottom("status_bar").show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    let color = if banner.is_error {
                        egui::Color32::from_rgb(248, 113, 113)
                    } else {
                        egui::Color32::from_rgb(74, 222, 128)
                    };
                    ui.colored_label(color, &banner.message);
                    if ui.small_button(close_text).clicked() {
                        dismiss = true;
                    }
                });
            });
            if dismiss {
                self.status = None;
            }
        }

        egui::SidePanel::left("controls_panel")
            .resizable(true)
            .default_width(360.0)
            .min_width(300.0)
            .max_width(520.0)
            .show(ctx, |ui| {
                controls::show_controls(self, ui);
            });

        egui::CentralPanel::default().show(ctx, |ui| {
            preview::show_preview(self, ui);
        });

        install_modal::show_install_modal(self, ctx);
    }
}

use crate::core::layers::LayerItem;
use crate::core::nine_slice::{CardStyle, ProgressBarStyle};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Target screen resolution for the GRUB2 theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Resolution {
    pub width: u32,
    pub height: u32,
}

impl Resolution {
    pub const FHD_1080P: Self = Self { width: 1920, height: 1080 };
    pub const QHD_1440P: Self = Self { width: 2560, height: 1440 };
    pub const WQXGA_1600P: Self = Self { width: 2560, height: 1600 };
    pub const UHD_4K: Self = Self { width: 3840, height: 2160 };

    pub fn new(width: u32, height: u32) -> Self {
        Self { width, height }
    }

    pub fn presets() -> &'static [(&'static str, Resolution)] {
        &[
            ("1920x1080 (FHD)", Self::FHD_1080P),
            ("2560x1440 (QHD)", Self::QHD_1440P),
            ("2560x1600 (16:10)", Self::WQXGA_1600P),
            ("3840x2160 (4K UHD)", Self::UHD_4K),
        ]
    }
}

impl Default for Resolution {
    fn default() -> Self {
        Self::FHD_1080P
    }
}

/// How the background image is fitted to the target resolution.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ImageFitMode {
    /// Crop to fill the entire target resolution without distortion (`resize_to_fill`).
    CropFill,
    /// Scale to fit inside the target resolution, letterboxing with black if needed.
    FitContain,
}

impl Default for ImageFitMode {
    fn default() -> Self {
        Self::CropFill
    }
}

/// Background image settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BackgroundConfig {
    pub source_path: Option<PathBuf>,
    pub fit_mode: ImageFitMode,
    /// Darkening overlay opacity in range `0.0..=0.9` so text remains readable.
    pub overlay_opacity: f32,
}

impl Default for BackgroundConfig {
    fn default() -> Self {
        Self {
            source_path: None,
            fit_mode: ImageFitMode::CropFill,
            overlay_opacity: 0.35,
        }
    }
}

/// Configuration for the GRUB2 `+ boot_menu` component.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BootMenuConfig {
    pub left: i32,
    pub top: i32,
    pub width: u32,
    pub height: u32,
    pub item_height: u32,
    pub item_spacing: u32,
    pub icon_width: u32,
    pub icon_height: u32,
    pub item_color: String,
    pub selected_item_color: String,
    pub selected_item_bg_color: String,
}

impl Default for BootMenuConfig {
    fn default() -> Self {
        Self {
            left: 560,
            top: 340,
            width: 800,
            height: 400,
            item_height: 40,
            item_spacing: 8,
            icon_width: 32,
            icon_height: 32,
            item_color: "#cccccc".to_string(),
            selected_item_color: "#ffffff".to_string(),
            selected_item_bg_color: "#3b82f6".to_string(),
        }
    }
}

/// Font settings for the GRUB2 theme.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FontConfig {
    pub source_ttf: Option<PathBuf>,
    pub family_name: String,
    pub size_px: u32,
}

impl Default for FontConfig {
    fn default() -> Self {
        Self {
            source_ttf: None,
            family_name: "DejaVu Sans".to_string(),
            size_px: 18,
        }
    }
}

impl FontConfig {
    /// Returns the `.pf2` filename that GRUB2 expects in `theme.txt`.
    pub fn pf2_filename(&self) -> String {
        let sanitized: String = self
            .family_name
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect();
        format!("{}_{}.pf2", sanitized.to_lowercase(), self.size_px)
    }

    /// Returns the GRUB2 font identifier string (e.g. `"DejaVu Sans Regular 18"`).
    pub fn grub_font_spec(&self) -> String {
        format!("{} Regular {}", self.family_name, self.size_px)
    }
}

/// Countdown timer / progress label settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimerConfig {
    pub enabled: bool,
    pub left: i32,
    pub top: i32,
    pub width: u32,
    pub height: u32,
    pub text_color: String,
}

impl Default for TimerConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            left: 560,
            top: 780,
            width: 800,
            height: 32,
            text_color: "#aaaaaa".to_string(),
        }
    }
}

/// Kind of vector shape drawn on the non-destructive background overlay layer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ShapeKind {
    Rect,
    RoundedRect,
    Line,
}

/// Non-destructive vector shape stored in target resolution coordinates.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CanvasShape {
    pub kind: ShapeKind,
    pub x: f32,
    pub y: f32,
    /// For `Line`, `w` and `h` represent `dx` and `dy` from `(x, y)` to the end point.
    pub w: f32,
    pub h: f32,
    pub corner_radius: f32,
    pub fill_color: [u8; 4],
    pub stroke_color: [u8; 4],
    pub stroke_width: f32,
}

impl CanvasShape {
    /// Returns a normalized bounding box `(left, top, width, height)` with `width >= 0, height >= 0`.
    pub fn bounds(&self) -> (f32, f32, f32, f32) {
        let x1 = self.x.min(self.x + self.w);
        let y1 = self.y.min(self.y + self.h);
        let x2 = self.x.max(self.x + self.w);
        let y2 = self.y.max(self.y + self.h);
        (x1, y1, x2 - x1, y2 - y1)
    }
}

/// Complete GRUB2 theme configuration.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ThemeConfig {
    pub name: String,
    pub resolution: Resolution,
    pub title_text: String,
    pub title_color: String,
    pub title_left: i32,
    pub title_top: i32,
    pub title_width: u32,
    pub title_height: u32,
    pub background: BackgroundConfig,
    pub boot_menu: BootMenuConfig,
    pub font: FontConfig,
    pub timer: TimerConfig,
    #[serde(default)]
    pub timer_format: String,
    #[serde(default)]
    pub show_progress_bar: bool,
    #[serde(default)]
    pub progress_bar_left: i32,
    #[serde(default)]
    pub progress_bar_top: i32,
    #[serde(default)]
    pub progress_bar_width: u32,
    #[serde(default = "CardStyle::default_unselected")]
    pub unselected_card: CardStyle,
    #[serde(default = "CardStyle::default_selected")]
    pub selected_card: CardStyle,
    #[serde(default)]
    pub progress_bar: ProgressBarStyle,
    #[serde(default)]
    pub layers: Vec<LayerItem>,
    #[serde(default)]
    pub shapes: Vec<CanvasShape>,
}

impl Default for ThemeConfig {
    fn default() -> Self {
        Self {
            name: "grub-theme-studio".to_string(),
            resolution: Resolution::default(),
            title_text: "Select Operating System".to_string(),
            title_color: "#ffffff".to_string(),
            title_left: 560,
            title_top: 260,
            title_width: 800,
            title_height: 52,
            background: BackgroundConfig::default(),
            boot_menu: BootMenuConfig::default(),
            font: FontConfig::default(),
            timer: TimerConfig::default(),
            timer_format: "[ %ds ]".to_string(),
            show_progress_bar: true,
            progress_bar_left: 560,
            progress_bar_top: 750,
            progress_bar_width: 800,
            unselected_card: CardStyle::default_unselected(),
            selected_card: CardStyle::default_selected(),
            progress_bar: ProgressBarStyle::default(),
            layers: Vec::new(),
            shapes: Vec::new(),
        }
    }
}

impl ThemeConfig {
    /// Scales coordinates, dimensions, and font size proportionally from `self.resolution`
    /// to `target` resolution.
    pub fn scale_to(&self, target: Resolution) -> Self {
        if self.resolution == target || self.resolution.width == 0 || self.resolution.height == 0 {
            return self.clone();
        }

        let sx = target.width as f64 / self.resolution.width as f64;
        let sy = target.height as f64 / self.resolution.height as f64;
        let s_avg = (sx + sy) / 2.0;

        let scale_i32 = |v: i32, factor: f64| -> i32 { (v as f64 * factor).round() as i32 };
        let scale_u32 = |v: u32, factor: f64| -> u32 { ((v as f64 * factor).round() as u32).max(1) };

        let mut scaled = self.clone();
        scaled.resolution = target;

        scaled.title_left = scale_i32(self.title_left, sx);
        scaled.title_top = scale_i32(self.title_top, sy);
        scaled.title_width = scale_u32(self.title_width, sx);
        scaled.title_height = scale_u32(self.title_height, sy);

        scaled.boot_menu.left = scale_i32(self.boot_menu.left, sx);
        scaled.boot_menu.top = scale_i32(self.boot_menu.top, sy);
        scaled.boot_menu.width = scale_u32(self.boot_menu.width, sx);
        scaled.boot_menu.height = scale_u32(self.boot_menu.height, sy);
        scaled.boot_menu.item_height = scale_u32(self.boot_menu.item_height, sy);
        scaled.boot_menu.item_spacing = scale_u32(self.boot_menu.item_spacing, sy);
        scaled.boot_menu.icon_width = scale_u32(self.boot_menu.icon_width, s_avg);
        scaled.boot_menu.icon_height = scale_u32(self.boot_menu.icon_height, s_avg);

        scaled.font.size_px = scale_u32(self.font.size_px, sy).clamp(10, 72);

        scaled.timer.left = scale_i32(self.timer.left, sx);
        scaled.timer.top = scale_i32(self.timer.top, sy);
        scaled.timer.width = scale_u32(self.timer.width, sx);
        scaled.timer.height = scale_u32(self.timer.height, sy);

        scaled.progress_bar_left = scale_i32(self.progress_bar_left, sx);
        scaled.progress_bar_top = scale_i32(self.progress_bar_top, sy);
        scaled.progress_bar_width = scale_u32(self.progress_bar_width, sx);
        scaled.progress_bar.height = scale_u32(self.progress_bar.height, sy).clamp(8, 64);

        scaled.layers = self
            .layers
            .iter()
            .map(|l| l.scale_by(sx, sy, s_avg))
            .collect();

        scaled.shapes = self
            .shapes
            .iter()
            .map(|sh| CanvasShape {
                kind: sh.kind,
                x: (sh.x as f64 * sx) as f32,
                y: (sh.y as f64 * sy) as f32,
                w: (sh.w as f64 * sx) as f32,
                h: (sh.h as f64 * sy) as f32,
                corner_radius: (sh.corner_radius as f64 * s_avg) as f32,
                fill_color: sh.fill_color,
                stroke_color: sh.stroke_color,
                stroke_width: (sh.stroke_width as f64 * s_avg) as f32,
            })
            .collect();

        scaled
    }
}

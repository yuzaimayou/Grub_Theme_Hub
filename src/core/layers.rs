use crate::core::font_gen::scan_system_fonts;
use crate::core::nine_slice::{
    box_blur_pixmap, build_box_path, build_chamfer_path, build_rounded_path, draw_hud_brackets,
    draw_text_on_pixmap, measure_text_width, CornerStyle,
};
use cosmic_text::{
    Align as CtAlign, Attrs, Buffer, Color as CtColor, Family, FontSystem, Metrics, Shaping,
    SwashCache, SwashContent, Weight, Wrap,
};
use image::imageops::FilterType;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use tiny_skia::{
    BlendMode, Color, ColorU8, FillRule, GradientStop, LineJoin, LinearGradient, Paint,
    PathBuilder, Pixmap, PixmapPaint, Point, SpreadMode, Stroke, Transform,
};

struct CosmicEngine {
    font_system: FontSystem,
    swash_cache: SwashCache,
    loaded_files: HashMap<PathBuf, String>,
    default_family: Option<String>,
}

static COSMIC_ENGINE: OnceLock<Mutex<CosmicEngine>> = OnceLock::new();

fn with_cosmic<F, R>(default_font_bytes: Option<&[u8]>, f: F) -> R
where
    F: FnOnce(&mut CosmicEngine) -> R,
{
    let mutex = COSMIC_ENGINE.get_or_init(|| {
        let mut fs = FontSystem::new();
        let mut default_family = None;
        if let Some(bytes) = default_font_bytes {
            let ids = fs.db_mut().load_font_source(cosmic_text::fontdb::Source::Binary(
                std::sync::Arc::new(bytes.to_vec()),
            ));
            if let Some(id) = ids.first() {
                if let Some(face) = fs.db().face(*id) {
                    if let Some((fam, _)) = face.families.first() {
                        default_family = Some(fam.clone());
                    }
                }
            }
        }
        Mutex::new(CosmicEngine {
            font_system: fs,
            swash_cache: SwashCache::new(),
            loaded_files: HashMap::new(),
            default_family,
        })
    });
    let mut guard = mutex.lock().unwrap_or_else(|e| e.into_inner());
    f(&mut guard)
}

fn ensure_font_loaded(engine: &mut CosmicEngine, path: &PathBuf) -> Option<String> {
    if let Some(fam) = engine.loaded_files.get(path) {
        return Some(fam.clone());
    }
    let bytes = std::fs::read(path).ok()?;
    let ids = engine
        .font_system
        .db_mut()
        .load_font_source(cosmic_text::fontdb::Source::Binary(std::sync::Arc::new(bytes)));
    let fam = ids
        .first()
        .and_then(|id| engine.font_system.db().face(*id))
        .and_then(|face| face.families.first())
        .map(|(name, _)| name.clone())?;
    engine.loaded_files.insert(path.clone(), fam.clone());
    Some(fam)
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum PanelCornerMode {
    Square,
    Rounded(f32),
    Chamfer { tl: f32, tr: f32, br: f32, bl: f32 },
}

impl Default for PanelCornerMode {
    fn default() -> Self {
        Self::Chamfer {
            tl: 18.0,
            tr: 18.0,
            br: 18.0,
            bl: 18.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HudPanelLayer {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub corner_mode: PanelCornerMode,
    pub fill_color: [u8; 4],
    pub fill_end_color: Option<[u8; 4]>,
    pub stroke_color: [u8; 4],
    pub stroke_width: f32,
    pub glow_color: [u8; 4],
    pub glow_radius: u32,
    pub glow_intensity: f32,
    pub hud_brackets: bool,
    pub bracket_color: [u8; 4],
    pub bracket_len: f32,
    pub top_accent_bar: bool,
    pub bottom_accent_bar: bool,
    pub accent_color: [u8; 4],
}

impl Default for HudPanelLayer {
    fn default() -> Self {
        Self {
            x: 500.0,
            y: 220.0,
            w: 920.0,
            h: 620.0,
            corner_mode: PanelCornerMode::default(),
            fill_color: [10, 12, 18, 200],
            fill_end_color: Some([18, 12, 20, 210]),
            stroke_color: [225, 29, 72, 220],
            stroke_width: 2.0,
            glow_color: [225, 29, 72, 180],
            glow_radius: 10,
            glow_intensity: 0.75,
            hud_brackets: true,
            bracket_color: [251, 113, 133, 255],
            bracket_len: 20.0,
            top_accent_bar: true,
            bottom_accent_bar: true,
            accent_color: [225, 29, 72, 255],
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ImageLayer {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub path: Option<PathBuf>,
    pub opacity: f32,
    pub keep_aspect: bool,
    #[serde(default)]
    pub rotation_deg: f32,
    #[serde(default)]
    pub flip_h: bool,
    #[serde(default)]
    pub flip_v: bool,
    pub glow_color: [u8; 4],
    pub glow_radius: u32,
    pub glow_intensity: f32,
}

impl Default for ImageLayer {
    fn default() -> Self {
        Self {
            x: 80.0,
            y: 60.0,
            w: 160.0,
            h: 160.0,
            path: None,
            opacity: 1.0,
            keep_aspect: true,
            rotation_deg: 0.0,
            flip_h: false,
            flip_v: false,
            glow_color: [255, 255, 255, 0],
            glow_radius: 0,
            glow_intensity: 0.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TextAlign {
    Left,
    Center,
    Right,
}

/// A styled segment inside a `TextLayer`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TextSpan {
    pub text: String,
    pub color: [u8; 4],
    #[serde(default)]
    pub font_override: Option<PathBuf>,
    #[serde(default)]
    pub font_size_override: Option<f32>,
    #[serde(default)]
    pub letter_spacing: f32,
    #[serde(default)]
    pub bold: bool,
}

impl Default for TextSpan {
    fn default() -> Self {
        Self {
            text: "TEXT".to_string(),
            color: [255, 255, 255, 245],
            font_override: None,
            font_size_override: None,
            letter_spacing: 0.0,
            bold: false,
        }
    }
}

fn default_line_height() -> f32 {
    1.25
}

fn default_text_size() -> f32 {
    28.0
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TextLayer {
    pub x: f32,
    pub y: f32,
    #[serde(default)]
    pub max_width: Option<f32>,
    pub align: TextAlign,
    #[serde(default = "default_line_height")]
    pub line_height: f32,
    #[serde(default)]
    pub default_font: Option<PathBuf>,
    #[serde(default = "default_text_size")]
    pub default_size_px: f32,
    #[serde(default)]
    pub shadow_color: [u8; 4],
    #[serde(default)]
    pub shadow_offset: [f32; 2],
    #[serde(default)]
    pub glow_color: [u8; 4],
    #[serde(default)]
    pub glow_radius: u32,
    #[serde(default)]
    pub glow_intensity: f32,
    pub spans: Vec<TextSpan>,
}

impl TextLayer {
    pub fn simple(
        x: f32,
        y: f32,
        text: impl Into<String>,
        size_px: f32,
        color: [u8; 4],
        letter_spacing: f32,
        align: TextAlign,
        bold: bool,
    ) -> Self {
        Self {
            x,
            y,
            max_width: None,
            align,
            line_height: 1.25,
            default_font: None,
            default_size_px: size_px,
            shadow_color: [0, 0, 0, 0],
            shadow_offset: [0.0, 2.0],
            glow_color: [0, 0, 0, 0],
            glow_radius: 0,
            glow_intensity: 0.0,
            spans: vec![TextSpan {
                text: text.into(),
                color,
                font_override: None,
                font_size_override: None,
                letter_spacing,
                bold,
            }],
        }
    }

    pub fn plain_text(&self) -> String {
        let mut s = String::new();
        for sp in &self.spans {
            s.push_str(&sp.text);
        }
        s
    }

    /// Returns true if the static text looks like an OS name or kernel/GRUB version
    /// that could become stale when baked into `background.png`.
    pub fn looks_like_dynamic_version_or_os(&self) -> bool {
        let lower = self.plain_text().to_ascii_lowercase();
        let keywords = [
            "fedora", "ubuntu", "debian", "arch linux", "windows", "kernel", "grub v", "v2.",
            "v6.", "linux 6.", "linux 5.", "build ", "release ",
        ];
        keywords.iter().any(|kw| lower.contains(kw))
    }
}

impl Default for TextLayer {
    fn default() -> Self {
        Self::simple(
            960.0,
            250.0,
            "SYSTEM SELECT",
            28.0,
            [255, 255, 255, 240],
            0.08,
            TextAlign::Center,
            true,
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeybindEntry {
    pub key: String,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct KeybindBarLayer {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub items: Vec<KeybindEntry>,
    pub key_bg: [u8; 4],
    pub key_border: [u8; 4],
    pub key_text: [u8; 4],
    pub label_text: [u8; 4],
    pub font_size: f32,
    pub spacing: f32,
}

impl Default for KeybindBarLayer {
    fn default() -> Self {
        Self {
            x: 520.0,
            y: 790.0,
            w: 880.0,
            h: 36.0,
            items: vec![
                KeybindEntry { key: "↑/↓".to_string(), label: "Select".to_string() },
                KeybindEntry { key: "Enter".to_string(), label: "Boot".to_string() },
                KeybindEntry { key: "E".to_string(), label: "Edit Entry".to_string() },
                KeybindEntry { key: "C".to_string(), label: "Command Line".to_string() },
            ],
            key_bg: [30, 34, 46, 220],
            key_border: [225, 29, 72, 200],
            key_text: [255, 255, 255, 255],
            label_text: [180, 190, 205, 230],
            font_size: 14.0,
            spacing: 24.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum LayerKind {
    HudPanel(HudPanelLayer),
    Image(ImageLayer),
    Text(TextLayer),
    KeybindBar(KeybindBarLayer),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LayerItem {
    pub id: u64,
    pub name: String,
    pub visible: bool,
    #[serde(default)]
    pub locked: bool,
    pub kind: LayerKind,
}

impl LayerItem {
    pub fn duplicate(&self, new_id: u64) -> Self {
        let mut copy = self.clone();
        copy.id = new_id;
        copy.name = format!("{} (copy)", self.name);
        copy.locked = false;
        match &mut copy.kind {
            LayerKind::HudPanel(p) => { p.x += 20.0; p.y += 20.0; }
            LayerKind::Image(i) => { i.x += 20.0; i.y += 20.0; }
            LayerKind::Text(t) => { t.x += 20.0; t.y += 20.0; }
            LayerKind::KeybindBar(k) => { k.x += 20.0; k.y += 20.0; }
        }
        copy
    }

    pub fn bounds(&self) -> (f32, f32, f32, f32) {
        match &self.kind {
            LayerKind::HudPanel(p) => (p.x, p.y, p.w, p.h),
            LayerKind::Image(i) => (i.x, i.y, i.w, i.h),
            LayerKind::KeybindBar(k) => (k.x, k.y, k.w, k.h),
            LayerKind::Text(t) => {
                let text = t.plain_text();
                let chars = text.chars().count().max(1) as f32;
                let max_sz = t
                    .spans
                    .iter()
                    .filter_map(|s| s.font_size_override)
                    .fold(t.default_size_px, f32::max);
                let raw_w = chars * max_sz * 0.65;
                let est_w = t.max_width.map(|mw| mw.min(raw_w.max(40.0))).unwrap_or(raw_w.max(40.0));
                let lines = (raw_w / est_w.max(1.0)).ceil().max(1.0);
                let est_h = (lines * max_sz * t.line_height).max(20.0);
                let left = match t.align {
                    TextAlign::Left => t.x,
                    TextAlign::Center => t.x - est_w / 2.0,
                    TextAlign::Right => t.x - est_w,
                };
                (left, t.y, est_w, est_h)
            }
        }
    }

    pub fn set_position(&mut self, new_x: f32, new_y: f32) {
        match &mut self.kind {
            LayerKind::HudPanel(p) => { p.x = new_x; p.y = new_y; }
            LayerKind::Image(i) => { i.x = new_x; i.y = new_y; }
            LayerKind::KeybindBar(k) => { k.x = new_x; k.y = new_y; }
            LayerKind::Text(t) => { t.x = new_x; t.y = new_y; }
        }
    }

    pub fn scale_by(&self, sx: f64, sy: f64, s_avg: f64) -> Self {
        let mut out = self.clone();
        match &mut out.kind {
            LayerKind::HudPanel(p) => {
                p.x = (p.x as f64 * sx) as f32;
                p.y = (p.y as f64 * sy) as f32;
                p.w = (p.w as f64 * sx).max(8.0) as f32;
                p.h = (p.h as f64 * sy).max(8.0) as f32;
                p.stroke_width = (p.stroke_width as f64 * s_avg) as f32;
                p.bracket_len = (p.bracket_len as f64 * s_avg) as f32;
                p.glow_radius = ((p.glow_radius as f64 * s_avg).round() as u32).min(48);
                p.corner_mode = match p.corner_mode {
                    PanelCornerMode::Square => PanelCornerMode::Square,
                    PanelCornerMode::Rounded(r) => PanelCornerMode::Rounded((r as f64 * s_avg) as f32),
                    PanelCornerMode::Chamfer { tl, tr, br, bl } => PanelCornerMode::Chamfer {
                        tl: (tl as f64 * s_avg) as f32,
                        tr: (tr as f64 * s_avg) as f32,
                        br: (br as f64 * s_avg) as f32,
                        bl: (bl as f64 * s_avg) as f32,
                    },
                };
            }
            LayerKind::Image(i) => {
                i.x = (i.x as f64 * sx) as f32;
                i.y = (i.y as f64 * sy) as f32;
                i.w = (i.w as f64 * sx).max(8.0) as f32;
                i.h = (i.h as f64 * sy).max(8.0) as f32;
                i.glow_radius = ((i.glow_radius as f64 * s_avg).round() as u32).min(32);
            }
            LayerKind::Text(t) => {
                t.x = (t.x as f64 * sx) as f32;
                t.y = (t.y as f64 * sy) as f32;
                t.max_width = t.max_width.map(|mw| (mw as f64 * sx) as f32);
                t.default_size_px = (t.default_size_px as f64 * sy).clamp(6.0, 220.0) as f32;
                t.shadow_offset = [
                    (t.shadow_offset[0] as f64 * sx) as f32,
                    (t.shadow_offset[1] as f64 * sy) as f32,
                ];
                t.glow_radius = ((t.glow_radius as f64 * s_avg).round() as u32).min(24);
                for sp in &mut t.spans {
                    sp.font_size_override =
                        sp.font_size_override.map(|sz| (sz as f64 * sy).clamp(6.0, 220.0) as f32);
                }
            }
            LayerKind::KeybindBar(k) => {
                k.x = (k.x as f64 * sx) as f32;
                k.y = (k.y as f64 * sy) as f32;
                k.w = (k.w as f64 * sx).max(40.0) as f32;
                k.h = (k.h as f64 * sy).max(16.0) as f32;
                k.font_size = (k.font_size as f64 * sy).clamp(8.0, 48.0) as f32;
                k.spacing = (k.spacing as f64 * sx) as f32;
            }
        }
        out
    }
}

/// Loads a preferred Unicode system font (same priority order as the UI).
pub fn load_default_system_font_bytes() -> Option<Vec<u8>> {
    let preferred = [
        "NotoSans-Regular",
        "Inter-Regular",
        "DejaVuSans",
        "Cantarell-Regular",
        "LiberationSans-Regular",
    ];
    let fonts = scan_system_fonts();
    for wanted in preferred {
        if let Some(p) = fonts.iter().find(|p| {
            p.file_stem()
                .and_then(|s| s.to_str())
                .map(|stem| stem.eq_ignore_ascii_case(wanted))
                .unwrap_or(false)
        }) {
            if let Ok(bytes) = std::fs::read(p) {
                return Some(bytes);
            }
        }
    }
    None
}

/// Rasterizes all visible layers in z-order onto `pixmap` (premultiplied RGBA).
pub fn rasterize_layers_onto_pixmap(
    pixmap: &mut Pixmap,
    layers: &[LayerItem],
    default_font_bytes: Option<&[u8]>,
) {
    for layer in layers {
        if !layer.visible {
            continue;
        }
        match &layer.kind {
            LayerKind::HudPanel(p) => render_hud_panel(pixmap, p),
            LayerKind::Image(img) => render_image_layer(pixmap, img),
            LayerKind::Text(t) => render_text_layer_cosmic(pixmap, t, default_font_bytes),
            LayerKind::KeybindBar(k) => render_keybind_bar(pixmap, k, default_font_bytes),
        }
    }
}

fn render_hud_panel(dst: &mut Pixmap, p: &HudPanelLayer) {
    let path = match p.corner_mode {
        PanelCornerMode::Square => build_rounded_path(p.x, p.y, p.w, p.h, 0.0, 0.0, 0.0, 0.0),
        PanelCornerMode::Rounded(r) => build_rounded_path(p.x, p.y, p.w, p.h, r, r, r, r),
        PanelCornerMode::Chamfer { tl, tr, br, bl } => {
            build_chamfer_path(p.x, p.y, p.w, p.h, tl, tr, br, bl)
        }
    };
    let Some(path) = path else {
        return;
    };

    if p.glow_radius > 0 && p.glow_intensity > 0.01 && p.glow_color[3] > 0 {
        let pad = (p.glow_radius * 2 + p.stroke_width.ceil() as u32 + 4) as i32;
        let bx = (p.x.floor() as i32) - pad;
        let by = (p.y.floor() as i32) - pad;
        let bw = (p.w.ceil() as i32 + pad * 2).max(1) as u32;
        let bh = (p.h.ceil() as i32 + pad * 2).max(1) as u32;
        if let Some(mut buf) = Pixmap::new(bw, bh) {
            let mut gp = Paint::default();
            gp.anti_alias = true;
            gp.set_color(Color::from_rgba8(
                p.glow_color[0],
                p.glow_color[1],
                p.glow_color[2],
                p.glow_color[3],
            ));
            let mut st = Stroke::default();
            st.width = (p.stroke_width + p.glow_radius as f32 * 0.6).max(2.0);
            st.line_join = LineJoin::Round;
            buf.stroke_path(
                &path,
                &gp,
                &st,
                Transform::from_translate(-bx as f32, -by as f32),
                None,
            );
            let blurred = box_blur_pixmap(&buf, p.glow_radius.min(24));
            let mut pp = PixmapPaint::default();
            pp.opacity = p.glow_intensity.clamp(0.0, 1.0);
            pp.blend_mode = BlendMode::SourceOver;
            dst.draw_pixmap(bx, by, blurred.as_ref(), &pp, Transform::identity(), None);
        }
    }

    let mut fp = Paint::default();
    fp.anti_alias = true;
    let c0 = Color::from_rgba8(p.fill_color[0], p.fill_color[1], p.fill_color[2], p.fill_color[3]);
    if let Some(end) = p.fill_end_color {
        let c1 = Color::from_rgba8(end[0], end[1], end[2], end[3]);
        if let Some(shader) = LinearGradient::new(
            Point::from_xy(p.x, p.y),
            Point::from_xy(p.x, p.y + p.h),
            vec![GradientStop::new(0.0, c0), GradientStop::new(1.0, c1)],
            SpreadMode::Pad,
            Transform::identity(),
        ) {
            fp.shader = shader;
        } else {
            fp.set_color(c0);
        }
    } else {
        fp.set_color(c0);
    }
    dst.fill_path(&path, &fp, FillRule::Winding, Transform::identity(), None);

    if p.stroke_color[3] > 0 && p.stroke_width > 0.0 {
        let mut sp = Paint::default();
        sp.anti_alias = true;
        sp.set_color(Color::from_rgba8(
            p.stroke_color[0],
            p.stroke_color[1],
            p.stroke_color[2],
            p.stroke_color[3],
        ));
        let mut st = Stroke::default();
        st.width = p.stroke_width;
        st.line_join = LineJoin::Round;
        dst.stroke_path(&path, &sp, &st, Transform::identity(), None);
    }

    if p.accent_color[3] > 0 && (p.top_accent_bar || p.bottom_accent_bar) {
        let bar_w = (p.w * 0.28).clamp(32.0, 260.0);
        let bar_h = (p.stroke_width + 2.0).clamp(3.0, 6.0);
        let bx = p.x + (p.w - bar_w) / 2.0;
        let mut ap = Paint::default();
        ap.anti_alias = true;
        ap.set_color(Color::from_rgba8(
            p.accent_color[0],
            p.accent_color[1],
            p.accent_color[2],
            p.accent_color[3],
        ));
        if p.top_accent_bar {
            if let Some(r) = tiny_skia::Rect::from_xywh(bx, p.y - bar_h * 0.35, bar_w, bar_h) {
                dst.fill_rect(r, &ap, Transform::identity(), None);
            }
        }
        if p.bottom_accent_bar {
            if let Some(r) =
                tiny_skia::Rect::from_xywh(bx, p.y + p.h - bar_h * 0.65, bar_w, bar_h)
            {
                dst.fill_rect(r, &ap, Transform::identity(), None);
            }
        }
    }

    if p.hud_brackets {
        draw_hud_brackets(
            dst,
            p.x,
            p.y,
            p.w,
            p.h,
            p.bracket_len,
            p.bracket_color,
            (p.stroke_width + 1.0).max(2.0),
        );
    }
}

/// Converts a straight-RGBA `image::RgbaImage` into a `tiny-skia::Pixmap` using exact
/// `ColorU8::from_rgba(...).premultiply()` to avoid dark fringes around transparent edges.
pub fn rgba_image_to_premultiplied_pixmap(rgba: &image::RgbaImage) -> Option<Pixmap> {
    let mut pm = Pixmap::new(rgba.width(), rgba.height())?;
    let dst = pm.pixels_mut();
    for (src_px, dst_px) in rgba.pixels().zip(dst.iter_mut()) {
        *dst_px = ColorU8::from_rgba(src_px[0], src_px[1], src_px[2], src_px[3]).premultiply();
    }
    Some(pm)
}

fn render_image_layer(dst: &mut Pixmap, layer: &ImageLayer) {
    let Some(path) = &layer.path else {
        return;
    };
    let Ok(img) = image::open(path) else {
        return;
    };
    let tw = layer.w.round().max(1.0) as u32;
    let th = layer.h.round().max(1.0) as u32;
    let mut resized = if layer.keep_aspect {
        img.resize(tw, th, FilterType::Lanczos3).to_rgba8()
    } else {
        img.resize_exact(tw, th, FilterType::Lanczos3).to_rgba8()
    };

    if layer.flip_h {
        image::imageops::flip_horizontal_in_place(&mut resized);
    }
    if layer.flip_v {
        image::imageops::flip_vertical_in_place(&mut resized);
    }

    let Some(pm) = rgba_image_to_premultiplied_pixmap(&resized) else {
        return;
    };

    let cx = layer.x + layer.w / 2.0;
    let cy = layer.y + layer.h / 2.0;
    let hw = resized.width() as f32 / 2.0;
    let hh = resized.height() as f32 / 2.0;

    let transform = Transform::from_translate(-hw, -hh)
        .post_rotate(layer.rotation_deg)
        .post_translate(cx, cy);

    if layer.glow_radius > 0 && layer.glow_intensity > 0.01 && layer.glow_color[3] > 0 {
        let pad = (layer.glow_radius * 2) as u32;
        if let Some(mut gbuf) = Pixmap::new(resized.width() + pad * 2, resized.height() + pad * 2) {
            let gw = gbuf.width() as usize;
            let gp = gbuf.pixels_mut();
            let gc = layer.glow_color;
            for y in 0..resized.height() as usize {
                for x in 0..resized.width() as usize {
                    let a = ((resized.get_pixel(x as u32, y as u32)[3] as u16 * gc[3] as u16) / 255)
                        as u8;
                    gp[(y + pad as usize) * gw + (x + pad as usize)] =
                        ColorU8::from_rgba(gc[0], gc[1], gc[2], a).premultiply();
                }
            }
            let blurred = box_blur_pixmap(&gbuf, layer.glow_radius.min(20));
            let g_tf = Transform::from_translate(-(hw + pad as f32), -(hh + pad as f32))
                .post_rotate(layer.rotation_deg)
                .post_translate(cx, cy);
            let mut pp = PixmapPaint::default();
            pp.opacity = (layer.glow_intensity * layer.opacity).clamp(0.0, 1.0);
            pp.quality = tiny_skia::FilterQuality::Bilinear;
            dst.draw_pixmap(0, 0, blurred.as_ref(), &pp, g_tf, None);
        }
    }

    let mut pp = PixmapPaint::default();
    pp.opacity = layer.opacity.clamp(0.0, 1.0);
    pp.blend_mode = BlendMode::SourceOver;
    pp.quality = tiny_skia::FilterQuality::Bilinear;
    dst.draw_pixmap(0, 0, pm.as_ref(), &pp, transform, None);
}

fn render_text_layer_cosmic(dst: &mut Pixmap, t: &TextLayer, default_font_bytes: Option<&[u8]>) {
    if t.spans.is_empty() || t.plain_text().is_empty() {
        return;
    }

    let base_size = t.default_size_px.max(6.0);
    let base_line_h = (base_size * t.line_height.max(0.8)).max(8.0);
    let canvas_w = dst.width() as f32;

    with_cosmic(default_font_bytes, |engine| {
        let layer_family = t
            .default_font
            .as_ref()
            .and_then(|p| ensure_font_loaded(engine, p))
            .or_else(|| engine.default_family.clone());

        let span_families: Vec<Option<String>> = t
            .spans
            .iter()
            .map(|sp| {
                sp.font_override
                    .as_ref()
                    .and_then(|p| ensure_font_loaded(engine, p))
                    .or_else(|| layer_family.clone())
            })
            .collect();

        let mut buffer = Buffer::new(&mut engine.font_system, Metrics::new(base_size, base_line_h));
        buffer.set_wrap(&mut engine.font_system, Wrap::WordOrGlyph);
        let box_w = t.max_width.unwrap_or(canvas_w);
        buffer.set_size(&mut engine.font_system, Some(box_w), None);

        let default_attrs = match &layer_family {
            Some(fam) => Attrs::new().family(Family::Name(fam.as_str())),
            None => Attrs::new().family(Family::SansSerif),
        };

        let rich_spans: Vec<(&str, Attrs<'_>)> = t
            .spans
            .iter()
            .zip(span_families.iter())
            .enumerate()
            .map(|(span_idx, (sp, fam))| {
                let mut attrs = match fam {
                    Some(f) => Attrs::new().family(Family::Name(f.as_str())),
                    None => Attrs::new().family(Family::SansSerif),
                };
                attrs = attrs.metadata(span_idx).color(CtColor::rgba(
                    sp.color[0],
                    sp.color[1],
                    sp.color[2],
                    sp.color[3],
                ));
                if sp.bold {
                    attrs = attrs.weight(Weight::BOLD);
                }
                if let Some(sz) = sp.font_size_override {
                    let s = sz.max(6.0);
                    attrs = attrs.metrics(Metrics::new(s, s * t.line_height.max(0.8)));
                }
                (sp.text.as_str(), attrs)
            })
            .collect();

        let ct_align = match t.align {
            TextAlign::Left => CtAlign::Left,
            TextAlign::Center => CtAlign::Center,
            TextAlign::Right => CtAlign::Right,
        };

        buffer.set_rich_text(
            &mut engine.font_system,
            rich_spans,
            default_attrs,
            Shaping::Advanced,
        );
        for line in buffer.lines.iter_mut() {
            line.set_align(Some(ct_align));
        }
        buffer.shape_until_scroll(&mut engine.font_system, false);

        let origin_x = match t.align {
            TextAlign::Left => t.x,
            TextAlign::Center => t.x - box_w / 2.0,
            TextAlign::Right => t.x - box_w,
        };
        let origin_y = t.y;

        let span_spacings: Vec<f32> = t.spans.iter().map(|s| s.letter_spacing).collect();
        let align_factor = match t.align {
            TextAlign::Left => 0.0,
            TextAlign::Center => 0.5,
            TextAlign::Right => 1.0,
        };

        // Optional shadow pass
        if t.shadow_color[3] > 0 {
            blit_cosmic_buffer(
                dst,
                &buffer,
                &mut engine.font_system,
                &mut engine.swash_cache,
                origin_x + t.shadow_offset[0],
                origin_y + t.shadow_offset[1],
                Some(t.shadow_color),
                &span_spacings,
                align_factor,
            );
        }

        // Optional glow pass
        if t.glow_radius > 0 && t.glow_intensity > 0.01 && t.glow_color[3] > 0 {
            if let Some(mut gbuf) = Pixmap::new(dst.width(), dst.height()) {
                blit_cosmic_buffer(
                    &mut gbuf,
                    &buffer,
                    &mut engine.font_system,
                    &mut engine.swash_cache,
                    origin_x,
                    origin_y,
                    Some(t.glow_color),
                    &span_spacings,
                    align_factor,
                );
                let blurred = box_blur_pixmap(&gbuf, t.glow_radius.min(12));
                let mut pp = PixmapPaint::default();
                pp.opacity = t.glow_intensity.clamp(0.0, 1.0);
                dst.draw_pixmap(0, 0, blurred.as_ref(), &pp, Transform::identity(), None);
            }
        }

        // Main colored pass
        blit_cosmic_buffer(
            dst,
            &buffer,
            &mut engine.font_system,
            &mut engine.swash_cache,
            origin_x,
            origin_y,
            None,
            &span_spacings,
            align_factor,
        );
    });
}

#[allow(clippy::too_many_arguments)]
fn blit_cosmic_buffer(
    dst: &mut Pixmap,
    buffer: &Buffer,
    font_system: &mut FontSystem,
    swash_cache: &mut SwashCache,
    origin_x: f32,
    origin_y: f32,
    override_color: Option<[u8; 4]>,
    span_spacings: &[f32],
    align_factor: f32,
) {
    let pm_w = dst.width() as i32;
    let pm_h = dst.height() as i32;
    let data = dst.data_mut();

    for run in buffer.layout_runs() {
        let total_extra: f32 = run
            .glyphs
            .iter()
            .take(run.glyphs.len().saturating_sub(1))
            .map(|g| span_spacings.get(g.metadata).copied().unwrap_or(0.0) * g.font_size)
            .sum();
        let mut extra_x = -total_extra * align_factor;

        for glyph in run.glyphs.iter() {
            let physical = glyph.physical((origin_x + extra_x, origin_y + run.line_y), 1.0);
            extra_x += span_spacings.get(glyph.metadata).copied().unwrap_or(0.0) * glyph.font_size;
            let color = override_color.unwrap_or_else(|| {
                glyph
                    .color_opt
                    .map(|c| [c.r(), c.g(), c.b(), c.a()])
                    .unwrap_or([255, 255, 255, 255])
            });
            if color[3] == 0 {
                continue;
            }
            let sr = color[0] as f32 / 255.0;
            let sg = color[1] as f32 / 255.0;
            let sb = color[2] as f32 / 255.0;
            let sa_base = color[3] as f32 / 255.0;

            if let Some(image) = swash_cache.get_image_uncached(font_system, physical.cache_key) {
                let gx0 = physical.x + image.placement.left;
                let gy0 = physical.y - image.placement.top;
                let iw = image.placement.width as usize;
                let ih = image.placement.height as usize;

                match image.content {
                    SwashContent::Mask => {
                        for row in 0..ih {
                            let py = gy0 + row as i32;
                            if py < 0 || py >= pm_h {
                                continue;
                            }
                            for col in 0..iw {
                                let px = gx0 + col as i32;
                                if px < 0 || px >= pm_w {
                                    continue;
                                }
                                let cov = image.data[row * iw + col] as f32 / 255.0;
                                let src_a = (cov * sa_base).clamp(0.0, 1.0);
                                if src_a <= 0.001 {
                                    continue;
                                }
                                let idx = (py as usize * pm_w as usize + px as usize) * 4;
                                let inv = 1.0 - src_a;
                                data[idx] = ((sr * src_a + (data[idx] as f32 / 255.0) * inv) * 255.0)
                                    .round()
                                    .clamp(0.0, 255.0) as u8;
                                data[idx + 1] = ((sg * src_a + (data[idx + 1] as f32 / 255.0) * inv) * 255.0)
                                    .round()
                                    .clamp(0.0, 255.0) as u8;
                                data[idx + 2] = ((sb * src_a + (data[idx + 2] as f32 / 255.0) * inv) * 255.0)
                                    .round()
                                    .clamp(0.0, 255.0) as u8;
                                data[idx + 3] = ((src_a + (data[idx + 3] as f32 / 255.0) * inv) * 255.0)
                                    .round()
                                    .clamp(0.0, 255.0) as u8;
                            }
                        }
                    }
                    SwashContent::Color => {
                        for row in 0..ih {
                            let py = gy0 + row as i32;
                            if py < 0 || py >= pm_h {
                                continue;
                            }
                            for col in 0..iw {
                                let px = gx0 + col as i32;
                                if px < 0 || px >= pm_w {
                                    continue;
                                }
                                let sidx = (row * iw + col) * 4;
                                let cr = image.data[sidx] as f32 / 255.0;
                                let cg = image.data[sidx + 1] as f32 / 255.0;
                                let cb = image.data[sidx + 2] as f32 / 255.0;
                                let src_a = (image.data[sidx + 3] as f32 / 255.0) * sa_base;
                                if src_a <= 0.001 {
                                    continue;
                                }
                                let idx = (py as usize * pm_w as usize + px as usize) * 4;
                                let inv = 1.0 - src_a;
                                data[idx] = ((cr * src_a + (data[idx] as f32 / 255.0) * inv) * 255.0)
                                    .round()
                                    .clamp(0.0, 255.0) as u8;
                                data[idx + 1] = ((cg * src_a + (data[idx + 1] as f32 / 255.0) * inv) * 255.0)
                                    .round()
                                    .clamp(0.0, 255.0) as u8;
                                data[idx + 2] = ((cb * src_a + (data[idx + 2] as f32 / 255.0) * inv) * 255.0)
                                    .round()
                                    .clamp(0.0, 255.0) as u8;
                                data[idx + 3] = ((src_a + (data[idx + 3] as f32 / 255.0) * inv) * 255.0)
                                    .round()
                                    .clamp(0.0, 255.0) as u8;
                            }
                        }
                    }
                    SwashContent::SubpixelMask => {}
                }
            }
        }
    }
}

fn render_keybind_bar(dst: &mut Pixmap, k: &KeybindBarLayer, font_bytes: Option<&[u8]>) {
    if k.items.is_empty() {
        return;
    }
    let key_pad_x = (k.font_size * 0.55).max(5.0);
    let key_h = (k.font_size * 1.55).min(k.h).max(16.0);
    let gap_key_label = 6.0_f32;

    let mut total_w = 0.0_f32;
    let mut widths = Vec::with_capacity(k.items.len());
    for (idx, item) in k.items.iter().enumerate() {
        let kw = measure_text_width(&item.key, k.font_size, 0.4, font_bytes) + key_pad_x * 2.0;
        let lw = measure_text_width(&item.label, k.font_size, 0.3, font_bytes);
        widths.push((kw, lw));
        total_w += kw + gap_key_label + lw;
        if idx + 1 < k.items.len() {
            total_w += k.spacing;
        }
    }

    let mut cx = k.x + (k.w - total_w) / 2.0;
    let cy = k.y + k.h / 2.0;
    let baseline_y = cy + k.font_size * 0.34;

    for (item, (kw, lw)) in k.items.iter().zip(widths.into_iter()) {
        let ky = cy - key_h / 2.0;
        if let Some(path) = build_box_path(cx, ky, kw, key_h, CornerStyle::Rounded(4.0)) {
            if k.key_bg[3] > 0 {
                let mut fp = Paint::default();
                fp.anti_alias = true;
                fp.set_color(Color::from_rgba8(k.key_bg[0], k.key_bg[1], k.key_bg[2], k.key_bg[3]));
                dst.fill_path(&path, &fp, FillRule::Winding, Transform::identity(), None);
            }
            if k.key_border[3] > 0 {
                let mut sp = Paint::default();
                sp.anti_alias = true;
                sp.set_color(Color::from_rgba8(
                    k.key_border[0],
                    k.key_border[1],
                    k.key_border[2],
                    k.key_border[3],
                ));
                let mut st = Stroke::default();
                st.width = 1.2;
                dst.stroke_path(&path, &sp, &st, Transform::identity(), None);
            }
        }
        draw_text_on_pixmap(
            dst,
            &item.key,
            cx + key_pad_x,
            baseline_y,
            k.font_size,
            0.4,
            k.key_text,
            font_bytes,
        );
        draw_text_on_pixmap(
            dst,
            &item.label,
            cx + kw + gap_key_label,
            baseline_y,
            k.font_size,
            0.3,
            k.label_text,
            font_bytes,
        );
        cx += kw + gap_key_label + lw + k.spacing;
    }

    let mut pb = PathBuilder::new();
    pb.move_to(k.x + 16.0, k.y);
    pb.line_to(k.x + k.w - 16.0, k.y);
    if let Some(lp) = pb.finish() {
        let mut sp = Paint::default();
        sp.set_color(Color::from_rgba8(
            k.key_border[0],
            k.key_border[1],
            k.key_border[2],
            (k.key_border[3] / 3).max(20),
        ));
        let mut st = Stroke::default();
        st.width = 1.0;
        dst.stroke_path(&lp, &sp, &st, Transform::identity(), None);
    }
}

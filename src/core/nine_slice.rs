use ab_glyph::{Font, FontRef, PxScale, ScaleFont};
use image::codecs::png::{CompressionType, FilterType as PngFilter, PngEncoder};
use image::{ColorType, ImageEncoder, Rgba, RgbaImage};
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::BufWriter;
use std::path::Path;
use thiserror::Error;
use tiny_skia::{
    BlendMode, Color, FillRule, GradientStop, LineCap, LineJoin, LinearGradient, Paint, Path as SkiaPath,
    PathBuilder, Pixmap, Point, SpreadMode, Stroke, Transform,
};

#[derive(Debug, Error)]
pub enum NineSliceError {
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
    #[error("PNG encode error: {0}")]
    Image(#[from] image::ImageError),
    #[error("Invalid 9-slice dimensions: {0}")]
    InvalidDimensions(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum CornerStyle {
    Square,
    Rounded(f32),
    Chamfer(f32),
}

impl Default for CornerStyle {
    fn default() -> Self {
        Self::Rounded(6.0)
    }
}

impl CornerStyle {
    pub fn max_extent(self) -> f32 {
        match self {
            CornerStyle::Square => 0.0,
            CornerStyle::Rounded(r) | CornerStyle::Chamfer(r) => r.max(0.0),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CardStyle {
    pub fill_color: [u8; 4],
    pub fill_end_color: Option<[u8; 4]>,
    pub stroke_color: [u8; 4],
    pub stroke_width: f32,
    pub corner_style: CornerStyle,
    pub hud_brackets: bool,
    pub bracket_color: [u8; 4],
    pub bracket_len: f32,
    pub glow_color: [u8; 4],
    pub glow_radius: u32,
    pub glow_intensity: f32,
    pub left_indicator: bool,
    pub indicator_color: [u8; 4],
    pub right_badge: String,
    pub badge_color: [u8; 4],
    pub badge_bg_color: [u8; 4],
}

impl CardStyle {
    pub fn default_unselected() -> Self {
        Self {
            fill_color: [15, 20, 30, 175],
            fill_end_color: None,
            stroke_color: [100, 116, 139, 120],
            stroke_width: 1.0,
            corner_style: CornerStyle::Rounded(6.0),
            hud_brackets: false,
            bracket_color: [148, 163, 184, 180],
            bracket_len: 8.0,
            glow_color: [0, 0, 0, 0],
            glow_radius: 0,
            glow_intensity: 0.0,
            left_indicator: false,
            indicator_color: [255, 255, 255, 255],
            right_badge: String::new(),
            badge_color: [148, 163, 184, 220],
            badge_bg_color: [15, 23, 42, 180],
        }
    }

    pub fn default_selected() -> Self {
        Self {
            fill_color: [37, 99, 235, 215],
            fill_end_color: Some([29, 78, 216, 190]),
            stroke_color: [96, 165, 250, 255],
            stroke_width: 1.5,
            corner_style: CornerStyle::Rounded(6.0),
            hud_brackets: false,
            bracket_color: [147, 197, 253, 255],
            bracket_len: 10.0,
            glow_color: [59, 130, 246, 200],
            glow_radius: 4,
            glow_intensity: 0.8,
            left_indicator: true,
            indicator_color: [255, 255, 255, 255],
            right_badge: String::new(),
            badge_color: [255, 255, 255, 255],
            badge_bg_color: [30, 58, 138, 200],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProgressFillKind {
    Solid,
    DiagonalStripes,
    Segmented,
    /// Separate rounded energy cells with neon glow.
    EnergyCells,
    /// Slanted parallelogram energy cells (like cyber/esports HUD energy bars).
    SlantedEnergy,
    /// Separate chevron `>>>` energy cells.
    ChevronEnergy,
    /// Smooth glowing plasma gradient with bright core.
    PlasmaGradient,
}

fn default_cell_width() -> f32 {
    10.0
}
fn default_cell_gap() -> f32 {
    5.0
}
fn default_slant_px() -> f32 {
    6.0
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProgressBarStyle {
    pub bar_fill: [u8; 4],
    pub bar_stroke: [u8; 4],
    pub bar_stroke_width: f32,
    pub bar_corner: CornerStyle,
    pub prog_kind: ProgressFillKind,
    pub prog_color: [u8; 4],
    pub prog_accent_color: [u8; 4],
    pub prog_glow_color: [u8; 4],
    pub prog_glow_radius: u32,
    pub prog_glow_intensity: f32,
    pub height: u32,
    #[serde(default = "default_cell_width")]
    pub cell_width: f32,
    #[serde(default = "default_cell_gap")]
    pub cell_gap: f32,
    #[serde(default = "default_slant_px")]
    pub slant_px: f32,
}

impl Default for ProgressBarStyle {
    fn default() -> Self {
        Self {
            bar_fill: [15, 23, 42, 200],
            bar_stroke: [100, 116, 139, 180],
            bar_stroke_width: 1.5,
            bar_corner: CornerStyle::Rounded(4.0),
            prog_kind: ProgressFillKind::Solid,
            prog_color: [59, 130, 246, 255],
            prog_accent_color: [96, 165, 250, 255],
            prog_glow_color: [59, 130, 246, 180],
            prog_glow_radius: 3,
            prog_glow_intensity: 0.7,
            height: 18,
            cell_width: default_cell_width(),
            cell_gap: default_cell_gap(),
            slant_px: default_slant_px(),
        }
    }
}

/// Complete 9-slice image set (straight 8-bit RGBA PNG compatible with GRUB2).
#[derive(Debug, Clone)]
pub struct NineSliceSet {
    pub nw: RgbaImage,
    pub n: RgbaImage,
    pub ne: RgbaImage,
    pub w: RgbaImage,
    pub c: RgbaImage,
    pub e: RgbaImage,
    pub sw: RgbaImage,
    pub s: RgbaImage,
    pub se: RgbaImage,
}

impl NineSliceSet {
    /// Verifies GRUB2 9-slice adjacency invariants:
    /// - `nw.w == w.w == sw.w`, `n.w == c.w == s.w`, `ne.w == e.w == se.w`
    /// - `nw.h == n.h == ne.h`, `w.h == c.h == e.h`, `sw.h == s.h == se.h`
    pub fn verify_dimensions(&self) -> Result<(), String> {
        let all = [
            ("nw", &self.nw),
            ("n", &self.n),
            ("ne", &self.ne),
            ("w", &self.w),
            ("c", &self.c),
            ("e", &self.e),
            ("sw", &self.sw),
            ("s", &self.s),
            ("se", &self.se),
        ];
        for (name, img) in all {
            if img.width() == 0 || img.height() == 0 {
                return Err(format!("slice '{name}' has zero dimension"));
            }
        }
        if !(self.nw.width() == self.w.width() && self.w.width() == self.sw.width()) {
            return Err(format!(
                "left column width mismatch: nw={}, w={}, sw={}",
                self.nw.width(),
                self.w.width(),
                self.sw.width()
            ));
        }
        if !(self.n.width() == self.c.width() && self.c.width() == self.s.width()) {
            return Err(format!(
                "center column width mismatch: n={}, c={}, s={}",
                self.n.width(),
                self.c.width(),
                self.s.width()
            ));
        }
        if !(self.ne.width() == self.e.width() && self.e.width() == self.se.width()) {
            return Err(format!(
                "right column width mismatch: ne={}, e={}, se={}",
                self.ne.width(),
                self.e.width(),
                self.se.width()
            ));
        }
        if !(self.nw.height() == self.n.height() && self.n.height() == self.ne.height()) {
            return Err(format!(
                "top row height mismatch: nw={}, n={}, ne={}",
                self.nw.height(),
                self.n.height(),
                self.ne.height()
            ));
        }
        if !(self.w.height() == self.c.height() && self.c.height() == self.e.height()) {
            return Err(format!(
                "middle row height mismatch: w={}, c={}, e={}",
                self.w.height(),
                self.c.height(),
                self.e.height()
            ));
        }
        if !(self.sw.height() == self.s.height() && self.s.height() == self.se.height()) {
            return Err(format!(
                "bottom row height mismatch: sw={}, s={}, se={}",
                self.sw.height(),
                self.s.height(),
                self.se.height()
            ));
        }
        Ok(())
    }

    pub fn write_to_dir(&self, dir: &Path, prefix: &str) -> Result<(), NineSliceError> {
        self.verify_dimensions()
            .map_err(NineSliceError::InvalidDimensions)?;
        std::fs::create_dir_all(dir)?;
        let slices = [
            ("nw", &self.nw),
            ("n", &self.n),
            ("ne", &self.ne),
            ("w", &self.w),
            ("c", &self.c),
            ("e", &self.e),
            ("sw", &self.sw),
            ("s", &self.s),
            ("se", &self.se),
        ];
        for (suffix, img) in slices {
            write_rgba_png(img, &dir.join(format!("{prefix}_{suffix}.png")))?;
        }
        Ok(())
    }
}

pub fn write_rgba_png(img: &RgbaImage, path: &Path) -> Result<(), NineSliceError> {
    let file = File::create(path)?;
    let writer = BufWriter::new(file);
    let encoder = PngEncoder::new_with_quality(writer, CompressionType::Default, PngFilter::Adaptive);
    encoder.write_image(img.as_raw(), img.width(), img.height(), ColorType::Rgba8.into())?;
    Ok(())
}

pub fn pixmap_to_rgba_image(pixmap: &Pixmap) -> RgbaImage {
    let w = pixmap.width();
    let h = pixmap.height();
    let mut out = RgbaImage::new(w, h);
    let src = pixmap.data();
    for (i, px) in out.pixels_mut().enumerate() {
        let base = i * 4;
        let a = src[base + 3];
        if a == 0 {
            *px = Rgba([0, 0, 0, 0]);
        } else if a == 255 {
            *px = Rgba([src[base], src[base + 1], src[base + 2], 255]);
        } else {
            let af = a as f32 / 255.0;
            let r = (src[base] as f32 / af).round().clamp(0.0, 255.0) as u8;
            let g = (src[base + 1] as f32 / af).round().clamp(0.0, 255.0) as u8;
            let b = (src[base + 2] as f32 / af).round().clamp(0.0, 255.0) as u8;
            *px = Rgba([r, g, b, a]);
        }
    }
    out
}

pub(crate) fn build_box_path(
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    corner: CornerStyle,
) -> Option<SkiaPath> {
    let (tl, tr, br, bl, chamfer) = match corner {
        CornerStyle::Square => (0.0, 0.0, 0.0, 0.0, false),
        CornerStyle::Rounded(r) => (r, r, r, r, false),
        CornerStyle::Chamfer(c) => (c, c, c, c, true),
    };
    if chamfer {
        build_chamfer_path(x, y, w, h, tl, tr, br, bl)
    } else {
        build_rounded_path(x, y, w, h, tl, tr, br, bl)
    }
}

pub(crate) fn build_chamfer_path(
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    tl: f32,
    tr: f32,
    br: f32,
    bl: f32,
) -> Option<SkiaPath> {
    if w <= 0.0 || h <= 0.0 {
        return None;
    }
    let cap = (w / 2.0).min(h / 2.0);
    let tl = tl.clamp(0.0, cap);
    let tr = tr.clamp(0.0, cap);
    let br = br.clamp(0.0, cap);
    let bl = bl.clamp(0.0, cap);
    let r = x + w;
    let b = y + h;

    let mut pb = PathBuilder::new();
    pb.move_to(x + tl, y);
    pb.line_to(r - tr, y);
    if tr > 0.0 {
        pb.line_to(r, y + tr);
    }
    pb.line_to(r, b - br);
    if br > 0.0 {
        pb.line_to(r - br, b);
    }
    pb.line_to(x + bl, b);
    if bl > 0.0 {
        pb.line_to(x, b - bl);
    }
    pb.line_to(x, y + tl);
    pb.close();
    pb.finish()
}

pub(crate) fn build_rounded_path(
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    tl: f32,
    tr: f32,
    br: f32,
    bl: f32,
) -> Option<SkiaPath> {
    if w <= 0.0 || h <= 0.0 {
        return None;
    }
    let cap = (w / 2.0).min(h / 2.0);
    let tl = tl.clamp(0.0, cap);
    let tr = tr.clamp(0.0, cap);
    let br = br.clamp(0.0, cap);
    let bl = bl.clamp(0.0, cap);
    let k = 0.552_284_8_f32;
    let r = x + w;
    let b = y + h;

    let mut pb = PathBuilder::new();
    pb.move_to(x + tl, y);
    pb.line_to(r - tr, y);
    if tr > 0.0 {
        pb.cubic_to(r - tr + tr * k, y, r, y + tr - tr * k, r, y + tr);
    }
    pb.line_to(r, b - br);
    if br > 0.0 {
        pb.cubic_to(r, b - br + br * k, r - br + br * k, b, r - br, b);
    }
    pb.line_to(x + bl, b);
    if bl > 0.0 {
        pb.cubic_to(x + bl - bl * k, b, x, b - bl + bl * k, x, b - bl);
    }
    pb.line_to(x, y + tl);
    if tl > 0.0 {
        pb.cubic_to(x, y + tl - tl * k, x + tl - tl * k, y, x + tl, y);
    }
    pb.close();
    pb.finish()
}

/// Fast separable 2-pass box blur on premultiplied RGBA pixmap (used for neon glow).
pub(crate) fn box_blur_pixmap(src: &Pixmap, radius: u32) -> Pixmap {
    let w = src.width() as usize;
    let h = src.height() as usize;
    let Some(mut out) = Pixmap::new(src.width(), src.height()) else {
        return src.clone();
    };
    out.data_mut().copy_from_slice(src.data());
    if radius == 0 || w == 0 || h == 0 {
        return out;
    }

    let r = radius as i32;
    let mut tmp = vec![0u8; w * h * 4];

    for _pass in 0..2 {
        // Horizontal pass
        {
            let data = out.data();
            for y in 0..h {
                for x in 0..w {
                    let mut sr = 0u32;
                    let mut sg = 0u32;
                    let mut sb = 0u32;
                    let mut sa = 0u32;
                    let mut count = 0u32;
                    let x0 = (x as i32 - r).max(0) as usize;
                    let x1 = (x as i32 + r).min(w as i32 - 1) as usize;
                    for ix in x0..=x1 {
                        let idx = (y * w + ix) * 4;
                        sr += data[idx] as u32;
                        sg += data[idx + 1] as u32;
                        sb += data[idx + 2] as u32;
                        sa += data[idx + 3] as u32;
                        count += 1;
                    }
                    let idx = (y * w + x) * 4;
                    tmp[idx] = (sr / count) as u8;
                    tmp[idx + 1] = (sg / count) as u8;
                    tmp[idx + 2] = (sb / count) as u8;
                    tmp[idx + 3] = (sa / count) as u8;
                }
            }
        }
        // Vertical pass
        {
            let data = out.data_mut();
            for y in 0..h {
                let y0 = (y as i32 - r).max(0) as usize;
                let y1 = (y as i32 + r).min(h as i32 - 1) as usize;
                let count = (y1 - y0 + 1) as u32;
                for x in 0..w {
                    let mut sr = 0u32;
                    let mut sg = 0u32;
                    let mut sb = 0u32;
                    let mut sa = 0u32;
                    for iy in y0..=y1 {
                        let idx = (iy * w + x) * 4;
                        sr += tmp[idx] as u32;
                        sg += tmp[idx + 1] as u32;
                        sb += tmp[idx + 2] as u32;
                        sa += tmp[idx + 3] as u32;
                    }
                    let idx = (y * w + x) * 4;
                    data[idx] = (sr / count) as u8;
                    data[idx + 1] = (sg / count) as u8;
                    data[idx + 2] = (sb / count) as u8;
                    data[idx + 3] = (sa / count) as u8;
                }
            }
        }
    }

    out
}

pub(crate) fn draw_glow_stroke(
    dst: &mut Pixmap,
    path: &SkiaPath,
    stroke_width: f32,
    color: [u8; 4],
    radius: u32,
    intensity: f32,
) {
    if radius == 0 || intensity <= 0.01 || color[3] == 0 {
        return;
    }
    let Some(mut glow_buf) = Pixmap::new(dst.width(), dst.height()) else {
        return;
    };
    let mut paint = Paint::default();
    paint.anti_alias = true;
    paint.set_color(Color::from_rgba8(color[0], color[1], color[2], color[3]));
    let mut stroke = Stroke::default();
    stroke.width = (stroke_width + radius as f32 * 0.6).max(2.0);
    stroke.line_join = LineJoin::Round;
    stroke.line_cap = LineCap::Round;
    glow_buf.stroke_path(path, &paint, &stroke, Transform::identity(), None);

    let blurred = box_blur_pixmap(&glow_buf, radius);
    let mut pm_paint = tiny_skia::PixmapPaint::default();
    pm_paint.opacity = intensity.clamp(0.0, 2.0).min(1.0);
    pm_paint.blend_mode = BlendMode::SourceOver;
    dst.draw_pixmap(0, 0, blurred.as_ref(), &pm_paint, Transform::identity(), None);
}

pub(crate) fn draw_hud_brackets(
    dst: &mut Pixmap,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    len: f32,
    color: [u8; 4],
    thickness: f32,
) {
    if len <= 1.0 || color[3] == 0 {
        return;
    }
    let l = len.min(w * 0.35).min(h * 0.45);
    let r = x + w;
    let b = y + h;
    let mut pb = PathBuilder::new();
    // TL
    pb.move_to(x, y + l);
    pb.line_to(x, y);
    pb.line_to(x + l, y);
    // TR
    pb.move_to(r - l, y);
    pb.line_to(r, y);
    pb.line_to(r, y + l);
    // BR
    pb.move_to(r, b - l);
    pb.line_to(r, b);
    pb.line_to(r - l, b);
    // BL
    pb.move_to(x + l, b);
    pb.line_to(x, b);
    pb.line_to(x, b - l);

    if let Some(path) = pb.finish() {
        let mut paint = Paint::default();
        paint.anti_alias = true;
        paint.set_color(Color::from_rgba8(color[0], color[1], color[2], color[3]));
        let mut stroke = Stroke::default();
        stroke.width = thickness.max(1.0);
        stroke.line_cap = LineCap::Square;
        dst.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
    }
}

pub(crate) fn measure_text_width(
    text: &str,
    size_px: f32,
    letter_spacing: f32,
    font_bytes: Option<&[u8]>,
) -> f32 {
    let Some(bytes) = font_bytes else {
        return text.chars().count() as f32 * (size_px * 0.6 + letter_spacing);
    };
    let Ok(font) = FontRef::try_from_slice(bytes) else {
        return text.chars().count() as f32 * (size_px * 0.6 + letter_spacing);
    };
    let scaled = font.as_scaled(PxScale::from(size_px));
    let mut width = 0.0_f32;
    let mut prev: Option<ab_glyph::GlyphId> = None;
    for ch in text.chars() {
        let gid = font.glyph_id(ch);
        if let Some(p) = prev {
            width += scaled.kern(p, gid) + letter_spacing;
        }
        width += scaled.h_advance(gid);
        prev = Some(gid);
    }
    width
}

/// Rasterizes UTF-8 text onto a premultiplied RGBA `Pixmap` using `ab_glyph`.
/// `(x, y)` is the top-left baseline anchor (`y` is baseline).
pub(crate) fn draw_text_on_pixmap(
    pixmap: &mut Pixmap,
    text: &str,
    x: f32,
    baseline_y: f32,
    size_px: f32,
    letter_spacing: f32,
    color: [u8; 4],
    font_bytes: Option<&[u8]>,
) {
    if text.is_empty() || color[3] == 0 {
        return;
    }
    let Some(bytes) = font_bytes else {
        return;
    };
    let Ok(font) = FontRef::try_from_slice(bytes) else {
        return;
    };
    let scale = PxScale::from(size_px);
    let scaled = font.as_scaled(scale);

    let pm_w = pixmap.width() as i32;
    let pm_h = pixmap.height() as i32;
    let data = pixmap.data_mut();

    let sr = color[0] as f32 / 255.0;
    let sg = color[1] as f32 / 255.0;
    let sb = color[2] as f32 / 255.0;
    let sa_base = color[3] as f32 / 255.0;

    let mut caret_x = x;
    let mut prev: Option<ab_glyph::GlyphId> = None;

    for ch in text.chars() {
        let gid = font.glyph_id(ch);
        if let Some(p) = prev {
            caret_x += scaled.kern(p, gid) + letter_spacing;
        }
        let glyph = gid.with_scale_and_position(scale, ab_glyph::point(caret_x, baseline_y));
        if let Some(outlined) = font.outline_glyph(glyph) {
            let bb = outlined.px_bounds();
            outlined.draw(|gx, gy, cov| {
                let px = bb.min.x as i32 + gx as i32;
                let py = bb.min.y as i32 + gy as i32;
                if px < 0 || py < 0 || px >= pm_w || py >= pm_h {
                    return;
                }
                let src_a = (cov * sa_base).clamp(0.0, 1.0);
                if src_a <= 0.001 {
                    return;
                }
                let idx = (py as usize * pm_w as usize + px as usize) * 4;
                let dst_r = data[idx] as f32 / 255.0;
                let dst_g = data[idx + 1] as f32 / 255.0;
                let dst_b = data[idx + 2] as f32 / 255.0;
                let dst_a = data[idx + 3] as f32 / 255.0;
                let inv = 1.0 - src_a;
                // Premultiplied SourceOver
                data[idx] = ((sr * src_a + dst_r * inv) * 255.0).round().clamp(0.0, 255.0) as u8;
                data[idx + 1] = ((sg * src_a + dst_g * inv) * 255.0).round().clamp(0.0, 255.0) as u8;
                data[idx + 2] = ((sb * src_a + dst_b * inv) * 255.0).round().clamp(0.0, 255.0) as u8;
                data[idx + 3] = ((src_a + dst_a * inv) * 255.0).round().clamp(0.0, 255.0) as u8;
            });
        }
        caret_x += scaled.h_advance(gid);
        prev = Some(gid);
    }
}

fn fill_card_paint<'a>(
    style: &CardStyle,
    x: f32,
    y: f32,
    w: f32,
) -> Paint<'a> {
    let mut paint = Paint::default();
    paint.anti_alias = true;
    let c0 = Color::from_rgba8(
        style.fill_color[0],
        style.fill_color[1],
        style.fill_color[2],
        style.fill_color[3],
    );
    if let Some(end) = style.fill_end_color {
        let c1 = Color::from_rgba8(end[0], end[1], end[2], end[3]);
        if let Some(shader) = LinearGradient::new(
            Point::from_xy(x, y),
            Point::from_xy(x + w, y),
            vec![GradientStop::new(0.0, c0), GradientStop::new(1.0, c1)],
            SpreadMode::Pad,
            Transform::identity(),
        ) {
            paint.shader = shader;
            return paint;
        }
    }
    paint.set_color(c0);
    paint
}

fn crop_rgba(img: &RgbaImage, x: u32, y: u32, w: u32, h: u32) -> RgbaImage {
    let mut out = RgbaImage::new(w, h);
    for dy in 0..h {
        for dx in 0..w {
            out.put_pixel(dx, dy, *img.get_pixel(x + dx, y + dy));
        }
    }
    out
}

fn slice_into_nine(
    img: &RgbaImage,
    left_w: u32,
    center_w: u32,
    right_w: u32,
    top_h: u32,
    mid_h: u32,
    bot_h: u32,
) -> NineSliceSet {
    NineSliceSet {
        nw: crop_rgba(img, 0, 0, left_w, top_h),
        n: crop_rgba(img, left_w, 0, center_w, top_h),
        ne: crop_rgba(img, left_w + center_w, 0, right_w, top_h),
        w: crop_rgba(img, 0, top_h, left_w, mid_h),
        c: crop_rgba(img, left_w, top_h, center_w, mid_h),
        e: crop_rgba(img, left_w + center_w, top_h, right_w, mid_h),
        sw: crop_rgba(img, 0, top_h + mid_h, left_w, bot_h),
        s: crop_rgba(img, left_w, top_h + mid_h, center_w, bot_h),
        se: crop_rgba(img, left_w + center_w, top_h + mid_h, right_w, bot_h),
    }
}

/// Generates a pixel-exact 9-slice RGBA image set for a boot menu item card.
pub fn generate_card_nine_slice(
    style: &CardStyle,
    item_height: u32,
    font_bytes: Option<&[u8]>,
) -> NineSliceSet {
    let pad = if style.glow_intensity > 0.01 {
        style.glow_radius
    } else {
        0
    };
    let corner_px = style.corner_style.max_extent().ceil() as u32;
    let bracket_px = if style.hud_brackets {
        style.bracket_len.ceil() as u32
    } else {
        0
    };
    let stroke_px = style.stroke_width.ceil().max(1.0) as u32;

    let min_edge = (pad + corner_px.max(bracket_px).max(stroke_px) + 2).max(4);
    let badge_font_px = ((item_height as f32) * 0.36).clamp(10.0, 18.0);
    let badge_text_w = if style.right_badge.trim().is_empty() {
        0.0
    } else {
        measure_text_width(style.right_badge.trim(), badge_font_px, 0.8, font_bytes)
    };

    let indicator_extra = if style.left_indicator { 18 } else { 0 };
    let badge_extra = if badge_text_w > 0.0 {
        badge_text_w.ceil() as u32 + 20
    } else {
        0
    };

    let left_w = (min_edge + indicator_extra).max(6);
    let right_w = (min_edge + badge_extra).max(6);
    let center_w = 16;

    let total_h = item_height.max(16) + pad * 2;
    let cap_h = (total_h / 2).saturating_sub(1).max(1);
    let top_h = min_edge.min(cap_h).max(2);
    let bot_h = min_edge.min(cap_h).max(2);
    let mid_h = total_h.saturating_sub(top_h + bot_h).max(2);
    let master_h = top_h + mid_h + bot_h;
    let master_w = left_w + center_w + right_w;

    let mut pixmap = Pixmap::new(master_w, master_h).expect("non-zero 9-slice pixmap");

    let bx = pad as f32 + style.stroke_width * 0.5;
    let by = pad as f32 + style.stroke_width * 0.5;
    let bw = (master_w as f32 - pad as f32 * 2.0 - style.stroke_width).max(2.0);
    let bh = (master_h as f32 - pad as f32 * 2.0 - style.stroke_width).max(2.0);

    if let Some(path) = build_box_path(bx, by, bw, bh, style.corner_style) {
        draw_glow_stroke(
            &mut pixmap,
            &path,
            style.stroke_width,
            style.glow_color,
            style.glow_radius,
            style.glow_intensity,
        );

        let fill_paint = fill_card_paint(style, bx, by, bw);
        pixmap.fill_path(&path, &fill_paint, FillRule::Winding, Transform::identity(), None);

        if style.stroke_color[3] > 0 && style.stroke_width > 0.0 {
            let mut sp = Paint::default();
            sp.anti_alias = true;
            sp.set_color(Color::from_rgba8(
                style.stroke_color[0],
                style.stroke_color[1],
                style.stroke_color[2],
                style.stroke_color[3],
            ));
            let mut st = Stroke::default();
            st.width = style.stroke_width;
            st.line_join = LineJoin::Round;
            pixmap.stroke_path(&path, &sp, &st, Transform::identity(), None);
        }
    }

    if style.hud_brackets {
        draw_hud_brackets(
            &mut pixmap,
            bx,
            by,
            bw,
            bh,
            style.bracket_len,
            style.bracket_color,
            (style.stroke_width + 0.8).max(1.8),
        );
    }

    // Left ▶ indicator baked into `_w.png`
    if style.left_indicator {
        let cy = master_h as f32 / 2.0;
        let tri_h = (mid_h as f32 * 0.48).clamp(6.0, 14.0);
        let tri_w = tri_h * 0.72;
        let tx = (left_w as f32 - tri_w - 4.0).max(bx + 3.0);
        let mut pb = PathBuilder::new();
        pb.move_to(tx, cy - tri_h / 2.0);
        pb.line_to(tx + tri_w, cy);
        pb.line_to(tx, cy + tri_h / 2.0);
        pb.close();
        if let Some(tri) = pb.finish() {
            let mut tp = Paint::default();
            tp.anti_alias = true;
            tp.set_color(Color::from_rgba8(
                style.indicator_color[0],
                style.indicator_color[1],
                style.indicator_color[2],
                style.indicator_color[3],
            ));
            pixmap.fill_path(&tri, &tp, FillRule::Winding, Transform::identity(), None);
        }
    }

    // Right static status badge baked into `_e.png`
    let badge = style.right_badge.trim();
    if !badge.is_empty() {
        let badge_w = badge_text_w + 10.0;
        let badge_h = (badge_font_px + 6.0).min(mid_h as f32);
        let badge_x = (master_w as f32 - min_edge as f32 - badge_w - 2.0)
            .max((left_w + center_w + 2) as f32);
        let badge_y = (master_h as f32 - badge_h) / 2.0;

        if style.badge_bg_color[3] > 0 {
            if let Some(bp) = build_box_path(badge_x, badge_y, badge_w, badge_h, CornerStyle::Rounded(3.0)) {
                let mut paint = Paint::default();
                paint.anti_alias = true;
                paint.set_color(Color::from_rgba8(
                    style.badge_bg_color[0],
                    style.badge_bg_color[1],
                    style.badge_bg_color[2],
                    style.badge_bg_color[3],
                ));
                pixmap.fill_path(&bp, &paint, FillRule::Winding, Transform::identity(), None);
            }
        }
        let baseline_y = master_h as f32 / 2.0 + badge_font_px * 0.34;
        draw_text_on_pixmap(
            &mut pixmap,
            badge,
            badge_x + 5.0,
            baseline_y,
            badge_font_px,
            0.8,
            style.badge_color,
            font_bytes,
        );
    }

    let rgba = pixmap_to_rgba_image(&pixmap);
    slice_into_nine(&rgba, left_w, center_w, right_w, top_h, mid_h, bot_h)
}

/// Generates 9-slice sets `(bar_set, prog_set)` for GRUB2 `+ progress_bar`.
pub fn generate_progress_bar_nine_slice(style: &ProgressBarStyle) -> (NineSliceSet, NineSliceSet) {
    let h = style.height.max(8);
    let corner = style.bar_corner.max_extent().ceil() as u32;
    let edge_w = (corner + 3).max(4);
    let edge_h = (corner + 2).min((h / 2).saturating_sub(1).max(1)).max(2);
    let mid_h = h.saturating_sub(edge_h * 2).max(2);
    let total_h = edge_h * 2 + mid_h;

    // 1. Outer bar shell (`bar_*.png`)
    let bar_center_w = 16;
    let bar_w = edge_w * 2 + bar_center_w;
    let mut bar_pm = Pixmap::new(bar_w, total_h).expect("bar pixmap");
    let sw = style.bar_stroke_width.max(0.0);
    if let Some(path) = build_box_path(
        sw * 0.5,
        sw * 0.5,
        (bar_w as f32 - sw).max(1.0),
        (total_h as f32 - sw).max(1.0),
        style.bar_corner,
    ) {
        let mut fp = Paint::default();
        fp.anti_alias = true;
        fp.set_color(Color::from_rgba8(
            style.bar_fill[0],
            style.bar_fill[1],
            style.bar_fill[2],
            style.bar_fill[3],
        ));
        bar_pm.fill_path(&path, &fp, FillRule::Winding, Transform::identity(), None);
        if style.bar_stroke[3] > 0 && sw > 0.0 {
            let mut sp = Paint::default();
            sp.anti_alias = true;
            sp.set_color(Color::from_rgba8(
                style.bar_stroke[0],
                style.bar_stroke[1],
                style.bar_stroke[2],
                style.bar_stroke[3],
            ));
            let mut st = Stroke::default();
            st.width = sw;
            bar_pm.stroke_path(&path, &sp, &st, Transform::identity(), None);
        }
    }
    let bar_rgba = pixmap_to_rgba_image(&bar_pm);
    let bar_set = slice_into_nine(&bar_rgba, edge_w, bar_center_w, edge_w, edge_h, mid_h, edge_h);

    // 2. Inner progress fill (`prog_*.png`)
    let is_discrete = matches!(
        style.prog_kind,
        ProgressFillKind::EnergyCells
            | ProgressFillKind::SlantedEnergy
            | ProgressFillKind::ChevronEnergy
    );
    let pad = if style.prog_glow_intensity > 0.01 {
        style.prog_glow_radius.min(4)
    } else {
        0
    };
    let cw_cell = style.cell_width.clamp(4.0, 48.0);
    let cg_cell = style.cell_gap.clamp(1.0, 24.0);
    let pitch = (cw_cell + cg_cell).round().max(6.0) as u32;

    let prog_center_w = if is_discrete {
        // Use a multiple of pitch for seamless tiling in GRUB2
        (pitch * 12).clamp(48, 320)
    } else {
        24
    };
    let prog_edge_w = if is_discrete {
        2
    } else {
        (corner + pad + 2).max(4)
    };
    let prog_w = prog_edge_w * 2 + prog_center_w;
    let prog_h = total_h + pad * 2;
    let p_edge_h = if is_discrete {
        2
    } else {
        (edge_h + pad).min((prog_h / 2).saturating_sub(1).max(1)).max(2)
    };
    let p_mid_h = prog_h.saturating_sub(p_edge_h * 2).max(2);
    let p_total_h = p_edge_h * 2 + p_mid_h;

    let mut prog_pm = Pixmap::new(prog_w, p_total_h).expect("prog pixmap");
    let ix = pad as f32 + 1.0;
    let iy = pad as f32 + 2.0;
    let iw = (prog_w as f32 - (pad as f32 + 1.0) * 2.0).max(2.0);
    let ih = (p_total_h as f32 - (pad as f32 + 2.0) * 2.0).max(2.0);

    if !is_discrete {
        if let Some(path) = build_box_path(ix, iy, iw, ih, style.bar_corner) {
            draw_glow_stroke(
                &mut prog_pm,
                &path,
                1.5,
                style.prog_glow_color,
                style.prog_glow_radius,
                style.prog_glow_intensity,
            );
            let mut fp = Paint::default();
            fp.anti_alias = true;
            if style.prog_kind == ProgressFillKind::PlasmaGradient {
                let c0 = Color::from_rgba8(
                    style.prog_color[0],
                    style.prog_color[1],
                    style.prog_color[2],
                    style.prog_color[3],
                );
                let c1 = Color::from_rgba8(
                    style.prog_accent_color[0],
                    style.prog_accent_color[1],
                    style.prog_accent_color[2],
                    style.prog_accent_color[3],
                );
                if let Some(shader) = LinearGradient::new(
                    Point::from_xy(ix, iy),
                    Point::from_xy(ix + iw, iy),
                    vec![GradientStop::new(0.0, c0), GradientStop::new(1.0, c1)],
                    SpreadMode::Pad,
                    Transform::identity(),
                ) {
                    fp.shader = shader;
                } else {
                    fp.set_color(c0);
                }
            } else {
                fp.set_color(Color::from_rgba8(
                    style.prog_color[0],
                    style.prog_color[1],
                    style.prog_color[2],
                    style.prog_color[3],
                ));
            }
            prog_pm.fill_path(&path, &fp, FillRule::Winding, Transform::identity(), None);
        }
    }

    match style.prog_kind {
        ProgressFillKind::Solid => {}
        ProgressFillKind::PlasmaGradient => {
            // Bright horizontal inner core line
            let core_h = (ih * 0.28).clamp(2.0, 6.0);
            let core_y = iy + (ih - core_h) / 2.0;
            if let Some(cr) = tiny_skia::Rect::from_xywh(ix + 2.0, core_y, (iw - 4.0).max(1.0), core_h) {
                let mut cp = Paint::default();
                cp.anti_alias = true;
                cp.set_color(Color::from_rgba8(255, 255, 255, 130));
                prog_pm.fill_rect(cr, &cp, Transform::identity(), None);
            }
        }
        ProgressFillKind::DiagonalStripes => {
            let mut sp = Paint::default();
            sp.anti_alias = true;
            sp.set_color(Color::from_rgba8(
                style.prog_accent_color[0],
                style.prog_accent_color[1],
                style.prog_accent_color[2],
                style.prog_accent_color[3],
            ));
            let mut st = Stroke::default();
            st.width = 4.0;
            let mut sx = -ih;
            while sx < iw + ih {
                let mut pb = PathBuilder::new();
                pb.move_to(ix + sx, iy + ih);
                pb.line_to(ix + sx + ih * 0.65, iy);
                if let Some(lp) = pb.finish() {
                    prog_pm.stroke_path(&lp, &sp, &st, Transform::identity(), None);
                }
                sx += 12.0;
            }
        }
        ProgressFillKind::Segmented => {
            let mut sp = Paint::default();
            sp.anti_alias = false;
            sp.set_color(Color::from_rgba8(
                style.prog_accent_color[0],
                style.prog_accent_color[1],
                style.prog_accent_color[2],
                style.prog_accent_color[3],
            ));
            let mut st = Stroke::default();
            st.width = 2.0;
            let mut sx = 8.0;
            while sx < iw {
                let mut pb = PathBuilder::new();
                pb.move_to(ix + sx, iy);
                pb.line_to(ix + sx, iy + ih);
                if let Some(lp) = pb.finish() {
                    prog_pm.stroke_path(&lp, &sp, &st, Transform::identity(), None);
                }
                sx += 8.0;
            }
        }
        ProgressFillKind::EnergyCells
        | ProgressFillKind::SlantedEnergy
        | ProgressFillKind::ChevronEnergy => {
            render_discrete_energy_cells(&mut prog_pm, style, 0.0, iy, prog_w as f32, ih);
        }
    }

    let prog_rgba = pixmap_to_rgba_image(&prog_pm);
    let prog_set = slice_into_nine(
        &prog_rgba,
        prog_edge_w,
        prog_center_w,
        prog_edge_w,
        p_edge_h,
        p_mid_h,
        p_edge_h,
    );

    (bar_set, prog_set)
}

fn lerp_u8(a: u8, b: u8, t: f32) -> u8 {
    (a as f32 + (b as f32 - a as f32) * t.clamp(0.0, 1.0)).round() as u8
}

/// Renders discrete glowing energy cells (`EnergyCells`, `SlantedEnergy`, `ChevronEnergy`)
/// inside `(x0, y0, width, height)` on `pm`.
pub fn render_discrete_energy_cells(
    pm: &mut Pixmap,
    style: &ProgressBarStyle,
    x0: f32,
    y0: f32,
    width: f32,
    height: f32,
) {
    let cw = style.cell_width.clamp(4.0, 48.0);
    let cg = style.cell_gap.clamp(1.0, 24.0);
    let pitch = cw + cg;
    let slant = style.slant_px.clamp(0.0, 24.0);
    let mut cell_paths = Vec::new();

    let mut cx = x0 + 1.0;
    while cx + cw <= x0 + width + pitch {
        let mut pb = PathBuilder::new();
        match style.prog_kind {
            ProgressFillKind::EnergyCells => {
                if let Some(p) = build_box_path(cx, y0, cw, height, CornerStyle::Rounded(2.0)) {
                    let t = ((cx - x0) / width.max(1.0)).clamp(0.0, 1.0);
                    cell_paths.push((p, t));
                }
            }
            ProgressFillKind::SlantedEnergy => {
                pb.move_to(cx + slant, y0);
                pb.line_to(cx + slant + cw, y0);
                pb.line_to(cx + cw, y0 + height);
                pb.line_to(cx, y0 + height);
                pb.close();
                if let Some(p) = pb.finish() {
                    let t = ((cx - x0) / width.max(1.0)).clamp(0.0, 1.0);
                    cell_paths.push((p, t));
                }
            }
            ProgressFillKind::ChevronEnergy => {
                let mid_y = y0 + height / 2.0;
                pb.move_to(cx, y0);
                pb.line_to(cx + cw, y0);
                pb.line_to(cx + cw + slant, mid_y);
                pb.line_to(cx + cw, y0 + height);
                pb.line_to(cx, y0 + height);
                pb.line_to(cx + slant, mid_y);
                pb.close();
                if let Some(p) = pb.finish() {
                    let t = ((cx - x0) / width.max(1.0)).clamp(0.0, 1.0);
                    cell_paths.push((p, t));
                }
            }
            _ => {}
        }
        cx += pitch;
    }

    // Combined glow pass
    if style.prog_glow_radius > 0 && style.prog_glow_intensity > 0.01 && style.prog_glow_color[3] > 0 {
        if let Some(mut gbuf) = Pixmap::new(pm.width(), pm.height()) {
            let mut gp = Paint::default();
            gp.anti_alias = true;
            gp.set_color(Color::from_rgba8(
                style.prog_glow_color[0],
                style.prog_glow_color[1],
                style.prog_glow_color[2],
                style.prog_glow_color[3],
            ));
            for (p, _) in &cell_paths {
                gbuf.fill_path(p, &gp, FillRule::Winding, Transform::identity(), None);
            }
            let blurred = box_blur_pixmap(&gbuf, style.prog_glow_radius.min(8));
            let mut pp = tiny_skia::PixmapPaint::default();
            pp.opacity = style.prog_glow_intensity.clamp(0.0, 1.0);
            pm.draw_pixmap(0, 0, blurred.as_ref(), &pp, Transform::identity(), None);
        }
    }

    // Fill each cell with left-to-right gradient (prog_color -> prog_accent_color)
    for (p, t) in cell_paths {
        let r = lerp_u8(style.prog_color[0], style.prog_accent_color[0], t);
        let g = lerp_u8(style.prog_color[1], style.prog_accent_color[1], t);
        let b = lerp_u8(style.prog_color[2], style.prog_accent_color[2], t);
        let a = lerp_u8(style.prog_color[3], style.prog_accent_color[3], t);
        let mut fp = Paint::default();
        fp.anti_alias = true;
        fp.set_color(Color::from_rgba8(r, g, b, a));
        pm.fill_path(&p, &fp, FillRule::Winding, Transform::identity(), None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageDecoder, ImageFormat};
    use tempfile::tempdir;

    #[test]
    fn test_nine_slice_card_and_progress_dimensions_and_rgba8() {
        let dir = tempdir().unwrap();

        let mut sel = CardStyle::default_selected();
        sel.corner_style = CornerStyle::Chamfer(8.0);
        sel.hud_brackets = true;
        sel.glow_radius = 6;
        sel.glow_intensity = 0.9;
        sel.left_indicator = true;
        sel.right_badge = "[ ACTIVE ]".to_string();

        let sel_set = generate_card_nine_slice(&sel, 44, None);
        sel_set.verify_dimensions().unwrap();
        sel_set.write_to_dir(dir.path(), "select").unwrap();

        let unsel = CardStyle::default_unselected();
        let unsel_set = generate_card_nine_slice(&unsel, 44, None);
        unsel_set.verify_dimensions().unwrap();
        unsel_set.write_to_dir(dir.path(), "item").unwrap();

        let mut pb = ProgressBarStyle::default();
        pb.bar_corner = CornerStyle::Chamfer(4.0);
        for kind in [
            ProgressFillKind::DiagonalStripes,
            ProgressFillKind::EnergyCells,
            ProgressFillKind::SlantedEnergy,
            ProgressFillKind::ChevronEnergy,
            ProgressFillKind::PlasmaGradient,
        ] {
            pb.prog_kind = kind;
            let (bar_set, prog_set) = generate_progress_bar_nine_slice(&pb);
            bar_set.verify_dimensions().unwrap();
            prog_set.verify_dimensions().unwrap();
        }
        pb.prog_kind = ProgressFillKind::SlantedEnergy;
        let (bar_set, prog_set) = generate_progress_bar_nine_slice(&pb);
        bar_set.write_to_dir(dir.path(), "bar").unwrap();
        prog_set.write_to_dir(dir.path(), "prog").unwrap();

        for prefix in ["select", "item", "bar", "prog"] {
            for suffix in ["nw", "n", "ne", "w", "c", "e", "sw", "s", "se"] {
                let p = dir.path().join(format!("{prefix}_{suffix}.png"));
                let reader = image::ImageReader::open(&p).unwrap();
                assert_eq!(reader.format(), Some(ImageFormat::Png));
                let decoder = reader.into_decoder().unwrap();
                assert_eq!(decoder.color_type(), ColorType::Rgba8);
            }
        }
    }
}

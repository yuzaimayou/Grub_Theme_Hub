use crate::core::layers::{rasterize_layers_onto_pixmap, LayerItem};
use crate::core::model::{CanvasShape, ImageFitMode, Resolution, ShapeKind};
use image::codecs::png::{CompressionType, FilterType as PngFilter, PngEncoder};
use image::imageops::FilterType;
use image::{ColorType, DynamicImage, ImageEncoder, Rgb, RgbImage};
use std::fs::File;
use std::io::BufWriter;
use std::path::Path;
use thiserror::Error;
use tiny_skia::{
    BlendMode, Color, FillRule, LineCap, LineJoin, Paint, Path as SkiaPath, PathBuilder, Pixmap,
    Stroke as SkiaStroke, Transform,
};

#[derive(Debug, Error)]
pub enum ImageProcError {
    #[error("Failed to open/decode image: {0}")]
    Decode(#[from] image::ImageError),
    #[error("Failed to create output file: {0}")]
    Io(#[from] std::io::Error),
}

/// Processes a source image into a GRUB2-compatible 8-bit RGB (no alpha) non-interlaced PNG
/// at the exact `target` resolution, applying `fit_mode` and `overlay_opacity`.
pub fn process_background_image(
    source_path: &Path,
    output_path: &Path,
    target: Resolution,
    fit_mode: ImageFitMode,
    overlay_opacity: f32,
) -> Result<(), ImageProcError> {
    process_background_with_shapes(source_path, output_path, target, fit_mode, overlay_opacity, &[])
}

/// Same as `process_background_image`, additionally rasterizing the non-destructive vector `shapes`
/// onto the background (after crop/resize and darkening overlay) via `tiny-skia`.
pub fn process_background_with_shapes(
    source_path: &Path,
    output_path: &Path,
    target: Resolution,
    fit_mode: ImageFitMode,
    overlay_opacity: f32,
    shapes: &[CanvasShape],
) -> Result<(), ImageProcError> {
    let img = image::open(source_path)?;
    let mut rgb = process_dynamic_image(&img, target, fit_mode, overlay_opacity);
    rasterize_shapes_onto_rgb(&mut rgb, shapes);
    write_grub_png(&rgb, output_path)
}

/// Processes an in-memory `DynamicImage` into an 8-bit `RgbImage` at `target` resolution.
pub fn process_dynamic_image(
    img: &DynamicImage,
    target: Resolution,
    fit_mode: ImageFitMode,
    overlay_opacity: f32,
) -> RgbImage {
    let resized = match fit_mode {
        ImageFitMode::CropFill => img.resize_to_fill(target.width, target.height, FilterType::Lanczos3),
        ImageFitMode::FitContain => {
            let scaled = img.resize(target.width, target.height, FilterType::Lanczos3);
            let mut canvas = DynamicImage::new_rgb8(target.width, target.height);
            let x = (target.width.saturating_sub(scaled.width())) / 2;
            let y = (target.height.saturating_sub(scaled.height())) / 2;
            image::imageops::overlay(&mut canvas, &scaled, x as i64, y as i64);
            canvas
        }
    };

    // Convert to 8-bit RGB without alpha channel (required by GRUB2).
    let mut rgb = resized.to_rgb8();

    let opacity = overlay_opacity.clamp(0.0, 0.95);
    if opacity > 0.0 {
        let factor = 1.0 - opacity;
        for pixel in rgb.pixels_mut() {
            pixel[0] = ((pixel[0] as f32) * factor).round() as u8;
            pixel[1] = ((pixel[1] as f32) * factor).round() as u8;
            pixel[2] = ((pixel[2] as f32) * factor).round() as u8;
        }
    }

    rgb
}

/// Processes a source image and rasterizes both parametric `layers` and `shapes` onto it,
/// outputting an 8-bit RGB non-interlaced PNG compatible with GRUB2.
pub fn process_background_full(
    source_path: &Path,
    output_path: &Path,
    target: Resolution,
    fit_mode: ImageFitMode,
    overlay_opacity: f32,
    layers: &[LayerItem],
    shapes: &[CanvasShape],
    default_font_bytes: Option<&[u8]>,
) -> Result<(), ImageProcError> {
    let img = image::open(source_path)?;
    let mut rgb = process_dynamic_image(&img, target, fit_mode, overlay_opacity);
    rasterize_layers_onto_rgb(&mut rgb, layers, default_font_bytes);
    rasterize_shapes_onto_rgb(&mut rgb, shapes);
    write_grub_png(&rgb, output_path)
}

/// Generates a solid fallback background and rasterizes both `layers` and `shapes` onto it.
pub fn generate_solid_background_full(
    output_path: &Path,
    target: Resolution,
    color: [u8; 3],
    layers: &[LayerItem],
    shapes: &[CanvasShape],
    default_font_bytes: Option<&[u8]>,
) -> Result<(), ImageProcError> {
    let mut img = RgbImage::from_pixel(target.width, target.height, Rgb(color));
    rasterize_layers_onto_rgb(&mut img, layers, default_font_bytes);
    rasterize_shapes_onto_rgb(&mut img, shapes);
    write_grub_png(&img, output_path)
}

/// Rasterizes parametric `layers` onto an opaque 8-bit `RgbImage`.
pub fn rasterize_layers_onto_rgb(
    rgb: &mut RgbImage,
    layers: &[LayerItem],
    default_font_bytes: Option<&[u8]>,
) {
    if layers.is_empty() || rgb.width() == 0 || rgb.height() == 0 {
        return;
    }
    let Some(mut pixmap) = Pixmap::new(rgb.width(), rgb.height()) else {
        return;
    };
    let dst = pixmap.data_mut();
    for (src_px, dst_px) in rgb.as_raw().chunks_exact(3).zip(dst.chunks_exact_mut(4)) {
        dst_px[0] = src_px[0];
        dst_px[1] = src_px[1];
        dst_px[2] = src_px[2];
        dst_px[3] = 255;
    }
    rasterize_layers_onto_pixmap(&mut pixmap, layers, default_font_bytes);
    let src = pixmap.data();
    for (src_px, dst_px) in src.chunks_exact(4).zip(rgb.as_mut().chunks_exact_mut(3)) {
        dst_px[0] = src_px[0];
        dst_px[1] = src_px[1];
        dst_px[2] = src_px[2];
    }
}

/// Generates a solid dark fallback background when no image is selected.
pub fn generate_solid_background(output_path: &Path, target: Resolution, color: [u8; 3]) -> Result<(), ImageProcError> {
    generate_solid_background_with_shapes(output_path, target, color, &[])
}

/// Generates a solid fallback background and rasterizes `shapes` onto it.
pub fn generate_solid_background_with_shapes(
    output_path: &Path,
    target: Resolution,
    color: [u8; 3],
    shapes: &[CanvasShape],
) -> Result<(), ImageProcError> {
    let mut img = RgbImage::from_pixel(target.width, target.height, Rgb(color));
    rasterize_shapes_onto_rgb(&mut img, shapes);
    write_grub_png(&img, output_path)
}

/// Rasterizes vector `shapes` onto an opaque 8-bit `RgbImage` using `tiny-skia`
/// with anti-aliasing, smooth rounded corners, and `SourceOver` alpha blending.
pub fn rasterize_shapes_onto_rgb(rgb: &mut RgbImage, shapes: &[CanvasShape]) {
    if shapes.is_empty() || rgb.width() == 0 || rgb.height() == 0 {
        return;
    }
    let Some(mut pixmap) = Pixmap::new(rgb.width(), rgb.height()) else {
        return;
    };

    // Copy opaque RGB into premultiplied RGBA pixmap (alpha = 255).
    let dst = pixmap.data_mut();
    for (src_px, dst_px) in rgb.as_raw().chunks_exact(3).zip(dst.chunks_exact_mut(4)) {
        dst_px[0] = src_px[0];
        dst_px[1] = src_px[1];
        dst_px[2] = src_px[2];
        dst_px[3] = 255;
    }

    for shape in shapes {
        let Some(path) = build_shape_path(shape) else {
            continue;
        };

        if shape.kind != ShapeKind::Line && shape.fill_color[3] > 0 {
            let mut paint = Paint::default();
            paint.anti_alias = true;
            paint.blend_mode = BlendMode::SourceOver;
            paint.set_color(Color::from_rgba8(
                shape.fill_color[0],
                shape.fill_color[1],
                shape.fill_color[2],
                shape.fill_color[3],
            ));
            pixmap.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
        }

        if shape.stroke_color[3] > 0 && shape.stroke_width > 0.0 {
            let mut paint = Paint::default();
            paint.anti_alias = true;
            paint.blend_mode = BlendMode::SourceOver;
            paint.set_color(Color::from_rgba8(
                shape.stroke_color[0],
                shape.stroke_color[1],
                shape.stroke_color[2],
                shape.stroke_color[3],
            ));
            let mut stroke = SkiaStroke::default();
            stroke.width = shape.stroke_width;
            stroke.line_cap = LineCap::Round;
            stroke.line_join = LineJoin::Round;
            pixmap.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
        }
    }

    // Because the base pixmap is fully opaque (alpha = 255), premultiplied SourceOver output
    // remains alpha = 255, so RGB channels transfer directly back without un-premultiplication.
    let src = pixmap.data();
    for (src_px, dst_px) in src.chunks_exact(4).zip(rgb.as_mut().chunks_exact_mut(3)) {
        dst_px[0] = src_px[0];
        dst_px[1] = src_px[1];
        dst_px[2] = src_px[2];
    }
}

fn build_shape_path(shape: &CanvasShape) -> Option<SkiaPath> {
    let mut pb = PathBuilder::new();
    match shape.kind {
        ShapeKind::Line => {
            pb.move_to(shape.x, shape.y);
            pb.line_to(shape.x + shape.w, shape.y + shape.h);
        }
        ShapeKind::Rect => {
            let (x, y, w, h) = shape.bounds();
            if w <= 0.0 || h <= 0.0 {
                return None;
            }
            let rect = tiny_skia::Rect::from_xywh(x, y, w, h)?;
            pb.push_rect(rect);
        }
        ShapeKind::RoundedRect => {
            let (x, y, w, h) = shape.bounds();
            if w <= 0.0 || h <= 0.0 {
                return None;
            }
            let r = shape.corner_radius.max(0.0).min(w / 2.0).min(h / 2.0);
            if r <= 0.5 {
                let rect = tiny_skia::Rect::from_xywh(x, y, w, h)?;
                pb.push_rect(rect);
            } else {
                // Cubic Bezier approximation for quarter-circle (kappa = 0.55228475)
                let k = r * 0.552_284_8_f32;
                let right = x + w;
                let bottom = y + h;
                pb.move_to(x + r, y);
                pb.line_to(right - r, y);
                pb.cubic_to(right - r + k, y, right, y + r - k, right, y + r);
                pb.line_to(right, bottom - r);
                pb.cubic_to(right, bottom - r + k, right - r + k, bottom, right - r, bottom);
                pb.line_to(x + r, bottom);
                pb.cubic_to(x + r - k, bottom, x, bottom - r + k, x, bottom - r);
                pb.line_to(x, y + r);
                pb.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
                pb.close();
            }
        }
    }
    pb.finish()
}

/// Writes an `RgbImage` as an 8-bit RGB non-interlaced PNG.
pub fn write_grub_png(rgb: &RgbImage, output_path: &Path) -> Result<(), ImageProcError> {
    if let Some(parent) = output_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let file = File::create(output_path)?;
    let writer = BufWriter::new(file);
    let encoder = PngEncoder::new_with_quality(writer, CompressionType::Default, PngFilter::Adaptive);
    encoder.write_image(rgb.as_raw(), rgb.width(), rgb.height(), ColorType::Rgb8.into())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageDecoder, ImageFormat};
    use tempfile::tempdir;

    #[test]
    fn test_crop_fill_and_rgb8_non_interlaced_png() {
        let dir = tempdir().unwrap();
        let src_path = dir.path().join("src.png");
        let out_path = dir.path().join("background.png");

        // Create an RGBA source image (with alpha) at 800x600
        let rgba = image::RgbaImage::from_pixel(800, 600, image::Rgba([200, 100, 50, 128]));
        rgba.save(&src_path).unwrap();

        let target = Resolution::new(1920, 1080);
        process_background_image(&src_path, &out_path, target, ImageFitMode::CropFill, 0.5).unwrap();

        // Verify output PNG dimensions and color type (8-bit RGB, no alpha)
        let reader = image::ImageReader::open(&out_path).unwrap();
        assert_eq!(reader.format(), Some(ImageFormat::Png));
        let decoder = reader.into_decoder().unwrap();
        assert_eq!(decoder.dimensions(), (1920, 1080));
        assert_eq!(decoder.color_type(), ColorType::Rgb8);

        // Verify darkening overlay was applied (200 * 0.5 = 100)
        let loaded = image::open(&out_path).unwrap().to_rgb8();
        let p = loaded.get_pixel(0, 0);
        assert!((p[0] as i32 - 100).abs() <= 2);
        assert!((p[1] as i32 - 50).abs() <= 2);
        assert!((p[2] as i32 - 25).abs() <= 2);
    }

    #[test]
    fn test_rasterize_vector_shapes_outputs_rgb8_png() {
        let dir = tempdir().unwrap();
        let out_path = dir.path().join("bg_shapes.png");

        let shapes = vec![
            CanvasShape {
                kind: ShapeKind::RoundedRect,
                x: 50.0,
                y: 50.0,
                w: 200.0,
                h: 100.0,
                corner_radius: 16.0,
                fill_color: [200, 100, 50, 128],
                stroke_color: [255, 255, 255, 255],
                stroke_width: 2.0,
            },
            CanvasShape {
                kind: ShapeKind::Line,
                x: 10.0,
                y: 10.0,
                w: 100.0,
                h: 0.0,
                corner_radius: 0.0,
                fill_color: [0, 0, 0, 0],
                stroke_color: [0, 255, 0, 255],
                stroke_width: 3.0,
            },
        ];

        generate_solid_background_with_shapes(&out_path, Resolution::new(320, 200), [0, 0, 0], &shapes)
            .unwrap();

        let reader = image::ImageReader::open(&out_path).unwrap();
        assert_eq!(reader.format(), Some(ImageFormat::Png));
        let decoder = reader.into_decoder().unwrap();
        assert_eq!(decoder.dimensions(), (320, 200));
        assert_eq!(decoder.color_type(), ColorType::Rgb8);

        let loaded = image::open(&out_path).unwrap().to_rgb8();
        let inside = loaded.get_pixel(150, 100);
        assert!((inside[0] as i32 - 100).abs() <= 3);
        assert!((inside[1] as i32 - 50).abs() <= 3);
        assert!((inside[2] as i32 - 25).abs() <= 3);

        let outside = loaded.get_pixel(300, 190);
        assert_eq!(outside.0, [0, 0, 0]);
    }

    #[test]
    fn test_rasterize_layers_outputs_rgb8_png() {
        use crate::core::layers::{
            rgba_image_to_premultiplied_pixmap, HudPanelLayer, KeybindBarLayer, LayerKind,
            TextAlign, TextLayer, TextSpan,
        };
        let dir = tempdir().unwrap();
        let out_path = dir.path().join("bg_layers.png");

        // Verify premultiplied alpha conversion (255, 0, 128, 128) -> (~128, 0, 64, 128)
        let straight = image::RgbaImage::from_pixel(2, 2, image::Rgba([255, 0, 128, 128]));
        let pm = rgba_image_to_premultiplied_pixmap(&straight).unwrap();
        let p = pm.pixels()[0];
        assert_eq!(p.alpha(), 128);
        assert!((p.red() as i32 - 128).abs() <= 1);
        assert_eq!(p.green(), 0);
        assert!((p.blue() as i32 - 64).abs() <= 1);

        let layers = vec![
            LayerItem {
                id: 1,
                name: "HUD".to_string(),
                visible: true,
                locked: false,
                kind: LayerKind::HudPanel(HudPanelLayer {
                    x: 40.0,
                    y: 40.0,
                    w: 320.0,
                    h: 200.0,
                    glow_radius: 4,
                    ..HudPanelLayer::default()
                }),
            },
            LayerItem {
                id: 2,
                name: "Title".to_string(),
                visible: true,
                locked: false,
                kind: LayerKind::Text(TextLayer {
                    x: 200.0,
                    y: 60.0,
                    align: TextAlign::Center,
                    default_size_px: 20.0,
                    spans: vec![
                        TextSpan {
                            text: "T1 // ".to_string(),
                            color: [228, 0, 43, 255],
                            bold: true,
                            ..TextSpan::default()
                        },
                        TextSpan {
                            text: "Tiếng Việt".to_string(),
                            color: [255, 255, 255, 255],
                            bold: false,
                            ..TextSpan::default()
                        },
                    ],
                    ..TextLayer::default()
                }),
            },
            LayerItem {
                id: 3,
                name: "Keys".to_string(),
                visible: true,
                locked: false,
                kind: LayerKind::KeybindBar(KeybindBarLayer {
                    x: 50.0,
                    y: 205.0,
                    w: 300.0,
                    h: 28.0,
                    ..KeybindBarLayer::default()
                }),
            },
        ];

        generate_solid_background_full(
            &out_path,
            Resolution::new(400, 280),
            [5, 6, 8],
            &layers,
            &[],
            None,
        )
        .unwrap();

        let reader = image::ImageReader::open(&out_path).unwrap();
        assert_eq!(reader.format(), Some(ImageFormat::Png));
        let decoder = reader.into_decoder().unwrap();
        assert_eq!(decoder.dimensions(), (400, 280));
        assert_eq!(decoder.color_type(), ColorType::Rgb8);
    }
}

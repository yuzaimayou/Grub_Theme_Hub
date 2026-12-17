use crate::core::font_gen::{compile_pf2_font, FontGenError};
use crate::core::image_proc::{
    generate_solid_background_full, process_background_full, ImageProcError,
};
use crate::core::layers::{load_default_system_font_bytes, LayerItem, LayerKind, TextAlign, TextLayer};
use crate::core::model::ThemeConfig;
use crate::core::nine_slice::{
    generate_card_nine_slice, generate_progress_bar_nine_slice, NineSliceError,
};
use crate::core::theme_io::{write_theme_txt, ThemeIoError};
use image::{Rgba, RgbaImage};
use std::path::{Path, PathBuf};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ExportError {
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Image error: {0}")]
    Image(#[from] ImageProcError),
    #[error("Theme IO error: {0}")]
    ThemeIo(#[from] ThemeIoError),
    #[error("Font generation error: {0}")]
    Font(#[from] FontGenError),
    #[error("9-slice generation error: {0}")]
    NineSlice(#[from] NineSliceError),
    #[error("Failed to save auxiliary PNG: {0}")]
    AuxImage(#[from] image::ImageError),
}

#[derive(Debug, Clone)]
pub struct ExportReport {
    pub output_dir: PathBuf,
    pub warnings: Vec<String>,
}

/// Sanitizes a theme name so it is safe as a directory name and in shell/GRUB paths.
pub fn sanitize_theme_name(name: &str) -> String {
    let cleaned: String = name
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches('-');
    if trimmed.is_empty() {
        "grub-theme-studio".to_string()
    } else {
        trimmed.to_string()
    }
}

/// Parses a `#RRGGBB` hex string into RGB bytes.
pub fn parse_hex_rgb(hex: &str) -> Option<[u8; 3]> {
    let s = hex.trim().trim_start_matches('#');
    if s.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&s[0..2], 16).ok()?;
    let g = u8::from_str_radix(&s[2..4], 16).ok()?;
    let b = u8::from_str_radix(&s[4..6], 16).ok()?;
    Some([r, g, b])
}

/// Exports a complete GRUB2 theme directory (safe, no root required):
/// - `theme.txt`
/// - `background.png` (8-bit RGB non-interlaced)
/// - `select_*.png` highlight pixmaps
/// - `<font>.pf2` (if a source `.ttf`/`.otf` is configured and mkfont is available)
/// - `icons/` sample placeholder icons
/// - `README.md` with manual installation instructions
pub fn export_theme_to_dir(
    config: &ThemeConfig,
    output_dir: &Path,
) -> Result<ExportReport, ExportError> {
    std::fs::create_dir_all(output_dir)?;
    let mut warnings = Vec::new();

    // 1. theme.txt
    write_theme_txt(config, &output_dir.join("theme.txt"))?;

    // 2. background.png (with parametric layers & vector shapes baked in, 8-bit RGB non-interlaced)
    let default_font_bytes = config
        .font
        .source_ttf
        .as_ref()
        .and_then(|p| std::fs::read(p).ok())
        .or_else(load_default_system_font_bytes);
    let font_ref = default_font_bytes.as_deref();

    // Combine parametric layers with any legacy static `title_text` so static text is always
    // baked into background.png instead of emitted as a GRUB2 `+ label`.
    let mut bake_layers = config.layers.clone();
    if !config.title_text.trim().is_empty() {
        let rgb = parse_hex_rgb(&config.title_color).unwrap_or([255, 255, 255]);
        bake_layers.push(LayerItem {
            id: u64::MAX,
            name: "__legacy_title__".to_string(),
            visible: true,
            locked: true,
            kind: LayerKind::Text(TextLayer::simple(
                config.title_left as f32 + config.title_width as f32 / 2.0,
                config.title_top as f32,
                config.title_text.clone(),
                (config.font.size_px as f32 * 1.25).clamp(12.0, 96.0),
                [rgb[0], rgb[1], rgb[2], 255],
                0.02,
                TextAlign::Center,
                true,
            )),
        });
    }

    let bg_out = output_dir.join("background.png");
    if let Some(src) = &config.background.source_path {
        if src.is_file() {
            process_background_full(
                src,
                &bg_out,
                config.resolution,
                config.background.fit_mode,
                config.background.overlay_opacity,
                &bake_layers,
                &config.shapes,
                font_ref,
            )?;
        } else {
            warnings.push(format!(
                "Ảnh nền không tồn tại ({}), đã tạo nền tối mặc định.",
                src.display()
            ));
            generate_solid_background_full(
                &bg_out,
                config.resolution,
                [10, 12, 18],
                &bake_layers,
                &config.shapes,
                font_ref,
            )?;
        }
    } else {
        generate_solid_background_full(
            &bg_out,
            config.resolution,
            [10, 12, 18],
            &bake_layers,
            &config.shapes,
            font_ref,
        )?;
    }

    // 3. Auto-generated 9-slice RGBA PNG sets for cards & progress bar
    let item_set = generate_card_nine_slice(
        &config.unselected_card,
        config.boot_menu.item_height,
        font_ref,
    );
    item_set.write_to_dir(output_dir, "item")?;

    let select_set = generate_card_nine_slice(
        &config.selected_card,
        config.boot_menu.item_height,
        font_ref,
    );
    select_set.write_to_dir(output_dir, "select")?;

    let (bar_set, prog_set) = generate_progress_bar_nine_slice(&config.progress_bar);
    bar_set.write_to_dir(output_dir, "bar")?;
    prog_set.write_to_dir(output_dir, "prog")?;

    // 4. terminal_box_*.png (minimal semi-transparent box)
    write_terminal_box_pixmaps(output_dir)?;

    // 5. Font .pf2
    if let Some(src_ttf) = &config.font.source_ttf {
        if src_ttf.is_file() {
            let pf2_path = output_dir.join(config.font.pf2_filename());
            match compile_pf2_font(src_ttf, &pf2_path, config.font.size_px) {
                Ok(()) => {}
                Err(e) => {
                    warnings.push(format!(
                        "Không thể biên dịch font .pf2 ({e}). GRUB2 sẽ dùng font mặc định."
                    ));
                }
            }
        } else {
            warnings.push(format!(
                "File font không tồn tại ({}), bỏ qua bước tạo .pf2.",
                src_ttf.display()
            ));
        }
    } else {
        warnings.push("Chưa chọn file font .ttf/.otf; bỏ qua bước tạo .pf2.".to_string());
    }

    // 6. icons/ placeholders
    write_sample_icons(&output_dir.join("icons"))?;

    // 7. README.md
    let safe_name = sanitize_theme_name(&config.name);
    let readme = generate_readme(&safe_name, config);
    std::fs::write(output_dir.join("README.md"), readme)?;

    Ok(ExportReport {
        output_dir: output_dir.to_path_buf(),
        warnings,
    })
}

fn write_terminal_box_pixmaps(output_dir: &Path) -> Result<(), ExportError> {
    let pixel = Rgba([10, 12, 18, 220]);
    let img = RgbaImage::from_pixel(4, 4, pixel);
    for suffix in ["c", "n", "s", "e", "w", "ne", "nw", "se", "sw"] {
        img.save(output_dir.join(format!("terminal_box_{suffix}.png")))?;
    }
    Ok(())
}

fn write_sample_icons(icons_dir: &Path) -> Result<(), ExportError> {
    std::fs::create_dir_all(icons_dir)?;
    let samples = [
        ("fedora.png", [60, 110, 180, 255]),
        ("windows.png", [0, 164, 239, 255]),
        ("efi.png", [148, 163, 184, 255]),
        ("linux.png", [234, 179, 8, 255]),
    ];
    for (filename, rgba) in samples {
        let mut img = RgbaImage::from_pixel(32, 32, Rgba([0, 0, 0, 0]));
        for y in 6..26 {
            for x in 6..26 {
                let dx = x as i32 - 16;
                let dy = y as i32 - 16;
                if dx * dx + dy * dy <= 90 {
                    img.put_pixel(x, y, Rgba(rgba));
                }
            }
        }
        img.save(icons_dir.join(filename))?;
    }
    Ok(())
}

fn generate_readme(safe_name: &str, config: &ThemeConfig) -> String {
    format!(
        r#"# GRUB2 Theme: {safe_name}

Được tạo bằng **grub-theme-studio** cho độ phân giải đích `{w}x{h}`.

## Hướng dẫn cài đặt thủ công (An toàn)

### 1. Fedora / RHEL
```bash
sudo mkdir -p /boot/grub2/themes/{safe_name}
sudo cp -a ./* /boot/grub2/themes/{safe_name}/
sudo cp /etc/default/grub /etc/default/grub.bak.$(date +%Y%m%d_%H%M%S)
```
Mở `/etc/default/grub` và đảm bảo có:
```ini
GRUB_TERMINAL_OUTPUT="gfxterm"
GRUB_THEME="/boot/grub2/themes/{safe_name}/theme.txt"
```
(Comment dòng `GRUB_BACKGROUND` cũ nếu có; **giữ nguyên** `GRUB_ENABLE_BLSCFG` và các dòng khác.)

Cập nhật cấu hình GRUB2 (**KHÔNG** ghi đè `/boot/efi/EFI/fedora/grub.cfg`):
```bash
sudo grub2-mkconfig -o /boot/grub2/grub.cfg
```

### 2. Debian / Ubuntu / Arch
```bash
sudo mkdir -p /boot/grub/themes/{safe_name}
sudo cp -a ./* /boot/grub/themes/{safe_name}/
sudo cp /etc/default/grub /etc/default/grub.bak.$(date +%Y%m%d_%H%M%S)
```
Cập nhật `GRUB_TERMINAL_OUTPUT="gfxterm"` và `GRUB_THEME="/boot/grub/themes/{safe_name}/theme.txt"` trong `/etc/default/grub`, sau đó chạy:
```bash
sudo grub-mkconfig -o /boot/grub/grub.cfg
```
"#,
        w = config.resolution.width,
        h = config.resolution.height
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn test_export_theme_folder_without_background_or_font() {
        let dir = tempdir().unwrap();
        let cfg = ThemeConfig::default();
        let report = export_theme_to_dir(&cfg, dir.path()).unwrap();

        assert!(dir.path().join("theme.txt").is_file());
        assert!(dir.path().join("background.png").is_file());
        assert!(dir.path().join("select_c.png").is_file());
        assert!(dir.path().join("terminal_box_c.png").is_file());
        assert!(dir.path().join("icons/fedora.png").is_file());
        assert!(dir.path().join("README.md").is_file());
        assert!(!report.warnings.is_empty());
    }

    #[test]
    fn test_sanitize_theme_name() {
        assert_eq!(sanitize_theme_name("My Cool Theme!"), "My-Cool-Theme");
        assert_eq!(sanitize_theme_name("../evil"), "evil");
        assert_eq!(sanitize_theme_name("   "), "grub-theme-studio");
    }
}

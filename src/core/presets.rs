use crate::core::layers::{
    HudPanelLayer, KeybindBarLayer, LayerItem, LayerKind, PanelCornerMode, TextAlign, TextLayer,
    TextSpan,
};
use crate::core::model::{Resolution, ThemeConfig};
use crate::core::nine_slice::{CardStyle, CornerStyle, ProgressBarStyle, ProgressFillKind};
use chrono::Local;
use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use thiserror::Error;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

#[derive(Debug, Error)]
pub enum ProjectIoError {
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("ZIP error: {0}")]
    Zip(#[from] zip::result::ZipError),
    #[error("Invalid project archive: {0}")]
    InvalidArchive(String),
}

pub fn save_project_json(config: &ThemeConfig, path: &Path) -> Result<(), ProjectIoError> {
    let json = serde_json::to_string_pretty(config)?;
    std::fs::write(path, json)?;
    Ok(())
}

pub fn load_project_json(path: &Path) -> Result<ThemeConfig, ProjectIoError> {
    let data = std::fs::read_to_string(path)?;
    let cfg: ThemeConfig = serde_json::from_str(&data)?;
    Ok(cfg)
}

/// Saves a self-contained `.grubproj` ZIP archive containing `project.json`
/// and `assets/` with copies of all referenced background, overlay images, and font files.
pub fn save_grubproj(config: &ThemeConfig, path: &Path) -> Result<(), ProjectIoError> {
    let mut bundled = config.clone();
    let mut asset_map: HashMap<PathBuf, String> = HashMap::new();
    let mut used_names: HashMap<String, usize> = HashMap::new();

    let mut register = |opt_path: &mut Option<PathBuf>| {
        let Some(orig) = opt_path.clone() else {
            return;
        };
        if !orig.is_file() {
            return;
        }
        if let Some(rel) = asset_map.get(&orig) {
            *opt_path = Some(PathBuf::from(rel));
            return;
        }
        let fname = orig
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "asset.bin".to_string());
        let safe_fname: String = fname
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let count = used_names.entry(safe_fname.clone()).or_insert(0);
        let unique = if *count == 0 {
            safe_fname
        } else {
            format!("{count}_{safe_fname}")
        };
        *count += 1;
        let rel = format!("assets/{unique}");
        asset_map.insert(orig, rel.clone());
        *opt_path = Some(PathBuf::from(rel));
    };

    register(&mut bundled.background.source_path);
    register(&mut bundled.font.source_ttf);
    for layer in &mut bundled.layers {
        match &mut layer.kind {
            LayerKind::Image(img) => register(&mut img.path),
            LayerKind::Text(t) => {
                register(&mut t.default_font);
                for sp in &mut t.spans {
                    register(&mut sp.font_override);
                }
            }
            _ => {}
        }
    }

    let file = File::create(path)?;
    let mut zip = ZipWriter::new(file);
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    for (orig, rel) in &asset_map {
        let bytes = std::fs::read(orig)?;
        zip.start_file(rel, opts)?;
        zip.write_all(&bytes)?;
    }

    let json = serde_json::to_string_pretty(&bundled)?;
    zip.start_file("project.json", opts)?;
    zip.write_all(json.as_bytes())?;
    zip.finish()?;
    Ok(())
}

/// Loads a `.grubproj` ZIP archive (extracting `assets/` into a temporary cache directory
/// and resolving relative asset paths). Also falls back to legacy `.json` files.
pub fn load_grubproj(path: &Path) -> Result<ThemeConfig, ProjectIoError> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase());
    if ext.as_deref() == Some("json") {
        return load_project_json(path);
    }

    let file = File::open(path)?;
    let mut archive = ZipArchive::new(file)?;

    let extract_root = std::env::temp_dir().join(format!(
        "grub-theme-studio-proj-{}-{}",
        std::process::id(),
        Local::now().timestamp_nanos_opt().unwrap_or(0)
    ));
    std::fs::create_dir_all(&extract_root)?;

    let mut project_json: Option<String> = None;

    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        let name = entry.name().to_string();
        // Reject path traversal
        if name.contains("..") || name.starts_with('/') || name.starts_with('\\') {
            return Err(ProjectIoError::InvalidArchive(format!(
                "unsafe entry path: {name}"
            )));
        }
        if name == "project.json" {
            let mut s = String::new();
            entry.read_to_string(&mut s)?;
            project_json = Some(s);
        } else if name.starts_with("assets/") && !entry.is_dir() {
            let out_path = extract_root.join(&name);
            if let Some(parent) = out_path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let mut out_file = File::create(&out_path)?;
            std::io::copy(&mut entry, &mut out_file)?;
        }
    }

    let json = project_json
        .ok_or_else(|| ProjectIoError::InvalidArchive("missing project.json".to_string()))?;
    let mut cfg: ThemeConfig = serde_json::from_str(&json)?;

    let resolve = |opt_path: &mut Option<PathBuf>| {
        if let Some(p) = opt_path {
            if p.starts_with("assets/") {
                *p = extract_root.join(&p);
            }
        }
    };

    resolve(&mut cfg.background.source_path);
    resolve(&mut cfg.font.source_ttf);
    for layer in &mut cfg.layers {
        match &mut layer.kind {
            LayerKind::Image(img) => resolve(&mut img.path),
            LayerKind::Text(t) => {
                resolve(&mut t.default_font);
                for sp in &mut t.spans {
                    resolve(&mut sp.font_override);
                }
            }
            _ => {}
        }
    }

    Ok(cfg)
}

/// Built-in preset: Minimal Clean.
pub fn preset_minimal_clean() -> ThemeConfig {
    let mut cfg = ThemeConfig::default();
    cfg.name = "minimal-clean".to_string();
    cfg.resolution = Resolution::FHD_1080P;
    cfg.title_text = String::new();
    cfg.boot_menu.left = 560;
    cfg.boot_menu.top = 340;
    cfg.boot_menu.width = 800;
    cfg.boot_menu.height = 360;
    cfg.boot_menu.item_height = 48;
    cfg.boot_menu.item_spacing = 10;
    cfg.show_progress_bar = true;
    cfg.progress_bar_left = 560;
    cfg.progress_bar_top = 730;
    cfg.progress_bar_width = 800;
    cfg.timer.enabled = true;
    cfg.timer.left = 560;
    cfg.timer.top = 760;
    cfg.timer.width = 800;
    cfg.timer.height = 28;
    cfg.timer_format = "[ %ds ]".to_string();
    cfg.unselected_card = CardStyle::default_unselected();
    cfg.selected_card = CardStyle::default_selected();
    cfg.progress_bar = ProgressBarStyle::default();
    cfg.layers = vec![
        LayerItem {
            id: 1,
            name: "Glass Container".to_string(),
            visible: true,
            locked: false,
            kind: LayerKind::HudPanel(HudPanelLayer {
                x: 520.0,
                y: 230.0,
                w: 880.0,
                h: 590.0,
                corner_mode: PanelCornerMode::Rounded(18.0),
                fill_color: [15, 23, 42, 165],
                fill_end_color: None,
                stroke_color: [148, 163, 184, 120],
                stroke_width: 1.5,
                glow_color: [0, 0, 0, 0],
                glow_radius: 0,
                glow_intensity: 0.0,
                hud_brackets: false,
                top_accent_bar: false,
                bottom_accent_bar: false,
                ..HudPanelLayer::default()
            }),
        },
        LayerItem {
            id: 2,
            name: "Title".to_string(),
            visible: true,
            locked: false,
            kind: LayerKind::Text(TextLayer::simple(
                960.0,
                262.0,
                "Select Operating System",
                28.0,
                [248, 250, 252, 245],
                0.02,
                TextAlign::Center,
                true,
            )),
        },
    ];
    cfg
}

/// Built-in preset: Cyber Esports HUD (red-black chamfered neon glow, multi-span header, HUD cards).
pub fn preset_cyber_esports_hud() -> ThemeConfig {
    let mut cfg = ThemeConfig::default();
    cfg.name = "cyber-esports-hud".to_string();
    cfg.resolution = Resolution::FHD_1080P;
    cfg.title_text = String::new();
    cfg.background.overlay_opacity = 0.5;

    cfg.boot_menu.left = 560;
    cfg.boot_menu.top = 360;
    cfg.boot_menu.width = 800;
    cfg.boot_menu.height = 310;
    cfg.boot_menu.item_height = 54;
    cfg.boot_menu.item_spacing = 12;
    cfg.boot_menu.item_color = "#cbd5e1".to_string();
    cfg.boot_menu.selected_item_color = "#ffffff".to_string();
    cfg.boot_menu.selected_item_bg_color = "#e11d48".to_string();

    cfg.show_progress_bar = true;
    cfg.progress_bar_left = 560;
    cfg.progress_bar_top = 706;
    cfg.progress_bar_width = 710;
    cfg.progress_bar = ProgressBarStyle {
        bar_fill: [18, 6, 8, 190],
        bar_stroke: [185, 28, 44, 230],
        bar_stroke_width: 1.5,
        bar_corner: CornerStyle::Rounded(4.0),
        prog_kind: ProgressFillKind::SlantedEnergy,
        prog_color: [220, 38, 46, 255],
        prog_accent_color: [255, 118, 128, 255],
        prog_glow_color: [244, 42, 65, 230],
        prog_glow_radius: 4,
        prog_glow_intensity: 0.9,
        height: 22,
        cell_width: 11.0,
        cell_gap: 6.0,
        slant_px: 7.0,
    };

    cfg.timer.enabled = true;
    cfg.timer.left = 1278;
    cfg.timer.top = 700;
    cfg.timer.width = 82;
    cfg.timer.height = 30;
    cfg.timer.text_color = "#fb7185".to_string();
    cfg.timer_format = "[ %ds ]".to_string();

    cfg.unselected_card = CardStyle {
        fill_color: [14, 15, 22, 195],
        fill_end_color: Some([20, 18, 26, 185]),
        stroke_color: [71, 85, 105, 150],
        stroke_width: 1.2,
        corner_style: CornerStyle::Chamfer(8.0),
        hud_brackets: true,
        bracket_color: [148, 163, 184, 170],
        bracket_len: 9.0,
        glow_color: [0, 0, 0, 0],
        glow_radius: 0,
        glow_intensity: 0.0,
        left_indicator: false,
        indicator_color: [148, 163, 184, 255],
        right_badge: "[INACTIVE]".to_string(),
        badge_color: [148, 163, 184, 210],
        badge_bg_color: [15, 23, 42, 160],
    };

    cfg.selected_card = CardStyle {
        fill_color: [159, 18, 57, 225],
        fill_end_color: Some([40, 10, 22, 220]),
        stroke_color: [244, 63, 94, 255],
        stroke_width: 2.0,
        corner_style: CornerStyle::Chamfer(8.0),
        hud_brackets: true,
        bracket_color: [255, 228, 230, 255],
        bracket_len: 12.0,
        glow_color: [225, 29, 72, 230],
        glow_radius: 6,
        glow_intensity: 0.9,
        left_indicator: true,
        indicator_color: [255, 255, 255, 255],
        right_badge: "[ ACTIVE ] ✓".to_string(),
        badge_color: [255, 255, 255, 255],
        badge_bg_color: [225, 29, 72, 220],
    };

    cfg.layers = vec![
        LayerItem {
            id: 1,
            name: "Main HUD Frame".to_string(),
            visible: true,
            locked: false,
            kind: LayerKind::HudPanel(HudPanelLayer {
                x: 500.0,
                y: 210.0,
                w: 920.0,
                h: 620.0,
                corner_mode: PanelCornerMode::Chamfer {
                    tl: 24.0,
                    tr: 24.0,
                    br: 24.0,
                    bl: 24.0,
                },
                fill_color: [10, 11, 16, 215],
                fill_end_color: Some([18, 10, 16, 225]),
                stroke_color: [225, 29, 72, 230],
                stroke_width: 2.0,
                glow_color: [225, 29, 72, 200],
                glow_radius: 12,
                glow_intensity: 0.8,
                hud_brackets: true,
                bracket_color: [251, 113, 133, 255],
                bracket_len: 26.0,
                top_accent_bar: true,
                bottom_accent_bar: true,
                accent_color: [225, 29, 72, 255],
            }),
        },
        LayerItem {
            id: 2,
            name: "Header Tag".to_string(),
            visible: true,
            locked: false,
            kind: LayerKind::Text(TextLayer {
                x: 960.0,
                y: 238.0,
                align: TextAlign::Center,
                default_size_px: 16.0,
                spans: vec![
                    TextSpan {
                        text: "T1 // ".to_string(),
                        color: [228, 0, 43, 255], // #E4002B
                        letter_spacing: 0.18,
                        bold: true,
                        ..TextSpan::default()
                    },
                    TextSpan {
                        text: "BOOTLOADER".to_string(),
                        color: [255, 255, 255, 255],
                        letter_spacing: 0.18,
                        bold: true,
                        ..TextSpan::default()
                    },
                ],
                ..TextLayer::default()
            }),
        },
        LayerItem {
            id: 3,
            name: "Main Title".to_string(),
            visible: true,
            locked: false,
            kind: LayerKind::Text(TextLayer::simple(
                960.0,
                268.0,
                "SYSTEM SELECT",
                34.0,
                [255, 255, 255, 250],
                0.16,
                TextAlign::Center,
                true,
            )),
        },
        LayerItem {
            id: 4,
            name: "Version Watermark".to_string(),
            visible: true,
            locked: false,
            kind: LayerKind::Text(TextLayer::simple(
                1390.0,
                238.0,
                "GRUB v2.12",
                13.0,
                [148, 163, 184, 180],
                0.1,
                TextAlign::Right,
                false,
            )),
        },
        LayerItem {
            id: 5,
            name: "Keybind Bar".to_string(),
            visible: true,
            locked: false,
            kind: LayerKind::KeybindBar(KeybindBarLayer {
                x: 520.0,
                y: 774.0,
                w: 880.0,
                h: 38.0,
                ..KeybindBarLayer::default()
            }),
        },
    ];

    cfg
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::layers::ImageLayer;
    use crate::core::theme_io::generate_theme_txt;
    use tempfile::tempdir;

    #[test]
    fn test_cyber_preset_and_json_roundtrip() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("project.json");
        let cfg = preset_cyber_esports_hud();

        save_project_json(&cfg, &path).unwrap();
        let loaded = load_project_json(&path).unwrap();
        assert_eq!(cfg, loaded);

        let txt = generate_theme_txt(&loaded);
        assert!(txt.contains("item_pixmap_style = \"item_*.png\""));
        assert!(txt.contains("selected_item_pixmap_style = \"select_*.png\""));
        assert!(txt.contains("+ progress_bar {"));
        assert!(txt.contains("bar_style = \"bar_*.png\""));
        assert!(txt.contains("highlight_style = \"prog_*.png\""));
        assert!(txt.contains("text = \"[ %ds ]\""));
        assert!(!txt.contains("id = \"title\""));
    }

    #[test]
    fn test_grubproj_zip_bundles_and_restores_assets() {
        let dir = tempdir().unwrap();
        let bg_src = dir.path().join("bg.png");
        let logo_src = dir.path().join("logo.png");
        image::RgbImage::from_pixel(16, 16, image::Rgb([10, 20, 30]))
            .save(&bg_src)
            .unwrap();
        image::RgbaImage::from_pixel(8, 8, image::Rgba([255, 0, 0, 128]))
            .save(&logo_src)
            .unwrap();

        let mut cfg = preset_minimal_clean();
        cfg.background.source_path = Some(bg_src.clone());
        cfg.layers.push(LayerItem {
            id: 99,
            name: "Logo".to_string(),
            visible: true,
            locked: false,
            kind: LayerKind::Image(ImageLayer {
                path: Some(logo_src.clone()),
                ..ImageLayer::default()
            }),
        });

        let proj_path = dir.path().join("my_theme.grubproj");
        save_grubproj(&cfg, &proj_path).unwrap();

        // Remove originals to prove `.grubproj` is completely self-contained
        std::fs::remove_file(&bg_src).unwrap();
        std::fs::remove_file(&logo_src).unwrap();

        let loaded = load_grubproj(&proj_path).unwrap();
        let loaded_bg = loaded.background.source_path.unwrap();
        assert!(loaded_bg.is_file());
        let loaded_logo = loaded
            .layers
            .iter()
            .find_map(|l| match &l.kind {
                LayerKind::Image(i) => i.path.clone(),
                _ => None,
            })
            .unwrap();
        assert!(loaded_logo.is_file());
    }
}

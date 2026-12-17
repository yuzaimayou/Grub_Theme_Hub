use std::path::{Path, PathBuf};
use std::process::Command;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum FontGenError {
    #[error("Neither 'grub2-mkfont' nor 'grub-mkfont' was found in PATH or standard directories")]
    ToolNotFound,
    #[error("Source font file does not exist: {0}")]
    SourceNotFound(PathBuf),
    #[error("Failed to execute mkfont tool: {0}")]
    Exec(#[from] std::io::Error),
    #[error("mkfont failed with status {status}: {stderr}")]
    MkfontFailed { status: i32, stderr: String },
}

/// Detects `grub2-mkfont` (Fedora/RHEL) or `grub-mkfont` (Debian/Ubuntu/Arch) on the system.
pub fn detect_mkfont_tool() -> Option<PathBuf> {
    let candidates = ["grub2-mkfont", "grub-mkfont"];
    for bin in candidates {
        if let Ok(output) = Command::new("which").arg(bin).output() {
            if output.status.success() {
                let path_str = String::from_utf8_lossy(&output.stdout).trim().to_string();
                if !path_str.is_empty() {
                    return Some(PathBuf::from(path_str));
                }
            }
        }
        for prefix in ["/usr/bin", "/usr/sbin", "/bin", "/sbin"] {
            let p = Path::new(prefix).join(bin);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

/// Compiles a `.ttf` or `.otf` font file into a GRUB2 `.pf2` font at `size_px`.
pub fn compile_pf2_font(
    source_font: &Path,
    output_pf2: &Path,
    size_px: u32,
) -> Result<(), FontGenError> {
    if !source_font.is_file() {
        return Err(FontGenError::SourceNotFound(source_font.to_path_buf()));
    }

    let tool = detect_mkfont_tool().ok_or(FontGenError::ToolNotFound)?;

    if let Some(parent) = output_pf2.parent() {
        std::fs::create_dir_all(parent)?;
    }

    let output = Command::new(tool)
        .arg("-s")
        .arg(size_px.to_string())
        .arg("-o")
        .arg(output_pf2)
        .arg(source_font)
        .output()?;

    if !output.status.success() {
        return Err(FontGenError::MkfontFailed {
            status: output.status.code().unwrap_or(-1),
            stderr: String::from_utf8_lossy(&output.stderr).to_string(),
        });
    }

    Ok(())
}

/// Scans `/usr/share/fonts` for `.ttf` and `.otf` font files (up to a reasonable depth).
pub fn scan_system_fonts() -> Vec<PathBuf> {
    let mut results = Vec::new();
    let root = Path::new("/usr/share/fonts");
    if root.is_dir() {
        collect_fonts_recursive(root, 0, 5, &mut results);
    }
    results.sort();
    results
}

fn collect_fonts_recursive(dir: &Path, depth: usize, max_depth: usize, out: &mut Vec<PathBuf>) {
    if depth > max_depth {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_fonts_recursive(&path, depth + 1, max_depth, out);
        } else if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
            let ext_lower = ext.to_ascii_lowercase();
            if ext_lower == "ttf" || ext_lower == "otf" {
                out.push(path);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_detect_mkfont_tool_runs() {
        // On Fedora this should find /usr/bin/grub2-mkfont; on other systems it may be None.
        let tool = detect_mkfont_tool();
        if let Some(p) = tool {
            assert!(p.is_file());
        }
    }
}

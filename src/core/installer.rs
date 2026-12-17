use crate::core::exporter::{export_theme_to_dir, sanitize_theme_name, ExportError};
use crate::core::model::ThemeConfig;
use chrono::Local;
use std::fmt;
use std::path::{Path, PathBuf};
use std::process::Command;
use thiserror::Error;

const FORBIDDEN_FEDORA_EFI_CFG: &str = "/boot/efi/EFI/fedora/grub.cfg";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DistroFamily {
    FedoraRhel,
    DebianUbuntuArch,
    Unknown,
}

impl DistroFamily {
    pub fn themes_base_dir(self) -> &'static str {
        match self {
            DistroFamily::FedoraRhel => "/boot/grub2/themes",
            DistroFamily::DebianUbuntuArch => "/boot/grub/themes",
            DistroFamily::Unknown => "/boot/grub/themes",
        }
    }

    pub fn mkconfig_command(self) -> (&'static str, &'static str) {
        match self {
            DistroFamily::FedoraRhel => ("grub2-mkconfig", "/boot/grub2/grub.cfg"),
            DistroFamily::DebianUbuntuArch => ("grub-mkconfig", "/boot/grub/grub.cfg"),
            DistroFamily::Unknown => ("grub-mkconfig", "/boot/grub/grub.cfg"),
        }
    }
}

impl fmt::Display for DistroFamily {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DistroFamily::FedoraRhel => write!(f, "Fedora / RHEL"),
            DistroFamily::DebianUbuntuArch => write!(f, "Debian / Ubuntu / Arch"),
            DistroFamily::Unknown => write!(f, "Unknown"),
        }
    }
}

#[derive(Debug, Clone)]
pub struct DistroInfo {
    pub pretty_name: String,
    pub family: DistroFamily,
}

#[derive(Debug, Error)]
pub enum InstallerError {
    #[error("Failed to read {path}: {source}")]
    ReadFile {
        path: String,
        source: std::io::Error,
    },
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Export error while staging theme: {0}")]
    Export(#[from] ExportError),
    #[error("pkexec not found on system")]
    PkexecNotFound,
    #[error("Unsupported or unknown Linux distribution: {0}")]
    UnsupportedDistro(String),
    #[error("Safety violation: attempted to write to forbidden path {0}")]
    SafetyViolation(String),
    #[error("Installation cancelled or failed (exit {code}): {stderr}")]
    CommandFailed { code: i32, stderr: String },
}

/// Dry-run plan produced before requesting root privileges via `pkexec`.
#[derive(Debug, Clone)]
pub struct InstallPlan {
    pub distro: DistroInfo,
    pub safe_theme_name: String,
    pub target_theme_dir: PathBuf,
    pub theme_txt_path: PathBuf,
    pub backup_path: PathBuf,
    pub commands: Vec<String>,
    pub new_grub_content: String,
    pub grub_diff: String,
    pub warnings: Vec<String>,
}

/// Detects the Linux distro from `/etc/os-release`.
pub fn detect_distro() -> DistroInfo {
    match std::fs::read_to_string("/etc/os-release") {
        Ok(content) => detect_distro_from_os_release(&content),
        Err(_) => DistroInfo {
            pretty_name: "Unknown Linux".to_string(),
            family: DistroFamily::Unknown,
        },
    }
}

pub fn detect_distro_from_os_release(content: &str) -> DistroInfo {
    let mut id = String::new();
    let mut id_like = String::new();
    let mut pretty = String::from("Linux");

    for line in content.lines() {
        let line = line.trim();
        if let Some((k, v)) = line.split_once('=') {
            let val = v.trim().trim_matches('"').to_string();
            match k.trim() {
                "ID" => id = val.to_ascii_lowercase(),
                "ID_LIKE" => id_like = val.to_ascii_lowercase(),
                "PRETTY_NAME" => pretty = val,
                _ => {}
            }
        }
    }

    let tokens = format!("{id} {id_like}");
    let is_fedora = ["fedora", "rhel", "centos", "rocky", "almalinux", "nobara"]
        .iter()
        .any(|t| tokens.split_whitespace().any(|tok| tok == *t));
    let is_deb_arch = [
        "debian",
        "ubuntu",
        "linuxmint",
        "pop",
        "arch",
        "manjaro",
        "endeavouros",
        "cachyos",
    ]
    .iter()
    .any(|t| tokens.split_whitespace().any(|tok| tok == *t));

    let family = if is_fedora {
        DistroFamily::FedoraRhel
    } else if is_deb_arch {
        DistroFamily::DebianUbuntuArch
    } else {
        DistroFamily::Unknown
    };

    DistroInfo {
        pretty_name: pretty,
        family,
    }
}

/// Safely updates `/etc/default/grub` content:
/// - Ensures `GRUB_TERMINAL_OUTPUT="gfxterm"`
/// - Comments out any active `GRUB_BACKGROUND=` line
/// - Updates or appends `GRUB_THEME="<theme_txt_path>"`
/// - Preserves all other existing lines (e.g. `GRUB_ENABLE_BLSCFG`, dual-boot settings)
pub fn update_grub_default_content(existing: &str, theme_txt_path: &str) -> String {
    let mut lines: Vec<String> = Vec::new();
    let mut saw_terminal_output = false;
    let mut saw_theme = false;

    for raw in existing.lines() {
        let trimmed = raw.trim_start();
        if trimmed.starts_with('#') || trimmed.is_empty() {
            lines.push(raw.to_string());
            continue;
        }

        if let Some((key, _)) = trimmed.split_once('=') {
            match key.trim() {
                "GRUB_TERMINAL_OUTPUT" => {
                    if !saw_terminal_output {
                        lines.push("GRUB_TERMINAL_OUTPUT=\"gfxterm\"".to_string());
                        saw_terminal_output = true;
                    } else {
                        lines.push(format!("# {raw}"));
                    }
                    continue;
                }
                "GRUB_BACKGROUND" => {
                    lines.push(format!("# {raw}"));
                    continue;
                }
                "GRUB_THEME" => {
                    if !saw_theme {
                        lines.push(format!("GRUB_THEME=\"{theme_txt_path}\""));
                        saw_theme = true;
                    } else {
                        lines.push(format!("# {raw}"));
                    }
                    continue;
                }
                _ => {}
            }
        }

        lines.push(raw.to_string());
    }

    if !saw_terminal_output {
        lines.push("GRUB_TERMINAL_OUTPUT=\"gfxterm\"".to_string());
    }
    if !saw_theme {
        lines.push(format!("GRUB_THEME=\"{theme_txt_path}\""));
    }

    let mut result = lines.join("\n");
    result.push('\n');
    result
}

/// Generates a readable line-by-line diff between old and new `/etc/default/grub`.
pub fn generate_diff(old: &str, new: &str) -> String {
    let old_lines: Vec<&str> = old.lines().collect();
    let new_lines: Vec<&str> = new.lines().collect();
    let max_len = old_lines.len().max(new_lines.len());
    let mut out = String::new();
    let mut has_changes = false;

    for i in 0..max_len {
        let o = old_lines.get(i).copied();
        let n = new_lines.get(i).copied();
        match (o, n) {
            (Some(a), Some(b)) if a == b => {
                out.push_str(&format!("  {a}\n"));
            }
            (Some(a), Some(b)) => {
                has_changes = true;
                out.push_str(&format!("- {a}\n"));
                out.push_str(&format!("+ {b}\n"));
            }
            (Some(a), None) => {
                has_changes = true;
                out.push_str(&format!("- {a}\n"));
            }
            (None, Some(b)) => {
                has_changes = true;
                out.push_str(&format!("+ {b}\n"));
            }
            (None, None) => {}
        }
    }

    if !has_changes {
        return "(Không có thay đổi trong /etc/default/grub)\n".to_string();
    }
    out
}

/// Builds a dry-run `InstallPlan` without touching any system file or asking for root.
pub fn build_install_plan(config: &ThemeConfig) -> Result<InstallPlan, InstallerError> {
    let distro = detect_distro();
    let existing_grub = match std::fs::read_to_string("/etc/default/grub") {
        Ok(s) => s,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => {
            return Err(InstallerError::ReadFile {
                path: "/etc/default/grub".to_string(),
                source: e,
            });
        }
    };
    let timestamp = Local::now().format("%Y%m%d_%H%M%S").to_string();
    build_install_plan_with_inputs(config, distro, &existing_grub, &timestamp)
}

pub fn build_install_plan_with_inputs(
    config: &ThemeConfig,
    distro: DistroInfo,
    existing_grub: &str,
    timestamp: &str,
) -> Result<InstallPlan, InstallerError> {
    let safe_name = sanitize_theme_name(&config.name);
    let target_theme_dir = Path::new(distro.family.themes_base_dir()).join(&safe_name);
    let theme_txt_path = target_theme_dir.join("theme.txt");
    let backup_path = PathBuf::from(format!("/etc/default/grub.bak.{timestamp}"));

    let (mkconfig_bin, mkconfig_out) = distro.family.mkconfig_command();
    if mkconfig_out == FORBIDDEN_FEDORA_EFI_CFG {
        return Err(InstallerError::SafetyViolation(
            FORBIDDEN_FEDORA_EFI_CFG.to_string(),
        ));
    }

    let theme_txt_str = theme_txt_path.to_string_lossy().to_string();
    let new_grub_content = update_grub_default_content(existing_grub, &theme_txt_str);
    let grub_diff = generate_diff(existing_grub, &new_grub_content);

    let mut warnings = Vec::new();
    if distro.family == DistroFamily::Unknown {
        warnings.push(format!(
            "Không nhận diện được họ distro ({}). Không cho phép chạy tự động.",
            distro.pretty_name
        ));
    }
    if existing_grub.is_empty() {
        warnings.push("Không tìm thấy hoặc /etc/default/grub đang trống.".to_string());
    }

    let commands = vec![
        format!("mkdir -p '{}'", target_theme_dir.display()),
        format!(
            "cp -a '<staged_dir>/.' '{}/'",
            target_theme_dir.display()
        ),
        format!("cp -a /etc/default/grub '{}'", backup_path.display()),
        "install -m 0644 '<staged_grub>' /etc/default/grub".to_string(),
        format!("{mkconfig_bin} -o {mkconfig_out}"),
    ];

    Ok(InstallPlan {
        distro,
        safe_theme_name: safe_name,
        target_theme_dir,
        theme_txt_path,
        backup_path,
        commands,
        new_grub_content,
        grub_diff,
        warnings,
    })
}

/// Checks whether the current process is running as root (UID 0).
pub fn is_running_as_root() -> bool {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| {
            s.lines()
                .find(|l| l.starts_with("Uid:"))
                .and_then(|l| l.split_whitespace().nth(1))
                .and_then(|uid| uid.parse::<u32>().ok())
        })
        == Some(0)
}

/// Executes a confirmed `InstallPlan` using `pkexec`.
/// Exports the theme into a temporary directory first, then invokes a single `pkexec /bin/sh`
/// script so the user is only prompted once.
pub fn execute_install_plan(
    config: &ThemeConfig,
    plan: &InstallPlan,
) -> Result<String, InstallerError> {
    if plan.distro.family == DistroFamily::Unknown {
        return Err(InstallerError::UnsupportedDistro(
            plan.distro.pretty_name.clone(),
        ));
    }

    let pkexec_exists = Command::new("which")
        .arg("pkexec")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
        || Path::new("/usr/bin/pkexec").is_file();
    if !pkexec_exists {
        return Err(InstallerError::PkexecNotFound);
    }

    let (mkconfig_bin, mkconfig_out) = plan.distro.family.mkconfig_command();
    if mkconfig_out == FORBIDDEN_FEDORA_EFI_CFG {
        return Err(InstallerError::SafetyViolation(
            FORBIDDEN_FEDORA_EFI_CFG.to_string(),
        ));
    }

    let staging_root = std::env::temp_dir().join(format!(
        "grub-theme-studio-stage-{}-{}",
        std::process::id(),
        Local::now().timestamp_millis()
    ));
    let staged_theme_dir = staging_root.join("theme");
    let staged_grub = staging_root.join("grub.default");
    let script_path = staging_root.join("install.sh");

    std::fs::create_dir_all(&staged_theme_dir)?;
    export_theme_to_dir(config, &staged_theme_dir)?;
    std::fs::write(&staged_grub, &plan.new_grub_content)?;

    let script = format!(
        r#"#!/bin/sh
set -eu
mkdir -p "{target}"
cp -a "{staged}/." "{target}/"
if [ -f /etc/default/grub ]; then
    cp -a /etc/default/grub "{backup}"
fi
install -m 0644 "{grub_tmp}" /etc/default/grub
{mkconfig_bin} -o {mkconfig_out}
"#,
        target = plan.target_theme_dir.display(),
        staged = staged_theme_dir.display(),
        backup = plan.backup_path.display(),
        grub_tmp = staged_grub.display(),
        mkconfig_bin = mkconfig_bin,
        mkconfig_out = mkconfig_out,
    );
    std::fs::write(&script_path, script)?;

    let output = Command::new("pkexec")
        .arg("/bin/sh")
        .arg(&script_path)
        .output();

    // Best-effort cleanup of staging directory.
    let _ = std::fs::remove_dir_all(&staging_root);

    let output = output?;
    if !output.status.success() {
        return Err(InstallerError::CommandFailed {
            code: output.status.code().unwrap_or(-1),
            stderr: String::from_utf8_lossy(&output.stderr).to_string(),
        });
    }

    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).to_string();
    Ok(format!("{stdout}\n{stderr}").trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_detect_distro() {
        let fedora = "NAME=\"Fedora Linux\"\nID=fedora\nVERSION_ID=43\n";
        assert_eq!(
            detect_distro_from_os_release(fedora).family,
            DistroFamily::FedoraRhel
        );

        let ubuntu = "PRETTY_NAME=\"Ubuntu 24.04\"\nID=ubuntu\nID_LIKE=debian\n";
        assert_eq!(
            detect_distro_from_os_release(ubuntu).family,
            DistroFamily::DebianUbuntuArch
        );

        let arch = "NAME=\"Arch Linux\"\nID=arch\n";
        assert_eq!(
            detect_distro_from_os_release(arch).family,
            DistroFamily::DebianUbuntuArch
        );
    }

    #[test]
    fn test_update_grub_default_preserves_existing_and_comments_background() {
        let existing = r#"GRUB_TIMEOUT=5
GRUB_DISTRIBUTOR="$(sed 's, release .*$,,g' /etc/system-release)"
GRUB_DEFAULT=saved
GRUB_DISABLE_SUBMENU=true
GRUB_TERMINAL_OUTPUT="console"
GRUB_BACKGROUND="/boot/old.png"
GRUB_CMDLINE_LINUX="rhgb quiet"
GRUB_DISABLE_RECOVERY="true"
GRUB_ENABLE_BLSCFG=true
"#;
        let updated = update_grub_default_content(existing, "/boot/grub2/themes/mytheme/theme.txt");
        assert!(updated.contains("GRUB_TERMINAL_OUTPUT=\"gfxterm\""));
        assert!(!updated.contains("\nGRUB_TERMINAL_OUTPUT=\"console\""));
        assert!(updated.contains("# GRUB_BACKGROUND=\"/boot/old.png\""));
        assert!(updated.contains("GRUB_THEME=\"/boot/grub2/themes/mytheme/theme.txt\""));
        assert!(updated.contains("GRUB_ENABLE_BLSCFG=true"));
        assert!(updated.contains("GRUB_CMDLINE_LINUX=\"rhgb quiet\""));
    }

    #[test]
    fn test_fedora_plan_never_touches_efi_grub_cfg() {
        let cfg = ThemeConfig::default();
        let distro = DistroInfo {
            pretty_name: "Fedora Linux 43".to_string(),
            family: DistroFamily::FedoraRhel,
        };
        let plan = build_install_plan_with_inputs(&cfg, distro, "GRUB_TIMEOUT=5\n", "20261217_220000")
            .unwrap();

        assert_eq!(
            plan.target_theme_dir,
            PathBuf::from("/boot/grub2/themes/grub-theme-studio")
        );
        assert_eq!(
            plan.backup_path,
            PathBuf::from("/etc/default/grub.bak.20261217_220000")
        );
        let all_cmds = plan.commands.join("\n");
        assert!(all_cmds.contains("grub2-mkconfig -o /boot/grub2/grub.cfg"));
        assert!(!all_cmds.contains(FORBIDDEN_FEDORA_EFI_CFG));
    }
}

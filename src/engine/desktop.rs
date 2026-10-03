use crate::models::AppEntry;
use anyhow::{Context, Result};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

pub struct DesktopIntegrator;

impl DesktopIntegrator {
    pub fn install_icon(
        icons_base_dir: &Path,
        slug: &str,
        icon_bytes: &[u8],
        extension: &str,
    ) -> Result<PathBuf> {
        let subfolder = match extension {
            "svg" => "scalable/apps",
            _ => "512x512/apps",
        };

        let target_dir = icons_base_dir.join(subfolder);
        fs::create_dir_all(&target_dir)
            .with_context(|| format!("Failed to create icon directory at {:?}", target_dir))?;

        let icon_path = target_dir.join(format!("{}.{}", slug, extension));
        let mut file = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(&icon_path)
            .with_context(|| format!("Failed to save icon to {:?}", icon_path))?;

        file.write_all(icon_bytes)?;
        Ok(icon_path)
    }

    pub fn generate_desktop_entry(entry: &AppEntry, desktop_file_path: &Path) -> Result<()> {
        let categories_str = if entry.categories.is_empty() {
            "Utility;".to_string()
        } else {
            format!("{};", entry.categories.join(";"))
        };

        let icon_field = if let Some(ref icon) = entry.icon_path {
            icon.to_string_lossy().to_string()
        } else {
            entry.slug.clone()
        };

        let exec_field = entry.wrapper_path.to_string_lossy().to_string();

        let desktop_content = format!(
            r#"[Desktop Entry]
Type=Application
Name={name}
Exec={exec} %U
Icon={icon}
Comment={name} (managed by omarchy-appimage)
Categories={categories}
Terminal=false
StartupNotify=true
StartupWMClass={slug}
X-Omarchy-Managed=true
"#,
            name = entry.name,
            exec = exec_field,
            icon = icon_field,
            categories = categories_str,
            slug = entry.slug
        );

        if let Some(parent) = desktop_file_path.parent() {
            fs::create_dir_all(parent)?;
        }

        let mut file = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(desktop_file_path)
            .with_context(|| format!("Failed to create desktop entry at {:?}", desktop_file_path))?;

        file.write_all(desktop_content.as_bytes())?;

        // Refresh system desktop database and icon caches silently if available
        let _ = std::process::Command::new("update-desktop-database")
            .arg(desktop_file_path.parent().unwrap_or(Path::new(".")))
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .output();

        if let Some(icons_parent) = desktop_file_path.parent().and_then(|p| p.parent()).map(|p| p.join("icons").join("hicolor")) {
            let _ = std::process::Command::new("gtk-update-icon-cache")
                .arg("-f")
                .arg("-t")
                .arg(&icons_parent)
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .output();
        }

        Ok(())
    }
}

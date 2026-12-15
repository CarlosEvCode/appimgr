use crate::models::AppEntry;
use anyhow::{Context, Result};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

pub struct DesktopIntegrator;

impl DesktopIntegrator {
    fn desktop_value(value: &str) -> String {
        value
            .chars()
            .filter(|c| !c.is_control() || *c == '\t')
            .collect::<String>()
            .replace('\\', "\\\\")
            .replace('\t', "\\t")
    }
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
        let valid_categories: Vec<&str> = entry
            .categories
            .iter()
            .map(String::as_str)
            .filter(|category| {
                !category.is_empty()
                    && category
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
            })
            .collect();
        let categories_str = if valid_categories.is_empty() {
            "Utility;".to_string()
        } else {
            format!("{};", valid_categories.join(";"))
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
Comment={name} (managed by appimgr)
Categories={categories}
Terminal=false
StartupNotify=true
StartupWMClass={startup_wm_class}
X-AppImage-Integrate=false
X-Appimgr-Managed=true
"#,
            name = Self::desktop_value(&entry.name),
            exec = Self::desktop_value(&exec_field),
            icon = Self::desktop_value(&icon_field),
            categories = categories_str,
            startup_wm_class =
                Self::desktop_value(entry.startup_wm_class.as_deref().unwrap_or(&entry.slug),)
        );

        if let Some(parent) = desktop_file_path.parent() {
            fs::create_dir_all(parent)?;
        }

        let mut file = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(desktop_file_path)
            .with_context(|| {
                format!("Failed to create desktop entry at {:?}", desktop_file_path)
            })?;

        file.write_all(desktop_content.as_bytes())?;

        // Refresh system desktop database and icon caches silently if available
        let _ = std::process::Command::new("update-desktop-database")
            .arg(desktop_file_path.parent().unwrap_or(Path::new(".")))
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .output();

        if let Some(icons_parent) = desktop_file_path
            .parent()
            .and_then(|p| p.parent())
            .map(|p| p.join("icons").join("hicolor"))
        {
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

    /// Clean up any duplicate or stray desktop entries for a specific application slug
    pub fn clean_stray_desktop_entries(
        desktop_dir: &Path,
        slug: &str,
        app_dir: &Path,
        wrapper_path: &Path,
        keep_desktop_path: Option<&Path>,
    ) {
        if !desktop_dir.exists() {
            return;
        }

        let app_dir_canon = app_dir
            .canonicalize()
            .unwrap_or_else(|_| app_dir.to_path_buf());
        let wrapper_canon = wrapper_path
            .canonicalize()
            .unwrap_or_else(|_| wrapper_path.to_path_buf());
        let slug_lower = slug.to_lowercase();
        let mut removed_any = false;

        if let Ok(entries) = fs::read_dir(desktop_dir) {
            for entry in entries.filter_map(|e| e.ok()) {
                let path = entry.path();
                if path.extension().and_then(|s| s.to_str()) != Some("desktop") {
                    continue;
                }

                if let Some(keep) = keep_desktop_path {
                    if path == keep {
                        continue;
                    }
                }

                let filename = path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("")
                    .to_lowercase();
                let mut should_remove = false;

                // 1. If filename contains the exact slug as a word/segment (e.g. "ai.storyteller.artcraft-launcher.desktop")
                if filename.contains(&slug_lower) {
                    should_remove = true;
                }

                // 2. Or if content's Exec/TryExec points to app_dir or wrapper_path
                if !should_remove {
                    if let Ok(content) = fs::read_to_string(&path) {
                        for line in content.lines() {
                            let line_trim = line.trim();
                            if line_trim.starts_with("Exec=") || line_trim.starts_with("TryExec=") {
                                if let Some((_, val)) = line_trim.split_once('=') {
                                    let exec_cmd = val.trim().trim_matches('"');
                                    let cmd_first = exec_cmd
                                        .split_whitespace()
                                        .next()
                                        .unwrap_or("")
                                        .trim_matches('"');
                                    let cmd_path = PathBuf::from(cmd_first);
                                    if cmd_path.starts_with(app_dir)
                                        || cmd_path.starts_with(&app_dir_canon)
                                        || cmd_path == wrapper_path
                                        || cmd_path == wrapper_canon
                                        || exec_cmd.contains(&format!("/{}/", slug))
                                    {
                                        should_remove = true;
                                        break;
                                    }
                                }
                            }
                        }
                    }
                }

                if should_remove {
                    let _ = fs::remove_file(&path);
                    removed_any = true;
                }
            }
        }

        if removed_any || keep_desktop_path.is_none() {
            let _ = std::process::Command::new("update-desktop-database")
                .arg(desktop_dir)
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .output();
        }
    }

    /// Clean up any dead orphaned desktop files in desktop_dir pointing to non-existent AppImages
    pub fn clean_all_dead_orphans(desktop_dir: &Path, applications_dir: &Path) {
        if !desktop_dir.exists() {
            return;
        }

        let mut removed_any = false;
        if let Ok(entries) = fs::read_dir(desktop_dir) {
            for entry in entries.filter_map(|e| e.ok()) {
                let path = entry.path();
                if path.extension().and_then(|s| s.to_str()) != Some("desktop") {
                    continue;
                }

                if let Ok(content) = fs::read_to_string(&path) {
                    for line in content.lines() {
                        let line_trim = line.trim();
                        if line_trim.starts_with("Exec=") || line_trim.starts_with("TryExec=") {
                            if let Some((_, val)) = line_trim.split_once('=') {
                                let exec_cmd = val.trim().trim_matches('"');
                                let cmd_first = exec_cmd
                                    .split_whitespace()
                                    .next()
                                    .unwrap_or("")
                                    .trim_matches('"');
                                let cmd_path = PathBuf::from(cmd_first);

                                // If it points to ~/Applications and ends with .AppImage or .bak, verify existence
                                if cmd_path.starts_with(applications_dir) {
                                    if (cmd_path.to_string_lossy().ends_with(".AppImage")
                                        || cmd_path.to_string_lossy().ends_with(".bak"))
                                        && !cmd_path.exists()
                                    {
                                        let _ = fs::remove_file(&path);
                                        removed_any = true;
                                        break;
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        if removed_any {
            let _ = std::process::Command::new("update-desktop-database")
                .arg(desktop_dir)
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .output();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::DesktopIntegrator;

    #[test]
    fn escapes_desktop_values() {
        assert_eq!(
            DesktopIntegrator::desktop_value("Name\nExec=evil\\x"),
            "NameExec=evil\\\\x"
        );
    }
}

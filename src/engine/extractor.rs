use anyhow::{Context, Result};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use tempfile::TempDir;
use walkdir::WalkDir;

#[allow(dead_code)]
pub struct ExtractedMetadata {
    pub name: String,
    pub version: Option<String>,
    pub comment: Option<String>,
    pub categories: Vec<String>,
    pub mime_types: Vec<String>,
    pub startup_wm_class: Option<String>,
    pub icon_bytes: Option<Vec<u8>>,
    pub icon_extension: Option<String>,
    pub desktop_file_content: Option<String>,
    pub desktop_file_name: Option<String>,
    pub github_repo_hint: Option<String>,
}

pub struct AppImageExtractor;

impl AppImageExtractor {
    pub fn extract_metadata(appimage_path: &Path) -> Result<ExtractedMetadata> {
        // Extraction happens in a temporary working directory. Resolve the
        // AppImage first so a perfectly valid relative path keeps working.
        let executable_path = appimage_path
            .canonicalize()
            .with_context(|| format!("Could not resolve AppImage path {:?}", appimage_path))?;

        // Ensure file is executable so we can run --appimage-extract
        if let Ok(metadata) = fs::metadata(&executable_path) {
            let mut permissions = metadata.permissions();
            let mode = permissions.mode();
            if mode & 0o111 == 0 {
                permissions.set_mode(mode | 0o755);
                fs::set_permissions(&executable_path, permissions).ok();
            }
        }

        let temp_dir =
            TempDir::new().context("Failed to create temporary directory for extraction")?;
        let temp_path = temp_dir.path();

        // Run --appimage-extract in temp_path with silenced stdout/stderr to protect TUI
        let _ = Command::new(&executable_path)
            .arg("--appimage-extract")
            .current_dir(temp_path)
            .env("APPIMAGE_SILENT", "1")
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();

        // The extracted root could be squashfs-root, AppDir, or temp_path itself
        let search_root = if temp_path.join("squashfs-root").exists() {
            temp_path.join("squashfs-root")
        } else if temp_path.join("AppDir").exists() {
            temp_path.join("AppDir")
        } else {
            temp_path.to_path_buf()
        };

        // Find .desktop file
        let mut desktop_content = None;
        let mut desktop_file_name = None;
        let mut name = None;
        let mut version = None;
        let mut comment = None;
        let mut categories = Vec::new();
        let mut mime_types = Vec::new();
        let mut startup_wm_class = None;
        let mut icon_name = None;

        for entry in WalkDir::new(&search_root)
            .max_depth(4)
            .into_iter()
            .filter_map(|e| e.ok())
        {
            let path = entry.path();
            if path.extension().and_then(|s| s.to_str()) == Some("desktop") {
                if let Ok(content) = fs::read_to_string(path) {
                    desktop_content = Some(content.clone());
                    desktop_file_name = path
                        .file_name()
                        .and_then(|name| name.to_str())
                        .map(str::to_string);
                    Self::parse_desktop_entries(
                        &content,
                        &mut name,
                        &mut version,
                        &mut comment,
                        &mut categories,
                        &mut mime_types,
                        &mut startup_wm_class,
                        &mut icon_name,
                    );
                    break;
                }
            }
        }

        // Also check AppStream / metainfo XML if version or github repo is missing
        let mut github_repo_hint = None;
        for entry in WalkDir::new(&search_root)
            .max_depth(5)
            .into_iter()
            .filter_map(|e| e.ok())
        {
            let path = entry.path();
            let ext = path.extension().and_then(|s| s.to_str());
            if ext == Some("xml") || ext == Some("metainfo") || ext == Some("appdata") {
                if let Ok(content) = fs::read_to_string(path) {
                    Self::parse_metainfo_xml(&content, &mut version, &mut github_repo_hint);
                    if version.is_some() && github_repo_hint.is_some() {
                        break;
                    }
                }
            }
        }

        // Find highest resolution / most accurate icon
        let (icon_bytes, icon_extension) = Self::find_best_icon(&search_root, icon_name.as_deref());

        let final_name = name.unwrap_or_else(|| {
            appimage_path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("AppImage")
                .to_string()
        });

        if categories.is_empty() {
            categories.push("Utility".to_string());
        }

        Ok(ExtractedMetadata {
            name: final_name,
            version,
            comment,
            categories,
            mime_types,
            startup_wm_class,
            icon_bytes,
            icon_extension,
            desktop_file_content: desktop_content,
            desktop_file_name,
            github_repo_hint,
        })
    }

    fn parse_desktop_entries(
        content: &str,
        name: &mut Option<String>,
        version: &mut Option<String>,
        comment: &mut Option<String>,
        categories: &mut Vec<String>,
        mime_types: &mut Vec<String>,
        startup_wm_class: &mut Option<String>,
        icon_name: &mut Option<String>,
    ) {
        let mut in_desktop_entry = false;
        for line in content.lines() {
            let line = line.trim();
            if line.starts_with('[') && line.ends_with(']') {
                in_desktop_entry = line == "[Desktop Entry]";
                continue;
            }
            if !in_desktop_entry {
                continue;
            }

            if let Some((k, v)) = line.split_once('=') {
                let key = k.trim();
                let val = v.trim();
                match key {
                    "Name" if name.is_none() => *name = Some(val.to_string()),
                    "X-AppImage-Version" if version.is_none() => *version = Some(val.to_string()),
                    "Version" if version.is_none() && !val.starts_with("1.") => {
                        *version = Some(val.to_string())
                    }
                    "Comment" if comment.is_none() => *comment = Some(val.to_string()),
                    "Icon" if icon_name.is_none() => *icon_name = Some(val.to_string()),
                    "StartupWMClass" if startup_wm_class.is_none() => {
                        *startup_wm_class = Some(val.to_string())
                    }
                    "Categories" => {
                        *categories = val
                            .split(';')
                            .map(|s| s.trim().to_string())
                            .filter(|s| !s.is_empty())
                            .collect();
                    }
                    "MimeType" => {
                        *mime_types = val
                            .split(';')
                            .map(|s| s.trim().to_string())
                            .filter(|s| !s.is_empty())
                            .collect();
                    }
                    _ => {}
                }
            }
        }
    }

    fn parse_metainfo_xml(
        content: &str,
        version: &mut Option<String>,
        github_repo: &mut Option<String>,
    ) {
        // Extract release version from <release version="..." />
        if version.is_none() {
            if let Some(pos) = content.find("<release") {
                let sub = &content[pos..];
                if let Some(v_pos) = sub.find("version=\"") {
                    let v_sub = &sub[v_pos + 9..];
                    if let Some(end_quote) = v_sub.find('"') {
                        let extracted_v = &v_sub[..end_quote];
                        if !extracted_v.is_empty() {
                            *version = Some(extracted_v.to_string());
                        }
                    }
                }
            }
        }

        // Extract GitHub repo URL if available (e.g. <url type="...">https://github.com/owner/repo</url>)
        if github_repo.is_none() {
            if let Some(gh_pos) = content.find("https://github.com/") {
                let gh_sub = &content[gh_pos + 19..];
                let end = gh_sub
                    .find(|c: char| c == '<' || c == '"' || c == '\'' || c.is_whitespace())
                    .unwrap_or(gh_sub.len());
                let repo_path = &gh_sub[..end];
                let parts: Vec<&str> = repo_path.split('/').filter(|s| !s.is_empty()).collect();
                if parts.len() >= 2 {
                    *github_repo = Some(format!("{}/{}", parts[0], parts[1]));
                }
            }
        }
    }

    fn find_best_icon(root: &Path, icon_hint: Option<&str>) -> (Option<Vec<u8>>, Option<String>) {
        let mut candidates: Vec<(PathBuf, usize)> = Vec::new();

        for entry in WalkDir::new(root).into_iter().filter_map(|e| e.ok()) {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let filename = path.file_name().and_then(|f| f.to_str()).unwrap_or("");
            let file_stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
            let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");

            let is_icon = ext == "svg" || ext == "png" || filename == ".DirIcon";
            if !is_icon {
                continue;
            }

            let path_lower = path.to_string_lossy().to_lowercase();
            if path_lower.contains("ibus") || path_lower.contains("cmakesetup") {
                continue;
            }

            let mut score = 0usize;

            if let Some(hint) = icon_hint {
                if file_stem.eq_ignore_ascii_case(hint) || filename.eq_ignore_ascii_case(hint) {
                    score += 10000;
                } else if file_stem.to_lowercase().contains(&hint.to_lowercase()) {
                    score += 5000;
                }
            }

            if filename == ".DirIcon" {
                score += 8000;
            }

            if ext == "svg" {
                score += 800;
            } else if ext == "png" || filename == ".DirIcon" {
                if path_lower.contains("512x512") {
                    score += 512;
                } else if path_lower.contains("256x256") {
                    score += 256;
                } else if path_lower.contains("128x128") {
                    score += 128;
                } else if path_lower.contains("64x64") {
                    score += 64;
                } else if path_lower.contains("48x48") {
                    score += 48;
                } else if path_lower.contains("32x32") {
                    score += 32;
                } else {
                    score += 200;
                }
            }

            if score > 0 {
                candidates.push((path.to_path_buf(), score));
            }
        }

        candidates.sort_by(|a, b| b.1.cmp(&a.1));

        if let Some((best_path, _)) = candidates.first() {
            if let Ok(bytes) = fs::read(best_path) {
                let ext = if bytes.starts_with(b"\x89PNG") {
                    "png".to_string()
                } else if best_path.extension().and_then(|e| e.to_str()) == Some("svg")
                    || bytes.starts_with(b"<?xml")
                    || bytes.starts_with(b"<svg")
                {
                    "svg".to_string()
                } else {
                    best_path
                        .extension()
                        .and_then(|e| e.to_str())
                        .unwrap_or("png")
                        .to_string()
                };
                return (Some(bytes), Some(ext));
            }
        }

        (None, None)
    }
}

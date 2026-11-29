use crate::engine::installer::Installer;
use crate::engine::updater::UpdateEngine;
use crate::models::Registry;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DiscoveredAppImage {
    pub path: PathBuf,
    pub filename: String,
    pub size_bytes: u64,
    pub slug: String,
    pub version: String,
    pub status_label: String,
    pub is_installed: bool,
    pub is_upgrade: bool,
}

pub struct AppImageScanner;

impl AppImageScanner {
    pub fn scan_common_locations(registry: &Registry) -> Vec<DiscoveredAppImage> {
        let mut raw_files = Vec::new();
        let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("/tmp"));

        let scan_targets = vec![
            home.join("Downloads"),
            home.join("Descargas"),
            home.join("Applications"),
            home.join("Apps"),
            home.join("Desktop"),
            home.join("Escritorio"),
            home.join(".local/bin"),
            PathBuf::from("/tmp"),
        ];

        let mut seen_paths = std::collections::HashSet::new();

        for dir in scan_targets {
            if dir.exists() && dir.is_dir() {
                Self::collect_files_in_directory(&dir, 2, &mut raw_files, &mut seen_paths);
            }
        }

        Self::collect_files_in_directory(&home, 1, &mut raw_files, &mut seen_paths);

        // Analyze and group by application slug instantaneously from filenames
        let mut analyzed: Vec<DiscoveredAppImage> = Vec::new();
        let mut by_slug: HashMap<String, Vec<(usize, String)>> = HashMap::new();

        for (idx, (path, filename, size_bytes)) in raw_files.into_iter().enumerate() {
            let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("app");
            let norm_v = UpdateEngine::normalize_version(&filename);
            let version = if norm_v.is_empty() {
                "latest".to_string()
            } else {
                norm_v
            };

            let mut slug_base = stem.to_string();
            if version != "latest" {
                if let Some(pos) = slug_base.to_lowercase().find(&version.to_lowercase()) {
                    slug_base.truncate(pos);
                }
            }
            let slug = Installer::slugify(&slug_base);
            let final_slug = if slug.is_empty() {
                Installer::slugify(stem)
            } else {
                slug
            };

            by_slug
                .entry(final_slug.clone())
                .or_default()
                .push((idx, version.clone()));

            analyzed.push(DiscoveredAppImage {
                path,
                filename,
                size_bytes,
                slug: final_slug,
                version,
                status_label: String::new(),
                is_installed: false,
                is_upgrade: false,
            });
        }

        let format_ver = |v: &str| -> String {
            let t = v.trim();
            if t.is_empty() || t.to_lowercase() == "unknown" {
                "latest".to_string()
            } else if t.starts_with('v') || t.starts_with('V') {
                t.to_string()
            } else if t
                .chars()
                .next()
                .map(|c| c.is_ascii_digit())
                .unwrap_or(false)
            {
                format!("v{}", t)
            } else {
                t.to_string()
            }
        };

        // Determine status tags relative to installed registry and other local files
        for app in &mut analyzed {
            let canon = app.path.canonicalize().unwrap_or_else(|_| app.path.clone());
            let installed_entry = registry.apps.iter().find(|reg_app| {
                reg_app.slug == app.slug
                    || reg_app.appimage_path == canon
                    || reg_app.appimage_path == app.path
            });

            if let Some(inst) = installed_entry {
                let inst_v = format_ver(&inst.version);
                let app_v = format_ver(&app.version);

                if inst.appimage_path == canon || inst.appimage_path == app.path {
                    app.is_installed = true;
                    app.status_label = format!("[Installed: {}]", inst_v);
                } else if UpdateEngine::is_newer_version(&inst.version, &app.version) {
                    app.is_upgrade = true;
                    app.status_label = format!("[Upgrade: {} → {}]", inst_v, app_v);
                } else if UpdateEngine::is_newer_version(&app.version, &inst.version) {
                    app.status_label = format!("[Older: {} < {}]", app_v, inst_v);
                } else {
                    app.status_label = format!("[Same: {}]", inst_v);
                }
            } else {
                let app_v = format_ver(&app.version);
                // Not installed in registry. Check if multiple local files of this same app exist
                if let Some(siblings) = by_slug.get(&app.slug) {
                    if siblings.len() > 1 {
                        let is_highest = siblings.iter().all(|(_, sib_ver)| {
                            sib_ver == &app.version
                                || !UpdateEngine::is_newer_version(&app.version, sib_ver)
                        });
                        if is_highest {
                            app.status_label = format!("[New: {}] ★ (Latest)", app_v);
                        } else {
                            app.status_label = format!("[New: {}] (Older)", app_v);
                        }
                    } else {
                        app.status_label = format!("[New: {}]", app_v);
                    }
                } else {
                    app.status_label = format!("[New: {}]", app_v);
                }
            }
        }

        // Sort: Upgrades and New apps first, then installed
        analyzed.sort_by(|a, b| {
            match (a.is_upgrade, b.is_upgrade, a.is_installed, b.is_installed) {
                (true, false, _, _) => std::cmp::Ordering::Less,
                (false, true, _, _) => std::cmp::Ordering::Greater,
                (_, _, false, true) => std::cmp::Ordering::Less,
                (_, _, true, false) => std::cmp::Ordering::Greater,
                _ => a.filename.to_lowercase().cmp(&b.filename.to_lowercase()),
            }
        });

        analyzed
    }

    fn collect_files_in_directory(
        dir: &Path,
        max_depth: usize,
        raw_files: &mut Vec<(PathBuf, String, u64)>,
        seen_paths: &mut std::collections::HashSet<PathBuf>,
    ) {
        for entry in WalkDir::new(dir)
            .max_depth(max_depth)
            .follow_links(false)
            .into_iter()
            .filter_entry(|e| {
                let name = e.file_name().to_string_lossy();
                if e.file_type().is_dir() {
                    return !name.starts_with('.')
                        && name != "node_modules"
                        && name != "target"
                        && name != ".cache";
                }
                true
            })
            .filter_map(|e| e.ok())
        {
            let path = entry.path();
            if path.is_file() {
                let filename = path.file_name().and_then(|f| f.to_str()).unwrap_or("");
                if filename.ends_with(".AppImage") || filename.ends_with(".appimage") {
                    let canon = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
                    if seen_paths.insert(canon) {
                        let size_bytes = entry.metadata().map(|m| m.len()).unwrap_or(0);
                        raw_files.push((path.to_path_buf(), filename.to_string(), size_bytes));
                    }
                }
            }
        }
    }
}

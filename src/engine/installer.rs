use crate::config::AppPaths;
use crate::engine::desktop::DesktopIntegrator;
use crate::engine::extractor::AppImageExtractor;
use crate::engine::inspector::AppImageInspector;
use crate::engine::registry::RegistryStorage;
use crate::engine::updater::UpdateEngine;
use crate::engine::wrapper::WrapperGenerator;
use crate::models::{AppEntry, AppImageMetadata, UpdateSource, compact_identifier};
use anyhow::{Context, Result, anyhow};
use chrono::Utc;
use std::fs;
use std::os::unix::fs::symlink;
use std::path::Path;

pub struct InstallOptions {
    pub custom_name: Option<String>,
    pub custom_slug: Option<String>,
    pub github_repo: Option<String>,
    pub exec_args: Vec<String>,
    pub env_vars: Vec<(String, String)>,
    pub sandboxed: bool,
}

pub struct Installer;

impl Installer {
    pub fn slugify(name: &str) -> String {
        name.to_lowercase()
            .chars()
            .map(|c| if c.is_alphanumeric() { c } else { '-' })
            .collect::<String>()
            .split('-')
            .filter(|s| !s.is_empty())
            .collect::<Vec<&str>>()
            .join("-")
    }

    /// Slugs become directory names, executable names and desktop-file names.
    /// Keep this deliberately strict, especially for values supplied with --slug.
    pub fn validate_slug(slug: &str) -> Result<()> {
        if slug.is_empty()
            || slug.len() > 80
            || slug.starts_with('-')
            || slug.ends_with('-')
            || !slug
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
        {
            return Err(anyhow!(
                "Invalid slug '{slug}'. Use 1–80 lowercase letters, numbers, and hyphens."
            ));
        }
        Ok(())
    }

    pub fn inspect_only(path: &Path) -> Result<AppImageMetadata> {
        let inspect_res = AppImageInspector::inspect_file(path)?;
        let extracted = AppImageExtractor::extract_metadata(path)?;

        let slug = Self::slugify(&extracted.name);

        let filename = path.file_name().and_then(|f| f.to_str()).unwrap_or("");
        let version = {
            let extracted_v = extracted.version.as_deref().unwrap_or("").trim();
            let norm_ext = if !extracted_v.is_empty() && extracted_v.to_lowercase() != "unknown" {
                UpdateEngine::normalize_version(extracted_v)
            } else {
                String::new()
            };

            if !norm_ext.is_empty() {
                Some(norm_ext)
            } else {
                let norm_file = UpdateEngine::normalize_version(filename);
                if !norm_file.is_empty() {
                    Some(norm_file)
                } else {
                    None
                }
            }
        };

        // If no ELF .upd_info but metainfo had a GitHub repo, use it as fallback
        let update_source = if inspect_res.update_source == UpdateSource::None {
            if let Some(ref gh) = extracted.github_repo_hint {
                if let Some((host, owner, repo)) = UpdateEngine::parse_git_repo(gh) {
                    UpdateSource::GithubRelease {
                        host,
                        owner,
                        repo,
                        asset_pattern: Some(format!("*{}*.AppImage", slug)),
                        channel: crate::models::ReleaseChannel::Rolling,
                    }
                } else {
                    inspect_res.update_source
                }
            } else {
                inspect_res.update_source
            }
        } else {
            inspect_res.update_source
        };

        Ok(AppImageMetadata {
            name: extracted.name,
            slug,
            version,
            comment: extracted.comment,
            categories: extracted.categories,
            mime_types: extracted.mime_types,
            startup_wm_class: extracted.startup_wm_class,
            update_source,
            raw_upd_info: inspect_res.upd_info_raw,
            appimage_type: inspect_res.appimage_type,
        })
    }

    pub fn install(
        source_appimage: &Path,
        options: InstallOptions,
        paths: &AppPaths,
    ) -> Result<AppEntry> {
        let inspect_res = AppImageInspector::inspect_file(source_appimage)?;
        let extracted = AppImageExtractor::extract_metadata(source_appimage)?;

        let name = options.custom_name.unwrap_or(extracted.name);
        let slug = options
            .custom_slug
            .unwrap_or_else(|| compact_identifier(&name));
        Self::validate_slug(&slug)?;

        // Determine update source
        let update_source = if let Some(repo_str) = options.github_repo {
            if let Some((host, owner, repo)) = UpdateEngine::parse_git_repo(&repo_str) {
                UpdateSource::GithubRelease {
                    host,
                    owner,
                    repo,
                    asset_pattern: None,
                    channel: crate::models::ReleaseChannel::Rolling,
                }
            } else {
                inspect_res.update_source
            }
        } else if inspect_res.update_source == UpdateSource::None {
            if let Some(ref gh) = extracted.github_repo_hint {
                if let Some((host, owner, repo)) = UpdateEngine::parse_git_repo(gh) {
                    UpdateSource::GithubRelease {
                        host,
                        owner,
                        repo,
                        asset_pattern: Some(format!("*{}*.AppImage", slug)),
                        channel: crate::models::ReleaseChannel::Rolling,
                    }
                } else {
                    inspect_res.update_source
                }
            } else {
                inspect_res.update_source
            }
        } else {
            inspect_res.update_source
        };

        let source_filename = source_appimage
            .file_name()
            .and_then(|f| f.to_str())
            .unwrap_or("app.AppImage");

        // Extract clean version
        let version = {
            let extracted_v = extracted.version.as_deref().unwrap_or("").trim();
            let norm_ext = if !extracted_v.is_empty() && extracted_v.to_lowercase() != "unknown" {
                UpdateEngine::normalize_version(extracted_v)
            } else {
                String::new()
            };

            if !norm_ext.is_empty() {
                norm_ext
            } else {
                let norm_file = UpdateEngine::normalize_version(source_filename);
                if !norm_file.is_empty() {
                    norm_file
                } else {
                    "latest".to_string()
                }
            }
        };

        if !version
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'+' | b'-'))
        {
            return Err(anyhow!(
                "Could not derive a safe version from '{source_filename}'"
            ));
        }

        let app_dir = paths.app_dir(&slug);
        fs::create_dir_all(&app_dir)
            .with_context(|| format!("Failed to create directory at {:?}", app_dir))?;

        let target_filename = format!("{}-{}.AppImage", slug, version);
        let target_appimage_path = app_dir.join(&target_filename);

        let mut existing_registry = RegistryStorage::load(&paths.settings.registry_path)?;
        let mut backup_path = None;

        // Check if an older version is already installed in registry
        if let Some(existing_entry) = existing_registry.find_by_slug(&slug) {
            if existing_entry.appimage_path.exists()
                && existing_entry.appimage_path != target_appimage_path
            {
                let bak_name = format!(
                    "{}.bak",
                    existing_entry
                        .appimage_path
                        .file_name()
                        .unwrap()
                        .to_string_lossy()
                );
                let bak_target = app_dir.join(&bak_name);
                let _ = fs::rename(&existing_entry.appimage_path, &bak_target);
                backup_path = Some(bak_target);
            }
        }

        // Move source file to destination in ~/Applications/<slug>/ without duplicating
        if source_appimage != target_appimage_path {
            if let Err(_) = fs::rename(source_appimage, &target_appimage_path) {
                // Cross-filesystem fallback
                fs::copy(source_appimage, &target_appimage_path).with_context(|| {
                    format!("Failed to copy AppImage to {:?}", target_appimage_path)
                })?;
                let _ = fs::remove_file(source_appimage);
            }
        }

        // Set executable permissions
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = fs::metadata(&target_appimage_path) {
            let mut perm = meta.permissions();
            perm.set_mode(0o755);
            fs::set_permissions(&target_appimage_path, perm).ok();
        }

        // Create symlink: current -> <target_filename>
        let symlink_path = paths.current_symlink(&slug);
        let _ = fs::remove_file(&symlink_path);
        symlink(&target_filename, &symlink_path)
            .with_context(|| format!("Failed to create symlink at {:?}", symlink_path))?;

        // Install icon
        let icon_path =
            if let (Some(bytes), Some(ext)) = (extracted.icon_bytes, extracted.icon_extension) {
                DesktopIntegrator::install_icon(&paths.settings.icons_dir, &slug, &bytes, &ext).ok()
            } else {
                None
            };

        // Setup launch flags (empty by default)
        let exec_args = options.exec_args;

        let wrapper_path = paths.wrapper_path(&slug);
        let desktop_path = paths.desktop_path(&slug);
        let size_bytes = fs::metadata(&target_appimage_path)
            .map(|m| m.len())
            .unwrap_or(0);

        let entry = AppEntry {
            id: slug.clone(),
            slug: slug.clone(),
            name,
            version: version.clone(),
            latest_version: Some(version),
            update_available: false,
            update_source,
            appimage_path: target_appimage_path,
            backup_path,
            wrapper_path: wrapper_path.clone(),
            desktop_path: desktop_path.clone(),
            icon_path,
            categories: extracted.categories,
            exec_args,
            env_vars: options.env_vars,
            sandboxed: options.sandboxed || paths.settings.default_sandbox,
            bwrap_profile: None,
            installed_at: Utc::now(),
            updated_at: Utc::now(),
            size_bytes,
        };

        // Generate Wrapper
        WrapperGenerator::generate(&entry, &wrapper_path)?;

        // Clean any duplicate or stray desktop entries before generating
        DesktopIntegrator::clean_stray_desktop_entries(
            &paths.settings.desktop_dir,
            &slug,
            &app_dir,
            &wrapper_path,
            Some(&desktop_path),
        );

        // Generate Desktop file
        DesktopIntegrator::generate_desktop_entry(&entry, &desktop_path)?;

        // Update Registry
        existing_registry.upsert(entry.clone());
        RegistryStorage::save(&paths.settings.registry_path, &existing_registry)?;

        Ok(entry)
    }

    pub fn uninstall(slug: &str, paths: &AppPaths) -> Result<AppEntry> {
        let mut registry = RegistryStorage::load(&paths.settings.registry_path)?;
        let entry = registry
            .remove_by_slug(slug)
            .ok_or_else(|| anyhow!("AppImage '{}' not found in registry", slug))?;

        let app_dir = paths.app_dir(slug);

        // Remove all matching desktop entries including duplicates/internal ones
        DesktopIntegrator::clean_stray_desktop_entries(
            &paths.settings.desktop_dir,
            slug,
            &app_dir,
            &entry.wrapper_path,
            None,
        );
        let _ = fs::remove_file(&entry.desktop_path);
        let _ = fs::remove_file(&entry.wrapper_path);

        if let Some(ref icon) = entry.icon_path {
            let _ = fs::remove_file(icon);
        }

        let _ = fs::remove_dir_all(&app_dir);

        RegistryStorage::save(&paths.settings.registry_path, &registry)?;

        let _ = std::process::Command::new("update-desktop-database")
            .arg(&paths.settings.desktop_dir)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .output();

        Ok(entry)
    }

    pub fn rollback(slug: &str, paths: &AppPaths) -> Result<AppEntry> {
        let mut registry = RegistryStorage::load(&paths.settings.registry_path)?;
        let entry = registry
            .find_by_slug_mut(slug)
            .ok_or_else(|| anyhow!("AppImage '{}' not found in registry", slug))?;

        let backup = entry
            .backup_path
            .clone()
            .ok_or_else(|| anyhow!("No rollback version (.bak) found for '{}'", slug))?;
        if !backup.exists() {
            return Err(anyhow!("Backup file {:?} no longer exists", backup));
        }

        let app_dir = paths.app_dir(slug);
        let current_symlink = paths.current_symlink(slug);

        let bak_filename = backup
            .file_name()
            .unwrap()
            .to_string_lossy()
            .replace(".bak", "");
        let restored_path = app_dir.join(&bak_filename);

        fs::rename(&backup, &restored_path)?;

        let _ = fs::remove_file(&current_symlink);
        symlink(&bak_filename, &current_symlink)?;

        entry.version = UpdateEngine::normalize_version(&bak_filename);
        entry.appimage_path = restored_path.clone();
        entry.backup_path = None;
        entry.updated_at = Utc::now();
        if let Ok(meta) = fs::metadata(&restored_path) {
            entry.size_bytes = meta.len();
        }

        let updated_entry = entry.clone();
        RegistryStorage::save(&paths.settings.registry_path, &registry)?;

        Ok(updated_entry)
    }

    /// Rebuild integration for an existing entry. This is useful for entries
    /// created by older versions that could not extract metadata from a
    /// relative source path.
    pub fn repair(slug: &str, paths: &AppPaths) -> Result<AppEntry> {
        let mut registry = RegistryStorage::load(&paths.settings.registry_path)?;
        let entry = registry
            .find_by_slug_mut(slug)
            .ok_or_else(|| anyhow!("AppImage '{}' not found in registry", slug))?;

        let metadata = Self::inspect_only(&entry.appimage_path)?;
        let extracted = AppImageExtractor::extract_metadata(&entry.appimage_path)?;

        entry.name = metadata.name;
        entry.categories = metadata.categories;
        if metadata.update_source != UpdateSource::None {
            entry.update_source = metadata.update_source;
        }

        if let (Some(bytes), Some(extension)) = (extracted.icon_bytes, extracted.icon_extension) {
            let icon = DesktopIntegrator::install_icon(
                &paths.settings.icons_dir,
                &entry.slug,
                &bytes,
                &extension,
            )?;
            entry.icon_path = Some(icon);
        }

        entry.updated_at = Utc::now();
        WrapperGenerator::generate(entry, &entry.wrapper_path)?;
        let app_dir = paths.app_dir(&entry.slug);
        DesktopIntegrator::clean_stray_desktop_entries(
            &paths.settings.desktop_dir,
            &entry.slug,
            &app_dir,
            &entry.wrapper_path,
            Some(&entry.desktop_path),
        );
        DesktopIntegrator::generate_desktop_entry(entry, &entry.desktop_path)?;

        let repaired = entry.clone();
        RegistryStorage::save(&paths.settings.registry_path, &registry)?;
        Ok(repaired)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_slugify() {
        assert_eq!(Installer::slugify("Obsidian"), "obsidian");
        assert_eq!(Installer::slugify("Krita 5.2.2!"), "krita-5-2-2");
        assert_eq!(Installer::slugify("DuckStation PSX"), "duckstation-psx");
    }

    #[test]
    fn rejects_unsafe_slugs() {
        assert!(Installer::validate_slug("my-app-2").is_ok());
        assert!(Installer::validate_slug("../escape").is_err());
        assert!(Installer::validate_slug("my_app").is_err());
        assert!(Installer::validate_slug("").is_err());
    }
}

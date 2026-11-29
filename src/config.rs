use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Settings {
    pub applications_dir: PathBuf,
    pub registry_path: PathBuf,
    pub desktop_dir: PathBuf,
    pub icons_dir: PathBuf,
    pub bin_dir: PathBuf,
    pub default_sandbox: bool,
    pub auto_wayland: bool,
}

impl Default for Settings {
    fn default() -> Self {
        let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("/tmp"));
        let config_dir = dirs::config_dir().unwrap_or_else(|| home.join(".config"));
        let data_dir = dirs::data_local_dir().unwrap_or_else(|| home.join(".local/share"));

        let appimgr_config_dir = config_dir.join("appimgr");
        let applications_dir = home.join("Applications");
        let desktop_dir = data_dir.join("applications");
        let icons_dir = data_dir.join("icons").join("hicolor");
        let bin_dir = home.join(".local").join("bin");

        Self {
            applications_dir,
            registry_path: appimgr_config_dir.join("registry.json"),
            desktop_dir,
            icons_dir,
            bin_dir,
            default_sandbox: false,
            auto_wayland: false,
        }
    }
}

pub struct AppPaths {
    pub settings: Settings,
}

impl AppPaths {
    pub fn new() -> Result<Self> {
        let settings = Settings::default();
        Self::migrate_legacy_registry(&settings)?;
        Self::ensure_dirs(&settings)?;
        Ok(Self { settings })
    }

    fn migrate_legacy_registry(settings: &Settings) -> Result<()> {
        if settings.registry_path.exists() {
            return Ok(());
        }

        let Some(config_dir) = dirs::config_dir() else {
            return Ok(());
        };
        let legacy_path = config_dir
            .join("omarchy")
            .join("appimages")
            .join("registry.json");
        if !legacy_path.exists() {
            return Ok(());
        }

        let parent = settings
            .registry_path
            .parent()
            .expect("registry path has a parent");
        std::fs::create_dir_all(parent)?;
        std::fs::copy(&legacy_path, &settings.registry_path)
            .with_context(|| format!("Failed to migrate legacy registry from {:?}", legacy_path))?;
        Ok(())
    }

    pub fn ensure_dirs(settings: &Settings) -> Result<()> {
        if let Some(parent) = settings.registry_path.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("Failed to create directory: {:?}", parent))?;
        }
        std::fs::create_dir_all(&settings.applications_dir).with_context(|| {
            format!(
                "Failed to create applications directory: {:?}",
                settings.applications_dir
            )
        })?;
        std::fs::create_dir_all(&settings.desktop_dir).with_context(|| {
            format!(
                "Failed to create desktop directory: {:?}",
                settings.desktop_dir
            )
        })?;
        std::fs::create_dir_all(&settings.icons_dir).with_context(|| {
            format!("Failed to create icons directory: {:?}", settings.icons_dir)
        })?;
        std::fs::create_dir_all(&settings.bin_dir)
            .with_context(|| format!("Failed to create bin directory: {:?}", settings.bin_dir))?;
        Ok(())
    }

    pub fn app_dir(&self, slug: &str) -> PathBuf {
        self.settings.applications_dir.join(slug)
    }

    pub fn current_symlink(&self, slug: &str) -> PathBuf {
        self.app_dir(slug).join("current")
    }

    pub fn wrapper_path(&self, slug: &str) -> PathBuf {
        self.settings.bin_dir.join(slug)
    }

    pub fn desktop_path(&self, slug: &str) -> PathBuf {
        self.settings.desktop_dir.join(format!("{}.desktop", slug))
    }
}

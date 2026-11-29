use crate::models::Registry;
use anyhow::{Context, Result};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::Path;

pub struct RegistryStorage;

impl RegistryStorage {
    pub fn load(path: &Path) -> Result<Registry> {
        if !path.exists() {
            return Ok(Registry::default());
        }

        let mut file =
            File::open(path).with_context(|| format!("Could not open registry at {:?}", path))?;
        let mut content = String::new();
        file.read_to_string(&mut content)?;

        if content.trim().is_empty() {
            return Ok(Registry::default());
        }

        let mut registry: Registry = serde_json::from_str(&content)
            .with_context(|| format!("Failed to parse registry JSON at {:?}", path))?;

        for app in &mut registry.apps {
            app.version = crate::engine::updater::UpdateEngine::normalize_version(&app.version);
        }
        registry.ensure_ids();

        Ok(registry)
    }

    pub fn save(path: &Path, registry: &Registry) -> Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }

        let json = serde_json::to_string_pretty(registry)
            .context("Failed to serialize registry to JSON")?;

        let parent = path.parent().expect("registry path always has a parent");
        let mut file = tempfile::NamedTempFile::new_in(parent)
            .with_context(|| format!("Failed to create temporary registry next to {:?}", path))?;
        file.write_all(json.as_bytes())?;
        file.as_file().sync_all()?;
        file.persist(path)
            .map_err(|error| error.error)
            .with_context(|| format!("Failed to atomically replace registry at {:?}", path))?;

        Ok(())
    }
}

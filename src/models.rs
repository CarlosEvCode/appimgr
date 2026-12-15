use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::PathBuf;

/// Create a compact, terminal-friendly identifier from an application name.
/// Examples: "Crash Team Racing: Turbocharged" -> "ctr-t", "Visual Studio Code" -> "vsc".
pub fn compact_identifier(name: &str) -> String {
    let words: Vec<String> = name
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(|word| word.to_ascii_lowercase())
        .collect();

    match words.len() {
        0 => "app".to_string(),
        1 => words[0].clone(),
        2 => format!(
            "{}-{}",
            words[0].chars().take(3).collect::<String>(),
            words[1].chars().next().unwrap()
        ),
        3 => words
            .iter()
            .map(|word| word.chars().next().unwrap())
            .collect(),
        _ => format!(
            "{}-{}",
            words[..3]
                .iter()
                .map(|word| word.chars().next().unwrap())
                .collect::<String>(),
            words[3..]
                .iter()
                .map(|word| word.chars().next().unwrap())
                .collect::<String>()
        ),
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum AppImageType {
    Type1,
    Type2,
    Unknown,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum ReleaseChannel {
    #[default]
    Stable,
    #[serde(alias = "prerelease", alias = "pre_release")]
    PreRelease,
    #[serde(alias = "rolling", alias = "nightly")]
    Rolling,
    #[serde(alias = "any", alias = "all")]
    Any,
}

impl ReleaseChannel {
    pub fn display_name(&self) -> &'static str {
        match self {
            ReleaseChannel::Stable => "◄ Stable Releases ►",
            ReleaseChannel::PreRelease => "◄ Pre-Releases & Betas ►",
            ReleaseChannel::Rolling => "◄ Rolling / Nightly ►",
            ReleaseChannel::Any => "◄ Any / All Channels ►",
        }
    }

    pub fn next(&self) -> Self {
        match self {
            ReleaseChannel::Stable => ReleaseChannel::PreRelease,
            ReleaseChannel::PreRelease => ReleaseChannel::Rolling,
            ReleaseChannel::Rolling => ReleaseChannel::Any,
            ReleaseChannel::Any => ReleaseChannel::Stable,
        }
    }

    pub fn prev(&self) -> Self {
        match self {
            ReleaseChannel::Stable => ReleaseChannel::Any,
            ReleaseChannel::PreRelease => ReleaseChannel::Stable,
            ReleaseChannel::Rolling => ReleaseChannel::PreRelease,
            ReleaseChannel::Any => ReleaseChannel::Rolling,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum UpdateSource {
    GithubZsync {
        owner: String,
        repo: String,
        tag: String,
        zsync_asset: String,
    },
    Zsync {
        url: String,
    },
    Url {
        url: String,
    },
    #[serde(alias = "git_release")]
    GithubRelease {
        #[serde(default)]
        host: Option<String>,
        owner: String,
        repo: String,
        asset_pattern: Option<String>,
        #[serde(default)]
        channel: ReleaseChannel,
    },
    None,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AppImageMetadata {
    pub name: String,
    pub slug: String,
    pub version: Option<String>,
    pub desktop_file_name: Option<String>,
    pub comment: Option<String>,
    pub categories: Vec<String>,
    pub mime_types: Vec<String>,
    pub startup_wm_class: Option<String>,
    pub update_source: UpdateSource,
    pub raw_upd_info: Option<String>,
    pub appimage_type: AppImageType,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppEntry {
    #[serde(default)]
    pub id: String,
    pub slug: String,
    pub name: String,
    pub version: String,
    pub latest_version: Option<String>,
    pub update_available: bool,
    pub update_source: UpdateSource,
    pub appimage_path: PathBuf,
    pub backup_path: Option<PathBuf>,
    pub wrapper_path: PathBuf,
    pub desktop_path: PathBuf,
    #[serde(default)]
    pub startup_wm_class: Option<String>,
    pub icon_path: Option<PathBuf>,
    pub categories: Vec<String>,
    pub exec_args: Vec<String>,
    pub env_vars: Vec<(String, String)>,
    pub sandboxed: bool,
    pub bwrap_profile: Option<String>,
    pub installed_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Registry {
    pub apps: Vec<AppEntry>,
}

impl Registry {
    pub fn ensure_ids(&mut self) {
        let mut used = HashSet::new();
        for app in &mut self.apps {
            let base = if app.id.is_empty() {
                compact_identifier(&app.name)
            } else {
                app.id.clone()
            };
            let mut candidate = base.clone();
            let mut suffix = 2;
            while !used.insert(candidate.clone()) {
                candidate = format!("{}-{}", base, suffix);
                suffix += 1;
            }
            app.id = candidate;
        }
    }

    pub fn find_by_identifier(&self, identifier: &str) -> Option<&AppEntry> {
        self.apps
            .iter()
            .find(|app| app.id == identifier || app.slug == identifier)
    }

    pub fn find_by_slug(&self, slug: &str) -> Option<&AppEntry> {
        self.apps.iter().find(|a| a.slug == slug)
    }

    pub fn find_by_slug_mut(&mut self, slug: &str) -> Option<&mut AppEntry> {
        self.apps.iter_mut().find(|a| a.slug == slug)
    }

    pub fn remove_by_slug(&mut self, slug: &str) -> Option<AppEntry> {
        if let Some(pos) = self.apps.iter().position(|a| a.slug == slug) {
            Some(self.apps.remove(pos))
        } else {
            None
        }
    }

    pub fn upsert(&mut self, entry: AppEntry) {
        if let Some(pos) = self.apps.iter().position(|a| a.slug == entry.slug) {
            self.apps[pos] = entry;
        } else {
            self.apps.push(entry);
        }
        self.apps
            .sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        self.ensure_ids();
    }
}

#[cfg(test)]
mod tests {
    use super::compact_identifier;

    #[test]
    fn makes_compact_identifiers() {
        assert_eq!(
            compact_identifier("Crash Team Racing: Turbocharged"),
            "ctr-t"
        );
        assert_eq!(compact_identifier("Visual Studio Code"), "vsc");
        assert_eq!(compact_identifier("Obsidian"), "obsidian");
    }
}

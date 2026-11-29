use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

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
    }
}
